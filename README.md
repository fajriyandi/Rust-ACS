<div align="center">

<img src="dist/logo-rust-acs.svg" alt="Rust-ACS Logo" width="110" />

# ⚡ Rust-ACS

**Server ACS TR-069 / CWMP Single-Binary Berbasis Rust — Pengganti GenieACS Super Ringan untuk ISP**

**Bahasa Indonesia** | [English](README.en.md)

[![Backend](https://img.shields.io/badge/Backend-Rust%20(Tokio%20%2B%20Axum)-orange?style=flat-square)](#)
[![Frontend](https://img.shields.io/badge/Frontend-Vanilla%20JS%20%2B%20CSS%20(Embedded)-f7df1e?style=flat-square)](#)
[![Binary Size](https://img.shields.io/badge/Binary-~13%20MB-00f5b8?style=flat-square)](#)
[![RAM Usage](https://img.shields.io/badge/RAM-~45%20MB%20(790%20ONT)-38bdf8?style=flat-square)](#)
[![Arch](https://img.shields.io/badge/Target-Armbian%20ARM64%20%7C%20Linux%20x86__64-6366f1?style=flat-square)](#)
[![NBI](https://img.shields.io/badge/GenieACS%20NBI-Port%207557%20Compatible-10b981?style=flat-square)](#)

</div>

---

## 📚 Daftar Isi

- [Tentang Aplikasi](#tentang-aplikasi)
- [Kredit & Atribusi](#kredit-atribusi)
- [Preview Tampilan](#preview-tampilan)
- [Panduan Penggunaan](#panduan-penggunaan)
- [Fitur Lengkap](#fitur-lengkap)
  - [Core TR-069 / CWMP Engine](#fitur-cwmp)
  - [GenieACS-Compatible NBI API](#fitur-nbi)
  - [Dashboard & UI Modern](#fitur-dashboard-ui)
  - [Pengaturan Lengkap](#fitur-pengaturan)
  - [Database & Performa](#fitur-database)
- [Daftar Port Default](#daftar-port-default)
- [Cara Install](#cara-install)
  - [Opsi 1 — Binary prebuilt](#opsi-prebuilt)
  - [Opsi 2 — Build dari source](#opsi-source)
  - [Update setelah `git pull`](#update-setelah-git-pull)
- [Manajemen Service & Backup](#manajemen-service-backup)
  - [Service gagal start](#service-gagal-start)
- [Pemecahan Masalah (Fault & CWMP)](#pemecahan-masalah)
- [Contoh Akses NBI API](#contoh-nbi-api)
- [Keamanan](#keamanan)
- [URL Halaman Admin](#url-halaman-admin)

---

<a id="tentang-aplikasi"></a>
## 📖 Tentang Aplikasi

**Rust-ACS** adalah aplikasi **Auto Configuration Server (ACS)** berbasis protokol **TR-069 / CWMP** dengan **seluruh backend ditulis dari nol dalam bahasa Rust** — tanpa Node.js, tanpa Python, dan tanpa MongoDB. Dashboard Web UI-nya adalah **HTML/CSS/JavaScript vanilla** (tanpa framework, tanpa `npm`, tanpa build step) yang di-embed ke dalam binary saat kompilasi.

Seluruh kebutuhan **core TR-069** (CWMP Server, GenieACS-Compatible NBI API, Dashboard Web UI, Import GenieACS, dan Profil Vendor ONT) dikemas dalam **1 file binary tunggal (~13 MB)** + **1 file database SQLite (WAL mode)**. Tidak ada runtime eksternal yang perlu dipasang — cukup binary + SQLite.

### 🧱 Stack & Komposisi Kode

| Komponen | Teknologi | Lokasi |
| :--- | :--- | :--- |
| **Backend ACS (CWMP, NBI API, DB, Vendor Engine)** | Rust (Tokio + Axum + rusqlite) | `src/` |
| **Frontend Dashboard** | Vanilla JavaScript, CSS, HTML (tanpa framework/bundler) | `web/` |
| **Embedding UI ke binary** | `rust-embed` (`#[folder = "web/"]`) | `src/api/mod.rs` |
| **Installer** | Shell script (`install.sh`) | `install.sh` |

> Catatan: statistik bahasa GitHub menunjukkan campuran **Rust + JavaScript + CSS + HTML + Shell** karena kode frontend ikut tersimpan di repo ini. Istilah *single-binary* merujuk pada hasil deploy: seluruh aset `web/` dikompilasi/embed ke dalam binary Rust, dan dijalankan di browser klien tanpa server Node.js atau proses terpisah.

---

<a id="kredit-atribusi"></a>
## 🙏 Kredit & Atribusi

Project **Rust-ACS** ini dikembangkan oleh **[Fajri Yandi](https://fajriyandi.com/)**, sebagai **fork dan edit dari TR069-RUST** yang dibuat pertama kali oleh **Alijaya**:

🔗 **Sumber asli:** [https://git.alijaya.com/alijayanet/TR069-RUST](https://git.alijaya.com/alijayanet/TR069-RUST)

Terima kasih kepada **Alijaya** atas kontribusi dan fondasi awal project ini.

---

| Aspek | Stack Lama (GenieACS + MongoDB + Python) | **Rust-ACS (Rust Backend + Embedded UI)** |
| :--- | :--- | :--- |
| **Pemakaian RAM (790 ONT)** | ~1.300 MB | **~45 MB** |
| **Jumlah Service** | 5–6 service terpisah | **1 binary tunggal (`systemd`)** |
| **Database** | MongoDB | **SQLite WAL + connection pool + index** |
| **Instalasi** | Node.js, npm, MongoDB, Python, pip | **Copy 1 file binary & jalankan** |
| **Kompatibilitas NBI** | Port `7557` | **Kompatibel Port `7557` (+ Basic Auth opsional)** |

> Uji terbaru (v1.1.6): **790 ONT** terdaftar (~700 aktif/online) — RSS proses **~45–50 MB**, `systemd` MemoryCurrent **~65–70 MB** (termasuk page cache, bervariasi mengikuti beban), CPU aplikasi **~80%** pada 8 core.

---

<a id="preview-tampilan"></a>
## 📸 Preview Tampilan

Tampilan **sidebar + topbar**, mode **Dark / Light (aksen coffee)**, responsif mobile (topbar otomatis menjadi 2 baris di layar ≤640px), URL persistent, dan *live auto-refresh* 15 detik. Semua screenshot di bawah memakai data yang sudah disamarkan (IP, kredensial, serial/PPPoE, dan MAC).

### 1. Dashboard — Ringkasan Jaringan, Kesehatan Operasional & Sebaran Redaman Optik
Menampilkan **790 perangkat** terdaftar, status aktif/offline/stale, redaman kritis, antrean task, kesehatan operasional (session CWMP, task pending/berjalan, riwayat task maks. 500), distribusi vendor, serta sebaran kualitas sinyal RX (Optimal / Baik / Waspada / Kritis) dengan ambang yang bisa diatur di Pengaturan.

![Dashboard](docs/screenshots/01-dashboard-masked.png)

### 2. Perangkat ONT — Tabel/Kartu, Filter, Pencarian, Pagination & Tag
Daftar perangkat dengan pagination server-side (25/50/100 per halaman), filter status/vendor, pencarian, tombol Detail, Summon, Tambah Tag, dan Hapus massal.

![Perangkat ONT](docs/screenshots/02-devices-masked.png)

### 3. Detail Perangkat — 10 Tab Live CRUD
Tab: **Summary, WAN, WLAN, LAN, User, Diagnostik, Attributes, Semua parameter, Tasks, Riwayat CWMP**. Tab `Summary` menampilkan identitas ONT, RX/TX optik, suhu, client WiFi per band (2.4 GHz / 5 GHz), uptime/PON mode, PPPoE, VLAN, tags, dan link Web GUI modem.

![Detail Summary](docs/screenshots/03-detail-summary-masked.png)

### 4. WAN & Port Forwarding — Tambah / Edit / Hapus
Tabel WAN lengkap dengan edit inline, hapus slot WAN, **Tambah WAN**, serta section **Port Forwarding** dengan tombol tambah, edit, dan hapus aturan.

![Detail WAN & Port Forwarding](docs/screenshots/04-detail-wan-masked.png)

### 5. Pengaturan — Operasional & Ambang Redaman Optik
Tab **Operasional** menggabungkan refresh otomatis, Periodic Inform, kredensial Connection Request global (disamarkan), dan batas **Optimal / Baik / Kritis** (dBm). Nilai ambang dipakai dashboard, filter Redaman kritis, meter RX daftar perangkat, dan klasifikasi RX di detail perangkat.

![Settings Operasional & Ambang Redaman](docs/screenshots/05-settings-optical-masked.png)

### 6. Pengaturan — Autentikasi NBI & CWMP
Aktifkan/nonaktifkan **Basic Auth** untuk GenieACS NBI (`:7557`) dan CWMP/TR-069 (`:7547`) beserta kredensialnya (disamarkan), plus rate limit request CWMP per device.

![Settings Autentikasi NBI & CWMP](docs/screenshots/06-settings-security-masked.png)

### 7. Sumber Daya — Resource Aplikasi & Server Real-time
Halaman `/resources` menampilkan CPU server vs CPU aplikasi Rust-ACS pada skala yang sama (porsi total kapasitas server), detail core (`≈ x core dari N core`), RAM/swap, load average, disk & SQLite, I/O proses, thread/FD, serta throughput jaringan dengan grafik riwayat ±5 menit.

![Penggunaan Resource](docs/screenshots/07-resources-masked.png)

### 8. Tampilan Mobile — Topbar 2 Baris
Di layar ≤640px, topbar dipecah menjadi dua baris: judul halaman + tombol menu di atas, lalu tombol aksi (bahasa, auto-refresh, tema, badge user dengan ellipsis, logout) di baris kedua sehingga tidak berhimpitan.

![Tampilan Mobile](docs/screenshots/08-mobile-dashboard-masked.png)

---

<a id="panduan-penggunaan"></a>
## 🧭 Panduan Penggunaan

1. **Login** — buka `http://<IP-SERVER>:15100` (atau `/login`). Login admin default `admin` / `admin123`; segera ganti password di **Pengaturan → Akun & Role** sebelum diekspos ke publik.
2. **Dashboard** (`/dashboard`) — ringkasan total perangkat, perangkat aktif/offline/stale, redaman kritis, antrean task, kesehatan operasional, distribusi vendor, dan daftar perangkat perlu perhatian. Kartu **Selesai / gagal** menampilkan riwayat task final; maksimal **500 riwayat terbaru** disimpan (prune otomatis), jadi `500 / 0` dengan keterangan “riwayat maks. 500” adalah batas riwayat, bukan kegagalan.
3. **Sumber Daya** (`/resources`) — pantau CPU, RAM/swap, load average, disk, SQLite, I/O proses, thread/FD, dan throughput jaringan server secara real-time. **CPU aplikasi** ditampilkan pada skala yang sama dengan CPU server (porsi total kapasitas; contoh `1.05 core dari 8 core`) dan detail **CPU per core** tersedia di panel proses. Data juga tersedia via `GET /api/resources` dan metrik Prometheus di `/metrics`.
4. **Perangkat** (`/devices`) — cari/filter/urutkan perangkat, lalu buka **Detail** untuk mengelola WAN, WLAN, LAN, User, Diagnostik, Attributes, parameter, task, dan riwayat CWMP. Aksi cepat: Summon, Refresh Parameters, Full scan, Firmware, Reboot, Factory reset.
5. **Faults** (`/faults`) & **ACS** (`/acs`) — lihat riwayat fault dan kelola preset, provision, virtual parameter, file firmware, serta antrean task.
6. **Pengaturan** (`/settings`) — tab **Operasional** (refresh, Periodic Inform, ambang optik, zona waktu), **Identitas** (brand/logo), **Keamanan** (auth NBI/CWMP & rate limit), **Akun & Role**, **Massal**, dan **Vendor**.
7. **Mobile** — di layar ≤640px sidebar menjadi drawer dan topbar menjadi 2 baris; badge user akan terpotong rapi dengan ellipsis (`…`) bila nama terlalu panjang.

---

<a id="fitur-lengkap"></a>
## ✨ Fitur Lengkap

<a id="fitur-cwmp"></a>
### 1. Core TR-069 / CWMP Engine (`:7547`)
- Mendukung **TR-098 (`InternetGatewayDevice.`)** dan **TR-181 (`Device.`)**.
- RPC lengkap: `Inform`, `GetParameterValues`, `SetParameterValues`, `AddObject`, `DeleteObject`, `Reboot`, `FactoryReset`, `Download` (Push Firmware), `ScheduleDownload`, `CancelTransfer`, `GetParameterNames`, `GetParameterAttributes`, `SetParameterAttributes`, `TransferComplete`, `GetRPCMethods`, dan `ScheduleInform`.
- **Path resolver TR-181**: path TR-098 yang dibangun otomatis (quick WiFi, provisioning, refresh) diterjemahkan ke namespace `Device.` sesuai model data perangkat.
- **TransferComplete terkorrelasi**: status unduhan firmware diperbarui berdasarkan `CommandKey`, sukses/gagal dipetakan ke task dan fault log.
- **Download / ScheduleDownload / CancelTransfer**: firmware dapat di-host lokal di ACS (`acs_files/`) dengan URL bertoken + expiry, dukungan HTTP `Range`, dan timeout `waiting_transfer` bila `TransferComplete` tidak datang. Token firmware di-refresh ulang saat dispatch agar tidak kedaluwarsa saat task antre/retry.
- **Task control & operasional**: batalkan task via `DELETE /api/tasks/{id}`, bersihkan antrean pending per device via `POST /api/devices/{id}/tasks/clear`, `/api/health` melaporkan ringkasan status task + session aktif + uptime, `/metrics` tersedia dalam format Prometheus, detail device menyertakan `cwmp_requests` (audit 50 request CWMP terakhir), dan shutdown `SIGTERM` berjalan graceful dengan checkpoint WAL.
- **Reliability event & antrean**: fallback event Inform `7 TRANSFER COMPLETE` menyelesaikan task transfer, event `1 BOOT`/reboot menggagalkan transfer yang belum selesai, riwayat 50 event Inform terakhir tersimpan, flag `writable` diekspos ke API/NBI, endpoint `GET/POST /api/devices/{id}/attributes`, batas task pending per device (`429` saat penuh), rate limit request CWMP per IP, perbandingan credential constant-time, dan cooldown + in-flight guard pada Summon/Connection Request.
- **Diagnostics**: Ping dan **Traceroute** untuk TR-098 (`TraceRouteDiagnostics`) maupun TR-181 (`Device.IP.Diagnostics.TraceRoute`) via `POST /api/devices/{id}/traceroute`, dengan refresh hasil otomatis saat event `8 DIAGNOSTICS COMPLETE`.
- **Auth CWMP opsional**: tanpa autentikasi atau **Basic Auth** (diatur dari Pengaturan).
- **Summon Instan (Connection Request)**: No-Auth, Basic Auth, dan HTTP Digest (MD5 / SHA-256), fallback kredensial global.
- **Connection Request otomatis**: kredensial dikelola dari Pengaturan global (default `acs` / `acs123`), dibaca dari ONT saat Inform dan disinkronkan saat Auto-sync aktif.
- **Anti-fault `9005` otomatis**: auto-learn subtree `GetParameterValues` dan nama parameter `SetParameterValues` yang ditolak model ONT, lalu melewati parameter tersebut pada request berikutnya. Riwayat task di-prune otomatis (500 terbaru).
- **Preset & provisioning native**: evaluasi `events`, `precondition`, dan aksi preset (`value`, `set_params`, `refresh`, `add_tag`/`remove_tag`, `reboot`, `factory_reset`, `download`) plus handler native untuk provision `bootstrap`, `default`, `inform`, `dns`, dan `disable_netsphere`. Script JS GenieACS yang belum punya handler native tidak dieksekusi (dilewati dengan aman); cooldown bisa diatur lewat setting `provision_cooldown_seconds` (default 60), dan DNS native bisa dioverride lewat `provision_dns_servers`.
- **Refresh otomatis** modul WAN/Optik, WLAN, LAN, Hosts, Device Info, User Interface saat Inform.

<a id="fitur-nbi"></a>
### 2. GenieACS-Compatible NBI API (`:7557`)
- Endpoint: `/devices`, `/devices/{id}`, `/devices/{id}/tasks`, `/devices/{id}/tags/{tag}`, `/presets`, `/provisions`, `/virtual_parameters`, `/files`, `/tasks`, `/faults`.
- Query style GenieACS: `$or`, `$and`, `$nor`, `$regex`/regex literal, `$gt/$gte/$lt/$lte`, `$ne/$in/$nin/$exists`, projection metadata & parameter.
- Tanpa limit default (mendukung `limit`/`skip` eksplisit).
- **Auth NBI opsional**: tanpa autentikasi atau **Basic Auth** (diatur dari Pengaturan); cocok untuk integrasi aplikasi/klien NBI eksternal.
- Kompatibel dengan klien GenieACS NBI eksternal (query search/filter, detail perangkat, edit WiFi/WAN, lookup pelanggan).

<a id="fitur-dashboard-ui"></a>
### 3. Dashboard & UI Modern
- Layout **sidebar + topbar**, **Dark / Light Mode** (light mode aksen coffee), mobile drawer.
- **URL persistent**: `/dashboard`, `/devices`, `/devices/<id>?tab=wan`, `/faults`, `/acs?tab=tasks`, `/resources`, `/settings`, `/import`, `/profiles`; refresh tetap di halaman yang sama, Back/Forward browser berfungsi.
- **Dua bahasa antarmuka**: Indonesia dan English, dapat diganti lewat tombol bahasa (ikon globe) di topbar maupun halaman login; pilihan tersimpan di browser.
- **Halaman login `/login`** penuh (tanpa dashboard di belakang), redirect kembali ke halaman tujuan setelah login.
- **Pagination server-side** untuk Perangkat, Tasks, Faults, dan parameter device.
- **Tag langsung dari daftar perangkat** (dialog tambah tag, tampil di tabel/kartu; hapus dari detail).
- **Port Forwarding CRUD**: tambah/edit/hapus aturan, auto pilih WAN INTERNET/PPPoE, dukungan parameter standar + ZTE.
- **WAN CRUD**: tambah WAN (PPPoE Routed, FiberHome, Bridge PPP/IP, VLAN, binding LAN/SSID otomatis mengikuti capability & parameter perangkat), edit inline, hapus WAN.
- **WLAN**: multi-SSID 2.4/5 GHz, edit SSID/password/security/channel/power, daftar client + RSSI.
- **LAN**: IP/DHCP/DNS, status port Ethernet 1–4, daftar host.
- **Diagnostik**: Ping dari ONT, Full Scan root, NTP/Time.
- **Tasks & Semua parameter** dengan pencarian/filter.
- **Status perangkat Active / Stale / Offline** (berdasarkan `last_inform` + `PeriodicInformInterval`), filter *Pending task*, metadata `last_cwmp_request`, dan aksi *Summon terpilih* bertahap.
- **Riwayat CWMP** per device (`cwmp_requests` + event Inform), **Parameter Attributes** + badge `Writable/Read-only`, dan **Traceroute** di tab Diagnostik.
- **Firmware dari UI**: upload file ke storage ACS, pilih file lokal saat *Push Firmware* (atau URL manual), dan tombol Push dari tab Files.
- **Task control**: batalkan task, bersihkan pending per device, filter status task + jumlahnya, tampilkan attempts/last_error.
- **Dashboard health operasional** (session CWMP, task per status, device aktif/stale/offline, uptime) dan setting **rate limit CWMP per device/menit** di Pengaturan → Keamanan.
- **Resource usage aplikasi & server** di `/resources`: CPU, RAM/swap, load average, disk, database SQLite, I/O proses Rust-ACS, thread/FD, dan throughput jaringan dengan grafik riwayat 5 menit; tersedia juga via `GET /api/resources` dan metrik Prometheus di `/metrics`.
- **Faults**: filter berdasarkan kode fault dan Device ID, plus link langsung ke detail perangkat.

<a id="fitur-pengaturan"></a>
### 4. Pengaturan Lengkap
- **Auto-refresh & Periodic Inform global**, pilihan modul refresh.
- **Ambang redaman optik** manual (`Optimal > Baik > Kritis`).
- **Autentikasi NBI & CWMP** (tanpa auth / Basic Auth).
- **Identitas aplikasi & logo** — upload hanya **PNG / JPG / WebP maks 2 MB** (SVG ditolak), otomatis diperkecil & dikompres ke maks 256×256 px agar halaman tetap cepat.
- **Multi akun & role**: kelola akun di **Pengaturan → Akun & Role** dengan role **Admin** (akses penuh), **Operator** (operasional perangkat/ACS/faults), dan **Viewer** (hanya baca). Login admin aktif default (`admin` / `admin123`).
- **Keamanan login**: password disimpan ter-hash, rate limit **maks 5 percobaan gagal**, lockout **15 menit**; mengubah role/status/password akun langsung **mematikan sesi login akun tersebut**.
- **Bulk provisioning tanpa script**: ubah URL ACS massal, ganti SuperUser Web GUI massal, atur Periodic Inform global, Auto-Set NTP.
- **Vendor Profiles** bawaan untuk ZTE, Huawei, FiberHome, Nokia, CIOT/ZICG/RTEG/CMCC, VSOL, CDATA, Raisecom, BDCOM, Tenda, TP-Link, Netlink, Hioso, dll. Profil bisa **ditambah, diedit, dan dihapus** dari **Pengaturan → Vendor** atau halaman **Profil Vendor**; perubahan disimpan di database sehingga tidak tertimpa saat update/install ulang.

<a id="fitur-database"></a>
### 5. Database & Performa
- SQLite WAL + connection pool (`DB_POOL_SIZE`, default 6), `busy_timeout`, `synchronous=NORMAL`, cache & temp store tuning.
- Index untuk `last_inform`, `rx_power`, `manufacturer`, `vendor_profile`, `tasks(created_at)`, `faults(created_at)`.
- Query daftar/statistik berat dipindah ke `spawn_blocking`.
- NBI `/devices` menerapkan `projection` di server, mendorong filter field umum ke SQL (query kompleks/regex tetap fallback di memori), mengambil parameter hanya untuk path yang diproyeksikan per batch (`NBI_LIST_BATCH_SIZE`, default 32) dengan query bulk, dan men-stream JSON langsung tanpa membangun `serde_json::Value` tree per device; jumlah request list berat dibatasi (`NBI_LIST_CONCURRENCY`, default 2).
- **Optimasi memori v1.1.6**: hot path CWMP/API hanya membaca key settings yang dibutuhkan (`get_setting` / `get_settings`) alih-alih menyalin seluruh tabel `settings` per request. Pada 790 ONT, RSS proses turun dari ~212 MB menjadi **~45 MB** dan CPU dari ~160% menjadi **~80%**, tanpa mengubah perilaku TR-069, provisioning, atau API.
- Import GenieACS 1-klik via NBI URL.

---

<a id="daftar-port-default"></a>
## 🔌 Daftar Port Default

| Port | Layanan | Keterangan |
| :---: | :--- | :--- |
| **`15100`** | Admin Web Dashboard | `http://<IP-SERVER>:15100` |
| **`7547`** | CWMP / TR-069 Server | ACS URL ONT: `http://<IP-SERVER>:7547/` |
| **`7557`** | GenieACS NBI API | NBI & firmware file server untuk integrasi eksternal |

---

<a id="cara-install"></a>
## 🚀 Cara Install

<a id="opsi-prebuilt"></a>
### Opsi 1 — Binary prebuilt (tanpa build)

Installer otomatis mengunduh binary siap pakai sesuai arsitektur (`x86_64`/`aarch64`) dari GitHub Releases / Forgejo Releases. Jika binary prebuilt belum/tidak tersedia, installer otomatis fallback build dari source.

```bash
git clone https://github.com/fajriyandi/Rust-ACS.git
cd Rust-ACS
sudo bash install.sh
```

Atau unduh binary langsung secara manual:

```bash
# Ganti x86_64 -> aarch64 sesuai arsitektur server
curl -fL -o rust-acs-linux-x86_64 \
  https://github.com/fajriyandi/Rust-ACS/releases/latest/download/rust-acs-linux-x86_64
chmod +x rust-acs-linux-x86_64
sudo bash install.sh
```

Variabel opsional installer:
- `RUST_ACS_BIN=/path/ke/rust-acs` — pakai binary lokal.
- `RUST_ACS_BIN_URL=<url>` — unduh binary dari URL tertentu.
- `RUST_ACS_RELEASE_BASE=<url>` — ganti base URL release (default coba GitHub lalu Forgejo).
- `RUST_ACS_FORCE_BUILD=1 sudo -E bash install.sh` — paksa build dari source (mis. setelah mengubah kode).

<a id="opsi-source"></a>
### Opsi 2 — Build dari source

```bash
git clone https://github.com/fajriyandi/Rust-ACS.git
cd Rust-ACS

# Butuh Rust toolchain:
# curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y

RUST_ACS_FORCE_BUILD=1 sudo -E bash install.sh
```

Installer mendeteksi arsitektur (`x86_64`/`aarch64`), menginstal binary ke `/opt/rust-acs`, menyalin profil ke `/opt/rust-acs/profiles`, dan membuat service systemd `rust-acs`.

> Rilis binary prebuilt dibangun otomatis oleh workflow `.github/workflows/release.yml` saat tag `v*` di-push ke GitHub. Asset yang dihasilkan: `rust-acs-linux-x86_64` dan `rust-acs-linux-aarch64` (beserta `.sha256`).
>
> Rilis `v0.1.1` juga tersedia di Forgejo: [Forgejo Releases](https://forgejo.fajriyandi.com/Yandi/Rust-ACS/releases/tag/v0.1.1). Unduh langsung:
> ```bash
> curl -fLO https://forgejo.fajriyandi.com/Yandi/Rust-ACS/releases/download/v0.1.1/rust-acs-linux-x86_64
> curl -fLO https://forgejo.fajriyandi.com/Yandi/Rust-ACS/releases/download/v0.1.1/rust-acs-linux-aarch64
> ```

<a id="update-setelah-git-pull"></a>
### Update setelah `git pull`

Asset Web UI di-embed ke dalam binary saat build, jadi setelah menarik perubahan baru binary harus diperbarui lalu service di-restart:

```bash
cd Rust-ACS
git pull
sudo bash install.sh
```

Jika `target/release/rust-acs` sudah ada tetapi lebih lama dari source (`src/`, `web/`, `Cargo.toml`, dll), `install.sh` otomatis build ulang dari source. Untuk memaksa build ulang walau binary terlihat masih baru:

```bash
RUST_ACS_FORCE_BUILD=1 sudo -E bash install.sh
```

Installer mengganti binary di `/opt/rust-acs` dan me-restart service `rust-acs`. Database di `/opt/rust-acs/rust-acs.db` tidak dihapus.

Selain itu installer sekarang:
- menghentikan service sebelum upgrade dan memastikan port `7547/7557/15100` bebas (gagal cepat dengan pesan jelas jika masih dipakai);
- mem-backup DB ke `/opt/rust-acs/rust-acs.db.bak-<tanggal>` (5 backup terbaru disimpan);
- menjalankan smoke test binary (`rust-acs --version`) sebelum dipasang;
- memakai `target/release/rust-acs` hanya jika lebih baru dari seluruh source; jika sudah stale, installer otomatis build ulang dari source. Folder `dist/` hanya dipakai sebagai upaya terakhir dan memunculkan peringatan;
- mencetak log `journalctl` lalu keluar dengan kode 1 bila service gagal start.

> Uji lokal Windows/Linux:
> ```powershell
> $env:ADMIN_PORT="3069"; $env:CWMP_PORT="7549"; $env:NBI_PORT="7557"
> cargo run --release
> ```

---

<a id="manajemen-service-backup"></a>
## ⚙️ Manajemen Service & Backup

```bash
sudo systemctl status rust-acs
sudo systemctl restart rust-acs
sudo journalctl -u rust-acs -f

# Backup database + WAL (aman saat service jalan)
sqlite3 /opt/rust-acs/rust-acs.db ".backup '/root/backup-rust-acs-$(date +%F).db'"

# Cek versi binary yang terpasang
/opt/rust-acs/rust-acs --version
```

<a id="service-gagal-start"></a>
### Service gagal start (`status=1/FAILURE`)

Exit code 1 berarti `main()` mengembalikan `Err`, dan baris penyebabnya selalu diawali `Error:`:

```bash
sudo journalctl -u rust-acs --no-pager | grep "Error:" | tail -5
```

Penyebab umum:
- `Address already in use (os error 98)` — port dipakai proses lain: `sudo ss -lntp | grep -E ':(7547|7557|15100)\b'`.
- `unable to open database file` / `disk is full` — `/opt/rust-acs` read-only atau disk penuh: cek `mount | grep /opt` dan `df -h /opt`.
- `Exec format error` / status `203/EXEC` — binary arsitektur salah atau file rusak; pasang ulang dengan `sudo bash install.sh`.

### Environment Variables
- `CWMP_PORT` (default `7547`)
- `NBI_PORT` (default `7557`)
- `ADMIN_PORT` (default `15100`)
- `DB_PATH` (default `rust-acs.db`; service memakai `/opt/rust-acs/rust-acs.db`)
- `PROFILES_DIR` (default `profiles`)
- `DB_POOL_SIZE` (default `6`)
- `NBI_LIST_BATCH_SIZE` (default `32`; jumlah device per batch query parameter pada NBI `/devices`, clamp 1–256)
- `NBI_LIST_CONCURRENCY` (default `2`; batas request NBI `/devices` berat yang berjalan bersamaan, clamp 1–16)
- `NBI_STREAM_CHUNK_BYTES` (default `16384`; ukuran buffer chunk streaming respons NBI `/devices`, clamp 1 KB–256 KB)
- `CWMP_SESSION_TIMEOUT_SECS` (default `300`; sesi CWMP yang idle dibersihkan otomatis)
- `CWMP_TASK_TIMEOUT_SECS` (default `120`; task tanpa respons CPE di-requeue dengan backoff)
- `CWMP_SUMMON_TIMEOUT_SECS` (default `7`; timeout HTTP Connection Request / Summon)
- `CWMP_SUMMON_COOLDOWN_SECS` (default `30`; cooldown per perangkat setelah Summon gagal, `0` menonaktifkan)
- `CWMP_MAX_PENDING_TASKS_PER_DEVICE` (default `200`; batas task pending per device; API/NBI membalas `429` jika penuh)
- `CWMP_RATE_LIMIT_PER_MIN` (default `1200`; batas request CWMP **per device/session** per menit, `0` menonaktifkan). Bisa dioverride lewat setting DB `cwmp_rate_limit_per_device_per_min` / `POST /api/settings`.
- `CWMP_MAX_BODY_BYTES` (default `8388608` / 8 MB; batas body request CWMP, clamp 64 KB–64 MB)
- `CWMP_TRANSFER_TIMEOUT_SECS` (default `1800`; task `waiting_transfer` gagal jika `TransferComplete` tidak diterima)
- `ACS_FILES_DIR` (default `acs_files`; direktori penyimpanan firmware)
- `ACS_FILE_MAX_BYTES` (default `134217728` / 128 MB; batas upload file firmware via NBI)
- `ACS_FILE_TOKEN_TTL_SECS` (default `3600`; masa berlaku token URL firmware)
- `ACS_FILE_TOKEN_SECRET` (opsional; secret HMAC token firmware; jika kosong dibuat otomatis dan disimpan di DB)
- `ACS_PUBLIC_URL` (opsional; base URL CWMP publik untuk URL firmware bertoken, contoh `http://acs.example.id:7547`)
- `FAULT_RETENTION_DAYS` (default `30`; hapus fault lebih lama dari N hari, `0` menonaktifkan)
- `FAULT_RETENTION_MAX_ROWS` (default `5000`; batas jumlah fault terbaru, `0` menonaktifkan)
- `FAULT_DEDUPE_WINDOW_SECS` (default `300`; fault identik per device/kode/message dalam jendela ini tidak dicatat ganda, `0` menonaktifkan)
- `DB_MAINTENANCE_INTERVAL_SECS` (default `3600`; interval maintenance loop fault/orphan/optimize)
- `RUST_LOG` (default service: `rust_acs=info,tower_http=warn`; set `rust_acs=debug` untuk diagnosa)

### Maintenance Database
Startup otomatis menghapus index lama yang redundan (`idx_device_params_dev`, `idx_device_params_path`) dan menjalankan maintenance ringan berkala (retensi fault, orphan settings, `PRAGMA optimize`). Untuk compact file SQLite secara aman, hentikan service lalu jalankan mode CLI (butuh ruang disk kosong ±2× ukuran DB untuk `VACUUM`):

```bash
sudo systemctl stop rust-acs
sudo env DB_PATH=/opt/rust-acs/rust-acs.db /opt/rust-acs/rust-acs --maintenance
sudo env DB_PATH=/opt/rust-acs/rust-acs.db /opt/rust-acs/rust-acs --vacuum
sudo systemctl start rust-acs
```

---

<a id="pemecahan-masalah"></a>
## 🩺 Pemecahan Masalah (Fault & CWMP)

Bagian ini merangkum cara membaca fault TR-069 yang dikirim perangkat, arti tiap kode fault, dan langkah diagnosa yang paling sering dibutuhkan.

### Anatomi fault CWMP

Fault **berasal dari CPE/perangkat** (atau server lawan), bukan dari ACS. ACS ini sendiri hanya mengirim fault untuk dua kasus: RPC tidak dikenal (`9000`) dan XML request rusak (`9003`). Contoh fault dari perangkat:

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

| Bagian | Arti |
| :--- | :--- |
| `faultcode` + `faultstring` | Wrapper SOAP standar. Umumnya selalu `Client` / `CWMP Fault`, **bukan** penyebab sebenarnya. |
| `detail/cwmp:Fault/FaultCode` | **Kode fault CWMP yang sebenarnya** (lihat tabel di bawah). |
| `detail/cwmp:Fault/FaultString` | Deskripsi singkat dari perangkat. |
| `cwmp:ID` di Header | ID request ACS yang sedang dijawab. Di Rust-ACS formatnya `task-<8 karakter awal UUID task>`, contoh `task-a27c3417` → task dengan ID berawalan `a27c3417`. |
| `SetParameterValuesFault` (opsional) | Detail per-parameter: `ParameterName`, `FaultCode`, `FaultString`. Kalau ada, ini penentu utama parameter mana yang ditolak. |

> Jika `FaultCode` hanya `9003` tanpa `SetParameterValuesFault`, perangkat tidak memberi tahu parameter mana yang salah — cocokkan manual dengan task yang aktif saat fault terjadi.

### Tabel kode fault CPE (TR-069)

| Kode | Arti (TR-069) | Sumber | Penyebab / tindakan umum |
| :---: | :--- | :---: | :--- |
| `9000` | Method not supported | Server | RPC tidak didukung perangkat. Cek daftar `GetRPCMethods` perangkat. |
| `9001` | Request denied | Server | Perangkat menolak tanpa alasan; sering karena sedang sibuk, update firmware, atau kebijakan vendor. Coba ulang nanti. |
| `9002` | Internal error | Server | Error internal CPE. ACS me-retry task otomatis dengan backoff. |
| `9003` | Invalid arguments | Client | Argumen RPC tidak valid — lihat bagian khusus di bawah. |
| `9004` | Resources exceeded | Server | Sumber daya CPE habis (mis. antrean download penuh). ACS me-retry otomatis. |
| `9005` | Invalid parameter name | Client | Parameter/subtree tidak dikenal model ONT. ACS auto-learn lalu melewatinya pada request berikutnya. |
| `9006` | Invalid parameter type | Client | Tipe data salah (mis. string dikirim untuk `unsignedInt`). |
| `9007` | Invalid parameter value | Client | Nilai di luar range/enum atau format salah (mis. boolean `true/false` padahal perangkat minta `1/0`). |
| `9008` | Attempt to set non-writable parameter | Client | Parameter read-only. Cek badge Writable/Read-only di tab Attributes. |
| `9009` | Notification request rejected | Server | `SetParameterAttributes` ditolak perangkat. |
| `9010` | Download failure | Server | Download firmware gagal (URL, file, ruang penyimpanan, waktu). |
| `9011` | Upload failure | Server | Upload gagal. |
| `9012` | File transfer server authentication failure | Server | Kredensial file server salah. |
| `9013` | Unsupported protocol for file transfer | Server | Skema URL (`ftp://`, `http://`) tidak didukung CPE. |
| `9014` | Download failure: unable to join multicast group | Server | Download multicast gagal. |
| `9015` | Download failure: unable to contact file server | Server | CPE tidak bisa menghubungi file server (NAT/firewall/DNS). |
| `9016` | Download failure: unable to access file | Server | File tidak ada / 403 / 404. |
| `9017` | Download failure: unable to complete download | Server | Download tidak selesai. |
| `9018` | File corrupted or unusable | Server | File firmware rusak / checksum tidak cocok. |
| `9019` | File authentication failure | Server | Signature/autentikasi file gagal. |
| `9020` | Download not completed within time window | Client | Melewati jendela waktu `ScheduleDownload`. |
| `9021` | Cancellation not permitted in current transfer state | Client | `CancelTransfer` tidak diizinkan pada state transfer saat ini. |
| `9022`–`9032` | Deployment Unit (TR-157) | Server | Error install/update/uninstall Deployment Unit. |
| `9800`–`9899` | Vendor-defined | — | Kode khusus vendor; rujuk dokumentasi vendor ONT. |

### Fault `9003` — "Invalid arguments"

`9003` berarti request valid secara XML, tetapi **argumen RPC**-nya tidak bisa diterima perangkat. Ini generik dan bisa muncul dari RPC apa pun.

Penyebab tersering:
- **SetParameterValues**: nilai tidak cocok tipe/range/enum, format boolean salah (`true/false` vs `1/0`), value kosong untuk tipe non-string, `ParameterKey` hilang/salah, parameter duplikat, atau terlalu banyak parameter dalam satu request.
- **AddObject / DeleteObject**: `ParameterKey` hilang/salah, object tidak creatable/deletable.
- **GetParameterValues / GetParameterNames**: path parsial atau wildcard tidak didukung.
- **Download / Upload**: `FileType` tidak dikenal, URL tidak valid, ada komponen `userinfo` di URL (spesifikasi mewajibkan `9003`), atau `FileSize` melebihi ruang.
- **Struktur pesan**: namespace `cwmp` salah versi, `SOAPAction` tidak cocok, `cwmp:ID` tidak di-echo, elemen wajib hilang.

Langkah diagnosa:
1. Buka halaman **Perangkat → Detail** device tersebut, lihat tab **Tasks** dan **Riwayat CWMP** — task yang menerima fault akan berstatus `failed` dengan `last_error` berisi `kode: pesan` (dan nama parameter bila perangkat mengirim `SetParameterValuesFault`).
2. Cocokkan `cwmp:ID` (`task-xxxxxxxx`) dengan task ber-ID sama untuk melihat payload/argumen yang dikirim.
3. Bandingkan argumen dengan data model perangkat (tipe, range, enum, writable).
4. Uji kirim **satu parameter per request** untuk mengisolasi parameter yang bermasalah.

### Di mana melihat fault

- **Web UI** `/faults` — filter kode fault & Device ID, kolom pesan/parameter, tombol bersihkan riwayat.
- **NBI** `GET :7557/faults` (array JSON) dan `DELETE :7557/faults/{id}`.
- **API admin** `GET /api/faults?device_id=&code=&page=&limit=` dan `DELETE /api/faults`.
- **SQLite** langsung:

```bash
sqlite3 /opt/rust-acs/rust-acs.db \
  "SELECT created_at, device_id, code, message FROM faults ORDER BY created_at DESC LIMIT 20;"
```

Body fault mentah dari perangkat disimpan di kolom `detail`, jadi detail per-parameter masih bisa diperiksa.

### Penanganan otomatis bawaan

- **Auto-learn `9005`**: nama parameter/subtree yang ditolak `9005` disimpan per device lalu dilewati pada request berikutnya. Jika `9005` datang tanpa nama parameter, task `set_params` dipecah otomatis menjadi task per parameter (isolasi). Daftar tersimpan di settings `unsupported_set_params::<device>` / `unsupported_subtrees::<device>`.
- **Fault transien `9002`/`9004`**: task di-retry otomatis dengan backoff.
- **`9005` pada `get_params` opsional**: dianggap *skipped* (bukan gagal) dengan fallback subtree WLAN.
- **Dedupe fault**: fault identik (device + channel + kode + pesan) dalam `FAULT_DEDUPE_WINDOW_SECS` (default 300 dtk) tidak dicatat ganda.
- **Retensi**: `FAULT_RETENTION_DAYS` (default 30 hari) dan `FAULT_RETENTION_MAX_ROWS` (default 5000 baris).
- **Audit 50 request CWMP terakhir** per device tersedia di field `cwmp_requests` pada detail perangkat.

### Masalah umum lainnya

| Gejala | Kemungkinan penyebab | Tindakan |
| :--- | :--- | :--- |
| Perangkat **Offline / Stale** | ACS URL salah, NAT/firewall, Periodic Inform | Pastikan ACS URL ONT `http://<IP-SERVER>:7547/`, port terbuka, `PeriodicInformInterval` wajar |
| **Summon gagal** (`401`/`403`) | Kredensial Connection Request beda | Samakan user/pass Connection Request di **Pengaturan** dan di ONT; ACS auto-sync saat Inform jika Auto-sync aktif |
| **Summon timeout** | Port Connection Request tidak bisa dijangkau dari ACS (NAT/CGNAT) | Cek IP WAN ONT & NAT port forwarding; `CWMP_SUMMON_TIMEOUT_SECS` |
| Task **stuck `waiting_transfer`** | `TransferComplete` tidak datang, URL firmware tidak bisa diakses CPE | Cek `ACS_PUBLIC_URL`, token/expiry, firewall; task gagal setelah `CWMP_TRANSFER_TIMEOUT_SECS` |
| Task **`429`** | Pending task per device penuh | Naikkan `CWMP_MAX_PENDING_TASKS_PER_DEVICE` atau bersihkan antrean lewat `POST /api/devices/{id}/tasks/clear` |
| **Rate limit** | Terlalu banyak request per device/menit | Atur `CWMP_RATE_LIMIT_PER_MIN` atau setting `cwmp_rate_limit_per_device_per_min` |
| **`9008`** | Set parameter read-only | Cek badge Writable/Read-only di tab Attributes; jangan kirim parameter tersebut |
| **`9001`** | Perangkat sibuk/lock | Ulangi nanti, cek status update/firmware perangkat |
| **`9009`** | `SetParameterAttributes` tidak didukung | Lewati notifikasi/attributes untuk model tersebut |
| **`9010`/`9015`/`9016`** | File firmware tidak bisa diakses CPE | Pastikan URL bisa dijangkau dari jaringan ONT, file ada, token belum kedaluwarsa |

### Perintah diagnosa cepat

```bash
# Fault terbaru di log service
sudo journalctl -u rust-acs --no-pager | grep -iE "fault|9003|9005" | tail -20

# 20 fault terakhir langsung dari database
sqlite3 /opt/rust-acs/rust-acs.db \
  "SELECT created_at, device_id, code, message FROM faults ORDER BY created_at DESC LIMIT 20;"

# Aktifkan log debug (verbose) via systemd drop-in
sudo systemctl edit rust-acs
# isi:
# [Service]
# Environment=RUST_LOG=rust_acs=debug
sudo systemctl restart rust-acs
sudo journalctl -u rust-acs -f
```

---

<a id="contoh-nbi-api"></a>
## 🔗 Contoh Akses NBI API (`:7557`)

Jika autentikasi NBI **nonaktif**, tanpa header auth:

```bash
curl http://<IP-SERVER>:7557/devices
```

Jika autentikasi NBI **aktif** di Pengaturan (contoh `acs` / `acs123`):

```bash
curl -u acs:acs123 "http://<IP-SERVER>:7557/devices?limit=50&skip=0"

# Kirim reboot + summon
curl -u acs:acs123 -X POST \
  "http://<IP-SERVER>:7557/devices/<DEVICE_ID>/tasks?connection_request" \
  -H "Content-Type: application/json" \
  -d '{"name":"reboot"}'

# Upload firmware
curl -u acs:acs123 -X PUT "http://<IP-SERVER>:7557/files/firmware.bin" --data-binary @firmware.bin
```

---

<a id="keamanan"></a>
## 🔐 Keamanan

- Login admin aktif secara default (`admin` / `admin123`) — **wajib diganti** sebelum diekspos ke publik.
- Kelola multi akun di **Pengaturan → Akun & Role** dengan role **Admin**, **Operator**, dan **Viewer** (read-only).
- Login dilindungi rate limit/lockout: **5 percobaan gagal → terkunci 15 menit** (per IP + username).
- Mengubah role, status, atau password akun langsung mengakhiri **semua sesi login akun tersebut**.
- **Autentikasi NBI & CWMP** dapat diaktifkan/nonaktifkan terpisah lewat **Pengaturan → Autentikasi NBI & CWMP**.
- Upload logo hanya **PNG / JPG / WebP** (maks 2 MB); SVG ditolak.
- Kredensial Connection Request default `acs` / `acs123` dan dikelola otomatis dari pengaturan global.
- Untuk produksi, disarankan: pasang reverse proxy HTTPS (Nginx/Caddy), batasi port `15100`/`7557`/`7547` dengan firewall/VPN, jalankan service sebagai user non-root, dan `chmod 600 /opt/rust-acs/rust-acs.db*`.

---

<a id="url-halaman-admin"></a>
## 🗺️ URL Halaman Admin

| URL | Halaman |
| :--- | :--- |
| `/login` | Login admin |
| `/dashboard` | Dashboard |
| `/devices` | Daftar perangkat (filter/search/page tersimpan di query URL) |
| `/devices/<device-id>?tab=wan` | Detail perangkat + tab aktif |
| `/faults` | Riwayat fault |
| `/acs?tab=tasks` | ACS Engine |
| `/resources` | Penggunaan resource aplikasi & server |
| `/settings` | Pengaturan |
| `/import` | Import GenieACS |
| `/profiles` | Profil Vendor |

---

<div align="center">
Dibangun dengan ⚡ <b>Rust + Tokio + Axum + SQLite</b> &nbsp;·&nbsp; UI <b>Vanilla JS/CSS</b> ter-embed dalam 1 binary<br>
Dikembangkan oleh <a href="https://fajriyandi.com/"><b>Fajri Yandi</b></a> &nbsp;·&nbsp; Fork &amp; edit dari <a href="https://git.alijaya.com/alijayanet/TR069-RUST">TR069-RUST</a> oleh <b>Alijaya</b>
</div>
