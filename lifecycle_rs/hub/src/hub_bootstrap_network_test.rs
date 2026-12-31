// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Network checks before Dry Run for Lifecycle Hub `/setup`.
//!
//! - Preflight runs the read-only hub check and shows each line as a setup check.
//! - The network test runs the reviewed deploy command with `--prepare-network`. It
//!   creates the resource group, VNet, peering and route, then tests each channel from inside.
//! - The test is recommended for a `udr` plan. A live run without that proof needs the operator's
//!   explicit word. A Dry Run changes nothing in Azure, so it never needs the test.
//! - A failed installation that a blocked address can explain offers the test again. That test acts on
//!   the retained plan and never changes the record of the failed run or its resume point.

use super::resume::RetainedExecutionPlan;
use super::*;
use crate::hub_bootstrap_egress::{
    evidence_line, network_gate, network_test_status, parse_network_checks, parse_network_evidence, run_network_check,
    NETWORK_COMMAND_PREFIX, NetworkCheck, NetworkTestRecord, NetworkTestScope, NETWORK_CHECK_PREFIX, NETWORK_CHECK_TIMEOUT_SECS, NETWORK_EVIDENCE_PREFIX,
};
use crate::hub_bootstrap_exec::{
    redact_log_secrets, run_exec_spec_observed, ExecTimeouts, FailureClassification, LineObserver,
};

pub(super) const NETWORK_TEST_JOB_KIND: &str = "prepare_network";

/// Session state of the network checks. The deploy `execution` record is never replaced.
#[derive(Clone, Debug, Default)]
pub(super) struct NetworkTestState {
    /// Read-only check results and the inputs they belong to.
    pub preflight: Option<(String, Vec<NetworkCheck>)>,
    pub live: Option<LiveCheck>,
    pub job: Option<BootstrapExecutionRecord>,
    pub record: Option<NetworkTestRecord>,
    pub diagnosis: Option<Value>,
    pub progress: NetworkTestProgress,
    /// Job of the failed installation that this test examines. `None` for a test of an open plan.
    pub after_run: Option<String>,
}

/// The read-only check on screen: what it runs now, or what it ran for the current values.
#[derive(Clone, Debug, Default)]
pub(super) struct LiveCheck {
    key: String,
    running: bool,
    commands: Vec<String>,
    checks: Vec<NetworkCheck>,
}

impl LiveCheck {
    fn observe(&mut self, line: &str) {
        if let Some(command) = line.strip_prefix(NETWORK_COMMAND_PREFIX) {
            if self.commands.len() < 100 {
                self.commands.push(redact_log_secrets(command).chars().take(400).collect());
            }
        } else if let Some(check) = parse_network_checks(line).pop() {
            self.checks.retain(|c| c.id != check.id);
            self.checks.push(check);
        }
    }
}

/// What the running test does now. It is information only: the result comes from the finished run.
#[derive(Clone, Debug, Default)]
pub(super) struct NetworkTestProgress {
    pub step: Option<String>,
    pub checks: Vec<NetworkCheck>,
    pub vnet_cidr: Option<String>,
}

const NETWORK_VNET_CIDR_PREFIX: &str = "FDAI_NETWORK_VNET_CIDR=";
const NETWORK_STEP_PREFIX: &str = "FDAI_NETWORK_STEP=";
const NETWORK_STEPS: [&str; 8] = ["hub", "vnet", "peering", "route", "subnets", "probe", "channels", "cleanup"];

impl NetworkTestProgress {
    /// Applies one output line. Returns false when the line says nothing about progress.
    fn observe(&mut self, line: &str) -> bool {
        if let Some((_, step)) = line.split_once(NETWORK_STEP_PREFIX) {
            let known = NETWORK_STEPS.iter().find(|s| **s == step.trim());
            if let Some(step) = known {
                self.step = Some((*step).to_string());
            }
            return known.is_some();
        }
        if let Some((_, cidr)) = line.split_once(NETWORK_VNET_CIDR_PREFIX) {
            self.vnet_cidr = crate::hub_bootstrap_validation::validate_vnet_cidr(cidr).ok();
            return self.vnet_cidr.is_some();
        }
        let Some(check) = parse_network_checks(line).pop() else { return false };
        match self.checks.iter().position(|c| c.id == check.id) {
            Some(at) => self.checks[at] = check,
            // The test prints a small fixed set, so a longer list does not come from it.
            None if self.checks.len() < 64 => self.checks.push(check),
            None => return false,
        }
        true
    }
}

/// Log lines for the checks that need attention, so the log still names them after the page moves on.
fn finding_lines(checks: &[NetworkCheck]) -> Vec<String> {
    checks
        .iter()
        .filter(|c| c.status != "pass")
        .map(|c| format!("Network check {} ({}): {}", c.id, c.status, c.detail))
        .collect()
}

/// True when the address failed at the name lookup, so no firewall rule for the address can fix it.
fn failed_at_dns(check: &NetworkCheck) -> bool {
    ["DNS name does not resolve", "DNS lookup timed out"].iter().any(|text| check.detail.contains(text))
}

/// True when the address accepted the connection and then went silent or broke TLS, so a rule for the
/// port alone cannot fix it.
fn failed_after_tcp(check: &NetworkCheck) -> bool {
    [": The TCP connection opens, but", ": TLS works, but", ": TLS failed."].iter().any(|text| check.detail.contains(text))
}

/// The name to allow in the firewall. The test uses the sign-in addresses of the region, and Azure can
/// move to another one of the same domain, so the list before the installation names the domain.
fn firewall_name(host: &str) -> String {
    [".login.microsoft.com", ".identity.azure.net"]
        .into_iter()
        .find(|domain| host.ends_with(domain))
        .map_or_else(|| host.to_string(), |domain| format!("*{domain}"))
}

/// Explains a failed run. The check lines are results, not errors: the "timed out" of a blocked
/// address must not read as Azure throttling. A handoff or a real Azure error keeps its own text.
fn diagnose(log_tail: &str, checks: &[NetworkCheck]) -> FailureClassification {
    let is_result = |l: &str| l.contains(NETWORK_CHECK_PREFIX) || l.contains(NETWORK_EVIDENCE_PREFIX);
    let errors: Vec<&str> = log_tail.lines().filter(|l| !is_result(l)).collect();
    let base = classify_bootstrap_failure(&errors.join("\n"));
    let failed: Vec<&NetworkCheck> = checks.iter().filter(|c| c.status == "fail").collect();
    if base.category != "deployment_error" || failed.is_empty() {
        return base;
    }
    let (dns, rest): (Vec<&NetworkCheck>, Vec<&NetworkCheck>) =
        failed.into_iter().filter(|c| c.id.starts_with("channel:")).partition(|c| failed_at_dns(c));
    let (filtered, blocked): (Vec<&NetworkCheck>, Vec<&NetworkCheck>) = rest.into_iter().partition(|c| failed_after_tcp(c));
    let names = |checks: &[&NetworkCheck]| checks.iter().filter_map(|c| c.id.strip_prefix("channel:")).map(firewall_name).collect::<Vec<_>>().join(", ");
    let (category, remediation, remediation_ko) = if dns.is_empty() && filtered.is_empty() && blocked.is_empty() {
        (
            "network_check_problem",
            String::from("Fix the failed checks in the test results, then test again."),
            String::from("테스트 결과의 실패 항목을 고친 뒤 다시 테스트하세요."),
        )
    } else {
        let (mut en, mut ko) = (Vec::new(), Vec::new());
        if !dns.is_empty() {
            let hosts = names(&dns);
            en.push(format!("The new VNet cannot look up the names of these required addresses: {hosts}. If the VNet uses its own DNS servers, check that they answer the VNet range and that port 53 (UDP and TCP) to them is open."));
            ko.push(format!("새 VNet에서 필수 주소의 이름을 DNS로 조회하지 못했습니다: {hosts}. VNet에 사용자 지정 DNS 서버를 쓰고 있다면, 그 서버가 이 VNet 대역에 응답하는지와 서버로 가는 53번 포트(UDP, TCP)가 열려 있는지 확인하세요."));
        }
        if !blocked.is_empty() {
            let hosts = names(&blocked);
            en.push(format!("The new VNet cannot reach these required addresses: {hosts}. Allow outbound TCP 443 from the VNet range on the hub firewall, and check that the firewall translates (SNAT) this range and sends the answers back."));
            ko.push(format!("새 VNet에서 필수 주소에 연결하지 못했습니다: {hosts}. 허브 방화벽에서 이 VNet 대역의 아웃바운드 TCP 443을 허용하고, 방화벽이 이 대역의 주소를 변환(SNAT)하고 응답을 되돌려 보내는지 확인하세요."));
        }
        if !filtered.is_empty() {
            let hosts = names(&filtered);
            en.push(format!("These required addresses accept the TCP connection, but the HTTPS connection does not complete: {hosts}. An open port 443 is not enough: allow the addresses in the URL or application filter of the hub firewall, exclude them from TLS inspection, and check the packet size (MTU) on the path."));
            ko.push(format!("다음 필수 주소는 TCP 연결은 되지만 HTTPS 연결이 완료되지 않습니다: {hosts}. 443번 포트를 여는 것만으로는 부족합니다. 허브 방화벽의 URL 필터나 애플리케이션 필터에서 이 주소를 허용하고, TLS 검사 대상에서 제외하고, 경로의 패킷 크기(MTU)를 확인하세요."));
        }
        en.push(String::from("Then test again."));
        ko.push(String::from("그런 다음 다시 테스트하세요."));
        let category = match (blocked.is_empty(), filtered.is_empty()) {
            (false, _) => "network_channel_blocked",
            (true, false) => "network_tls_incomplete",
            (true, true) => "network_dns_problem",
        };
        (category, en.join(" "), ko.join(" "))
    };
    FailureClassification {
        category: String::from(category),
        retryable: true,
        remediation,
        remediation_ko,
        ..base
    }
}

/// Shows the output of the running job on the status page. Lines of an older job are ignored.
fn progress_observer(ctx: &Arc<BootstrapContext>, job_id: &str) -> LineObserver {
    let (ctx, job_id) = (Arc::clone(ctx), job_id.to_string());
    let on_script_line = live_log::script_line_observer(&ctx, &job_id, None);
    Arc::new(move |raw: &str| {
        if !raw.contains("FDAI_NETWORK_") {
            on_script_line(raw);
            return;
        }
        let line = redact_log_secrets(raw);
        if let Ok(mut s) = ctx.session.write() {
            let test = &mut s.network_test;
            if test.job.as_ref().is_some_and(|j| j.job_id == job_id && j.status == "running") {
                test.progress.observe(&line);
            }
        }
    })
}

impl NetworkTestState {
    pub(super) fn is_running(&self) -> bool {
        self.job.as_ref().is_some_and(|e| e.status == "running")
    }
}

fn plan_fingerprint(plan: &RetainedExecutionPlan) -> String {
    NetworkTestScope {
        install_target: &plan.install_target,
        runtime_platform: &plan.runtime_platform,
        network_access_mode: &plan.network_access_mode,
        subscription_id: plan.subscription_id.as_deref(),
        resource_group: &plan.resource_group,
        region: &plan.region,
        vnet_name: plan.vnet_name.as_deref(),
        vnet_cidr: plan.vnet_cidr.as_deref(),
        release_hub_url: &plan.release_hub_url,
        egress: &plan.egress,
    }
    .fingerprint()
}

/// The test creates resources, so it needs the same opt-in as a live deployment.
fn can_run_test(ctx: &BootstrapContext) -> bool {
    #[cfg(test)]
    if let Some((_, force_live)) = ctx.test_script_override {
        return force_live;
    }
    let _ = ctx;
    is_live_bootstrap_execute_enabled()
}

/// Reports a live plan whose network is not proven. Resume never reaches this gate.
pub(super) fn check_decision_gate(
    ctx: &BootstrapContext,
    guard: &BootstrapSessionState,
    review: &Value,
) -> Result<(), &'static str> {
    let plan = resume::plan_from_review(guard, &ctx.hub, review, false);
    network_gate(
        &plan.network_access_mode,
        &plan.egress,
        &plan_fingerprint(&plan),
        guard.network_test.record.as_ref(),
    )
}

/// Failure causes that a blocked address can explain. A quota, a policy or a missing permission
/// cannot, so a test after such a failure would only cost time and money.
const NETWORK_FAILURES: [&str; 6] = [
    "acr_pull_rbac_propagation",
    "transient_dns_propagation",
    "executor_timeout",
    "aca_managed_environment_network_error",
    "private_networking_error",
    "deployment_error",
];

/// The failed installation that a network test can examine, with the plan that it used.
fn failed_run(s: &BootstrapSessionState) -> Option<(&RetainedExecutionPlan, &BootstrapExecutionRecord)> {
    let (plan, exec) = (s.retained_plan.as_ref()?, s.execution.as_ref()?);
    // A failure without a diagnosis has an unknown cause, the same as the default category.
    let category = s
        .last_failure_diagnosis
        .as_ref()
        .and_then(|d| d["category"].as_str())
        .unwrap_or("deployment_error");
    let failed = s.phase == "failed" && !exec.dry_run && exec.status == "failed";
    (failed && has_network_to_test(plan) && NETWORK_FAILURES.contains(&category)).then_some((plan, exec))
}

fn has_network_to_test(plan: &RetainedExecutionPlan) -> bool {
    plan.network_access_mode != "public" && plan.egress.configured_mode().is_some()
}

/// `network_test` object of the status payload.
pub(super) fn status_json(s: &BootstrapSessionState, plan: Option<&RetainedExecutionPlan>) -> Value {
    let failed = if plan.is_none() { failed_run(s) } else { None };
    let plan = plan.or(failed.map(|(plan, _)| plan));
    // A test from before the installation says nothing about the failure, so the page does not show it.
    let shown = failed.is_none_or(|(_, exec)| s.network_test.after_run.as_deref() == Some(exec.job_id.as_str()));
    let current = plan.map(plan_fingerprint);
    let result = s.network_test.record.as_ref().filter(|_| shown).map(|r| {
        json!({
            "status": r.status,
            "tested_at": r.tested_at,
            "vnet_cidr": r.vnet_cidr,
            "matches_plan": current.as_deref() == Some(r.fingerprint.as_str()),
            "checks": r.checks.iter().map(NetworkCheck::to_check_row).collect::<Vec<_>>(),
            "evidence": r.evidence,
        })
    });
    json!({
        "applies": plan.is_some_and(has_network_to_test),
        "after_failure": failed.is_some(),
        "recommended": plan.is_some_and(|p| p.network_access_mode != "public" && p.egress.is_udr()),
        "can_run": is_live_bootstrap_execute_enabled(),
        "job": s.network_test.job.as_ref().filter(|_| shown),
        "result": result,
        "progress": s.network_test.is_running().then(|| json!({
            "steps": NETWORK_STEPS,
            "step": s.network_test.progress.step,
            "checks": s.network_test.progress.checks.iter().map(NetworkCheck::to_check_row).collect::<Vec<_>>(),
        })),
        "diagnosis": s.network_test.diagnosis.as_ref().filter(|_| shown),
        "check": s.network_test.live.as_ref().filter(|l| preflight_args(s).is_some_and(|args| args.join(" ") == l.key)).map(|l| json!({
            "running": l.running,
            "commands": l.commands,
            "checks": l.checks.iter().map(NetworkCheck::to_check_row).collect::<Vec<_>>(),
        })),
    })
}

/// Arguments of the read-only check, or `None` when there is nothing to check yet.
fn preflight_args(s: &BootstrapSessionState) -> Option<Vec<String>> {
    let egress = s.egress.cli_args(&s.network_access_mode).ok().filter(|a| !a.is_empty())?;
    let sub = s.target_subscription().0?;
    let mut args = vec![
        String::from("--subscription"),
        sub,
        String::from("--network-mode"),
        s.network_access_mode.clone(),
    ];
    args.extend(egress);
    if let Some(cidr) = s.vnet_cidr.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        args.extend([String::from("--vnet-cidr"), cidr.to_string()]);
    }
    // After a network test the hub lists this VNet as a peer, which is not an overlap.
    let vnet_id = hub_discovery::target_vnet_id(s).unwrap_or_default();
    for (flag, value) in [
        ("--vnet-id", vnet_id.as_str()),
        ("--resource-group", vnet_id.split('/').nth(4).unwrap_or("")),
        ("--region", s.region.as_str()),
        ("--runtime", if s.install_target != "lifecycle-hub" && s.runtime_platform == "aks" { "aks" } else { "" }),
        ("--entra-app-id", s.console_entra_app_id.as_deref().unwrap_or("")),
    ] {
        if !value.trim().is_empty() {
            args.extend([String::from(flag), value.trim().to_string()]);
        }
    }
    Some(args)
}

/// Runs the read-only check outside the session lock when the inputs changed or on refresh.
pub(super) async fn refresh_preflight_checks(ctx: &Arc<BootstrapContext>, force_refresh: bool) {
    if cfg!(test) || std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() == Some("1") {
        return;
    }
    let args = {
        let Ok(mut guard) = ctx.session.write() else { return };
        let Some(args) = preflight_args(&guard) else { return };
        let cached = guard.network_test.preflight.as_ref().is_some_and(|(key, _)| *key == args.join(" "));
        if cached && !force_refresh {
            return;
        }
        guard.network_test.live = Some(LiveCheck { key: args.join(" "), running: true, ..LiveCheck::default() });
        args
    };
    let key = args.join(" ");
    let on_live = |change: &dyn Fn(&mut LiveCheck)| {
        if let Ok(mut guard) = ctx.session.write() {
            if let Some(live) = guard.network_test.live.as_mut().filter(|l| l.key == key) {
                change(live);
            }
        }
    };
    let checks = match crate::hub_bootstrap_assets::resolve_network_check_script() {
        Ok(script) => {
            run_network_check(&script.path, &args, NETWORK_CHECK_TIMEOUT_SECS, |line| on_live(&|live| live.observe(line))).await
        }
        Err(code) => vec![NetworkCheck::new("network-check", "unverified", format!("The network check is unavailable ({code})."))],
    };
    on_live(&|live| live.running = false);
    if let Ok(mut guard) = ctx.session.write() {
        // The operator may have changed the inputs meanwhile. Keep a result only for its own inputs.
        if preflight_args(&guard).as_ref() == Some(&args) {
            guard.network_test.preflight = Some((args.join(" "), checks));
        }
    }
}

/// Setup check rows for the network, and whether they allow a plan. Only a failed check blocks.
pub(super) fn preflight_rows(s: &BootstrapSessionState) -> (Vec<Value>, bool) {
    if s.network_access_mode == "public" {
        return (Vec::new(), true);
    }
    let checks = match s.egress.egress_mode.as_deref() {
        None => vec![NetworkCheck::new(
            "egress",
            "fail",
            "Choose an outbound path: hub route (UDR) or NAT gateway.",
        )],
        Some("existing") => vec![NetworkCheck::new(
            "egress",
            "unverified",
            "The existing network is kept and is not checked here.",
        )],
        Some(_) if s.egress.cli_args(&s.network_access_mode).is_err() => vec![NetworkCheck::new(
            "egress",
            "fail",
            "Select the hub VNet and the next hop for the hub route (UDR).",
        )],
        Some(_) => match preflight_args(s) {
            None => vec![NetworkCheck::new(
                "network-check",
                "unverified",
                "Select a subscription to check the network.",
            )],
            Some(args) => match &s.network_test.preflight {
                Some((key, checks)) if *key == args.join(" ") => checks.clone(),
                _ => vec![NetworkCheck::new("network-check", "unverified", "The network check has not run for these values.")],
            },
        },
    };
    let ok = !checks.iter().any(|c| c.status == "fail");
    (checks.iter().map(NetworkCheck::to_check_row).collect(), ok)
}

/// Stops a running network test and keeps the pending review or the failed run. Returns false when none runs.
pub(super) fn cancel_running(ctx: &BootstrapContext, guard: &mut BootstrapSessionState) -> bool {
    if !guard.network_test.is_running() {
        return false;
    }
    ctx.abort_active_task();
    if let Some(job) = guard.network_test.job.as_mut() {
        job.status = String::from("cancelled");
        job.finished_at = Some(format_unix_rfc3339(now_unix_secs()));
        job.error_code = Some(String::from("operator_cancelled"));
    }
    let msg = "Network test stopped. The network that it created stays, and a temporary container named ci-fdai-probe-* may remain in the resource group. Run the test again to finish it.";
    // The message on a failed run explains that run, so only the log gets this line then.
    if guard.network_test.after_run.is_none() {
        guard.message = String::from(msg);
    }
    guard.push_log("warn", NETWORK_TEST_JOB_KIND, msg);
    record_bootstrap_audit(&ctx.hub, "bootstrap_network_test_cancelled", "operator_cancelled");
    true
}

/// Starts the network test for the plan under review, or for the plan of a failed installation.
pub(super) fn handle_prepare_network(
    ctx: &Arc<BootstrapContext>,
    mut guard: std::sync::RwLockWriteGuard<'_, BootstrapSessionState>,
    payload: &Map<String, Value>,
) -> Response {
    let refuse = |status: StatusCode, code: &str| json_resp(status, &json!({"error": code}));
    if guard.is_busy() {
        return refuse(StatusCode::CONFLICT, "execution_already_running");
    }
    // The operator confirms the names and region on screen, so the request names that exact plan.
    let supplied = payload.get("review_id").and_then(Value::as_str).unwrap_or("").trim();
    let confirmed = payload.get("confirm_create_resources").and_then(Value::as_bool) == Some(true);
    let (plan, after_run) = if let Some(review) = guard.review.clone() {
        if guard.review_expires_at_unix.is_some_and(|exp| now_unix_secs() > exp) {
            return refuse(StatusCode::CONFLICT, "review_expired");
        }
        if !constant_time_eq_str(supplied, guard.review_id.as_deref().unwrap_or("")) {
            return refuse(StatusCode::CONFLICT, "review_id_mismatch");
        }
        (resume::plan_from_review(&guard, &ctx.hub, &review, true), None)
    } else if let Some((plan, exec)) = failed_run(&guard) {
        if !constant_time_eq_str(supplied, &exec.review_id) {
            return refuse(StatusCode::CONFLICT, "review_id_mismatch");
        }
        (plan.clone(), Some(exec.job_id.clone()))
    } else {
        return refuse(StatusCode::CONFLICT, "no_pending_review");
    };
    if !confirmed {
        return refuse(StatusCode::UNPROCESSABLE_ENTITY, "network_confirmation_required");
    }
    if !has_network_to_test(&plan) {
        return refuse(StatusCode::UNPROCESSABLE_ENTITY, "network_test_not_applicable");
    }
    if !can_run_test(ctx) {
        return refuse(StatusCode::CONFLICT, "network_test_needs_live_execution");
    }
    let mut spec = match resume::exec_spec_for_plan(&plan, None) {
        Ok(spec) => spec,
        Err(code) => return refuse(StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    #[cfg(test)]
    if let Some((ref override_path, _)) = ctx.test_script_override {
        spec.script_path = override_path.clone();
        spec.dry_run = false;
        spec.argv.retain(|a| a != "--dry-run");
    }
    if plan.install_target != "lifecycle-hub" {
        if let Some(overrides) = plan.policy_argv_overrides.as_deref() {
            crate::hub_bootstrap_policy_inspector::append_policy_argv_overrides(&mut spec.argv, overrides);
        }
    }
    if plan.install_target != "lifecycle-hub" && crate::hub_bootstrap_cloud::cached_cloud_endpoints().arm_host() == "management.azure.com" {
        let chosen = payload.get("firewall_features").and_then(Value::as_array);
        let chosen: Vec<&str> = chosen.into_iter().flatten().map(|id| id.as_str().unwrap_or("")).collect();
        match crate::hub_bootstrap_firewall_plan::test_hosts(&chosen) {
            Ok(hosts) => spec.argv.extend([String::from("--also-test-hosts"), hosts.join(",")]),
            Err(code) => return refuse(StatusCode::UNPROCESSABLE_ENTITY, code),
        }
    }
    spec.argv.push(String::from("--prepare-network"));

    let job_id = format!("job-{}", generate_hex_random(6));
    let lease = match ctx.checkpoint_path.as_deref().map(|p| lease::acquire(p, &job_id)) {
        Some(Err(holder)) => return json_resp(StatusCode::CONFLICT, &lease::busy_error_json(&holder)),
        Some(Ok(lease)) => Some(lease),
        None => None,
    };
    let fingerprint = plan_fingerprint(&plan);
    let start_log = format!("Preparing and testing the network in {} ({job_id}).", plan.resource_group);
    guard.push_log("info", NETWORK_TEST_JOB_KIND, &start_log);
    if after_run.is_none() {
        guard.action = Some(String::from(NETWORK_TEST_JOB_KIND));
        guard.message = start_log;
    }
    guard.network_test.after_run = after_run.clone();
    guard.network_test.record = None;
    guard.network_test.diagnosis = None;
    guard.network_test.progress = NetworkTestProgress::default();
    guard.network_test.job = Some(BootstrapExecutionRecord {
        job_id: job_id.clone(),
        request_id: plan.request_id.clone(),
        review_id: plan.review_id.clone(),
        status: String::from("running"),
        dry_run: false,
        install_target: plan.install_target.clone(),
        runtime_platform: plan.runtime_platform.clone(),
        database_placement: plan.database_placement.clone(),
        region: plan.region.clone(),
        resource_group: Some(plan.resource_group.clone()),
        started_at: format_unix_rfc3339(now_unix_secs()),
        finished_at: None,
        exit_code: None,
        command_preview: format!("{} {}", spec.script_path.display(), spec.argv.join(" ")),
        console_url: None,
        error_code: None,
        log_tail: String::new(),
        current_stage: None,
        completed_stages: Vec::new(),
        skipped_stages: Vec::new(),
        repaired_stages: Vec::new(),
        failed_stage: None,
        resume_from_stage: None,
        stage_timings: Vec::new(),
        job_kind: String::from(NETWORK_TEST_JOB_KIND),
        child_process: None,
        notes: Vec::new(),
    });
    record_bootstrap_audit(&ctx.hub, "bootstrap_network_test_started", &job_id);
    let payload_resp = render_status_payload(&guard, &ctx.hub);

    let task_id = ctx.next_task_id();
    let ctx_bg = Arc::clone(ctx);
    let log_plan = plan.clone();
    let command = format!("{} {}", spec.script_path.display(), spec.argv.join(" "));
    let egress = plan.egress;
    let review_id = plan.review_id;
    let handle = tokio::spawn(async move {
        let _lease = lease;
        let run_log = run_log::RunLog::create(ctx_bg.checkpoint_path.as_deref(), "network test", &job_id, &log_plan, &command, None);
        let on_line = run_log::recording(run_log.clone(), progress_observer(&ctx_bg, &job_id));
        let (code, log_tail, err_code) = run_exec_spec_observed(
            &spec, ExecTimeouts::fixed(DEFAULT_EXEC_TIMEOUT_SECS), None, |_| {}, |_| {}, Some(on_line),
        )
        .await;
        let checks = parse_network_checks(&log_tail);
        let evidence = parse_network_evidence(&log_tail);
        let status = network_test_status(code, &egress, &checks);
        let diagnosis = (code != 0)
            .then(|| serde_json::to_value(diagnose(&log_tail, &checks)).unwrap_or(Value::Null));
        if let Some(log) = &run_log {
            let result = match status { "pass" => "succeeded", "fail" => "failed", _ => "finished without a proof" };
            log.finish(result, code, diagnosis.as_ref().and_then(|d| d["remediation"].as_str()));
        }
        if let Ok(mut s) = ctx_bg.session.write() {
            let is_same_job = s.network_test.job.as_ref().is_some_and(|e| e.job_id == job_id && e.status == "running");
            if is_same_job {
                let finished_at = format_unix_rfc3339(now_unix_secs());
                if let Some(job) = s.network_test.job.as_mut() {
                    job.status = String::from(if code == 0 { "succeeded" } else { "failed" });
                    job.finished_at = Some(finished_at.clone());
                    job.exit_code = Some(code);
                    job.log_tail = log_tail;
                    job.error_code = err_code;
                }
                s.network_test.diagnosis = diagnosis;
                // The test can outlast the review window, so the operator gets a full window to decide.
                if after_run.is_none() && s.review_id.as_deref() == Some(review_id.as_str()) {
                    let expires = now_unix_secs().saturating_add(REVIEW_TTL_SECS);
                    s.review_expires_at_unix = Some(expires);
                    if let Some(review) = s.review.as_mut() {
                        review["expires_at"] = json!(format_unix_rfc3339(expires));
                    }
                }
                let vnet_cidr = s.network_test.progress.vnet_cidr.clone();
                let (findings, facts) = (finding_lines(&checks), evidence.iter().map(evidence_line).collect::<Vec<_>>());
                s.network_test.record = Some(NetworkTestRecord {
                    fingerprint,
                    status: status.to_string(),
                    checks,
                    tested_at: finished_at,
                    vnet_cidr,
                    evidence,
                });
                let line = match (status, after_run.is_some()) {
                    ("pass", false) => "The network is ready and every required channel works. You can start the installation.",
                    ("pass", true) => "The network reaches every required address. You can resume the installation.",
                    ("unverified", _) => "The network is ready, but the test could not prove every channel.",
                    _ => "The network test failed. Fix the failed checks and run the test again.",
                };
                if after_run.is_none() {
                    s.message = String::from(line);
                }
                let level = if status == "pass" { "info" } else { "warn" };
                for finding in findings {
                    s.push_log("warn", NETWORK_TEST_JOB_KIND, &finding);
                }
                for fact in facts {
                    s.push_log("info", NETWORK_TEST_JOB_KIND, &fact);
                }
                s.push_log(level, NETWORK_TEST_JOB_KIND, line);
                record_bootstrap_audit(&ctx_bg.hub, &format!("bootstrap_network_test_{status}"), &job_id);
            }
        }
        ctx_bg.clear_active_task_if_matches(task_id);
    });
    ctx.set_active_task(task_id, handle);
    drop(guard);
    json_resp(StatusCode::OK, &payload_resp)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
#[path = "hub_bootstrap_network_test_tests.rs"]
mod tests;
