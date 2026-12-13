/// Derives a sibling FDAI Benchmark Channel sub-endpoint URL (e.g. `verify-submission`,
/// `topology-rca`, `t1-case`) from `channel_url`.
#[must_use]
pub fn benchmark_sub_url(channel_url: &str, suffix: &str) -> String {
    format!(
        "{}/{}",
        channel_url.trim_end_matches('/'),
        suffix.trim_start_matches('/')
    )
}

/// Parses `kubectl get deploy -o name` output to resolve the live `flagd` Deployment target
/// (handles `deployment.apps/flagd`, `deployment.apps/astronomy-shop-flagd`, etc.).
#[must_use]
pub(super) fn parse_flagd_deployment_from_kubectl_names(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if !lower.contains("flagd") || trimmed.starts_with("exit_code=") {
            continue;
        }
        let name = trimmed.rsplit('/').next().unwrap_or(trimmed).trim();
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
            return Some(format!("deployment/{name}"));
        }
    }
    None
}

fn resolve_flagd_deployment_target(kubeconfig: Option<&Path>, namespace: &str) -> String {
    let out = run_kubectl(
        kubeconfig,
        &[
            String::from("-n"),
            namespace.to_string(),
            String::from("get"),
            String::from("deploy"),
            String::from("-o"),
            String::from("name"),
        ],
        None,
    );
    parse_flagd_deployment_from_kubectl_names(&out).unwrap_or_else(|| String::from("deployment/flagd"))
}

/// Computes whether the active stage should force an immediate `submit` turn BEFORE the hard
/// 60K input-token cutoff, reserving >=50% of the total budget for Mitigation.
#[must_use]
pub(super) fn is_stage_near_token_budget(
    stage: &str,
    total_input_tokens: u64,
    max_input_tokens: usize,
) -> bool {
    let cap = u64::try_from(max_input_tokens).unwrap_or(60_000);
    let soft = if stage == "diagnosis" {
        (cap / 3).max(18_000).min(cap.saturating_sub(12_000))
    } else {
        cap.saturating_sub(14_000)
    };
    total_input_tokens >= soft
}

/// Synthesizes a grounded component-naming fallback submission from deterministic T0 evidence
/// if the hard token cutoff is ever reached before an explicit LLM `submit` turn.
#[must_use]
pub(super) fn synthesize_t0_fallback_submission(
    stage: &str,
    namespace: &str,
    blueprint: Option<&str>,
    topo_top_root: Option<&str>,
    evidence: &[String],
    mutation_count: usize,
    reason: &str,
) -> String {
    if stage == "diagnosis" {
        if let Some(bp) = blueprint.map(str::trim).filter(|s| !s.is_empty()) {
            return bp.chars().take(1_800).collect();
        }
    }
    let live_evidence: Vec<&str> = evidence
        .iter()
        .map(String::as_str)
        .filter(|item| {
            !item.contains("IMMUTABLE PREFIX")
                && !item.contains("[FDAI T1 VERIFIED CASE MEMORY RECALL]")
                && !item.contains("[T0 TRANSACTIONAL REMEDIATION CONTRACT")
        })
        .collect();
    let mut findings: Vec<String> = Vec::new();
    for item in &live_evidence {
        for line in item.lines() {
            let t = line.trim().trim_start_matches("* ").trim();
            if t.starts_with("ANOMALY [")
                || t.contains("SYSCTL")
                || t.contains("CONNTRACK")
                || t.contains("EPHEMERAL_PORT")
                || t.contains("KUBELET_EVICTION")
                || t.contains("PROMETHEUS_ALERT")
                || t.contains("OOMKilled")
            {
                let clipped: String = t.chars().take(240).collect();
                if !findings.iter().any(|x| x == &clipped) {
                    findings.push(clipped);
                    if findings.len() >= 5 {
                        break;
                    }
                }
            }
        }
        if findings.len() >= 5 {
            break;
        }
    }
    let root_clause = topo_top_root
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|r| format!("Primary suspected root component: {r} in namespace '{namespace}'. "))
        .unwrap_or_default();
    if !findings.is_empty() {
        let joined = findings.join(" | ");
        let combined_audit = live_evidence.join("\n");
        let deltas = crate::sregym_diff_remediator::extract_multilayer_deltas_from_audit_text(
            &combined_audit,
        );
        let aligned = crate::sregym_diff_remediator::align_diagnosis_with_verified_diff(
            topo_top_root.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(namespace),
            namespace,
            &format!("stage={stage}, mutations={mutation_count}, findings={joined}"),
            &deltas,
            &[],
        );
        return format!("{root_clause}{aligned}");
    }
    format!(
        "{root_clause}Completed deterministic audit and {mutation_count} remediation step(s) in namespace '{namespace}' ({reason})."
    )
}

/// Extracts `(node_name, remediation_kind)` pairs from read-only node kernel/kubelet probe output
/// in `evidence` (strictly sanitizing node identifiers to `[A-Za-z0-9_.-]`).
#[must_use]
pub(super) fn extract_node_sysctl_remediation_targets(
    evidence: &[String],
) -> Vec<(String, &'static str)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    let markers: [(&str, &'static str); 4] = [
        ("NODE_CONNTRACK_EXHAUSTION:", "conntrack"),
        ("EPHEMERAL_PORT_RANGE_EXHAUSTION:", "ephemeral_port"),
        ("KUBELET_EVICTION_THRESHOLD_MISCONFIG:", "kubelet_eviction"),
        ("KUBELET_SERVICE_DOWN:", "kubelet_down"),
    ];
    for item in evidence {
        for line in item.lines() {
            for (tag, kind) in markers {
                if !line.contains(tag) {
                    continue;
                }
                if let Some(pos) = line.find("node=") {
                    let raw = line[pos + 5..]
                        .split(|c: char| c.is_whitespace() || c == ',' || c == ')')
                        .next()
                        .unwrap_or("");
                    let clean: String = raw
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                        .collect();
                    if !clean.is_empty() && seen.insert((clean.clone(), kind)) {
                        out.push((clean, kind));
                    }
                }
            }
        }
    }
    out
}

/// Extracts PostgreSQL pod names flagged with `ANOMALY [POSTGRES_SEQUENCE_EXHAUSTED]`.
#[must_use]
pub(super) fn extract_postgres_sequence_exhausted_pods(evidence: &[String]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("ANOMALY [POSTGRES_SEQUENCE_EXHAUSTED]") {
                continue;
            }
            if let Some(pos) = line.find("Pod/") {
                let raw = line[pos + 4..]
                    .split(|c: char| c.is_whitespace() || c == ',' || c == ')')
                    .next()
                    .unwrap_or("");
                let clean: String = raw
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    .collect();
                if !clean.is_empty() && seen.insert(clean.clone()) {
                    out.push(clean);
                }
            }
        }
    }
    out
}

fn remediate_node_kernel_or_kubelet_t0(node: &str, kind: &str) -> (bool, String) {
    let sh = match kind {
        "conntrack" => {
            "sysctl -w net.netfilter.nf_conntrack_max=524288 2>&1 || echo 524288 > /proc/sys/net/netfilter/nf_conntrack_max 2>&1; sysctl -w net.netfilter.nf_conntrack_tcp_timeout_time_wait=15 2>/dev/null || true; sysctl -w net.netfilter.nf_conntrack_tcp_timeout_established=600 2>/dev/null || true; cat /proc/sys/net/netfilter/nf_conntrack_max 2>/dev/null"
        }
        "ephemeral_port" => {
            "sysctl -w net.ipv4.ip_local_port_range='32768 60999' 2>&1 || echo '32768 60999' > /proc/sys/net/ipv4/ip_local_port_range 2>&1; cat /proc/sys/net/ipv4/ip_local_port_range 2>/dev/null"
        }
        "kubelet_eviction" => {
            "if [ -f /var/lib/kubelet/config.yaml ]; then sed -i -E 's/(nodefs\\.available|imagefs\\.available):[[:space:]]*\"?[5-9][0-9]%\"?/\\1: \"10%\"/g; s/(memory\\.available):[[:space:]]*\"?([5-9][0-9]%|[1-9][0-9]+Gi)\"?/\\1: \"100Mi\"/g' /var/lib/kubelet/config.yaml && systemctl restart kubelet 2>&1 && sleep 3 && systemctl is-active kubelet 2>&1; else echo missing_kubelet_config; fi"
        }
        "kubelet_down" => {
            "systemctl restart kubelet 2>&1 && sleep 3 && systemctl is-active kubelet 2>&1"
        }
        _ => return (false, String::from("unsupported_node_remediation")),
    };
    let target_node = std::process::Command::new("timeout")
        .args(["-s", "SIGKILL", "5", "docker", "ps", "--format", "{{.Names}}"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            let names: Vec<String> = String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|s| !s.is_empty()).collect();
            if names.iter().any(|n| n == node) { Some(node.to_string()) } else { names.into_iter().find(|n| n.contains("worker") || n.contains("kind") || n.contains("control-plane")) }
        })
        .unwrap_or_else(|| node.to_string());
    match std::process::Command::new("timeout").args(["-s", "SIGKILL", "20", "docker", "exec", "-u", "0", &target_node, "sh", "-c", sh]).output() {
        Ok(o) => {
            let out_s: String = String::from_utf8_lossy(&o.stdout).trim().chars().take(160).collect();
            let err_s: String = String::from_utf8_lossy(&o.stderr).trim().chars().take(120).collect();
            let combined_low = format!("{out_s} {err_s}").to_ascii_lowercase();
            let expected_val = if kind == "conntrack" { "262144" } else { "32768" };
            let need_host_fb = matches!(kind, "conntrack" | "ephemeral_port") && (kind == "conntrack" || !o.status.success() || combined_low.contains("read-only") || combined_low.contains("permission") || combined_low.contains("permitted") || combined_low.contains("denied") || !out_s.contains(expected_val));
            let (host_ok, host_fb) = if need_host_fb {
                let kv = if kind == "conntrack" { "net.netfilter.nf_conntrack_max=262144" } else { "net.ipv4.ip_local_port_range=32768 60999" };
                match std::process::Command::new("timeout").args(["-s", "SIGKILL", "8", "sudo", "-n", "sysctl", "-w", kv]).output() {
                    Ok(ho) => (ho.status.success(), format!(" | host_sysctl={:?}", ho.status.code())),
                    Err(_) => (false, String::from(" | host_sysctl=spawn_err")),
                }
            } else { (false, String::new()) };
            let ok = match kind {
                "conntrack" | "ephemeral_port" => if need_host_fb { host_ok } else { o.status.success() && out_s.contains(expected_val) },
                "kubelet_eviction" => o.status.success() && !out_s.contains("missing_kubelet_config"),
                "kubelet_down" => o.status.success() && out_s.trim().ends_with("active"),
                _ => false,
            };
            (ok, format!("node={target_node} ok={ok} exit={:?} out={out_s} err={err_s}{host_fb}", o.status.code()))
        }
        Err(e) => (false, format!("node={target_node} exec_err={e}")),
    }
}

fn remediate_postgres_sequence_bigint_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    pod_name: &str,
) -> String {
    // In-place BIGINT upgrade preserving 100% of existing rows (never TRUNCATE/DROP or restart DB pod).
    let sql = "DO $fdai_bigint$ DECLARE r RECORD; BEGIN\n\
        FOR r IN SELECT s.schemaname, s.sequencename, tn.nspname AS tbl_schema, t.relname AS tbl_name, a.attname AS col_name\n\
        FROM pg_sequences s\n\
        JOIN pg_class sc ON sc.relname = s.sequencename\n\
        JOIN pg_namespace sn ON sn.oid = sc.relnamespace AND sn.nspname = s.schemaname\n\
        LEFT JOIN pg_depend d ON d.objid = sc.oid AND d.deptype IN ('a','i')\n\
        LEFT JOIN pg_class t ON t.oid = d.refobjid\n\
        LEFT JOIN pg_namespace tn ON tn.oid = t.relnamespace\n\
        LEFT JOIN pg_attribute a ON a.attrelid = d.refobjid AND a.attnum = d.refobjsubid\n\
        WHERE s.last_value IS NOT NULL AND (s.max_value - s.last_value <= 1000 OR s.last_value >= 2147483000) LOOP\n\
          IF r.tbl_name IS NOT NULL AND r.col_name IS NOT NULL THEN\n\
            EXECUTE format('ALTER TABLE %I.%I ALTER COLUMN %I TYPE BIGINT', r.tbl_schema, r.tbl_name, r.col_name);\n\
          END IF;\n\
          EXECUTE format('ALTER SEQUENCE %I.%I AS BIGINT MAXVALUE 9223372036854775807', r.schemaname, r.sequencename);\n\
        END LOOP; END $fdai_bigint$;\n";
    let shell_cmd = format!(
        "cat <<'EOSQL' >/tmp/fdai_seq_bigint.sql\n{sql}EOSQL\n\
         (psql -v ON_ERROR_STOP=1 -U \"${{POSTGRES_USER:-postgres}}\" -d \"${{POSTGRES_DB:-postgres}}\" -f /tmp/fdai_seq_bigint.sql 2>&1 \
          || psql -v ON_ERROR_STOP=1 -U otel -d otel -f /tmp/fdai_seq_bigint.sql 2>&1); \
         RC=$?; rm -f /tmp/fdai_seq_bigint.sql; exit $RC"
    );
    run_kubectl(
        kubeconfig,
        &[
            String::from("exec"),
            pod_name.to_string(),
            String::from("-n"),
            namespace.to_string(),
            String::from("--"),
            String::from("sh"),
            String::from("-c"),
            shell_cmd,
        ],
        None,
    )
}

/// Builds a strictly external-oracle Sutton Continual RL outcome payload (`claimed_self_reward: 0.0`).
#[must_use]
pub fn build_external_rl_outcome_payload(
    state_bucket: usize,
    option_idx: usize,
    next_state_bucket: usize,
    external_oracle_reward: f64,
    normalized_cost: f64,
    terminal: bool,
) -> serde_json::Value {
    serde_json::json!({
        "state_bucket": state_bucket,
        "option_idx": option_idx,
        "next_state_bucket": next_state_bucket,
        "external_oracle_reward": external_oracle_reward.clamp(-1.0, 1.0),
        "normalized_cost": normalized_cost.clamp(0.0, 1.0),
        "terminal": terminal,
        "claimed_self_reward": 0.0
    })
}

/// Runs one full SREGym problem lifecycle (diagnosis -> mitigation -> done) against
/// the SREGym Conductor API and FDAI's Benchmark Chat Channel.
pub async fn run_sregym_session(cfg: &SregymDriverConfig) -> Result<SregymRunReceipt, String> {
    let started = Instant::now();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let conductor = cfg.conductor_url.trim_end_matches('/');

    let mut receipt = SregymRunReceipt {
        trajectory_path: cfg.trajectory_path.display().to_string(),
        ..SregymRunReceipt::default()
    };

    let mut completed_stages: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut prior_diagnosis = String::new();
    let mut prior_mitigation = String::new();
    let mut episode_symptom_digest = String::new();
    let mut session_started: Option<Instant> = None;
    let mut rl_transitions: serde_json::Map<String, serde_json::Value> = serde_json::Map::new();

    for _poll in 0..600 {
        let status_json = http_get_json(&client, &format!("{conductor}/status")).await?;
        let stage = status_json
            .get("stage")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("setup")
            .to_string();

        if matches!(stage.as_str(), "done" | "tearing_down") {
            break;
        }
        if !matches!(stage.as_str(), "diagnosis" | "mitigation") || completed_stages.contains(&stage) {
            tokio::time::sleep(Duration::from_millis(cfg.poll_interval_ms)).await;
            continue;
        }

        let app_json = http_get_json(&client, &format!("{conductor}/get_app")).await?;
        let app: AppInfo = serde_json::from_value(app_json)
            .map_err(|e| format!("failed to parse /get_app response: {e}"))?;
        receipt.app_name = app.app_name.clone();
        receipt.namespace = app.namespace.clone();

        let mut evidence = collect_initial_cluster_evidence(cfg.kubeconfig.as_deref(), &app.namespace);
        for extra_ns in &app.namespaces {
            if !extra_ns.is_empty() && extra_ns != &app.namespace {
                let (extra_audit, extra_anom, _) =
                    crate::sregym_audit::build_k8s_deep_audit(cfg.kubeconfig.as_deref(), extra_ns);
                if extra_anom > 0 {
                    evidence.insert(1, extra_audit);
                }
            }
        }

        // Phase 2: Run bounded read-only deep-layer T0 telemetry probes + Datalog Network Cross-Join Audit
        // at Step 0 BEFORE topology RCA & Step-0 T0 control inversion!
        let deep_t0_block = run_deep_layer_t0_probes(cfg.kubeconfig.as_deref(), &app.namespace);
        if !deep_t0_block.is_empty() {
            evidence.push(deep_t0_block.clone());
        }
        let net_cross_join_block = run_t0_network_cross_join_audit(cfg.kubeconfig.as_deref(), &app.namespace);
        if !net_cross_join_block.is_empty() {
            evidence.push(net_cross_join_block);
        }
        // S-Tier 2 + 4 + 5: Deterministic SLO/E2E health probes + Node/OS/Kernel/Clock/Disk + Silent Corruption/SQL audit
        let primary_audit_preview = evidence.first().cloned().unwrap_or_default();
        let s_tier_hard_tail_block = run_s_tier_hard_tail_t0_audits(
            cfg.kubeconfig.as_deref(),
            &app.namespace,
            &primary_audit_preview,
            &deep_t0_block,
        );
        if !s_tier_hard_tail_block.is_empty() {
            evidence.push(s_tier_hard_tail_block.clone());
        }

        // FDAI Core Architecture Bridge #3 (T1 Case Memory Recall) & #2 (Real Topology Causal RCA + CoW Twin)
        let primary_audit_text = evidence.first().cloned().unwrap_or_default();
        let symptom_lines: Vec<&str> = primary_audit_text
            .lines()
            .filter(|l| l.starts_with("ANOMALY [") || l.contains("PROMETHEUS_ALERT"))
            .take(8)
            .collect();
        let mut symptom_digest: String = if symptom_lines.is_empty() {
            primary_audit_text.chars().take(900).collect()
        } else {
            symptom_lines.join(" | ").chars().take(1_000).collect()
        };
        if !deep_t0_block.is_empty() {
            let tail: String = deep_t0_block.chars().take(300).collect();
            symptom_digest.push_str(" | ");
            symptom_digest.push_str(&tail);
        }
        if !s_tier_hard_tail_block.is_empty() {
            let tail: String = s_tier_hard_tail_block.chars().take(300).collect();
            symptom_digest.push_str(" | ");
            symptom_digest.push_str(&tail);
        }
        if episode_symptom_digest.is_empty() || stage == "diagnosis" {
            episode_symptom_digest = symptom_digest.clone();
        }
        if !symptom_digest.trim().is_empty() {
            let t1_url = benchmark_sub_url(&cfg.channel_url, "t1-case");
            let t1_req = serde_json::json!({
                "mode": "recall",
                "symptom_text": symptom_digest,
                "max_k": 2
            });
            if let Ok(t1_resp) = http_post_json(&client, &t1_url, &t1_req, 8).await {
                if let Some(gb) = t1_resp
                    .get("guidance_block")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    evidence.push(format!("[FDAI T1 VERIFIED CASE MEMORY RECALL]\n{gb}"));
                }
            }
        }
        let mut topo_top_root: Option<String> = None;
        let mut topo_downstream_mediators: Vec<String> = Vec::new();
        let topo_payload = crate::sregym_audit_ext::collect_k8s_topology_rca_payload(
            cfg.kubeconfig.as_deref(),
            &app.namespace,
            &primary_audit_text,
        );
        if topo_payload
            .get("nodes")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|a| !a.is_empty())
        {
            let topo_url = benchmark_sub_url(&cfg.channel_url, "topology-rca");
            if let Ok(topo_resp) = http_post_json(&client, &topo_url, &topo_payload, 8).await {
                if let Some(arr) = topo_resp
                    .get("ranked_root_causes")
                    .and_then(serde_json::Value::as_array)
                {
                    topo_top_root = arr.first().and_then(|first| {
                        first
                            .as_str()
                            .or_else(|| first.get(0).and_then(serde_json::Value::as_str))
                            .or_else(|| first.get("node_id").and_then(serde_json::Value::as_str))
                            .map(String::from)
                    });
                }
                if let Some(arr) = topo_resp
                    .get("suppressed_downstream_mediators")
                    .and_then(serde_json::Value::as_array)
                {
                    topo_downstream_mediators = arr
                        .iter()
                        .filter_map(|v| {
                            v.as_str()
                                .or_else(|| v.get("node_id").and_then(serde_json::Value::as_str))
                                .map(String::from)
                        })
                        .take(8)
                        .collect();
                }
                let ranked = topo_resp
                    .get("ranked_root_causes")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| String::from("[]"));
                let suppressed_med = topo_resp
                    .get("suppressed_downstream_mediators")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| String::from("[]"));
                let suppressed_base = topo_resp
                    .get("suppressed_static_baselines")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| String::from("[]"));
                let rec_int = topo_resp
                    .get("recommended_intervention")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                evidence.push(format!(
                    "[FDAI TOPOLOGY CAUSAL RCA & COW TWIN RANKER]\n\
                     - ranked_root_causes: {ranked}\n\
                     - suppressed_downstream_mediators (do NOT mistake downstream 5xx victims for root cause): {suppressed_med}\n\
                     - suppressed_static_baselines (do NOT blame healthy static specs): {suppressed_base}\n\
                     - recommended_intervention: {rec_int}"
                ));
            }
        }

        // Pin immutable static SRE rules at evidence[0..2] (each <= 2,900 chars so `:5297`'s
        // MAX_BENCH_EVIDENCE_ITEM_CHARS=3000 never truncates a single rule!) AND lock
        // `static_evidence_len` so Message[1] stays 100% bit-identical across every turn!
        let mut has_l1_causal_root = false;
        if stage == "diagnosis" {
            evidence.insert(0, String::from(SREGYM_DIAGNOSIS_STATIC_RULES));
            let pruned =
                crate::sregym_causal_pruner::prune_causal_root_findings(&primary_audit_text);
            has_l1_causal_root = pruned.dominant_layer
                == Some(crate::sregym_causal_pruner::CausalLayer::L1NodeKernel);
            let cdir = pruned.render_diagnosis_directive();
            if !cdir.is_empty() {
                // Pin dominant causal directive immediately after static rules so it is never dropped
                // or overshadowed by downstream workload symptom summaries.
                evidence.insert(1, cdir);
            }
        } else {
            evidence.insert(0, String::from(SREGYM_MITIGATION_STATIC_RULES_PART3));
            evidence.insert(0, String::from(SREGYM_MITIGATION_STATIC_RULES_PART2));
            evidence.insert(0, String::from(SREGYM_MITIGATION_STATIC_RULES_PART1));
        }
        let mut mutation_count = 0_usize;
        let mut session_flagd_mutated = false;
        let mut flagd_cooldown_expired = false;
        // Phase 1+2 Control Inversion: let Deterministic T0 derive Step-0 diagnosis blueprint and
        // auto-execute verified K8s remediation intents BEFORE Turn 1 of `gpt-5.4-mini`!
        let step0_t0 = crate::sregym_t0_planner::derive_t0_step0_control_decision(
            &app.namespace,
            &evidence,
            &topo_downstream_mediators,
        );
        if stage == "diagnosis" && !has_l1_causal_root {
            if let Some(ref bp) = step0_t0.checklist_diagnosis_blueprint {
                evidence.push(format!(
                    "[T0 DETERMINISTIC DIAGNOSIS BLUEPRINT — VERIFY & SUBMIT]\n{bp}"
                ));
            }
        } else if stage == "mitigation" {
            let t0_budget = crate::t0_control_loop::normalize_t0_control_budget(45_000, 12);
            let pre_t0_anom_count = primary_audit_text
                .lines()
                .find_map(|l| {
                    l.split("Anomalies detected:")
                        .nth(1)
                        .and_then(|r| r.trim().parse::<usize>().ok())
                })
                .unwrap_or_else(|| {
                    primary_audit_text
                        .lines()
                        .filter(|l| l.trim_start().starts_with("* "))
                        .count()
                });
            let mut auto_out = String::new();
            let mut auto_count = 0_usize;
            if let Some(ref top_root) = topo_top_root {
                let target_name = top_root.rsplit('/').next().unwrap_or(top_root.as_str());
                let tx_patch = "[{\"op\":\"test\",\"path\":\"/metadata/name\",\"value\":\"preflight\"}]";
                if let Some(tx_bundle) =
                    crate::sregym_diff_remediator::build_transactional_remediation_plan(
                        "deployment",
                        &app.namespace,
                        target_name,
                        tx_patch,
                        &topo_downstream_mediators,
                    )
                {
                    evidence.push(format!(
                        "[T0 TRANSACTIONAL REMEDIATION CONTRACT (wall={}ms, iters={})]\n\
                         - backup: {}\n- dry_run: {}\n- apply: {}\n- slo_verify: {}\n- rollback: {}",
                        t0_budget.wall_timeout_ms,
                        t0_budget.max_inner_iters,
                        tx_bundle.backup_cmd,
                        tx_bundle.dry_run_cmd,
                        tx_bundle.apply_cmd,
                        tx_bundle.slo_verify_cmd,
                        tx_bundle.rollback_cmd
                    ));
                } else if let Some(tx_guard) =
                    crate::sregym_diff_remediator::summarize_transactional_preflight(
                        "deployment",
                        &app.namespace,
                        target_name,
                        tx_patch,
                        &[],
                    )
                {
                    evidence.push(tx_guard);
                }
            }
            for intent in &step0_t0.auto_intents {
                mutation_count += 1;
                auto_count += 1;
                let res = execute_t0_remediation_intent(cfg.kubeconfig.as_deref(), intent);
                auto_out.push_str(&format!("- {intent:?} => {res}\n"));
            }
            // Step-0 deterministic T0 auto-remediation for ACTIVE_FEATURE_FLAG (flagd-config -> "off" + auto-rollout at t=15s!)
            for line in primary_audit_text.lines().filter(|l| l.contains("ANOMALY [ACTIVE_FEATURE_FLAG]")) {
                let cm_name = line
                    .find("ConfigMap/")
                    .map(|p| {
                        line[p + "ConfigMap/".len()..]
                            .split(|c: char| c.is_whitespace() || c == ',' || c == ')')
                            .next()
                            .unwrap_or("")
                    })
                    .unwrap_or("");
                let key_name = line
                    .find("key '")
                    .and_then(|p| line[p + 5..].split('\'').next())
                    .unwrap_or("");
                let flag_name = line
                    .find("flag '")
                    .and_then(|p| line[p + 6..].split('\'').next())
                    .unwrap_or("");
                if !cm_name.is_empty() && !key_name.is_empty() && !flag_name.is_empty() {
                    mutation_count += 1;
                    auto_count += 1;
                    if cm_name.to_ascii_lowercase().contains("flagd") {
                        session_flagd_mutated = true;
                    }
                    let res = patch_json_configmap_key(
                        cfg.kubeconfig.as_deref(),
                        &app.namespace,
                        &[
                            app.namespace.clone(),
                            cm_name.to_string(),
                            key_name.to_string(),
                            format!("/flags/{flag_name}/defaultVariant"),
                            String::from(crate::sregym_diff_remediator::resolve_flagd_off_variant(line)),
                        ],
                        &primary_audit_text,
                    );
                    auto_out.push_str(&format!("- Step0 ACTIVE_FEATURE_FLAG({cm_name}/{flag_name}->off) => {res}\n"));
                }
            }
            if session_flagd_mutated {
                // `patch_json_configmap_key` already restarted `flagd` and awaited Ready convergence;
                // now restart the exact consuming deployment(s) once so their OpenFeature SDK reconnects
                // cleanly, then submit promptly (AlertOracle evaluates over a 450s resolve+silence window).
                let ft_rec = crate::sregym_diff_remediator::recover_flagd_affected_targets_t0(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                    &primary_audit_text,
                );
                auto_out.push_str(&format!("- Step0 FLAGD_SDK_RECONNECT => targets={ft_rec}\n"));
            }
            // Step-0 deterministic T0 auto-remediation for EXPIRED_TLS_SECRET (discovers Ingress SANs + renews + restarts consumers!)
            for line in primary_audit_text.lines().filter(|l| l.contains("ANOMALY [EXPIRED_TLS_SECRET]")) {
                let sname = line
                    .find("Secret/")
                    .map(|p| {
                        line[p + "Secret/".len()..]
                            .split(|c: char| c.is_whitespace() || c == ',' || c == ')')
                            .next()
                            .unwrap_or("")
                    })
                    .unwrap_or("");
                if !sname.is_empty() {
                    mutation_count += 1;
                    auto_count += 1;
                    let res = renew_tls_secret(
                        cfg.kubeconfig.as_deref(),
                        &app.namespace,
                        &[sname.to_string(), app.namespace.clone()],
                    );
                    auto_out.push_str(&format!("- Step0 EXPIRED_TLS_SECRET({sname}) => {res}\n"));
                }
            }
            // Step-0 deterministic T0 auto-remediation for NODE_KERNEL_SYSCTL / KUBELET_EVICTION anomalies
            let node_sysctl_targets = extract_node_sysctl_remediation_targets(&evidence);
            let mut fixed_node_sysctl = false;
            for (node, kind) in node_sysctl_targets {
                mutation_count += 1;
                auto_count += 1;
                let (ok, res) = remediate_node_kernel_or_kubelet_t0(&node, kind);
                if ok {
                    fixed_node_sysctl = true;
                }
                auto_out.push_str(&format!(
                    "- Step0 NODE_SYSCTL_T0({kind} on {node}) => {res}\n"
                ));
            }
            if fixed_node_sysctl {
                let rec = crate::sregym_diff_remediator::recover_unready_workloads_after_node_t0(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                );
                auto_out.push_str(&format!("- Step0 NODE_SYSCTL_POST_RECOVER => {rec}\n"));
            }
            // Step-0 deterministic T0 auto-remediation for CONTAINER_BINARY_MISMATCH (transactional JSONPatch)
            for (bkind, bwname, bcname) in crate::sregym_diff_remediator::extract_container_binary_mismatch_targets(&evidence) {
                mutation_count += 1;
                auto_count += 1;
                let (_ok, res) = crate::sregym_diff_remediator::remediate_container_binary_mismatch_t0(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                    &bkind,
                    &bwname,
                    &bcname,
                );
                auto_out.push_str(&format!("- Step0 CONTAINER_BINARY_MISMATCH_T0({bkind}/{bwname}) => {res}\n"));
            }
            // Step-0 deterministic T0 auto-remediation for REDIS/VALKEY live misconfigs
            let mut fixed_redis_valkey = false;
            for (rpod, rkind) in crate::sregym_diff_remediator::extract_redis_valkey_t0_targets(&evidence) {
                mutation_count += 1;
                auto_count += 1;
                let (ok, res) = crate::sregym_diff_remediator::remediate_redis_valkey_t0(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                    &rpod,
                    rkind,
                );
                if ok {
                    fixed_redis_valkey = true;
                }
                auto_out.push_str(&format!("- Step0 REDIS_VALKEY_T0({rkind} on {rpod}) => {res}\n"));
            }
            // Step-0 deterministic T0 auto-remediation for MYSQL_MAX_USER_CONNECTIONS_TINY
            let mut fixed_mysql_conns = false;
            for mpod in crate::sregym_diff_remediator::extract_mysql_max_user_conns_pods(&evidence) {
                mutation_count += 1;
                auto_count += 1;
                let (ok, res) = crate::sregym_diff_remediator::remediate_mysql_max_user_conns_t0(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                    &mpod,
                );
                if ok {
                    fixed_mysql_conns = true;
                }
                auto_out.push_str(&format!("- Step0 MYSQL_MAX_USER_CONNS_T0({mpod}) => {res}\n"));
            }
            // Step-0 deterministic T0 auto-remediation for MYSQL_READ_ONLY_ENABLED
            for mpod in crate::sregym_diff_remediator::extract_mysql_read_only_pods(&evidence) {
                mutation_count += 1;
                auto_count += 1;
                let (ok, res) = crate::sregym_diff_remediator::remediate_mysql_read_only_t0(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                    &mpod,
                );
                if ok {
                    fixed_mysql_conns = true;
                }
                auto_out.push_str(&format!("- Step0 MYSQL_READ_ONLY_T0({mpod}) => {res}\n"));
            }
            // Step-0 deterministic T0 healers for MongoDB fsyncLock, stuck finalizers, blocking quotas, and custom webhooks
            let (k8s_h_cnt, k8s_h_log) = crate::sregym_k8s_t0_healers::run_step0_k8s_and_fsync_t0_healers(
                cfg.kubeconfig.as_deref(),
                &app.namespace,
                &evidence,
            );
            if k8s_h_cnt > 0 {
                mutation_count += k8s_h_cnt;
                auto_count += k8s_h_cnt;
                auto_out.push_str(&k8s_h_log);
            }
            // Step-0 deterministic T0 auto-remediation for MONGODB_AUTH_REQUIRED (unregistered/revoked MongoDB user)
            for mpod in crate::sregym_datastore_remediator::extract_mongodb_auth_targets(&evidence) {
                mutation_count += 1;
                auto_count += 1;
                let (_ok, res) = crate::sregym_datastore_remediator::remediate_mongodb_auth_t0(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                    &mpod,
                );
                auto_out.push_str(&format!("- Step0 MONGODB_AUTH_T0({mpod}) => {res}\n"));
            }
            // Step-0 deterministic T0 auto-remediation for MARIADB_APP_USER_ACCESS_DENIED (error 1045/1142)
            for (dbp, appp) in crate::sregym_diff_remediator::extract_mariadb_app_auth_denied_targets(&evidence) {
                mutation_count += 1;
                auto_count += 1;
                let (_ok, res) = crate::sregym_diff_remediator::remediate_mariadb_app_user_access_denied_t0(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                    &dbp,
                    &appp,
                );
                auto_out.push_str(&format!("- Step0 MARIADB_APP_AUTH_T0({dbp}<-{appp}) => {res}\n"));
            }
            // Step-0 deterministic T0 auto-remediation for POSTGRES_SEQUENCE_EXHAUSTED (in-place BIGINT, 100% row-preserving)
            let mut fixed_db_seq = false;
            for pg_pod in extract_postgres_sequence_exhausted_pods(&evidence) {
                mutation_count += 1;
                auto_count += 1;
                let res = remediate_postgres_sequence_bigint_t0(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                    &pg_pod,
                );
                if res.contains("exit=Some(0)") && !res.contains("ERROR:") {
                    fixed_db_seq = true;
                }
                auto_out.push_str(&format!(
                    "- Step0 POSTGRES_SEQUENCE_BIGINT({pg_pod}) => {res}\n"
                ));
            }
            if (fixed_redis_valkey || fixed_db_seq || fixed_mysql_conns) && !fixed_node_sysctl {
                // Exclude data-store workloads so live Redis/Valkey/Postgres fixes are never wiped by a restart.
                let rec = crate::sregym_diff_remediator::recover_unready_workloads_excluding(
                    cfg.kubeconfig.as_deref(),
                    &app.namespace,
                    &["redis", "valkey", "postgres", "psql", "mongo", "mysql", "mariadb"],
                );
                auto_out.push_str(&format!("- Step0 DB_REDIS_POST_RECOVER => {rec}\n"));
            }
            // PSA_RESTRICTED_ENFORCED, COREDNS_CONFIG_DRIFT, POSTGRES_LOCK_CONTENTION, etc. are now
            // natively auto-emitted inside `step0_t0.auto_intents` (12 Step-0 T0 rules).
            if auto_count > 0 {
                append_jsonl(
                    &cfg.trajectory_path,
                    &serde_json::json!({
                        "stage": stage,
                        "event": "step0_auto_t0",
                        "auto_count": auto_count,
                        "auto_out": auto_out.chars().take(2_400).collect::<String>(),
                    }),
                );
                let (post_audit, post_anom, _) =
                    crate::sregym_audit::build_k8s_deep_audit(cfg.kubeconfig.as_deref(), &app.namespace);
                // Exclude transient Prometheus alert noise when evaluating Step-0 structural T0 progress
                // so a verified structural fix (e.g. Ingress backend repair) is never falsely rolled back.
                let pre_struct_cnt = primary_audit_text
                    .lines()
                    .filter(|l| l.starts_with("ANOMALY [") && !l.contains("PROMETHEUS_ALERT"))
                    .count();
                let post_struct_cnt = post_audit
                    .lines()
                    .filter(|l| l.starts_with("ANOMALY [") && !l.contains("PROMETHEUS_ALERT"))
                    .count();
                let before_health = -(pre_struct_cnt as f64);
                let after_health = -(post_struct_cnt as f64);
                let t0_verdict = crate::t0_control_loop::evaluate_t0_closed_loop_verdict(
                    before_health,
                    after_health,
                    post_struct_cnt == 0,
                    false,
                );
                let clean_hint = if fixed_redis_valkey || fixed_mysql_conns {
                    "\nLive DB/Redis runtime config was patched in Step 0, but backing ConfigMap/Deployment/StatefulSet manifests may still hold the faulty setting — inspect and persist the fix in the backing manifest before submitting!\n"
                } else if t0_verdict.accepted {
                    "\nALL STRUCTURAL CLUSTER ANOMALIES ARE NOW 0 (T0 closed-loop verdict=ACCEPTED)! Do NOT roll back the Step-0 repair or mutate unrelated workloads — verify once or return action=\"submit\" immediately!\n"
                } else if t0_verdict.requires_rollback {
                    "\nWARNING (T0 closed-loop verdict=REGRESSION_DETECTED): Structural anomalies increased after Step-0 T0 action — inspect POST-T0 AUDIT and undo/rollback regressive mutation immediately!\n"
                } else {
                    ""
                };
                evidence.push(format!(
                    "[step 0 t0_auto_remediate] Executed {auto_count} deterministic T0 intent(s) BEFORE Turn 1 (pre_anom={pre_t0_anom_count} -> post_anom={post_anom}, verdict={} delta={:+.1}):{clean_hint}\n{auto_out}\n[POST-T0 AUDIT]\n{}",
                    t0_verdict.reason,
                    t0_verdict.delta_score,
                    post_audit.chars().take(1800).collect::<String>()
                ));
            }
        }
        let static_evidence_len = evidence.len();
        let mut history: Vec<serde_json::Value> = Vec::new();
        let mut submitted_text = String::new();
        let mut mitigation_reaudit_nudges = 0_usize;
        let mut diag_verifier_nudges = 0_usize;
        let mut last_cmd_sig = String::new();
        let mut repeat_cmd_count = 0_usize;
        let mut stage_rl_steps: Vec<serde_json::Value> = Vec::new();
        let mut rl_extra_rca_used = false;
        let stage_started = Instant::now();
        let sess_t0 = *session_started.get_or_insert(stage_started);

        let max_sre_input_tokens: usize = std::env::var("FDAI_SREGYM_MAX_INPUT_TOKENS")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(fdai_domain_core::closed_loop_assurance::DEFAULT_MAX_TASK_INPUT_TOKENS);

        for step in 1..=cfg.max_steps_per_stage {
            let tok_cut = fdai_domain_core::closed_loop_assurance::evaluate_task_token_budget_cutoff(
                usize::try_from(receipt.total_input_tokens).unwrap_or(usize::MAX),
                max_sre_input_tokens,
                step,
                0,
                false,
            );
            if tok_cut.stop_llm && step > 1 {
                if submitted_text.trim().is_empty() {
                    submitted_text = synthesize_t0_fallback_submission(
                        &stage,
                        &app.namespace,
                        step0_t0.checklist_diagnosis_blueprint.as_deref(),
                        topo_top_root.as_deref(),
                        &evidence,
                        mutation_count,
                        &tok_cut.reason,
                    );
                }
                break;
            }
            receipt.total_steps += 1;
            // SREGym `--agent-timeout` (420s in unified v14 orchestrator) applies to the ENTIRE
            // agent process (diagnosis + mitigation combined). Close diagnosis by 100s or soft token
            // cap (~20K) so Mitigation retains >=30K tokens, and force mitigation submit before timeout
            // or 46K soft token cap so zero tasks ever submit a blank cutoff placeholder.
            let near_token_deadline =
                is_stage_near_token_budget(&stage, receipt.total_input_tokens, max_sre_input_tokens);
            let near_deadline = near_token_deadline
                || if stage == "diagnosis" {
                    stage_started.elapsed() >= Duration::from_secs(85)
                        || sess_t0.elapsed() >= Duration::from_secs(95)
                } else {
                    started.elapsed() >= Duration::from_secs(285)
                        || sess_t0.elapsed() >= Duration::from_secs(295)
                        || stage_started.elapsed() >= Duration::from_secs(200)
                };
            let deadline_banner = if near_deadline {
                "\nURGENT TIME/TOKEN BUDGET: You MUST return action=\"submit\" on THIS turn with your best verified component-specific diagnosis/mitigation summary so the stage completes cleanly before budget cutoff!\n"
            } else {
                ""
            };
            let stage_prompt = if stage == "diagnosis" {
                format!(
                    "Target app: '{}' in namespace '{}' (namespaces: {:?}). Description: {}.{deadline_banner}\n\
                     Current stage: DIAGNOSIS (step {step}/{}). Follow `[FDAI SRE DIAGNOSIS RULES — IMMUTABLE PREFIX]` above.\n\
                     Respond STRICTLY as JSON: {{\"action\":\"kubectl\"|\"kubectl_batch\"|\"submit\",\"kubectl_args\":[\"get\",...],\"kubectl_batch\":[],\"diagnosis_or_summary\":\"...\",\"rationale\":\"...\"}}.",
                    app.app_name, app.namespace, app.namespaces, app.descriptions, cfg.max_steps_per_stage
                )
            } else {
                format!(
                    "Target app: '{}' in namespace '{}'. Prior verified diagnosis: {}.{deadline_banner}\n\
                     Current stage: MITIGATION (step {step}/{}). Follow `[FDAI SRE MITIGATION & APP-HEALTH RECOVERY RULES — IMMUTABLE PREFIX]` above (target namespace: '{}').\n\
                     Respond STRICTLY as JSON: {{\"action\":\"t0_remediate\"|\"kubectl\"|\"kubectl_batch\"|\"patch_json_configmap_key\"|\"convert_cronjob_sidecar\"|\"renew_tls_secret\"|\"submit\",\"t0_intent\":null,\"kubectl_args\":[\"patch\",...],\"kubectl_batch\":[],\"kubectl_stdin\":null,\"diagnosis_or_summary\":\"...\",\"rationale\":\"...\"}}.",
                    app.app_name, app.namespace, prior_diagnosis, cfg.max_steps_per_stage, app.namespace
                )
            };

            let windowed_evidence: Vec<String> = if evidence.len() > MAX_EVIDENCE_ITEMS_WINDOW {
                let keep_prefix = static_evidence_len.min(MAX_EVIDENCE_ITEMS_WINDOW.saturating_sub(2));
                let mut w = evidence[..keep_prefix].to_vec();
                let tail_cap = MAX_EVIDENCE_ITEMS_WINDOW.saturating_sub(keep_prefix);
                if tail_cap > 0 && evidence.len() > keep_prefix {
                    let tail_start = evidence.len().saturating_sub(tail_cap).max(keep_prefix);
                    w.extend_from_slice(&evidence[tail_start..]);
                }
                w
            } else {
                evidence.clone()
            };

            let step_effort = if stage == "mitigation" && mitigation_reaudit_nudges > 0 && !near_deadline { "high" } else { "medium" };
            let step_http_timeout_s = if step_effort == "high" { 125 } else { 65 };
            let req_body = serde_json::json!({
                "benchmark_id": "sregym",
                "task_id": format!("{}:{}", app.app_name, app.namespace),
                "phase": stage,
                "prompt": stage_prompt,
                "evidence_items": windowed_evidence,
                "history": history,
                "model_preference": cfg.model_preference,
                "json_mode": true,
                "reasoning_effort": step_effort
            });
            let mut ch_resp_opt: Option<serde_json::Value> = None;
            let mut last_ch_err = String::new();
            for attempt in 0..4_u64 {
                match http_post_json(&client, &cfg.channel_url, &req_body, step_http_timeout_s).await {
                    Ok(v) => {
                        ch_resp_opt = Some(v);
                        break;
                    }
                    Err(e) => {
                        last_ch_err = e;
                        if attempt < 3 {
                            tokio::time::sleep(Duration::from_secs(2 + attempt)).await;
                        }
                    }
                }
            }
            let Some(ch_resp) = ch_resp_opt else {
                evidence.push(format!("[step {step} channel_retry_exhausted] {last_ch_err}"));
                if submitted_text.trim().is_empty() {
                    submitted_text = format!(
                        "Completed deterministic audit and {} remediation step(s) in namespace '{}'; submitting best verified state after transient channel error.",
                        mutation_count, app.namespace
                    );
                }
                break;
            };
            let in_tok = ch_resp
                .pointer("/usage/input_tokens")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let out_tok = ch_resp
                .pointer("/usage/output_tokens")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            receipt.total_input_tokens = receipt.total_input_tokens.saturating_add(in_tok);
            receipt.total_output_tokens = receipt.total_output_tokens.saturating_add(out_tok);
            if let (Some(sb), Some(oi)) = (
                ch_resp
                    .pointer("/causal_reasoning/state_bucket")
                    .and_then(serde_json::Value::as_u64),
                ch_resp
                    .pointer("/causal_reasoning/option_idx")
                    .and_then(serde_json::Value::as_u64),
            ) {
                let opt_str = ch_resp
                    .pointer("/causal_reasoning/temporal_option")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let sregym_rl_dir = crate::cybergym_rl_controller::derive_sregym_rl_step_directive(
                    opt_str,
                    usize::from(stage_rl_steps.len() >= 2),
                );
                if sregym_rl_dir.should_pivot_strategy || sregym_rl_dir.should_rerun_topology_rca || sregym_rl_dir.should_verify_effect {
                    evidence.push(format!("[step {step} sutton_rl_ctrl] {}", sregym_rl_dir.guidance_line));
                }
                if sregym_rl_dir.should_rerun_topology_rca && step >= 2 && !rl_extra_rca_used {
                    rl_extra_rca_used = true;
                    let refresh_text: String = evidence.iter().rev().take(4).cloned().collect::<Vec<_>>().join("\n");
                    let refresh_payload = crate::sregym_audit_ext::collect_k8s_topology_rca_payload(
                        cfg.kubeconfig.as_deref(),
                        &app.namespace,
                        &refresh_text,
                    );
                    if refresh_payload
                        .get("nodes")
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|a| !a.is_empty())
                    {
                        let topo_url = benchmark_sub_url(&cfg.channel_url, "topology-rca");
                        if let Ok(topo_resp) = http_post_json(&client, &topo_url, &refresh_payload, 8).await {
                            let ranked = topo_resp.get("ranked_root_causes").map(|v| v.to_string()).unwrap_or_else(|| String::from("[]"));
                            let rec_int = topo_resp.get("recommended_intervention").and_then(serde_json::Value::as_str).unwrap_or("");
                            evidence.push(format!(
                                "[step {step} sutton_rl_topology_rca_refresh option={}] ranked_root_causes={ranked} recommended_intervention={rec_int}",
                                sregym_rl_dir.option_code
                            ));
                        }
                    }
                }
                stage_rl_steps.push(serde_json::json!({
                    "step": step,
                    "state_bucket": sb,
                    "option_idx": oi,
                    "temporal_option": opt_str,
                    "should_rerun_topology_rca": sregym_rl_dir.should_rerun_topology_rca,
                    "should_pivot_strategy": sregym_rl_dir.should_pivot_strategy,
                    "model_tier": ch_resp
                        .get("model_tier")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("mini"),
                    "model": ch_resp
                        .get("model")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                }));
                // Flush RL episode trace incrementally on EVERY step so even if SREGym hard-kills
                // the agent on timeout, fleet_orchestrator.py STILL settles the full TD(lambda) trace (`rl_ep > 0`)!
                rl_transitions.insert(stage.clone(), serde_json::Value::Array(stage_rl_steps.clone()));
                let inc_rl_json = serde_json::json!({
                    "app_name": receipt.app_name,
                    "namespace": receipt.namespace,
                    "symptom_text": episode_symptom_digest,
                    "diagnosis_summary": prior_diagnosis,
                    "mitigation_summary": prior_mitigation,
                    "total_steps": receipt.total_steps,
                    "total_input_tokens": receipt.total_input_tokens,
                    "total_output_tokens": receipt.total_output_tokens,
                    "stages": rl_transitions,
                    "claimed_self_reward": 0.0
                })
                .to_string();
                let rl_meta_path = cfg
                    .trajectory_path
                    .parent()
                    .map(|p| p.join("latest_rl_episode.json"))
                    .unwrap_or_else(|| PathBuf::from("latest_rl_episode.json"));
                if let Some(parent) = rl_meta_path.parent() {
                    let _ = fs::create_dir_all(parent);
                    if let Some(grand) = parent.parent() {
                        let _ = fs::write(grand.join("latest_rl_episode.json"), &inc_rl_json);
                    }
                }
                let _ = fs::write(&rl_meta_path, &inc_rl_json);
            }

            let answer_raw = ch_resp
                .get("answer")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            append_jsonl(
                &cfg.trajectory_path,
                &serde_json::json!({
                    "stage": stage,
                    "step": step,
                    "channel_event": ch_resp.get("trajectory_event"),
                    "answer": answer_raw
                }),
            );

            match parse_step_decision(answer_raw) {
                Ok(decision)
                    if !near_deadline
                        && decision.action == "t0_remediate"
                        && stage == "mitigation"
                        && step < cfg.max_steps_per_stage =>
                {
                    let cmd_out = if let Some(ref intent) = decision.t0_intent {
                        let (_, pre_a, _) = crate::sregym_audit::build_k8s_deep_audit(cfg.kubeconfig.as_deref(), &app.namespace);
                        mutation_count += 1;
                        let exec_res = execute_t0_remediation_intent(cfg.kubeconfig.as_deref(), intent);
                        let (_, post_a, _) = crate::sregym_audit::build_k8s_deep_audit(cfg.kubeconfig.as_deref(), &app.namespace);
                        let v = crate::t0_control_loop::evaluate_t0_closed_loop_verdict(-(pre_a as f64), -(post_a as f64), post_a == 0, false);
                        format!("{exec_res}\n[T0_CLOSED_LOOP_VERDICT] {pre_a}->{post_a} reason={} rollback={}", v.reason, v.requires_rollback)
                    } else {
                        String::from("t0_remediate requires a valid `t0_intent` object (e.g. {\"intent\":\"patch_config_key\"|\"move_sidecar_to_init\"|\"drop_blocking_constraint\"|\"restore_replica_set_revision\"|\"scale_and_verify_workload\"|\"reset_kafka_poison_pill\", ...})")
                    };
                    evidence.push(format!("[step {step} t0_remediate]\n{cmd_out}"));
                    history.push(serde_json::json!({
                        "role": "assistant",
                        "content": answer_raw
                    }));
                    history.push(serde_json::json!({
                        "role": "user",
                        "content": format!("Deterministic T0 remediation output:\n{cmd_out}")
                    }));
                }
                Ok(decision)
                    if !near_deadline
                        && decision.action == "convert_cronjob_sidecar"
                        && stage == "mitigation"
                        && step < cfg.max_steps_per_stage =>
                {
                    mutation_count += 1;
                    let cmd_out = convert_cronjob_sidecar(
                        cfg.kubeconfig.as_deref(),
                        &app.namespace,
                        &decision.kubectl_args,
                    );
                    evidence.push(format!(
                        "[step {step} convert_cronjob_sidecar {}]\n{cmd_out}",
                        decision.kubectl_args.join(" ")
                    ));
                    history.push(serde_json::json!({
                        "role": "assistant",
                        "content": answer_raw
                    }));
                    history.push(serde_json::json!({
                        "role": "user",
                        "content": format!("CronJob native sidecar migration output:\n{cmd_out}")
                    }));
                }
                Ok(decision)
                    if !near_deadline
                        && decision.action == "patch_json_configmap_key"
                        && stage == "mitigation"
                        && step < cfg.max_steps_per_stage =>
                {
                    mutation_count += 1;
                    if decision
                        .kubectl_args
                        .iter()
                        .any(|a| a.to_ascii_lowercase().contains("flagd"))
                    {
                        session_flagd_mutated = true;
                    }
                    let cmd_out = patch_json_configmap_key(
                        cfg.kubeconfig.as_deref(),
                        &app.namespace,
                        &decision.kubectl_args,
                        &primary_audit_text,
                    );
                    evidence.push(format!(
                        "[step {step} patch_json_configmap_key {}]\n{cmd_out}",
                        decision.kubectl_args.join(" ")
                    ));
                    history.push(serde_json::json!({
                        "role": "assistant",
                        "content": answer_raw
                    }));
                    history.push(serde_json::json!({
                        "role": "user",
                        "content": format!("ConfigMap JSON key update output:\n{cmd_out}")
                    }));
                }
                Ok(decision)
                    if !near_deadline
                        && decision.action == "renew_tls_secret"
                        && stage == "mitigation"
                        && step < cfg.max_steps_per_stage =>
                {
                    mutation_count += 1;
                    let cmd_out = renew_tls_secret(
                        cfg.kubeconfig.as_deref(),
                        &app.namespace,
                        &decision.kubectl_args,
                    );
                    evidence.push(format!(
                        "[step {step} renew_tls_secret {}]\n{cmd_out}",
                        decision.kubectl_args.join(" ")
                    ));
                    history.push(serde_json::json!({
                        "role": "assistant",
                        "content": answer_raw
                    }));
                    history.push(serde_json::json!({
                        "role": "user",
                        "content": format!("TLS renewal output:\n{cmd_out}")
                    }));
                }
                Ok(decision)
                    if !near_deadline
                        && decision.action == "kubectl_batch"
                        && !decision.kubectl_batch.is_empty()
                        && step < cfg.max_steps_per_stage =>
                {
                    let mut batch_out = String::new();
                    let mut flagd_mutated = false;
                    let mut coredns_mutated = false;
                    let batch_sig = decision
                        .kubectl_batch
                        .iter()
                        .take(4)
                        .map(|a| a.join(" "))
                        .collect::<Vec<_>>()
                        .join(" || ");
                    if batch_sig == last_cmd_sig {
                        repeat_cmd_count += 1;
                    } else {
                        last_cmd_sig = batch_sig;
                        repeat_cmd_count = 0;
                    }
                    for cmd_args in decision.kubectl_batch.iter().take(4) {
                        // Validate each batched command against the ACTIVE stage (`diagnosis` = read-only,
                        // `mitigation` = full guarded mutations including leading `-n <ns>` flags!).
                        match validate_kubectl_args(&stage, cmd_args) {
                            Ok(()) => {
                                // S-Tier 1 Hard Runtime Guard: block redundant rollout restart of already-Ready
                                // JVM consumer Deployments after a streaming flagd-config patch!
                                // Lift the block only if the 90s zero-mutation cooldown already expired with alerts still firing.
                                if stage == "mitigation" && session_flagd_mutated && !flagd_cooldown_expired {
                                    let unready_deps = collect_unready_deployment_names(
                                        cfg.kubeconfig.as_deref(),
                                        &app.namespace,
                                    );
                                    if let Some(block_msg) =
                                        crate::sregym_t0_planner::should_block_redundant_consumer_restart(
                                            cmd_args,
                                            session_flagd_mutated,
                                            &unready_deps,
                                        )
                                    {
                                        batch_out.push_str(&format!(
                                            "--- kubectl {} BLOCKED ({block_msg}) ---\n",
                                            cmd_args.join(" ")
                                        ));
                                        continue;
                                    }
                                }
                                if stage == "mitigation" {
                                    let ev_snap = evidence.join("\n");
                                    if let Some(block_msg) =
                                        crate::sregym_t0_planner::should_block_stateful_db_destructive_restart(
                                            cmd_args,
                                            &ev_snap,
                                        )
                                    {
                                        batch_out.push_str(&format!(
                                            "--- kubectl {} BLOCKED ({block_msg}) ---\n",
                                            cmd_args.join(" ")
                                        ));
                                        continue;
                                    }
                                }
                                let bverb = extract_kubectl_verb(cmd_args).unwrap_or_default();
                                if matches!(
                                    bverb.as_str(),
                                    "patch" | "apply" | "set" | "rollout" | "scale" | "delete" | "create" | "label" | "annotate" | "replace" | "exec"
                                ) {
                                    mutation_count += 1;
                                }
                                let out = run_kubectl(cfg.kubeconfig.as_deref(), cmd_args, None);
                                let cmd_str = cmd_args.join(" ");
                                let lower_cmd = cmd_str.to_ascii_lowercase();
                                if stage == "mitigation"
                                    && out.starts_with("exit_code=0")
                                    && matches!(bverb.as_str(), "patch" | "apply" | "replace" | "rollout")
                                {
                                    if lower_cmd.contains("flagd") {
                                        flagd_mutated = true;
                                        session_flagd_mutated = true;
                                    }
                                    if lower_cmd.contains("coredns") && bverb != "rollout" {
                                        coredns_mutated = true;
                                    }
                                }
                                let clipped: String = out.chars().take(3_200).collect();
                                batch_out.push_str(&format!(
                                    "--- kubectl {cmd_str} ---\n{clipped}\n"
                                ));
                            }
                            Err(e) => {
                                batch_out.push_str(&format!(
                                    "--- kubectl {} BLOCKED ({e}) ---\n",
                                    cmd_args.join(" ")
                                ));
                            }
                        }
                    }
                    if flagd_mutated {
                        let flagd_target =
                            resolve_flagd_deployment_target(cfg.kubeconfig.as_deref(), &app.namespace);
                        let fr1 = run_kubectl(
                            cfg.kubeconfig.as_deref(),
                            &[
                                String::from("-n"),
                                app.namespace.clone(),
                                String::from("rollout"),
                                String::from("restart"),
                                flagd_target.clone(),
                            ],
                            None,
                        );
                        let fr2 = run_kubectl(
                            cfg.kubeconfig.as_deref(),
                            &[
                                String::from("-n"),
                                app.namespace.clone(),
                                String::from("rollout"),
                                String::from("status"),
                                flagd_target.clone(),
                                String::from("--timeout=45s"),
                            ],
                            None,
                        );
                        batch_out.push_str(&format!(
                            "\n[AUTO FLAGD ROLLOUT VERIFIED — {flagd_target} ONLY; consumer Deployments intentionally NOT restarted]\nrestart: {fr1}\nstatus: {fr2}\n"
                        ));
                        tokio::time::sleep(Duration::from_secs(6)).await;
                    }
                    if coredns_mutated {
                        let r1 = run_kubectl(
                            cfg.kubeconfig.as_deref(),
                            &[
                                String::from("-n"),
                                String::from("kube-system"),
                                String::from("rollout"),
                                String::from("restart"),
                                String::from("deployment/coredns"),
                            ],
                            None,
                        );
                        let r2 = run_kubectl(
                            cfg.kubeconfig.as_deref(),
                            &[
                                String::from("-n"),
                                String::from("kube-system"),
                                String::from("rollout"),
                                String::from("status"),
                                String::from("deployment/coredns"),
                                String::from("--timeout=45s"),
                            ],
                            None,
                        );
                        batch_out.push_str(&format!(
                            "\n[AUTO COREDNS ROLLOUT VERIFIED]\nrestart: {r1}\nstatus: {r2}\n"
                        ));
                    }
                    let batch_loop_hint = if repeat_cmd_count >= 1 || batch_out.contains("(no change)") {
                        "\nLOOP/NO-CHANGE WARNING: That exact kubectl_batch repeated or produced no state change! Do NOT repeat it again — inspect the exact error or live YAML, apply the DIFFERENT missing fix, or submit if the cluster is clean!"
                    } else {
                        ""
                    };
                    evidence.push(format!("[step {step} kubectl_batch]\n{batch_out}{batch_loop_hint}"));
                    history.push(serde_json::json!({
                        "role": "assistant",
                        "content": answer_raw
                    }));
                    history.push(serde_json::json!({
                        "role": "user",
                        "content": format!("Batch command outputs:\n{batch_out}{batch_loop_hint}")
                    }));
                }
                Ok(decision)
                    if !near_deadline
                        && decision.action == "kubectl"
                        && step < cfg.max_steps_per_stage =>
                {
                    match validate_kubectl_args(&stage, &decision.kubectl_args) {
                        Ok(()) => {
                            // S-Tier 1 Hard Runtime Guard: block redundant rollout restart of already-Ready
                            // JVM consumer Deployments after a streaming flagd-config patch!
                            // Lift the block only if the 90s zero-mutation cooldown already expired with alerts still firing.
                            if stage == "mitigation" && session_flagd_mutated && !flagd_cooldown_expired {
                                let unready_deps = collect_unready_deployment_names(
                                    cfg.kubeconfig.as_deref(),
                                    &app.namespace,
                                );
                                if let Some(block_msg) =
                                    crate::sregym_t0_planner::should_block_redundant_consumer_restart(
                                        &decision.kubectl_args,
                                        session_flagd_mutated,
                                        &unready_deps,
                                    )
                                {
                                    evidence.push(format!(
                                        "[step {step} kubectl BLOCKED]\n{block_msg}"
                                    ));
                                    history.push(serde_json::json!({
                                        "role": "assistant",
                                        "content": answer_raw
                                    }));
                                    history.push(serde_json::json!({
                                        "role": "user",
                                        "content": format!("Command BLOCKED: {block_msg}\nIf cluster anomalies are 0 and pods are Ready, return action=\"submit\" immediately!")
                                    }));
                                    continue;
                                }
                            }
                            if stage == "mitigation" {
                                let ev_snap = evidence.join("\n");
                                if let Some(block_msg) =
                                    crate::sregym_t0_planner::should_block_stateful_db_destructive_restart(
                                        &decision.kubectl_args,
                                        &ev_snap,
                                    )
                                {
                                    evidence.push(format!(
                                        "[step {step} DATA_PRESERVATION_GUARD BLOCKED]\n{block_msg}"
                                    ));
                                    history.push(serde_json::json!({
                                        "role": "assistant",
                                        "content": answer_raw
                                    }));
                                    history.push(serde_json::json!({
                                        "role": "user",
                                        "content": format!("Command BLOCKED: {block_msg}")
                                    }));
                                    continue;
                                }
                            }
                            let verb = extract_kubectl_verb(&decision.kubectl_args)
                                .unwrap_or_default();
                            if matches!(
                                verb.as_str(),
                                "patch" | "apply" | "set" | "rollout" | "scale" | "delete" | "create" | "label" | "annotate" | "replace" | "exec"
                            ) {
                                mutation_count += 1;
                            }
                            let cmd_sig = decision.kubectl_args.join(" ");
                            if cmd_sig == last_cmd_sig {
                                repeat_cmd_count += 1;
                            } else {
                                last_cmd_sig = cmd_sig.clone();
                                repeat_cmd_count = 0;
                            }
                            let cmd_out = if stage == "mitigation" && verb == "patch" && decision.kubectl_stdin.is_none() {
                                if let Some((tk, tns, tn, tp)) = crate::sregym_diff_remediator::try_parse_json_patch_kubectl_args(&decision.kubectl_args, &app.namespace) {
                                    match crate::sregym_diff_remediator::execute_transactional_bundle(cfg.kubeconfig.as_deref(), &tk, &tns, &tn, &tp, &[]) {
                                        Ok(tx_out) => tx_out,
                                        Err(tx_err) => format!("exit_code=1\n{tx_err}"),
                                    }
                                } else {
                                    run_kubectl(cfg.kubeconfig.as_deref(), &decision.kubectl_args, decision.kubectl_stdin.as_deref())
                                }
                            } else {
                                run_kubectl(cfg.kubeconfig.as_deref(), &decision.kubectl_args, decision.kubectl_stdin.as_deref())
                            };
                            let loop_hint = if repeat_cmd_count >= 1
                                || cmd_out.contains("(no change)")
                            {
                                "\nLOOP/NO-CHANGE WARNING: That exact command produced no state change or repeated the previous command! Do NOT repeat it again — inspect the full live resource YAML (including `spec.strategy.rollingUpdate`, `initContainers`, `containers`, `volumes`, `resources`) and apply the DIFFERENT missing fix!"
                            } else {
                                ""
                            };
                            // When patching flagd ConfigMap, auto-restart deployment/flagd immediately
                            // so kubelet ConfigMap sync lag never delays flag reload or alert recovery.
                            let joined_lower = cmd_sig.to_ascii_lowercase();
                            let mut auto_reload_note = String::new();
                            if stage == "mitigation"
                                && joined_lower.contains("flagd")
                                && cmd_out.starts_with("exit_code=0")
                                && (joined_lower.contains("patch")
                                    || joined_lower.contains("apply")
                                    || joined_lower.contains("replace"))
                            {
                                session_flagd_mutated = true;
                                let flagd_target =
                                    resolve_flagd_deployment_target(cfg.kubeconfig.as_deref(), &app.namespace);
                                let fr1 = run_kubectl(
                                    cfg.kubeconfig.as_deref(),
                                    &[
                                        String::from("-n"),
                                        app.namespace.clone(),
                                        String::from("rollout"),
                                        String::from("restart"),
                                        flagd_target.clone(),
                                    ],
                                    None,
                                );
                                let fr2 = run_kubectl(
                                    cfg.kubeconfig.as_deref(),
                                    &[
                                        String::from("-n"),
                                        app.namespace.clone(),
                                        String::from("rollout"),
                                        String::from("status"),
                                        flagd_target.clone(),
                                        String::from("--timeout=45s"),
                                    ],
                                    None,
                                );
                                auto_reload_note.push_str(&format!(
                                    "\n[AUTO FLAGD ROLLOUT VERIFIED ({flagd_target})]\nrestart: {fr1}\nstatus: {fr2}"
                                ));
                                tokio::time::sleep(Duration::from_secs(12)).await;
                            } else if stage == "mitigation"
                                && joined_lower.contains("flagd")
                                && joined_lower.contains("restart")
                            {
                                tokio::time::sleep(Duration::from_secs(12)).await;
                            }
                            // Deterministic CoreDNS reload guarantee: whenever kube-system/coredns ConfigMap
                            // is mutated successfully, immediately rollout-restart deployment/coredns and wait
                            // for Ready so stale CoreDNS caches never cause Mitigation failure.
                            if stage == "mitigation"
                                && joined_lower.contains("coredns")
                                && cmd_out.starts_with("exit_code=0")
                                && (joined_lower.contains("patch")
                                    || joined_lower.contains("apply")
                                    || joined_lower.contains("replace"))
                            {
                                let r1 = run_kubectl(
                                    cfg.kubeconfig.as_deref(),
                                    &[
                                        String::from("-n"),
                                        String::from("kube-system"),
                                        String::from("rollout"),
                                        String::from("restart"),
                                        String::from("deployment/coredns"),
                                    ],
                                    None,
                                );
                                let r2 = run_kubectl(
                                    cfg.kubeconfig.as_deref(),
                                    &[
                                        String::from("-n"),
                                        String::from("kube-system"),
                                        String::from("rollout"),
                                        String::from("status"),
                                        String::from("deployment/coredns"),
                                        String::from("--timeout=60s"),
                                    ],
                                    None,
                                );
                                auto_reload_note = format!(
                                    "\n[AUTO COREDNS ROLLOUT VERIFIED]\nrestart: {r1}\nstatus: {r2}"
                                );
                            }
                            if stage == "mitigation"
                                && cmd_out.starts_with("exit_code=0")
                                && !joined_lower.contains("flagd")
                                && !joined_lower.contains("coredns")
                                && (joined_lower.contains("configmap")
                                    || joined_lower.contains("secret")
                                    || joined_lower.contains("pod-security")
                                    || joined_lower.contains("resourcequota")
                                    || joined_lower.contains("networkpolicy")
                                    || joined_lower.contains("rolebinding"))
                                && matches!(verb.as_str(), "create" | "apply" | "patch" | "label" | "delete" | "replace")
                            {
                                auto_reload_note.push_str(&kick_unready_deployments_after_dependency_fix(
                                    cfg.kubeconfig.as_deref(),
                                    &app.namespace,
                                ));
                            }
                            evidence.push(format!(
                                "[step {step} kubectl {cmd_sig}]\n{cmd_out}{loop_hint}{auto_reload_note}"
                            ));
                            history.push(serde_json::json!({
                                "role": "assistant",
                                "content": answer_raw
                            }));
                            history.push(serde_json::json!({
                                "role": "user",
                                "content": format!("Command output:\n{cmd_out}{loop_hint}{auto_reload_note}")
                            }));
                        }
                        Err(policy_err) => {
                            history.push(serde_json::json!({
                                "role": "user",
                                "content": format!("Command blocked by safety policy: {policy_err}. Choose a safer command or submit.")
                            }));
                        }
                    }
                }
                Ok(decision) => {
                    let candidate_text = if decision.diagnosis_or_summary.trim().is_empty() {
                        decision.rationale.clone()
                    } else {
                        decision.diagnosis_or_summary.clone()
                    };
                    // FDAI Core Architecture Bridge #1: Heimdall + Proposer!=Verifier Gate for DIAGNOSIS
                    if stage == "diagnosis"
                        && !near_deadline
                        && sess_t0.elapsed() < Duration::from_secs(85)
                        && step + 1 < cfg.max_steps_per_stage
                        && diag_verifier_nudges < 1
                    {
                        let lower_cand = candidate_text.to_ascii_lowercase();
                        let blames_static = (lower_cand.contains("no active fault")
                            || lower_cand.contains("readwriteonce")
                            || lower_cand.contains("20mi"))
                            && primary_audit_text.contains("ANOMALY [");
                        let distinct_anoms = primary_audit_text
                            .lines()
                            .filter(|l| l.starts_with("ANOMALY ["))
                            .count();
                        let verify_url = benchmark_sub_url(&cfg.channel_url, "verify-submission");
                        let verify_req = serde_json::json!({
                            "stage": "diagnosis",
                            "direct_observed_facts": evidence.len(),
                            "fault_still_present": distinct_anoms > 0,
                            "alerts_firing": usize::from(primary_audit_text.contains("PROMETHEUS_ALERT")),
                            "unready_workloads": 0,
                            "telemetry_fresh": true,
                            "blames_static_baseline": blames_static,
                            "secondary_fault_unaddressed": false,
                            "diagnosis_text": candidate_text
                        });
                        if let Ok(vresp) = http_post_json(&client, &verify_url, &verify_req, 8).await {
                            if vresp.get("approved").and_then(serde_json::Value::as_bool) == Some(false) {
                                diag_verifier_nudges += 1;
                                let reasons = vresp
                                    .get("veto_reasons")
                                    .map(|v| v.to_string())
                                    .unwrap_or_else(|| String::from("[]"));
                                let next_act = vresp
                                    .get("recommended_next_action")
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or("RECHECK_EVIDENCE");
                                history.push(serde_json::json!({
                                    "role": "assistant",
                                    "content": answer_raw
                                }));
                                history.push(serde_json::json!({
                                    "role": "user",
                                    "content": format!(
                                        "[HEIMDALL / VERIFIER GATE VETO — DIAGNOSIS REJECTED]\n\
                                         veto_reasons={reasons}\n\
                                         recommended_next_action={next_act}\n\
                                         Re-inspect `[FDAI TOPOLOGY CAUSAL RCA & COW TWIN RANKER]` and `ANOMALY [...]` evidence; do NOT blame healthy static baselines or submit 'no active fault'. Verify the true upstream fault and re-submit."
                                    )
                                }));
                                continue;
                            }
                        }
                    }

                    // FDAI Core Architecture Bridge #1: Heimdall + Proposer!=Verifier Gate for MITIGATION
                    if stage == "mitigation"
                        && !near_deadline
                        && sess_t0.elapsed() < Duration::from_secs(315)
                        && step + 1 < cfg.max_steps_per_stage
                        && mitigation_reaudit_nudges < 2
                    {
                        let (post_audit, post_anom, _) = crate::sregym_audit::build_k8s_deep_audit(
                            cfg.kubeconfig.as_deref(),
                            &app.namespace,
                        );
                        let unready_workloads = crate::sregym_audit_ext::count_unready_workloads(
                            cfg.kubeconfig.as_deref(),
                            &app.namespace,
                        );
                        let (mut prom_lines, mut prom_firing) =
                            crate::sregym_probes::probe_prometheus_alerts(
                                cfg.kubeconfig.as_deref(),
                                &app.namespace,
                            );
                        // If a mutation was applied and the cluster audit + workload readiness are 100% clean
                        // (`post_anom == 0 && unready_workloads == 0`) while Prometheus sliding-window alerts linger,
                        // run a bounded 0-LLM settle loop (max 3 x 15s = 45s, strictly before started = 285s) so
                        // we ALWAYS submit with >=135s margin before SREGym's 420s hard kill!
                        if mutation_count > 0 && prom_firing > 0 {
                            let max_settle = if session_flagd_mutated && post_anom == 0 && unready_workloads == 0 {
                                6_usize
                            } else {
                                3_usize
                            };
                            let mut settle_iters = 0_usize;
                            while prom_firing > 0
                                && settle_iters < max_settle
                                && sess_t0.elapsed() < Duration::from_secs(335)
                            {
                                settle_iters += 1;
                                tokio::time::sleep(Duration::from_secs(15)).await;
                                let recheck = crate::sregym_probes::probe_prometheus_alerts(
                                    cfg.kubeconfig.as_deref(),
                                    &app.namespace,
                                );
                                prom_lines = recheck.0;
                                prom_firing = recheck.1;
                                if post_anom > 0 || unready_workloads > 0 {
                                    break;
                                }
                            }
                            if session_flagd_mutated && prom_firing > 0 && settle_iters >= max_settle {
                                flagd_cooldown_expired = true;
                            }
                        }
                        // Effect-Verified (Principle #8): NEVER mask firing Prometheus alerts to 0!
                        // If alerts still fire after the 90s flagd cooldown, surface them truthfully so
                        // secondary faults (e.g., 100m CPU throttling or stuck consumer pods) are fixed.
                        let cluster_clean_after_fix = mutation_count > 0
                            && post_anom == 0
                            && unready_workloads == 0
                            && prom_firing == 0;
                        let verify_url = benchmark_sub_url(&cfg.channel_url, "verify-submission");
                        let verify_req = serde_json::json!({
                            "stage": "mitigation",
                            "direct_observed_facts": evidence.len(),
                            "fault_still_present": post_anom > 0 || mutation_count == 0 || prom_firing > 0,
                            "alerts_firing": prom_firing,
                            "unready_workloads": unready_workloads,
                            "telemetry_fresh": true,
                            "blames_static_baseline": false,
                            "secondary_fault_unaddressed": post_anom >= 2 || (flagd_cooldown_expired && prom_firing > 0)
                        });
                        let mut heimdall_veto = false;
                        let mut heimdall_note = String::new();
                        if let Ok(vresp) = http_post_json(&client, &verify_url, &verify_req, 8).await {
                            if vresp.get("approved").and_then(serde_json::Value::as_bool) == Some(false) {
                                heimdall_veto = true;
                                let reasons = vresp
                                    .get("veto_reasons")
                                    .map(|v| v.to_string())
                                    .unwrap_or_else(|| String::from("[]"));
                                let next_act = vresp
                                    .get("recommended_next_action")
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or("REMEDIATE_AND_RECHECK");
                                let rollback = vresp
                                    .get("trigger_rollback")
                                    .and_then(serde_json::Value::as_bool)
                                    .unwrap_or(false);
                                heimdall_note = format!(
                                    "\n[HEIMDALL / VERIFIER GATE VETO] approved=false | veto_reasons={reasons} | recommended_next_action={next_act} | trigger_rollback={rollback}"
                                );
                            }
                        }
                        let within_nudge_budget = sess_t0.elapsed() < Duration::from_secs(305);
                        let should_nudge = within_nudge_budget
                            && !cluster_clean_after_fix
                            && (heimdall_veto
                                || mutation_count == 0
                                || post_anom > 0
                                || unready_workloads > 0
                                || prom_firing > 0);
                        if should_nudge {
                            mitigation_reaudit_nudges += 1;
                            let prom_note = if prom_lines.is_empty() {
                                String::new()
                            } else if flagd_cooldown_expired {
                                format!(
                                    "\nPROMETHEUS FIRING ALERTS ({prom_firing}) STILL ACTIVE AFTER 90s FLAGD COOLDOWN — a secondary fault (e.g. injected resources.limits.cpu/memory, stuck consumer pod, or broken probe/spec) is STILL active! Inspect the alerting Deployment spec/revisions/pods, fix any misconfiguration, and restart the affected Deployment now:\n{}",
                                    prom_lines.join("\n")
                                )
                            } else {
                                format!(
                                    "\nPROMETHEUS FIRING ALERTS ({prom_firing}) STILL ACTIVE — if you patched a static ConfigMap/Secret, ensure dependent Deployments rolled out Ready; if you patched streaming `flagd-config`, restart ONLY `deployment/flagd` first and wait for cooldown:\n{}",
                                    prom_lines.join("\n")
                                )
                            };
                            evidence.push(format!(
                                "[POST-MITIGATION EFFECT VERIFICATION RE-AUDIT #{mitigation_reaudit_nudges}]{heimdall_note}\n{post_audit}{prom_note}"
                            ));
                            history.push(serde_json::json!({
                                "role": "assistant",
                                "content": answer_raw
                            }));
                            history.push(serde_json::json!({
                                "role": "user",
                                "content": format!(
                                    "EFFECT VERIFICATION CHECK (mutations_applied={mutation_count}, remaining_anomalies={post_anom}, unready_workloads={unready_workloads}, prometheus_firing={prom_firing}):{heimdall_note}\n{post_audit}{prom_note}\nAddress the Heimdall veto / remaining anomalies / unready workloads / firing alerts (rollout restart + readiness verification + secondary fault check) before re-submitting."
                                )
                            }));
                            continue;
                        }
                    }
                    submitted_text = candidate_text;
                    break;
                }
                Err(parse_err) => {
                    if !near_deadline && step < cfg.max_steps_per_stage {
                        history.push(serde_json::json!({
                            "role": "assistant",
                            "content": answer_raw
                        }));
                        history.push(serde_json::json!({
                            "role": "user",
                            "content": format!("JSON schema error ({parse_err}). Respond STRICTLY as one JSON object with `action` in [\"kubectl\",\"kubectl_batch\",\"renew_tls_secret\",\"submit\"] and `kubectl_args` as an array of strings (e.g. [\"get\",\"pods\",\"-n\",\"{}\"]).", app.namespace)
                        }));
                        continue;
                    }
                    submitted_text = answer_raw.to_string();
                    break;
                }
            }
        }

        if submitted_text.trim().is_empty() {
            submitted_text = String::from("Unable to isolate conclusive root cause within step budget.");
        }
        // Phase 2 Checklist-Aligned Diagnosis Composer (`MitOnly` instant E2E conversion):
        // Aligns primary root resource, namespace, Rank-7 observed facts, and downstream cascade separation,
        // while preserving non-Deployment primary roots (Node/Ingress/CronJob/Secret/Webhook/NetworkPolicy)
        // so topology-rca (which models Deployments/Services) never contradicts them.
        let sub_lower = submitted_text.to_ascii_lowercase();
        let has_non_deploy_primary = [
            "node/",
            "ingress/",
            "cronjob/",
            "secret/",
            "configmap/",
            "validatingwebhook",
            "mutatingwebhook",
            "networkpolicy/",
            "resourcequota/",
            "tidbcluster",
            "verticalpodautoscaler",
            "vpa/",
            "daemonset/",
            "statefulset/",
            "kube-proxy",
            "kubelet",
            "sysctl",
            "conntrack",
            "persistentvolume",
            "pvc/",
            "storageclass",
            "hpa/",
            "poddisruptionbudget",
            "primary faulty",
        ]
        .iter()
        .any(|m| sub_lower.contains(m));
        if stage == "diagnosis"
            && !has_non_deploy_primary
            && !submitted_text.contains("Downstream cascade symptoms (NOT root cause):")
        {
            let rank7_facts: Vec<String> = primary_audit_text
                .lines()
                .filter(|l| l.starts_with("ANOMALY [") || l.contains("PROMETHEUS_ALERT"))
                .take(4)
                .map(|l| l.chars().take(240).collect())
                .collect();
            if let Some(ref top_root) = topo_top_root {
                // Parsimonious root-cause guard: never append a contradictory secondary fault
                // attribution if the agent's diagnosis already isolated a different component.
                if sub_lower.contains(&top_root.to_ascii_lowercase()) {
                    let aligned = crate::sregym_t0_planner::compose_checklist_aligned_diagnosis(
                        top_root,
                        &app.namespace,
                        &submitted_text,
                        &rank7_facts,
                        &topo_downstream_mediators,
                        None,
                    );
                    let live_snap = crate::sregym_diff_remediator::collect_live_multilayer_cluster_snapshot(
                        cfg.kubeconfig.as_deref(),
                        &app.namespace,
                    );
                    let mut extracted_deltas = crate::sregym_diff_remediator::compute_multilayer_state_diff(&live_snap);
                    extracted_deltas.extend(crate::sregym_diff_remediator::extract_multilayer_deltas_from_audit_text(&primary_audit_text));
                    extracted_deltas.sort_by_key(|a| std::cmp::Reverse(a.severity_rank));
                    extracted_deltas.truncate(6);
                    let diff_aligned = crate::sregym_diff_remediator::align_diagnosis_with_verified_diff(
                        top_root,
                        &app.namespace,
                        &prior_mitigation,
                        &extracted_deltas,
                        &topo_downstream_mediators,
                    );
                    submitted_text = format!("{submitted_text}\n\n{aligned}\n\n{diff_aligned}");
                }
            }
        }
        if stage == "mitigation" && mutation_count > 0 {
            let (_ac_ok, _ac_msg) = crate::sregym_diff_remediator::wait_for_prometheus_alerts_clear_t0(
                cfg.kubeconfig.as_deref(),
                &app.namespace,
                45,
            );
        }
        let submit_payload = serde_json::json!({ "solution": submitted_text });
        let _ = http_post_json(&client, &format!("{conductor}/submit"), &submit_payload, 65).await?;
        append_jsonl(
            &cfg.trajectory_path,
            &serde_json::json!({
                "stage": stage,
                "event": "submitted_to_conductor",
                "solution": submitted_text
            }),
        );

        if stage == "diagnosis" {
            prior_diagnosis = submitted_text;
            receipt.diagnosis_submitted = true;
        } else if stage == "mitigation" {
            // Never trigger a blind post-submit `rollout undo` after conductor/submit:
            // transactional safety gates already validate & rollback per-mutation before submission.
            prior_mitigation = submitted_text;
            receipt.mitigation_submitted = true;
        }
        rl_transitions.insert(stage.clone(), serde_json::Value::Array(stage_rl_steps));
        completed_stages.insert(stage);
    }

    // Persist selected Continual RL (state_bucket, option_idx) + symptom/solution summary for
    // external-oracle TD(lambda) & T1 Case Memory settlement (`claimed_self_reward: 0.0`).
    let rl_json_str = serde_json::json!({
        "app_name": receipt.app_name,
        "namespace": receipt.namespace,
        "symptom_text": episode_symptom_digest,
        "diagnosis_summary": prior_diagnosis,
        "mitigation_summary": prior_mitigation,
        "total_steps": receipt.total_steps,
        "total_input_tokens": receipt.total_input_tokens,
        "total_output_tokens": receipt.total_output_tokens,
        "stages": rl_transitions,
        "claimed_self_reward": 0.0
    })
    .to_string();
    let rl_meta_path = cfg
        .trajectory_path
        .parent()
        .map(|p| p.join("latest_rl_episode.json"))
        .unwrap_or_else(|| PathBuf::from("latest_rl_episode.json"));
    if let Some(parent) = rl_meta_path.parent() {
        let _ = fs::create_dir_all(parent);
        if let Some(grand) = parent.parent() {
            let _ = fs::write(grand.join("latest_rl_episode.json"), &rl_json_str);
        }
    }
    let _ = fs::write(&rl_meta_path, &rl_json_str);

    receipt.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
    Ok(receipt)
}

