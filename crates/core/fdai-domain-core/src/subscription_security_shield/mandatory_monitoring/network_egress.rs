// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Ways from a network to the internet, whoever makes the firewall on them (`ex-04`, `al-30`).
//!
//! `ex-04` judges traffic that was let through. Whether it can do so is a property of each way out,
//! not of a log table: one network can be recorded while the next one is not. How the records were
//! read (Traffic Analytics, storage, a firewall) does not matter here, only for which way they arrived.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::activity_log_coverage::TELEMETRY_COVERAGE_CATEGORY;
use super::activity_log_rules::{activity_took_effect, push_violation, MandatoryArmEvent};
use super::readiness::{PolicyReadinessAdvisory, ReadinessAdvisorySeverity};
use super::{
    AttackPathSeverity, MandatoryControlFinding, MandatoryEvaluationStatus, MandatoryNotificationChannel,
    MandatoryPriority,
};

/// Where the default route of a subnet leads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WayOut {
    #[default]
    Direct,
    AzureFirewall,
    /// A virtual machine or load balancer: a firewall of another vendor, or a router.
    Appliance,
    /// A VPN or ExpressRoute gateway, so the firewall is outside Azure.
    Gateway,
    /// An address that belongs to nothing in the observed subscriptions.
    UnknownHop,
    /// No route table names a default route, and a gateway may announce one that FDAI cannot read.
    Learned,
}

impl WayOut {
    #[must_use]
    pub const fn is_guarded(self) -> bool {
        !matches!(self, Self::Direct | Self::Learned)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EgressWatch {
    /// Records of let-through traffic arrived within a day.
    Watched,
    /// The flow log is on, but nothing arrived yet.
    Waiting,
    /// The firewall sends only what it blocked, so traffic it let through stays unseen.
    BlockedOnly,
    /// Records arrive, but they do not say in known words whether traffic was let through.
    Unreadable,
    #[default]
    Unwatched,
}

/// Subnets of one network that leave it the same way.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EgressPath {
    pub network_id: String,
    pub subscription_id: String,
    pub subnets: Vec<String>,
    pub way_out: WayOut,
    /// Resource at the next hop, when it was found.
    pub guard_id: String,
    pub hop: String,
    /// Subnets of App Service, Functions, or Container Apps, which flow logs do not record.
    pub apps: bool,
    pub flow_log: bool,
    pub watch: EgressWatch,
    /// `vnet_flow_log`, `azure_firewall`, `firewall_log`.
    pub watched_by: Vec<String>,
}

/// Traffic that a firewall of any vendor called a threat.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FirewallThreatSample {
    pub timestamp_ms: i64,
    pub firewall: String,
    pub source: String,
    pub destination: String,
    pub threat: String,
    pub blocked: bool,
    /// The source is an internal address.
    pub from_inside: bool,
    pub count: u64,
    pub resource_id: String,
    pub subscription_id: String,
}

/// Large transfer to addresses that Microsoft owns and that are not public addresses of the customer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AzureEgressSample {
    pub timestamp_ms: i64,
    pub source: String,
    pub resource_id: String,
    pub subscription_id: String,
    pub destinations: Vec<String>,
    pub bytes_sent: u64,
    /// The storage accounts of the customer were compared, and none of them received this much.
    pub own_storage_ruled_out: bool,
}

/// A subnet whose way out led over a firewall and no longer does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EgressBypass {
    pub timestamp_ms: i64,
    pub subnet_id: String,
    pub subscription_id: String,
    pub guard: String,
    pub caller: String,
    pub caller_ip: String,
}

/// A firewall whose logs arrive but say nothing that can be judged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UnreadLog {
    /// Vendor and product as the log names them.
    pub source: String,
    /// `syslog` (not in the common format), `no_traffic`, or `unknown_action`.
    pub reason: String,
    /// The word for the action that is not known.
    pub sample: String,
    pub seen_ms: i64,
}

/// Evidence about ways out for one evaluation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EgressEvidence {
    pub threats: Vec<FirewallThreatSample>,
    pub azure: Vec<AzureEgressSample>,
    pub bypasses: Vec<EgressBypass>,
    /// Virtual machines, scale sets, and load balancers that default routes lead to, in lowercase.
    pub appliances: BTreeSet<String>,
}

const EX_04: &str = "fdai.mon.ex-04";
const AL_30: &str = "fdai.mon.al-30";

const APPLIANCE_DELETIONS: [&str; 5] = [
    "microsoft.compute/virtualmachines/delete",
    "microsoft.compute/virtualmachinescalesets/delete",
    "microsoft.network/loadbalancers/delete",
    "microsoft.network/networkvirtualappliances/delete",
    "paloaltonetworks.cloudngfw/firewalls/delete",
];
/// These are always firewalls or routers, so they count without being on a known way.
const ALWAYS_APPLIANCES: [&str; 2] = ["microsoft.network/networkvirtualappliances/delete", "paloaltonetworks.cloudngfw/firewalls/delete"];

#[allow(clippy::too_many_arguments)]
fn finding(
    control: &str,
    high: bool,
    (actor, source_ip): (&str, &str),
    target: &str,
    subscription: &str,
    at: i64,
    (title_en, title_ko): (String, String),
    evidence: Vec<String>,
) -> MandatoryControlFinding {
    let priority = if high { MandatoryPriority::High } else { MandatoryPriority::Medium };
    MandatoryControlFinding {
        control_id: String::from(control),
        priority,
        severity: if high { AttackPathSeverity::Critical } else { AttackPathSeverity::High },
        channel: if high { MandatoryNotificationChannel::TeamsSms } else { MandatoryNotificationChannel::TeamsOnly },
        direct_azure_alert_sms: false,
        status: MandatoryEvaluationStatus::Violated,
        actor: String::from(actor),
        source_ip: String::from(source_ip),
        target_resource: String::from(target),
        subscription_id: String::from(subscription),
        event_time_ms: at,
        title_en,
        title_ko,
        evidence,
        governance_proposal_hint: None,
    }
}

pub(super) fn evaluate_network_egress(
    evidence: &EgressEvidence,
    events: &[MandatoryArmEvent],
    high_volume_bytes: u64,
    out: &mut Vec<MandatoryControlFinding>,
) {
    for t in &evidence.threats {
        // What came from the internet and was stopped is what a firewall is for.
        if t.blocked && !t.from_inside {
            continue;
        }
        let target = if t.resource_id.is_empty() { if t.from_inside { &t.source } else { &t.destination } } else { &t.resource_id };
        let titles = if t.blocked {
            (
                format!("The firewall blocked traffic from `{}` that it calls a threat ({})", t.source, t.threat),
                format!("방화벽이 내부 주소 `{}`에서 나온 위협 통신을 막았습니다 ({}).", t.source, t.threat),
            )
        } else {
            (
                format!("The firewall let traffic through that it calls a threat (`{}` to `{}`, {})", t.source, t.destination, t.threat),
                format!("방화벽이 위협으로 본 통신을 막지 않았습니다 (`{}` → `{}`, {}).", t.source, t.destination, t.threat),
            )
        };
        out.push(finding(EX_04, !t.blocked, (&t.firewall, &t.source), target, &t.subscription_id, t.timestamp_ms, titles, vec![
            format!("firewall={}", t.firewall),
            format!("source={}", t.source),
            format!("destination={}", t.destination),
            format!("threat={}", t.threat),
            format!("blocked={}", t.blocked),
            format!("count={}", t.count),
        ]));
    }
    for a in evidence.azure.iter().filter(|a| a.bytes_sent >= high_volume_bytes) {
        let target = if a.resource_id.is_empty() { &a.source } else { &a.resource_id };
        out.push(finding(EX_04, false, ("vnet_flow_log", &a.source), target, &a.subscription_id, a.timestamp_ms, (
            format!("`{}` sent {} bytes to Azure addresses that are not known to be yours", a.source, a.bytes_sent),
            format!("`{}`에서 누구의 것인지 확인되지 않은 Azure 주소로 {}B를 보냈습니다.", a.source, a.bytes_sent),
        ), vec![
            String::from("source=vnet_flow_log"),
            format!("destination={}", a.destinations.join(",")),
            format!("bytes_sent={}", a.bytes_sent),
            format!("own_storage_ruled_out={}", a.own_storage_ruled_out),
        ]));
    }
    for b in &evidence.bypasses {
        let mut found = finding(AL_30, true, (&b.caller, &b.caller_ip), &b.subnet_id, &b.subscription_id, b.timestamp_ms, (
            format!("Traffic of a subnet no longer passes the firewall (`{}`)", b.guard),
            format!("서브넷의 통신이 더 이상 방화벽을 지나지 않습니다 (`{}`).", b.guard),
        ), vec![format!("firewall={}", b.guard), format!("caller={}", b.caller)]);
        found.direct_azure_alert_sms = true;
        out.push(found);
    }
    for ev in events.iter().filter(|ev| activity_took_effect(&ev.status)) {
        let op = ev.operation.trim().to_ascii_lowercase();
        let resource = ev.resource_id.trim().trim_end_matches('/').to_ascii_lowercase();
        if APPLIANCE_DELETIONS.contains(&op.as_str())
            && (evidence.appliances.contains(&resource) || ALWAYS_APPLIANCES.contains(&op.as_str()))
        {
            push_violation(
                out,
                AL_30,
                MandatoryPriority::High,
                true,
                ev,
                format!("A machine on the way to the internet, such as a firewall, was deleted (`{}`)", ev.operation),
                format!("인터넷으로 나가는 길에 있는 방화벽 등의 장비가 삭제되었습니다 (`{}`).", ev.operation),
                vec![format!("op={}", ev.operation), format!("caller={}", ev.caller)],
            );
        }
    }
}

/// Names the networks that nobody records and the firewalls whose logs say nothing. `None` when
/// there is nothing to say.
pub(super) fn egress_path_advisory(paths: &[EgressPath], unread: &[UnreadLog]) -> Option<PolicyReadinessAdvisory> {
    let open: Vec<&EgressPath> = paths.iter().filter(|p| p.watch != EgressWatch::Watched).collect();
    let (mut summary_en, mut summary_ko) = (Vec::new(), Vec::new());
    if !open.is_empty() {
        let by_name: BTreeSet<&str> = open.iter().map(|p| p.network_id.rsplit('/').next().unwrap_or("")).collect();
        let mut names = by_name.iter().take(5).copied().collect::<Vec<_>>().join(", ");
        if by_name.len() > 5 {
            names.push_str(", ...");
        }
        summary_en.push(format!("Internet traffic is not recorded for {} of {} network paths: {names}.", open.len(), paths.len()));
        summary_ko.push(format!("네트워크 경로 {}개 중 {}개는 인터넷 통신 기록이 없습니다: {names}.", paths.len(), open.len()));
    }
    if !unread.is_empty() {
        let products = unread.iter().take(5).map(|u| u.source.as_str()).collect::<Vec<_>>().join(", ");
        summary_en.push(format!("Firewall logs arrive that FDAI cannot judge: {products}."));
        summary_ko.push(format!("FDAI가 판단하지 못하는 방화벽 로그가 들어옵니다: {products}."));
    } else if open.iter().any(|p| p.watch == EgressWatch::BlockedOnly) {
        summary_en.push(String::from("A firewall sends only blocked traffic, so what it lets through is not seen."));
        summary_ko.push(String::from("막은 통신만 보내는 방화벽이 있어, 허용한 통신은 보이지 않습니다."));
    }
    if summary_en.is_empty() {
        return None;
    }
    let (remediation_en, remediation_ko) = if open.is_empty() {
        ("Send the traffic and threat logs of the firewall to Log Analytics in the CEF format.", "방화벽의 통신 로그와 위협 로그를 CEF 형식으로 Log Analytics에 보내세요.")
    } else {
        ("Turn on flow logs for these networks. For apps, send the allowed internet traffic of the firewall to Log Analytics.",
         "이 네트워크의 흐름 로그를 켜세요. 앱이 쓰는 서브넷은 방화벽이 허용한 인터넷 통신 로그를 Log Analytics로 보내세요.")
    };
    Some(PolicyReadinessAdvisory {
        code: "egress_paths_unwatched".to_string(),
        severity: ReadinessAdvisorySeverity::Warning,
        category: String::from(TELEMETRY_COVERAGE_CATEGORY),
        policy_key: String::from("egress_paths"),
        auto_detectable: true,
        affected_controls: vec![String::from(EX_04)],
        summary_en: summary_en.join(" "),
        summary_ko: summary_ko.join(" "),
        remediation_en: String::from(remediation_en),
        remediation_ko: String::from(remediation_ko),
    })
}

#[cfg(test)]
#[path = "network_egress_tests.rs"]
mod tests;
