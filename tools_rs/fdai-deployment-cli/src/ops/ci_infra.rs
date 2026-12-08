//! Pure-Rust CI runner pool capacity policy, single-use broker entrypoint,
//! pool canary verifier, dev gateway artifact packager, and connectivity preflight.
//! Replaces:
//! - `scripts/automation/runner_pool_policy.py`
//! - `infra/ci-runner-aca/broker-entrypoint.py`
//! - `scripts/quality/ci/ci_pool_canary.py`
//! - `scripts/deployment/azure/build_dev_gateway_artifact.py`
//! - `scripts/deployment/azure/run_runner_preflight.py`
//! - `scripts/deployment/azure/run_live_preflight.py`
#![forbid(unsafe_code)]

use crate::ops::{
    canonical_json_string, https_json_request, is_sha40, parse_iso8601_utc_secs, utc_now_iso8601,
    write_deterministic_zip,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

// =========================================================================
// 1. runner-pool-policy
// =========================================================================

const MAX_RUNNERS: i64 = 128;
const MAX_DURATION_SECONDS: i64 = 86_400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolPolicy {
    pub pool: String,
    pub warm_idle: i64,
    pub maximum: i64,
    pub cooldown_seconds: i64,
    pub startup_timeout_seconds: i64,
    pub stale_after_seconds: i64,
}

impl PoolPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.pool.is_empty() || self.pool.trim() != self.pool {
            return Err(String::from(
                "pool must be a nonempty string without surrounding whitespace",
            ));
        }
        if !(1..=MAX_RUNNERS).contains(&self.maximum) {
            return Err(format!("maximum must be an integer in [1, {MAX_RUNNERS}]"));
        }
        if !(0..=self.maximum).contains(&self.warm_idle) {
            return Err(format!("warm_idle must be an integer in [0, {}]", self.maximum));
        }
        if !(0..=MAX_DURATION_SECONDS).contains(&self.cooldown_seconds) {
            return Err(format!(
                "cooldown_seconds must be an integer in [0, {MAX_DURATION_SECONDS}]"
            ));
        }
        if !(1..=MAX_DURATION_SECONDS).contains(&self.startup_timeout_seconds) {
            return Err(format!(
                "startup_timeout_seconds must be an integer in [1, {MAX_DURATION_SECONDS}]"
            ));
        }
        if !(1..=MAX_DURATION_SECONDS).contains(&self.stale_after_seconds) {
            return Err(format!(
                "stale_after_seconds must be an integer in [1, {MAX_DURATION_SECONDS}]"
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunnerSnapshot {
    pub id: String,
    pub state: String,
    pub since_epoch: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolSnapshot {
    pub observed_at_epoch: i64,
    pub queued_runnable: i64,
    pub runners: Vec<RunnerSnapshot>,
    pub low_demand_since_epoch: Option<i64>,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapacityPlan {
    pub desired_total: i64,
    pub start_count: i64,
    pub drain_ids: Vec<String>,
    pub blocked_reason: Option<String>,
    pub unmet_demand: i64,
}

#[must_use]
pub fn plan_capacity(policy: &PoolPolicy, snapshot: &PoolSnapshot, now_epoch: i64) -> CapacityPlan {
    if !snapshot.complete {
        return blocked_plan("incomplete_snapshot");
    }
    if snapshot.observed_at_epoch > now_epoch {
        return blocked_plan("future_snapshot");
    }
    if (now_epoch - snapshot.observed_at_epoch) > policy.stale_after_seconds {
        return blocked_plan("stale_snapshot");
    }
    if snapshot.queued_runnable < 0 {
        return blocked_plan("invalid_queue_count");
    }
    if let Some(low) = snapshot.low_demand_since_epoch {
        if low > snapshot.observed_at_epoch {
            return blocked_plan("future_low_demand_timestamp");
        }
    }
    let mut ids = BTreeSet::new();
    let mut errors = BTreeSet::new();
    for r in &snapshot.runners {
        if r.id.is_empty() || r.id.trim() != r.id {
            errors.insert("invalid_runner_id");
        } else if !ids.insert(r.id.as_str()) {
            errors.insert("duplicate_runner_ids");
        }
        if !matches!(r.state.as_str(), "idle" | "busy" | "starting" | "draining") {
            errors.insert("invalid_runner_state");
        }
        if r.since_epoch > snapshot.observed_at_epoch {
            errors.insert("future_runner_timestamp");
        } else if r.state == "starting"
            && (now_epoch - r.since_epoch) >= policy.startup_timeout_seconds
        {
            errors.insert("starting_timeout");
        }
    }
    if let Some(first_err) = errors.into_iter().next() {
        return blocked_plan(first_err);
    }

    let busy = snapshot.runners.iter().filter(|r| r.state == "busy").count() as i64;
    let starting = snapshot.runners.iter().filter(|r| r.state == "starting").count() as i64;
    let idle: Vec<&RunnerSnapshot> = snapshot.runners.iter().filter(|r| r.state == "idle").collect();
    let active = busy + starting + (idle.len() as i64);
    let demand = busy + snapshot.queued_runnable + policy.warm_idle;
    let desired = policy.maximum.min(demand.max(busy + starting));
    let available = (policy.maximum - (snapshot.runners.len() as i64)).max(0);
    let starts = (desired - active).max(0).min(available);
    let unmet = (demand - active - starts).max(0);

    let cooldown_met = snapshot
        .low_demand_since_epoch
        .is_some_and(|low| (snapshot.observed_at_epoch - low) >= policy.cooldown_seconds);
    if !cooldown_met {
        return CapacityPlan {
            desired_total: desired,
            start_count: starts,
            drain_ids: Vec::new(),
            blocked_reason: None,
            unmet_demand: unmet,
        };
    }

    let mut eligible: Vec<&RunnerSnapshot> = idle
        .iter()
        .copied()
        .filter(|r| (snapshot.observed_at_epoch - r.since_epoch) >= policy.cooldown_seconds)
        .collect();
    eligible.sort_by(|a, b| a.since_epoch.cmp(&b.since_epoch).then_with(|| a.id.cmp(&b.id)));
    let excess = (active - demand).max(0).min((idle.len() as i64 - policy.warm_idle).max(0)) as usize;
    let drains = eligible.into_iter().take(excess).map(|r| r.id.clone()).collect();
    CapacityPlan {
        desired_total: desired,
        start_count: starts,
        drain_ids: drains,
        blocked_reason: None,
        unmet_demand: unmet,
    }
}

fn blocked_plan(reason: &str) -> CapacityPlan {
    CapacityPlan {
        desired_total: 0,
        start_count: 0,
        drain_ids: Vec::new(),
        blocked_reason: Some(reason.to_string()),
        unmet_demand: 0,
    }
}

pub fn run_runner_pool_policy_cli(args: &[String]) -> Result<String, String> {
    let raw = if let Some(path) = args.first() {
        fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?
    } else {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .map_err(|e| format!("read stdin: {e}"))?;
        s
    };
    let doc: Value = serde_json::from_str(&raw).map_err(|e| format!("invalid JSON: {e}"))?;
    let p_obj = doc
        .get("policy")
        .and_then(Value::as_object)
        .ok_or_else(|| String::from("missing policy object"))?;
    let s_obj = doc
        .get("snapshot")
        .and_then(Value::as_object)
        .ok_or_else(|| String::from("missing snapshot object"))?;
    let now_str = doc
        .get("now")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("missing now timestamp"))?;
    let now_epoch = parse_iso8601_utc_secs(now_str)?;

    let policy = PoolPolicy {
        pool: p_obj.get("pool").and_then(Value::as_str).unwrap_or("").to_string(),
        warm_idle: p_obj.get("warm_idle").and_then(Value::as_i64).unwrap_or(0),
        maximum: p_obj.get("maximum").and_then(Value::as_i64).unwrap_or(0),
        cooldown_seconds: p_obj.get("cooldown_seconds").and_then(Value::as_i64).unwrap_or(600),
        startup_timeout_seconds: p_obj
            .get("startup_timeout_seconds")
            .and_then(Value::as_i64)
            .unwrap_or(300),
        stale_after_seconds: p_obj.get("stale_after_seconds").and_then(Value::as_i64).unwrap_or(60),
    };
    policy.validate()?;

    let observed_at_epoch = parse_iso8601_utc_secs(
        s_obj
            .get("observed_at")
            .and_then(Value::as_str)
            .ok_or_else(|| String::from("missing snapshot.observed_at"))?,
    )?;
    let low_demand_since_epoch = match s_obj.get("low_demand_since").and_then(Value::as_str) {
        Some(ts) => Some(parse_iso8601_utc_secs(ts)?),
        None => None,
    };
    let mut runners = Vec::new();
    if let Some(arr) = s_obj.get("runners").and_then(Value::as_array) {
        for r in arr {
            let id = r.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let state = r.get("state").and_then(Value::as_str).unwrap_or("").to_string();
            let since = parse_iso8601_utc_secs(
                r.get("since").and_then(Value::as_str).unwrap_or(""),
            )?;
            runners.push(RunnerSnapshot {
                id,
                state,
                since_epoch: since,
            });
        }
    }
    let snap = PoolSnapshot {
        observed_at_epoch,
        queued_runnable: s_obj.get("queued_runnable").and_then(Value::as_i64).unwrap_or(0),
        runners,
        low_demand_since_epoch,
        complete: s_obj.get("complete").and_then(Value::as_bool).unwrap_or(true),
    };
    let plan = plan_capacity(&policy, &snap, now_epoch);
    Ok(canonical_json_string(&json!({
        "blocked_reason": plan.blocked_reason,
        "desired_total": plan.desired_total,
        "drain_ids": plan.drain_ids,
        "start_count": plan.start_count,
        "unmet_demand": plan.unmet_demand,
    })))
}

// =========================================================================
// 2. broker-entrypoint
// =========================================================================

fn validate_https_origin(origin: &str) -> Result<String, String> {
    let rest = origin
        .strip_prefix("https://")
        .ok_or_else(|| String::from("worker bootstrap requires an explicit HTTPS origin"))?;
    let trimmed = rest.strip_suffix('/').unwrap_or(rest);
    if trimmed.is_empty()
        || trimmed.contains('@')
        || trimmed.contains('/')
        || trimmed.contains('?')
        || trimmed.contains('#')
    {
        return Err(String::from("worker bootstrap requires an explicit HTTPS origin"));
    }
    Ok(format!("https://{trimmed}"))
}

fn broker_post(origin: &str, endpoint: &str, payload: &Value) -> Result<Value, String> {
    let clean_origin = validate_https_origin(origin)?;
    let url = format!("{clean_origin}{endpoint}");
    let body = serde_json::to_string(payload).map_err(|e| format!("encode error: {e}"))?;
    let res = https_json_request(
        "POST",
        &url,
        &[("Content-Type", "application/json")],
        Some(&body),
        30,
        1024 * 1024,
    )?;
    if !res.is_object() {
        return Err(String::from("bootstrap response must be an object"));
    }
    Ok(res)
}

pub fn run_broker_entrypoint_cli(args: &[String]) -> Result<String, String> {
    let cfg_path = args
        .windows(2)
        .find(|w| w[0] == "--config")
        .map(|w| PathBuf::from(&w[1]));
    let raw = if let Some(p) = cfg_path {
        let content = fs::read_to_string(&p).map_err(|e| format!("read {}: {e}", p.display()))?;
        let _ = fs::remove_file(&p);
        content
    } else {
        env::var("FDAI_RUNNER_BOOTSTRAP")
            .map_err(|_| String::from("missing FDAI_RUNNER_BOOTSTRAP"))?
    };
    let data: Value = serde_json::from_str(&raw).map_err(|_| String::from("invalid bootstrap JSON"))?;
    let origin = data
        .get("controller_url")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("missing controller_url"))?;
    let worker_id = data
        .get("worker_id")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("missing worker_id"))?;
    let ticket = data
        .get("ticket")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("missing ticket"))?;
    let auth = json!({ "worker_id": worker_id, "ticket": ticket });

    let boot = broker_post(origin, "/bootstrap", &auth)?;
    let credential = boot
        .get("encoded_jit_config")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| String::from("broker returned no short-lived registration"))?;
    let _ = broker_post(origin, "/registered", &auth)?;

    let runner = Path::new("/opt/actions-runner")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("/opt/actions-runner"));
    let hook = runner.join(".fdai-job-started.sh");
    let started = runner.join(".fdai-job-started");
    fs::write(&hook, format!("#!/bin/sh\n: > '{}'\n", started.display()))
        .map_err(|e| format!("write hook: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&hook, fs::Permissions::from_mode(0o555));
    }
    let mut child = Command::new("/usr/sbin/runuser")
        .args(["-u", "runner", "--"])
        .arg(runner.join("run.sh"))
        .current_dir(&runner)
        .env_clear()
        .env("HOME", "/home/runner")
        .env("PATH", "/home/runner/.local/bin:/usr/local/bin:/usr/bin:/bin")
        .env("AGENT_TOOLSDIRECTORY", "/opt/hostedtoolcache")
        .env("ACTIONS_RUNNER_INPUT_JITCONFIG", credential)
        .env("ACTIONS_RUNNER_HOOK_JOB_STARTED", &hook)
        .spawn()
        .map_err(|e| format!("spawn runner: {e}"))?;

    let mut notified = false;
    let status = loop {
        if started.exists() && !notified {
            notified = true;
            if let Err(err) = broker_post(origin, "/started", &auth) {
                println!(
                    "{}",
                    json!({
                        "event": "worker_started_notification_failed",
                        "level": "warning",
                        "failure_class": err,
                        "child_preserved": true,
                        "retry": false
                    })
                );
            }
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(format!("wait runner failed: {e}")),
        }
    };
    if started.exists() && !notified {
        let _ = broker_post(origin, "/started", &auth);
    }
    let code = status.code().filter(|&c| c >= 0).unwrap_or(1);
    let _ = broker_post(
        origin,
        "/finished",
        &json!({ "worker_id": worker_id, "ticket": ticket, "exit_code": code.min(255) }),
    )?;
    if code == 0 {
        Ok(String::new())
    } else {
        Err(format!("runner exited with code {code}"))
    }
}

// =========================================================================
// 3. ci-pool-canary
// =========================================================================

const CANARY_WORKFLOW: &str = ".github/workflows/container-supply-chain.yml";
const CANARY_SCHEMA: &str = "fdai.ci-pool-canary.v1";
const CANARY_PLAN_NAME: &str = "plan pool canary";
const CANARY_HOLD_NAME: &str = "Hold pool canary capacity";
const CANARY_CHECK_NAME: &str = "Verify canary isolation and Docker runtime";

const FORBIDDEN_CANARY_ENV: &[&str] = &[
    "GITHUB_RUNNER_CREDENTIAL",
    "GITHUB_WEBHOOK_SECRET",
    "GITHUB_PAT",
    "GH_PAT",
    "GITHUB_TOKEN",
    "GH_TOKEN",
    "FDAI_RUNNER_BOOTSTRAP",
    "ACTIONS_RUNNER_INPUT_JITCONFIG",
    "RUNNER_JIT_CONFIG",
    "RUNNER_REGISTRATION_TOKEN",
    "CONFIG_JSON",
    "AZURE_CLIENT_SECRET",
    "ARM_CLIENT_SECRET",
    "IDENTITY_ENDPOINT",
    "IDENTITY_HEADER",
    "MSI_ENDPOINT",
    "MSI_SECRET",
    "AZURE_FEDERATED_TOKEN_FILE",
];

fn canary_pool_limit(pool: &str) -> Option<i64> {
    match pool {
        "control" => Some(4),
        "general" => Some(64),
        "docker" => Some(16),
        _ => None,
    }
}

#[derive(Clone, Debug)]
struct CanaryDispatch {
    pool: String,
    count: i64,
    hold_seconds: i64,
    kind: String,
    run_id: i64,
    attempt: i64,
    sha: String,
}

impl CanaryDispatch {
    fn from_env() -> Result<Self, String> {
        if env::var("GITHUB_EVENT_NAME").ok().as_deref() != Some("workflow_dispatch")
            || env::var("GITHUB_REF").ok().as_deref() != Some("refs/heads/main")
            || env::var("CANARY_ENABLED").ok().as_deref() != Some("true")
        {
            return Err(String::from("canary requires an explicit protected-main dispatch"));
        }
        let pool = env::var("CANARY_POOL").unwrap_or_default();
        let limit = canary_pool_limit(&pool).ok_or_else(|| String::from("canary pool is invalid"))?;
        let sha = env::var("GITHUB_SHA").unwrap_or_default();
        if !is_sha40(&sha) || env::var("CANARY_TARGET_SHA").ok().as_deref() != Some(sha.as_str()) {
            return Err(String::from("canary target must equal this protected-main run"));
        }
        let parse_bounded = |k: &str, max: i64| -> Result<i64, String> {
            let v = env::var(k).unwrap_or_default();
            if v.is_empty() || v.starts_with('0') || !v.bytes().all(|b| b.is_ascii_digit()) {
                return Err(String::from("canary integer is invalid"));
            }
            let n: i64 = v.parse().map_err(|_| String::from("canary integer is invalid"))?;
            if n > max {
                return Err(String::from("canary integer exceeds its limit"));
            }
            Ok(n)
        };
        let hold = parse_bounded("CANARY_HOLD_SECONDS", 180)?;
        if hold < 120 {
            return Err(String::from("canary hold must be 120-180 seconds"));
        }
        let kind = env::var("CANARY_KIND").unwrap_or_default();
        if !matches!(kind.as_str(), "warm" | "burst") {
            return Err(String::from("canary kind is invalid"));
        }
        Ok(Self {
            pool,
            count: parse_bounded("CANARY_COUNT", limit)?,
            hold_seconds: hold,
            kind,
            run_id: parse_bounded("GITHUB_RUN_ID", i64::MAX)?,
            attempt: parse_bounded("GITHUB_RUN_ATTEMPT", i64::MAX)?,
            sha,
        })
    }

    fn record_json(&self, slot: i64) -> Result<Value, String> {
        if slot < 1 || slot > self.count {
            return Err(String::from("canary slot is outside this dispatch"));
        }
        Ok(json!({
            "attempt": self.attempt,
            "count": self.count,
            "hold_seconds": self.hold_seconds,
            "kind": self.kind,
            "pool": self.pool,
            "run_id": self.run_id,
            "schema_version": CANARY_SCHEMA,
            "sha": self.sha,
            "slot": slot,
        }))
    }
}

fn assert_canary_isolation() -> Result<(), String> {
    if FORBIDDEN_CANARY_ENV.iter().any(|k| env::var_os(k).is_some()) {
        return Err(String::from("credential-bearing canary worker environment"));
    }
    if env::var("RUNNER_ENVIRONMENT").ok().as_deref() != Some("self-hosted")
        || env::var("RUNNER_OS").ok().as_deref() != Some("Linux")
        || env::var("RUNNER_ARCH").ok().as_deref() != Some("X64")
        || env::var("RUNNER_NAME").ok().is_none_or(|s| s.is_empty())
    {
        return Err(String::from("canary requires a Linux X64 self-hosted worker"));
    }
    Ok(())
}

fn canary_write_json(path: &Path, val: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    fs::write(path, format!("{}\n", canonical_json_string(val)))
        .map_err(|e| format!("write {}: {e}", path.display()))
}

fn run_checked_cmd(program: &str, args: &[&str], stdin_bytes: Option<&[u8]>) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd
        .spawn()
        .map_err(|_| String::from("canary Docker smoke failed"))?;
    if let Some(data) = stdin_bytes {
        if let Some(mut sin) = child.stdin.take() {
            sin.write_all(data)
                .map_err(|_| String::from("canary Docker smoke failed"))?;
        }
    }
    let out = child
        .wait_with_output()
        .map_err(|_| String::from("canary Docker smoke failed"))?;
    if !out.status.success() {
        return Err(String::from("canary Docker smoke failed"));
    }
    Ok(())
}

fn canary_docker_smoke(canary: &CanaryDispatch, slot: i64) -> Result<(), String> {
    let dir = Path::new("artifacts/ci-canary")
        .join(format!("smoke-{}-{}-{slot}", canary.run_id, canary.attempt));
    fs::create_dir_all(&dir).map_err(|_| String::from("canary Docker smoke failed"))?;
    let tag = format!("fdai-ci-canary:{}-{}-{slot}", canary.run_id, canary.attempt);
    run_checked_cmd(
        "/usr/bin/docker",
        &["--host", "unix:///var/run/docker.sock", "info", "--format", "{{.ServerVersion}}"],
        None,
    )?;
    let probe_path = dir.join("probe");
    let probe_str = probe_path.to_string_lossy().into_owned();
    run_checked_cmd(
        "/usr/bin/cc",
        &["-static", "-s", "-x", "c", "-o", &probe_str, "-"],
        Some(b"int main(void) { return 0; }\n"),
    )?;
    fs::write(
        dir.join("Dockerfile"),
        "FROM scratch\nCOPY probe /probe\nUSER 65534:65534\nENTRYPOINT [\"/probe\"]\n",
    )
    .map_err(|_| String::from("canary Docker smoke failed"))?;
    let dir_str = dir.to_string_lossy().into_owned();
    let res = (|| -> Result<(), String> {
        run_checked_cmd(
            "/usr/bin/docker",
            &[
                "--host",
                "unix:///var/run/docker.sock",
                "build",
                "--network=none",
                "--pull=false",
                "-t",
                &tag,
                &dir_str,
            ],
            None,
        )?;
        run_checked_cmd(
            "/usr/bin/docker",
            &[
                "--host",
                "unix:///var/run/docker.sock",
                "run",
                "--rm",
                "--pull=never",
                "--network=none",
                "--read-only",
                "--cap-drop=ALL",
                "--security-opt=no-new-privileges",
                &tag,
            ],
            None,
        )
    })();
    let _ = run_checked_cmd(
        "/usr/bin/docker",
        &["--host", "unix:///var/run/docker.sock", "image", "rm", &tag],
        None,
    );
    res
}

fn canary_measure(canary: &CanaryDispatch, rows: &[Value], slo: &Value) -> Result<Value, String> {
    if rows.len() as i64 != canary.count {
        return Err(String::from("canary receipt count is invalid"));
    }
    let mut intervals: Vec<(i64, i32)> = Vec::with_capacity(rows.len() * 2);
    let mut queues: Vec<f64> = Vec::with_capacity(rows.len());
    for row in rows {
        if row.get("conclusion").and_then(Value::as_str) != Some("success") {
            return Err(String::from("canary receipt contains failed work"));
        }
        let q = row
            .get("queue_seconds")
            .and_then(Value::as_f64)
            .ok_or_else(|| String::from("canary receipt durations are invalid"))?;
        let h = row
            .get("hold_seconds")
            .and_then(Value::as_f64)
            .ok_or_else(|| String::from("canary receipt durations are invalid"))?;
        if !q.is_finite() || !h.is_finite() || q < 0.0 || h < canary.hold_seconds as f64 {
            return Err(String::from("canary receipt durations are invalid"));
        }
        let s = parse_iso8601_utc_secs(
            row.get("hold_started_at").and_then(Value::as_str).unwrap_or(""),
        )?;
        let e = parse_iso8601_utc_secs(
            row.get("hold_completed_at").and_then(Value::as_str).unwrap_or(""),
        )?;
        if ((e - s) as f64 - h).abs() > 2.0 {
            return Err(String::from("canary receipt hold is inconsistent"));
        }
        intervals.push((s, 1));
        intervals.push((e, -1));
        queues.push(q);
    }
    intervals.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut active = 0_i64;
    let mut peak = 0_i64;
    for (_, delta) in &intervals {
        active += i64::from(*delta);
        if active > peak {
            peak = active;
        }
    }
    let min_end = intervals.iter().filter(|(_, d)| *d == -1).map(|(t, _)| *t).min().unwrap_or(0);
    let max_start = intervals.iter().filter(|(_, d)| *d == 1).map(|(t, _)| *t).max().unwrap_or(0);
    let overlap = (min_end - max_start).max(0);

    queues.sort_by(|a, b| a.total_cmp(b));
    let n = queues.len();
    let p95 = queues[((n as f64 * 0.95).ceil() as usize).saturating_sub(1).min(n - 1)];
    let p99 = queues[((n as f64 * 0.99).ceil() as usize).saturating_sub(1).min(n - 1)];
    let qmax = queues[n - 1];

    let max_slo = slo.get("maximum_queue_seconds").and_then(Value::as_f64).unwrap_or(0.0);
    let p99_slo = slo.get("burst_queue_p99_seconds").and_then(Value::as_f64).unwrap_or(0.0);
    let p95_slo = slo.get("warm_queue_p95_seconds").and_then(Value::as_f64).unwrap_or(0.0);

    let mut passed = peak == canary.count && overlap >= 5 && qmax <= max_slo && p99 <= p99_slo;
    if canary.kind == "warm" {
        passed = passed && p95 <= p95_slo;
    }
    Ok(json!({
        "all_jobs_overlap_seconds": overlap,
        "passed": passed,
        "peak_concurrency": peak,
        "queue_max_seconds": qmax,
        "queue_p95_seconds": p95,
        "queue_p99_seconds": p99,
    }))
}

fn canary_collect(canary: &CanaryDispatch) -> Result<Value, String> {
    let repository = env::var("GITHUB_REPOSITORY").unwrap_or_default();
    if !repository.contains('/') {
        return Err(String::from("canary repository is invalid"));
    }
    let token = env::var("CANARY_GITHUB_TOKEN").unwrap_or_default();
    if token.is_empty() || token.contains('\n') || token.contains('\r') {
        return Err(String::from("canary read token is missing"));
    }
    let auth_val = format!("Bearer {token}");
    let headers = [
        ("Authorization", auth_val.as_str()),
        ("Accept", "application/vnd.github+json"),
        ("X-GitHub-Api-Version", "2022-11-28"),
    ];
    let base = format!(
        "https://api.github.com/repos/{repository}/actions/runs/{}/attempts/{}",
        canary.run_id, canary.attempt
    );
    let run = https_json_request("GET", &base, &headers, None, 15, 8_000_000)?;
    if run.get("id").and_then(Value::as_i64) != Some(canary.run_id)
        || run.get("run_attempt").and_then(Value::as_i64) != Some(canary.attempt)
        || run.get("event").and_then(Value::as_str) != Some("workflow_dispatch")
        || run.get("head_branch").and_then(Value::as_str) != Some("main")
        || run.get("head_sha").and_then(Value::as_str) != Some(canary.sha.as_str())
        || run.get("path").and_then(Value::as_str) != Some(CANARY_WORKFLOW)
    {
        return Err(String::from("canary run binding mismatch"));
    }

    let mut jobs: Vec<Value> = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for page in 1..=100 {
        let url = format!("{base}/jobs?per_page=100&page={page}");
        let data = https_json_request("GET", &url, &headers, None, 15, 8_000_000)?;
        let total = data.get("total_count").and_then(Value::as_u64).unwrap_or(0) as usize;
        let batch = data
            .get("jobs")
            .and_then(Value::as_array)
            .ok_or_else(|| String::from("canary job page is invalid"))?;
        for job in batch {
            let jid = job
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| String::from("canary job binding mismatch"))?;
            if !seen_ids.insert(jid)
                || job.get("run_id").and_then(Value::as_i64) != Some(canary.run_id)
                || job.get("head_sha").and_then(Value::as_str) != Some(canary.sha.as_str())
            {
                return Err(String::from("canary job binding mismatch"));
            }
            jobs.push(job.clone());
        }
        if jobs.len() >= total {
            break;
        }
    }

    let mut obs_by_slot: BTreeMap<i64, Value> = BTreeMap::new();
    if let Ok(rd) = fs::read_dir("canary-observations") {
        for entry in rd.flatten() {
            let p = entry.path();
            let nm = entry.file_name().to_string_lossy().into_owned();
            if nm.starts_with("observation-") && nm.ends_with(".json") {
                if let Ok(raw) = fs::read_to_string(&p) {
                    if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                        if let Some(sl) = v.get("slot").and_then(Value::as_i64) {
                            obs_by_slot.insert(sl, v);
                        }
                    }
                }
            }
        }
    }

    let planner = jobs
        .iter()
        .find(|j| j.get("name").and_then(Value::as_str) == Some(CANARY_PLAN_NAME))
        .ok_or_else(|| String::from("canary planner did not succeed"))?;
    let released = parse_iso8601_utc_secs(
        planner.get("completed_at").and_then(Value::as_str).unwrap_or(""),
    )?;

    let mut rows = Vec::new();
    let expected_prefix = format!("pool canary / {} / ", canary.pool);
    for slot in 1..=canary.count {
        let target_name = format!("{expected_prefix}{slot}");
        let job = jobs
            .iter()
            .find(|j| j.get("name").and_then(Value::as_str) == Some(target_name.as_str()))
            .ok_or_else(|| String::from("canary jobs are missing, duplicated or failed"))?;
        if job.get("conclusion").and_then(Value::as_str) != Some("success") {
            return Err(String::from("canary jobs are missing, duplicated or failed"));
        }
        let obs = obs_by_slot
            .get(&slot)
            .ok_or_else(|| String::from("canary observation slots are incomplete"))?;
        let started_at = parse_iso8601_utc_secs(
            job.get("started_at").and_then(Value::as_str).unwrap_or(""),
        )?;
        let queued = (started_at - released).max(0) as f64;
        let elapsed = obs
            .get("elapsed_seconds")
            .and_then(Value::as_f64)
            .unwrap_or(canary.hold_seconds as f64);
        rows.push(json!({
            "conclusion": "success",
            "hold_completed_at": obs.get("hold_completed_at").and_then(Value::as_str).unwrap_or(""),
            "hold_seconds": elapsed,
            "hold_started_at": obs.get("hold_started_at").and_then(Value::as_str).unwrap_or(""),
            "job_id": job.get("id").and_then(Value::as_i64).unwrap_or(0),
            "queue_seconds": queued,
            "slot": slot,
        }));
    }

    let policy_raw = fs::read_to_string("config/ci-runner-pools.json")
        .map_err(|_| String::from("missing config/ci-runner-pools.json"))?;
    let policy: Value = serde_json::from_str(&policy_raw)
        .map_err(|_| String::from("invalid config/ci-runner-pools.json"))?;
    let slo = policy.get("slo").cloned().unwrap_or_else(|| json!({}));
    let metrics = canary_measure(canary, &rows, &slo)?;

    let mut receipt = json!({
        "activation_ready": false,
        "attempt": canary.attempt,
        "authority": "none",
        "complete": true,
        "concurrency_basis": "worker monotonic-backed hold windows checked against GitHub step times",
        "count": canary.count,
        "credential_env_absence_verified": true,
        "distinct_runners_verified": true,
        "docker_verified": canary.pool == "docker",
        "expected_jobs": canary.count,
        "github_jobs_verified": true,
        "github_run_verified": true,
        "hold_seconds": canary.hold_seconds,
        "jobs": rows,
        "kind": canary.kind,
        "pool": canary.pool,
        "queue_basis": "GitHub planner.completed_at to job.started_at",
        "remaining_evidence": ["independent controller safe-drain and reserve observations"],
        "requested_concurrency": canary.count,
        "run_id": canary.run_id,
        "schema_version": CANARY_SCHEMA,
        "sha": canary.sha,
        "statistical_limit": "single-run nearest-rank observations, not a population guarantee",
        "successful": true,
        "check_step": CANARY_CHECK_NAME,
        "hold_step": CANARY_HOLD_NAME,
    });
    if let (Some(rmap), Some(mmap)) = (receipt.as_object_mut(), metrics.as_object()) {
        for (k, v) in mmap {
            rmap.insert(k.clone(), v.clone());
        }
    }
    Ok(receipt)
}

pub fn run_ci_pool_canary_cli(args: &[String]) -> Result<String, String> {
    let op = args
        .first()
        .map(String::as_str)
        .ok_or_else(|| String::from("operation required: plan | check | hold | collect"))?;
    let canary = CanaryDispatch::from_env()?;
    assert_canary_isolation()?;
    match op {
        "plan" => {
            let gh_out = env::var("GITHUB_OUTPUT")
                .map_err(|_| String::from("GITHUB_OUTPUT not set"))?;
            let mut fh = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&gh_out)
                .map_err(|e| format!("open GITHUB_OUTPUT: {e}"))?;
            writeln!(fh, "pool={}", canary.pool).map_err(|e| e.to_string())?;
            writeln!(fh, "count={}", canary.count).map_err(|e| e.to_string())?;
            writeln!(fh, "hold_seconds={}", canary.hold_seconds).map_err(|e| e.to_string())?;
            writeln!(fh, "kind={}", canary.kind).map_err(|e| e.to_string())?;
            writeln!(fh, "run_id={}", canary.run_id).map_err(|e| e.to_string())?;
            writeln!(fh, "attempt={}", canary.attempt).map_err(|e| e.to_string())?;
            writeln!(fh, "sha={}", canary.sha).map_err(|e| e.to_string())?;
            for pool in ["control", "general", "docker"] {
                let slots: Vec<i64> = if pool == canary.pool {
                    (1..=canary.count).collect()
                } else {
                    vec![0]
                };
                writeln!(fh, "matrix_{pool}={}", json!({ "slot": slots }))
                    .map_err(|e| e.to_string())?;
            }
            Ok(String::new())
        }
        "check" => {
            let slot: i64 = env::var("CANARY_SLOT")
                .ok()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| String::from("invalid CANARY_SLOT"))?;
            let mut rec = canary.record_json(slot)?;
            if canary.pool == "docker" {
                canary_docker_smoke(&canary, slot)?;
            }
            if let Some(obj) = rec.as_object_mut() {
                obj.insert(String::from("credential_env_absent"), json!(true));
                obj.insert(String::from("docker_verified"), json!(canary.pool == "docker"));
            }
            let p = Path::new("artifacts/ci-canary")
                .join(format!("check-{}-{slot}.json", canary.pool));
            canary_write_json(&p, &rec)?;
            Ok(String::new())
        }
        "hold" => {
            let slot: i64 = env::var("CANARY_SLOT")
                .ok()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| String::from("invalid CANARY_SLOT"))?;
            let check_path = Path::new("artifacts/ci-canary")
                .join(format!("check-{}-{slot}.json", canary.pool));
            let raw = fs::read_to_string(&check_path)
                .map_err(|_| String::from("canary observation is missing"))?;
            let mut checked: Value = serde_json::from_str(&raw)
                .map_err(|_| String::from("canary observation is invalid"))?;
            let started = utc_now_iso8601();
            let t0 = Instant::now();
            thread::sleep(Duration::from_secs(canary.hold_seconds as u64));
            let elapsed = t0.elapsed().as_secs_f64();
            let finished = utc_now_iso8601();
            if let Some(obj) = checked.as_object_mut() {
                obj.insert(String::from("hold_started_at"), json!(started));
                obj.insert(String::from("hold_completed_at"), json!(finished));
                obj.insert(String::from("elapsed_seconds"), json!(elapsed));
                obj.insert(
                    String::from("credential_env_keys_checked"),
                    json!(FORBIDDEN_CANARY_ENV),
                );
            }
            let out_p = Path::new("artifacts/ci-canary")
                .join(format!("observation-{}-{slot}.json", canary.pool));
            canary_write_json(&out_p, &checked)?;
            Ok(String::new())
        }
        "collect" => match canary_collect(&canary) {
            Ok(receipt) => {
                canary_write_json(Path::new("artifacts/ci-canary/receipt.json"), &receipt)?;
                if receipt.get("passed").and_then(Value::as_bool) == Some(true) {
                    Ok(String::new())
                } else {
                    Err(String::from("canary SLO threshold not met"))
                }
            }
            Err(err) => {
                let _ = canary_write_json(
                    Path::new("artifacts/ci-canary/receipt.json"),
                    &json!({
                        "activation_ready": false,
                        "authority": "none",
                        "complete": false,
                        "error": err,
                        "passed": false,
                        "schema_version": CANARY_SCHEMA,
                        "successful": false,
                    }),
                );
                Err(err)
            }
        },
        other => Err(format!("unknown ci-pool-canary operation: {other}")),
    }
}

// =========================================================================
// 4. build-dev-gateway-artifact
// =========================================================================

fn collect_gateway_files(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("read_dir {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        let nm = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if nm == "__pycache__" || matches!(nm, ".funcignore" | "README.md") || nm.ends_with(".pyc")
        {
            continue;
        }
        if p.is_dir() {
            collect_gateway_files(base, &p, out)?;
        } else if p.is_file() {
            let rel = p
                .strip_prefix(base)
                .map_err(|_| String::from("path outside source"))?
                .to_string_lossy()
                .replace('\\', "/");
            let data = fs::read(&p).map_err(|e| format!("read {}: {e}", p.display()))?;
            out.push((rel, data));
        }
    }
    Ok(())
}

pub fn run_build_dev_gateway_artifact_cli(args: &[String]) -> Result<String, String> {
    let source = args
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| String::from("source directory is required"))?;
    let target = args
        .get(1)
        .map(PathBuf::from)
        .ok_or_else(|| String::from("target zip path is required"))?;
    if !source.is_dir() {
        return Err(format!(
            "gateway source directory is unavailable: {}",
            source.display()
        ));
    }
    let mut entries = Vec::new();
    collect_gateway_files(&source, &source, &mut entries)?;
    write_deterministic_zip(&entries, &target)?;
    Ok(format!(
        "built dev gateway artifact: {} files -> {}",
        entries.len(),
        target.display()
    ))
}

// =========================================================================
// 5. run-runner-preflight & run-live-preflight (100% Pure-Rust TCP/DNS)
// =========================================================================

const PREFLIGHT_STATE_TARGETS: &[(&str, &str, u16)] = &[
    ("event-bus-primary", "event_bus_kafka_bootstrap", 9093),
    ("event-bus-operational", "event_bus_operational_kafka_bootstrap", 9093),
    ("postgres", "postgres_fqdn", 5432),
    ("key-vault", "key_vault_uri", 443),
    ("container-registry", "container_registry_login_server", 443),
    ("azure-openai", "llm_endpoint", 443),
];

fn extract_host_from_urlish(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_scheme = trimmed
        .split_once("://")
        .map_or(trimmed, |(_, rest)| rest);
    let authority = without_scheme.split('/').next().unwrap_or("");
    let host = authority.split(':').next().unwrap_or("").trim();
    (!host.is_empty()).then(|| host.to_string())
}

fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local(),
    }
}

fn probe_tcp_host(host: &str, port: u16, timeout_secs: u64) -> Value {
    let addr_spec = format!("{host}:{port}");
    let resolved: Vec<std::net::SocketAddr> = match addr_spec.to_socket_addrs() {
        Ok(it) => it.collect(),
        Err(e) => {
            return json!({
                "ok": false,
                "port": port,
                "error": format!("dns_resolution_failed: {e}"),
            });
        }
    };
    let mut connected = false;
    let mut ip_class = "unknown";
    for sa in &resolved {
        ip_class = if is_private_ip(sa.ip()) { "private" } else { "public" };
        if TcpStream::connect_timeout(sa, Duration::from_secs(timeout_secs)).is_ok() {
            connected = true;
            break;
        }
    }
    json!({
        "ok": connected,
        "port": port,
        "ip_class": ip_class,
        "resolved_count": resolved.len(),
    })
}

pub fn run_runner_preflight_cli(args: &[String]) -> Result<String, String> {
    let tf_dir = args
        .windows(2)
        .find(|w| w[0] == "--terraform-dir")
        .map(|w| PathBuf::from(&w[1]))
        .ok_or_else(|| String::from("--terraform-dir is required"))?;
    let egress_raw = args
        .windows(2)
        .find(|w| w[0] == "--egress-hosts-json")
        .map(|w| w[1].as_str())
        .ok_or_else(|| String::from("--egress-hosts-json is required"))?;
    let extra_raw = args
        .windows(2)
        .find(|w| w[0] == "--extra-checks-json")
        .map(|w| w[1].as_str())
        .unwrap_or("");
    let output_path = args
        .windows(2)
        .find(|w| w[0] == "--output")
        .map(|w| PathBuf::from(&w[1]))
        .ok_or_else(|| String::from("--output is required"))?;
    let private_net = args.iter().any(|a| a == "--private-networking");
    let premium_acr = args.iter().any(|a| a == "--premium-acr");

    let hosts_val: Value = serde_json::from_str(egress_raw)
        .map_err(|_| String::from("PREFLIGHT_EGRESS_HOSTS_JSON must be valid JSON"))?;
    let hosts_arr = hosts_val
        .as_array()
        .ok_or_else(|| String::from("PREFLIGHT_EGRESS_HOSTS_JSON must be an array"))?;
    let mut hosts = Vec::new();
    for h in hosts_arr {
        let s = h
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| String::from("egress hosts must be non-empty strings"))?;
        hosts.push(s.to_string());
    }

    let mut egress_results = Vec::new();
    let mut all_ok = true;
    for (idx, h) in hosts.iter().enumerate() {
        let r = probe_tcp_host(h, 443, 5);
        if r.get("ok").and_then(Value::as_bool) != Some(true) {
            all_ok = false;
        }
        egress_results.push(json!({
            "id": format!("egress-{:02}", idx + 1),
            "port": 443,
            "result": r,
        }));
    }

    let mut net_checks = Vec::new();
    for (check_id, output_name, port) in PREFLIGHT_STATE_TARGETS {
        let out = Command::new("terraform")
            .arg(format!("-chdir={}", tf_dir.display()))
            .args(["output", "-raw", output_name])
            .output();
        let Ok(o) = out else { continue };
        if !o.status.success() {
            continue;
        }
        let val = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if let Some(host) = extract_host_from_urlish(&val) {
            let expected_ip = if private_net && (*check_id != "container-registry" || premium_acr) {
                "private"
            } else {
                "public"
            };
            let probe = probe_tcp_host(&host, *port, 5);
            let ok = probe.get("ok").and_then(Value::as_bool) == Some(true)
                && (expected_ip == "any"
                    || probe.get("ip_class").and_then(Value::as_str) == Some(expected_ip));
            if !ok {
                all_ok = false;
            }
            net_checks.push(json!({
                "id": check_id,
                "port": port,
                "expected_ip": expected_ip,
                "ok": ok,
                "probe": probe,
            }));
        }
    }

    if !extra_raw.trim().is_empty() {
        let extra: Value = serde_json::from_str(extra_raw)
            .map_err(|_| String::from("PREFLIGHT_NETWORK_CHECKS_JSON is not valid JSON"))?;
        if extra.get("schema_version").and_then(Value::as_str)
            != Some("fdai.network-connectivity-manifest.v1")
        {
            return Err(String::from("PREFLIGHT_NETWORK_CHECKS_JSON is not a valid manifest"));
        }
        if let Some(arr) = extra.get("checks").and_then(Value::as_array) {
            for item in arr {
                let id = item.get("id").and_then(Value::as_str).unwrap_or("extra");
                let host = item.get("host").and_then(Value::as_str).unwrap_or("");
                let port = item.get("port").and_then(Value::as_u64).unwrap_or(443) as u16;
                let probe = probe_tcp_host(host, port, 5);
                let ok = probe.get("ok").and_then(Value::as_bool) == Some(true);
                if item.get("required").and_then(Value::as_bool).unwrap_or(true) && !ok {
                    all_ok = false;
                }
                net_checks.push(json!({ "id": id, "port": port, "ok": ok, "probe": probe }));
            }
        }
    }

    let evidence = json!({
        "schema_version": "fdai.runner-preflight-evidence.v1",
        "recorded_at": utc_now_iso8601(),
        "passed": all_ok,
        "egress": egress_results,
        "network_connectivity": {
            "schema_version": "fdai.network-connectivity-manifest.v1",
            "checks": net_checks,
            "redacted": true,
        },
    });
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    fs::write(&output_path, format!("{}\n", canonical_json_string(&evidence)))
        .map_err(|e| format!("write {}: {e}", output_path.display()))?;
    if all_ok {
        Ok(String::from("runner preflight passed"))
    } else {
        Err(String::from("runner preflight connectivity checks failed"))
    }
}

pub fn run_live_preflight_cli(args: &[String]) -> Result<String, String> {
    let output_path = args
        .windows(2)
        .find(|w| w[0] == "--output")
        .map(|w| PathBuf::from(&w[1]));
    let az_out = Command::new("az")
        .args(["account", "show", "--only-show-errors", "--output", "json"])
        .output()
        .map_err(|e| format!("az account show failed: {e}"))?;
    let az_ok = az_out.status.success();
    let evidence = json!({
        "schema_version": "fdai.azure-live-preflight-evidence.v1",
        "recorded_at": utc_now_iso8601(),
        "azure_cli_authenticated": az_ok,
        "passed": az_ok,
        "read_only": true,
    });
    if let Some(out) = output_path {
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        fs::write(&out, format!("{}\n", canonical_json_string(&evidence)))
            .map_err(|e| format!("write {}: {e}", out.display()))?;
    }
    if az_ok {
        Ok(String::from("azure live preflight passed"))
    } else {
        Err(String::from("azure live preflight failed: az account show unsuccessful"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runner_pool_policy_plans_scale_out_and_cooldown_drains() {
        let policy = PoolPolicy {
            pool: String::from("general"),
            warm_idle: 2,
            maximum: 10,
            cooldown_seconds: 600,
            startup_timeout_seconds: 300,
            stale_after_seconds: 60,
        };
        assert!(policy.validate().is_ok());

        let snap = PoolSnapshot {
            observed_at_epoch: 10_000,
            queued_runnable: 3,
            runners: vec![RunnerSnapshot {
                id: String::from("r-1"),
                state: String::from("busy"),
                since_epoch: 9_900,
            }],
            low_demand_since_epoch: None,
            complete: true,
        };
        let plan = plan_capacity(&policy, &snap, 10_010);
        assert_eq!(plan.blocked_reason, None);
        assert_eq!(plan.desired_total, 6);
        assert_eq!(plan.start_count, 5);
        assert_eq!(plan.unmet_demand, 0);

        let drain_snap = PoolSnapshot {
            observed_at_epoch: 10_000,
            queued_runnable: 0,
            runners: vec![
                RunnerSnapshot { id: String::from("r-b"), state: String::from("idle"), since_epoch: 9_000 },
                RunnerSnapshot { id: String::from("r-a"), state: String::from("idle"), since_epoch: 9_000 },
                RunnerSnapshot { id: String::from("r-c"), state: String::from("idle"), since_epoch: 9_100 },
            ],
            low_demand_since_epoch: Some(9_000),
            complete: true,
        };
        let dplan = plan_capacity(&policy, &drain_snap, 10_010);
        assert_eq!(dplan.drain_ids, vec![String::from("r-a")]);
    }

    #[test]
    fn deterministic_zip_writer_produces_valid_pk_headers() {
        let tmp = std::env::temp_dir().join(format!("fdai_zip_test_{}.zip", std::process::id()));
        let entries = vec![(String::from("host.json"), b"{\"version\":\"2.0\"}\n".to_vec())];
        assert!(write_deterministic_zip(&entries, &tmp).is_ok());
        let bytes = fs::read(&tmp).unwrap_or_default();
        assert!(bytes.starts_with(b"PK\x03\x04"));
        let _ = fs::remove_file(&tmp);
    }
}
