<div align="center">

<img src="dist/logo-rust-acs.svg" alt="Rust-ACS Logo" width="110" />

# ⚡ Rust-ACS

**Single-Binary Rust-Based TR-069 / CWMP ACS Server — An Ultra-Lightweight GenieACS Replacement for ISPs**

[Bahasa Indonesia](README.md) | **English**

[![Backend](https://img.shields.io/badge/Backend-Rust%20(Tokio%20%2B%20Axum)-orange?style=flat-square)](#)
[![Frontend](https://img.shields.io/badge/Frontend-Vanilla%20JS%20%2B%20CSS%20(Embedded)-f7df1e?style=flat-square)](#)
[![Binary Size](https://img.shields.io/badge/Binary-~13%20MB-00f5b8?style=flat-square)](#)
[![RAM Usage](https://img.shields.io/badge/RAM-~45%20MB%20(790%20ONT)-38bdf8?style=flat-square)](#)
[![Arch](https://img.shields.io/badge/Target-Armbian%20ARM64%20%7C%20Linux%20x86__64-6366f1?style=flat-square)](#)
[![NBI](https://img.shields.io/badge/GenieACS%20NBI-Port%207557%20Compatible-10b981?style=flat-square)](#)

</div>

---

## 📚 Table of Contents

- [About the Application](#tentang-aplikasi)
- [Credits & Attribution](#kredit-atribusi)
- [UI Preview](#preview-tampilan)
- [Quick Usage Guide](#panduan-penggunaan)
- [Full Feature Set](#fitur-lengkap)
  - [Core TR-069 / CWMP Engine](#fitur-cwmp)
  - [GenieACS-Compatible NBI API](#fitur-nbi)
  - [Modern Dashboard & UI](#fitur-dashboard-ui)
  - [Complete Settings](#fitur-pengaturan)
  - [Database & Performance](#fitur-database)
- [Default Ports](#daftar-port-default)
- [Installation](#cara-install)
  - [Option 1 — Prebuilt Binary](#opsi-prebuilt)
  - [Option 2 — Build from Source](#opsi-source)
  - [Updating after `git pull`](#update-setelah-git-pull)
- [Service Management & Backup](#manajemen-service-backup)
  - [Service Fails to Start](#service-gagal-start)
- [Troubleshooting (Faults & CWMP)](#pemecahan-masalah)
- [NBI API Access Examples](#contoh-nbi-api)
- [Security](#keamanan)
- [Admin Page URLs](#url-halaman-admin)

---

<a id="tentang-aplikasi"></a>
## 📖 About the Application

**Rust-ACS** is an **Auto Configuration Server (ACS)** application based on the **TR-069 / CWMP** protocol with **its entire backend written from scratch in Rust** — no Node.js, no Python, and no MongoDB. Its Web Dashboard UI is **vanilla HTML/CSS/JavaScript** (no framework, no `npm`, no build step) embedded into the binary at compile time.

Everything needed for **core TR-069** (CWMP Server, GenieACS-Compatible NBI API, Web Dashboard UI, GenieACS Import, and ONT Vendor Profiles) is packaged in **1 single binary file (~13 MB)** + **1 SQLite database file (WAL mode)**. There are no external runtimes to install — just the binary + SQLite.

### 🧱 Stack & Code Composition

| Component | Technology | Location |
| :--- | :--- | :--- |
| **ACS Backend (CWMP, NBI API, DB, Vendor Engine)** | Rust (Tokio + Axum + rusqlite) | `src/` |
| **Dashboard Frontend** | Vanilla JavaScript, CSS, HTML (no framework/bundler) | `web/` |
| **UI Embedding into Binary** | `rust-embed` (`#[folder = "web/"]`) | `src/api/mod.rs` |
| **Installer** | Shell script (`install.sh`) | `install.sh` |

> Note: GitHub's language statistics show a mix of **Rust + JavaScript + CSS + HTML + Shell** because the frontend code is stored in this repo too. The term *single-binary* refers to the deployment result: all `web/` assets are compiled/embedded into the Rust binary and run in the client's browser without a Node.js server or separate process.

---

<a id="kredit-atribusi"></a>
## 🙏 Credits & Attribution

This **Rust-ACS** project is developed by **[Fajri Yandi](https://fajriyandi.com/)**, as a **fork and edit of TR069-RUST**, originally created by **Alijaya**:

🔗 **Original source:** [https://git.alijaya.com/alijayanet/TR069-RUST](https://git.alijaya.com/alijayanet/TR069-RUST)

Thanks to **Alijaya** for the contribution and foundation of this project.

---

| Aspect | Old Stack (GenieACS + MongoDB + Python) | **Rust-ACS (Rust Backend + Embedded UI)** |
| :--- | :--- | :--- |
| **RAM Usage (790 ONTs)** | ~1,300 MB | **~45 MB** |
| **Number of Services** | 5–6 separate services | **1 single binary (`systemd`)** |
| **Database** | MongoDB | **SQLite WAL + connection pool + indexes** |
| **Installation** | Node.js, npm, MongoDB, Python, pip | **Copy 1 binary file & run** |
| **NBI Compatibility** | Port `7557` | **Compatible with Port `7557` (+ optional Basic Auth)** |

> Latest test (v1.1.6): **790 ONTs** registered (~700 active/online) — process RSS **~45–50 MB**, `systemd` MemoryCurrent **~65–70 MB** (including page cache, varies with load), app CPU **~80%** on 8 cores.

---

<a id="preview-tampilan"></a>
## 📸 UI Preview

**Sidebar + topbar** layout, **Dark / Light** mode (coffee-accented light mode), mobile responsive (topbar automatically becomes two rows at ≤640px), persistent URLs, and 15-second *live auto-refresh*. All screenshots below use masked data (IPs, credentials, serials/PPPoE, and MACs).

### 1. Dashboard — Network Overview, Operational Health & Optical Power Distribution
Shows **790 registered devices**, active/offline/stale status, critical optical power, task queue, operational health (CWMP sessions, pending/running tasks, task history capped at 500), vendor distribution, and RX signal quality distribution (Optimal / Good / Warning / Critical) with thresholds configurable in Settings.

![Dashboard](docs/screenshots/01-dashboard-masked.png)

### 2. ONT Devices — Table/Cards, Filters, Search, Pagination & Tags
Device list with server-side pagination (25/50/100 per page), status/vendor filters, search, Details, Summon, Add Tag, and bulk delete buttons.

![ONT Devices](docs/screenshots/02-devices-masked.png)

### 3. Device Detail — 10 Live CRUD Tabs
Tabs: **Summary, WAN, WLAN, LAN, User, Diagnostics, Attributes, All Parameters, Tasks, CWMP History**. The `Summary` tab displays ONT identity, optical RX/TX, temperature, WiFi clients per band (2.4 GHz / 5 GHz), uptime/PON mode, PPPoE, VLAN, tags, and a modem Web GUI link.

![Detail Summary](docs/screenshots/03-detail-summary-masked.png)

### 4. WAN & Port Forwarding — Add / Edit / Delete
Complete WAN table with inline editing, WAN slot deletion, **Add WAN**, plus a **Port Forwarding** section with add, edit, and delete rule buttons.

![Detail WAN & Port Forwarding](docs/screenshots/04-detail-wan-masked.png)

### 5. Settings — Operations & Optical Power Thresholds
The **Operations** tab combines automatic refresh, Periodic Inform, global Connection Request credentials (masked), and **Optimal / Good / Critical** (dBm) thresholds. These thresholds are used by the dashboard, the Critical Attenuation filter, the device list RX meter, and RX classification in device details.

![Settings Operations & Optical Thresholds](docs/screenshots/05-settings-optical-masked.png)

### 6. Settings — NBI & CWMP Authentication
Enable/disable **Basic Auth** for GenieACS NBI (`:7557`) and CWMP/TR-069 (`:7547`) along with their credentials (masked), plus the per-device CWMP request rate limit.

![Settings NBI & CWMP Auth](docs/screenshots/06-settings-security-masked.png)

### 7. Resources — Real-time App & Server Resource Usage
The `/resources` page displays server CPU vs Rust-ACS app CPU on the same scale (share of total server CPU capacity), core details (`≈ x core of N cores`), RAM/swap, load average, disk & SQLite, process I/O, threads/FDs, and network throughput with a ~5-minute history chart.

![Resource Usage](docs/screenshots/07-resources-masked.png)

### 8. Mobile View — Two-row Topbar
At ≤640px, the topbar splits into two rows: page title + menu button on top, then action buttons (language, auto-refresh, theme, user badge with ellipsis, logout) on the second row so they no longer overlap.

![Mobile View](docs/screenshots/08-mobile-dashboard-masked.png)

---

<a id="panduan-penggunaan"></a>
## 🧭 Quick Usage Guide

1. **Login** — open `http://<SERVER-IP>:15100` (or `/login`). Default admin login is `admin` / `admin123`; change the password in **Settings → Accounts & Roles** before exposing it publicly.
2. **Dashboard** (`/dashboard`) — total devices, active/offline/stale devices, critical attenuation, task queue, operational health, vendor distribution, and devices needing attention. The **Done / failed** card shows task history; only the **latest 500** final tasks are kept (auto-pruned), so `500 / 0` with the “history capped at 500” hint is the history limit, not a failure.
3. **Resources** (`/resources`) — monitor CPU, RAM/swap, load average, disk, SQLite, process I/O, threads/FDs, and server network throughput in real time. **App CPU** uses the same scale as server CPU (share of total capacity; e.g. `1.05 core of 8 cores`), with per-core CPU details in the process panel. Data is also available via `GET /api/resources` and Prometheus metrics at `/metrics`.
4. **Devices** (`/devices`) — search/filter/sort devices, then open **Details** to manage WAN, WLAN, LAN, User, Diagnostics, Attributes, parameters, tasks, and CWMP history. Quick actions: Summon, Refresh Parameters, Full scan, Firmware, Reboot, Factory reset.
5. **Faults** (`/faults`) & **ACS** (`/acs`) — view fault history and manage presets, provisions, virtual parameters, firmware files, and the task queue.
6. **Settings** (`/settings`) — tabs **Operations** (refresh, Periodic Inform, optical thresholds, timezone), **Identity** (brand/logo), **Security** (NBI/CWMP auth & rate limit), **Accounts & Roles**, **Bulk**, and **Vendor**.
7. **Mobile** — at ≤640px the sidebar becomes a drawer and the topbar becomes two rows; the user badge truncates cleanly with an ellipsis (`…`) when the name is too long.

---

<a id="fitur-lengkap"></a>
## ✨ Full Feature Set

<a id="fitur-cwmp"></a>
### 1. Core TR-069 / CWMP Engine (`:7547`)
- Supports **TR-098 (`InternetGatewayDevice.`)** and **TR-181 (`Device.`)**.
- Complete RPCs: `Inform`, `GetParameterValues`, `SetParameterValues`, `AddObject`, `DeleteObject`, `Reboot`, `FactoryReset`, `Download` (Push Firmware), `ScheduleDownload`, `CancelTransfer`, `GetParameterNames`, `GetParameterAttributes`, `SetParameterAttributes`, `TransferComplete`, `GetRPCMethods`, and `ScheduleInform`.
- **TR-181 path resolver**: TR-098 paths generated by built-in workflows (quick WiFi, provisioning, refresh) are translated to the `Device.` namespace based on each device's data model.
- **Correlated TransferComplete**: firmware download status is updated by `CommandKey`; success/failure is reflected in tasks and fault logs.
- **Download / ScheduleDownload / CancelTransfer**: firmware can be hosted locally in ACS (`acs_files/`) with signed expiring URLs, HTTP `Range` support, and `waiting_transfer` timeout handling when `TransferComplete` never arrives. Firmware tokens are refreshed at dispatch so they do not expire while a task is queued/retrying.
- **Task control & operations**: cancel a task via `DELETE /api/tasks/{id}`, clear pending tasks per device via `POST /api/devices/{id}/tasks/clear`, `/api/health` reports task status counts + active sessions + uptime, `/metrics` is available in Prometheus format, device detail includes `cwmp_requests` (audit of last 50 CWMP requests), and `SIGTERM` triggers graceful shutdown with WAL checkpoint.
- **Event & queue reliability**: Inform event `7 TRANSFER COMPLETE` fallback completes a waiting transfer task, `1 BOOT`/reboot fails unfinished transfers, last 50 Inform events are kept per device, `writable` flag is exposed to API/NBI, `GET/POST /api/devices/{id}/attributes` is available, pending tasks per device are capped (`429` when full), CWMP requests are rate-limited per IP, auth credentials use constant-time comparison, and Summon/Connection Request has an in-flight guard plus cooldown.
- **Diagnostics**: Ping and **Traceroute** for TR-098 (`TraceRouteDiagnostics`) and TR-181 (`Device.IP.Diagnostics.TraceRoute`) via `POST /api/devices/{id}/traceroute`, with automatic result refresh on `8 DIAGNOSTICS COMPLETE` event.
- **Optional CWMP Auth**: no authentication or **Basic Auth** (configured in Settings).
- **Instant Summon (Connection Request)**: No-Auth, Basic Auth, and HTTP Digest (MD5 / SHA-256), with global credential fallback.
- **Automatic Connection Request**: credentials managed from global Settings (default `acs` / `acs123`), read from the ONT during Inform and synchronized when Auto-sync is enabled.
- **Automatic anti-fault `9005`**: auto-learns `GetParameterValues` subtrees and `SetParameterValues` parameter names rejected by the ONT model, then skips them on subsequent requests. Task history is automatically pruned (latest 500).
- **Native preset & provisioning**: evaluates preset `events`, `precondition`, and actions (`value`, `set_params`, `refresh`, `add_tag`/`remove_tag`, `reboot`, `factory_reset`, `download`) plus built-in native provision handlers for `bootstrap`, `default`, `inform`, `dns`, and `disable_netsphere`. GenieACS JS scripts without a native handler are safely skipped; cooldown is configurable via `provision_cooldown_seconds` (default 60), and native DNS servers can be overridden via `provision_dns_servers`.
- **Auto-refresh** of WAN/Optical, WLAN, LAN, Hosts, Device Info, and User Interface modules on Inform.

<a id="fitur-nbi"></a>
### 2. GenieACS-Compatible NBI API (`:7557`)
- Endpoints: `/devices`, `/devices/{id}`, `/devices/{id}/tasks`, `/devices/{id}/tags/{tag}`, `/presets`, `/provisions`, `/virtual_parameters`, `/files`, `/tasks`, `/faults`.
- GenieACS-style queries: `$or`, `$and`, `$nor`, `$regex`/regex literal, `$gt/$gte/$lt/$lte`, `$ne/$in/$nin/$exists`, metadata & parameter projections.
- No default limit (supports explicit `limit`/`skip`).
- **Optional NBI Auth**: no authentication or **Basic Auth** (configured in Settings); suitable for external NBI app/client integrations.
- Compatible with external GenieACS NBI clients (search/filter queries, device details, WiFi/WAN editing, subscriber lookup).

<a id="fitur-dashboard-ui"></a>
### 3. Modern Dashboard & UI
- **Sidebar + topbar** layout, **Dark / Light Mode** (coffee-accented light mode), mobile drawer.
- **Persistent URLs**: `/dashboard`, `/devices`, `/devices/<id>?tab=wan`, `/faults`, `/acs?tab=tasks`, `/resources`, `/settings`, `/import`, `/profiles`; refresh stays on the same page, and browser Back/Forward works.
- **Bilingual interface**: Indonesian and English, switchable via the language button (globe icon) in the topbar or login page; the choice is saved in the browser.
- **Full `/login` page** (no dashboard behind it), redirects back to the target page after login.
- **Server-side pagination** for Devices, Tasks, Faults, and device parameters.
- **Tags directly from the device list** (add tag dialog, displayed in tables/cards; remove from details).
- **Port Forwarding CRUD**: add/edit/delete rules, auto-select INTERNET/PPPoE WAN, standard + ZTE parameter support.
- **WAN CRUD**: add WAN (PPPoE Routed, FiberHome, Bridge PPP/IP, VLAN, LAN/SSID binding, ZTE F670L options), inline edit, delete WAN.
- **WLAN**: multi-SSID 2.4/5 GHz, edit SSID/password/security/channel/power, client list + RSSI.
- **LAN**: IP/DHCP/DNS, Ethernet port 1–4 status, host list.
- **Diagnostics**: Ping from ONT, Full Scan root, NTP/Time.
- **Tasks & All Parameters** with search/filter.
- **Device status Active / Stale / Offline** (based on `last_inform` + `PeriodicInformInterval`), *Pending task* filter, `last_cwmp_request` metadata, and staged *Summon selected* action.
- **CWMP History** per device (`cwmp_requests` + Inform events), **Parameter Attributes** + `Writable/Read-only` badge, and **Traceroute** in the Diagnostics tab.
- **Firmware from UI**: upload files to ACS storage, pick a local firmware file when pushing (or enter a manual URL), and push directly from the Files tab.
- **Task control**: cancel task, clear pending per device, task status filter with counts, and attempts/last_error display.
- **Operational health dashboard** (CWMP sessions, task statuses, active/stale/offline devices, uptime) and **per-device CWMP rate limit** setting under Settings → Security.
- **Application & server resource usage** at `/resources`: CPU, RAM/swap, load average, disk, SQLite database, Rust-ACS process I/O, threads/FDs, and network throughput with a 5-minute history chart; also available via `GET /api/resources` and Prometheus metrics at `/metrics`.
- **Faults**: filter by fault code and Device ID, with direct link to device detail.

<a id="fitur-pengaturan"></a>
### 4. Complete Settings
- **Global Auto-refresh & Periodic Inform**, selectable refresh modules.
- Manual **optical power thresholds** (`Optimal > Good > Critical`).
- **NBI & CWMP authentication** (no auth / Basic Auth).
- **Application identity & logo** — upload only **PNG / JPG / WebP max 2 MB** (SVG rejected), automatically resized & compressed to max 256×256 px to keep pages fast.
- **Multi-account & roles**: manage accounts in **Settings → Accounts & Roles** with **Admin** (full access), **Operator** (device/ACS/fault operations), and **Viewer** (read-only) roles. Admin login is enabled by default (`admin` / `admin123`).
- **Login security**: passwords are stored hashed, rate limit **max 5 failed attempts**, **15-minute lockout**; changing an account's role/status/password immediately **invalidates that account's login sessions**.
- **Scriptless bulk provisioning**: bulk ACS URL change, bulk Web GUI SuperUser change, global Periodic Inform, Auto-Set NTP.
- Built-in **Vendor Profiles** for ZTE, Huawei, FiberHome, Nokia, CIOT/ZICG/RTEG/CMCC, VSOL, CDATA, Raisecom, BDCOM, Tenda, TP-Link, Netlink, Hioso, etc. Profiles can be **added, edited, and deleted** from **Settings → Vendor** or the **Vendor Profiles** page; changes are saved in the database so they are not overwritten on update/reinstall.

<a id="fitur-database"></a>
### 5. Database & Performance
- SQLite WAL + connection pool (`DB_POOL_SIZE`, default 6), `busy_timeout`, `synchronous=NORMAL`, cache & temp store tuning.
- Indexes for `last_inform`, `rx_power`, `manufacturer`, `vendor_profile`, `tasks(created_at)`, `faults(created_at)`.
- Heavy list/statistics queries moved to `spawn_blocking`.
- NBI `/devices` applies `projection` server-side, pushes common field filters down to SQL (complex/regex queries still fall back to in-memory filtering), fetches only projected parameter paths in bounded batches (`NBI_LIST_BATCH_SIZE`, default 32) with bulk queries, and streams JSON directly without building a per-device `serde_json::Value` tree; concurrent heavy list requests are capped (`NBI_LIST_CONCURRENCY`, default 2).
- **v1.1.6 memory optimization**: hot CWMP/API paths now read only the required settings keys (`get_setting` / `get_settings`) instead of copying the entire `settings` table per request. With 790 ONTs, process RSS dropped from ~212 MB to **~45 MB** and CPU from ~160% to **~80%**, with no change to TR-069, provisioning, or API behavior.
- One-click GenieACS import via NBI URL.

---

<a id="daftar-port-default"></a>
## 🔌 Default Ports

| Port | Service | Description |
| :---: | :--- | :--- |
| **`15100`** | Admin Web Dashboard | `http://<SERVER-IP>:15100` |
| **`7547`** | CWMP / TR-069 Server | ONT ACS URL: `http://<SERVER-IP>:7547/` |
| **`7557`** | GenieACS NBI API | NBI & firmware file server for external integrations |

---

<a id="cara-install"></a>
## 🚀 Installation

<a id="opsi-prebuilt"></a>
### Option 1 — Prebuilt Binary (no build)

The installer automatically downloads the ready-to-use binary for your architecture (`x86_64`/`aarch64`) from GitHub Releases / Forgejo Releases. If a prebuilt binary is unavailable, the installer falls back to building from source.

```bash
git clone https://github.com/fajriyandi/Rust-ACS.git
cd Rust-ACS
sudo bash install.sh
```

Or download the binary manually:

```bash
# Change x86_64 -> aarch64 according to your server architecture
curl -fL -o rust-acs-linux-x86_64 \
  https://github.com/fajriyandi/Rust-ACS/releases/latest/download/rust-acs-linux-x86_64
chmod +x rust-acs-linux-x86_64
sudo bash install.sh
```

Optional installer variables:
- `RUST_ACS_BIN=/path/to/rust-acs` — use a local binary.
- `RUST_ACS_BIN_URL=<url>` — download the binary from a specific URL.
- `RUST_ACS_RELEASE_BASE=<url>` — override the release base URL (default tries GitHub then Forgejo).
- `RUST_ACS_FORCE_BUILD=1 sudo -E bash install.sh` — force a build from source (e.g. after changing code).

<a id="opsi-source"></a>
### Option 2 — Build from Source

```bash
git clone https://github.com/fajriyandi/Rust-ACS.git
cd Rust-ACS

# Requires a Rust toolchain:
# curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y

RUST_ACS_FORCE_BUILD=1 sudo -E bash install.sh
```

The installer detects your architecture (`x86_64`/`aarch64`), installs the binary to `/opt/rust-acs`, copies profiles to `/opt/rust-acs/profiles`, and creates the `rust-acs` systemd service.

> Prebuilt binary releases are built automatically by the `.github/workflows/release.yml` workflow when a `v*` tag is pushed to GitHub. Generated assets: `rust-acs-linux-x86_64` and `rust-acs-linux-aarch64` (plus `.sha256` files).
>
> Release `v0.1.1` is also available on Forgejo: [Forgejo Releases](https://forgejo.fajriyandi.com/Yandi/Rust-ACS/releases/tag/v0.1.1). Direct download:
> ```bash
> curl -fLO https://forgejo.fajriyandi.com/Yandi/Rust-ACS/releases/download/v0.1.1/rust-acs-linux-x86_64
> curl -fLO https://forgejo.fajriyandi.com/Yandi/Rust-ACS/releases/download/v0.1.1/rust-acs-linux-aarch64
> ```

<a id="update-setelah-git-pull"></a>
### Updating after `git pull`

Web UI assets are embedded into the binary at build time, so after pulling new changes the binary must be updated and the service restarted:

```bash
cd Rust-ACS
git pull
sudo bash install.sh
```

If `target/release/rust-acs` exists but is older than the source (`src/`, `web/`, `Cargo.toml`, etc.), `install.sh` automatically rebuilds from source. To force a rebuild even if the binary appears up to date:

```bash
RUST_ACS_FORCE_BUILD=1 sudo -E bash install.sh
```

The installer replaces the binary in `/opt/rust-acs` and restarts the `rust-acs` service. The database in `/opt/rust-acs/rust-acs.db` is not deleted.

The installer also now:
- stops the service before upgrading and ensures ports `7547/7557/15100` are free (fails fast with a clear message if still in use);
- backs up the DB to `/opt/rust-acs/rust-acs.db.bak-<date>` (keeps the latest 5 backups);
- runs a binary smoke test (`rust-acs --version`) before installing;
- uses `target/release/rust-acs` only if it is newer than all source files; if stale, the installer rebuilds from source automatically. The `dist/` folder is only used as a last resort and triggers a warning;
- prints `journalctl` logs and exits with code 1 if the service fails to start.

> Local Windows/Linux test:
> ```powershell
> $env:ADMIN_PORT="3069"; $env:CWMP_PORT="7549"; $env:NBI_PORT="7557"
> cargo run --release
> ```

---

<a id="manajemen-service-backup"></a>
## ⚙️ Service Management & Backup

```bash
sudo systemctl status rust-acs
sudo systemctl restart rust-acs
sudo journalctl -u rust-acs -f

# Backup database + WAL (safe while service is running)
sqlite3 /opt/rust-acs/rust-acs.db ".backup '/root/backup-rust-acs-$(date +%F).db'"

# Check installed binary version
/opt/rust-acs/rust-acs --version
```

<a id="service-gagal-start"></a>
### Service Fails to Start (`status=1/FAILURE`)

Exit code 1 means `main()` returned an `Err`, and the cause line always starts with `Error:`:

```bash
sudo journalctl -u rust-acs --no-pager | grep "Error:" | tail -5
```

Common causes:
- `Address already in use (os error 98)` — port used by another process: `sudo ss -lntp | grep -E ':(7547|7557|15100)\b'`.
- `unable to open database file` / `disk is full` — `/opt/rust-acs` read-only or disk full: check `mount | grep /opt` and `df -h /opt`.
- `Exec format error` / status `203/EXEC` — wrong architecture binary or corrupted file; reinstall with `sudo bash install.sh`.

### Environment Variables
- `CWMP_PORT` (default `7547`)
- `NBI_PORT` (default `7557`)
- `ADMIN_PORT` (default `15100`)
- `DB_PATH` (default `rust-acs.db`; service uses `/opt/rust-acs/rust-acs.db`)
- `PROFILES_DIR` (default `profiles`)
- `DB_POOL_SIZE` (default `6`)
- `NBI_LIST_BATCH_SIZE` (default `32`; devices per parameter batch query for NBI `/devices`, clamped 1–256)
- `NBI_LIST_CONCURRENCY` (default `2`; max concurrent heavy NBI `/devices` requests, clamped 1–16)
- `NBI_STREAM_CHUNK_BYTES` (default `16384`; streaming response chunk buffer size for NBI `/devices`, clamped 1 KB–256 KB)
- `CWMP_SESSION_TIMEOUT_SECS` (default `300`; idle CWMP sessions are cleaned up automatically)
- `CWMP_TASK_TIMEOUT_SECS` (default `120`; tasks with no CPE response are requeued with backoff)
- `CWMP_SUMMON_TIMEOUT_SECS` (default `7`; HTTP Connection Request / Summon timeout)
- `CWMP_SUMMON_COOLDOWN_SECS` (default `30`; per-device cooldown after a failed Summon, `0` disables)
- `CWMP_MAX_PENDING_TASKS_PER_DEVICE` (default `200`; pending task limit per device; API/NBI returns `429` when full)
- `CWMP_RATE_LIMIT_PER_MIN` (default `1200`; CWMP request limit **per device/session** per minute, `0` disables). Can be overridden by DB setting `cwmp_rate_limit_per_device_per_min` / `POST /api/settings`.
- `CWMP_MAX_BODY_BYTES` (default `8388608` / 8 MB; CWMP request body limit, clamped 64 KB–64 MB)
- `CWMP_TRANSFER_TIMEOUT_SECS` (default `1800`; `waiting_transfer` tasks fail if `TransferComplete` is not received)
- `ACS_FILES_DIR` (default `acs_files`; firmware storage directory)
- `ACS_FILE_MAX_BYTES` (default `134217728` / 128 MB; firmware upload limit via NBI)
- `ACS_FILE_TOKEN_TTL_SECS` (default `3600`; signed firmware URL validity)
- `ACS_FILE_TOKEN_SECRET` (optional; token signing secret; generated and persisted in DB when empty)
- `ACS_PUBLIC_URL` (optional; public CWMP base URL for signed firmware URLs, e.g. `http://acs.example.id:7547`)
- `FAULT_RETENTION_DAYS` (default `30`; delete faults older than N days, `0` disables)
- `FAULT_RETENTION_MAX_ROWS` (default `5000`; cap newest fault rows, `0` disables)
- `FAULT_DEDUPE_WINDOW_SECS` (default `300`; identical faults per device/code/message inside this window are not recorded twice, `0` disables)
- `DB_MAINTENANCE_INTERVAL_SECS` (default `3600`; fault/orphan/optimize maintenance loop interval)
- `RUST_LOG` (default service: `rust_acs=info,tower_http=warn`; set `rust_acs=debug` for diagnostics)

### Database Maintenance
Startup automatically removes legacy redundant indexes (`idx_device_params_dev`, `idx_device_params_path`) and runs lightweight periodic maintenance (fault retention, orphan settings, `PRAGMA optimize`). To compact the SQLite file safely, stop the service and run the CLI maintenance modes (allow free disk space ≈2× DB size for `VACUUM`):

```bash
sudo systemctl stop rust-acs
sudo env DB_PATH=/opt/rust-acs/rust-acs.db /opt/rust-acs/rust-acs --maintenance
sudo env DB_PATH=/opt/rust-acs/rust-acs.db /opt/rust-acs/rust-acs --vacuum
sudo systemctl start rust-acs
```

---

<a id="pemecahan-masalah"></a>
## 🩺 Troubleshooting (Faults & CWMP)

This section covers how to read the TR-069 faults returned by devices, what each fault code means, and the most common diagnostic steps.

### Anatomy of a CWMP fault

Faults **come from the CPE/device** (or a peer server), not from the ACS. This ACS itself only sends faults in two cases: an unknown RPC (`9000`) and malformed request XML (`9003`). Example of a device-originated fault:

```xml
<SOAP-ENV:Body>
  <SOAP-ENV:Fault>
    <faultcode>Client</faultcode>
    <faultstring>CWMP Fault</faultstring>
    <detail>
      <cwmp:Fault>
        <FaultCode>9003</FaultCode>
        <FaultString>Invalid arguments</FaultString>
      </cwmp:Fault>
    </detail>
  </SOAP-ENV:Fault>
</SOAP-ENV:Body>
```

| Part | Meaning |
| :--- | :--- |
| `faultcode` + `faultstring` | Standard SOAP wrapper. Usually always `Client` / `CWMP Fault`, **not** the actual cause. |
| `detail/cwmp:Fault/FaultCode` | **The actual CWMP fault code** (see the table below). |
| `detail/cwmp:Fault/FaultString` | Short description from the device. |
| `cwmp:ID` in the Header | The ACS request ID being answered. In Rust-ACS it is `task-<first 8 chars of the task UUID>`, e.g. `task-a27c3417` → the task whose ID starts with `a27c3417`. |
| `SetParameterValuesFault` (optional) | Per-parameter detail: `ParameterName`, `FaultCode`, `FaultString`. When present, this is the primary clue for which parameter was rejected. |

> If `FaultCode` is only `9003` with no `SetParameterValuesFault`, the device did not say which parameter is wrong — correlate manually with the task that was active when the fault occurred.

### CPE fault code table (TR-069)

| Code | Meaning (TR-069) | Source | Typical cause / action |
| :---: | :--- | :---: | :--- |
| `9000` | Method not supported | Server | RPC not supported by the device. Check the device's `GetRPCMethods` list. |
| `9001` | Request denied | Server | Device refused without a reason; often busy, updating firmware, or vendor policy. Retry later. |
| `9002` | Internal error | Server | CPE internal error. ACS automatically retries the task with backoff. |
| `9003` | Invalid arguments | Client | Invalid RPC arguments — see the dedicated section below. |
| `9004` | Resources exceeded | Server | CPE resources exhausted (e.g. download queue full). ACS retries automatically. |
| `9005` | Invalid parameter name | Client | Parameter/subtree unknown to the ONT data model. ACS auto-learns and skips it on the next request. |
| `9006` | Invalid parameter type | Client | Wrong data type (e.g. a string sent for `unsignedInt`). |
| `9007` | Invalid parameter value | Client | Value outside range/enum or wrong format (e.g. `true/false` when the device expects `1/0`). |
| `9008` | Attempt to set non-writable parameter | Client | Read-only parameter. Check the Writable/Read-only badge on the Attributes tab. |
| `9009` | Notification request rejected | Server | `SetParameterAttributes` rejected by the device. |
| `9010` | Download failure | Server | Firmware download failed (URL, file, storage space, time window). |
| `9011` | Upload failure | Server | Upload failed. |
| `9012` | File transfer server authentication failure | Server | Wrong file server credentials. |
| `9013` | Unsupported protocol for file transfer | Server | URL scheme (`ftp://`, `http://`) not supported by the CPE. |
| `9014` | Download failure: unable to join multicast group | Server | Multicast download failed. |
| `9015` | Download failure: unable to contact file server | Server | CPE cannot reach the file server (NAT/firewall/DNS). |
| `9016` | Download failure: unable to access file | Server | File missing / 403 / 404. |
| `9017` | Download failure: unable to complete download | Server | Download did not finish. |
| `9018` | File corrupted or unusable | Server | Corrupted firmware file / checksum mismatch. |
| `9019` | File authentication failure | Server | File signature/authentication failed. |
| `9020` | Download not completed within time window | Client | Missed the `ScheduleDownload` time window. |
| `9021` | Cancellation not permitted in current transfer state | Client | `CancelTransfer` not allowed in the current transfer state. |
| `9022`–`9032` | Deployment Unit (TR-157) | Server | Install/update/uninstall Deployment Unit errors. |
| `9800`–`9899` | Vendor-defined | — | Vendor-specific codes; consult the ONT vendor documentation. |

### Fault `9003` — "Invalid arguments"

`9003` means the request was valid XML, but the **RPC arguments** could not be accepted by the device. It is generic and can come from any RPC.

Most common causes:
- **SetParameterValues**: value does not match the type/range/enum, wrong boolean format (`true/false` vs `1/0`), empty value for a non-string type, missing/wrong `ParameterKey`, duplicate parameters, or too many parameters in a single request.
- **AddObject / DeleteObject**: missing/wrong `ParameterKey`, object not creatable/deletable.
- **GetParameterValues / GetParameterNames**: partial paths or wildcards not supported.
- **Download / Upload**: unknown `FileType`, invalid URL, a `userinfo` component in the URL (the spec mandates `9003`), or `FileSize` exceeding available space.
- **Message structure**: wrong `cwmp` namespace version, mismatched `SOAPAction`, `cwmp:ID` not echoed, missing mandatory elements.

Diagnostic steps:
1. Open **Devices → Detail** for that device and check the **Tasks** and **CWMP History** tabs — the task that received the fault is marked `failed` with `last_error` containing `code: message` (plus parameter names when the device sends `SetParameterValuesFault`).
2. Match the `cwmp:ID` (`task-xxxxxxxx`) with the task of the same ID to see the payload/arguments that were sent.
3. Compare the arguments against the device data model (type, range, enum, writable).
4. Try sending **one parameter per request** to isolate the problematic parameter.

### Where to see faults

- **Web UI** `/faults` — filter by fault code & Device ID, message/parameter column, clear-history button.
- **NBI** `GET :7557/faults` (JSON array) and `DELETE :7557/faults/{id}`.
- **Admin API** `GET /api/faults?device_id=&code=&page=&limit=` and `DELETE /api/faults`.
- **SQLite** directly:

```bash
sqlite3 /opt/rust-acs/rust-acs.db \
  "SELECT created_at, device_id, code, message FROM faults ORDER BY created_at DESC LIMIT 20;"
```

The raw fault body from the device is stored in the `detail` column, so per-parameter details remain available for inspection.

### Built-in automatic handling

- **`9005` auto-learn**: parameter/subtree names rejected with `9005` are stored per device and skipped on subsequent requests. If a `9005` arrives without a parameter name, the `set_params` task is automatically split into per-parameter tasks (isolation). The lists are stored in settings `unsupported_set_params::<device>` / `unsupported_subtrees::<device>`.
- **Transient faults `9002`/`9004`**: the task is retried automatically with backoff.
- **`9005` on optional `get_params`**: treated as *skipped* (not failed), with a WLAN subtree fallback.
- **Fault dedupe**: identical faults (device + channel + code + message) within `FAULT_DEDUPE_WINDOW_SECS` (default 300 s) are not recorded twice.
- **Retention**: `FAULT_RETENTION_DAYS` (default 30 days) and `FAULT_RETENTION_MAX_ROWS` (default 5000 rows).
- **Last 50 CWMP requests** per device are available in the `cwmp_requests` field on the device detail.

### Other common issues

| Symptom | Likely cause | Action |
| :--- | :--- | :--- |
| Device **Offline / Stale** | Wrong ACS URL, NAT/firewall, Periodic Inform | Ensure the ONT ACS URL is `http://<SERVER-IP>:7547/`, the port is open, and `PeriodicInformInterval` is reasonable |
| **Summon fails** (`401`/`403`) | Connection Request credentials mismatch | Align Connection Request user/pass in **Settings** and on the ONT; the ACS auto-syncs on Inform when Auto-sync is enabled |
| **Summon timeout** | Connection Request port unreachable from the ACS (NAT/CGNAT) | Check the ONT WAN IP & NAT port forwarding; `CWMP_SUMMON_TIMEOUT_SECS` |
| Task **stuck in `waiting_transfer`** | `TransferComplete` never arrives, firmware URL unreachable by the CPE | Check `ACS_PUBLIC_URL`, token/expiry, firewall; the task fails after `CWMP_TRANSFER_TIMEOUT_SECS` |
| Task **`429`** | Per-device pending task limit reached | Raise `CWMP_MAX_PENDING_TASKS_PER_DEVICE` or clear the queue via `POST /api/devices/{id}/tasks/clear` |
| **Rate limit** | Too many requests per device/minute | Adjust `CWMP_RATE_LIMIT_PER_MIN` or the `cwmp_rate_limit_per_device_per_min` setting |
| **`9008`** | Setting a read-only parameter | Check the Writable/Read-only badge on the Attributes tab; stop sending that parameter |
| **`9001`** | Device busy/locked | Retry later; check the device update/firmware state |
| **`9009`** | `SetParameterAttributes` unsupported | Skip notifications/attributes for that model |
| **`9010`/`9015`/`9016`** | Firmware file unreachable by the CPE | Make sure the URL is reachable from the ONT network, the file exists, and the token has not expired |

### Quick diagnostic commands

```bash
# Latest faults in the service log
sudo journalctl -u rust-acs --no-pager | grep -iE "fault|9003|9005" | tail -20

# Last 20 faults directly from the database
sqlite3 /opt/rust-acs/rust-acs.db \
  "SELECT created_at, device_id, code, message FROM faults ORDER BY created_at DESC LIMIT 20;"

# Enable verbose debug logging via a systemd drop-in
sudo systemctl edit rust-acs
# contents:
# [Service]
# Environment=RUST_LOG=rust_acs=debug
sudo systemctl restart rust-acs
sudo journalctl -u rust-acs -f
```

---

<a id="contoh-nbi-api"></a>
## 🔗 NBI API Access Examples (`:7557`)

If NBI authentication is **disabled**, no auth header is needed:

```bash
curl http://<SERVER-IP>:7557/devices
```

If NBI authentication is **enabled** in Settings (example `acs` / `acs123`):

```bash
curl -u acs:acs123 "http://<SERVER-IP>:7557/devices?limit=50&skip=0"

# Send reboot + summon
curl -u acs:acs123 -X POST \
  "http://<SERVER-IP>:7557/devices/<DEVICE_ID>/tasks?connection_request" \
  -H "Content-Type: application/json" \
  -d '{"name":"reboot"}'

# Upload firmware
curl -u acs:acs123 -X PUT "http://<SERVER-IP>:7557/files/firmware.bin" --data-binary @firmware.bin
```

---

<a id="keamanan"></a>
## 🔐 Security

- Admin login is enabled by default (`admin` / `admin123`) — **change it before exposing to the public**.
- Manage multiple accounts in **Settings → Accounts & Roles** with **Admin**, **Operator**, and **Viewer** (read-only) roles.
- Login is protected by rate limiting/lockout: **5 failed attempts → 15-minute lockout** (per IP + username).
- Changing an account's role, status, or password immediately ends **all login sessions for that account**.
- **NBI & CWMP authentication** can be enabled/disabled separately via **Settings → NBI & CWMP Authentication**.
- Logo uploads are limited to **PNG / JPG / WebP** (max 2 MB); SVG is rejected.
- Default Connection Request credentials are `acs` / `acs123` and are managed automatically from global settings.
- For production, recommended: put an HTTPS reverse proxy (Nginx/Caddy) in front, restrict ports `15100`/`7557`/`7547` with firewall/VPN, run the service as a non-root user, and `chmod 600 /opt/rust-acs/rust-acs.db*`.

---

<a id="url-halaman-admin"></a>
## 🗺️ Admin Page URLs

| URL | Page |
| :--- | :--- |
| `/login` | Admin login |
| `/dashboard` | Dashboard |
| `/devices` | Device list (filter/search/page stored in URL query) |
| `/devices/<device-id>?tab=wan` | Device detail + active tab |
| `/faults` | Fault history |
| `/acs?tab=tasks` | ACS Engine |
| `/resources` | Application & server resource usage |
| `/settings` | Settings |
| `/import` | GenieACS Import |
| `/profiles` | Vendor Profiles |

---

<div align="center">
Built with ⚡ <b>Rust + Tokio + Axum + SQLite</b> &nbsp;·&nbsp; <b>Vanilla JS/CSS</b> UI embedded in 1 binary<br>
Developed by <a href="https://fajriyandi.com/"><b>Fajri Yandi</b></a> &nbsp;·&nbsp; Fork &amp; edit from <a href="https://git.alijaya.com/alijayanet/TR069-RUST">TR069-RUST</a> by <b>Alijaya</b>
</div>
