use anyhow::Result;
use time::{format_description::well_known::Rfc3339, Duration as TimeDuration, OffsetDateTime};
pub use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

const INIT_SQL: &str = include_str!("../../migrations/001_init.sql");
const DEVICE_COLUMNS: &str = "id, oui, manufacturer, product_class, model_name, serial_number, \
    software_version, hardware_version, data_model, vendor_profile, \
    connection_request_url, connection_request_user, connection_request_pass, \
    ip_address, last_inform, inform_events, tags, \
    rx_power, tx_power, temperature, pon_mode, wlan_ssid, wlan_password, \
    pppoe_username, pppoe_ip, wan_mac, vlan_id, active_devices, uptime_seconds";
const ONLINE_WINDOW_SQL: &str = "last_inform != '' AND julianday(last_inform) >= julianday('now','-10 minutes')";
const DEVICE_SORT_SQL: &str =
    "lower(CASE WHEN pppoe_username != '' THEN pppoe_username ELSE serial_number END) ASC, id ASC";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RxThresholds {
    pub optimal: f64,
    pub good: f64,
    pub alarm: f64,
}

impl Default for RxThresholds {
    fn default() -> Self {
        Self {
            optimal: -20.0,
            good: -24.0,
            alarm: -27.0,
        }
    }
}

fn rx_thresholds_from_conn(conn: &Connection) -> Result<RxThresholds> {
    let read = |key: &str| -> Option<f64> {
        conn.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
    };
    let defaults = RxThresholds::default();
    let optimal = read("rx_optimal_threshold").unwrap_or(defaults.optimal);
    let good = read("rx_good_threshold").unwrap_or(defaults.good);
    let alarm = read("rx_alarm_threshold").unwrap_or(defaults.alarm);
    if optimal > good && good > alarm {
        Ok(RxThresholds { optimal, good, alarm })
    } else {
        Ok(defaults)
    }
}

pub fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default()
}

fn now_after(seconds: i64) -> String {
    (OffsetDateTime::now_utc() + TimeDuration::seconds(seconds))
        .format(&Rfc3339)
        .unwrap_or_default()
}

/// Existing installations were created before task retry/timeout columns were
/// introduced. Keep the migration idempotent so both fresh and upgraded DBs
/// end up with the same task schema.
fn ensure_task_columns(conn: &Connection) -> Result<()> {
    let mut existing: HashSet<String> = HashSet::new();
    {
        let mut stmt = conn.prepare("PRAGMA table_info(tasks)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        for row in rows {
            existing.insert(row?);
        }
    }

    let columns: &[(&str, &str)] = &[
        ("attempts", "INTEGER NOT NULL DEFAULT 0"),
        ("max_attempts", "INTEGER NOT NULL DEFAULT 3"),
        ("next_retry_at", "TEXT"),
        ("claimed_at", "TEXT"),
        ("last_error", "TEXT NOT NULL DEFAULT ''"),
    ];
    for (name, ddl) in columns {
        if !existing.contains(*name) {
            conn.execute_batch(&format!("ALTER TABLE tasks ADD COLUMN {} {}", name, ddl))?;
        }
    }

    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_tasks_pending_retry \
             ON tasks(device_id, status, next_retry_at, created_at);
         CREATE INDEX IF NOT EXISTS idx_tasks_running_claimed \
             ON tasks(status, claimed_at);
         -- These two legacy indexes are redundant/unused and consume hundreds of MB
         -- on large installations: PK (device_id, path) already covers device lookups,
         -- and all path searches are scoped by device_id.
         DROP INDEX IF EXISTS idx_device_params_dev;
         DROP INDEX IF EXISTS idx_device_params_path;",
    )?;
    Ok(())
}

/// Seed the first admin account from legacy settings when the users table is empty.
fn ensure_users_seed(conn: &Connection) -> Result<()> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
    if count > 0 {
        return Ok(());
    }
    let read_setting = |key: &str| -> Option<String> {
        conn.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .ok()
    };
    let username = read_setting("admin_user")
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "admin".to_string());
    let password = read_setting("admin_pass")
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "admin123".to_string());
    conn.execute(
        "INSERT OR IGNORE INTO users (username, display_name, password, role, enabled) \
         VALUES (?1, 'Administrator', ?2, 'admin', 1)",
        params![username.trim(), crate::util::hash_password(&password)],
    )?;
    Ok(())
}

pub fn is_recent_rfc3339(ts: &str, max_age_seconds: i64) -> bool {
    OffsetDateTime::parse(ts, &Rfc3339)
        .ok()
        .map(|dt| (OffsetDateTime::now_utc() - dt).whole_seconds().abs() <= max_age_seconds)
        .unwrap_or(false)
}

struct PoolInner {
    path: String,
    idle: Mutex<Vec<Connection>>,
    available: Condvar,
    total: AtomicUsize,
    max: usize,
}

struct PooledConn {
    pool: Arc<PoolInner>,
    conn: Option<Connection>,
}

impl Deref for PooledConn {
    type Target = Connection;

    fn deref(&self) -> &Self::Target {
        self.conn.as_ref().expect("sqlite connection already returned")
    }
}

impl DerefMut for PooledConn {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.conn.as_mut().expect("sqlite connection already returned")
    }
}

impl Drop for PooledConn {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            if let Ok(mut idle) = self.pool.idle.lock() {
                idle.push(conn);
            }
            self.pool.available.notify_one();
        }
    }
}

#[derive(Clone)]
pub struct Db {
    inner: Arc<PoolInner>,
}

fn open_connection(path: &str) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -2048;
         PRAGMA temp_store = MEMORY;
         PRAGMA journal_size_limit = 67108864;",
    )?;
    Ok(conn)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub id: String,
    pub oui: String,
    pub manufacturer: String,
    pub product_class: String,
    pub model_name: String,
    pub serial_number: String,
    pub software_version: String,
    pub hardware_version: String,
    pub data_model: String,
    pub vendor_profile: String,
    pub connection_request_url: String,
    pub connection_request_user: String,
    pub connection_request_pass: String,
    pub ip_address: String,
    pub last_inform: String,
    pub inform_events: String,
    pub tags: Vec<String>,
    pub rx_power: Option<f64>,
    pub tx_power: Option<f64>,
    pub temperature: Option<f64>,
    pub pon_mode: String,
    pub wlan_ssid: String,
    pub wlan_password: String,
    pub pppoe_username: String,
    pub pppoe_ip: String,
    pub wan_mac: String,
    pub vlan_id: String,
    pub active_devices: i64,
    pub uptime_seconds: i64,
}

#[derive(Debug, Clone)]
pub enum ParamPathFilter {
    /// Match an exact parameter path or any descendant under `<prefix>.`.
    Prefix(String),
    /// Match any parameter path containing the given substring.
    Contains(String),
    /// Match any parameter path containing `contains` and ending with `suffix`.
    ContainsEndsWith(String, String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamRecord {
    pub path: String,
    pub value: String,
    pub param_type: String,
    pub updated_at: String,
    #[serde(default = "default_true_param")]
    pub writable: bool,
}

fn default_true_param() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: String,
    pub device_id: String,
    pub task_type: String,
    pub payload: String,
    pub status: String,
    pub result: String,
    pub created_at: String,
    pub attempts: i64,
    pub max_attempts: i64,
    pub last_error: String,
    pub next_retry_at: Option<String>,
    pub updated_at: String,
}

fn map_task_row(r: &rusqlite::Row) -> rusqlite::Result<TaskRecord> {
    Ok(TaskRecord {
        id: r.get(0)?,
        device_id: r.get(1)?,
        task_type: r.get(2)?,
        payload: r.get(3)?,
        status: r.get(4)?,
        result: r.get(5)?,
        created_at: r.get(6)?,
        attempts: r.get(7)?,
        max_attempts: r.get(8)?,
        last_error: r.get(9)?,
        next_retry_at: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

const TASK_COLUMNS: &str = "id, device_id, task_type, payload, status, result, created_at, \
    attempts, max_attempts, last_error, next_retry_at, updated_at";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRuntimeMeta {
    pub pending_tasks: i64,
    pub last_cwmp_request: String,
    pub periodic_inform_interval: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CwmpRequestRecord {
    pub id: String,
    pub device_id: String,
    pub method: String,
    pub outcome: String,
    pub duration_ms: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaultRecord {
    pub id: String,
    pub device_id: String,
    pub channel: String,
    pub code: String,
    pub message: String,
    pub detail: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRecord {
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct UserAuth {
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub password: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetRecord {
    #[serde(rename = "_id")]
    pub id: String,
    pub channel: String,
    pub weight: i64,
    pub precondition: String,
    pub events: serde_json::Value,
    pub configurations: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptRecord {
    #[serde(rename = "_id")]
    pub id: String,
    pub script: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcsFileRecord {
    #[serde(rename = "_id")]
    pub id: String,
    pub file_type: String,
    pub oui: String,
    pub product_class: String,
    pub version: String,
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardStats {
    pub total_devices: i64,
    pub online_devices: i64,
    pub offline_devices: i64,
    pub high_rx_devices: i64,
    pub total_faults: i64,
    pub pending_tasks: i64,
    pub rx_excellent: i64,
    pub rx_good: i64,
    pub rx_warning: i64,
    pub rx_critical: i64,
    pub rx_unknown: i64,
    pub rx_thresholds: RxThresholds,
    pub vendors: Vec<VendorStat>,
    pub critical_devices: Vec<DeviceRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VendorStat {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DeviceListQuery {
    pub q: Option<String>,
    pub status: Option<String>,
    pub vendor: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
    pub page: Option<u32>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Paged<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: u32,
    pub limit: u32,
    pub total_pages: u32,
}

impl<T> Paged<T> {
    fn new(items: Vec<T>, total: i64, requested_page: u32, limit: u32) -> Self {
        let total_pages = if total <= 0 {
            0
        } else {
            ((total as u64 + limit as u64 - 1) / limit as u64) as u32
        };
        let page = if total_pages == 0 {
            1
        } else {
            requested_page.max(1).min(total_pages)
        };
        Self {
            items,
            total,
            page,
            limit,
            total_pages,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceListPage {
    #[serde(flatten)]
    pub page: Paged<DeviceRecord>,
    pub counts: HashMap<String, i64>,
    pub thresholds: RxThresholds,
}

fn map_device_row(r: &rusqlite::Row) -> rusqlite::Result<DeviceRecord> {
    let tags_str: String = r.get(16)?;
    let tags: Vec<String> = serde_json::from_str(&tags_str).unwrap_or_default();
    Ok(DeviceRecord {
        id: r.get(0)?,
        oui: r.get(1)?,
        manufacturer: r.get(2)?,
        product_class: r.get(3)?,
        model_name: r.get(4)?,
        serial_number: r.get(5)?,
        software_version: r.get(6)?,
        hardware_version: r.get(7)?,
        data_model: r.get(8)?,
        vendor_profile: r.get(9)?,
        connection_request_url: r.get(10)?,
        connection_request_user: r.get(11)?,
        connection_request_pass: r.get(12)?,
        ip_address: r.get(13)?,
        last_inform: r.get(14)?,
        inform_events: r.get(15)?,
        tags,
        rx_power: r.get(17)?,
        tx_power: r.get(18)?,
        temperature: r.get(19)?,
        pon_mode: r.get(20)?,
        wlan_ssid: r.get(21)?,
        wlan_password: r.get(22)?,
        pppoe_username: r.get(23)?,
        pppoe_ip: r.get(24)?,
        wan_mac: r.get(25)?,
        vlan_id: r.get(26)?,
        active_devices: r.get(27)?,
        uptime_seconds: r.get(28)?,
    })
}

fn device_filter_counts(conn: &Connection, thresholds: RxThresholds) -> Result<HashMap<String, i64>> {
    let (total, online, offline, active, stale, crit): (i64, i64, i64, i64, i64, i64) =
        conn.query_row(
            &format!(
                "SELECT COUNT(*),
                        COALESCE(SUM(CASE WHEN {ONLINE_WINDOW_SQL} THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN last_inform = '' OR julianday(last_inform) IS NULL \
                            OR julianday(last_inform) < julianday('now','-10 minutes') THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN last_inform != '' AND julianday(last_inform) IS NOT NULL \
                            AND julianday(last_inform) >= julianday('now','-2 minutes') THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN last_inform != '' AND julianday(last_inform) IS NOT NULL \
                            AND julianday(last_inform) < julianday('now','-2 minutes') \
                            AND julianday(last_inform) >= julianday('now','-10 minutes') THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN rx_power IS NOT NULL AND rx_power <= ?1 THEN 1 ELSE 0 END), 0)
                 FROM devices"
            ),
            params![thresholds.alarm],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )?;
    let pending_devices: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT device_id) FROM tasks WHERE status = 'pending'",
        [],
        |r| r.get(0),
    )?;

    let mut counts = HashMap::new();
    counts.insert("all".to_string(), total);
    counts.insert("online".to_string(), online);
    counts.insert("offline".to_string(), offline);
    counts.insert("active".to_string(), active);
    counts.insert("stale".to_string(), stale);
    counts.insert("pending".to_string(), pending_devices);
    counts.insert("crit".to_string(), crit);

    for key in ["zte", "ciot", "huawei", "zicg", "nokia", "fiberhome"] {
        let pat = format!("%{key}%");
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM devices \
             WHERE lower(manufacturer) LIKE ?1 OR lower(vendor_profile) LIKE ?1",
            params![pat],
            |r| r.get(0),
        )?;
        counts.insert(key.to_string(), count);
    }
    Ok(counts)
}

impl Db {
    pub fn open(path: &str) -> Result<Self> {
        let conn = open_connection(path)?;
        conn.execute_batch(INIT_SQL)?;
        ensure_task_columns(&conn)?;
        ensure_users_seed(&conn)?;
        let max = std::env::var("DB_POOL_SIZE")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| *n >= 1)
            .unwrap_or(6);
        Ok(Self {
            inner: Arc::new(PoolInner {
                path: path.to_string(),
                idle: Mutex::new(vec![conn]),
                available: Condvar::new(),
                total: AtomicUsize::new(1),
                max,
            }),
        })
    }

    fn conn(&self) -> PooledConn {
        loop {
            let mut idle = self.inner.idle.lock().expect("sqlite pool mutex");
            if let Some(conn) = idle.pop() {
                return PooledConn {
                    pool: self.inner.clone(),
                    conn: Some(conn),
                };
            }
            if self.inner.total.load(Ordering::SeqCst) < self.inner.max {
                self.inner.total.fetch_add(1, Ordering::SeqCst);
                drop(idle);
                match open_connection(&self.inner.path) {
                    Ok(conn) => {
                        return PooledConn {
                            pool: self.inner.clone(),
                            conn: Some(conn),
                        };
                    }
                    Err(err) => {
                        self.inner.total.fetch_sub(1, Ordering::SeqCst);
                        panic!("failed to open sqlite connection: {err}");
                    }
                }
            }
            let _guard = self.inner.available.wait(idle).expect("sqlite pool wait");
        }
    }

    pub fn upsert_device_inform(
        &self,
        dev: &DeviceRecord,
        param_map: &HashMap<String, (String, String)>,
    ) -> Result<()> {
        self.upsert_device_inform_with_prune(dev, param_map, &[])
    }

    /// Upsert device + parameters in one transaction, first removing cached
    /// parameters under refreshed subtrees that the CPE no longer returned
    /// (e.g. disconnected WiFi clients / removed DHCP hosts).
    pub fn upsert_device_inform_with_prune(
        &self,
        dev: &DeviceRecord,
        param_map: &HashMap<String, (String, String)>,
        prune_prefixes: &[String],
    ) -> Result<()> {
        let mut conn = self.conn();
        // Start with a write lock (IMMEDIATE). A deferred transaction that
        // SELECTs first (prune scan) and upgrades to a writer later can fail
        // immediately with SQLITE_BUSY_SNAPSHOT under concurrent CWMP writes,
        // causing stale parameters to silently survive.
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for prefix in prune_prefixes {
            let p = prefix.trim();
            if p.is_empty() {
                continue;
            }
            let stale: Vec<String> = {
                let mut stmt = tx.prepare(
                    "SELECT path FROM device_parameters
                     WHERE device_id = ?1 AND substr(path, 1, length(?2)) = ?2",
                )?;
                let rows = stmt.query_map(params![dev.id, p], |r| r.get::<_, String>(0))?;
                let mut out = Vec::new();
                for row in rows {
                    let path = row?;
                    if !param_map.contains_key(&path) {
                        out.push(path);
                    }
                }
                out
            };
            for path in stale {
                tx.execute(
                    "DELETE FROM device_parameters WHERE device_id = ?1 AND path = ?2",
                    params![dev.id, path],
                )?;
            }
        }
        let now = if dev.last_inform.is_empty() {
            now_rfc3339()
        } else {
            dev.last_inform.clone()
        };
        let tags_json = serde_json::to_string(&dev.tags).unwrap_or_else(|_| "[]".to_string());

        tx.execute(
            r#"INSERT INTO devices (
                id, oui, manufacturer, product_class, model_name, serial_number,
                software_version, hardware_version, data_model, vendor_profile,
                connection_request_url, connection_request_user, connection_request_pass,
                ip_address, last_inform, inform_events, tags,
                rx_power, tx_power, temperature, pon_mode, wlan_ssid, wlan_password,
                pppoe_username, pppoe_ip, wan_mac, vlan_id, active_devices, uptime_seconds, updated_at
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8, ?9, ?10,
                ?11, ?12, ?13,
                ?14, ?15, ?16, ?17,
                ?18, ?19, ?20, ?21, ?22, ?23,
                ?24, ?25, ?26, ?27, ?28, ?29, ?30
            )
            ON CONFLICT(id) DO UPDATE SET
                oui = COALESCE(NULLIF(excluded.oui, ''), devices.oui),
                manufacturer = COALESCE(NULLIF(excluded.manufacturer, ''), devices.manufacturer),
                product_class = COALESCE(NULLIF(excluded.product_class, ''), devices.product_class),
                model_name = COALESCE(NULLIF(excluded.model_name, ''), devices.model_name),
                software_version = COALESCE(NULLIF(excluded.software_version, ''), devices.software_version),
                hardware_version = COALESCE(NULLIF(excluded.hardware_version, ''), devices.hardware_version),
                data_model = excluded.data_model,
                vendor_profile = excluded.vendor_profile,
                connection_request_url = COALESCE(NULLIF(excluded.connection_request_url, ''), devices.connection_request_url),
                connection_request_user = COALESCE(NULLIF(excluded.connection_request_user, ''), devices.connection_request_user),
                connection_request_pass = COALESCE(NULLIF(excluded.connection_request_pass, ''), devices.connection_request_pass),
                ip_address = COALESCE(NULLIF(excluded.ip_address, ''), devices.ip_address),
                last_inform = excluded.last_inform,
                inform_events = excluded.inform_events,
                rx_power = COALESCE(excluded.rx_power, devices.rx_power),
                tx_power = COALESCE(excluded.tx_power, devices.tx_power),
                temperature = COALESCE(excluded.temperature, devices.temperature),
                pon_mode = COALESCE(NULLIF(excluded.pon_mode, ''), devices.pon_mode),
                wlan_ssid = COALESCE(NULLIF(excluded.wlan_ssid, ''), devices.wlan_ssid),
                wlan_password = COALESCE(NULLIF(excluded.wlan_password, ''), devices.wlan_password),
                pppoe_username = COALESCE(NULLIF(excluded.pppoe_username, ''), devices.pppoe_username),
                pppoe_ip = COALESCE(NULLIF(excluded.pppoe_ip, ''), devices.pppoe_ip),
                wan_mac = COALESCE(NULLIF(excluded.wan_mac, ''), devices.wan_mac),
                vlan_id = COALESCE(NULLIF(excluded.vlan_id, ''), devices.vlan_id),
                active_devices = excluded.active_devices,
                uptime_seconds = CASE WHEN excluded.uptime_seconds > 0 THEN excluded.uptime_seconds ELSE devices.uptime_seconds END,
                updated_at = excluded.updated_at"#,
            params![
                dev.id, dev.oui, dev.manufacturer, dev.product_class, dev.model_name, dev.serial_number,
                dev.software_version, dev.hardware_version, dev.data_model, dev.vendor_profile,
                dev.connection_request_url, dev.connection_request_user, dev.connection_request_pass,
                dev.ip_address, now, dev.inform_events, tags_json,
                dev.rx_power, dev.tx_power, dev.temperature, dev.pon_mode, dev.wlan_ssid, dev.wlan_password,
                dev.pppoe_username, dev.pppoe_ip, dev.wan_mac, dev.vlan_id, dev.active_devices, dev.uptime_seconds, now_rfc3339()
            ],
        )?;

        {
            let mut stmt = tx.prepare(
                "INSERT INTO device_parameters (device_id, path, value, param_type, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(device_id, path) DO UPDATE SET
                   value = excluded.value,
                   param_type = excluded.param_type,
                   updated_at = excluded.updated_at
                 WHERE device_parameters.value != excluded.value
                    OR device_parameters.param_type != excluded.param_type",
            )?;
            let upd = now_rfc3339();
            for (path, (val, ptype)) in param_map {
                stmt.execute(params![dev.id, path, val, ptype, upd])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_device_params_map(&self, device_id: &str) -> Result<HashMap<String, String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT path, value FROM device_parameters WHERE device_id = ?1")?;
        let mut map = HashMap::new();
        let rows = stmt.query_map(params![device_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (k, v) = row?;
            map.insert(k, v);
        }
        Ok(map)
    }

    /// Cached XSD parameter types (path -> xsd:type) used to send SetParameterValues
    /// with the type the ONT actually declared instead of always xsd:string.
    pub fn get_device_param_types(&self, device_id: &str) -> Result<HashMap<String, String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT path, param_type FROM device_parameters
             WHERE device_id = ?1 AND trim(coalesce(param_type, '')) != ''",
        )?;
        let mut map = HashMap::new();
        let rows = stmt.query_map(params![device_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (k, v) = row?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn get_device_params_list(&self, device_id: &str) -> Result<Vec<ParamRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT path, value, param_type, updated_at, writable FROM device_parameters WHERE device_id = ?1 ORDER BY path ASC",
        )?;
        let rows = stmt.query_map(params![device_id], |r| {
            Ok(ParamRecord {
                path: r.get(0)?,
                value: r.get(1)?,
                param_type: r.get(2)?,
                updated_at: r.get(3)?,
                writable: r.get::<_, i64>(4)? != 0,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    fn like_escape(value: &str) -> String {
        value
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    }

    /// Fetch parameters for several devices in one query, grouped by device id.
    /// Callers should pass bounded chunks (e.g. NBI_LIST_BATCH_SIZE) so peak
    /// memory stays low even when the NBI list spans thousands of devices.
    pub fn get_device_params_for_devices(
        &self,
        device_ids: &[String],
    ) -> Result<HashMap<String, Vec<ParamRecord>>> {
        self.get_device_params_for_devices_filtered(device_ids, &[])
    }

    /// Fetch parameters for several devices in one query, optionally restricted
    /// by parameter path filters so NBI projections do not read unrelated rows.
    pub fn get_device_params_for_devices_filtered(
        &self,
        device_ids: &[String],
        filters: &[ParamPathFilter],
    ) -> Result<HashMap<String, Vec<ParamRecord>>> {
        let mut out: HashMap<String, Vec<ParamRecord>> = HashMap::new();
        if device_ids.is_empty() {
            return Ok(out);
        }
        let conn = self.conn();
        let id_placeholders = std::iter::repeat("?")
            .take(device_ids.len())
            .collect::<Vec<_>>()
            .join(",");
        let mut values: Vec<SqlValue> = device_ids
            .iter()
            .map(|id| SqlValue::Text(id.clone()))
            .collect();
        let mut path_clauses: Vec<String> = Vec::new();
        for filter in filters {
            match filter {
                ParamPathFilter::Prefix(prefix) => {
                    path_clauses.push(
                        "(path = ? OR (path >= ? AND path < ?))".to_string(),
                    );
                    values.push(SqlValue::Text(prefix.clone()));
                    values.push(SqlValue::Text(format!("{prefix}.")));
                    values.push(SqlValue::Text(format!("{prefix}/")));
                }
                ParamPathFilter::Contains(needle) => {
                    path_clauses.push("path LIKE ? ESCAPE '\\'".to_string());
                    values.push(SqlValue::Text(format!(
                        "%{}%",
                        Self::like_escape(needle)
                    )));
                }
                ParamPathFilter::ContainsEndsWith(contains, suffix) => {
                    path_clauses.push(
                        "(path LIKE ? ESCAPE '\\' AND path LIKE ? ESCAPE '\\')".to_string(),
                    );
                    values.push(SqlValue::Text(format!(
                        "%{}%",
                        Self::like_escape(contains)
                    )));
                    values.push(SqlValue::Text(format!(
                        "%{}",
                        Self::like_escape(suffix)
                    )));
                }
            }
        }
        let path_sql = if path_clauses.is_empty() {
            String::new()
        } else {
            format!(" AND ({})", path_clauses.join(" OR "))
        };
        let sql = format!(
            "SELECT device_id, path, value, param_type, updated_at, writable \
             FROM device_parameters WHERE device_id IN ({id_placeholders}){path_sql} \
             ORDER BY device_id ASC, path ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                ParamRecord {
                    path: r.get(1)?,
                    value: r.get(2)?,
                    param_type: r.get(3)?,
                    updated_at: r.get(4)?,
                    writable: r.get::<_, i64>(5)? != 0,
                },
            ))
        })?;
        for row in rows {
            let (device_id, param) = row?;
            out.entry(device_id).or_default().push(param);
        }
        Ok(out)
    }

    /// Lightweight path -> value maps for several devices in one query, used
    /// by NBI query filtering without issuing one SELECT per device.
    pub fn get_device_param_maps(
        &self,
        device_ids: &[String],
    ) -> Result<HashMap<String, HashMap<String, String>>> {
        let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
        if device_ids.is_empty() {
            return Ok(out);
        }
        let conn = self.conn();
        let placeholders = std::iter::repeat("?")
            .take(device_ids.len())
            .collect::<Vec<_>>()
            .join(",");
        let values: Vec<SqlValue> = device_ids
            .iter()
            .map(|id| SqlValue::Text(id.clone()))
            .collect();
        let sql = format!(
            "SELECT device_id, path, value FROM device_parameters \
             WHERE device_id IN ({placeholders})"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (device_id, path, value) = row?;
            out.entry(device_id).or_default().insert(path, value);
        }
        Ok(out)
    }

    pub fn get_device_params_page(
        &self,
        device_id: &str,
        search: Option<&str>,
        page: Option<u32>,
        limit: Option<u32>,
    ) -> Result<Paged<ParamRecord>> {
        let conn = self.conn();
        let limit = limit.unwrap_or(100).clamp(1, 500);
        let requested_page = page.unwrap_or(1).max(1);
        let q = search.unwrap_or("").trim().to_lowercase();
        let where_sql = if q.is_empty() {
            "device_id = ?1"
        } else {
            "device_id = ?1 AND (lower(path) LIKE ?2 OR lower(value) LIKE ?2)"
        };
        let count_sql = format!("SELECT COUNT(*) FROM device_parameters WHERE {where_sql}");
        let total: i64 = if q.is_empty() {
            conn.query_row(&count_sql, params![device_id], |r| r.get(0))?
        } else {
            conn.query_row(&count_sql, params![device_id, format!("%{q}%")], |r| r.get(0))?
        };
        let total_pages = if total <= 0 {
            0
        } else {
            ((total as u64 + limit as u64 - 1) / limit as u64) as u32
        };
        let page = if total_pages == 0 {
            1
        } else {
            requested_page.min(total_pages)
        };
        let offset = ((page - 1) as i64) * limit as i64;
        let map_row = |r: &rusqlite::Row| -> rusqlite::Result<ParamRecord> {
            Ok(ParamRecord {
                path: r.get(0)?,
                value: r.get(1)?,
                param_type: r.get(2)?,
                updated_at: r.get(3)?,
                writable: r.get::<_, i64>(4)? != 0,
            })
        };
        let mut items = Vec::new();
        if q.is_empty() {
            let sql = "SELECT path, value, param_type, updated_at, writable FROM device_parameters \
                       WHERE device_id = ?1 ORDER BY path ASC LIMIT ?2 OFFSET ?3";
            let mut stmt = conn.prepare(sql)?;
            let rows = stmt.query_map(params![device_id, limit as i64, offset], map_row)?;
            for row in rows {
                items.push(row?);
            }
        } else {
            let sql = "SELECT path, value, param_type, updated_at, writable FROM device_parameters \
                       WHERE device_id = ?1 AND (lower(path) LIKE ?2 OR lower(value) LIKE ?2) \
                       ORDER BY path ASC LIMIT ?3 OFFSET ?4";
            let mut stmt = conn.prepare(sql)?;
            let pat = format!("%{q}%");
            let rows = stmt.query_map(params![device_id, pat, limit as i64, offset], map_row)?;
            for row in rows {
                items.push(row?);
            }
        }
        Ok(Paged::new(items, total, page, limit))
    }

    pub fn list_devices(&self, search: Option<&str>) -> Result<Vec<DeviceRecord>> {
        let conn = self.conn();
        let q = search.unwrap_or("").trim().to_lowercase();
        let mut out = Vec::new();
        if q.is_empty() {
            let sql = format!(
                "SELECT {DEVICE_COLUMNS} FROM devices ORDER BY {DEVICE_SORT_SQL}"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], map_device_row)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let sql = format!(
                "SELECT {DEVICE_COLUMNS} FROM devices \
                 WHERE lower(id) LIKE ?1 OR lower(serial_number) LIKE ?1 OR lower(model_name) LIKE ?1 \
                    OR lower(manufacturer) LIKE ?1 OR lower(pppoe_username) LIKE ?1 OR lower(wlan_ssid) LIKE ?1 \
                    OR lower(pppoe_ip) LIKE ?1 OR lower(vendor_profile) LIKE ?1 \
                 ORDER BY {DEVICE_SORT_SQL}"
            );
            let mut stmt = conn.prepare(&sql)?;
            let pat = format!("%{q}%");
            let rows = stmt.query_map(params![pat], map_device_row)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    /// NBI fast path when no query filter is present: device list and total
    /// count are paginated directly in SQLite, before any parameter fetching.
    pub fn list_devices_nbi_page(
        &self,
        skip: usize,
        limit: usize,
    ) -> Result<(Vec<DeviceRecord>, usize)> {
        self.list_devices_nbi_filtered("1", &[], skip, limit)
    }

    /// NBI device list with a SQL WHERE clause already translated from the
    /// GenieACS query subset that SQLite can evaluate directly.
    pub fn list_devices_nbi_filtered(
        &self,
        where_sql: &str,
        values: &[SqlValue],
        skip: usize,
        limit: usize,
    ) -> Result<(Vec<DeviceRecord>, usize)> {
        let conn = self.conn();
        let count_sql = format!("SELECT COUNT(*) FROM devices WHERE {where_sql}");
        let total: i64 = conn.query_row(
            &count_sql,
            params_from_iter(values.iter()),
            |r| r.get(0),
        )?;
        let mut out = Vec::new();
        if limit > 0 && skip <= i64::MAX as usize {
            let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
            let offset_i64 = i64::try_from(skip).unwrap_or(i64::MAX);
            let sql = format!(
                "SELECT {DEVICE_COLUMNS} FROM devices WHERE {where_sql} \
                 ORDER BY {DEVICE_SORT_SQL} LIMIT ? OFFSET ?"
            );
            let mut item_values: Vec<SqlValue> = values.to_vec();
            item_values.push(SqlValue::Integer(limit_i64));
            item_values.push(SqlValue::Integer(offset_i64));
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(item_values.iter()), map_device_row)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok((out, total.max(0) as usize))
    }

    pub fn list_devices_page(&self, query: &DeviceListQuery) -> Result<DeviceListPage> {
        let conn = self.conn();
        let search = query.q.as_deref().unwrap_or("").trim().to_lowercase();
        let status = query.status.as_deref().unwrap_or("").trim().to_lowercase();
        let vendor = query.vendor.as_deref().unwrap_or("").trim().to_lowercase();
        let limit = query.limit.unwrap_or(25).clamp(1, 200);
        let requested_page = query.page.unwrap_or(1).max(1);
        let thresholds = rx_thresholds_from_conn(&conn)?;

        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<SqlValue> = Vec::new();

        if !search.is_empty() {
            let pat = format!("%{search}%");
            let columns = [
                "id",
                "serial_number",
                "model_name",
                "manufacturer",
                "pppoe_username",
                "wlan_ssid",
                "pppoe_ip",
                "ip_address",
                "vendor_profile",
            ];
            let mut parts = Vec::with_capacity(columns.len() + 1);
            for col in columns {
                values.push(SqlValue::Text(pat.clone()));
                parts.push(format!("lower({col}) LIKE ?"));
            }
            values.push(SqlValue::Text(pat.clone()));
            parts.push(
                "EXISTS (SELECT 1 FROM json_each(devices.tags) WHERE lower(CAST(json_each.value AS TEXT)) LIKE ?)"
                    .to_string(),
            );
            clauses.push(format!("({})", parts.join(" OR ")));
        }

        match status.as_str() {
            "online" => clauses.push(format!("({ONLINE_WINDOW_SQL})")),
            "offline" => clauses.push(format!(
                "(last_inform = '' OR julianday(last_inform) IS NULL OR julianday(last_inform) < julianday('now','-10 minutes'))"
            )),
            "active" => clauses.push(
                "(last_inform != '' AND julianday(last_inform) IS NOT NULL AND julianday(last_inform) >= julianday('now','-2 minutes'))"
                    .to_string(),
            ),
            "stale" => clauses.push(
                "(last_inform != '' AND julianday(last_inform) IS NOT NULL AND julianday(last_inform) < julianday('now','-2 minutes') AND julianday(last_inform) >= julianday('now','-10 minutes'))"
                    .to_string(),
            ),
            "pending" => clauses.push(
                "EXISTS (SELECT 1 FROM tasks t WHERE t.device_id = devices.id AND t.status = 'pending')"
                    .to_string(),
            ),
            "crit" | "critical" => {
                clauses.push("(rx_power IS NOT NULL AND rx_power <= ?)".to_string());
                values.push(SqlValue::Real(thresholds.alarm));
            }
            _ => {}
        }

        if !vendor.is_empty() {
            let pat = format!("%{vendor}%");
            clauses.push("(lower(manufacturer) LIKE ? OR lower(vendor_profile) LIKE ?)".to_string());
            values.push(SqlValue::Text(pat.clone()));
            values.push(SqlValue::Text(pat));
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };

        let total: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM devices{where_sql}"),
            params_from_iter(values.clone()),
            |r| r.get(0),
        )?;
        let total_pages = if total <= 0 {
            0
        } else {
            ((total as u64 + limit as u64 - 1) / limit as u64) as u32
        };
        let page = if total_pages == 0 {
            1
        } else {
            requested_page.min(total_pages)
        };

        let sort = query.sort.as_deref().unwrap_or("pppoe_asc");
        let order_dir = if query
            .order
            .as_deref()
            .map(|v| v.eq_ignore_ascii_case("desc"))
            .unwrap_or(false)
        {
            "DESC"
        } else {
            "ASC"
        };
        let pppoe_order = "lower(CASE WHEN pppoe_username != '' THEN pppoe_username ELSE serial_number END)";
        let order_sql = match sort {
            "serial_asc" | "serial" => {
                format!("lower(serial_number) {order_dir}, lower(id) ASC")
            }
            "online_first" | "online" => format!(
                "CASE WHEN {ONLINE_WINDOW_SQL} THEN 0 ELSE 1 END ASC, {pppoe_order} ASC, id ASC"
            ),
            "rx_worst" | "rx" => {
                "CASE WHEN rx_power IS NULL THEN 1 ELSE 0 END ASC, rx_power ASC, id ASC".to_string()
            }
            "inform_desc" | "inform" => {
                "CASE WHEN julianday(last_inform) IS NULL THEN 1 ELSE 0 END ASC, julianday(last_inform) DESC, id ASC"
                    .to_string()
            }
            _ => format!("{pppoe_order} ASC, id ASC"),
        };

        let offset = ((page - 1) as i64) * limit as i64;
        let mut item_values = values;
        item_values.push(SqlValue::Integer(limit as i64));
        item_values.push(SqlValue::Integer(offset));
        let sql = format!(
            "SELECT {DEVICE_COLUMNS} FROM devices{where_sql} ORDER BY {order_sql} LIMIT ? OFFSET ?"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(item_values), map_device_row)?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }

        let counts = device_filter_counts(&conn, thresholds)?;
        Ok(DeviceListPage {
            page: Paged::new(items, total, page, limit),
            counts,
            thresholds,
        })
    }

    pub fn get_device(&self, id: &str) -> Result<Option<DeviceRecord>> {
        let conn = self.conn();
        let sql = format!("SELECT {DEVICE_COLUMNS} FROM devices WHERE id = ?1");
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query_map(params![id], map_device_row)?;
        match rows.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    pub fn device_runtime_meta(&self, ids: &[String]) -> Result<HashMap<String, DeviceRuntimeMeta>> {
        let mut out: HashMap<String, DeviceRuntimeMeta> = ids
            .iter()
            .map(|id| {
                (
                    id.clone(),
                    DeviceRuntimeMeta {
                        pending_tasks: 0,
                        last_cwmp_request: String::new(),
                        periodic_inform_interval: None,
                    },
                )
            })
            .collect();
        if ids.is_empty() {
            return Ok(out);
        }
        let conn = self.conn();
        let placeholders = std::iter::repeat("?")
            .take(ids.len())
            .collect::<Vec<_>>()
            .join(",");
        let params_values: Vec<SqlValue> = ids
            .iter()
            .map(|id| SqlValue::Text(id.clone()))
            .collect();
        {
            let sql = format!(
                "SELECT device_id, COUNT(*) FROM tasks
                 WHERE status = 'pending' AND device_id IN ({placeholders})
                 GROUP BY device_id"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(
                params_from_iter(params_values.iter()),
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )?;
            for row in rows {
                let (id, count) = row?;
                if let Some(meta) = out.get_mut(&id) {
                    meta.pending_tasks = count;
                }
            }
        }
        {
            let sql = format!(
                "SELECT device_id, MAX(created_at) FROM cwmp_request_log
                 WHERE device_id IN ({placeholders})
                 GROUP BY device_id"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(params_values.iter()), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })?;
            for row in rows {
                let (id, last) = row?;
                if let Some(meta) = out.get_mut(&id) {
                    meta.last_cwmp_request = last.unwrap_or_default();
                }
            }
        }
        {
            let sql = format!(
                "SELECT device_id, value FROM device_parameters
                 WHERE device_id IN ({placeholders})
                   AND path LIKE '%.ManagementServer.PeriodicInformInterval'"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params_from_iter(params_values.iter()), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (id, value) = row?;
                if let Some(meta) = out.get_mut(&id) {
                    if meta.periodic_inform_interval.is_none() {
                        meta.periodic_inform_interval = value.trim().parse::<i64>().ok();
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn delete_device_params_prefix(&self, device_id: &str, prefix: &str) -> Result<usize> {
        let conn = self.conn();
        let deleted = conn.execute(
            "DELETE FROM device_parameters
             WHERE device_id = ?1 AND substr(path, 1, length(?2)) = ?2",
            params![device_id, prefix],
        )?;
        Ok(deleted)
    }

    pub fn checkpoint_wal(&self) -> Result<(i64, i64, i64)> {
        let conn = self.conn();
        let result = conn.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        Ok(result)
    }

    pub fn update_device_cr_creds(&self, device_id: &str, user: &str, pass: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE devices SET connection_request_user = ?1, connection_request_pass = ?2 WHERE id = ?3",
            params![user, pass, device_id],
        )?;
        Ok(())
    }

    pub fn enqueue_task(&self, device_id: &str, task_type: &str, payload: &serde_json::Value) -> Result<String> {
        let conn = self.conn();
        let max_pending = std::env::var("CWMP_MAX_PENDING_TASKS_PER_DEVICE")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .map(|v| v.clamp(1, 10000))
            .unwrap_or(200);
        let pending_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM tasks WHERE device_id = ?1 AND status = 'pending'",
            params![device_id],
            |r| r.get(0),
        )?;
        if pending_count >= max_pending {
            anyhow::bail!(
                "Antrean task perangkat penuh (maksimal {} task pending)",
                max_pending
            );
        }
        let tid = uuid::Uuid::new_v4().to_string();
        let now = now_rfc3339();
        let max_attempts = payload
            .get("max_attempts")
            .and_then(|v| v.as_i64())
            .unwrap_or(3)
            .clamp(1, 10);
        conn.execute(
            "INSERT INTO tasks (
                id, device_id, task_type, payload, status, result,
                attempts, max_attempts, next_retry_at, claimed_at, last_error,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, 'pending', '', 0, ?5, NULL, NULL, '', ?6, ?6)",
            params![tid, device_id, task_type, payload.to_string(), max_attempts, now],
        )?;
        Ok(tid)
    }

    /// Atomically claim the next runnable task for a device. Using a single
    /// `UPDATE ... RETURNING` prevents two concurrent CWMP sessions from
    /// dispatching the same task twice.
    pub fn pop_next_pending_task(&self, device_id: &str) -> Result<Option<TaskRecord>> {
        let conn = self.conn();
        let now = now_rfc3339();
        let task = conn
            .query_row(
                "UPDATE tasks
                 SET status = 'running', claimed_at = ?1, updated_at = ?1
                 WHERE id = (
                     SELECT id FROM tasks
                     WHERE device_id = ?2
                       AND status = 'pending'
                       AND (next_retry_at IS NULL OR next_retry_at <= ?1)
                     ORDER BY created_at ASC
                     LIMIT 1
                 )
                 RETURNING id, device_id, task_type, payload, status, result, created_at,
                           attempts, max_attempts, last_error, next_retry_at, updated_at",
                params![now, device_id],
                map_task_row,
            )
            .optional()?;
        Ok(task)
    }

    pub fn finish_task(&self, task_id: &str, status: &str, result: &str) -> Result<()> {
        let conn = self.conn();
        // Only a task that is currently running may transition to done/failed.
        // This prevents a late CPE response from overwriting a task that was
        // already timed out and requeued by the background sweeper.
        conn.execute(
            "UPDATE tasks
             SET status = ?1, result = ?2, last_error = '', claimed_at = NULL,
                 next_retry_at = NULL, updated_at = ?3
             WHERE id = ?4 AND status = 'running'",
            params![status, result, now_rfc3339(), task_id],
        )?;
        // Auto-prune riwayat task selesai di luar 500 terbaru agar DB SQLite selalu ramping & cepat
        let _ = conn.execute(
            "DELETE FROM tasks WHERE status IN ('done','failed','cancelled') AND id NOT IN (
                SELECT id FROM tasks WHERE status IN ('done','failed','cancelled') ORDER BY updated_at DESC LIMIT 500
            )",
            [],
        );
        Ok(())
    }

    /// Update the result/status of a task that may already be finished, e.g.
    /// `TransferComplete` arriving after `DownloadResponse` marked it done.
    pub fn record_task_result(&self, task_id: &str, status: &str, result: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE tasks
             SET status = ?1, result = ?2, last_error = '', claimed_at = NULL,
                 next_retry_at = NULL, updated_at = ?3
             WHERE id = ?4",
            params![status, result, now_rfc3339(), task_id],
        )?;
        let _ = conn.execute(
            "DELETE FROM tasks WHERE status IN ('done','failed','cancelled') AND id NOT IN (
                SELECT id FROM tasks WHERE status IN ('done','failed','cancelled') ORDER BY updated_at DESC LIMIT 500
            )",
            [],
        );
        Ok(())
    }

    /// Cancel a non-terminal task (pending/running/waiting_transfer). Returns
    /// true if a row was actually cancelled.
    pub fn cancel_task(&self, task_id: &str) -> Result<bool> {
        let conn = self.conn();
        let changed = conn.execute(
            "UPDATE tasks
             SET status = 'cancelled', result = 'Dibatalkan admin', last_error = '',
                 claimed_at = NULL, next_retry_at = NULL, updated_at = ?1
             WHERE id = ?2 AND status IN ('pending','running','waiting_transfer')",
            params![now_rfc3339(), task_id],
        )?;
        Ok(changed > 0)
    }

    /// Cancel all pending tasks for a device. Running tasks are left alone so
    /// in-flight CWMP responses can finish cleanly.
    pub fn cancel_pending_tasks(&self, device_id: &str) -> Result<usize> {
        let conn = self.conn();
        let changed = conn.execute(
            "UPDATE tasks
             SET status = 'cancelled', result = 'Dibatalkan admin (clear pending)',
                 last_error = '', claimed_at = NULL, next_retry_at = NULL, updated_at = ?1
             WHERE device_id = ?2 AND status = 'pending'",
            params![now_rfc3339(), device_id],
        )?;
        Ok(changed)
    }

    /// Fail waiting transfer tasks for a device. Used when a CPE reports a
    /// reboot before sending TransferComplete.
    pub fn fail_waiting_transfers(&self, device_id: &str, result: &str) -> Result<usize> {
        let conn = self.conn();
        let changed = conn.execute(
            "UPDATE tasks
             SET status = 'failed', result = ?1, last_error = ?1,
                 claimed_at = NULL, next_retry_at = NULL, updated_at = ?2
             WHERE device_id = ?3
               AND status = 'waiting_transfer'
               AND task_type IN ('download', 'schedule_download')",
            params![result, now_rfc3339(), device_id],
        )?;
        Ok(changed)
    }

    pub fn task_status_counts(&self) -> Result<HashMap<String, i64>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT status, COUNT(*) FROM tasks GROUP BY status")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        let mut map = HashMap::new();
        for row in rows {
            let (status, count) = row?;
            map.insert(status, count);
        }
        Ok(map)
    }

    pub fn update_task_payload(&self, task_id: &str, payload: &serde_json::Value) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE tasks SET payload = ?1, updated_at = ?2 WHERE id = ?3",
            params![payload.to_string(), now_rfc3339(), task_id],
        )?;
        Ok(())
    }

    /// Store writability metadata discovered via GetParameterNamesResponse
    /// without overwriting already cached parameter values.
    pub fn upsert_device_param_metadata(
        &self,
        device_id: &str,
        entries: &[(String, bool)],
    ) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let now = now_rfc3339();
        {
            let mut stmt = tx.prepare(
                "INSERT INTO device_parameters (device_id, path, value, param_type, writable, updated_at)
                 VALUES (?1, ?2, '', 'xsd:string', ?3, ?4)
                 ON CONFLICT(device_id, path) DO UPDATE SET writable = excluded.writable",
            )?;
            for (path, writable) in entries {
                if path.trim().is_empty() {
                    continue;
                }
                stmt.execute(params![device_id, path, if *writable { 1 } else { 0 }, now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Requeue a task after a transient fault/timeout. The task becomes failed
    /// once its retry budget is exhausted. Backoff is 15s, 30s, then 60s.
    pub fn retry_task(&self, task_id: &str, error: &str) -> Result<()> {
        let conn = self.conn();
        let now = now_rfc3339();
        conn.execute(
            "UPDATE tasks
             SET status = CASE WHEN attempts + 1 >= max_attempts THEN 'failed' ELSE 'pending' END,
                 result = CASE WHEN attempts + 1 >= max_attempts THEN ?1 ELSE result END,
                 last_error = ?1,
                 attempts = attempts + 1,
                 next_retry_at = CASE
                     WHEN attempts + 1 >= max_attempts THEN NULL
                     WHEN attempts = 0 THEN ?2
                     WHEN attempts = 1 THEN ?3
                     ELSE ?4
                 END,
                 claimed_at = NULL,
                 updated_at = ?5
             WHERE id = ?6 AND status = 'running'",
            params![
                error,
                now_after(15),
                now_after(30),
                now_after(60),
                now,
                task_id
            ],
        )?;
        Ok(())
    }

    /// Requeue tasks that were dispatched but never answered by the CPE.
    pub fn timeout_stale_tasks(&self, timeout_secs: i64) -> Result<usize> {
        let conn = self.conn();
        let now = now_rfc3339();
        let cutoff = now_after(-timeout_secs.max(1));
        let changed = conn.execute(
            "UPDATE tasks
             SET status = CASE WHEN attempts + 1 >= max_attempts THEN 'failed' ELSE 'pending' END,
                 result = CASE WHEN attempts + 1 >= max_attempts THEN ?1 ELSE result END,
                 last_error = ?1,
                 attempts = attempts + 1,
                 next_retry_at = CASE
                     WHEN attempts + 1 >= max_attempts THEN NULL
                     WHEN attempts = 0 THEN ?2
                     WHEN attempts = 1 THEN ?3
                     ELSE ?4
                 END,
                 claimed_at = NULL,
                 updated_at = ?5
             WHERE status = 'running'
               AND claimed_at IS NOT NULL
               AND claimed_at < ?6",
            params![
                "Timeout: CPE tidak merespons task",
                now_after(15),
                now_after(30),
                now_after(60),
                now,
                cutoff
            ],
        )?;
        Ok(changed)
    }

    /// Fail transfer tasks that never received `TransferComplete` within the
    /// configured transfer timeout.
    pub fn timeout_pending_transfers(&self, timeout_secs: i64) -> Result<usize> {
        let conn = self.conn();
        let now = now_rfc3339();
        let cutoff = now_after(-timeout_secs.max(1));
        let changed = conn.execute(
            "UPDATE tasks
             SET status = 'failed',
                 result = 'Timeout: TransferComplete tidak diterima dari CPE',
                 last_error = 'Timeout: TransferComplete tidak diterima dari CPE',
                 next_retry_at = NULL,
                 claimed_at = NULL,
                 updated_at = ?1
             WHERE status = 'waiting_transfer'
               AND task_type IN ('download', 'schedule_download')
               AND updated_at < ?2",
            params![now, cutoff],
        )?;
        Ok(changed)
    }

    /// Called once at startup. Tasks left in `running` belong to a previous
    /// process and can no longer receive a response, so make them eligible again.
    pub fn recover_interrupted_tasks(&self) -> Result<usize> {
        let conn = self.conn();
        let now = now_rfc3339();
        let changed = conn.execute(
            "UPDATE tasks
             SET status = 'pending', claimed_at = NULL, next_retry_at = ?1,
                 last_error = 'ACS restart: task dikembalikan ke antrean',
                 updated_at = ?1
             WHERE status = 'running'",
            params![now],
        )?;
        Ok(changed)
    }

    /// Remove duplicate pending read/refresh tasks for the same device. Old
    /// versions could accumulate identical `get_params` rows while a previous
    /// task was stuck in `running`, and startup recovery exposes them all at
    /// once. Keeping one copy preserves behavior and prevents backlog storms.
    pub fn dedupe_pending_refresh_tasks(&self) -> Result<usize> {
        let conn = self.conn();
        let removed = conn.execute(
            "DELETE FROM tasks
             WHERE status = 'pending'
               AND task_type IN ('get_params', 'get_names', 'get_attributes', 'get_rpc_methods')
               AND EXISTS (
                   SELECT 1 FROM tasks t2
                   WHERE t2.status = 'pending'
                     AND t2.task_type = tasks.task_type
                     AND t2.device_id = tasks.device_id
                     AND t2.payload = tasks.payload
                     AND (
                         t2.created_at < tasks.created_at
                         OR (t2.created_at = tasks.created_at AND t2.id < tasks.id)
                     )
               )",
            [],
        )?;
        Ok(removed)
    }

    pub fn list_tasks(&self, device_id: Option<&str>) -> Result<Vec<TaskRecord>> {
        let conn = self.conn();
        let mut out = Vec::new();
        if let Some(did) = device_id {
            let mut stmt = conn.prepare(&format!(
                "SELECT {TASK_COLUMNS} FROM tasks WHERE device_id = ?1 ORDER BY created_at DESC LIMIT 100"
            ))?;
            let rows = stmt.query_map(params![did], map_task_row)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare(&format!(
                "SELECT {TASK_COLUMNS} FROM tasks ORDER BY created_at DESC LIMIT 200"
            ))?;
            let rows = stmt.query_map([], map_task_row)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn list_tasks_page(
        &self,
        device_id: Option<&str>,
        status: Option<&str>,
        page: Option<u32>,
        limit: Option<u32>,
    ) -> Result<Paged<TaskRecord>> {
        let conn = self.conn();
        let limit = limit.unwrap_or(25).clamp(1, 200);
        let requested_page = page.unwrap_or(1).max(1);
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<SqlValue> = Vec::new();
        if let Some(did) = device_id.filter(|s| !s.trim().is_empty()) {
            clauses.push("device_id = ?".to_string());
            values.push(SqlValue::Text(did.to_string()));
        }
        if let Some(st) = status.map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
            clauses.push("status = ?".to_string());
            values.push(SqlValue::Text(st.to_string()));
        }
        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };
        let total: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM tasks{where_sql}"),
            params_from_iter(values.clone()),
            |r| r.get(0),
        )?;
        let total_pages = if total <= 0 {
            0
        } else {
            ((total as u64 + limit as u64 - 1) / limit as u64) as u32
        };
        let page = if total_pages == 0 {
            1
        } else {
            requested_page.min(total_pages)
        };
        let offset = ((page - 1) as i64) * limit as i64;
        let mut item_values = values;
        item_values.push(SqlValue::Integer(limit as i64));
        item_values.push(SqlValue::Integer(offset));
        let mut stmt = conn.prepare(&format!(
            "SELECT {TASK_COLUMNS} FROM tasks{where_sql} ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?"
        ))?;
        let rows = stmt.query_map(params_from_iter(item_values), map_task_row)?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(Paged::new(items, total, page, limit))
    }

    pub fn record_fault(&self, device_id: &str, channel: &str, code: &str, message: &str, detail: &str) -> Result<()> {
        let conn = self.conn();
        let dedupe_window_secs: i64 = std::env::var("FAULT_DEDUPE_WINDOW_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .map(|v: i64| v.clamp(0, 86_400))
            .unwrap_or(300);
        if dedupe_window_secs > 0 {
            let cutoff = now_after(-dedupe_window_secs);
            let duplicate: i64 = conn.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM faults
                    WHERE device_id = ?1 AND channel = ?2 AND code = ?3
                      AND message = ?4 AND created_at >= ?5
                )",
                params![device_id, channel, code, message, cutoff],
                |r| r.get(0),
            )?;
            if duplicate != 0 {
                return Ok(());
            }
        }
        conn.execute(
            "INSERT INTO faults (id, device_id, channel, code, message, detail, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![uuid::Uuid::new_v4().to_string(), device_id, channel, code, message, detail, now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_faults(&self) -> Result<Vec<FaultRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, device_id, channel, code, message, detail, created_at FROM faults ORDER BY created_at DESC LIMIT 200",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(FaultRecord {
                id: r.get(0)?,
                device_id: r.get(1)?,
                channel: r.get(2)?,
                code: r.get(3)?,
                message: r.get(4)?,
                detail: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_faults_page(
        &self,
        device_id: Option<&str>,
        code: Option<&str>,
        page: Option<u32>,
        limit: Option<u32>,
    ) -> Result<Paged<FaultRecord>> {
        let conn = self.conn();
        let limit = limit.unwrap_or(25).clamp(1, 200);
        let requested_page = page.unwrap_or(1).max(1);
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<SqlValue> = Vec::new();
        if let Some(did) = device_id.map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push("device_id LIKE ?".to_string());
            values.push(SqlValue::Text(format!("%{did}%")));
        }
        if let Some(code) = code.map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push("code = ?".to_string());
            values.push(SqlValue::Text(code.to_string()));
        }
        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };
        let total: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM faults{where_sql}"),
            params_from_iter(values.clone()),
            |r| r.get(0),
        )?;
        let total_pages = if total <= 0 {
            0
        } else {
            ((total as u64 + limit as u64 - 1) / limit as u64) as u32
        };
        let page = if total_pages == 0 {
            1
        } else {
            requested_page.min(total_pages)
        };
        let offset = ((page - 1) as i64) * limit as i64;
        let mut item_values = values;
        item_values.push(SqlValue::Integer(limit as i64));
        item_values.push(SqlValue::Integer(offset));
        let mut stmt = conn.prepare(&format!(
            "SELECT id, device_id, channel, code, message, detail, created_at
             FROM faults{where_sql} ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?"
        ))?;
        let rows = stmt.query_map(params_from_iter(item_values), |r| {
            Ok(FaultRecord {
                id: r.get(0)?,
                device_id: r.get(1)?,
                channel: r.get(2)?,
                code: r.get(3)?,
                message: r.get(4)?,
                detail: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(Paged::new(items, total, page, limit))
    }

    pub fn record_cwmp_request(
        &self,
        device_id: &str,
        method: &str,
        outcome: &str,
        duration_ms: i64,
    ) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO cwmp_request_log (id, device_id, method, outcome, duration_ms, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                uuid::Uuid::new_v4().to_string(),
                device_id,
                method,
                outcome,
                duration_ms.max(0),
                now_rfc3339()
            ],
        )?;
        let _ = conn.execute(
            "DELETE FROM cwmp_request_log
             WHERE device_id = ?1 AND id NOT IN (
                 SELECT id FROM cwmp_request_log
                 WHERE device_id = ?1
                 ORDER BY created_at DESC, id DESC
                 LIMIT 50
             )",
            params![device_id],
        );
        Ok(())
    }

    pub fn list_cwmp_requests(&self, device_id: &str) -> Result<Vec<CwmpRequestRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, device_id, method, outcome, duration_ms, created_at
             FROM cwmp_request_log
             WHERE device_id = ?1
             ORDER BY created_at DESC, id DESC
             LIMIT 50",
        )?;
        let rows = stmt.query_map(params![device_id], |r| {
            Ok(CwmpRequestRecord {
                id: r.get(0)?,
                device_id: r.get(1)?,
                method: r.get(2)?,
                outcome: r.get(3)?,
                duration_ms: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn ops_metrics(&self) -> Result<HashMap<String, i64>> {
        let conn = self.conn();
        let mut map = HashMap::new();
        let (total, online): (i64, i64) = conn.query_row(
            &format!(
                "SELECT COUNT(*),
                        COALESCE(SUM(CASE WHEN {ONLINE_WINDOW_SQL} THEN 1 ELSE 0 END), 0)
                 FROM devices"
            ),
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        map.insert("devices_total".to_string(), total);
        map.insert("devices_online".to_string(), online);
        map.insert("devices_offline".to_string(), (total - online).max(0));
        let active: i64 = conn.query_row(
            "SELECT COUNT(*) FROM devices
             WHERE last_inform != '' AND julianday(last_inform) IS NOT NULL
               AND julianday(last_inform) >= julianday('now','-2 minutes')",
            [],
            |r| r.get(0),
        )?;
        let stale: i64 = conn.query_row(
            "SELECT COUNT(*) FROM devices
             WHERE last_inform != '' AND julianday(last_inform) IS NOT NULL
               AND julianday(last_inform) < julianday('now','-2 minutes')
               AND julianday(last_inform) >= julianday('now','-10 minutes')",
            [],
            |r| r.get(0),
        )?;
        let pending_devices: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT device_id) FROM tasks WHERE status = 'pending'",
            [],
            |r| r.get(0),
        )?;
        map.insert("devices_active".to_string(), active);
        map.insert("devices_stale".to_string(), stale);
        map.insert("devices_pending_tasks".to_string(), pending_devices);
        let faults: i64 = conn.query_row("SELECT COUNT(*) FROM faults", [], |r| r.get(0))?;
        map.insert("faults_total".to_string(), faults);
        for status in [
            "pending",
            "running",
            "waiting_transfer",
            "done",
            "failed",
            "cancelled",
        ] {
            map.insert(format!("tasks_{}", status), 0);
        }
        {
            let mut stmt = conn.prepare("SELECT status, COUNT(*) FROM tasks GROUP BY status")?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (status, count) = row?;
                map.insert(format!("tasks_{}", status), count);
            }
        }
        let page_count: i64 = conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap_or(0);
        let page_size: i64 = conn
            .query_row("PRAGMA page_size", [], |r| r.get(0))
            .unwrap_or(0);
        map.insert("db_bytes".to_string(), page_count.saturating_mul(page_size));
        let wal_bytes = std::fs::metadata(format!("{}-wal", self.inner.path))
            .map(|m| m.len() as i64)
            .unwrap_or(0);
        map.insert("wal_bytes".to_string(), wal_bytes);
        Ok(map)
    }

    pub fn clear_faults(&self) -> Result<usize> {
        let conn = self.conn();
        let n = conn.execute("DELETE FROM faults", [])?;
        Ok(n)
    }

    pub fn delete_device(&self, id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM devices WHERE id = ?1", params![id])?;
        // Device-scoped settings (attributes, RPC methods, history, unsupported lists)
        // are stored as `prefix::device_id`; remove them with the device.
        let suffix = format!("::{}", id);
        conn.execute(
            "DELETE FROM settings WHERE substr(key, -length(?1)) = ?1",
            params![suffix],
        )?;
        Ok(())
    }

    pub fn delete_devices_bulk(&self, ids: &[String]) -> Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut deleted = 0usize;
        for id in ids {
            deleted += tx.execute("DELETE FROM devices WHERE id = ?1", params![id])?;
            let suffix = format!("::{}", id);
            tx.execute(
                "DELETE FROM settings WHERE substr(key, -length(?1)) = ?1",
                params![suffix],
            )?;
        }
        tx.commit()?;
        Ok(deleted)
    }

    /// Remove `...::device_id` settings rows whose device no longer exists.
    pub fn cleanup_orphan_device_settings(&self) -> Result<usize> {
        let conn = self.conn();
        let deleted = conn.execute(
            "DELETE FROM settings
             WHERE instr(key, '::') > 0
               AND NOT EXISTS (
                   SELECT 1 FROM devices d
                   WHERE d.id = substr(settings.key, instr(settings.key, '::') + 2)
               )",
            [],
        )?;
        Ok(deleted)
    }

    /// Apply configurable fault history retention (days and/or max rows).
    /// A value <= 0 disables that rule.
    pub fn prune_faults(&self, max_age_days: i64, max_rows: i64) -> Result<usize> {
        let conn = self.conn();
        let mut removed = 0usize;
        if max_age_days > 0 {
            let modifier = format!("-{} days", max_age_days);
            removed += conn.execute(
                "DELETE FROM faults
                 WHERE julianday(created_at) IS NOT NULL
                   AND julianday(created_at) < julianday('now', ?1)",
                params![modifier],
            )?;
        }
        if max_rows > 0 {
            removed += conn.execute(
                "DELETE FROM faults
                 WHERE id NOT IN (
                     SELECT id FROM faults ORDER BY created_at DESC, id DESC LIMIT ?1
                 )",
                params![max_rows],
            )?;
        }
        Ok(removed)
    }

    pub fn checkpoint_wal_truncate(&self) -> Result<(i64, i64, i64)> {
        let conn = self.conn();
        let result = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        Ok(result)
    }

    pub fn optimize(&self) -> Result<()> {
        let conn = self.conn();
        let _ = conn.execute_batch("PRAGMA optimize;");
        Ok(())
    }

    /// Offline/maintenance compact. VACUUM can require up to ~2x DB size in
    /// free temp space, so this is exposed only through the CLI maintenance
    /// mode where operators control the maintenance window.
    pub fn vacuum(&self) -> Result<()> {
        let conn = self.conn();
        conn.execute_batch("VACUUM;")?;
        Ok(())
    }

    pub fn update_device_tags(&self, device_id: &str, tags: &[String]) -> Result<()> {
        let conn = self.conn();
        let json = serde_json::to_string(tags).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            "UPDATE devices SET tags = ?1, updated_at = ?2 WHERE id = ?3",
            params![json, now_rfc3339(), device_id],
        )?;
        Ok(())
    }

    pub fn delete_task(&self, id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM tasks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn delete_fault(&self, id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM faults WHERE id = ?1", params![id])?;
        Ok(())
    }

    // --- GenieACS Core Objects: Presets, Provisions, Virtual Parameters, Files ---

    pub fn list_presets(&self) -> Result<Vec<PresetRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, channel, weight, precondition, events, configurations FROM presets ORDER BY weight DESC, id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let ev_s: String = r.get(4)?;
            let cfg_s: String = r.get(5)?;
            Ok(PresetRecord {
                id: r.get(0)?,
                channel: r.get(1)?,
                weight: r.get(2)?,
                precondition: r.get(3)?,
                events: serde_json::from_str(&ev_s).unwrap_or_else(|_| serde_json::json!({})),
                configurations: serde_json::from_str(&cfg_s).unwrap_or_else(|_| serde_json::json!([])),
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn upsert_preset(&self, p: &PresetRecord) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO presets (id, channel, weight, precondition, events, configurations, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               channel=excluded.channel, weight=excluded.weight, precondition=excluded.precondition,
               events=excluded.events, configurations=excluded.configurations, updated_at=excluded.updated_at",
            params![
                p.id,
                p.channel,
                p.weight,
                p.precondition,
                p.events.to_string(),
                p.configurations.to_string(),
                now_rfc3339()
            ],
        )?;
        Ok(())
    }

    pub fn delete_preset(&self, id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM presets WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn has_pending_task_type(&self, device_id: &str, task_type: &str) -> Result<bool> {
        let conn = self.conn();
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM tasks
                WHERE device_id = ?1 AND task_type = ?2
                  AND status IN ('pending','running','waiting_transfer')
            )",
            params![device_id, task_type],
            |r| r.get(0),
        )?;
        Ok(exists != 0)
    }

    pub fn get_provision_script(&self, id: &str) -> Result<Option<String>> {
        let conn = self.conn();
        let script = conn
            .query_row(
                "SELECT script FROM provisions WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(script)
    }

    pub fn list_provisions(&self) -> Result<Vec<ScriptRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, script FROM provisions ORDER BY id ASC")?;
        let rows = stmt.query_map([], |r| Ok(ScriptRecord { id: r.get(0)?, script: r.get(1)? }))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn upsert_provision(&self, id: &str, script: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO provisions (id, script, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET script=excluded.script, updated_at=excluded.updated_at",
            params![id, script, now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn delete_provision(&self, id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM provisions WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_virtual_parameters(&self) -> Result<Vec<ScriptRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, script FROM virtual_parameters ORDER BY id ASC")?;
        let rows = stmt.query_map([], |r| Ok(ScriptRecord { id: r.get(0)?, script: r.get(1)? }))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn upsert_virtual_parameter(&self, id: &str, script: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO virtual_parameters (id, script, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET script=excluded.script, updated_at=excluded.updated_at",
            params![id, script, now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn delete_virtual_parameter(&self, id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM virtual_parameters WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get_acs_file(&self, id: &str) -> Result<Option<AcsFileRecord>> {
        let conn = self.conn();
        let rec = conn
            .query_row(
                "SELECT id, file_type, oui, product_class, version, size FROM acs_files WHERE id = ?1",
                params![id],
                |r| {
                    Ok(AcsFileRecord {
                        id: r.get(0)?,
                        file_type: r.get(1)?,
                        oui: r.get(2)?,
                        product_class: r.get(3)?,
                        version: r.get(4)?,
                        size: r.get(5)?,
                    })
                },
            )
            .optional()?;
        Ok(rec)
    }

    pub fn list_acs_files(&self) -> Result<Vec<AcsFileRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, file_type, oui, product_class, version, size FROM acs_files ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(AcsFileRecord {
                id: r.get(0)?,
                file_type: r.get(1)?,
                oui: r.get(2)?,
                product_class: r.get(3)?,
                version: r.get(4)?,
                size: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn upsert_acs_file(&self, f: &AcsFileRecord) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO acs_files (id, file_type, oui, product_class, version, size, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               file_type=excluded.file_type, oui=excluded.oui, product_class=excluded.product_class,
               version=excluded.version, size=excluded.size, updated_at=excluded.updated_at",
            params![f.id, f.file_type, f.oui, f.product_class, f.version, f.size, now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn delete_acs_file(&self, id: &str) -> Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM acs_files WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get_all_settings(&self) -> Result<HashMap<String, String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
        let mut map = HashMap::new();
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for r in rows {
            let (k, v) = r?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()?)
    }

    pub fn get_settings(&self, keys: &[&str]) -> Result<HashMap<String, String>> {
        let mut map = HashMap::new();
        if keys.is_empty() {
            return Ok(map);
        }
        let conn = self.conn();
        let placeholders = std::iter::repeat("?")
            .take(keys.len())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!("SELECT key, value FROM settings WHERE key IN ({placeholders})");
        let mut stmt = conn.prepare(&sql)?;
        let values: Vec<SqlValue> = keys
            .iter()
            .map(|k| SqlValue::Text((*k).to_string()))
            .collect();
        let rows = stmt.query_map(params_from_iter(values.iter()), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for r in rows {
            let (k, v) = r?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn save_settings(&self, items: &HashMap<String, String>) -> Result<()> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )?;
        for (k, v) in items {
            stmt.execute(params![k, v])?;
        }
        Ok(())
    }

    pub fn list_users(&self) -> Result<Vec<UserRecord>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT username, display_name, role, enabled, created_at, updated_at \
             FROM users ORDER BY CASE role WHEN 'admin' THEN 0 WHEN 'operator' THEN 1 ELSE 2 END, username COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(UserRecord {
                username: r.get(0)?,
                display_name: r.get(1)?,
                role: r.get(2)?,
                enabled: r.get::<_, i64>(3)? != 0,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_user_auth(&self, username: &str) -> Result<Option<UserAuth>> {
        let conn = self.conn();
        conn.query_row(
            "SELECT username, display_name, role, password, enabled FROM users WHERE username = ?1",
            params![username],
            |r| {
                Ok(UserAuth {
                    username: r.get(0)?,
                    display_name: r.get(1)?,
                    role: r.get(2)?,
                    password: r.get(3)?,
                    enabled: r.get::<_, i64>(4)? != 0,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn create_user(
        &self,
        username: &str,
        display_name: &str,
        password: &str,
        role: &str,
        enabled: bool,
    ) -> Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO users (username, display_name, password, role, enabled) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                username,
                display_name,
                crate::util::hash_password(password),
                role,
                if enabled { 1 } else { 0 }
            ],
        )?;
        Ok(())
    }

    pub fn update_user(
        &self,
        username: &str,
        display_name: &str,
        password: Option<&str>,
        role: &str,
        enabled: bool,
    ) -> Result<bool> {
        let conn = self.conn();
        let changed = if let Some(pass) = password {
            conn.execute(
                "UPDATE users SET display_name = ?1, password = ?2, role = ?3, enabled = ?4, \
                 updated_at = datetime('now') WHERE username = ?5",
                params![
                    display_name,
                    crate::util::hash_password(pass),
                    role,
                    if enabled { 1 } else { 0 },
                    username
                ],
            )?
        } else {
            conn.execute(
                "UPDATE users SET display_name = ?1, role = ?2, enabled = ?3, \
                 updated_at = datetime('now') WHERE username = ?4",
                params![display_name, role, if enabled { 1 } else { 0 }, username],
            )?
        };
        Ok(changed > 0)
    }

    pub fn delete_user(&self, username: &str) -> Result<bool> {
        let conn = self.conn();
        let changed = conn.execute("DELETE FROM users WHERE username = ?1", params![username])?;
        Ok(changed > 0)
    }

    pub fn count_other_enabled_admins(&self, username: &str) -> Result<i64> {
        let conn = self.conn();
        conn.query_row(
            "SELECT COUNT(*) FROM users WHERE role = 'admin' AND enabled = 1 AND username != ?1",
            params![username],
            |r| r.get(0),
        )
        .map_err(Into::into)
    }

    pub fn get_rx_thresholds(&self) -> Result<RxThresholds> {
        let conn = self.conn();
        rx_thresholds_from_conn(&conn)
    }

    pub fn stats(&self) -> Result<DashboardStats> {
        let conn = self.conn();
        let thresholds = rx_thresholds_from_conn(&conn)?;
        let (total_devices, online_devices, high_rx_devices): (i64, i64, i64) = conn.query_row(
            &format!(
                "SELECT COUNT(*),
                        COALESCE(SUM(CASE WHEN {ONLINE_WINDOW_SQL} THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN rx_power IS NOT NULL AND rx_power <= ?1 THEN 1 ELSE 0 END), 0)
                 FROM devices"
            ),
            params![thresholds.alarm],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;

        let (rx_unknown, rx_excellent, rx_good, rx_warning, rx_critical): (i64, i64, i64, i64, i64) =
            conn.query_row(
                "SELECT
                    COALESCE(SUM(CASE WHEN rx_power IS NULL THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN rx_power > ?1 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN rx_power <= ?1 AND rx_power > ?2 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN rx_power <= ?2 AND rx_power > ?3 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN rx_power <= ?3 THEN 1 ELSE 0 END), 0)
                 FROM devices",
                params![thresholds.optimal, thresholds.good, thresholds.alarm],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;

        let mut vendor_map: HashMap<String, i64> = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT manufacturer, vendor_profile FROM devices")?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (manufacturer, vendor_profile) = row?;
                let raw = if !manufacturer.trim().is_empty() {
                    manufacturer
                } else if !vendor_profile.trim().is_empty() {
                    vendor_profile
                } else {
                    "Other".to_string()
                };
                let name = raw
                    .split_whitespace()
                    .next()
                    .unwrap_or("Other")
                    .to_uppercase();
                *vendor_map.entry(name).or_insert(0) += 1;
            }
        }
        let mut vendors: Vec<VendorStat> = vendor_map
            .into_iter()
            .map(|(name, count)| VendorStat { name, count })
            .collect();
        vendors.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        vendors.truncate(6);

        let mut critical_devices = Vec::new();
        {
            let sql = format!(
                "SELECT {DEVICE_COLUMNS} FROM devices \
                 WHERE rx_power IS NOT NULL AND rx_power <= ?1 ORDER BY rx_power ASC, id ASC LIMIT 8"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![thresholds.alarm], map_device_row)?;
            for row in rows {
                critical_devices.push(row?);
            }
        }

        let total_faults: i64 = conn.query_row("SELECT COUNT(*) FROM faults", [], |r| r.get(0))?;
        let pending_tasks: i64 =
            conn.query_row("SELECT COUNT(*) FROM tasks WHERE status = 'pending'", [], |r| r.get(0))?;

        Ok(DashboardStats {
            total_devices,
            online_devices,
            offline_devices: (total_devices - online_devices).max(0),
            high_rx_devices,
            total_faults,
            pending_tasks,
            rx_excellent,
            rx_good,
            rx_warning,
            rx_critical,
            rx_unknown,
            rx_thresholds: thresholds,
            vendors,
            critical_devices,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_device(id: &str) -> DeviceRecord {
        DeviceRecord {
            id: id.to_string(),
            oui: "949869".into(),
            manufacturer: "ZTE".into(),
            product_class: "F670L".into(),
            model_name: "F670L".into(),
            serial_number: "TEST".into(),
            software_version: String::new(),
            hardware_version: String::new(),
            data_model: "TR-098".into(),
            vendor_profile: "zte".into(),
            connection_request_url: String::new(),
            connection_request_user: String::new(),
            connection_request_pass: String::new(),
            ip_address: String::new(),
            last_inform: String::new(),
            inform_events: String::new(),
            tags: vec![],
            rx_power: None,
            tx_power: None,
            temperature: None,
            pon_mode: String::new(),
            wlan_ssid: String::new(),
            wlan_password: String::new(),
            pppoe_username: String::new(),
            pppoe_ip: String::new(),
            wan_mac: String::new(),
            vlan_id: String::new(),
            active_devices: 0,
            uptime_seconds: 0,
        }
    }

    #[test]
    fn prune_refreshed_subtree_removes_stale_clients_and_allows_zero() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        let mut dev = sample_device("dev-zte");
        dev.active_devices = 7;

        let mut initial = HashMap::new();
        initial.insert(
            "InternetGatewayDevice.LANDevice.1.WLANConfiguration.5.AssociatedDevice.48.MACAddress".to_string(),
            ("c6:8c:96:6c:ec:32".to_string(), "xsd:string".to_string()),
        );
        initial.insert(
            "InternetGatewayDevice.LANDevice.1.Hosts.Host.52.IPAddress".to_string(),
            ("192.168.8.104".to_string(), "xsd:string".to_string()),
        );
        initial.insert(
            "InternetGatewayDevice.DeviceInfo.UpTime".to_string(),
            ("123".to_string(), "xsd:unsignedInt".to_string()),
        );
        db.upsert_device_inform(&dev, &initial).unwrap();

        let mut refreshed = HashMap::new();
        refreshed.insert(
            "InternetGatewayDevice.LANDevice.1.WLANConfiguration.5.AssociatedDevice.43.MACAddress".to_string(),
            ("66:2d:ef:52:74:7b".to_string(), "xsd:string".to_string()),
        );
        refreshed.insert(
            "InternetGatewayDevice.LANDevice.1.WLANConfiguration.5.TotalAssociations".to_string(),
            ("1".to_string(), "xsd:unsignedInt".to_string()),
        );
        dev.active_devices = 0;
        let prefixes = vec!["InternetGatewayDevice.LANDevice.1.WLANConfiguration.".to_string()];
        db.upsert_device_inform_with_prune(&dev, &refreshed, &prefixes)
            .unwrap();

        let params = db.get_device_params_map("dev-zte").unwrap();
        assert!(!params.contains_key(
            "InternetGatewayDevice.LANDevice.1.WLANConfiguration.5.AssociatedDevice.48.MACAddress"
        ));
        assert!(params.contains_key(
            "InternetGatewayDevice.LANDevice.1.WLANConfiguration.5.AssociatedDevice.43.MACAddress"
        ));
        assert!(params.contains_key(
            "InternetGatewayDevice.LANDevice.1.Hosts.Host.52.IPAddress"
        ));
        assert!(params.contains_key("InternetGatewayDevice.DeviceInfo.UpTime"));
        assert_eq!(db.get_device("dev-zte").unwrap().unwrap().active_devices, 0);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn task_queue_claims_once_and_retries_with_backoff() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-task-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        db.upsert_device_inform(&sample_device("dev-task"), &HashMap::new())
            .unwrap();

        let t1 = db
            .enqueue_task("dev-task", "reboot", &serde_json::json!({}))
            .unwrap();
        let t2 = db
            .enqueue_task("dev-task", "get_params", &serde_json::json!({ "paths": ["InternetGatewayDevice."] }))
            .unwrap();

        let first = db.pop_next_pending_task("dev-task").unwrap().unwrap();
        assert_eq!(first.id, t1);
        let second = db.pop_next_pending_task("dev-task").unwrap().unwrap();
        assert_eq!(second.id, t2);
        assert!(db.pop_next_pending_task("dev-task").unwrap().is_none());

        db.finish_task(&first.id, "done", "ok").unwrap();
        db.retry_task(&second.id, "9002: Internal error").unwrap();
        // Backoff makes it immediately ineligible for dispatch.
        assert!(db.pop_next_pending_task("dev-task").unwrap().is_none());

        // Force the retry timestamp into the past and verify it can be claimed again.
        {
            let conn = db.conn();
            conn.execute(
                "UPDATE tasks SET next_retry_at = ?1 WHERE id = ?2",
                params![now_after(-1), second.id],
            )
            .unwrap();
        }
        let retried = db.pop_next_pending_task("dev-task").unwrap().unwrap();
        assert_eq!(retried.id, second.id);

        // Simulate a task that stuck in running state and recover it at startup.
        db.recover_interrupted_tasks().unwrap();
        let recovered = db.pop_next_pending_task("dev-task").unwrap().unwrap();
        assert_eq!(recovered.id, second.id);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn task_transitions_are_guarded_by_running_status() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-guard-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        db.upsert_device_inform(&sample_device("dev-guard"), &HashMap::new())
            .unwrap();
        let t1 = db
            .enqueue_task("dev-guard", "reboot", &serde_json::json!({}))
            .unwrap();
        let t2 = db
            .enqueue_task("dev-guard", "get_params", &serde_json::json!({ "paths": ["InternetGatewayDevice."] }))
            .unwrap();
        let claimed = db.pop_next_pending_task("dev-guard").unwrap().unwrap();
        assert_eq!(claimed.id, t1);

        // A late response must not finish a task that is still pending.
        db.finish_task(&t2, "done", "late response").unwrap();
        let status_t2: String = {
            let conn = db.conn();
            conn.query_row("SELECT status FROM tasks WHERE id = ?1", params![t2], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(status_t2, "pending");

        db.finish_task(&t1, "done", "ok").unwrap();
        // A stale session cleanup must not retry an already finished task.
        db.retry_task(&t1, "should be ignored").unwrap();
        let (status_t1, attempts_t1): (String, i64) = {
            let conn = db.conn();
            conn.query_row(
                "SELECT status, attempts FROM tasks WHERE id = ?1",
                params![t1],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(status_t1, "done");
        assert_eq!(attempts_t1, 0);

        // record_task_result is allowed to update an already finished task
        // (used by TransferComplete after DownloadResponse).
        db.record_task_result(&t1, "done", "TransferComplete").unwrap();
        let result_t1: String = {
            let conn = db.conn();
            conn.query_row("SELECT result FROM tasks WHERE id = ?1", params![t1], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(result_t1, "TransferComplete");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn dedupes_pending_refresh_tasks_only() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-dedupe-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        db.upsert_device_inform(&sample_device("dev-dedupe"), &HashMap::new())
            .unwrap();
        for _ in 0..3 {
            db.enqueue_task(
                "dev-dedupe",
                "get_params",
                &serde_json::json!({ "paths": ["InternetGatewayDevice.LANDevice.1.WLANConfiguration."] }),
            )
            .unwrap();
        }
        db.enqueue_task(
            "dev-dedupe",
            "get_params",
            &serde_json::json!({ "paths": ["InternetGatewayDevice.WANDevice.1."] }),
        )
        .unwrap();
        // Duplicate reboot tasks are not deduped by this cleanup.
        db.enqueue_task("dev-dedupe", "reboot", &serde_json::json!({})).unwrap();
        db.enqueue_task("dev-dedupe", "reboot", &serde_json::json!({})).unwrap();

        let removed = db.dedupe_pending_refresh_tasks().unwrap();
        assert_eq!(removed, 2);
        let (get_count, reboot_count): (i64, i64) = {
            let conn = db.conn();
            let g = conn
                .query_row(
                    "SELECT COUNT(*) FROM tasks WHERE device_id='dev-dedupe' AND task_type='get_params' AND status='pending'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            let r = conn
                .query_row(
                    "SELECT COUNT(*) FROM tasks WHERE device_id='dev-dedupe' AND task_type='reboot' AND status='pending'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            (g, r)
        };
        assert_eq!(get_count, 2);
        assert_eq!(reboot_count, 2);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn record_fault_deduplicates_recent_identical_entries() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-fault-dedupe-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        db.record_fault("dev-1", "cwmp", "9005", "Invalid parameter name", "d1")
            .unwrap();
        db.record_fault("dev-1", "cwmp", "9005", "Invalid parameter name", "d2")
            .unwrap();
        db.record_fault("dev-1", "cwmp", "9005", "Invalid parameter name [X]", "d3")
            .unwrap();
        let count: i64 = {
            let conn = db.conn();
            conn.query_row("SELECT COUNT(*) FROM faults", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count, 2);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn maintenance_cleans_orphans_and_prunes_faults() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-maint-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        {
            let conn = db.conn();
            let legacy_indexes: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='index' \
                     AND name IN ('idx_device_params_dev','idx_device_params_path')",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(legacy_indexes, 0);
            conn.execute_batch(
                "INSERT INTO faults (id, device_id, channel, code, message, detail, created_at)
                 VALUES ('old-1','dev-maint','cwmp','9005','old','', '2020-01-01T00:00:00Z');
                 INSERT INTO faults (id, device_id, channel, code, message, detail, created_at)
                 VALUES ('new-1','dev-maint','cwmp','9002','n1','', '2026-12-18T10:00:00Z'),
                        ('new-2','dev-maint','cwmp','9002','n2','', '2026-12-18T10:01:00Z'),
                        ('new-3','dev-maint','cwmp','9002','n3','', '2026-12-18T10:02:00Z'),
                        ('new-4','dev-maint','cwmp','9002','n4','', '2026-12-18T10:03:00Z');",
            )
            .unwrap();
        }
        assert_eq!(db.prune_faults(30, 2).unwrap(), 3);
        let remaining: i64 = {
            let conn = db.conn();
            conn.query_row("SELECT COUNT(*) FROM faults", [], |r| r.get(0)).unwrap()
        };
        assert_eq!(remaining, 2);

        db.upsert_device_inform(&sample_device("dev-maint"), &HashMap::new())
            .unwrap();
        {
            let conn = db.conn();
            conn.execute_batch(
                "INSERT INTO settings (key, value) VALUES
                    ('test_attr::dev-maint', '{}'),
                    ('test_attr::dev-orphan', '{}'),
                    ('plain_setting', 'keep');",
            )
            .unwrap();
        }
        assert_eq!(db.cleanup_orphan_device_settings().unwrap(), 1);
        db.delete_device("dev-maint").unwrap();
        let (remain_ok, plain): (i64, i64) = {
            let conn = db.conn();
            let a = conn
                .query_row(
                    "SELECT COUNT(*) FROM settings WHERE key LIKE 'test_attr::%'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            let p = conn
                .query_row(
                    "SELECT COUNT(*) FROM settings WHERE key='plain_setting'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            (a, p)
        };
        assert_eq!(remain_ok, 0);
        assert_eq!(plain, 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn task_cancel_and_clear_work() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-cancel-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        db.upsert_device_inform(&sample_device("dev-cancel"), &HashMap::new())
            .unwrap();
        let t1 = db
            .enqueue_task("dev-cancel", "reboot", &serde_json::json!({}))
            .unwrap();
        let t2 = db
            .enqueue_task("dev-cancel", "get_params", &serde_json::json!({ "paths": ["InternetGatewayDevice."] }))
            .unwrap();
        let t3 = db
            .enqueue_task("dev-cancel", "factory_reset", &serde_json::json!({}))
            .unwrap();

        assert!(db.cancel_task(&t1).unwrap());
        assert!(!db.cancel_task(&t1).unwrap());
        let status_t1: String = {
            let conn = db.conn();
            conn.query_row("SELECT status FROM tasks WHERE id = ?1", params![t1], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(status_t1, "cancelled");

        assert_eq!(db.cancel_pending_tasks("dev-cancel").unwrap(), 2);
        let status_t3: String = {
            let conn = db.conn();
            conn.query_row("SELECT status FROM tasks WHERE id = ?1", params![t3], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(status_t3, "cancelled");
        let counts = db.task_status_counts().unwrap();
        assert_eq!(counts.get("cancelled").copied().unwrap_or(0), 3);
        // t2 is guaranteed to be cancelled too.
        let status_t2: String = {
            let conn = db.conn();
            conn.query_row("SELECT status FROM tasks WHERE id = ?1", params![t2], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(status_t2, "cancelled");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn waiting_transfer_tasks_time_out() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-transfer-timeout-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        db.upsert_device_inform(&sample_device("dev-xfer"), &HashMap::new())
            .unwrap();
        let tid = db
            .enqueue_task("dev-xfer", "download", &serde_json::json!({ "url": "http://example/fw" }))
            .unwrap();
        let claimed = db.pop_next_pending_task("dev-xfer").unwrap().unwrap();
        assert_eq!(claimed.id, tid);
        db.record_task_result(&tid, "waiting_transfer", "Download accepted")
            .unwrap();
        {
            let conn = db.conn();
            conn.execute(
                "UPDATE tasks SET updated_at = ?1 WHERE id = ?2",
                params![now_after(-3600), tid],
            )
            .unwrap();
        }
        let changed = db.timeout_pending_transfers(1800).unwrap();
        assert_eq!(changed, 1);
        let (status, result): (String, String) = {
            let conn = db.conn();
            conn.query_row(
                "SELECT status, result FROM tasks WHERE id = ?1",
                params![tid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(status, "failed");
        assert!(result.contains("TransferComplete"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn existing_task_table_is_migrated_idempotently() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-migrate-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE devices (
                    id TEXT PRIMARY KEY,
                    oui TEXT NOT NULL DEFAULT '',
                    manufacturer TEXT NOT NULL DEFAULT '',
                    product_class TEXT NOT NULL DEFAULT '',
                    model_name TEXT NOT NULL DEFAULT '',
                    serial_number TEXT NOT NULL DEFAULT '',
                    software_version TEXT NOT NULL DEFAULT '',
                    hardware_version TEXT NOT NULL DEFAULT '',
                    data_model TEXT NOT NULL DEFAULT 'TR-098',
                    vendor_profile TEXT NOT NULL DEFAULT 'generic',
                    connection_request_url TEXT NOT NULL DEFAULT '',
                    connection_request_user TEXT NOT NULL DEFAULT '',
                    connection_request_pass TEXT NOT NULL DEFAULT '',
                    ip_address TEXT NOT NULL DEFAULT '',
                    last_inform TEXT NOT NULL DEFAULT '',
                    last_boot TEXT NOT NULL DEFAULT '',
                    inform_events TEXT NOT NULL DEFAULT '',
                    tags TEXT NOT NULL DEFAULT '[]',
                    rx_power REAL, tx_power REAL, temperature REAL,
                    pon_mode TEXT NOT NULL DEFAULT '', pon_mac TEXT NOT NULL DEFAULT '',
                    wlan_ssid TEXT NOT NULL DEFAULT '', wlan_password TEXT NOT NULL DEFAULT '',
                    pppoe_username TEXT NOT NULL DEFAULT '', pppoe_ip TEXT NOT NULL DEFAULT '',
                    wan_mac TEXT NOT NULL DEFAULT '', vlan_id TEXT NOT NULL DEFAULT '',
                    active_devices INTEGER NOT NULL DEFAULT 0,
                    uptime_seconds INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL DEFAULT (datetime('now')),
                    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
                 );
                 CREATE TABLE tasks (
                    id TEXT PRIMARY KEY,
                    device_id TEXT NOT NULL,
                    task_type TEXT NOT NULL,
                    payload TEXT NOT NULL DEFAULT '{}',
                    status TEXT NOT NULL DEFAULT 'pending',
                    result TEXT NOT NULL DEFAULT '',
                    created_at TEXT NOT NULL DEFAULT (datetime('now')),
                    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
                 );",
            )
            .unwrap();
        }
        let db = Db::open(path.to_str().unwrap()).unwrap();
        db.upsert_device_inform(&sample_device("dev-migrate"), &HashMap::new())
            .unwrap();
        let tid = db
            .enqueue_task("dev-migrate", "reboot", &serde_json::json!({}))
            .unwrap();
        let claimed = db.pop_next_pending_task("dev-migrate").unwrap().unwrap();
        assert_eq!(claimed.id, tid);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn bulk_param_fetch_and_nbi_pagination_work() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-nbi-db-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        let mut dev_a = sample_device("dev-a");
        dev_a.pppoe_username = "b@isp".to_string();
        let mut dev_b = sample_device("dev-b");
        dev_b.pppoe_username = "a@isp".to_string();
        db.upsert_device_inform(&dev_a, &HashMap::new()).unwrap();
        db.upsert_device_inform(&dev_b, &HashMap::new()).unwrap();

        let mut params_a = HashMap::new();
        params_a.insert(
            "InternetGatewayDevice.DeviceInfo.SoftwareVersion".to_string(),
            ("V1".to_string(), "xsd:string".to_string()),
        );
        params_a.insert(
            "InternetGatewayDevice.DeviceInfo.HardwareVersion".to_string(),
            ("H1".to_string(), "xsd:string".to_string()),
        );
        db.upsert_device_inform(&dev_a, &params_a).unwrap();
        let mut params_b = HashMap::new();
        params_b.insert(
            "InternetGatewayDevice.DeviceInfo.SoftwareVersion".to_string(),
            ("V2".to_string(), "xsd:string".to_string()),
        );
        db.upsert_device_inform(&dev_b, &params_b).unwrap();

        let ids = vec!["dev-a".to_string(), "dev-b".to_string()];
        let grouped = db.get_device_params_for_devices(&ids).unwrap();
        assert_eq!(grouped["dev-a"].len(), 2);
        assert_eq!(grouped["dev-b"].len(), 1);

        let maps = db.get_device_param_maps(&ids).unwrap();
        assert_eq!(
            maps["dev-b"]
                .get("InternetGatewayDevice.DeviceInfo.SoftwareVersion")
                .map(String::as_str),
            Some("V2")
        );

        let exact = db
            .get_device_params_for_devices_filtered(
                &ids,
                &[ParamPathFilter::Prefix(
                    "InternetGatewayDevice.DeviceInfo.SoftwareVersion".to_string(),
                )],
            )
            .unwrap();
        assert_eq!(exact["dev-a"].len(), 1);
        assert_eq!(exact["dev-b"].len(), 1);

        let subtree = db
            .get_device_params_for_devices_filtered(
                &[ids[0].clone()],
                &[ParamPathFilter::Prefix(
                    "InternetGatewayDevice.DeviceInfo".to_string(),
                )],
            )
            .unwrap();
        assert_eq!(subtree["dev-a"].len(), 2);

        let filtered_page = db
            .list_devices_nbi_filtered(
                "id = ?",
                &[SqlValue::Text("dev-b".to_string())],
                0,
                10,
            )
            .unwrap();
        assert_eq!(filtered_page.1, 1);
        assert_eq!(filtered_page.0[0].id, "dev-b");

        let (page, total) = db.list_devices_nbi_page(0, 1).unwrap();
        assert_eq!(total, 2);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, "dev-b");
        let (rest, total) = db.list_devices_nbi_page(1, 10).unwrap();
        assert_eq!(total, 2);
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].id, "dev-a");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn device_list_search_matches_tags() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-tag-search-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        let mut tagged = sample_device("dev-tagged");
        tagged.serial_number = "SN001".into();
        tagged.tags = vec!["Pelanggan VIP".into(), "Prioritas".into()];
        let mut untagged = sample_device("dev-untagged");
        untagged.serial_number = "SN002".into();
        db.upsert_device_inform(&tagged, &HashMap::new()).unwrap();
        db.upsert_device_inform(&untagged, &HashMap::new()).unwrap();

        let query = DeviceListQuery {
            q: Some("vip".into()),
            ..Default::default()
        };
        let page = db.list_devices_page(&query).unwrap();
        assert_eq!(page.page.total, 1);
        assert_eq!(page.page.items[0].id, "dev-tagged");

        let query = DeviceListQuery {
            q: Some("prioritas".into()),
            ..Default::default()
        };
        let page = db.list_devices_page(&query).unwrap();
        assert_eq!(page.page.total, 1);
        assert_eq!(page.page.items[0].id, "dev-tagged");

        let query = DeviceListQuery {
            q: Some("tidak-ada".into()),
            ..Default::default()
        };
        let page = db.list_devices_page(&query).unwrap();
        assert_eq!(page.page.total, 0);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn stale_running_task_is_timed_out() {
        let path = std::env::temp_dir().join(format!(
            "rust-acs-timeout-test-{}-{}.db",
            std::process::id(),
            now_rfc3339().replace(':', "-")
        ));
        let db = Db::open(path.to_str().unwrap()).unwrap();
        db.upsert_device_inform(&sample_device("dev-timeout"), &HashMap::new())
            .unwrap();
        let tid = db
            .enqueue_task("dev-timeout", "reboot", &serde_json::json!({}))
            .unwrap();
        let claimed = db.pop_next_pending_task("dev-timeout").unwrap().unwrap();
        assert_eq!(claimed.id, tid);

        {
            let conn = db.conn();
            conn.execute(
                "UPDATE tasks SET claimed_at = ?1 WHERE id = ?2",
                params![now_after(-600), tid],
            )
            .unwrap();
        }
        let changed = db.timeout_stale_tasks(120).unwrap();
        assert_eq!(changed, 1);
        let status: String = {
            let conn = db.conn();
            conn.query_row("SELECT status FROM tasks WHERE id = ?1", params![tid], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(status, "pending");
        let _ = std::fs::remove_file(path);
    }
}
