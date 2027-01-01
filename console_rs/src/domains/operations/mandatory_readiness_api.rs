// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Mandatory monitoring readiness BFF (`/api/v1/operations/mandatory-monitoring-readiness`).
//!
//! The live report is owned by `core-control-plane` (`/api/v1/mandatory-monitoring/readiness`);
//! `operator-service` does not serve it. The BFF adds `console_summary`: working controls per
//! tier, and what stops the rest grouped by cause with one place to fix each.
//!
//! When Core is unconfigured, unreachable, or refuses the call, the response is the control list
//! only, marked `snapshot_kind = "offline_catalog"`. Every live count is `null` and every state is
//! `unobserved`, because nothing in it was measured.

use super::mandatory_fix_guide::{describe, CAUSE_ABSTAINED, CAUSE_NO_COST, CAUSE_NO_EVIDENCE};
use super::*;
use crate::upstream::{UpstreamClient, UpstreamOutcome};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    evaluate_mandatory_monitoring_readiness, mandatory_control_tier, MandatoryControlTier,
    MandatoryMonitoringPolicy, MandatoryMonitoringRuntimeContext, MANDATORY_CONTROL_COUNT,
};

const CORE_READINESS_PATH: &str = "/api/v1/mandatory-monitoring/readiness";

const LIVE_COUNT_KEYS: [&str; 9] = [
    "active_count",
    "active_with_caveats_count",
    "warming_up_count",
    "needs_configuration_count",
    "degraded_silence_count",
    "disabled_by_policy_count",
    "unobserved_count",
    "blocker_count",
    "warning_count",
];

static CORE_CLIENT: OnceLock<Option<UpstreamClient>> = OnceLock::new();

/// Why no live answer is available from Core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoreUnavailable {
    NotConfigured,
    /// No connection, or no answer within the upstream timeout.
    Unreachable,
    /// Core answered 401 or 403.
    Refused,
    /// Core answered 404: it predates this endpoint.
    Unsupported,
    /// Core answered with an error status or a body this Console cannot use.
    InvalidResponse,
}

impl CoreUnavailable {
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => "core_not_configured",
            Self::Unreachable => "core_unreachable",
            Self::Refused => "core_refused",
            Self::Unsupported => "core_unsupported",
            Self::InvalidResponse => "core_invalid_response",
        }
    }
}

pub(crate) fn core_client(operator_url: &str) -> Option<&'static UpstreamClient> {
    CORE_CLIENT
        .get_or_init(|| {
            crate::domains::agents::resolve_core_base_url(operator_url).map(UpstreamClient::new)
        })
        .as_ref()
}

/// Service tokens sent to Core only when configured; a loopback Core in `local-azure-cli` mode is
/// authenticated by `UpstreamClient` itself.
#[derive(Clone, Debug, Default)]
pub(crate) struct CoreServiceTokens {
    pub internal: Option<String>,
    pub operator: Option<String>,
}

impl CoreServiceTokens {
    pub(crate) fn from_env() -> Self {
        Self {
            internal: std::env::var("FDAI_INTERNAL_SERVICE_TOKEN").ok(),
            operator: std::env::var("FDAI_OPERATOR_CONTROL_TOKEN").ok(),
        }
    }

    pub(crate) fn headers(&self) -> [(&'static str, &str); 2] {
        [
            ("x-fdai-internal-token", self.internal.as_deref().unwrap_or_default().trim()),
            ("x-fdai-operator-token", self.operator.as_deref().unwrap_or_default().trim()),
        ]
    }
}

/// Reads one Core mandatory-monitoring document. `required_key` proves the body is that document.
pub(super) async fn fetch_core_document(
    core: &UpstreamClient,
    path: &str,
    required_key: &str,
    auth: Option<&str>,
    tokens: &CoreServiceTokens,
) -> Result<Value, CoreUnavailable> {
    let headers = tokens.headers();
    core_document(
        core.get_json_with_headers(path, auth, &headers).await,
        required_key,
    )
}

/// Classifies one Core answer. `required_key` proves the body is the expected document.
pub(crate) fn core_document(
    outcome: UpstreamOutcome,
    required_key: &str,
) -> Result<Value, CoreUnavailable> {
    if !outcome.reachable {
        return Err(CoreUnavailable::Unreachable);
    }
    match outcome.status {
        200 => outcome
            .payload
            .filter(|v| v.get(required_key).is_some())
            .ok_or(CoreUnavailable::InvalidResponse),
        401 | 403 => Err(CoreUnavailable::Refused),
        404 => Err(CoreUnavailable::Unsupported),
        _ => Err(CoreUnavailable::InvalidResponse),
    }
}

pub(crate) async fn fetch_core_readiness(
    core: &UpstreamClient,
    auth: Option<&str>,
    tokens: &CoreServiceTokens,
) -> Result<Value, CoreUnavailable> {
    fetch_core_document(
        core,
        CORE_READINESS_PATH,
        "total_controls_registered",
        auth,
        tokens,
    )
    .await
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub(super) fn array_of<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// A state in which nothing asks for attention. Most other states still detect, see [`watch_of`].
fn is_settled(state: &str) -> bool {
    matches!(state, "active" | "active_with_caveats")
}

/// Whether a control finds something now. Every screen, the health check and the chat count with
/// this, so that all of them say the same number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Watch {
    On,
    /// It finds everything, and a setting that is still empty makes it report normal work too.
    Tune,
    /// It finds most of it. Some records or subscriptions could not be judged, or it still learns.
    Part,
    /// It cannot see anything.
    Gap,
    /// It waits for the first check after a start of the service.
    Check,
}

impl Watch {
    const fn code(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Tune => "tune",
            Self::Part => "part",
            Self::Gap => "gap",
            Self::Check => "check",
        }
    }

    const fn detects(self) -> bool {
        matches!(self, Self::On | Self::Tune | Self::Part)
    }
}

/// Reasons that keep the records of a control away from FDAI.
fn hides_records(advisory: &Value) -> bool {
    str_of(advisory, "severity") == "blocker"
        || str_of(advisory, "category") == "telemetry_coverage"
        || matches!(
            str_of(advisory, "code"),
            "background_scheduler_disabled_by_policy"
                | "collector_feed_unobserved"
                | "log_observer_query_error"
                | "activity_log_direct_read_partial"
                | "activity_log_direct_read_failed"
                | "identity_records_not_readable"
        )
}

pub(crate) fn watch_of(report: &Value, control: &Value) -> Watch {
    let state = state_of(report, control);
    let judged = str_of(control, "evaluation_status");
    let waits = report["first_check_running"] == true && judged == "unobserved";
    if state == FIRST_CHECK || waits && !matches!(state, "disabled_by_policy" | "degraded_telemetry_silence") {
        return Watch::Check;
    }
    // Without any record nobody can tell whether all is well, whatever else is configured.
    if matches!(state, "" | "disabled_by_policy" | "degraded_telemetry_silence" | "unobserved")
        || judged == "unobserved"
        || control["nothing_read"] == true
    {
        return Watch::Gap;
    }
    let id = str_of(control, "control_id");
    let mut about = array_of(report, "advisories")
        .iter()
        .filter(|a| array_of(a, "affected_controls").iter().any(|c| c.as_str() == Some(id)));
    if state == "needs_policy_configuration" {
        // The same state stands for an empty list and for something that stops the check.
        return if about.any(|a| str_of(a, "severity") == "blocker") { Watch::Gap } else { Watch::Tune };
    }
    if state == "warming_up" || judged == "abstained" || about.any(|a| str_of(a, "category") == "telemetry_coverage") {
        return Watch::Part;
    }
    Watch::On
}

/// Whether `advisory` is the reason a control in `state` is not working. Mirrors how the engine
/// derives `operational_state` from advisories.
fn stops_control(state: &str, advisory: &Value) -> bool {
    let code = str_of(advisory, "code");
    let category = str_of(advisory, "category");
    match state {
        "disabled_by_policy" => code == "observer_disabled_by_policy",
        "degraded_telemetry_silence" => code.starts_with("telemetry_silence_"),
        "needs_policy_configuration" => {
            str_of(advisory, "severity") == "blocker" || category == "allowlist_config"
        }
        "warming_up" => category == "baseline_warmup",
        "unobserved" => hides_records(advisory),
        _ => false,
    }
}

fn tier_of(control: &Value) -> &'static str {
    let declared = str_of(control, "tier");
    let tier = match declared {
        "core" => Some(MandatoryControlTier::Core),
        "extended" => Some(MandatoryControlTier::Extended),
        // A Core that predates tiers does not send one.
        _ => mandatory_control_tier(str_of(control, "control_id")),
    };
    match tier {
        Some(MandatoryControlTier::Extended) => "extended",
        _ => "core",
    }
}

fn cause_entry(code: &str, advisory: &Value, controls: &[String]) -> Value {
    let mut entry = describe(code, advisory);
    if let Some(map) = entry.as_object_mut() {
        map.insert("code".into(), json!(code));
        map.insert("controls".into(), json!(controls));
        map.insert("severity".into(), json!(str_of(advisory, "severity")));
        for key in [
            "policy_key",
            "summary_en",
            "summary_ko",
            "remediation_en",
            "remediation_ko",
        ] {
            map.insert(key.into(), json!(str_of(advisory, key)));
        }
    }
    entry
}

/// The control for a cost surge within hours. Only budget alerts of Azure feed it.
const COST_CONTROL: &str = "fdai.mon.ex-06";

/// Set by the console for a control that the service has not judged since it started a moment ago.
const FIRST_CHECK: &str = "first_check";

/// The state of a control. Nothing is wrong yet with one that waits for its first check.
fn state_of<'a>(report: &Value, control: &'a Value) -> &'a str {
    match str_of(control, "operational_state") {
        "unobserved" if report["first_check_running"] == true => FIRST_CHECK,
        state => state,
    }
}

/// How many controls wait for their first check after a start of the service.
pub(crate) fn checking_count(report: &Value) -> usize {
    array_of(report, "controls").iter().filter(|c| watch_of(report, c) == Watch::Check).count()
}

/// `{tiers, causes, notes}`. `causes` ask for attention at one control or more, most controls first; a
/// control with two causes appears under both. `gaps` are the controls that see nothing because of it. `notes` are the advisories that stop nothing right now.
pub(crate) fn console_summary(report: &Value) -> Value {
    let controls = array_of(report, "controls");
    let advisories = array_of(report, "advisories");

    let tiers: Vec<Value> = ["core", "extended"]
        .iter()
        .map(|tier| {
            let members: Vec<Watch> = controls
                .iter()
                .filter(|c| tier_of(c) == *tier)
                .map(|c| watch_of(report, c))
                .collect();
            json!({
                "tier": tier,
                "registered": members.len(),
                "working": members.iter().filter(|w| w.detects()).count(),
                "with_conditions": members.iter().filter(|w| matches!(w, Watch::Tune | Watch::Part)).count(),
            })
        })
        .collect();

    let mut stopped_by: Vec<Vec<String>> = vec![Vec::new(); advisories.len()];
    let (mut no_evidence, mut no_cost, mut abstained) = (Vec::new(), Vec::new(), Vec::new());
    let mut gaps = Vec::new();
    for control in controls {
        let state = state_of(report, control);
        if is_settled(state) || state == FIRST_CHECK {
            continue;
        }
        let id = str_of(control, "control_id");
        let is_gap = watch_of(report, control) == Watch::Gap;
        if is_gap {
            gaps.push(id.to_string());
        }
        let mut explained = false;
        for (idx, advisory) in advisories.iter().enumerate() {
            let affects = array_of(advisory, "affected_controls")
                .iter()
                .any(|c| c.as_str() == Some(id));
            if !affects {
                continue;
            }
            // An empty list never keeps a control from seeing something, so it does not explain a gap.
            let hides = is_gap && (hides_records(advisory) || state == "disabled_by_policy" && stops_control(state, advisory));
            if hides || stops_control(state, advisory) {
                stopped_by[idx].push(id.to_string());
                explained |= hides || !is_gap;
            }
        }
        if !explained {
            let bucket = match (state, id) {
                ("warming_up", _) if !is_gap => &mut abstained,
                (_, COST_CONTROL) => &mut no_cost,
                _ => &mut no_evidence,
            };
            bucket.push(id.to_string());
        }
    }

    let mut causes = Vec::new();
    let mut notes = Vec::new();
    for (advisory, stopped) in advisories.iter().zip(&stopped_by) {
        let code = str_of(advisory, "code");
        if stopped.is_empty() {
            let affected: Vec<String> = array_of(advisory, "affected_controls")
                .iter()
                .filter_map(|c| c.as_str().map(String::from))
                .collect();
            notes.push(cause_entry(code, advisory, &affected));
        } else {
            causes.push(cause_entry(code, advisory, stopped));
        }
    }
    let console_causes = [
        (
            CAUSE_NO_EVIDENCE,
            no_evidence,
            "FDAI has not received any log or check result for these controls, so it does not report them as healthy.",
            "이 항목의 로그나 점검 결과가 아직 들어오지 않아 정상으로 표시하지 않습니다.",
        ),
        (
            CAUSE_NO_COST,
            no_cost,
            "FDAI reports a rise of the daily cost after two days, when Azure has completed it. A budget alert from Azure is needed to notice it within hours.",
            "하루 비용이 크게 늘면 Azure가 금액을 확정하는 이틀 뒤에 알립니다. 몇 시간 안에 알려면 Azure 예산 경보를 받아야 합니다.",
        ),
        (
            CAUSE_ABSTAINED,
            abstained,
            "The last check ran but did not have enough data to decide.",
            "마지막 점검은 실행되었지만 판단에 필요한 자료가 부족했습니다.",
        ),
    ];
    for (code, controls, summary_en, summary_ko) in console_causes {
        if !controls.is_empty() {
            let advisory = json!({
                "severity": "warning", "summary_en": summary_en, "summary_ko": summary_ko,
            });
            causes.push(cause_entry(code, &advisory, &controls));
        }
    }
    // What keeps controls blind comes with the ones it blinds; the rest only makes them less exact.
    for cause in &mut causes {
        let code = str_of(cause, "code").to_string();
        let blinds = code == CAUSE_NO_EVIDENCE
            || code == CAUSE_NO_COST
            || code == "observer_disabled_by_policy"
            || advisories.iter().any(|a| str_of(a, "code") == code && hides_records(a));
        let blind: Vec<Value> = array_of(cause, "controls").iter().filter(|id| blinds && gaps.iter().any(|gap| *id == gap)).cloned().collect();
        cause["gaps"] = json!(blind);
    }
    causes.sort_by_key(|c| std::cmp::Reverse(array_of(c, "controls").len()));
    json!({ "tiers": tiers, "causes": causes, "notes": notes })
}

pub(super) fn live_response(mut report: Value) -> Value {
    let summary = console_summary(&report);
    let watch: Vec<&'static str> = array_of(&report, "controls").iter().map(|c| watch_of(&report, c).code()).collect();
    for (control, watch) in report.get_mut("controls").and_then(Value::as_array_mut).into_iter().flatten().zip(watch) {
        control["watch"] = json!(watch);
    }
    if report["first_check_running"] == true {
        for control in report.get_mut("controls").and_then(Value::as_array_mut).into_iter().flatten() {
            if control["operational_state"] == "unobserved" {
                control["operational_state"] = json!(FIRST_CHECK);
            }
        }
    }
    if let Some(map) = report.as_object_mut() {
        map.insert("snapshot_kind".into(), json!("live"));
        map.insert("console_summary".into(), summary);
    }
    report
}

/// Adds the critical and the high alerts of each control that nobody has checked. The judgment of a
/// control that watches events is compliant again after its window, while its alert still waits for a
/// person. Nothing is added when the alerts could not be read.
pub(super) fn add_open_alerts(body: &mut Value, urgent: &Value) {
    if urgent["measurement_status"] != "measured" {
        return;
    }
    for (list, field) in [("alerts", "open_critical_alerts"), ("watch_alerts", "open_high_alerts")] {
        let mut open: std::collections::HashMap<String, u64> = Default::default();
        for control in array_of(urgent, list).iter().flat_map(ops_repo::alert_controls) {
            *open.entry(control).or_default() += 1;
        }
        for control in body.get_mut("controls").and_then(Value::as_array_mut).into_iter().flatten() {
            let count = open.get(str_of(control, "control_id")).copied().unwrap_or(0);
            control[field] = json!(count);
        }
    }
    // Part of both counts: the resource is gone, and nobody has checked what was done to it.
    let lists = ["alerts", "watch_alerts"].into_iter().flat_map(|list| array_of(urgent, list));
    let gone: Vec<String> = lists.filter(|alert| alert["target_deleted"] == true).flat_map(ops_repo::alert_controls).collect();
    for control in body.get_mut("controls").and_then(Value::as_array_mut).into_iter().flatten() {
        let count = gone.iter().filter(|id| *id == str_of(control, "control_id")).count();
        control["open_deleted_target_alerts"] = json!(count);
    }
}

/// The control list without any claim about the current state.
pub(super) fn offline_response(reason: CoreUnavailable) -> Value {
    let report = evaluate_mandatory_monitoring_readiness(
        &MandatoryMonitoringPolicy::default(),
        &MandatoryMonitoringRuntimeContext {
            observer_enabled: true,
            live_observer_connected: false,
            policy_source: String::from("offline_console_catalog"),
            ..MandatoryMonitoringRuntimeContext::default()
        },
    );
    let mut body = serde_json::to_value(report).unwrap_or_else(|_| {
        json!({ "false_healthy_blocked": true, "total_controls_registered": MANDATORY_CONTROL_COUNT })
    });
    // Advisories computed from an empty default policy would claim gaps the real policy may not
    // have. Only the static Azure prerequisites hold without asking Core.
    let mut kept = Vec::new();
    if let Some(list) = body.get_mut("advisories").and_then(Value::as_array_mut) {
        list.retain(|a| a.get("auto_detectable") == Some(&Value::Bool(false)));
        kept = list.iter().map(|a| str_of(a, "code").to_string()).collect();
    }
    if let Some(controls) = body.get_mut("controls").and_then(Value::as_array_mut) {
        for control in controls {
            control["operational_state"] = json!("unobserved");
            control["evaluation_status"] = json!("unobserved");
            if let Some(codes) = control
                .get_mut("advisory_codes")
                .and_then(Value::as_array_mut)
            {
                codes.retain(|c| c.as_str().is_some_and(|c| kept.iter().any(|k| k == c)));
            }
        }
    }
    for key in LIVE_COUNT_KEYS {
        body[key] = Value::Null;
    }
    body["overall_status"] = json!("offline_catalog_only");
    body["live_observer_connected"] = json!(false);
    body["snapshot_kind"] = json!("offline_catalog");
    body["unavailable_reason"] = json!(reason.code());
    body["console_summary"] = Value::Null;
    body
}

pub(super) async fn api_operations_mandatory_monitoring_readiness(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let tokens = CoreServiceTokens::from_env();
    let report = async {
        match core_client(&state.operator_url) {
            Some(core) => fetch_core_readiness(core, auth_header_str(&headers), &tokens).await,
            None => Err(CoreUnavailable::NotConfigured),
        }
    };
    let (result, urgent) = tokio::join!(report, ops_repo::fetch_urgent_alerts(&state.db));
    let body = match result {
        Ok(report) => {
            let mut body = live_response(report);
            add_open_alerts(&mut body, &urgent);
            body
        }
        Err(reason) => offline_response(reason),
    };
    json_no_store_response(StatusCode::OK, body)
}
