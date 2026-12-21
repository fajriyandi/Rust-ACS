use crate::cwmp;
use crate::db::{AcsFileRecord, Db, DeviceRecord, PresetRecord};
use crate::vendor::VendorEngine;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::IntoResponse,
    routing::{delete, get, post, put},
    Json, Router,
};
use base64::Engine as _;
use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use tower_http::cors::CorsLayer;

#[derive(Clone)]
#[allow(dead_code)]
pub struct NbiState {
    pub db: Db,
    pub vendor: VendorEngine,
}

#[derive(Deserialize)]
#[allow(dead_code)]
pub struct NbiQuery {
    pub query: Option<String>,
    pub limit: Option<usize>,
    pub skip: Option<usize>,
    pub projection: Option<String>,
    pub connection_request: Option<String>,
}

/// GenieACS-Compatible NBI Router (Default Port 7557)
pub fn nbi_router(state: NbiState) -> Router {
    let max_upload_bytes: usize = std::env::var("ACS_FILE_MAX_BYTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(|v: usize| v.clamp(1024 * 1024, 1024 * 1024 * 1024))
        .unwrap_or(128 * 1024 * 1024);
    Router::new()
        .route("/devices", get(nbi_list_devices))
        .route("/devices/", get(nbi_list_devices))
        .route("/devices/{id}", delete(nbi_delete_device))
        .route("/devices/{id}/tasks", post(nbi_create_task))
        .route("/devices/{id}/tags/{tag}", post(nbi_add_tag).delete(nbi_delete_tag))
        .route("/tasks", get(nbi_list_tasks))
        .route("/tasks/{id}", delete(nbi_delete_task))
        .route("/faults", get(nbi_list_faults))
        .route("/faults/{id}", delete(nbi_delete_fault))
        .route("/presets", get(nbi_list_presets))
        .route("/presets/{id}", put(nbi_put_preset).delete(nbi_delete_preset))
        .route("/provisions", get(nbi_list_provisions))
        .route("/provisions/{id}", put(nbi_put_provision).delete(nbi_delete_provision))
        .route("/virtual_parameters", get(nbi_list_vparams))
        .route("/virtual_parameters/{id}", put(nbi_put_vparam).delete(nbi_delete_vparam))
        .route("/files", get(nbi_list_files))
        .route("/files/{id}", get(nbi_get_file).put(nbi_put_file).delete(nbi_delete_file))
        .layer(DefaultBodyLimit::max(max_upload_bytes))
        .layer(middleware::from_fn_with_state(state.clone(), require_nbi_auth))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

fn basic_auth_matches(headers: &HeaderMap, expected_user: &str, expected_pass: &str) -> bool {
    if expected_user.is_empty() && expected_pass.is_empty() {
        return false;
    }
    let Some(auth_header) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim())
    else {
        return false;
    };
    let Some(encoded) = auth_header
        .strip_prefix("Basic ")
        .or_else(|| auth_header.strip_prefix("basic "))
    else {
        return false;
    };
    let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(encoded.trim()) else {
        return false;
    };
    let Ok(text) = String::from_utf8(decoded) else {
        return false;
    };
    let Some((user, pass)) = text.split_once(':') else {
        return false;
    };
    crate::util::constant_time_eq(user, expected_user)
        & crate::util::constant_time_eq(pass, expected_pass)
}

async fn require_nbi_auth(
    State(st): State<NbiState>,
    req: Request,
    next: Next,
) -> impl IntoResponse {
    let settings = st
        .db
        .get_settings(&["nbi_auth_enabled", "nbi_auth_user", "nbi_auth_pass"])
        .unwrap_or_default();
    let enabled = settings
        .get("nbi_auth_enabled")
        .map(|v| v == "true")
        .unwrap_or(false);
    if enabled {
        let user = settings.get("nbi_auth_user").cloned().unwrap_or_default();
        let pass = settings.get("nbi_auth_pass").cloned().unwrap_or_default();
        if !basic_auth_matches(req.headers(), &user, &pass) {
            return (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Basic realm=\"TR-069 NBI\"")],
                Json(serde_json::json!({ "error": "Unauthorized — NBI authentication required" })),
            )
                .into_response();
        }
    }
    next.run(req).await
}

fn vp_leaf(v: Value) -> Value {
    serde_json::json!({ "_value": v, "_type": "xsd:string" })
}

fn insert_nested(
    root: &mut Map<String, Value>,
    path: &str,
    val: &str,
    ptype: &str,
    writable: bool,
) {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() {
        return;
    }
    let mut cur = root;
    for part in &parts[..parts.len() - 1] {
        let entry = cur
            .entry((*part).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        cur = entry.as_object_mut().unwrap();
    }
    let leaf_key = parts.last().unwrap().to_string();
    cur.insert(
        leaf_key,
        serde_json::json!({ "_value": val, "_type": ptype, "_writable": writable }),
    );
}

fn find_param_from_slice(
    params: &[(String, String, String, bool)],
    contains: &str,
    suffix: &str,
) -> String {
    params
        .iter()
        .find(|(p, _, _, _)| p.contains(contains) && p.ends_with(suffix))
        .map(|(_, v, _, _)| v.trim().to_string())
        .unwrap_or_default()
}

fn find_param_from_map(map: &HashMap<String, String>, contains: &str, suffix: &str) -> String {
    map.iter()
        .find(|(p, _)| p.contains(contains) && p.ends_with(suffix))
        .map(|(_, v)| v.trim().to_string())
        .unwrap_or_default()
}

fn native_serial(serial: &str, pon_mode: &str) -> String {
    let s = serial.trim();
    if s.is_empty() {
        return String::new();
    }
    let is_hex = !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit());
    if !is_hex || s.to_ascii_lowercase().contains("40ee15") || pon_mode.to_ascii_uppercase().contains("EPON") {
        return s.to_string();
    }
    if s.len() <= 8 {
        return s.to_string();
    }
    let hex_part = &s[..8];
    let mut bytes = Vec::new();
    let mut ok = true;
    for i in (0..hex_part.len()).step_by(2) {
        match u8::from_str_radix(&hex_part[i..i + 2], 16) {
            Ok(b) => bytes.push(b),
            Err(_) => {
                ok = false;
                break;
            }
        }
    }
    if ok {
        match String::from_utf8(bytes) {
            Ok(text) => format!("{}{}", text, &s[8..]),
            Err(_) => s.to_string(),
        }
    } else {
        s.to_string()
    }
}

fn format_duration_dhms(seconds: i64) -> String {
    if seconds <= 0 {
        return "0d 00:00:00".to_string();
    }
    let days = seconds / 86400;
    let rem = seconds % 86400;
    let hours = rem / 3600;
    let mins = (rem % 3600) / 60;
    let secs = rem % 60;
    format!("{}d {:02}:{:02}:{:02}", days, hours, mins, secs)
}

fn put_vp(vp: &mut Map<String, Value>, name: &str, value: String) {
    if !value.is_empty() {
        vp.insert(name.to_string(), vp_leaf(Value::String(value)));
    }
}

fn build_virtual_params(
    d: &DeviceRecord,
    params: &[(String, String, String, bool)],
) -> Map<String, Value> {
    let mut vp = Map::new();
    if let Some(rx) = d.rx_power {
        vp.insert("RXPower".into(), vp_leaf(Value::String(format!("{:.2}", rx))));
        vp.insert("redaman".into(), vp_leaf(Value::String(format!("{:.2}", rx))));
    }
    if let Some(tx) = d.tx_power {
        vp.insert("TXPower".into(), vp_leaf(Value::String(format!("{:.2}", tx))));
    }
    if let Some(t) = d.temperature {
        vp.insert("temp".into(), vp_leaf(Value::String(format!("{:.1}", t))));
        vp.insert("gettemp".into(), vp_leaf(Value::String(format!("{:.1}", t))));
    }
    put_vp(&mut vp, "WlanSSID", d.wlan_ssid.clone());
    put_vp(&mut vp, "WlanPassword", d.wlan_password.clone());
    put_vp(&mut vp, "pppoeUsername", d.pppoe_username.clone());
    put_vp(&mut vp, "pppUsername", d.pppoe_username.clone());
    put_vp(&mut vp, "pppoeUsername2", d.pppoe_username.clone());
    put_vp(&mut vp, "pppoeIP", d.pppoe_ip.clone());
    put_vp(&mut vp, "pppIP", d.pppoe_ip.clone());
    put_vp(&mut vp, "WanIP", d.pppoe_ip.clone());
    put_vp(&mut vp, "VlanID", d.vlan_id.clone());
    put_vp(&mut vp, "vlan", d.vlan_id.clone());
    put_vp(&mut vp, "PonMode", d.pon_mode.clone());
    put_vp(&mut vp, "getponmode", d.pon_mode.clone());
    put_vp(&mut vp, "softwareVersion", d.software_version.clone());
    put_vp(&mut vp, "hardwareVersion", d.hardware_version.clone());
    vp.insert("activedevices".into(), vp_leaf(Value::Number(d.active_devices.into())));
    vp.insert("userconnected".into(), vp_leaf(Value::Number(d.active_devices.into())));
    vp.insert("uptimeDevice".into(), vp_leaf(Value::Number(d.uptime_seconds.into())));
    vp.insert("uptime".into(), vp_leaf(Value::Number(d.uptime_seconds.into())));
    put_vp(&mut vp, "MacAddress", d.wan_mac.clone());
    put_vp(&mut vp, "IPTR069", d.ip_address.clone());
    let pppoe_mac = {
        let value = find_param_from_slice(params, "WANPPPConnection.", ".MACAddress");
        if value.is_empty() { d.wan_mac.clone() } else { value }
    };
    put_vp(&mut vp, "pppoeMac", pppoe_mac.clone());
    let pon_mac = if d.manufacturer.eq_ignore_ascii_case("ZIONCOM") {
        pppoe_mac
    } else {
        let cu = find_param_from_slice(params, "DeviceInfo.X_CU_SerialNumber", "");
        if !cu.is_empty() {
            cu
        } else {
            let lan = find_param_from_slice(params, "LANHostConfigManagement.MACAddress", "");
            if lan.is_empty() { d.wan_mac.clone() } else { lan }
        }
    };
    put_vp(&mut vp, "PonMac", pon_mac);
    put_vp(&mut vp, "getSerialNumber", native_serial(&d.serial_number, &d.pon_mode));
    put_vp(&mut vp, "getdeviceuptime", format_duration_dhms(d.uptime_seconds));
    let ppp_uptime = {
        let value = find_param_from_slice(params, "WANPPPConnection.", ".Uptime");
        value
            .parse::<i64>()
            .ok()
            .filter(|v| *v > 0)
            .unwrap_or(d.uptime_seconds)
    };
    put_vp(&mut vp, "getpppuptime", format_duration_dhms(ppp_uptime));
    put_vp(&mut vp, "pppoePassword", find_param_from_slice(params, "WANPPPConnection.", ".Password"));
    vp
}

fn device_to_genie_json(
    d: &DeviceRecord,
    params: &[(String, String, String, bool)],
) -> Value {
    let mut obj = Map::new();
    obj.insert("_id".into(), Value::String(d.id.clone()));
    obj.insert("_lastInform".into(), Value::String(d.last_inform.clone()));
    obj.insert(
        "_tags".into(),
        Value::Array(d.tags.iter().cloned().map(Value::String).collect()),
    );
    obj.insert(
        "_deviceId".into(),
        serde_json::json!({
            "_Manufacturer": d.manufacturer,
            "_OUI": d.oui,
            "_ProductClass": d.product_class,
            "_SerialNumber": d.serial_number
        }),
    );

    // GenieACS-compatible VirtualParameters block (native mapping for the
    // scripts imported from GenieACS, without executing JS).
    let vp = build_virtual_params(d, params);
    obj.insert("VirtualParameters".into(), Value::Object(vp));

    for (p, v, t, w) in params {
        insert_nested(&mut obj, p, v, t, *w);
    }

    Value::Object(obj)
}

fn build_nbi_regex(raw: &str, extra_options: &str) -> Option<regex::Regex> {
    let trimmed = raw.trim();
    let (pattern, literal_flags) = if trimmed.starts_with('/') {
        if let Some(last) = trimmed.rfind('/') {
            if last > 0 {
                (&trimmed[1..last], &trimmed[last + 1..])
            } else {
                (trimmed, "")
            }
        } else {
            (trimmed, "")
        }
    } else {
        (trimmed, "")
    };

    let flags = format!("{literal_flags}{extra_options}").to_ascii_lowercase();
    let cache_key = format!("{pattern}\0{flags}");

    static REGEX_CACHE: OnceLock<Mutex<HashMap<String, Option<regex::Regex>>>> = OnceLock::new();
    let cache = REGEX_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(found) = guard.get(&cache_key) {
            return found.clone();
        }
    }

    let mut builder = RegexBuilder::new(pattern);
    if flags.contains('i') {
        builder.case_insensitive(true);
    }
    if flags.contains('m') {
        builder.multi_line(true);
    }
    if flags.contains('s') {
        builder.dot_matches_new_line(true);
    }
    let built = builder.build().ok();
    if let Ok(mut guard) = cache.lock() {
        guard.insert(cache_key, built.clone());
    }
    built
}

fn is_regex_literal(s: &str) -> bool {
    if !s.starts_with('/') {
        return false;
    }
    match s.rfind('/') {
        Some(last) if last > 0 => s[last + 1..].chars().all(|c| c.is_ascii_alphabetic()),
        _ => false,
    }
}

fn compare_nbi_value(value: &str, bound: &Value) -> Option<Ordering> {
    match bound {
        Value::Number(n) => {
            let b = n.as_f64()?;
            let a = value.trim().parse::<f64>().ok()?;
            a.partial_cmp(&b)
        }
        Value::String(s) => Some(value.cmp(s.as_str())),
        Value::Bool(b) => Some(value.to_ascii_lowercase().cmp(&b.to_string())),
        _ => None,
    }
}

fn matches_nbi_condition(values: &[String], cond: &Value) -> bool {
    match cond {
        Value::Object(ops) => {
            if ops.is_empty() {
                return false;
            }
            let options = ops.get("$options").and_then(|v| v.as_str()).unwrap_or("");
            for (op, operand) in ops {
                match op.as_str() {
                    "$options" => {}
                    "$regex" => {
                        let Some(raw) = operand.as_str() else { return false };
                        let Some(re) = build_nbi_regex(raw, options) else { return false };
                        if !values.iter().any(|v| re.is_match(v)) {
                            return false;
                        }
                    }
                    "$gt" => {
                        if !values.iter().any(|v| compare_nbi_value(v, operand) == Some(Ordering::Greater)) {
                            return false;
                        }
                    }
                    "$gte" => {
                        if !values.iter().any(|v| {
                            matches!(compare_nbi_value(v, operand), Some(Ordering::Greater | Ordering::Equal))
                        }) {
                            return false;
                        }
                    }
                    "$lt" => {
                        if !values.iter().any(|v| compare_nbi_value(v, operand) == Some(Ordering::Less)) {
                            return false;
                        }
                    }
                    "$lte" => {
                        if !values.iter().any(|v| {
                            matches!(compare_nbi_value(v, operand), Some(Ordering::Less | Ordering::Equal))
                        }) {
                            return false;
                        }
                    }
                    "$ne" => {
                        if matches_nbi_condition(values, operand) {
                            return false;
                        }
                    }
                    "$not" => {
                        if matches_nbi_condition(values, operand) {
                            return false;
                        }
                    }
                    "$in" => {
                        let Some(items) = operand.as_array() else { return false };
                        if !items.iter().any(|item| matches_nbi_condition(values, item)) {
                            return false;
                        }
                    }
                    "$nin" => {
                        let Some(items) = operand.as_array() else { return false };
                        if items.iter().any(|item| matches_nbi_condition(values, item)) {
                            return false;
                        }
                    }
                    "$all" => {
                        let Some(items) = operand.as_array() else { return false };
                        if !items.iter().all(|item| matches_nbi_condition(values, item)) {
                            return false;
                        }
                    }
                    "$exists" => {
                        let exists = operand.as_bool().unwrap_or(true);
                        if exists != !values.is_empty() {
                            return false;
                        }
                    }
                    _ => return false,
                }
            }
            true
        }
        Value::String(s) => {
            if is_regex_literal(s) {
                let Some(re) = build_nbi_regex(s, "") else { return false };
                values.iter().any(|v| re.is_match(v))
            } else {
                values.iter().any(|v| v == s)
            }
        }
        Value::Number(n) => {
            let want = n.to_string();
            values.iter().any(|v| v == &want)
        }
        Value::Bool(b) => {
            let want = b.to_string();
            values.iter().any(|v| v.eq_ignore_ascii_case(&want))
        }
        Value::Null => values.is_empty(),
        Value::Array(items) => items.iter().any(|item| matches_nbi_condition(values, item)),
    }
}

fn nonempty_values(value: &str) -> Vec<String> {
    if value.is_empty() {
        Vec::new()
    } else {
        vec![value.to_string()]
    }
}

fn field_values_for_nbi(
    d: &DeviceRecord,
    db: &Db,
    params_cache: &mut Option<HashMap<String, String>>,
    path: &str,
) -> Vec<String> {
    let num_values = |value: Option<f64>, digits: usize| -> Vec<String> {
        value
            .map(|v| vec![format!("{v:.digits$}")])
            .unwrap_or_default()
    };

    match path {
        "_id" => vec![d.id.clone()],
        "_lastInform" => nonempty_values(&d.last_inform),
        "_tags" => d.tags.clone(),
        "_deviceId._SerialNumber" => nonempty_values(&d.serial_number),
        "_deviceId._OUI" => nonempty_values(&d.oui),
        "_deviceId._Manufacturer" => nonempty_values(&d.manufacturer),
        "_deviceId._ProductClass" => nonempty_values(&d.product_class),
        _ => {
            if let Some(rest) = path.strip_prefix("VirtualParameters.") {
                let mapped = match rest {
                    "RXPower" | "redaman" => num_values(d.rx_power, 2),
                    "TXPower" => num_values(d.tx_power, 2),
                    "temp" | "gettemp" => num_values(d.temperature, 1),
                    "WlanSSID" | "getWlanPass24G-1" => nonempty_values(&d.wlan_ssid),
                    "WlanPassword" => nonempty_values(&d.wlan_password),
                    "IPTR069" => nonempty_values(&d.ip_address),
                    "PonMode" | "getponmode" => nonempty_values(&d.pon_mode),
                    "getSerialNumber" => {
                        nonempty_values(&native_serial(&d.serial_number, &d.pon_mode))
                    }
                    "getdeviceuptime" => {
                        if d.uptime_seconds > 0 {
                            vec![format_duration_dhms(d.uptime_seconds)]
                        } else {
                            Vec::new()
                        }
                    }
                    "getpppuptime" => {
                        let map = params_cache
                            .get_or_insert_with(|| db.get_device_params_map(&d.id).unwrap_or_default());
                        let ppp_uptime = find_param_from_map(map, "WANPPPConnection.", ".Uptime")
                            .parse::<i64>()
                            .ok()
                            .filter(|v| *v > 0)
                            .unwrap_or(d.uptime_seconds);
                        if ppp_uptime > 0 {
                            vec![format_duration_dhms(ppp_uptime)]
                        } else {
                            Vec::new()
                        }
                    }
                    "PonMac" => {
                        let map = params_cache
                            .get_or_insert_with(|| db.get_device_params_map(&d.id).unwrap_or_default());
                        let pppoe_mac = find_param_from_map(map, "WANPPPConnection.", ".MACAddress");
                        let pon_mac = if d.manufacturer.eq_ignore_ascii_case("ZIONCOM") {
                            if pppoe_mac.is_empty() { d.wan_mac.clone() } else { pppoe_mac }
                        } else {
                            let cu = find_param_from_map(map, "DeviceInfo.X_CU_SerialNumber", "");
                            if !cu.is_empty() {
                                cu
                            } else {
                                let lan = find_param_from_map(
                                    map,
                                    "LANHostConfigManagement.MACAddress",
                                    "",
                                );
                                if lan.is_empty() { d.wan_mac.clone() } else { lan }
                            }
                        };
                        nonempty_values(&pon_mac)
                    }
                    "pppoeMac" => {
                        let map = params_cache
                            .get_or_insert_with(|| db.get_device_params_map(&d.id).unwrap_or_default());
                        let pppoe_mac = find_param_from_map(map, "WANPPPConnection.", ".MACAddress");
                        if pppoe_mac.is_empty() {
                            nonempty_values(&d.wan_mac)
                        } else {
                            nonempty_values(&pppoe_mac)
                        }
                    }
                    "pppoePassword" => {
                        let map = params_cache
                            .get_or_insert_with(|| db.get_device_params_map(&d.id).unwrap_or_default());
                        nonempty_values(&find_param_from_map(map, "WANPPPConnection.", ".Password"))
                    }
                    "pppoeUsername" | "pppUsername" | "pppoeUsername2" => {
                        nonempty_values(&d.pppoe_username)
                    }
                    "pppoeIP" | "pppIP" | "WanIP" => nonempty_values(&d.pppoe_ip),
                    "VlanID" | "vlan" => nonempty_values(&d.vlan_id),
                    "activedevices" | "userconnected" => {
                        if d.active_devices > 0 { vec![d.active_devices.to_string()] } else { vec!["0".to_string()] }
                    }
                    "uptimeDevice" | "uptime" => {
                        if d.uptime_seconds > 0 { vec![d.uptime_seconds.to_string()] } else { Vec::new() }
                    }
                    "MacAddress" => nonempty_values(&d.wan_mac),
                    "softwareVersion" => nonempty_values(&d.software_version),
                    "hardwareVersion" => nonempty_values(&d.hardware_version),
                    _ => Vec::new(),
                };
                if !mapped.is_empty() {
                    return mapped;
                }
            }

            let lower = path.to_ascii_lowercase();
            let shortcut = if lower.ends_with(".serialnumber") || lower.ends_with("_serialnumber") {
                nonempty_values(&d.serial_number)
            } else if lower.ends_with(".manufacturer") {
                nonempty_values(&d.manufacturer)
            } else if lower.ends_with(".productclass") {
                nonempty_values(&d.product_class)
            } else if lower.ends_with(".modelname") {
                nonempty_values(&d.model_name)
            } else if lower.ends_with(".softwareversion") {
                nonempty_values(&d.software_version)
            } else if lower.ends_with(".hardwareversion") {
                nonempty_values(&d.hardware_version)
            } else if lower.ends_with(".connectionrequesturl") {
                nonempty_values(&d.connection_request_url)
            } else if lower.ends_with(".username")
                && (lower.contains("wanpppconnection") || lower.contains(".ppp.interface."))
            {
                nonempty_values(&d.pppoe_username)
            } else if lower.ends_with(".externalipaddress") || lower.ends_with(".localipaddress") {
                nonempty_values(&d.pppoe_ip)
            } else if lower.ends_with(".rxpower") {
                num_values(d.rx_power, 2)
            } else if lower.ends_with(".txpower") {
                num_values(d.tx_power, 2)
            } else if lower.ends_with(".ssid") {
                nonempty_values(&d.wlan_ssid)
            } else if lower.ends_with(".macaddress") {
                nonempty_values(&d.wan_mac)
            } else if lower.ends_with(".uptime") {
                if d.uptime_seconds > 0 { vec![d.uptime_seconds.to_string()] } else { Vec::new() }
            } else {
                Vec::new()
            };
            if !shortcut.is_empty() {
                return shortcut;
            }

            let map = params_cache.get_or_insert_with(|| {
                db.get_device_params_map(&d.id).unwrap_or_default()
            });
            map.get(path)
                .map(|v| nonempty_values(v))
                .unwrap_or_default()
        }
    }
}

fn matches_nbi_query(d: &DeviceRecord, db: &Db, q: &Value) -> bool {
    let Some(map) = q.as_object() else { return true };
    for (key, cond) in map {
        match key.as_str() {
            "$or" => {
                let Some(items) = cond.as_array() else { return false };
                if !items.iter().any(|item| matches_nbi_query(d, db, item)) {
                    return false;
                }
            }
            "$and" => {
                let Some(items) = cond.as_array() else { return false };
                if !items.iter().all(|item| matches_nbi_query(d, db, item)) {
                    return false;
                }
            }
            "$nor" => {
                let Some(items) = cond.as_array() else { return false };
                if items.iter().any(|item| matches_nbi_query(d, db, item)) {
                    return false;
                }
            }
            _ => {
                let mut params_cache = None;
                let values = field_values_for_nbi(d, db, &mut params_cache, key);
                if !matches_nbi_condition(&values, cond) {
                    return false;
                }
            }
        }
    }
    true
}

async fn nbi_list_devices(
    State(st): State<NbiState>,
    Query(q): Query<NbiQuery>,
) -> impl IntoResponse {
    let query_val: Option<Value> = q.query.as_deref().and_then(|s| serde_json::from_str(s).ok());
    let all = st.db.list_devices(None).unwrap_or_default();
    let filtered: Vec<DeviceRecord> = all
        .into_iter()
        .filter(|d| query_val.as_ref().map(|qv| matches_nbi_query(d, &st.db, qv)).unwrap_or(true))
        .collect();
    let total = filtered.len();
    let skip = q.skip.unwrap_or(0);
    // GenieACS compatible: no default cap unless `limit` is explicitly requested.
    let limit = q.limit.unwrap_or(usize::MAX);

    let projections: Option<Vec<String>> = q.projection.as_deref().map(|raw| {
        raw.split(',')
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect()
    });
    let metadata_only = projections
        .as_ref()
        .map(|paths| {
            paths.iter().all(|path| {
                path.starts_with('_') || path == "VirtualParameters" || path.starts_with("VirtualParameters.")
            })
        })
        .unwrap_or(false);

    let out: Vec<Value> = filtered
        .into_iter()
        .skip(skip)
        .take(limit)
        .map(|d| {
            if metadata_only {
                let paths = projections.as_ref().unwrap();
                let mut obj = Map::new();
                obj.insert("_id".into(), Value::String(d.id.clone()));
                let mut wants_virtual_params = false;
                for path in paths {
                    match path.as_str() {
                        "_lastInform" => {
                            obj.insert("_lastInform".into(), Value::String(d.last_inform.clone()));
                        }
                        "_tags" => {
                            obj.insert(
                                "_tags".into(),
                                Value::Array(d.tags.iter().cloned().map(Value::String).collect()),
                            );
                        }
                        "_deviceId" => {
                            obj.insert(
                                "_deviceId".into(),
                                serde_json::json!({
                                    "_Manufacturer": d.manufacturer,
                                    "_OUI": d.oui,
                                    "_ProductClass": d.product_class,
                                    "_SerialNumber": d.serial_number
                                }),
                            );
                        }
                        "VirtualParameters" => wants_virtual_params = true,
                        other if other.starts_with("VirtualParameters.") => wants_virtual_params = true,
                        _ => {}
                    }
                }
                if wants_virtual_params {
                    let plist: Vec<(String, String, String, bool)> = st
                        .db
                        .get_device_params_list(&d.id)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|p| (p.path, p.value, p.param_type, p.writable))
                        .collect();
                    let full = device_to_genie_json(&d, &plist);
                    if let Some(vp) = full.get("VirtualParameters") {
                        obj.insert("VirtualParameters".into(), vp.clone());
                    }
                }
                return Value::Object(obj);
            }

            let plist: Vec<(String, String, String, bool)> = st
                .db
                .get_device_params_list(&d.id)
                .unwrap_or_default()
                .into_iter()
                .map(|p| (p.path, p.value, p.param_type, p.writable))
                .collect();
            device_to_genie_json(&d, &plist)
        })
        .collect();

    let mut headers = HeaderMap::new();
    headers.insert("Total", total.to_string().parse().unwrap());
    headers.insert("X-Total-Count", total.to_string().parse().unwrap());
    (StatusCode::OK, headers, Json(out))
}

async fn nbi_delete_device(State(st): State<NbiState>, Path(id): Path<String>) -> impl IntoResponse {
    let exists = st.db.get_device(&id).ok().flatten().is_some();
    if !exists {
        return StatusCode::NOT_FOUND;
    }
    let _ = st.db.delete_device(&id);
    StatusCode::OK
}

async fn nbi_create_task(
    State(st): State<NbiState>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(dev) = st.db.get_device(&id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Device not found" })),
        );
    };

    let name = body["name"].as_str().unwrap_or("");
    if name == "ping" {
        let summon = if q.contains_key("connection_request") {
            cwmp::summon_device(
                &dev.connection_request_url,
                &dev.connection_request_user,
                &dev.connection_request_pass,
            )
            .await
            .unwrap_or_else(|e| format!("Queued ({e})"))
        } else {
            "Queued".to_string()
        };
        return (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({
                "_id": "",
                "device": id,
                "name": name,
                "status": "queued",
                "summon": summon
            })),
        );
    }
    let (task_type, payload) = match name {
        "getParameterValues" => {
            let paths: Vec<String> = match body.get("parameterNames") {
                Some(Value::Array(arr)) => arr
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .filter(|s| !s.trim().is_empty())
                    .collect(),
                Some(Value::String(s)) if !s.trim().is_empty() => vec![s.clone()],
                _ => Vec::new(),
            };
            ("get_params", serde_json::json!({ "paths": paths }))
        }
        "refreshObject" => {
            let raw_obj = body["objectName"].as_str().unwrap_or("").trim();
            let obj = if raw_obj.is_empty() {
                if dev.data_model == "TR-181" { "Device." } else { "InternetGatewayDevice." }
            } else {
                raw_obj
            };
            ("get_params", serde_json::json!({ "paths": [obj] }))
        }
        "addObject" => {
            let obj = body["objectName"].as_str().unwrap_or("");
            ("add_object", serde_json::json!({ "object_name": obj }))
        }
        "deleteObject" => {
            let obj = body["objectName"].as_str().unwrap_or("");
            ("delete_object", serde_json::json!({ "object_name": obj }))
        }
        "getParameterNames" => {
            let path = body["parameterPath"]
                .as_str()
                .or_else(|| body["parameterNames"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()))
                .or_else(|| body["objectName"].as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(if dev.data_model == "TR-181" { "Device." } else { "InternetGatewayDevice." });
            let next_level = body["nextLevel"]
                .as_bool()
                .or_else(|| body["nextLevel"].as_i64().map(|v| v != 0))
                .unwrap_or(true);
            (
                "get_names",
                serde_json::json!({ "path": path, "next_level": next_level }),
            )
        }
        "getParameterAttributes" => {
            let mut names: Vec<String> = Vec::new();
            if let Some(arr) = body["parameterNames"].as_array() {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        if !s.trim().is_empty() {
                            names.push(s.to_string());
                        }
                    }
                }
            } else if let Some(s) = body["parameterNames"].as_str() {
                if !s.trim().is_empty() {
                    names.push(s.to_string());
                }
            }
            ("get_attributes", serde_json::json!({ "names": names }))
        }
        "getRPCMethods" => ("get_rpc_methods", serde_json::json!({})),
        "scheduleInform" => {
            let delay = body["delaySeconds"]
                .as_u64()
                .or_else(|| body["delay_seconds"].as_u64())
                .unwrap_or(60)
                .clamp(1, 86400);
            ("schedule_inform", serde_json::json!({ "delay_seconds": delay }))
        }
        "scheduleDownload" => {
            let url = body["url"].as_str().unwrap_or("").trim();
            if url.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": "url firmware wajib diisi" })),
                );
            }
            let file_type = body["fileType"]
                .as_str()
                .or_else(|| body["file_type"].as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("1 Firmware Upgrade Image");
            let size = body["fileSize"]
                .as_u64()
                .or_else(|| body["size"].as_u64())
                .unwrap_or(0);
            let delay_seconds = body["delaySeconds"]
                .as_u64()
                .or_else(|| body["delay_seconds"].as_u64())
                .unwrap_or(60)
                .clamp(1, 86400);
            (
                "schedule_download",
                serde_json::json!({
                    "file_type": file_type,
                    "url": url,
                    "size": size,
                    "delay_seconds": delay_seconds
                }),
            )
        }
        "cancelTransfer" => {
            let key = body["commandKey"]
                .as_str()
                .or_else(|| body["command_key"].as_str())
                .unwrap_or("")
                .trim();
            if key.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": "commandKey wajib diisi" })),
                );
            }
            (
                "cancel_transfer",
                serde_json::json!({ "command_key": key }),
            )
        }
        "setParameterAttributes" => {
            let source = body["parameterAttributes"]
                .as_array()
                .or_else(|| body["parameterList"].as_array());
            let mut attrs: Vec<serde_json::Value> = Vec::new();
            if let Some(arr) = source {
                for item in arr {
                    let name = item["name"]
                        .as_str()
                        .or_else(|| item["Name"].as_str())
                        .unwrap_or("")
                        .trim();
                    if name.is_empty() {
                        continue;
                    }
                    let notification_change = item["notificationChange"]
                        .as_bool()
                        .or_else(|| item["NotificationChange"].as_bool())
                        .or_else(|| item["notification_change"].as_bool())
                        .unwrap_or(false);
                    let notification = item["notification"]
                        .as_i64()
                        .or_else(|| item["Notification"].as_i64())
                        .unwrap_or(0);
                    let access_list: Vec<String> = item["accessList"]
                        .as_array()
                        .or_else(|| item["AccessList"].as_array())
                        .or_else(|| item["access_list"].as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    attrs.push(serde_json::json!({
                        "name": name,
                        "notification_change": notification_change,
                        "notification": notification,
                        "access_list": access_list
                    }));
                }
            }
            ("set_attributes", serde_json::json!({ "attributes": attrs }))
        }
        "setParameterValues" => {
            // GenieACS format: parameterValues: [[name, value, type], ...]
            let mut list = Vec::new();
            if let Some(arr) = body["parameterValues"].as_array() {
                for item in arr {
                    if let Some(tuple) = item.as_array() {
                        let pname = tuple.first().and_then(|v| v.as_str()).unwrap_or("");
                        let pval = tuple
                            .get(1)
                            .map(|v| v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string()))
                            .unwrap_or_default();
                        let ptype = tuple.get(2).and_then(|v| v.as_str()).unwrap_or("xsd:string");
                        if !pname.is_empty() {
                            list.push(serde_json::json!({ "name": pname, "value": pval, "type": ptype }));
                        }
                    }
                }
            }
            ("set_params", serde_json::json!({ "params": list }))
        }
        "reboot" => ("reboot", serde_json::json!({})),
        "factoryReset" => ("factory_reset", serde_json::json!({})),
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": format!("Unsupported GenieACS task: {}", name) })),
            );
        }
    };

    let tid = match st.db.enqueue_task(&id, task_type, &payload) {
        Ok(tid) => tid,
        Err(e) => {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(serde_json::json!({ "error": e.to_string() })),
            );
        }
    };
    if q.contains_key("connection_request") {
        let _ = cwmp::summon_device(
            &dev.connection_request_url,
            &dev.connection_request_user,
            &dev.connection_request_pass,
        )
        .await;
    }

    (
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "_id": tid,
            "device": id,
            "name": name,
            "status": "queued"
        })),
    )
}

async fn nbi_add_tag(
    State(st): State<NbiState>,
    Path((id, tag)): Path<(String, String)>,
) -> impl IntoResponse {
    if let Ok(Some(mut d)) = st.db.get_device(&id) {
        if !d.tags.contains(&tag) {
            d.tags.push(tag);
            let _ = st.db.update_device_tags(&id, &d.tags);
        }
        return StatusCode::OK;
    }
    StatusCode::NOT_FOUND
}

async fn nbi_delete_tag(
    State(st): State<NbiState>,
    Path((id, tag)): Path<(String, String)>,
) -> impl IntoResponse {
    if let Ok(Some(mut d)) = st.db.get_device(&id) {
        d.tags.retain(|t| t != &tag);
        let _ = st.db.update_device_tags(&id, &d.tags);
        return StatusCode::OK;
    }
    StatusCode::NOT_FOUND
}

async fn nbi_list_tasks(State(st): State<NbiState>) -> impl IntoResponse {
    let tasks = st.db.list_tasks(None).unwrap_or_default();
    let out: Vec<Value> = tasks
        .into_iter()
        .map(|t| {
            let name = match t.task_type.as_str() {
                "get_params" => "getParameterValues",
                "get_names" => "getParameterNames",
                "get_attributes" => "getParameterAttributes",
                "set_attributes" => "setParameterAttributes",
                "get_rpc_methods" => "getRPCMethods",
                "schedule_inform" => "scheduleInform",
                "schedule_download" => "scheduleDownload",
                "cancel_transfer" => "cancelTransfer",
                "set_params" => "setParameterValues",
                "add_object" => "addObject",
                "delete_object" => "deleteObject",
                "download" => "download",
                "reboot" => "reboot",
                "factory_reset" => "factoryReset",
                other => other,
            };
            serde_json::json!({
                "_id": t.id,
                "id": t.id,
                "device": t.device_id,
                "device_id": t.device_id,
                "name": name,
                "task_type": t.task_type,
                "status": t.status,
                "timestamp": t.created_at,
                "created_at": t.created_at,
                "result": t.result,
                "payload": t.payload,
            })
        })
        .collect();
    Json(out)
}

async fn nbi_delete_task(State(st): State<NbiState>, Path(id): Path<String>) -> impl IntoResponse {
    let _ = st.db.delete_task(&id);
    StatusCode::OK
}

async fn nbi_list_faults(State(st): State<NbiState>) -> impl IntoResponse {
    Json(st.db.list_faults().unwrap_or_default())
}

async fn nbi_delete_fault(State(st): State<NbiState>, Path(id): Path<String>) -> impl IntoResponse {
    let _ = st.db.delete_fault(&id);
    StatusCode::OK
}

async fn nbi_list_presets(State(st): State<NbiState>) -> impl IntoResponse {
    Json(st.db.list_presets().unwrap_or_default())
}

async fn nbi_put_preset(
    State(st): State<NbiState>,
    Path(id): Path<String>,
    Json(mut body): Json<Value>,
) -> impl IntoResponse {
    let p = PresetRecord {
        id,
        channel: body["channel"].as_str().unwrap_or("").to_string(),
        weight: body["weight"].as_i64().unwrap_or(0),
        precondition: body["precondition"].as_str().unwrap_or("").to_string(),
        events: body.get_mut("events").map(|v| v.take()).unwrap_or_else(|| serde_json::json!({})),
        configurations: body.get_mut("configurations").map(|v| v.take()).unwrap_or_else(|| serde_json::json!([])),
    };
    let _ = st.db.upsert_preset(&p);
    StatusCode::OK
}

async fn nbi_delete_preset(State(st): State<NbiState>, Path(id): Path<String>) -> impl IntoResponse {
    let _ = st.db.delete_preset(&id);
    StatusCode::OK
}

async fn nbi_list_provisions(State(st): State<NbiState>) -> impl IntoResponse {
    Json(st.db.list_provisions().unwrap_or_default())
}

async fn nbi_put_provision(
    State(st): State<NbiState>,
    Path(id): Path<String>,
    body: String,
) -> impl IntoResponse {
    let script = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| v["script"].as_str().map(|s| s.to_string()))
        .unwrap_or(body);
    let _ = st.db.upsert_provision(&id, &script);
    StatusCode::OK
}

async fn nbi_delete_provision(State(st): State<NbiState>, Path(id): Path<String>) -> impl IntoResponse {
    let _ = st.db.delete_provision(&id);
    StatusCode::OK
}

async fn nbi_list_vparams(State(st): State<NbiState>) -> impl IntoResponse {
    Json(st.db.list_virtual_parameters().unwrap_or_default())
}

async fn nbi_put_vparam(
    State(st): State<NbiState>,
    Path(id): Path<String>,
    body: String,
) -> impl IntoResponse {
    let script = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| v["script"].as_str().map(|s| s.to_string()))
        .unwrap_or(body);
    let _ = st.db.upsert_virtual_parameter(&id, &script);
    StatusCode::OK
}

async fn nbi_delete_vparam(State(st): State<NbiState>, Path(id): Path<String>) -> impl IntoResponse {
    let _ = st.db.delete_virtual_parameter(&id);
    StatusCode::OK
}

async fn nbi_list_files(State(st): State<NbiState>) -> impl IntoResponse {
    Json(st.db.list_acs_files().unwrap_or_default())
}

async fn nbi_get_file(Path(id): Path<String>) -> impl IntoResponse {
    let path = cwmp::files::file_path(&id);
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            StatusCode::OK,
            [(axum::http::header::CONTENT_TYPE, "application/octet-stream".to_string())],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Firmware file not found").into_response(),
    }
}

async fn nbi_put_file(
    State(st): State<NbiState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let dir = cwmp::files::files_dir();
    let _ = tokio::fs::create_dir_all(&dir).await;
    let path = cwmp::files::file_path(&id);
    if tokio::fs::write(&path, &body).await.is_err() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": "Gagal menyimpan file firmware" })),
        )
            .into_response();
    }
    let h = |k: &str| {
        headers
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    let rec = AcsFileRecord {
        id,
        file_type: {
            let ft = h("fileType");
            if ft.is_empty() { "1 Firmware Upgrade Image".into() } else { ft }
        },
        oui: h("oui"),
        product_class: h("productClass"),
        version: h("version"),
        size: body.len() as i64,
    };
    let _ = st.db.upsert_acs_file(&rec);
    StatusCode::CREATED.into_response()
}

async fn nbi_delete_file(State(st): State<NbiState>, Path(id): Path<String>) -> impl IntoResponse {
    let _ = tokio::fs::remove_file(cwmp::files::file_path(&id)).await;
    let _ = st.db.delete_acs_file(&id);
    StatusCode::OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DeviceRecord;

    fn sample_device() -> DeviceRecord {
        DeviceRecord {
            id: "949869-F670L-TEST".into(),
            oui: "949869".into(),
            manufacturer: "ZTE".into(),
            product_class: "F670L".into(),
            model_name: "F670L".into(),
            serial_number: "4857544354455354".into(),
            software_version: "V1".into(),
            hardware_version: "H1".into(),
            data_model: "TR-098".into(),
            vendor_profile: "zte".into(),
            connection_request_url: "http://192.168.1.10:58000/x".into(),
            connection_request_user: "acs".into(),
            connection_request_pass: "acs123".into(),
            ip_address: "192.168.1.10".into(),
            last_inform: String::new(),
            inform_events: String::new(),
            tags: vec![],
            rx_power: Some(-20.5),
            tx_power: Some(2.1),
            temperature: Some(45.0),
            pon_mode: "GPON".into(),
            wlan_ssid: "SSID".into(),
            wlan_password: "password123".into(),
            pppoe_username: "user@isp".into(),
            pppoe_ip: "10.0.0.2".into(),
            wan_mac: "AA:BB:CC:DD:EE:FF".into(),
            vlan_id: "100".into(),
            active_devices: 3,
            uptime_seconds: 90_061,
        }
    }

    #[test]
    fn native_virtual_params_map_imported_scripts() {
        let d = sample_device();
        let params = vec![
            (
                "InternetGatewayDevice.DeviceInfo.X_CU_SerialNumber".to_string(),
                "CC:DD:EE:FF:00:11".to_string(),
                "xsd:string".to_string(),
                false,
            ),
            (
                "InternetGatewayDevice.WANDevice.1.WANConnectionDevice.1.WANPPPConnection.1.MACAddress"
                    .to_string(),
                "11:22:33:44:55:66".to_string(),
                "xsd:string".to_string(),
                false,
            ),
            (
                "InternetGatewayDevice.WANDevice.1.WANConnectionDevice.1.WANPPPConnection.1.Password"
                    .to_string(),
                "pppoe-secret".to_string(),
                "xsd:string".to_string(),
                false,
            ),
            (
                "InternetGatewayDevice.WANDevice.1.WANConnectionDevice.1.WANPPPConnection.1.Uptime"
                    .to_string(),
                "3600".to_string(),
                "xsd:unsignedInt".to_string(),
                false,
            ),
        ];
        let json = device_to_genie_json(&d, &params);
        let vp = json["VirtualParameters"].as_object().unwrap();
        let val = |k: &str| vp.get(k).and_then(|v| v["_value"].as_str()).unwrap_or("");
        assert_eq!(val("IPTR069"), "192.168.1.10");
        assert_eq!(val("PonMac"), "CC:DD:EE:FF:00:11");
        assert_eq!(val("pppoeMac"), "11:22:33:44:55:66");
        assert_eq!(val("pppoePassword"), "pppoe-secret");
        assert_eq!(val("getSerialNumber"), "HWTC54455354");
        assert_eq!(val("getdeviceuptime"), "1d 01:01:01");
        assert_eq!(val("getpppuptime"), "0d 01:00:00");
        assert_eq!(val("getponmode"), "GPON");
        assert_eq!(val("pppoeUsername2"), "user@isp");
    }
}
