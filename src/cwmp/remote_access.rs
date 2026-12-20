//! Remote web GUI access via WAN.
//!
//! TR-069 has no standard parameter for exposing the ONT web UI on the WAN
//! side. The paths below were verified against live ZTE (F670L/F679L/F660/
//! F670/F672Y/F609) and Huawei (HG8546M) devices managed by this ACS:
//!
//! - Huawei: `InternetGatewayDevice.X_HW_Security.AclServices.HTTPWanEnable`
//! - ZTE (F670L/F679L/F672Y/F609):
//!   `InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.N.*`
//! - ZTE (F660/F670):
//!   `InternetGatewayDevice.X_ZTE-COM_Security.AclServices.N.*`
//! - Tenda/TDTC: enabled by default; only the WAN remote account credentials
//!   are exposed (`X_TDTC_UserInterface.X_TDTC_WebUserInfo.WanUserName/Password`).
//! - FiberHome: `InternetGatewayDevice.X_FH_Remoteweblogin.webloginenable`
//!   is an unsigned integer bitmask. Bit `0x01` controls remote web login and
//!   the device keeps base flags `0x30` (`48`), so it reports `49` when enabled
//!   and `48` when disabled.

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

const HUAWEI_HTTP_WAN_ENABLE: &str =
    "InternetGatewayDevice.X_HW_Security.AclServices.HTTPWanEnable";
const HUAWEI_SECURITY_REFRESH: &str = "InternetGatewayDevice.X_HW_Security.";

const ZTE_SC_PREFIX: &str =
    "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.";
const ZTE_SC_REFRESH: &str =
    "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.";
const ZTE_ACL_PREFIX: &str = "InternetGatewayDevice.X_ZTE-COM_Security.AclServices.";
const ZTE_ACL_REFRESH: &str = "InternetGatewayDevice.X_ZTE-COM_Security.";

const FIBERHOME_WEBLOGIN_PATH: &str =
    "InternetGatewayDevice.X_FH_Remoteweblogin.webloginenable";
const FIBERHOME_WEBLOGIN_REFRESH: &str = "InternetGatewayDevice.X_FH_Remoteweblogin.";
const FIBERHOME_WEBLOGIN_ENABLE_BIT: u32 = 1; // 0x01: disabled=48 (0x30), enabled=49 (0x31)

#[derive(Debug, Clone, Default)]
pub struct WanRemoteAccessPlan {
    pub supported: bool,
    pub already_desired: bool,
    pub updates: Vec<Value>,
    pub add_object: Option<Value>,
    pub refresh_paths: Vec<String>,
    pub message: String,
}

fn parse_boolish(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" | "enable" | "enabled" | "aktif" => Some(true),
        "false" | "0" | "no" | "off" | "disable" | "disabled" | "nonaktif" => Some(false),
        _ => None,
    }
}

/// ZTE/Huawei firmwares may only accept `1`/`0` for booleans even though both
/// forms are valid xsd:boolean. Keep the same lexical style the CPE reports.
fn bool_literal_for_device(
    pmap: &HashMap<String, String>,
    current_path: &str,
    enable: bool,
) -> String {
    let current = if current_path.is_empty() {
        None
    } else {
        pmap.get(current_path).map(String::as_str)
    };
    let numeric_style = match current {
        Some(v) => matches!(v.trim(), "1" | "0"),
        None => [
            "InternetGatewayDevice.Firewall.Enable",
            "InternetGatewayDevice.X_HW_Security.AclServices.HTTPWanEnable",
            "InternetGatewayDevice.UserInterface.X_ZTE-COM_WebUserInfo.AdminEnable",
        ]
        .iter()
        .filter_map(|key| pmap.get(*key).map(String::as_str))
        .find(|v| matches!(v.trim(), "1" | "0" | "true" | "false"))
        .map(|v| matches!(v.trim(), "1" | "0"))
        .unwrap_or(false),
    };
    if numeric_style {
        if enable { "1" } else { "0" }.to_string()
    } else if enable {
        "true".to_string()
    } else {
        "false".to_string()
    }
}

fn is_web_service(value: &str) -> bool {
    let mut any = false;
    for token in value
        .split(',')
        .map(|part| part.trim().to_ascii_uppercase())
        .filter(|part| !part.is_empty())
    {
        any = true;
        if token != "HTTP" && token != "HTTPS" {
            return false;
        }
    }
    any
}

fn is_wan_ingress(value: &str) -> bool {
    let upper = value.trim().to_ascii_uppercase();
    let lower = value.trim().to_ascii_lowercase();
    upper.contains("WAN") || lower.contains("pppoe") || lower.contains("internet")
}

fn collect_rules(
    pmap: &HashMap<String, String>,
    prefix: &str,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut rules: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (key, value) in pmap {
        let Some(rest) = key.strip_prefix(prefix) else {
            continue;
        };
        let Some((idx, field)) = rest.split_once('.') else {
            continue;
        };
        if idx.is_empty() || !idx.chars().all(|c| c.is_ascii_digit()) || field.is_empty() {
            continue;
        }
        rules
            .entry(idx.to_string())
            .or_default()
            .insert(field.to_string(), value.clone());
    }
    rules
}

fn field<'a>(rule: &'a BTreeMap<String, String>, name: &str) -> &'a str {
    rule.get(name).map(String::as_str).unwrap_or("")
}

fn sorted_indices<T>(rules: &BTreeMap<String, T>) -> Vec<String> {
    let mut indices: Vec<String> = rules.keys().cloned().collect();
    indices.sort_by_key(|idx| idx.parse::<u32>().unwrap_or(u32::MAX));
    indices
}

fn is_tenda(vendor_profile: &str, pmap: &HashMap<String, String>) -> bool {
    vendor_profile.eq_ignore_ascii_case("tenda")
        || pmap.keys().any(|key| {
            key.contains("X_TDTC_UserInterface") || key.contains("X_TDTC_WebUserInfo")
        })
}

fn is_fiberhome(vendor_profile: &str, pmap: &HashMap<String, String>) -> bool {
    vendor_profile.eq_ignore_ascii_case("fiberhome")
        || pmap.keys().any(|key| {
            key.to_ascii_lowercase()
                .starts_with("internetgatewaydevice.x_fh_remoteweblogin.")
        })
}

fn fiberhome_weblogin_path(pmap: &HashMap<String, String>) -> String {
    pmap.keys()
        .find(|key| key.eq_ignore_ascii_case(FIBERHOME_WEBLOGIN_PATH))
        .cloned()
        .or_else(|| {
            pmap.keys()
                .find(|key| {
                    key.to_ascii_lowercase()
                        .starts_with("internetgatewaydevice.x_fh_remoteweblogin.")
                        && key
                            .to_ascii_lowercase()
                            .ends_with(".webloginenable")
                })
                .cloned()
        })
        .unwrap_or_else(|| FIBERHOME_WEBLOGIN_PATH.to_string())
}

/// Parse FiberHome's remote web login bitmask. Accept boolean aliases too for
/// firmware variants that expose the same leaf as a boolean.
fn parse_fiberhome_weblogin(value: &str) -> Option<u32> {
    let trimmed = value.trim();
    if let Ok(n) = trimmed.parse::<u32>() {
        return Some(n);
    }
    parse_boolish(trimmed).map(|enabled| {
        if enabled {
            FIBERHOME_WEBLOGIN_ENABLE_BIT
        } else {
            0
        }
    })
}

fn collect_parameters(pmap: &HashMap<String, String>, predicate: impl Fn(&str) -> bool) -> Vec<Value> {
    let mut keys: Vec<&String> = pmap.keys().filter(|key| predicate(key.as_str())).collect();
    keys.sort();
    keys.into_iter()
        .map(|key| {
            json!({
                "path": key,
                "value": pmap.get(key).cloned().unwrap_or_default(),
            })
        })
        .collect()
}

fn zte_model_uses_acl(model_name: &str) -> bool {
    let model = model_name.trim().to_ascii_uppercase();
    model == "F660" || model == "F670"
}

struct ZteScSummary {
    enabled: Option<bool>,
    active: bool,
    matching: Vec<String>,
}

fn summarize_zte_sc(rules: &BTreeMap<String, BTreeMap<String, String>>) -> ZteScSummary {
    let mut matching = Vec::new();
    let mut any_active = false;
    let mut any_unknown = false;
    for idx in sorted_indices(rules) {
        let rule = &rules[&idx];
        if !is_wan_ingress(field(rule, "Ingress")) || !is_web_service(field(rule, "ServiceType")) {
            continue;
        }
        matching.push(idx);
        let enable = parse_boolish(field(rule, "Enable"));
        let mode = field(rule, "Mode").trim().to_ascii_lowercase();
        if enable == Some(true) && mode == "accept" {
            any_active = true;
        } else if enable == Some(false) || mode == "drop" {
            // definitely inactive
        } else {
            any_unknown = true;
        }
    }
    let enabled = if any_active {
        Some(true)
    } else if any_unknown {
        None
    } else if !rules.is_empty() {
        Some(false)
    } else {
        None
    };
    ZteScSummary {
        enabled,
        active: any_active,
        matching,
    }
}

struct ZteAclSummary {
    enabled: Option<bool>,
    active: bool,
    matching: Vec<String>,
}

fn summarize_zte_acl(rules: &BTreeMap<String, BTreeMap<String, String>>) -> ZteAclSummary {
    let mut matching = Vec::new();
    let mut any_active = false;
    let mut any_unknown = false;
    for idx in sorted_indices(rules) {
        let rule = &rules[&idx];
        if !is_wan_ingress(field(rule, "INCName")) || !is_web_service(field(rule, "Service")) {
            continue;
        }
        matching.push(idx);
        let enable = parse_boolish(field(rule, "Enable"));
        let filter_target = parse_boolish(field(rule, "FilterTarget"));
        if enable == Some(true) && filter_target != Some(false) {
            any_active = true;
        } else if enable == Some(false) || filter_target == Some(false) {
            // definitely inactive
        } else {
            any_unknown = true;
        }
    }
    let enabled = if any_active {
        Some(true)
    } else if any_unknown {
        None
    } else if !rules.is_empty() {
        Some(false)
    } else {
        None
    };
    ZteAclSummary {
        enabled,
        active: any_active,
        matching,
    }
}

fn zte_refresh_candidates(model_name: &str, pmap: &HashMap<String, String>) -> Vec<String> {
    let has_acl_hint = pmap
        .keys()
        .any(|key| key.starts_with("InternetGatewayDevice.X_ZTE-COM_Security."));
    if has_acl_hint || zte_model_uses_acl(model_name) {
        vec![ZTE_ACL_REFRESH.to_string()]
    } else {
        vec![ZTE_SC_REFRESH.to_string()]
    }
}

/// Inspect cached parameters and describe the current remote-WAN state.
pub fn inspect_wan_remote_access(
    vendor_profile: &str,
    model_name: &str,
    pmap: &HashMap<String, String>,
) -> Value {
    if is_tenda(vendor_profile, pmap) {
        return json!({
            "supported": true,
            "can_toggle": false,
            "enabled": true,
            "mode": "tenda_default",
            "note": "Tenda/TDTC: akses remote via WAN aktif secara default. Ubah username/password WAN Remote User di panel login web GUI.",
            "parameters": [],
            "refresh_paths": ["InternetGatewayDevice.X_TDTC_UserInterface."],
        });
    }

    if is_fiberhome(vendor_profile, pmap) {
        let path = fiberhome_weblogin_path(pmap);
        let raw = pmap.get(&path).map(String::as_str);
        let enabled = raw
            .and_then(parse_fiberhome_weblogin)
            .map(|flags| (flags & FIBERHOME_WEBLOGIN_ENABLE_BIT) != 0);
        let parameters = collect_parameters(pmap, |key| {
            key.to_ascii_lowercase()
                .starts_with("internetgatewaydevice.x_fh_remoteweblogin.")
        });
        return json!({
            "supported": true,
            "can_toggle": true,
            "enabled": enabled,
            "mode": "fiberhome_weblogin",
            "note": if enabled.is_none() {
                "Parameter X_FH_Remoteweblogin belum terbaca di cache. Klik Refresh status remote access."
            } else {
                ""
            },
            "parameters": parameters,
            "refresh_paths": [FIBERHOME_WEBLOGIN_REFRESH],
        });
    }

    let huawei_path = pmap
        .keys()
        .find(|key| key.ends_with(".X_HW_Security.AclServices.HTTPWanEnable"))
        .cloned()
        .unwrap_or_else(|| HUAWEI_HTTP_WAN_ENABLE.to_string());
    let is_huawei = vendor_profile.eq_ignore_ascii_case("huawei")
        || pmap.contains_key(&huawei_path)
        || pmap
            .keys()
            .any(|key| key.starts_with("InternetGatewayDevice.X_HW_Security."));
    if is_huawei {
        let enabled = pmap.get(&huawei_path).and_then(|v| parse_boolish(v));
        let parameters = collect_parameters(pmap, |key| {
            key.starts_with("InternetGatewayDevice.X_HW_Security.")
                && (key.contains(".AclServices.") || key.ends_with(".X_HW_FirewallLevel"))
        });
        return json!({
            "supported": true,
            "can_toggle": true,
            "enabled": enabled,
            "mode": "huawei_acl",
            "note": if enabled.is_none() {
                "Parameter X_HW_Security belum terbaca di cache. Klik Refresh status remote access."
            } else {
                ""
            },
            "parameters": parameters,
            "refresh_paths": [HUAWEI_SECURITY_REFRESH],
        });
    }

    if vendor_profile.eq_ignore_ascii_case("zte") {
        let acl_rules = collect_rules(pmap, ZTE_ACL_PREFIX);
        let sc_rules = collect_rules(pmap, ZTE_SC_PREFIX);
        let use_acl = !acl_rules.is_empty()
            || (sc_rules.is_empty() && zte_model_uses_acl(model_name))
            || (sc_rules.is_empty()
                && pmap
                    .keys()
                    .any(|key| key.starts_with("InternetGatewayDevice.X_ZTE-COM_Security.")));

        if use_acl {
            let summary = summarize_zte_acl(&acl_rules);
            let parameters = collect_parameters(pmap, |key| {
                key.starts_with(ZTE_ACL_PREFIX)
                    || key.starts_with("InternetGatewayDevice.X_ZTE-COM_Security.AclServicesNumberOfEntries")
            });
            return json!({
                "supported": true,
                "can_toggle": true,
                "enabled": summary.enabled,
                "mode": "zte_acl",
                "note": if acl_rules.is_empty() {
                    "Aturan AclServices belum terbaca di cache. Klik Refresh status remote access."
                } else {
                    ""
                },
                "parameters": parameters,
                "refresh_paths": [ZTE_ACL_REFRESH],
            });
        }

        let summary = summarize_zte_sc(&sc_rules);
        let parameters = collect_parameters(pmap, |key| {
            key.starts_with(ZTE_SC_PREFIX)
                || key.starts_with(
                    "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4RemoteServicePortControl.",
                )
        });
        return json!({
            "supported": true,
            "can_toggle": true,
            "enabled": summary.enabled,
            "mode": "zte_service_control",
            "note": if sc_rules.is_empty() {
                "Aturan ServiceControl belum terbaca di cache. Klik Refresh status remote access."
            } else {
                ""
            },
            "parameters": parameters,
            "refresh_paths": [ZTE_SC_REFRESH],
        });
    }

    json!({
        "supported": false,
        "can_toggle": false,
        "enabled": null,
        "mode": "unsupported",
        "note": "Remote access via WAN belum didukung untuk vendor ini. Konfigurasi manual di modem atau refresh parameter terlebih dahulu.",
        "parameters": [],
        "refresh_paths": [],
    })
}

fn plan_unsupported(message: &str) -> WanRemoteAccessPlan {
    WanRemoteAccessPlan {
        supported: false,
        already_desired: false,
        updates: Vec::new(),
        add_object: None,
        refresh_paths: Vec::new(),
        message: message.to_string(),
    }
}

fn plan_huawei(
    pmap: &HashMap<String, String>,
    enable: bool,
) -> WanRemoteAccessPlan {
    let path = pmap
        .keys()
        .find(|key| key.ends_with(".X_HW_Security.AclServices.HTTPWanEnable"))
        .cloned()
        .unwrap_or_else(|| HUAWEI_HTTP_WAN_ENABLE.to_string());
    let current = pmap.get(&path).and_then(|v| parse_boolish(v));
    let target_label = if enable { "mengaktifkan" } else { "menonaktifkan" };
    if current == Some(enable) && pmap.contains_key(&path) {
        return WanRemoteAccessPlan {
            supported: true,
            already_desired: true,
            updates: Vec::new(),
            add_object: None,
            refresh_paths: vec![HUAWEI_SECURITY_REFRESH.to_string()],
            message: format!("Akses remote WAN Huawei sudah {}." , if enable { "aktif" } else { "nonaktif" }),
        };
    }
    let value = bool_literal_for_device(pmap, &path, enable);
    WanRemoteAccessPlan {
        supported: true,
        already_desired: false,
        updates: vec![json!({
            "name": path,
            "value": value,
            "type": "xsd:boolean",
        })],
        add_object: None,
        refresh_paths: vec![HUAWEI_SECURITY_REFRESH.to_string()],
        message: format!("Antrean {} HTTPWanEnable untuk {} (Huawei).", target_label, if enable { "aktif" } else { "nonaktif" }),
    }
}

fn plan_zte_sc(
    pmap: &HashMap<String, String>,
    enable: bool,
) -> WanRemoteAccessPlan {
    let rules = collect_rules(pmap, ZTE_SC_PREFIX);
    let summary = summarize_zte_sc(&rules);
    if enable {
        if summary.active {
            return WanRemoteAccessPlan {
                supported: true,
                already_desired: true,
                updates: Vec::new(),
                add_object: None,
                refresh_paths: vec![ZTE_SC_REFRESH.to_string()],
                message: "Akses HTTP/HTTPS dari WAN ZTE sudah diizinkan.".to_string(),
            };
        }
        if let Some(idx) = summary
            .matching
            .iter()
            .find(|idx| {
                let mode = field(&rules[*idx], "Mode").trim().to_ascii_lowercase();
                mode.is_empty() || mode == "accept"
            })
            .or_else(|| summary.matching.first())
        {
            // ZTE F670L rejects SetParameterValues on Mode with 9003 even
            // though Mode is readable. Toggle Enable only; existing rules
            // already carry Mode=Accept (or Drop -> cannot be enabled via
            // TR-069 on this firmware).
            let enable_lit = bool_literal_for_device(
                pmap,
                &format!("{}{}.Enable", ZTE_SC_PREFIX, idx),
                true,
            );
            let updates = vec![json!({
                "name": format!("{}{}.Enable", ZTE_SC_PREFIX, idx),
                "value": enable_lit,
                "type": "xsd:boolean",
            })];
            return WanRemoteAccessPlan {
                supported: true,
                already_desired: false,
                updates,
                add_object: None,
                refresh_paths: vec![ZTE_SC_REFRESH.to_string()],
                message: format!("Antrean izin HTTP/HTTPS WAN pada rule {} (ZTE).", idx),
            };
        }

        let new_enable_lit = bool_literal_for_device(pmap, "", true);
        let add_object = json!({
            "object_name": ZTE_SC_PREFIX,
            "refresh_paths": [ZTE_SC_REFRESH],
            "next_set_params": [
                {
                    "name": format!("{}{{NEW_INSTANCE}}.Enable", ZTE_SC_PREFIX),
                    "value": new_enable_lit,
                    "type": "xsd:boolean"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.Ingress", ZTE_SC_PREFIX),
                    "value": "WAN_ALL",
                    "type": "xsd:string"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.Mode", ZTE_SC_PREFIX),
                    "value": "Accept",
                    "type": "xsd:string"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.ServiceType", ZTE_SC_PREFIX),
                    "value": "HTTP,HTTPS",
                    "type": "xsd:string"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.Name", ZTE_SC_PREFIX),
                    "value": "ACS_WAN_WEB",
                    "type": "xsd:string"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.IPStart", ZTE_SC_PREFIX),
                    "value": "0.0.0.0",
                    "type": "xsd:string"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.IPEnd", ZTE_SC_PREFIX),
                    "value": "0.0.0.0",
                    "type": "xsd:string"
                }
            ]
        });
        return WanRemoteAccessPlan {
            supported: true,
            already_desired: false,
            updates: Vec::new(),
            add_object: Some(add_object),
            refresh_paths: vec![ZTE_SC_REFRESH.to_string()],
            message: "Antrean pembuatan rule ServiceControl HTTP/HTTPS WAN baru (ZTE).".to_string(),
        };
    }

    if summary.matching.is_empty() {
        let has_rules = !rules.is_empty();
        return WanRemoteAccessPlan {
            supported: true,
            already_desired: has_rules,
            updates: Vec::new(),
            add_object: None,
            refresh_paths: vec![ZTE_SC_REFRESH.to_string()],
            message: if has_rules {
                "Tidak ada aturan WAN HTTP/HTTPS yang perlu dinonaktifkan.".to_string()
            } else {
                "Aturan ServiceControl belum terbaca; refresh parameter untuk memastikan status.".to_string()
            },
        };
    }

    let mut updates = Vec::new();
    for idx in &summary.matching {
        // Only Enable is writable via TR-069 on ZTE F670L; setting Mode
        // returns CWMP fault 9003 Invalid arguments.
        let enable_lit = bool_literal_for_device(
            pmap,
            &format!("{}{}.Enable", ZTE_SC_PREFIX, idx),
            false,
        );
        updates.push(json!({
            "name": format!("{}{}.Enable", ZTE_SC_PREFIX, idx),
            "value": enable_lit,
            "type": "xsd:boolean",
        }));
    }
    WanRemoteAccessPlan {
        supported: true,
        already_desired: false,
        updates,
        add_object: None,
        refresh_paths: vec![ZTE_SC_REFRESH.to_string()],
        message: "Antrean penonaktifan aturan HTTP/HTTPS WAN ZTE.".to_string(),
    }
}

fn plan_zte_acl(
    pmap: &HashMap<String, String>,
    enable: bool,
) -> WanRemoteAccessPlan {
    let rules = collect_rules(pmap, ZTE_ACL_PREFIX);
    let summary = summarize_zte_acl(&rules);
    if enable {
        if summary.active {
            return WanRemoteAccessPlan {
                supported: true,
                already_desired: true,
                updates: Vec::new(),
                add_object: None,
                refresh_paths: vec![ZTE_ACL_REFRESH.to_string()],
                message: "Akses HTTP/HTTPS dari WAN ZTE sudah diizinkan (AclServices).".to_string(),
            };
        }
        if let Some(idx) = summary
            .matching
            .iter()
            .find(|idx| {
                let filter = field(&rules[*idx], "FilterTarget").trim().to_ascii_lowercase();
                filter != "false" && filter != "0"
            })
            .or_else(|| summary.matching.first())
        {
            let enable_lit = bool_literal_for_device(
                pmap,
                &format!("{}{}.Enable", ZTE_ACL_PREFIX, idx),
                true,
            );
            let updates = vec![json!({
                "name": format!("{}{}.Enable", ZTE_ACL_PREFIX, idx),
                "value": enable_lit,
                "type": "xsd:boolean",
            })];
            return WanRemoteAccessPlan {
                supported: true,
                already_desired: false,
                updates,
                add_object: None,
                refresh_paths: vec![ZTE_ACL_REFRESH.to_string()],
                message: format!("Antrean izin HTTP/HTTPS WAN pada AclServices {} (ZTE).", idx),
            };
        }
        let new_enable_lit = bool_literal_for_device(pmap, "", true);
        let new_filter_lit = bool_literal_for_device(pmap, "", true);
        let add_object = json!({
            "object_name": ZTE_ACL_PREFIX,
            "refresh_paths": [ZTE_ACL_REFRESH],
            "next_set_params": [
                {
                    "name": format!("{}{{NEW_INSTANCE}}.Enable", ZTE_ACL_PREFIX),
                    "value": new_enable_lit,
                    "type": "xsd:boolean"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.FilterTarget", ZTE_ACL_PREFIX),
                    "value": new_filter_lit,
                    "type": "xsd:boolean"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.INCName", ZTE_ACL_PREFIX),
                    "value": "WAN",
                    "type": "xsd:string"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.MinSrcIp", ZTE_ACL_PREFIX),
                    "value": "0.0.0.0",
                    "type": "xsd:string"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.MaxSrcIp", ZTE_ACL_PREFIX),
                    "value": "0.0.0.0",
                    "type": "xsd:string"
                },
                {
                    "name": format!("{}{{NEW_INSTANCE}}.Service", ZTE_ACL_PREFIX),
                    "value": "HTTP,HTTPS",
                    "type": "xsd:string"
                }
            ]
        });
        return WanRemoteAccessPlan {
            supported: true,
            already_desired: false,
            updates: Vec::new(),
            add_object: Some(add_object),
            refresh_paths: vec![ZTE_ACL_REFRESH.to_string()],
            message: "Antrean pembuatan aturan AclServices HTTP/HTTPS WAN baru (ZTE).".to_string(),
        };
    }

    if summary.matching.is_empty() {
        return WanRemoteAccessPlan {
            supported: true,
            already_desired: !rules.is_empty(),
            updates: Vec::new(),
            add_object: None,
            refresh_paths: vec![ZTE_ACL_REFRESH.to_string()],
            message: if rules.is_empty() {
                "Aturan AclServices belum terbaca; refresh parameter untuk memastikan status.".to_string()
            } else {
                "Tidak ada aturan WAN HTTP/HTTPS yang perlu dinonaktifkan.".to_string()
            },
        };
    }

    let mut updates = Vec::new();
    for idx in &summary.matching {
        let enable_lit = bool_literal_for_device(
            pmap,
            &format!("{}{}.Enable", ZTE_ACL_PREFIX, idx),
            false,
        );
        updates.push(json!({
            "name": format!("{}{}.Enable", ZTE_ACL_PREFIX, idx),
            "value": enable_lit,
            "type": "xsd:boolean",
        }));
    }
    WanRemoteAccessPlan {
        supported: true,
        already_desired: false,
        updates,
        add_object: None,
        refresh_paths: vec![ZTE_ACL_REFRESH.to_string()],
        message: "Antrean penonaktifan aturan AclServices HTTP/HTTPS WAN ZTE.".to_string(),
    }
}

fn plan_fiberhome(
    pmap: &HashMap<String, String>,
    enable: bool,
) -> WanRemoteAccessPlan {
    let path = fiberhome_weblogin_path(pmap);
    let current = pmap.get(&path).and_then(|v| parse_fiberhome_weblogin(v));
    let active = current
        .map(|flags| (flags & FIBERHOME_WEBLOGIN_ENABLE_BIT) != 0)
        .unwrap_or(false);
    if enable == active && pmap.contains_key(&path) {
        return WanRemoteAccessPlan {
            supported: true,
            already_desired: true,
            updates: Vec::new(),
            add_object: None,
            refresh_paths: vec![FIBERHOME_WEBLOGIN_REFRESH.to_string()],
            message: format!(
                "Akses remote WAN FiberHome sudah {}.",
                if enable { "aktif" } else { "nonaktif" }
            ),
        };
    }

    let target = if enable {
        (current.unwrap_or(0) | FIBERHOME_WEBLOGIN_ENABLE_BIT).to_string()
    } else {
        (current.unwrap_or(0) & !FIBERHOME_WEBLOGIN_ENABLE_BIT).to_string()
    };
    WanRemoteAccessPlan {
        supported: true,
        already_desired: false,
        updates: vec![json!({
            "name": path,
            "value": target,
            "type": "xsd:unsignedInt",
        })],
        add_object: None,
        refresh_paths: vec![FIBERHOME_WEBLOGIN_REFRESH.to_string()],
        message: if enable {
            format!(
                "Antrean pengaktifan remote web login FiberHome (webloginenable={}).",
                target
            )
        } else {
            format!(
                "Antrean penonaktifan remote web login FiberHome (webloginenable={}).",
                target
            )
        },
    }
}

/// Build the TR-069 action plan to enable/disable remote web GUI access via WAN.
pub fn plan_wan_remote_access(
    vendor_profile: &str,
    model_name: &str,
    pmap: &HashMap<String, String>,
    enable: bool,
) -> WanRemoteAccessPlan {
    if is_tenda(vendor_profile, pmap) {
        if enable {
            return WanRemoteAccessPlan {
                supported: true,
                already_desired: true,
                updates: Vec::new(),
                add_object: None,
                refresh_paths: vec!["InternetGatewayDevice.X_TDTC_UserInterface.".to_string()],
                message: "Tenda/TDTC: remote access via WAN aktif secara default; ubah kredensial WAN Remote User.".to_string(),
            };
        }
        return plan_unsupported(
            "Tenda/TDTC: akses remote WAN default aktif dan tidak memiliki flag enable/disable TR-069.",
        );
    }

    if is_fiberhome(vendor_profile, pmap) {
        return plan_fiberhome(pmap, enable);
    }

    let huawei_path = pmap
        .keys()
        .find(|key| key.ends_with(".X_HW_Security.AclServices.HTTPWanEnable"))
        .cloned()
        .unwrap_or_else(|| HUAWEI_HTTP_WAN_ENABLE.to_string());
    if vendor_profile.eq_ignore_ascii_case("huawei")
        || pmap.contains_key(&huawei_path)
        || pmap
            .keys()
            .any(|key| key.starts_with("InternetGatewayDevice.X_HW_Security."))
    {
        return plan_huawei(pmap, enable);
    }

    if vendor_profile.eq_ignore_ascii_case("zte") {
        let acl_hint = pmap
            .keys()
            .any(|key| key.starts_with("InternetGatewayDevice.X_ZTE-COM_Security."));
        if acl_hint || zte_model_uses_acl(model_name) {
            return plan_zte_acl(pmap, enable);
        }
        return plan_zte_sc(pmap, enable);
    }

    plan_unsupported("Remote access via WAN belum didukung untuk vendor ini.")
}

/// Return the refresh subtrees needed to probe remote-access state.
pub fn wan_remote_access_refresh_paths(
    vendor_profile: &str,
    model_name: &str,
    pmap: &HashMap<String, String>,
) -> Vec<String> {
    if is_tenda(vendor_profile, pmap) {
        return vec!["InternetGatewayDevice.X_TDTC_UserInterface.".to_string()];
    }
    if is_fiberhome(vendor_profile, pmap) {
        return vec![FIBERHOME_WEBLOGIN_REFRESH.to_string()];
    }
    let huawei_path = pmap
        .keys()
        .find(|key| key.ends_with(".X_HW_Security.AclServices.HTTPWanEnable"))
        .cloned()
        .unwrap_or_else(|| HUAWEI_HTTP_WAN_ENABLE.to_string());
    if vendor_profile.eq_ignore_ascii_case("huawei")
        || pmap.contains_key(&huawei_path)
        || pmap
            .keys()
            .any(|key| key.starts_with("InternetGatewayDevice.X_HW_Security."))
    {
        return vec![HUAWEI_SECURITY_REFRESH.to_string()];
    }
    if vendor_profile.eq_ignore_ascii_case("zte") {
        return zte_refresh_candidates(model_name, pmap);
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn huawei_inspect_and_disable() {
        let pmap = map(&[(
            "InternetGatewayDevice.X_HW_Security.AclServices.HTTPWanEnable",
            "true",
        )]);
        let state = inspect_wan_remote_access("huawei", "HG8546M", &pmap);
        assert_eq!(state["mode"], "huawei_acl");
        assert_eq!(state["enabled"], true);
        let plan = plan_wan_remote_access("huawei", "HG8546M", &pmap, false);
        assert!(plan.supported);
        assert_eq!(plan.updates.len(), 1);
        assert_eq!(plan.updates[0]["value"], "false");
        assert_eq!(
            plan.updates[0]["name"],
            "InternetGatewayDevice.X_HW_Security.AclServices.HTTPWanEnable"
        );
    }

    #[test]
    fn zte_service_control_toggle_and_disable_all_web_rules() {
        let pmap = map(&[
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.1.Enable",
                "true",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.1.Ingress",
                "WAN_ALL",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.1.Mode",
                "Drop",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.1.ServiceType",
                "HTTP",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.2.Enable",
                "true",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.2.Ingress",
                "WAN_ALL",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.2.Mode",
                "Accept",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.2.ServiceType",
                "HTTP,HTTPS",
            ),
        ]);
        let state = inspect_wan_remote_access("zte", "F670L", &pmap);
        assert_eq!(state["mode"], "zte_service_control");
        assert_eq!(state["enabled"], true);
        let disable = plan_wan_remote_access("zte", "F670L", &pmap, false);
        assert_eq!(disable.updates.len(), 2);
        assert!(disable
            .updates
            .iter()
            .any(|u| u["name"].as_str().unwrap().ends_with("2.Enable") && u["value"] == "false"));
        assert!(disable
            .updates
            .iter()
            .all(|u| !u["name"].as_str().unwrap().ends_with(".Mode")));
        let enable = plan_wan_remote_access("zte", "F670L", &pmap, true);
        assert!(enable.already_desired);
    }

    #[test]
    fn zte_service_control_preserves_numeric_boolean_style() {
        let pmap = map(&[
            ("InternetGatewayDevice.Firewall.Enable", "1"),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.1.Enable",
                "1",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.1.Ingress",
                "WAN_ALL",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.1.Mode",
                "Accept",
            ),
            (
                "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl.1.ServiceType",
                "HTTP",
            ),
        ]);
        let disable = plan_wan_remote_access("zte", "F670L", &pmap, false);
        assert!(disable
            .updates
            .iter()
            .any(|u| u["name"].as_str().unwrap().ends_with("1.Enable") && u["value"] == "0"));
        let enable = plan_wan_remote_access("zte", "F670L", &pmap, true);
        assert!(enable.already_desired);
        let empty = map(&[("InternetGatewayDevice.Firewall.Enable", "1")]);
        let create = plan_wan_remote_access("zte", "F670L", &empty, true);
        let obj = create.add_object.expect("add_object plan");
        assert!(obj["next_set_params"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["name"]
                .as_str()
                .unwrap()
                .ends_with("{NEW_INSTANCE}.Enable")
                && i["value"] == "1"));
    }

    #[test]
    fn zte_service_control_creates_rule_when_missing() {
        let pmap = map(&[]);
        let plan = plan_wan_remote_access("zte", "F670L", &pmap, true);
        assert!(plan.supported);
        let obj = plan.add_object.expect("add_object plan");
        assert_eq!(
            obj["object_name"],
            "InternetGatewayDevice.Firewall.X_ZTE-COM_ServiceControl.IPV4ServiceControl."
        );
        assert!(obj["next_set_params"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["name"]
                .as_str()
                .unwrap()
                .ends_with("{NEW_INSTANCE}.Mode")
                && i["value"] == "Accept"));
    }

    #[test]
    fn zte_acl_toggle() {
        let pmap = map(&[
            (
                "InternetGatewayDevice.X_ZTE-COM_Security.AclServices.1.Enable",
                "true",
            ),
            (
                "InternetGatewayDevice.X_ZTE-COM_Security.AclServices.1.FilterTarget",
                "true",
            ),
            (
                "InternetGatewayDevice.X_ZTE-COM_Security.AclServices.1.INCName",
                "omci_ipv4_pppoe_1",
            ),
            (
                "InternetGatewayDevice.X_ZTE-COM_Security.AclServices.1.Service",
                "HTTP,HTTPS",
            ),
        ]);
        let state = inspect_wan_remote_access("zte", "F660", &pmap);
        assert_eq!(state["mode"], "zte_acl");
        assert_eq!(state["enabled"], true);
        let disable = plan_wan_remote_access("zte", "F660", &pmap, false);
        assert_eq!(disable.updates.len(), 1);
        assert_eq!(disable.updates[0]["name"].as_str().unwrap().split('.').nth(2), Some("AclServices"));
        assert_eq!(disable.updates[0]["value"], "false");
        assert!(!disable.updates[0]["name"].as_str().unwrap().ends_with("FilterTarget"));
    }

    #[test]
    fn fiberhome_inspect_and_toggle_weblogin_bitmask() {
        let pmap = map(&[
            (
                "InternetGatewayDevice.X_FH_Remoteweblogin.webloginenable",
                "49",
            ),
        ]);
        let state = inspect_wan_remote_access("fiberhome", "HG6243C", &pmap);
        assert_eq!(state["mode"], "fiberhome_weblogin");
        assert_eq!(state["supported"], true);
        assert_eq!(state["can_toggle"], true);
        assert_eq!(state["enabled"], true);
        assert_eq!(state["refresh_paths"][0], FIBERHOME_WEBLOGIN_REFRESH);
        assert_eq!(state["parameters"].as_array().unwrap().len(), 1);

        let disable = plan_wan_remote_access("fiberhome", "HG6243C", &pmap, false);
        assert!(disable.supported);
        assert!(!disable.already_desired);
        assert_eq!(disable.updates.len(), 1);
        assert_eq!(
            disable.updates[0]["name"],
            "InternetGatewayDevice.X_FH_Remoteweblogin.webloginenable"
        );
        assert_eq!(disable.updates[0]["value"], "48");
        assert_eq!(disable.updates[0]["type"], "xsd:unsignedInt");

        let enable = plan_wan_remote_access("fiberhome", "HG6243C", &pmap, true);
        assert!(enable.already_desired);
        assert!(enable.updates.is_empty());
    }

    #[test]
    fn fiberhome_disabled_is_48_and_enable_sets_49() {
        let pmap = map(&[
            (
                "InternetGatewayDevice.X_FH_Remoteweblogin.webloginenable",
                "48",
            ),
        ]);
        let state = inspect_wan_remote_access("fiberhome", "HG6243C", &pmap);
        assert_eq!(state["enabled"], false);
        let enable = plan_wan_remote_access("fiberhome", "HG6243C", &pmap, true);
        assert!(enable.supported);
        assert_eq!(enable.updates.len(), 1);
        assert_eq!(enable.updates[0]["value"], "49");

        let disable = plan_wan_remote_access("fiberhome", "HG6243C", &pmap, false);
        assert!(disable.already_desired);
    }

    #[test]
    fn fiberhome_enable_from_zero_and_disable_from_one() {
        let disabled = map(&[(
            "InternetGatewayDevice.X_FH_Remoteweblogin.webloginenable",
            "0",
        )]);
        assert_eq!(
            inspect_wan_remote_access("fiberhome", "HG6243C", &disabled)["enabled"],
            false
        );
        assert_eq!(
            plan_wan_remote_access("fiberhome", "HG6243C", &disabled, true).updates[0]["value"],
            "1"
        );

        let enabled = map(&[(
            "InternetGatewayDevice.X_FH_Remoteweblogin.webloginenable",
            "1",
        )]);
        assert_eq!(
            inspect_wan_remote_access("fiberhome", "HG6243C", &enabled)["enabled"],
            true
        );
        assert_eq!(
            plan_wan_remote_access("fiberhome", "HG6243C", &enabled, false).updates[0]["value"],
            "0"
        );
    }

    #[test]
    fn fiberhome_detected_from_cached_path_without_profile() {
        let pmap = map(&[(
            "InternetGatewayDevice.X_FH_Remoteweblogin.webloginenable",
            "49",
        )]);
        assert_eq!(
            wan_remote_access_refresh_paths("unknown", "HG6243C", &pmap),
            vec![FIBERHOME_WEBLOGIN_REFRESH.to_string()]
        );
    }

    #[test]
    fn tenda_is_default_enabled_without_toggle() {
        let pmap = map(&[(
            "InternetGatewayDevice.X_TDTC_UserInterface.X_TDTC_WebUserInfo.WanUserName",
            "remote",
        )]);
        let state = inspect_wan_remote_access("tenda", "HG7", &pmap);
        assert_eq!(state["mode"], "tenda_default");
        assert_eq!(state["enabled"], true);
        assert_eq!(state["can_toggle"], false);
        let plan = plan_wan_remote_access("tenda", "HG7", &pmap, false);
        assert!(!plan.supported);
    }
}
