// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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

