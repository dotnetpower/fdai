// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the logs of firewalls from any vendor.
//!
//! The vendors share the Common Event Format but not its words: one says `accept`, the next
//! `close` or `Would be Blocked`, and Cisco ASA leaves the action to the message number. A word
//! that is not known here is never taken for allowed or blocked traffic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{EgressFlowSample, FirewallThreatSample, UnreadLog};
use fdai_http_runtime::serde_json::Value;

use super::collectors::{s, ts, u};
use super::network_egress::{subnet_of, Subnet};

pub(crate) const SEEN_FIREWALL_ALLOWED: &str = "egress_seen_firewall_allowed";
pub(crate) const SEEN_FIREWALL_BLOCKED: &str = "egress_seen_firewall_blocked";
/// A product, and its vendor, whose records could be judged.
pub(crate) const SEEN_FIREWALL_PRODUCT: &str = "egress_seen_firewall_product";
pub(crate) const SEEN_FIREWALL_UNREAD: &str = "egress_seen_firewall_unread";

/// Actions of a firewall that did not really stop the traffic, whatever else the word says.
macro_rules! not_stopped {
    () => {
        "would|partial|failed"
    };
}
macro_rules! stopped {
    () => {
        "deny|denied|not allowed|drop|block|reject|refuse|prevent|reset|sinkhole|quarantin|discard|terminate|clear|shun"
    };
}
macro_rules! let_through {
    () => {
        "allow|accept|permit|pass|close|timeout|rst|start|ip-conn|alert|detect|monitor|built|teardown|forward|bypass|crypt|rewrit|inspect|continue|wait|override"
    };
}

/// Reads the rows of `R`. Only sums leave the workspace: let-through traffic to the internet,
/// threats, which `/29` was recorded, and what each product sent that could be read.
macro_rules! judge_rows {
    () => {
        concat!(
            "\
| extend Cisco = DeviceVendor has 'Cisco', \
    First = extract(@'(?:for|src) [^:\\s]+:([0-9.]+)/', 1, Message), Second = extract(@'(?:to|dst) [^:\\s]+:([0-9.]+)/', 1, Message) \
| extend Parsed = Cisco and isnotempty(First) and isnotempty(Second), Outbound = Message contains 'Built outbound' \
| extend SourceIP = case(not(Parsed), SourceIP, Outbound, Second, First), DestinationIP = case(not(Parsed), DestinationIP, Outbound, First, Second) \
| extend Act = trim(@'[\\s\"]+', tolower(case( \
    isnotempty(DeviceAction), DeviceAction, isnotempty(SimplifiedDeviceAction), SimplifiedDeviceAction, \
    Cisco and DeviceEventClassID == '106100', iff(Message has 'denied', 'denied', 'permitted'), \
    Cisco and DeviceEventClassID in ('302013', '302015', '302020', '710002'), 'built', \
    Cisco and (DeviceEventClassID startswith '1060' or DeviceEventClassID in ('710003', '710004', '710005')), 'denied', \
    DeviceVendor =~ 'FORCEPOINT' and DeviceEventClassID == '70018', 'allow', \
    DeviceVendor =~ 'FORCEPOINT' and DeviceEventClassID == '70019', 'discard', ''))) \
| extend Forcepoint = DeviceVendor =~ 'FORCEPOINT' and DeviceFacility =~ 'Inspection' and coalesce(toint(DeviceEventClassID), 0) >= 200000 \
| extend Addressed = isnotempty(SourceIP) and isnotempty(DestinationIP), \
    Inside = coalesce(ipv4_is_private(SourceIP), false), Outward = not(coalesce(ipv4_is_private(DestinationIP), true)), \
    Text = tolower(strcat(DeviceEventClassID, ' ', Activity, ' ', iff(replace_string(DeviceVendor, ' ', '') =~ 'CheckPoint', DeviceProduct, ''))), \
    Word = extract(@'(?:FTNTFGTseverity|PanOSSeverity|cp_severity)=([A-Za-z-]+)', 1, AdditionalExtensions) \
| extend Stopped = Act matches regex '",
            stopped!(),
            "' and not(Act matches regex '",
            not_stopped!(),
            "'), \
    Threat = Forcepoint or Text matches regex @'threat|spyware|virus|malware|vulnerab|intrusion|botnet|anti-bot|anomaly|exploit|wildfire|smartdefense|emulation|\\bips\\b|43000[15]' \
| extend Passed = not(Stopped) and Act matches regex '",
            let_through!(),
            "|",
            not_stopped!(),
            "' \
| extend Severity = case(Forcepoint, 'high', isnotempty(Word), Word, LogSeverity); \
union \
  (R | where Addressed and Threat and (Inside or not(Stopped)) \
     | summarize Rows = count(), LastTime = max(TimeGenerated) \
         by Vendor = DeviceVendor, Product = DeviceProduct, Class = DeviceEventClassID, Activity, Severity, Act, Inside, \
         Source = SourceIP, Destination = DestinationIP | extend Kind = 'threat'), \
  (R | where Inside and Outward and Passed and not(Threat) \
     | summarize Rows = count(), Bytes = sum(SentBytes), LastTime = max(TimeGenerated) \
         by Vendor = DeviceVendor, Product = DeviceProduct, Act, Inside, Source = SourceIP, \
         Destination = DestinationIP, Host = DestinationHostName | extend Kind = 'allowed'), \
  (R | where Inside and Outward and not(Threat) \
     | summarize Rows = countif(Passed), Blocked = countif(Stopped), Unread = countif(not(Passed) and not(Stopped)) \
         by Source = format_ipv4(SourceIP, 29) | extend Kind = 'seen'), \
  (R | extend Leaving = Addressed and Inside and Outward, Known = Passed or Stopped \
     | summarize Rows = count(), Flows = countif(Addressed), Leaves = countif(Leaving), Readable = countif(Leaving and Known), \
         Unknown = countif(Leaving and not(Known) and isnotempty(Act)), Act = take_anyif(Act, Leaving and not(Known) and isnotempty(Act)) \
         by Vendor = DeviceVendor, Product = DeviceProduct | extend Kind = 'source') \
| take 5000"
        )
    };
}

/// Firewall records in the Common Event Format, whoever made the firewall.
pub const LA_FIREWALL_15M_KQL: &str = concat!(
    "\
let R = union isfuzzy=true (datatable(DeviceVendor:string, DeviceProduct:string, DeviceEventClassID:string, Activity:string, \
    DeviceAction:string, SimplifiedDeviceAction:string, DeviceFacility:string, LogSeverity:string, SourceIP:string, DestinationIP:string, \
    DestinationHostName:string, SentBytes:long, Message:string, AdditionalExtensions:string, TimeGenerated:datetime)[]), \
  (CommonSecurityLog | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__) ",
    judge_rows!()
);

/// Palo Alto Cloud NGFW writes JSON to a table of its own.
pub const LA_CLOUD_NGFW_15M_KQL: &str = concat!(
    "\
let R = union isfuzzy=true (datatable(ident_s:string, Message:string, TimeGenerated:datetime)[]), \
  (fluentbit_CL | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__) \
| where ident_s in~ ('TRAFFIC', 'THREAT') \
| extend M = parse_json(Message) \
| project TimeGenerated, DeviceVendor = 'Palo Alto Networks', DeviceProduct = 'Cloud NGFW', DeviceEventClassID = tostring(M.sub_type), \
    Activity = ident_s, DeviceAction = tostring(M.action), SimplifiedDeviceAction = '', DeviceFacility = '', LogSeverity = tostring(M.severity), \
    SourceIP = coalesce(tostring(M.src_ip), tostring(M.src)), DestinationIP = coalesce(tostring(M.dst_ip), tostring(M.dst)), \
    DestinationHostName = '', SentBytes = tolong(M.bytes_sent), Message = '', AdditionalExtensions = '' ",
    judge_rows!()
);

/// Firewalls whose plain syslog arrives without the common format, so nothing in it can be judged.
pub const LA_FIREWALL_SYSLOG_15M_KQL: &str = "\
union isfuzzy=true (datatable(ProcessName:string, SyslogMessage:string, TimeGenerated:datetime)[]), \
  (Syslog | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ \
     | where ProcessName =~ 'filterlog' or SyslogMessage has_any ('ASA', 'FTD', 'TRAFFIC', 'THREAT', 'devname', 'RT_FLOW', 'SFW', 'firewall')) \
| extend Vendor = case(SyslogMessage matches regex @'%(ASA|FTD)-\\d', 'Cisco', \
    SyslogMessage matches regex ',(TRAFFIC|THREAT),', 'Palo Alto Networks', \
    SyslogMessage contains 'devname=' and SyslogMessage contains 'logid=', 'Fortinet', \
    SyslogMessage contains 'RT_FLOW', 'Juniper', SyslogMessage contains '\"SFW\"', 'Sophos', \
    SyslogMessage contains 'id=firewall' and SyslogMessage contains 'sn=', 'SonicWall', ProcessName =~ 'filterlog', 'pfSense', '') \
| where isnotempty(Vendor) \
| summarize Rows = count() by Vendor | extend Kind = 'syslog' \
| take 100";

/// `Some(true)` when the firewall stopped the traffic, `None` when the word is not known.
fn stopped(action: &str) -> Option<bool> {
    let has = |words: &str| words.split('|').any(|word| action.contains(word));
    if has(not_stopped!()) {
        Some(false)
    } else if has(stopped!()) {
        Some(true)
    } else {
        has(let_through!()).then_some(false)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Low,
    Medium,
    High,
}

/// Severity of a record. Each vendor numbers it differently, and Barracuda from high to low.
fn level(vendor: &str, product: &str, severity: &str) -> Level {
    let Ok(n) = severity.trim().parse::<f64>() else {
        return match severity.trim().to_ascii_lowercase().as_str() {
            "low" | "very-low" | "info" | "informational" | "information" | "notice" | "debug" => Level::Low,
            "medium" | "moderate" => Level::Medium,
            // Unknown or missing: nothing says that it is harmless.
            _ => Level::High,
        };
    };
    let vendor = vendor.to_ascii_lowercase();
    // From here on: values below the first bound are low, below the second medium.
    let (medium, high) = if vendor.contains("palo alto") {
        if !product.eq_ignore_ascii_case("PAN-OS") {
            return Level::High;
        }
        (3.0, 4.0)
    } else if vendor.contains("sonicwall") {
        (7.0, 9.0)
    } else if vendor.contains("barracuda") {
        return if n <= 2.0 { Level::High } else if n <= 3.0 { Level::Medium } else { Level::Low };
    } else {
        (4.0, 7.0)
    };
    if n < medium {
        Level::Low
    } else if n < high {
        Level::Medium
    } else {
        Level::High
    }
}

/// High threats always count, medium ones only when something inside got through with it.
fn is_threat_alert(row: &Value, blocked: bool, from_inside: bool) -> bool {
    let (vendor, product) = (s(row, "Vendor"), s(row, "Product"));
    // Palo Alto writes web filtering and file transfers as threats too, the name in either place.
    let kinds = [s(row, "Class").to_ascii_lowercase(), s(row, "Activity").to_ascii_lowercase()];
    if vendor.to_ascii_lowercase().contains("palo alto")
        && ["url", "file", "data", "wildfire"].iter().any(|k| kinds.iter().any(|have| have == k))
    {
        return false;
    }
    match level(&vendor, &product, &s(row, "Severity")) {
        Level::High => true,
        Level::Medium => from_inside && !blocked,
        Level::Low => false,
    }
}

/// Other products use the common format too, so only these are missed when they record no traffic.
const FIREWALL_VENDORS: [&str; 12] = [
    "palo alto", "fortinet", "check point", "checkpoint", "cisco", "sonicwall", "barracuda", "forcepoint", "juniper", "sophos",
    "watchguard", "stormshield",
];

/// Why the logs of a product say nothing about traffic that leaves. `None` when nothing is missed.
fn unread_reason(row: &Value) -> Option<&'static str> {
    let (leaves, readable, unknown) = (u(row, "Leaves"), u(row, "Readable"), u(row, "Unknown"));
    let vendor = s(row, "Vendor").to_ascii_lowercase();
    if s(row, "Kind") == "syslog" {
        Some("syslog")
    } else if u(row, "Flows") == 0 {
        FIREWALL_VENDORS.iter().any(|name| vendor.contains(name)).then_some("no_traffic")
    } else {
        // Messages without any action, such as the end of a session, are no unknown words.
        (leaves > 0 && (readable == 0 || unknown * 2 > leaves)).then_some("unknown_action")
    }
}

#[derive(Debug, Default)]
pub(crate) struct FirewallRows {
    pub flows: Vec<EgressFlowSample>,
    pub threats: Vec<FirewallThreatSample>,
    pub seen: Vec<(&'static str, String)>,
    /// Products whose records arrived in this cycle but cannot be judged.
    pub unread: Vec<UnreadLog>,
}

pub(crate) fn map_firewall_rows(rows: &[Value], subnets: &[Subnet], now_ms: i64) -> FirewallRows {
    let mut out = FirewallRows::default();
    for row in rows {
        let source = s(row, "Source");
        let place = subnet_of(subnets, &source);
        let subscription_id = place.map(|p| p.subscription.clone()).unwrap_or_default();
        let firewall = format!("{} {}", s(row, "Vendor"), s(row, "Product")).trim().chars().take(80).collect::<String>();
        let at = ts(row, "LastTime", now_ms);
        let action = s(row, "Act").to_ascii_lowercase();
        match s(row, "Kind").as_str() {
            "source" | "syslog" => {
                if let Some(reason) = unread_reason(row) {
                    let sample = action.chars().take(40).collect();
                    out.unread.push(UnreadLog { source: firewall, reason: String::from(reason), sample, seen_ms: now_ms });
                } else if u(row, "Readable") > 0 {
                    out.seen.push((SEEN_FIREWALL_PRODUCT, s(row, "Vendor").to_ascii_lowercase()));
                    out.seen.push((SEEN_FIREWALL_PRODUCT, firewall.to_ascii_lowercase()));
                }
            }
            "seen" => {
                let Some(place) = place else { continue };
                for (column, kind) in [("Rows", SEEN_FIREWALL_ALLOWED), ("Blocked", SEEN_FIREWALL_BLOCKED), ("Unread", SEEN_FIREWALL_UNREAD)] {
                    if u(row, column) > 0 {
                        out.seen.push((kind, place.id.clone()));
                    }
                }
            }
            "allowed" if stopped(&action) == Some(false) => {
                let host = s(row, "Host");
                out.flows.push(EgressFlowSample {
                    timestamp_ms: at,
                    subscription_id,
                    source_resource_id: source,
                    destination: if host.is_empty() { s(row, "Destination") } else { host },
                    bytes_sent: u(row, "Bytes"),
                    vnet_route_all_disabled: false,
                    telemetry_source: if firewall.is_empty() { String::from("firewall_log") } else { firewall },
                });
            }
            "threat" => {
                let from_inside = row["Inside"].as_bool().unwrap_or_else(|| s(row, "Inside").eq_ignore_ascii_case("true"));
                let blocked = stopped(&action) == Some(true);
                if !is_threat_alert(row, blocked, from_inside) {
                    continue;
                }
                out.threats.push(FirewallThreatSample {
                    timestamp_ms: at,
                    firewall,
                    from_inside,
                    source,
                    destination: s(row, "Destination"),
                    threat: format!("{} {}", s(row, "Activity"), s(row, "Class")).trim().to_string(),
                    blocked,
                    count: u(row, "Rows"),
                    resource_id: String::new(),
                    subscription_id,
                });
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
#[path = "firewall_logs_tests.rs"]
mod tests;
