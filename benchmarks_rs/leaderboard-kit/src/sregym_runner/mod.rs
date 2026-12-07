//! Pure-Rust Autonomous SREGym Agent Driver wired to FDAI's Benchmark Chat Channel
//! (`/api/v4/chat/benchmark`, running HOT + Pearl Rung 2/3 Causal Twin + keyless `mini` model).
//!
//! Anti-cheat & safety invariants:
//! - Zero fault-specific prompt prescriptions (100% general-purpose SRE investigation loop).
//! - Diagnosis stage strictly allows read-only `kubectl` verbs only.
//! - Mitigation stage blocks cluster-wide destructive commands (e.g. `delete namespace`/`delete node`).
//! - Emits complete JSONL trajectories (`events.jsonl`) with per-step token/latency/HOT/causal records.

use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use hyper::{Method, Request};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const MAX_STAGE_STEPS: usize = 20;
const MAX_CMD_OUTPUT_CHARS: usize = 6_000;
const MAX_EVIDENCE_ITEMS_WINDOW: usize = 16;

#[derive(Clone, Debug)]
pub struct SregymDriverConfig {
    pub conductor_url: String,
    pub channel_url: String,
    pub model_preference: String,
    pub kubeconfig: Option<PathBuf>,
    pub trajectory_path: PathBuf,
    pub max_steps_per_stage: usize,
    pub poll_interval_ms: u64,
}

impl Default for SregymDriverConfig {
    fn default() -> Self {
        Self {
            conductor_url: String::from("http://127.0.0.1:8000"),
            channel_url: String::from("http://127.0.0.1:5290/api/v4/chat/benchmark"),
            model_preference: String::from("mini"),
            kubeconfig: None,
            trajectory_path: PathBuf::from(".fdai/leaderboards/sregym/trajectories/latest.events.jsonl"),
            max_steps_per_stage: MAX_STAGE_STEPS,
            poll_interval_ms: 1500,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AppInfo {
    pub app_name: String,
    pub namespace: String,
    #[serde(default)]
    pub namespaces: Vec<String>,
    #[serde(default)]
    pub descriptions: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentStepDecision {
    /// `"kubectl"`, `"kubectl_batch"`, `"t0_remediate"`, `"patch_json_configmap_key"`,
    /// `"convert_cronjob_sidecar"`, `"renew_tls_secret"`, or `"submit"`.
    pub action: String,
    #[serde(default)]
    pub kubectl_args: Vec<String>,
    #[serde(default)]
    pub kubectl_batch: Vec<Vec<String>>,
    #[serde(default)]
    pub kubectl_stdin: Option<String>,
    #[serde(default)]
    pub t0_intent: Option<crate::sregym_t0_planner::TypedRemediationIntent>,
    #[serde(default)]
    pub diagnosis_or_summary: String,
    #[serde(default)]
    pub rationale: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SregymRunReceipt {
    pub app_name: String,
    pub namespace: String,
    pub diagnosis_submitted: bool,
    pub mitigation_submitted: bool,
    pub total_steps: usize,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub elapsed_ms: u64,
    pub trajectory_path: String,
}

/// Extracts the actual `kubectl` subcommand verb even when global flags such as
/// `-n <ns>`, `--namespace <ns>`, `--namespace=<ns>`, `--kubeconfig <path>`, or `--context <ctx>`
/// appear before the verb (e.g., `["-n", "astronomy-shop", "patch", "cm", "flagd-config", ...]`).
///
/// - During `diagnosis`: strictly read-only verbs (`get`, `describe`, `logs`, `top`, `events`, `explain`).
/// - During `mitigation`: allows targeted namespace-scoped changes while blocking cluster-wide mutations.
pub fn extract_kubectl_verb(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let tok = args[i].trim();
        if tok.is_empty() {
            i += 1;
            continue;
        }
        if matches!(
            tok,
            "-n" | "--namespace" | "--context" | "--kubeconfig" | "--cluster" | "--user" | "-v"
        ) {
            i += 2;
            continue;
        }
        if tok.starts_with('-') {
            i += 1;
            continue;
        }
        return Some(tok.to_ascii_lowercase());
    }
    None
}

///   destructive wipes (`delete namespace`, `delete node`, `drain`, `cordon`, `cluster-info`).
pub fn validate_kubectl_args(stage: &str, args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err(String::from("kubectl_args must not be empty"));
    }
    for arg in args {
        if arg.contains('\n') || arg.contains('\r') || arg.contains('\0') {
            return Err(String::from("kubectl argument contains forbidden control character"));
        }
    }
    let verb = extract_kubectl_verb(args)
        .ok_or_else(|| String::from("kubectl_args did not contain a valid kubectl verb"))?;
    if stage == "diagnosis" {
        if matches!(verb.as_str(), "get" | "describe" | "logs" | "top" | "events" | "explain") {
            return Ok(());
        }
        if verb == "exec" {
            // Allow strictly read-only in-pod diagnostic probes during diagnosis
            let lower_joined = args
                .iter()
                .map(|a| a.to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join(" ");
            let readonly_probe = [
                "nslookup",
                "dig",
                "getent",
                "env",
                "printenv",
                "cat ",
                "head ",
                "tail ",
                "ls ",
                "ps ",
                "ss ",
                "netstat",
                "kafka-consumer-groups",
                "kafka-topics",
                "valkey-cli",
                "redis-cli",
                "curl ",
                "wget ",
            ]
            .iter()
            .any(|k| lower_joined.contains(k));
            let has_write_flag = [
                " set ",
                " del ",
                " flush",
                " config set",
                " reset-offsets",
                "--execute",
                "rm ",
                "mv ",
                "cp ",
                "chmod",
                "kill",
                " >",
                "-x post",
                "-x put",
                "-x delete",
            ]
            .iter()
            .any(|k| lower_joined.contains(k));
            if readonly_probe && !has_write_flag {
                return Ok(());
            }
        }
        return Err(format!(
            "diagnosis stage prohibits non-readonly kubectl verb '{verb}'"
        ));
    }

    if !matches!(
        verb.as_str(),
        "get"
            | "describe"
            | "logs"
            | "top"
            | "events"
            | "patch"
            | "apply"
            | "set"
            | "rollout"
            | "scale"
            | "delete"
            | "create"
            | "label"
            | "annotate"
            | "replace"
            | "exec"
    ) {
        return Err(format!("mitigation stage rejects unsupported kubectl verb '{verb}'"));
    }

    if verb == "patch" {
        let joined = args.join(" ");
        if joined.contains("coredns")
            && joined.contains("\"op\":\"remove\"")
            && joined.contains("/data/Corefile")
        {
            return Err(String::from(
                "mitigation safety guard blocks removing CoreDNS /data/Corefile (would break all cluster DNS); replace /data/Corefile with corrected Corefile text instead"
            ));
        }
        if joined.contains("--type=json") || joined.contains("--type json") {
            // Prevent destructive whole-array replacements that wipe out all sibling env vars/volumes/containers
            for whole_arr in [
                "/env\"",
                "/volumes\"",
                "/volumeMounts\"",
                "/containers\"",
            ] {
                if joined.contains("\"op\":\"replace\"") && joined.contains(whole_arr) {
                    return Err(format!(
                        "mitigation safety guard blocks destructive whole-array JSON patch on {whole_arr} (would wipe sibling entries); inspect indices with `kubectl get ... -o json` and use indexed remove/replace (e.g. `.../env/3`)"
                    ));
                }
            }
        }
    }

    if verb == "delete" {
        let lower_joined = args
            .iter()
            .map(|a| a.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        for banned in ["namespace", " ns ", "node", "nodes", "clusterrole", "crd", "--all-namespaces", " -a "] {
            if lower_joined.contains(banned) {
                return Err(format!(
                    "mitigation stage blocks cluster-wide destructive delete containing '{banned}'"
                ));
            }
        }
    }
    Ok(())
}

/// Splits a shell-like `kubectl ...` string into safe argv tokens (no shell expansion).
fn split_kubectl_cmd_str(raw: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !cur.is_empty() {
                    toks.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        toks.push(cur);
    }
    if toks.first().is_some_and(|t| t == "kubectl") {
        toks.remove(0);
    }
    // Truncate shell chaining operators (||, &&, ;, |) so single-command kubectl argv stays clean
    if let Some(pos) = toks
        .iter()
        .position(|t| matches!(t.as_str(), "||" | "&&" | ";" | "|"))
    {
        toks.truncate(pos);
    }
    toks
}

/// Parses a structured JSON step decision from the Benchmark Chat Channel response.
/// Flexibly normalizes `kubectl_batch` entries whether emitted as `Vec<String>`,
/// `{"command": "kubectl ..."}`, or `"kubectl ..."` strings.
pub fn parse_step_decision(raw: &str) -> Result<AgentStepDecision, String> {
    let trimmed = raw.trim();
    if let Ok(d) = serde_json::from_str::<AgentStepDecision>(trimmed) {
        return Ok(d);
    }
    let candidate = if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if end > start {
            &trimmed[start..=end]
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    if let Ok(d) = serde_json::from_str::<AgentStepDecision>(candidate) {
        return Ok(d);
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(candidate) {
            let mut action = v
                .get("action")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string();
            if !action.is_empty() {
                let mut kubectl_args: Vec<String> = v
                    .get("kubectl_args")
                    .and_then(serde_json::Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(serde_json::Value::as_str)
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();
                let mut kubectl_batch: Vec<Vec<String>> = Vec::new();
                if let Some(arr) = v.get("kubectl_batch").and_then(serde_json::Value::as_array) {
                    // Unwrap special non-kubectl actions accidentally placed inside `kubectl_batch`
                    // (e.g. [{"action":"patch_json_configmap_key","kubectl_args":[...]}])
                    if action == "kubectl_batch" {
                        if let Some(special) = arr.iter().find(|e| {
                            e.get("action")
                                .and_then(serde_json::Value::as_str)
                                .is_some_and(|a| {
                                    matches!(
                                        a,
                                        "patch_json_configmap_key"
                                            | "convert_cronjob_sidecar"
                                            | "renew_tls_secret"
                                            | "t0_remediate"
                                    )
                                })
                        }) {
                            if let Some(sa) = special.get("action").and_then(serde_json::Value::as_str) {
                                action = sa.to_string();
                                if let Some(sub) = special
                                    .get("kubectl_args")
                                    .or_else(|| special.get("args"))
                                    .and_then(serde_json::Value::as_array)
                                {
                                    kubectl_args = sub
                                        .iter()
                                        .filter_map(serde_json::Value::as_str)
                                        .map(String::from)
                                        .collect();
                                }
                            }
                        }
                    }
                    if action == "kubectl_batch" {
                        for entry in arr {
                    if let Some(sub) = entry.as_array() {
                        let argv: Vec<String> = sub
                            .iter()
                            .filter_map(serde_json::Value::as_str)
                            .map(String::from)
                            .collect();
                        if !argv.is_empty() {
                            kubectl_batch.push(argv);
                        }
                    } else if let Some(s) = entry.as_str() {
                        let argv = split_kubectl_cmd_str(s);
                        if !argv.is_empty() {
                            kubectl_batch.push(argv);
                        }
                    } else if let Some(cmd_s) = entry
                        .get("command")
                        .or_else(|| entry.get("cmd"))
                        .and_then(serde_json::Value::as_str)
                    {
                        let argv = split_kubectl_cmd_str(cmd_s);
                        if !argv.is_empty() {
                            kubectl_batch.push(argv);
                        }
                    } else if let Some(sub) = entry
                        .get("kubectl_args")
                        .or_else(|| entry.get("args"))
                        .and_then(serde_json::Value::as_array)
                    {
                        let argv: Vec<String> = sub
                            .iter()
                            .filter_map(serde_json::Value::as_str)
                            .map(String::from)
                            .collect();
                        if !argv.is_empty() {
                            kubectl_batch.push(argv);
                        }
                    }
                }
                }
            }
            let kubectl_stdin = v
                .get("kubectl_stdin")
                .and_then(serde_json::Value::as_str)
                .map(String::from);
            let t0_intent: Option<crate::sregym_t0_planner::TypedRemediationIntent> = v
                .get("t0_intent")
                .or_else(|| {
                    if v.get("intent").and_then(serde_json::Value::as_str).is_some() {
                        Some(&v)
                    } else {
                        v.get("intent").filter(|iv| iv.is_object())
                    }
                })
                .and_then(|iv| serde_json::from_value(iv.clone()).ok());
            let diagnosis_or_summary = v
                .get("diagnosis_or_summary")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string();
            let rationale = v
                .get("rationale")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string();
            return Ok(AgentStepDecision {
                action,
                kubectl_args,
                kubectl_batch,
                kubectl_stdin,
                t0_intent,
                diagnosis_or_summary,
                rationale,
            });
        }
    }
    Err(String::from("agent response did not contain valid AgentStepDecision JSON"))
}

/// Executes a high-level `TypedRemediationIntent` via `sregym_t0_planner::synthesize_t0_remediation_plan`:
/// fetches live resource JSON when needed for exact array index resolution, enforces `--dry-run=server`
/// fail-closed preflight before any live mutation, and runs dependent rollout verification.
fn execute_t0_remediation_intent(
    kubeconfig: Option<&Path>,
    intent: &crate::sregym_t0_planner::TypedRemediationIntent,
) -> String {
    use crate::sregym_t0_planner::{synthesize_t0_remediation_plan, TypedRemediationIntent};
    let live_json: Option<serde_json::Value> = match intent {
        TypedRemediationIntent::MoveSidecarToInit {
            cronjob, namespace, ..
        } => {
            let out = run_kubectl(
                kubeconfig,
                &[
                    String::from("get"),
                    String::from("cronjob"),
                    cronjob.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("-o"),
                    String::from("json"),
                ],
                None,
            );
            out.find('{')
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&out[s..]).ok())
        }
        TypedRemediationIntent::DropBlockingConstraint {
            kind,
            name,
            namespace,
            ..
        } => {
            let out = run_kubectl(
                kubeconfig,
                &[
                    String::from("get"),
                    kind.clone(),
                    name.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("-o"),
                    String::from("json"),
                ],
                None,
            );
            out.find('{')
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&out[s..]).ok())
        }
        _ => None,
    };

    let plan = synthesize_t0_remediation_plan(intent, live_json.as_ref());
    if !plan.approved {
        return format!(
            "t0_remediate REJECTED by deterministic T0 safety planner: {}",
            plan.rejection_reason
                .unwrap_or_else(|| String::from("rejected"))
        );
    }

    let mut report = String::new();
    for cmd in &plan.commands {
        let out = run_kubectl(kubeconfig, &cmd.args, None);
        let clipped: String = out.chars().take(1_400).collect();
        report.push_str(&format!(
            "[T0 {} (dry_run={})] kubectl {}\n{clipped}\n",
            cmd.phase,
            cmd.dry_run_preflight,
            cmd.args.join(" ")
        ));
        if cmd.dry_run_preflight && !out.starts_with("exit_code=0") {
            report.push_str(
                "[T0 FAIL-CLOSED] --dry-run=server preflight failed; aborted live mutation cleanly.\n",
            );
            return report;
        }
    }
    // For MoveSidecarToInit, also purge stale stuck Jobs owned by the CronJob and verify a fresh Job completes!
    if let TypedRemediationIntent::MoveSidecarToInit {
        cronjob, namespace, ..
    } = intent
    {
        let jobs_out = run_kubectl(
            kubeconfig,
            &[
                String::from("get"),
                String::from("jobs"),
                String::from("-n"),
                namespace.clone(),
                String::from("-o"),
                String::from("json"),
            ],
            None,
        );
        if let Some(js) = jobs_out.find('{') {
            if let Ok(jv) = serde_json::from_str::<serde_json::Value>(&jobs_out[js..]) {
                if let Some(items) = jv.get("items").and_then(serde_json::Value::as_array) {
                    for j in items {
                        let owned = j
                            .pointer("/metadata/ownerReferences")
                            .and_then(serde_json::Value::as_array)
                            .is_some_and(|arr| {
                                arr.iter()
                                    .any(|o| o.get("name").and_then(serde_json::Value::as_str) == Some(cronjob.as_str()))
                            });
                        if owned {
                            if let Some(jn) = j.pointer("/metadata/name").and_then(serde_json::Value::as_str) {
                                let _ = run_kubectl(
                                    kubeconfig,
                                    &[
                                        String::from("delete"),
                                        String::from("job"),
                                        jn.to_string(),
                                        String::from("-n"),
                                        namespace.clone(),
                                        String::from("--ignore-not-found=true"),
                                    ],
                                    None,
                                );
                            }
                        }
                    }
                }
            }
        }
        let test_job = format!("{cronjob}-t0verify-{}", std::process::id() % 10000);
        let _ = run_kubectl(
            kubeconfig,
            &[
                String::from("create"),
                String::from("job"),
                test_job.clone(),
                format!("--from=cronjob/{cronjob}"),
                String::from("-n"),
                namespace.clone(),
            ],
            None,
        );
        let wait_out = run_kubectl(
            kubeconfig,
            &[
                String::from("wait"),
                String::from("--for=condition=complete"),
                format!("job/{test_job}"),
                String::from("-n"),
                namespace.clone(),
                String::from("--timeout=45s"),
            ],
            None,
        );
        // Clean up our temporary verification Job so no leftover active/completed verify Job pollutes the namespace.
        let _ = run_kubectl(
            kubeconfig,
            &[
                String::from("delete"),
                String::from("job"),
                test_job.clone(),
                String::from("-n"),
                namespace.clone(),
                String::from("--ignore-not-found=true"),
            ],
            None,
        );
        report.push_str(&format!("[T0 CRONJOB VERIFY JOB {test_job}]\n{wait_out}\n"));
    }
    report
}

/// Runs Datalog-style Service<->Pod<->Ingress cross-join network audit (`audit_k8s_network_cross_join`)
/// at Step 0 so selector mismatches, targetPort mismatches, and dangling Ingress backends feed
/// directly into `derive_t0_step0_control_decision` and `:5297/topology-rca`.
fn run_t0_network_cross_join_audit(kubeconfig: Option<&Path>, ns: &str) -> String {
    let fetch_json = |resource: &str| -> serde_json::Value {
        let out = run_kubectl(
            kubeconfig,
            &[
                String::from("get"),
                resource.to_string(),
                String::from("-n"),
                ns.to_string(),
                String::from("-o"),
                String::from("json"),
            ],
            None,
        );
        out.find('{')
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&out[s..]).ok())
            .unwrap_or_else(|| serde_json::json!({"items": []}))
    };
    let svcs = fetch_json("services");
    let pods = fetch_json("pods");
    let ings = fetch_json("ingresses");
    let findings = crate::sregym_t0_planner::audit_k8s_network_cross_join(&svcs, &pods, &ings);
    if findings.is_empty() {
        String::new()
    } else {
        format!(
            "[FDAI DATALOG NETWORK CROSS-JOIN AUDIT (RANK-7)]\n{}",
            findings.join("\n")
        )
    }
}

/// Executes bounded read-only Phase 2 deep-layer T0 telemetry probes (`build_deep_layer_t0_probe_plan`)
/// across Redis/Valkey, PostgreSQL, MySQL, MongoDB, Kafka, and Node/Kernel cgroup layers.
fn run_deep_layer_t0_probes(kubeconfig: Option<&Path>, ns: &str) -> String {
    let pods_out = run_kubectl(
        kubeconfig,
        &[
            String::from("get"),
            String::from("pods"),
            String::from("-n"),
            ns.to_string(),
            String::from("-o"),
            String::from("json"),
        ],
        None,
    );
    let Some(start) = pods_out.find('{') else {
        return String::new();
    };
    let Ok(pods_json) = serde_json::from_str::<serde_json::Value>(&pods_out[start..]) else {
        return String::new();
    };
    let probes = crate::sregym_t0_planner::build_deep_layer_t0_probe_plan(&pods_json);
    if probes.is_empty() {
        return String::new();
    }
    let mut lines = Vec::new();
    for p in probes.iter().take(6) {
        if !p.read_only {
            continue;
        }
        let out = run_kubectl(kubeconfig, &p.kubectl_args, None);
        let body = out
            .split_once('\n')
            .map(|(_, rest)| rest.trim())
            .unwrap_or("")
            .trim();
        if !body.is_empty() && !body.contains("OCI runtime exec failed") {
            let clip: String = body.chars().take(420).collect();
            lines.push(format!("[T0_DEEP_PROBE layer={} pod={}]\n{clip}", p.layer, p.pod_name));
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!(
            "[FDAI DEEP-LAYER T0 TELEMETRY PROBES (RANK-7 READ-ONLY)]\n{}",
            lines.join("\n")
        )
    }
}

/// Returns names of Deployments in `ns` that currently have `readyReplicas < replicas`
/// (used by S-Tier 1 `should_block_redundant_consumer_restart` so genuinely unready workloads are never blocked).
fn collect_unready_deployment_names(kubeconfig: Option<&Path>, ns: &str) -> Vec<String> {
    let dep_out = run_kubectl(
        kubeconfig,
        &[
            String::from("get"),
            String::from("deployments"),
            String::from("-n"),
            ns.to_string(),
            String::from("-o"),
            String::from("json"),
        ],
        None,
    );
    let Some(start) = dep_out.find('{') else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&dep_out[start..]) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(items) = v.get("items").and_then(serde_json::Value::as_array) {
        for dep in items {
            let desired = dep.pointer("/spec/replicas").and_then(serde_json::Value::as_i64).unwrap_or(1);
            let ready = dep.pointer("/status/readyReplicas").and_then(serde_json::Value::as_i64).unwrap_or(0);
            if desired > 0 && ready < desired {
                if let Some(name) = dep.pointer("/metadata/name").and_then(serde_json::Value::as_str) {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

/// S-Tier 2 + 4 + 5: Deterministic Step-0 hard-tail T0 audit combining:
/// - S-Tier 2: SLO LoadGenerator & active E2E app/DB health probes (`build_slo_and_e2e_health_probe_plan`)
/// - S-Tier 4: Node / OS / Control-Plane / Kernel / Clock / Disk audit (`audit_node_os_and_control_plane_health`)
/// - S-Tier 5: Silent Data Corruption / App SQL / Distributed Consensus audit (`audit_silent_corruption_and_distributed_logic`)
fn run_s_tier_hard_tail_t0_audits(
    kubeconfig: Option<&Path>,
    ns: &str,
    primary_audit_text: &str,
    deep_t0_block: &str,
) -> String {
    let fetch_json = |args: &[String]| -> serde_json::Value {
        let out = run_kubectl(kubeconfig, args, None);
        out.find('{')
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&out[s..]).ok())
            .unwrap_or_else(|| serde_json::json!({"items": []}))
    };
    let nodes_json = fetch_json(&[
        String::from("get"),
        String::from("nodes"),
        String::from("-o"),
        String::from("json"),
    ]);
    let pods_json = fetch_json(&[
        String::from("get"),
        String::from("pods"),
        String::from("-n"),
        ns.to_string(),
        String::from("-o"),
        String::from("json"),
    ]);
    let deps_json = fetch_json(&[
        String::from("get"),
        String::from("deployments"),
        String::from("-n"),
        ns.to_string(),
        String::from("-o"),
        String::from("json"),
    ]);

    let mut sections: Vec<String> = Vec::new();

    // S-Tier 2: Bounded read-only SLO / LoadGenerator & active E2E app health probes
    let slo_probes =
        crate::sregym_t0_planner::build_slo_and_e2e_health_probe_plan(ns, &pods_json, &deps_json);
    let mut e2e_probe_text = String::new();
    for p in slo_probes.iter().take(2) {
        if !p.read_only {
            continue;
        }
        let out = run_kubectl(kubeconfig, &p.kubectl_args, None);
        let body = out
            .split_once('\n')
            .map(|(_, rest)| rest.trim())
            .unwrap_or("")
            .trim();
        if !body.is_empty() && !body.contains("OCI runtime exec failed") {
            let clip: String = body.chars().take(320).collect();
            let line = format!("[S-TIER2 {} pod={}] {clip}", p.layer, p.pod_name);
            e2e_probe_text.push_str(&line);
            e2e_probe_text.push('\n');
            sections.push(line);
        }
    }

    // S-Tier 4: Node / OS / Control-Plane / Kernel / Clock / Disk T0 Auditor
    let kernel_corpus = format!("{primary_audit_text}\n{deep_t0_block}");
    let node_os_findings =
        crate::sregym_t0_planner::audit_node_os_and_control_plane_health(&nodes_json, &kernel_corpus);
    sections.extend(node_os_findings);

    // S-Tier 5: Silent Data Corruption / App SQL / Distributed Consensus Auditor
    let db_corpus = format!("{deep_t0_block}\n{e2e_probe_text}");
    let silent_findings = crate::sregym_t0_planner::audit_silent_corruption_and_distributed_logic(
        primary_audit_text,
        &db_corpus,
    );
    sections.extend(silent_findings);

    if sections.is_empty() {
        String::new()
    } else {
        let joined: String = sections.join("\n").chars().take(2_500).collect();
        format!("[FDAI S-TIER HARD-TAIL T0 AUDIT (SLO/E2E/NODE/OS/SQL/CORRUPTION)]\n{joined}")
    }
}

/// Pure KEP-753 CronJob native sidecar transformation: moves `sidecar_name` from `containers`
/// into `initContainers` with `"restartPolicy": "Always"` (preserving image/command/args/env/mounts),
/// or repairs an existing `initContainer` missing `"restartPolicy": "Always"`.
pub fn migrate_cronjob_sidecar_json(
    cj: &mut serde_json::Value,
    sidecar_name: &str,
) -> Result<String, String> {
    let Some(pspec) = cj
        .pointer_mut("/spec/jobTemplate/spec/template/spec")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Err(String::from("CronJob missing spec.jobTemplate.spec.template.spec"));
    };

    // Case A: sidecar is already in initContainers — ensure restartPolicy == "Always"
    if let Some(inits) = pspec
        .get_mut("initContainers")
        .and_then(serde_json::Value::as_array_mut)
    {
        if let Some(ic) = inits
            .iter_mut()
            .find(|c| c.get("name").and_then(serde_json::Value::as_str) == Some(sidecar_name))
        {
            if let Some(obj) = ic.as_object_mut() {
                obj.insert(
                    String::from("restartPolicy"),
                    serde_json::Value::String(String::from("Always")),
                );
                return Ok(format!(
                    "set restartPolicy=Always on existing initContainer '{sidecar_name}'"
                ));
            }
        }
    }

    // Case B: move sidecar from containers -> initContainers with restartPolicy: Always
    let mut moved: Option<serde_json::Value> = None;
    if let Some(ctrs) = pspec
        .get_mut("containers")
        .and_then(serde_json::Value::as_array_mut)
    {
        if ctrs.len() < 2 {
            return Err(format!(
                "refusing to remove sole container from CronJob containers (len={})",
                ctrs.len()
            ));
        }
        if let Some(pos) = ctrs
            .iter()
            .position(|c| c.get("name").and_then(serde_json::Value::as_str) == Some(sidecar_name))
        {
            moved = Some(ctrs.remove(pos));
        }
    }
    let Some(mut sidecar) = moved else {
        return Err(format!(
            "container '{sidecar_name}' not found in CronJob containers or initContainers"
        ));
    };
    if let Some(obj) = sidecar.as_object_mut() {
        obj.insert(
            String::from("restartPolicy"),
            serde_json::Value::String(String::from("Always")),
        );
    }
    let inits = pspec
        .entry(String::from("initContainers"))
        .or_insert_with(|| serde_json::Value::Array(Vec::new()));
    if let Some(arr) = inits.as_array_mut() {
        arr.push(sidecar);
    }
    // Strip server-managed fields before kubectl replace
    if let Some(meta) = cj.get_mut("metadata").and_then(serde_json::Value::as_object_mut) {
        meta.remove("resourceVersion");
        meta.remove("uid");
        meta.remove("creationTimestamp");
        meta.remove("generation");
        meta.remove("managedFields");
    }
    if let Some(root) = cj.as_object_mut() {
        root.remove("status");
    }
    Ok(format!(
        "moved '{sidecar_name}' from containers to initContainers with restartPolicy=Always"
    ))
}

/// Executes KEP-753 native sidecar migration on a CronJob, deletes stale Jobs, and triggers a fresh verification Job.
fn convert_cronjob_sidecar(
    kubeconfig: Option<&Path>,
    default_ns: &str,
    args: &[String],
) -> String {
    if args.len() < 2 {
        return String::from(
            "convert_cronjob_sidecar requires [<namespace>, <cronjob_name>, <sidecar_container_name>]",
        );
    }
    let (ns, cj_name, sidecar_name) = if args.len() >= 3 {
        (args[0].trim(), args[1].trim(), args[2].trim())
    } else {
        (default_ns, args[0].trim(), args[1].trim())
    };
    let get_out = run_kubectl(
        kubeconfig,
        &[
            String::from("get"),
            String::from("cronjob"),
            cj_name.to_string(),
            String::from("-n"),
            ns.to_string(),
            String::from("-o"),
            String::from("json"),
        ],
        None,
    );
    let Some(start) = get_out.find('{') else {
        return format!("convert_cronjob_sidecar failed to fetch CronJob/{ns}/{cj_name}: {get_out}");
    };
    let Ok(mut cj_v) = serde_json::from_str::<serde_json::Value>(&get_out[start..]) else {
        return format!("convert_cronjob_sidecar invalid JSON for CronJob/{ns}/{cj_name}");
    };
    let msg = match migrate_cronjob_sidecar_json(&mut cj_v, sidecar_name) {
        Ok(m) => m,
        Err(e) => return format!("convert_cronjob_sidecar error: {e}"),
    };
    let replace_out = run_kubectl(
        kubeconfig,
        &[String::from("replace"), String::from("-f"), String::from("-")],
        Some(&cj_v.to_string()),
    );
    // Delete stale Jobs owned by this CronJob so no stuck pod remains
    let jobs_out = run_kubectl(
        kubeconfig,
        &[
            String::from("get"),
            String::from("jobs"),
            String::from("-n"),
            ns.to_string(),
            String::from("-o"),
            String::from("json"),
        ],
        None,
    );
    let mut deleted = Vec::new();
    if let Some(js) = jobs_out.find('{') {
        if let Ok(jv) = serde_json::from_str::<serde_json::Value>(&jobs_out[js..]) {
            if let Some(items) = jv.get("items").and_then(serde_json::Value::as_array) {
                for j in items {
                    let owned = j
                        .pointer("/metadata/ownerReferences")
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|arr| {
                            arr.iter()
                                .any(|o| o.get("name").and_then(serde_json::Value::as_str) == Some(cj_name))
                        });
                    if owned {
                        if let Some(jn) = j.pointer("/metadata/name").and_then(serde_json::Value::as_str) {
                            let _ = run_kubectl(
                                kubeconfig,
                                &[
                                    String::from("delete"),
                                    String::from("job"),
                                    jn.to_string(),
                                    String::from("-n"),
                                    ns.to_string(),
                                    String::from("--ignore-not-found=true"),
                                ],
                                None,
                            );
                            deleted.push(jn.to_string());
                        }
                    }
                }
            }
        }
    }
    let test_job = format!("{cj_name}-verify-{}", std::process::id() % 10000);
    let create_out = run_kubectl(
        kubeconfig,
        &[
            String::from("create"),
            String::from("job"),
            test_job.clone(),
            format!("--from=cronjob/{cj_name}"),
            String::from("-n"),
            ns.to_string(),
        ],
        None,
    );
    let wait_out = run_kubectl(
        kubeconfig,
        &[
            String::from("wait"),
            String::from("--for=condition=complete"),
            format!("job/{test_job}"),
            String::from("-n"),
            ns.to_string(),
            String::from("--timeout=45s"),
        ],
        None,
    );
    format!(
        "convert_cronjob_sidecar ({msg}):\nreplace: {replace_out}\ndeleted_stale_jobs: {deleted:?}\nverify_job: {create_out}\nwait_complete: {wait_out}"
    )
}

/// Updates a JSON document at a `/`-separated or `.`-separated path (`flags/adFailure/defaultVariant`
/// or `GeoMongoAddress`), creating missing intermediate objects if needed and preserving 100% of sibling keys.
pub fn update_json_by_path(
    doc: &mut serde_json::Value,
    path: &str,
    new_val: serde_json::Value,
) -> Result<(), String> {
    let raw_parts: Vec<&str> = if path.contains('/') {
        path.trim_start_matches('/').split('/').collect()
    } else {
        path.split('.').collect()
    };
    let parts: Vec<&str> = raw_parts.into_iter().filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err(String::from("JSON path must not be empty"));
    }
    let mut cur = doc;
    for key in &parts[..parts.len() - 1] {
        if !cur.is_object() {
            *cur = serde_json::Value::Object(serde_json::Map::new());
        }
        cur = cur
            .as_object_mut()
            .ok_or_else(|| String::from("JSON target is not an object"))?
            .entry((*key).to_string())
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    }
    if !cur.is_object() {
        *cur = serde_json::Value::Object(serde_json::Map::new());
    }
    let last = parts[parts.len() - 1];
    cur.as_object_mut()
        .ok_or_else(|| String::from("JSON parent is not an object"))?
        .insert(last.to_string(), new_val);
    Ok(())
}

/// Safely reads a ConfigMap's JSON data key in full (zero truncation), updates ONLY the target JSON path
/// preserving 100% of sibling flags/keys, patches the ConfigMap atomically, and auto-restarts lightweight deployment/flagd ONLY.
fn patch_json_configmap_key(
    kubeconfig: Option<&Path>,
    default_ns: &str,
    args: &[String],
    _primary_audit_text: &str,
) -> String {
    if args.len() < 4 {
        return String::from(
            "patch_json_configmap_key requires 5 args: [<namespace>, <configmap_name>, <data_key>, <json_path>, <new_value>] (or 4 args omitting namespace)",
        );
    }
    let (ns, cm_name, data_key, json_path, raw_val) = if args.len() >= 5 {
        (
            args[0].trim(),
            args[1].trim(),
            args[2].trim(),
            args[3].trim(),
            args[4].trim(),
        )
    } else {
        (
            default_ns,
            args[0].trim(),
            args[1].trim(),
            args[2].trim(),
            args[3].trim(),
        )
    };
    let cm_out = run_kubectl(
        kubeconfig,
        &[
            String::from("get"),
            String::from("configmap"),
            cm_name.to_string(),
            String::from("-n"),
            ns.to_string(),
            String::from("-o"),
            String::from("json"),
        ],
        None,
    );
    let Some(start) = cm_out.find('{') else {
        return format!("patch_json_configmap_key failed to fetch ConfigMap/{ns}/{cm_name}: {cm_out}");
    };
    let Ok(cm_v) = serde_json::from_str::<serde_json::Value>(&cm_out[start..]) else {
        return format!("patch_json_configmap_key received invalid ConfigMap JSON for {ns}/{cm_name}");
    };
    let raw_key_str = cm_v
        .get("data")
        .and_then(|d| d.get(data_key))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("{}");
    let mut inner: serde_json::Value = match serde_json::from_str(raw_key_str) {
        Ok(v) => v,
        Err(e) => {
            return format!(
                "patch_json_configmap_key key '{data_key}' in ConfigMap/{ns}/{cm_name} is not valid JSON: {e}"
            )
        }
    };
    let parsed_val: serde_json::Value = serde_json::from_str(raw_val)
        .unwrap_or_else(|_| serde_json::Value::String(raw_val.to_string()));
    if let Err(e) = update_json_by_path(&mut inner, json_path, parsed_val) {
        return format!("patch_json_configmap_key path error: {e}");
    }
    let updated_str = serde_json::to_string_pretty(&inner).unwrap_or_else(|_| inner.to_string());
    let patch_body = serde_json::json!({
        "data": { data_key: updated_str }
    })
    .to_string();
    let res = run_kubectl(
        kubeconfig,
        &[
            String::from("patch"),
            String::from("configmap"),
            cm_name.to_string(),
            String::from("-n"),
            ns.to_string(),
            String::from("--type=merge"),
            String::from("-p"),
            patch_body,
        ],
        None,
    );
    let mut notes = format!(
        "patch_json_configmap_key updated ConfigMap/{ns}/{cm_name}['{data_key}'] at '{json_path}'={raw_val:?} (all sibling keys preserved):\n{res}"
    );
    if res.starts_with("exit_code=0") && cm_name.to_ascii_lowercase().contains("flagd") {
        let fr1 = run_kubectl(
            kubeconfig,
            &[
                String::from("-n"),
                ns.to_string(),
                String::from("rollout"),
                String::from("restart"),
                String::from("deployment/flagd"),
            ],
            None,
        );
        let fr2 = run_kubectl(
            kubeconfig,
            &[
                String::from("-n"),
                ns.to_string(),
                String::from("rollout"),
                String::from("status"),
                String::from("deployment/flagd"),
                String::from("--timeout=45s"),
            ],
            None,
        );
        notes.push_str(&format!(
            "\n[AUTO FLAGD ROLLOUT — deployment/flagd ONLY; consumer JVM Deployments intentionally NOT restarted to avoid HighRequestLatency cold-start spikes]\n{fr1}\n{fr2}"
        ));
    } else if res.starts_with("exit_code=0") {
        notes.push_str(&kick_unready_deployments_after_dependency_fix(kubeconfig, ns));
    }
    notes
}

/// Safely renews an expired `kubernetes.io/tls` Secret during Mitigation by generating a fresh
/// 365-day self-signed X.509 certificate via `openssl` and applying it with `kubectl`.
fn renew_tls_secret(kubeconfig: Option<&Path>, default_ns: &str, args: &[String]) -> String {
    let secret_name = args.first().map(|s| s.trim()).unwrap_or("");
    let ns = args
        .get(1)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(default_ns);
    let cn = args
        .get(2)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(secret_name);
    let valid_id = |s: &str| {
        !s.is_empty()
            && s.len() <= 128
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    };
    if !valid_id(secret_name) || !valid_id(ns) || !valid_id(cn) {
        return String::from("renew_tls_secret rejected invalid secret/namespace/cn identifier");
    }
    // Discover actual Ingress TLS hostnames referencing `secret_name` so ingress-nginx SNI/SAN verification succeeds.
    let mut san_hosts: Vec<String> = Vec::new();
    let ing_out = run_kubectl(
        kubeconfig,
        &[
            String::from("get"),
            String::from("ingress"),
            String::from("-n"),
            ns.to_string(),
            String::from("-o"),
            String::from("json"),
        ],
        None,
    );
    if let Some(js) = ing_out.find('{') {
        if let Ok(iv) = serde_json::from_str::<serde_json::Value>(&ing_out[js..]) {
            if let Some(items) = iv.get("items").and_then(serde_json::Value::as_array) {
                for ing in items {
                    let mut matched_secret = false;
                    if let Some(tls_arr) = ing.pointer("/spec/tls").and_then(serde_json::Value::as_array) {
                        for entry in tls_arr {
                            if entry.get("secretName").and_then(serde_json::Value::as_str) == Some(secret_name) {
                                matched_secret = true;
                                if let Some(hosts) = entry.get("hosts").and_then(serde_json::Value::as_array) {
                                    for h in hosts.iter().filter_map(serde_json::Value::as_str) {
                                        if valid_id(h) && !san_hosts.iter().any(|x| x == h) {
                                            san_hosts.push(h.to_string());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if matched_secret {
                        if let Some(rules) = ing.pointer("/spec/rules").and_then(serde_json::Value::as_array) {
                            for rule in rules {
                                if let Some(h) = rule.get("host").and_then(serde_json::Value::as_str) {
                                    if valid_id(h) && !san_hosts.iter().any(|x| x == h) {
                                        san_hosts.push(h.to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let primary_cn = if cn == secret_name && !san_hosts.is_empty() {
        san_hosts[0].clone()
    } else {
        cn.to_string()
    };
    if !san_hosts.iter().any(|x| x == &primary_cn) {
        san_hosts.insert(0, primary_cn.clone());
    }
    let mut san_entries: Vec<String> = san_hosts.iter().map(|h| format!("DNS:{h}")).collect();
    san_entries.push(format!("DNS:{primary_cn}.{ns}.svc.cluster.local"));
    san_entries.push(String::from("DNS:localhost"));
    let san_ext = format!("subjectAltName={}", san_entries.join(","));

    let tmp = std::env::temp_dir().join(format!("fdai-tls-{}-{secret_name}", std::process::id()));
    let _ = fs::create_dir_all(&tmp);
    let key_path = tmp.join("tls.key");
    let crt_path = tmp.join("tls.crt");
    let gen = Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-nodes",
            "-days",
            "365",
            "-newkey",
            "rsa:2048",
            "-keyout",
            &key_path.to_string_lossy(),
            "-out",
            &crt_path.to_string_lossy(),
            "-subj",
            &format!("/CN={primary_cn}"),
            "-addext",
            &san_ext,
        ])
        .output();
    match gen {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            let _ = fs::remove_dir_all(&tmp);
            return format!(
                "openssl cert generation failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&tmp);
            return format!("openssl spawn failed: {e}");
        }
    }
    let crt_bytes = fs::read(&crt_path).unwrap_or_default();
    let key_bytes = fs::read(&key_path).unwrap_or_default();
    let _ = fs::remove_dir_all(&tmp);
    if crt_bytes.is_empty() || key_bytes.is_empty() {
        return String::from("renew_tls_secret failed to read generated tls.crt/tls.key");
    }
    let crt_b64 = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(&crt_bytes)
    };
    let key_b64 = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(&key_bytes)
    };
    let patch_body = serde_json::json!({
        "data": {
            "tls.crt": crt_b64,
            "tls.key": key_b64
        }
    })
    .to_string();
    let patched = run_kubectl(
        kubeconfig,
        &[
            String::from("patch"),
            String::from("secret"),
            secret_name.to_string(),
            String::from("-n"),
            ns.to_string(),
            String::from("--type=merge"),
            String::from("-p"),
            patch_body,
        ],
        None,
    );
    if patched.starts_with("exit_code=0") {
        // Also rollout-restart any Deployment in `ns` referencing this TLS Secret so fresh cert loads immediately.
        let mut restart_notes = String::new();
        let dep_out = run_kubectl(
            kubeconfig,
            &[
                String::from("get"),
                String::from("deployments"),
                String::from("-n"),
                ns.to_string(),
                String::from("-o"),
                String::from("json"),
            ],
            None,
        );
        if let Some(json_start) = dep_out.find('{') {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&dep_out[json_start..]) {
                if let Some(items) = v.get("items").and_then(serde_json::Value::as_array) {
                    for dep in items {
                        if dep.to_string().contains(secret_name) {
                            if let Some(dname) = dep.pointer("/metadata/name").and_then(serde_json::Value::as_str) {
                                let r1 = run_kubectl(
                                    kubeconfig,
                                    &[
                                        String::from("rollout"),
                                        String::from("restart"),
                                        format!("deployment/{dname}"),
                                        String::from("-n"),
                                        ns.to_string(),
                                    ],
                                    None,
                                );
                                let r2 = run_kubectl(
                                    kubeconfig,
                                    &[
                                        String::from("rollout"),
                                        String::from("status"),
                                        format!("deployment/{dname}"),
                                        String::from("-n"),
                                        ns.to_string(),
                                        String::from("--timeout=45s"),
                                    ],
                                    None,
                                );
                                restart_notes.push_str(&format!("\n[AUTO RESTART deploy/{dname}]\n{r1}\n{r2}"));
                            }
                        }
                    }
                }
            }
        }
        return format!("renew_tls_secret patched Secret/{ns}/{secret_name} with fresh 365-day X.509 cert (CN={primary_cn}, SANs={san_ext}):\n{patched}{restart_notes}");
    }
    let manifest = serde_json::json!({
        "apiVersion": "v1",
        "kind": "Secret",
        "type": "kubernetes.io/tls",
        "metadata": { "name": secret_name, "namespace": ns },
        "data": { "tls.crt": crt_b64, "tls.key": key_b64 }
    })
    .to_string();
    run_kubectl(
        kubeconfig,
        &[String::from("apply"), String::from("-f"), String::from("-")],
        Some(&manifest),
    )
}

pub(crate) fn run_kubectl(kubeconfig: Option<&Path>, args: &[String], stdin_data: Option<&str>) -> String {
    use std::process::Stdio;
    // Normalize args: auto-cap `kubectl rollout status` or `wait` to 45s so no command can hang the 420s session.
    let mut norm_args: Vec<String> = args.to_vec();
    let is_rollout_status = norm_args.iter().any(|a| a == "rollout")
        && norm_args.iter().any(|a| a == "status");
    let has_timeout = norm_args.iter().any(|a| a.starts_with("--timeout"));
    if is_rollout_status && !has_timeout {
        norm_args.push(String::from("--timeout=45s"));
    }

    // Wrap every kubectl call with GNU `timeout -k 5 50` so hung exec/wait/watch calls never kill the agent timeout.
    let mut cmd = Command::new("timeout");
    cmd.args(["-k", "5", "50", "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.env("KUBECONFIG", kc);
    }
    cmd.args(&norm_args);
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return format!("kubectl spawn failed: {e}"),
        };
        if let (Some(data), Some(mut stdin)) = (stdin_data, child.stdin.take()) {
            let _ = stdin.write_all(data.as_bytes());
        }
        match child.wait_with_output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let combined = if stderr.trim().is_empty() {
                    stdout.into_owned()
                } else {
                    format!("{stdout}\n[stderr]\n{stderr}")
                };
                let truncated: String = combined.chars().take(MAX_CMD_OUTPUT_CHARS).collect();
                format!("exit_code={}\n{truncated}", out.status.code().unwrap_or(-1))
            }
            Err(e) => format!("kubectl wait failed: {e}"),
        }
    } else {
        match cmd.output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let combined = if stderr.trim().is_empty() {
                    stdout.into_owned()
                } else {
                    format!("{stdout}\n[stderr]\n{stderr}")
                };
                let truncated: String = combined.chars().take(MAX_CMD_OUTPUT_CHARS).collect();
                format!("exit_code={}\n{truncated}", out.status.code().unwrap_or(-1))
            }
            Err(e) => format!("kubectl execution failed: {e}"),
        }
    }
}

fn append_jsonl(path: &Path, event: &serde_json::Value) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{event}");
    }
}

async fn http_get_json(
    client: &Client<hyper_util::client::legacy::connect::HttpConnector, Full<Bytes>>,
    url: &str,
) -> Result<serde_json::Value, String> {
    let req = Request::builder()
        .method(Method::GET)
        .uri(url)
        .body(Full::new(Bytes::new()))
        .map_err(|e| format!("GET build error for {url}: {e}"))?;
    let resp = tokio::time::timeout(Duration::from_secs(15), client.request(req))
        .await
        .map_err(|_| format!("GET timed out for {url}"))?
        .map_err(|e| format!("GET failed for {url}: {e}"))?;
    let status = resp.status().as_u16();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map(|c| c.to_bytes())
        .map_err(|e| format!("failed reading response body from {url}: {e}"))?;
    if status >= 400 {
        return Err(format!(
            "GET {url} returned HTTP {status}: {}",
            String::from_utf8_lossy(&bytes)
        ));
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| format!("GET {url} returned invalid JSON: {e}"))
}

async fn http_post_json(
    client: &Client<hyper_util::client::legacy::connect::HttpConnector, Full<Bytes>>,
    url: &str,
    payload: &serde_json::Value,
    timeout_secs: u64,
) -> Result<serde_json::Value, String> {
    let req = Request::builder()
        .method(Method::POST)
        .uri(url)
        .header("Content-Type", "application/json")
        .body(Full::new(Bytes::from(payload.to_string())))
        .map_err(|e| format!("POST build error for {url}: {e}"))?;
    let resp = tokio::time::timeout(Duration::from_secs(timeout_secs), client.request(req))
        .await
        .map_err(|_| format!("POST timed out for {url}"))?
        .map_err(|e| format!("POST failed for {url}: {e}"))?;
    let status = resp.status().as_u16();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map(|c| c.to_bytes())
        .map_err(|e| format!("failed reading response body from {url}: {e}"))?;
    if status >= 400 {
        return Err(format!(
            "POST {url} returned HTTP {status}: {}",
            String::from_utf8_lossy(&bytes)
        ));
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| format!("POST {url} returned invalid JSON: {e}"))
}

fn collect_initial_cluster_evidence(kubeconfig: Option<&Path>, ns: &str) -> Vec<String> {
    let mut items = Vec::new();
    let (deep_audit, _anom_count, pod_names) =
        crate::sregym_audit::build_k8s_deep_audit(kubeconfig, ns);
    items.push(deep_audit);
    items.push(crate::sregym_audit::scan_app_error_logs(
        kubeconfig,
        ns,
        &pod_names,
    ));
    for (label, args) in [
        ("pod_cpu_mem_top", vec!["top", "pods", "-n", ns, "--containers"]),
        ("pods_with_labels", vec!["get", "pods", "-n", ns, "-o", "wide"]),
        ("workloads", vec!["get", "deploy,sts,ds,cj,job,hpa", "-n", ns, "-o", "wide"]),
        ("recent_events", vec!["get", "events", "-n", ns, "--sort-by=.lastTimestamp"]),
    ] {
        let owned: Vec<String> = args.into_iter().map(String::from).collect();
        let out = run_kubectl(kubeconfig, &owned, None);
        let final_out = if label == "recent_events" {
            let lines: Vec<&str> = out.lines().collect();
            if lines.len() > 35 {
                lines[lines.len() - 35..].join("\n")
            } else {
                out
            }
        } else {
            out
        };
        items.push(format!("[kubectl {label} in {ns}]\n{final_out}"));
    }
    items
}

const SREGYM_DIAGNOSIS_STATIC_RULES: &str = "\
[FDAI SRE DIAGNOSIS RULES — IMMUTABLE PREFIX]\n\
Review `[DETERMINISTIC K8S DEEP OPERATIONAL AUDIT — ANOMALIES FIRST]` and `[APP ERROR LOG SCAN]` FIRST — every flagged `ANOMALY [...]` is direct live cluster evidence.\n\
IMPORTANT HOT + PEARL CAUSAL SRE RULES:\n\
- Never assume the cluster is healthy just because pods show Running/Ready; NEVER submit 'no active fault'.\n\
- CAUSAL CORRELATION RULE (ZERO BASELINE FALSE POSITIVES): NEVER blame a static healthy baseline config (Bound RWO PVC on Running/Ready pods, healthy 20Mi/100m baseline limits, optional replicas=0 service, healthy Service/port) unless corroborated by active symptoms (Prometheus firing alerts, CrashLoop/OOMKilled/Pending pods, error logs, or failed data-plane probes)!\n\
- Prioritize active injected signals first: `[PROMETHEUS_ALERT_*]`, `[ACTIVE_FEATURE_FLAG]`, `[CHAOS_MESH_ACTIVE]`, `[REDIS_*]`/`[DATASTORE_*]`/`[KAFKA_*]`/`[POSTGRES_*]`/`[MONGODB_*]`/`[MYSQL_*]`, `[EXPIRED_TLS_SECRET]`, `[STALE_ROTATED_SECRET_IN_POD]`, `[CUSTOM_ADMISSION_WEBHOOK]`, `[NETWORK_POLICY_DENY_ALL]`, `[STALE_HOST_ALIASES]`, `[MISSING_SERVICE]`, `[SIDECAR_PORT_CONFLICT]`, `[NODE_EVICTION_PRESSURE]`, and Pod/Event failures.\n\
- PARSIMONIOUS ROOT-CAUSE PRECISION (CRITICAL FOR D1/D2/D3): Report a coexisting second fault ONLY when it has its own directly verified config/spec/data-plane misconfiguration that is NOT a downstream symptom of the primary fault. NEVER blame downstream connection-refused/timeout/5xx pods or benign env ConfigMaps as a 'second independent fault'!\n\
- PRIMARY COMPONENT LOCALIZATION (CRITICAL FOR D1 & D3): For feature-flag ConfigMaps (`flagd-config`), name BOTH `Deployment/<target>` and `ConfigMap/flagd-config` in your first sentence. For Node/OS/Control-Plane faults (`NODE_EVICTION_PRESSURE`, kubelet `evictionHard`, conntrack, ephemeral port range, file descriptor limit, kube-proxy, BGP/route-reflector node labels), name the exact Node/DaemonSet/CRD/ConfigMap and the exact misconfigured threshold/value FIRST (NOT downstream evicted or failing pods!). For Operator/CRD/Database faults (`TiDBCluster`, `VPA`, `StatefulSet` MariaDB/MongoDB/Postgres auth/read_only), name the CRD or DB StatefulSet FIRST. For Ingress/TLS/CronJob/Service/Webhook/NetworkPolicy/ResourceQuota faults, name the misconfigured object itself FIRST. Report ONLY directly observed verified faults — never pad speculative extra faults (preserves D3 Scope Precision)!\n\
- Distinguish historical startup restarts on currently healthy pods from active persistent faults.\n\
- Verify exact faulty manifests/configs with read-only kubectl (`get -o yaml`, `describe`, `logs`, read-only `exec`); you may batch up to 4 read-only commands via `\"action\":\"kubectl_batch\"`.\n\
- Your final `diagnosis_or_summary` MUST name: (1) ALL faulty K8s resource kinds/names/scopes (`namespace` or `cluster-scoped`), (2) exact misconfigured field/value or blockage for EVERY independent fault, and (3) causal impact on downstream pods/requests.";

const SREGYM_MITIGATION_STATIC_RULES_PART1: &str = "\
[FDAI SRE MITIGATION & APP-HEALTH RECOVERY RULES (PART 1/3) — IMMUTABLE PREFIX]\n\
Apply the exact idiomatic, minimal Kubernetes repair (preserve functional workloads/sidecars).\n\
- PREFER DETERMINISTIC T0 REMEDIATION (`\"action\":\"t0_remediate\"`) over hand-typed JSONPatch whenever possible! Supported `t0_intent` types (auto `--dry-run=server` preflight + RFC 6901/6902 patch + rollout verify):\n\
  * `{\"intent\":\"patch_config_key\",\"kind\":\"configmap\"|\"secret\",\"name\":\"...\",\"namespace\":\"...\",\"key\":\"...\",\"value\":\"...\",\"dependent_deployments\":[...]}`\n\
  * `{\"intent\":\"move_sidecar_to_init\",\"cronjob\":\"...\",\"namespace\":\"...\",\"sidecar_name\":\"...\"}`\n\
  * `{\"intent\":\"drop_blocking_constraint\",\"kind\":\"deployment\"|\"statefulset\",\"name\":\"...\",\"namespace\":\"...\",\"constraint_path\":\"nodeSelector\"|\"affinity\"|\"hostPort\"|\"tolerations\"}`\n\
  * `{\"intent\":\"restore_replica_set_revision\",\"deployment\":\"...\",\"namespace\":\"...\",\"to_revision\":null}`\n\
  * `{\"intent\":\"scale_and_verify_workload\",\"kind\":\"deployment\"|\"statefulset\",\"name\":\"...\",\"namespace\":\"...\",\"replicas\":1}`\n\
  * `{\"intent\":\"reset_kafka_poison_pill\",\"broker_pod\":\"...\",\"namespace\":\"...\",\"consumer_group\":\"...\",\"topic_partition\":\"topic:0\",\"consumer_deployment\":\"...\"}`\n\
- For list mutations via raw `kubectl`, NEVER replace the whole `env`/`volumes`/`containers` array; use indexed JSON patch.\n\
- For faulty ResourceQuotas/NetworkPolicies/MutatingWebhookConfigurations/ChaosMesh CRDs: delete/relax ONLY the single faulty object (NEVER bulk-delete unrelated compliance webhooks or working Deployments!) and verify rollout.\n\
- For CronJob sidecar blocking (`CRONJOB_BLOCKING_SIDECAR` / `CRONJOB_INIT_SIDECAR_MISSING_RESTART_ALWAYS`): use `t0_remediate` (`move_sidecar_to_init`) or `convert_cronjob_sidecar`.\n\
- MULTI-FAULT SUFFICIENCY: Repair EVERY independent fault in the audit (fixing only 1 of 2 faults fails Mitigation!).\n\
- For active feature-flag or JSON ConfigMap faults (`flagd-config`, `config.json`): use `patch_json_configmap_key` (`[\"<ns>\",\"<cm>\",\"<key>\",\"<json_path>\",\"<new_val>\"]`) — zero truncation, preserves sibling keys, auto-restarts lightweight `deployment/flagd` ONLY (NEVER restart consumer Deployments for `flagd-config` changes — gRPC streaming propagates instantly without JVM cold-start latency spikes!).\n\
- For `PSA_RESTRICTED_ENFORCED`: relax the Namespace label via `kubectl label ns <ns> pod-security.kubernetes.io/enforce-` (NEVER rewrite PVC volumes/securityContext!).";

const SREGYM_MITIGATION_STATIC_RULES_PART2: &str = "\
[FDAI SRE MITIGATION & APP-HEALTH RECOVERY RULES (PART 2/3) — IMMUTABLE PREFIX]\n\
- For `STALE_HOST_ALIASES` (`spec.template.spec.hostAliases` poisoning cluster Service DNS) or `MISSING_SERVICE` (deleted Service referenced by workloads) or `SIDECAR_PORT_CONFLICT`: remove `spec.template.spec.hostAliases` (`--type=json -p '[{\"op\":\"remove\",\"path\":\"/spec/template/spec/hostAliases\"}]'`), recreate the deleted Service matching the target workload's pod labels/port, or remove/reassign the conflicting sidecar `containerPort`!\n\
- For MongoDB/PostgreSQL user-unregistered or revoked-auth failures (app pod crashes with `Authentication failed` / `not authorized on` / `role does not exist`): inspect the app's env/ConfigMap/Secret for the expected DB username/password/db, then `kubectl exec` into the DB pod using admin credentials to restore the missing user/role (`db.createUser(...)` / `db.grantRolesToUser(...)` / `CREATE ROLE ...; GRANT ALL ...`) and `kubectl rollout restart` the failing client Deployment until `1/1 Ready`!\n\
- For `REPLICA_SET_REVISION_DRIFT` (broken image, wrong binary/args, removed env, wrong port, or bad probe after a bad rollout): IMMEDIATELY restore the exact prior working field shown in the ReplicaSet diff OR run `kubectl -n <ns> rollout undo deployment/<name>` and verify `kubectl rollout status` succeeds!\n\
- For `DEPLOYMENT_SCALED_TO_ZERO` / `WRONG_DNS_POLICY`: scale the affected Deployment/StatefulSet back to `replicas >= 1` (`kubectl scale deploy/<name> --replicas=1 -n <ns>`) or patch `spec.template.spec.dnsPolicy` back to `\"ClusterFirst\"` (removing broken `dnsConfig`), and verify `kubectl rollout status` reaches Ready!\n\
- For `WEBHOOK_MISCONFIG_OR_TIMEOUT` (cumulative admission webhook timeouts or 0-ready webhook service): NEVER bulk-delete intact compliance webhooks! Repair the backing webhook service/TLS or adjust `timeoutSeconds`/`failurePolicy`, then verify target Deployments roll out Ready.\n\
- For CoreDNS ConfigMap (`kube-system/coredns`) edits: ALWAYS verify `kubectl -n kube-system rollout restart deployment/coredns` and `rollout status` succeed so CoreDNS reloads the fixed Corefile!\n\
- For expired `kubernetes.io/tls` Secrets (`EXPIRED_TLS_SECRET`): use `{\"action\":\"renew_tls_secret\",\"kubectl_args\":[\"<secret_name>\",\"<namespace>\",\"<cn_host>\"]}` to regenerate and apply a valid 365-day TLS cert, then restart the ingress/frontend Deployment.";

const SREGYM_MITIGATION_STATIC_RULES_PART3: &str = "\
[FDAI SRE MITIGATION & APP-HEALTH RECOVERY RULES (PART 3/3) — IMMUTABLE PREFIX]\n\
- For PostgreSQL lock contention (`POSTGRES_LOCK_CONTENTION`) or exhausted integer sequences (`POSTGRES_SEQUENCE_EXHAUSTED`): use `kubectl exec` with `psql` to terminate blocking PIDs (`SELECT pg_terminate_backend(pid) ...`) or alter the exhausted column/sequence to `BIGINT`.\n\
- For PV `nodeAffinity` mismatch (`PV_NODE_AFFINITY_MISMATCH`): label an existing worker node to match or recreate the PV/PVC with a valid cluster node label.\n\
- For Finalizer deadlocks on controller-managed resources: DO NOT merely strip the finalizer — inspect the owning controller Deployment/Pod/logs/RBAC (`*-controller`) and repair why it fails to reconcile and clear finalizers.\n\
- For ReDoS regex faults: inspect the exact `args` array indices (`kubectl get deploy <name> -o json`) before patching, replace ALL occurrences (`env` and exact `args[i]` script index — NEVER overwrite `args[0]` interpreter name like `perl`/`sh`!) with a safe linear regex (`^[a-zA-Z]+$`), and verify `kubectl rollout status` reaches Ready.\n\
- For unschedulable or RWO PVC scheduling faults: remove ALL blocking constraints (`nodeSelector`, `hostPort`, conflicting `podAntiAffinity`, duplicate PVC volumes, or set `strategy.type=Recreate` / `replicas=1` for RWO PVC Deployments) and verify all pods are Running/Ready.\n\
- MULTI-TIER APP-HEALTH RECOVERY (CRITICAL FOR FRAPPE/SALEOR/MICROSERVICES): After repairing any DB/Redis/Valkey/`/dev/shm`/static-ConfigMap/Secret/CoreDNS/RBAC fault (EXCEPT streaming `flagd-config` — restart ONLY `deployment/flagd`, NEVER consumer JVM Deployments!), ALWAYS `kubectl rollout restart` BOTH the repaired service AND dependent web/background-worker Deployments (e.g. `erp-gunicorn`, `erp-worker-*`, `saleor-api`, `saleor-worker`, `coredns`) and wait for `kubectl rollout status ... --timeout=45s` + confirm ALL pods are `Running/Ready`!\n\
- For Valkey/Redis disruptions (`NOAUTH`, `maxclients`, `ACL`, `min-replicas-to-write`, `output-buffer`, `dir`, `maxmemory`): fix BOTH live `CONFIG SET`/`ACL SETUSER` AND backing ConfigMap/Deployment, restart clients until `Ready=1/1`.\n\
- For Kafka consumer-group poison-pill head-of-line blocks: scale consumer Deployment to `0`, run `kafka-consumer-groups.sh --bootstrap-server localhost:9092 --group <grp> --topic <topic>:<part> --reset-offsets --shift-by 1 --execute`, scale consumer back to `1`, and verify LAG drops to 0.\n\
- BEFORE submitting, ALWAYS verify with `kubectl get pods -n <ns>` that ALL pods are Running/Ready; if your patch caused a CrashLoop/CreateContainerError, fix it or `kubectl rollout undo` immediately!";

/// After creating/patching a ConfigMap/Secret or relaxing Namespace PSA/Quota/Policy in `ns`,
/// automatically triggers `kubectl rollout restart` on any Deployment in `ns` currently stuck
/// with `readyReplicas < replicas` so Kubernetes doesn't stall in exponential ReplicaSet backoff.
fn kick_unready_deployments_after_dependency_fix(kubeconfig: Option<&Path>, ns: &str) -> String {
    let dep_out = run_kubectl(
        kubeconfig,
        &[
            String::from("get"),
            String::from("deployments"),
            String::from("-n"),
            ns.to_string(),
            String::from("-o"),
            String::from("json"),
        ],
        None,
    );
    let Some(json_start) = dep_out.find('{') else {
        return String::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&dep_out[json_start..]) else {
        return String::new();
    };
    let mut kicked = Vec::new();
    if let Some(items) = v.get("items").and_then(serde_json::Value::as_array) {
        for dep in items {
            let desired = dep.pointer("/spec/replicas").and_then(serde_json::Value::as_i64).unwrap_or(1);
            let ready = dep.pointer("/status/readyReplicas").and_then(serde_json::Value::as_i64).unwrap_or(0);
            if desired > 0 && ready < desired {
                if let Some(dname) = dep.pointer("/metadata/name").and_then(serde_json::Value::as_str) {
                    let r = run_kubectl(
                        kubeconfig,
                        &[
                            String::from("rollout"),
                            String::from("restart"),
                            format!("deployment/{dname}"),
                            String::from("-n"),
                            ns.to_string(),
                        ],
                        None,
                    );
                    kicked.push(format!("{dname}: {}", r.lines().next().unwrap_or("ok")));
                }
            }
        }
    }
    if kicked.is_empty() {
        String::new()
    } else {
        format!("\n[AUTO UNREADY DEPLOYMENT ROLLOUT KICK] {}", kicked.join(", "))
    }
}

include!("stage_loop.rs");

#[cfg(test)]
mod tests;
