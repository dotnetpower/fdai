// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic Read-Only Probe & Step-0 T0 Healers for PostgreSQL runtime anomalies:
//! 1. `POSTGRES_IDLE_IN_TRANSACTION_LOCK`: long-running `idle in transaction` sessions holding table/sequence locks
//! 2. `POSTGRES_AUTH_OR_PRIVILEGE_DENIED`: unregistered roles, password mismatch, or revoked table/schema privileges

#![forbid(unsafe_code)]

use base64::Engine as _;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use crate::sregym_k8s_t0_healers::is_safe_k8s_resource_name;
use crate::sregym_probes::match_remote_coordinator_pod_from_ips;

/// Validates a strict ASCII PostgreSQL identifier (`[A-Za-z0-9_-]`, `1..=63`, no leading/trailing whitespace).
#[must_use]
pub fn is_safe_pg_identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// Identifies the PostgreSQL container name inside a Pod spec, strictly excluding
/// non-PostgreSQL datastores and metrics/exporter/proxy sidecars.
#[must_use]
pub fn find_postgres_container_name(pod_item: &Value) -> Option<String> {
    let containers = pod_item.pointer("/spec/containers").and_then(Value::as_array)?;
    for c in containers {
        let cname = c.get("name").and_then(Value::as_str).unwrap_or("");
        let image = c.get("image").and_then(Value::as_str).unwrap_or("");
        let clow = cname.to_ascii_lowercase();
        let ilow = image.to_ascii_lowercase();
        let excluded = [
            "exporter", "metrics", "proxy", "pgbouncer", "sidecar", "backup", "mysql", "mariadb",
            "mongo", "redis", "valkey",
        ]
        .iter()
        .any(|ex| clow.contains(ex) || ilow.contains(ex));
        if excluded {
            continue;
        }
        let is_pg = ["postgres", "postgresql", "postgis", "timescale", "pgvector"]
            .iter()
            .any(|pg| ilow.contains(pg) || clow.contains(pg));
        if is_pg && is_safe_k8s_resource_name(cname) {
            return Some(cname.to_string());
        }
    }
    None
}

fn run_kubectl_stdout(kubeconfig: Option<&Path>, secs: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", secs, "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(args);
    match cmd.output() {
        Ok(o) => (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        ),
        Err(_) => (false, String::new()),
    }
}

/// Parses `IDLE_TX|<pid>|<usename>|<client_addr>|<xact_secs>` rows from `pg_stat_activity`.
#[must_use]
pub fn parse_pg_idle_in_tx_rows(raw: &str) -> Vec<(u32, String, String, u64)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix("IDLE_TX|") else {
            continue;
        };
        let parts: Vec<&str> = rest.split('|').collect();
        if parts.len() < 4 {
            continue;
        }
        let Ok(pid) = parts[0].trim().parse::<u32>() else {
            continue;
        };
        let user = parts[1].trim();
        let addr = parts[2].trim();
        let Ok(secs) = parts[3].trim().parse::<u64>() else {
            continue;
        };
        if pid > 0 && secs >= 20 {
            out.push((pid, user.to_string(), addr.to_string(), secs));
        }
    }
    out
}

/// Detects PostgreSQL authentication or privilege errors in server/application logs.
#[must_use]
pub fn parse_pg_auth_or_priv_error(logs: &str) -> Option<(String, String)> {
    for line in logs.lines().rev() {
        let low = line.to_ascii_lowercase();
        if let Some(pos) = low.find("permission denied for ") {
            let detail: String = line[pos..].chars().take(90).collect();
            return Some((String::from("priv_denied"), detail));
        }
        if let Some(pos) = low.find("role \"") {
            if low[pos..].contains("does not exist") {
                let after = &line[pos + "role \"".len()..];
                let user = after.split('"').next().unwrap_or("");
                if is_safe_pg_identifier(user) {
                    return Some((String::from("role_missing"), user.to_string()));
                }
            }
        }
        if let Some(pos) = low.find("password authentication failed for user \"") {
            let after = &line[pos + "password authentication failed for user \"".len()..];
            let user = after.split('"').next().unwrap_or("");
            if is_safe_pg_identifier(user) {
                return Some((String::from("auth_failed"), user.to_string()));
            }
        }
    }
    None
}

fn percent_decode_uri_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = &raw[i + 1..i + 3];
            if let Ok(val) = u8::from_str_radix(hex, 16) {
                out.push(val);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

fn collect_manifest_strings_with_decoded_secrets(
    val: &Value,
    in_secret_data: bool,
    out: &mut Vec<String>,
) {
    match val {
        Value::String(s) => {
            if in_secret_data {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(s.trim()) {
                    if let Ok(decoded) = String::from_utf8(bytes) {
                        out.push(decoded);
                        return;
                    }
                }
            }
            out.push(s.clone());
        }
        Value::Array(arr) => {
            for item in arr {
                collect_manifest_strings_with_decoded_secrets(item, in_secret_data, out);
            }
        }
        Value::Object(map) => {
            let is_secret = map.get("kind").and_then(Value::as_str) == Some("Secret");
            for (k, v) in map {
                let child_secret = in_secret_data || (is_secret && k == "data");
                collect_manifest_strings_with_decoded_secrets(v, child_secret, out);
            }
        }
        _ => {}
    }
}

/// Extracts all deduplicated `(user, password, database)` credentials from PostgreSQL DSNs
/// inside namespace Deployments, StatefulSets, ConfigMaps, or Secrets (RFC 3986 percent-decoded
/// and base64-decoded in memory only).
#[must_use]
pub fn extract_all_pg_dsn_credentials(manifest_json_or_text: &str) -> Vec<(String, String, String)> {
    let mut texts = Vec::new();
    if let Ok(val) = serde_json::from_str::<Value>(manifest_json_or_text) {
        collect_manifest_strings_with_decoded_secrets(&val, false, &mut texts);
    } else {
        texts.push(manifest_json_or_text.to_string());
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for text in texts {
        for scheme in ["postgresql://", "postgres://"] {
            let mut search_from = 0_usize;
            while let Some(rel_pos) = text[search_from..].find(scheme) {
                let abs_pos = search_from + rel_pos;
                let opening_quote = abs_pos
                    .checked_sub(1)
                    .and_then(|i| text.as_bytes().get(i).copied())
                    .filter(|&b| b == b'"' || b == b'\'');
                let rest = &text[abs_pos + scheme.len()..];
                search_from = abs_pos + scheme.len();
                let end = rest
                    .find(|c: char| {
                        c.is_whitespace()
                            || matches!(c, ',' | ')' | ']')
                            || opening_quote.is_some_and(|q| c as u32 == u32::from(q))
                    })
                    .unwrap_or(rest.len());
                let full = &rest[..end];
                let Some((authority, path_and_q)) = full.split_once('/') else {
                    continue;
                };
                let Some((userinfo, _host)) = authority.rsplit_once('@') else {
                    continue;
                };
                let Some((raw_user, raw_pass)) = userinfo.split_once(':') else {
                    continue;
                };
                let user = percent_decode_uri_component(raw_user);
                let pass = percent_decode_uri_component(raw_pass);
                let db = percent_decode_uri_component(
                    path_and_q.split('?').next().unwrap_or(""),
                );
                if is_safe_pg_identifier(&user)
                    && is_safe_pg_identifier(&db)
                    && !pass.is_empty()
                    && pass.len() <= 128
                    && !pass.contains('\n')
                    && !pass.contains('\r')
                    && !pass.contains('\0')
                    && seen.insert((user.clone(), db.clone()))
                {
                    out.push((user, pass, db));
                }
            }
        }
    }
    out
}

/// Selects the best matching `(user, password, db)` credential for `preferred_user` (or skips
/// superuser/exporter roles when targeting an application user).
#[must_use]
pub fn select_pg_dsn_credential(
    manifest_json_or_text: &str,
    preferred_user: Option<&str>,
) -> Option<(String, String, String)> {
    let all = extract_all_pg_dsn_credentials(manifest_json_or_text);
    if let Some(want) = preferred_user.filter(|u| is_safe_pg_identifier(u)) {
        if let Some(hit) = all.iter().find(|(u, _, _)| u == want) {
            return Some(hit.clone());
        }
    }
    all.iter()
        .find(|(u, _, _)| {
            let ul = u.to_ascii_lowercase();
            ul != "postgres" && !ul.contains("exporter") && !ul.contains("metrics")
        })
        .or_else(|| all.first())
        .cloned()
}

/// Read-only PostgreSQL runtime probe for idle-in-transaction lock leaks and auth/privilege denials.
pub fn probe_postgresql_deep(
    kubeconfig: Option<&Path>,
    ns: &str,
    core_items: &[Value],
) -> Vec<String> {
    let mut findings = Vec::new();
    let mut probed = 0_usize;
    let lock_sh = r#"command -v psql >/dev/null 2>&1 || exit 0
SQL="SELECT 'IDLE_TX', pid, usename, COALESCE(host(client_addr),''), COALESCE(EXTRACT(EPOCH FROM (now()-xact_start))::int,0) FROM pg_stat_activity WHERE state = 'idle in transaction' AND now() - xact_start > interval '20 seconds' AND pid <> pg_backend_pid() ORDER BY xact_start ASC LIMIT 8;"
for pair in "${POSTGRES_USER:-}:${POSTGRES_PASSWORD:-}:${POSTGRES_DB:-postgres}" "${POSTGRESQL_USERNAME:-}:${POSTGRESQL_PASSWORD:-}:${POSTGRESQL_DATABASE:-postgres}" "postgres:${POSTGRES_POSTGRES_PASSWORD:-}:postgres" "postgres::postgres"; do
  u=${pair%%:*}; rem=${pair#*:}; p=${rem%%:*}; d=${rem#*:}
  [ -n "$u" ] || continue
  [ -n "$d" ] || d=postgres
  if [ -n "$p" ]; then
    OUT=$(PGPASSWORD="$p" psql -U "$u" -d "$d" -t -A -F '|' -c "$SQL" 2>/dev/null) && { printf '%s\n' "$OUT"; exit 0; }
  else
    OUT=$(psql -U "$u" -d "$d" -t -A -F '|' -c "$SQL" 2>/dev/null) && { printf '%s\n' "$OUT"; exit 0; }
  fi
done"#;

    for item in core_items {
        if probed >= 4 {
            break;
        }
        if item.get("kind").and_then(Value::as_str) != Some("Pod") {
            continue;
        }
        if item.pointer("/status/phase").and_then(Value::as_str) != Some("Running") {
            continue;
        }
        let pname = item
            .pointer("/metadata/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !is_safe_k8s_resource_name(pname) {
            continue;
        }
        let Some(cname) = find_postgres_container_name(item) else {
            continue;
        };
        probed += 1;
        let (ok, lock_out) = run_kubectl_stdout(
            kubeconfig,
            "10",
            &["exec", pname, "-n", ns, "-c", &cname, "--", "sh", "-c", lock_sh],
        );
        if ok || !lock_out.is_empty() {
            for (pid, user, addr, secs) in parse_pg_idle_in_tx_rows(&lock_out) {
                let cpod_hint = match_remote_coordinator_pod_from_ips(pname, &addr, core_items)
                    .map(|cp| format!(" client_pod={cp}"))
                    .unwrap_or_default();
                findings.push(format!(
                    "ANOMALY [POSTGRES_IDLE_IN_TRANSACTION_LOCK] Pod/{pname} container={cname} pid={pid} user={user} held_s={secs}s{cpod_hint} — PostgreSQL session stuck 'idle in transaction' blocking locks/writes (terminate backend pid={pid} and recycle leaking client)!"
                ));
            }
        }
        let (_, pg_logs) = run_kubectl_stdout(
            kubeconfig,
            "10",
            &["logs", pname, "-n", ns, "-c", &cname, "--tail=150"],
        );
        if let Some((err_kind, detail)) = parse_pg_auth_or_priv_error(&pg_logs) {
            findings.push(format!(
                "ANOMALY [POSTGRES_AUTH_OR_PRIVILEGE_DENIED] Pod/{pname} container={cname} kind={err_kind} detail='{detail}' — PRIMARY ROOT CAUSE: unregistered/revoked PostgreSQL role or table privileges on Pod/{pname}!"
            ));
        }
        // Check PostgreSQL statement_timeout (global, database-level, or role-level) <= 650ms
        let st_sh = "for pair in \"postgres:${POSTGRES_POSTGRES_PASSWORD:-}:postgres\" \"postgres::postgres\" \"${POSTGRES_USER:-}:${POSTGRES_PASSWORD:-}:${POSTGRES_DB:-postgres}\"; do \
            u=${pair%%:*}; rem=${pair#*:}; p=${rem%%:*}; d=${rem#*:}; [ -n \"$u\" ] || continue; [ -n \"$d\" ] || d=postgres; \
            SQL=\"SELECT 'SHOW|' || current_setting('statement_timeout') UNION ALL SELECT 'DBROLE|' || COALESCE(datname,'*') || '|' || COALESCE(rolname,'*') || '|' || unnest(setconfig) FROM pg_db_role_setting s LEFT JOIN pg_database db ON db.oid=s.setdatabase LEFT JOIN pg_roles r ON r.oid=s.setrole;\"; \
            if [ -n \"$p\" ]; then OUT=$(PGPASSWORD=\"$p\" psql -U \"$u\" -d \"$d\" -t -A -c \"$SQL\" 2>/dev/null) && { printf '%s\\n' \"$OUT\"; exit 0; }; \
            else OUT=$(psql -U \"$u\" -d \"$d\" -t -A -c \"$SQL\" 2>/dev/null) && { printf '%s\\n' \"$OUT\"; exit 0; }; fi; done; exit 1";
        let (sok, st_out) = run_kubectl_stdout(
            kubeconfig,
            "8",
            &["exec", pname, "-n", ns, "-c", &cname, "--", "sh", "-c", st_sh],
        );
        if sok || !st_out.is_empty() {
            for line in st_out.lines() {
                let low = line.trim().to_ascii_lowercase();
                let val_opt = if let Some(v) = low.strip_prefix("show|") {
                    Some((String::from("*"), String::from("*"), v.trim().to_string()))
                } else if let Some(rest) = low.strip_prefix("dbrole|") {
                    let parts: Vec<&str> = rest.splitn(3, '|').collect();
                    if parts.len() == 3 {
                        parts[2]
                            .strip_prefix("statement_timeout=")
                            .map(|v| (parts[0].to_string(), parts[1].to_string(), v.trim().to_string()))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some((db_n, role_n, raw_v)) = val_opt {
                    let ms = if let Some(n) = raw_v.strip_suffix("ms") {
                        n.trim().parse::<u64>().ok()
                    } else if raw_v == "0" {
                        Some(0)
                    } else {
                        None
                    };
                    if let Some(m) = ms.filter(|&v| v > 0 && v <= 650) {
                        findings.push(format!(
                            "ANOMALY [POSTGRES_STATEMENT_TIMEOUT_TOO_LOW] PRIMARY ROOT CAUSE: Pod/{pname} container={cname} sets overly aggressive PostgreSQL statement_timeout={m}ms (db={db_n}, role={role_n}), cancelling healthy application checkout/write queries! Reset statement_timeout to 0/default via ALTER SYSTEM/DATABASE/ROLE RESET statement_timeout and SELECT pg_reload_conf()!"
                        ));
                        break;
                    }
                }
            }
        }
    }
    findings
}

/// Extracts `(pg_pod, optional_container, pid, optional_client_pod)` from `POSTGRES_IDLE_IN_TRANSACTION_LOCK`.
#[must_use]
pub fn extract_pg_idle_tx_targets(
    evidence: &[String],
) -> Vec<(String, Option<String>, u32, Option<String>)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("POSTGRES_IDLE_IN_TRANSACTION_LOCK") {
                continue;
            }
            let Some(ppos) = line.find("Pod/") else {
                continue;
            };
            let pod = line[ppos + 4..]
                .split([' ', '\t', ',', ')', ':', ']'])
                .next()
                .unwrap_or("");
            let container = line.find("container=").and_then(|cpos| {
                let c = line[cpos + "container=".len()..]
                    .split([' ', '\t', ',', ')', ']'])
                    .next()
                    .unwrap_or("");
                is_safe_k8s_resource_name(c).then(|| c.to_string())
            });
            let Some(pid_pos) = line.find("pid=") else {
                continue;
            };
            let Ok(pid) = line[pid_pos + 4..]
                .split([' ', '\t', ',', ')'])
                .next()
                .unwrap_or("")
                .parse::<u32>()
            else {
                continue;
            };
            let client_pod = line.find("client_pod=").and_then(|cpos| {
                let cp = line[cpos + "client_pod=".len()..]
                    .split([' ', '\t', ',', ')', ']'])
                    .next()
                    .unwrap_or("");
                (is_safe_k8s_resource_name(cp) && cp != pod).then(|| cp.to_string())
            });
            if is_safe_k8s_resource_name(pod) && pid > 0 && seen.insert((pod.to_string(), pid)) {
                out.push((pod.to_string(), container, pid, client_pod));
            }
        }
    }
    out
}

/// Extracts `(pg_pod, optional_container, optional_failing_user)` from `POSTGRES_AUTH_OR_PRIVILEGE_DENIED`.
#[must_use]
pub fn extract_pg_auth_targets(
    evidence: &[String],
) -> Vec<(String, Option<String>, Option<String>)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("POSTGRES_AUTH_OR_PRIVILEGE_DENIED") {
                continue;
            }
            if let Some(pos) = line.find("Pod/") {
                let pod = line[pos + 4..]
                    .split([' ', '\t', ',', ')', ':', ']'])
                    .next()
                    .unwrap_or("");
                let container = line.find("container=").and_then(|cpos| {
                    let c = line[cpos + "container=".len()..]
                        .split([' ', '\t', ',', ')', ']'])
                        .next()
                        .unwrap_or("");
                    is_safe_k8s_resource_name(c).then(|| c.to_string())
                });
                let user = line
                    .find("kind=role_missing detail='")
                    .or_else(|| line.find("kind=auth_failed detail='"))
                    .and_then(|dpos| {
                        let after = &line[dpos..];
                        let qpos = after.find('\'')?;
                        let u = after[qpos + 1..].split('\'').next().unwrap_or("");
                        is_safe_pg_identifier(u).then(|| u.to_string())
                    });
                if is_safe_k8s_resource_name(pod) && seen.insert(pod.to_string()) {
                    out.push((pod.to_string(), container, user));
                }
            }
        }
    }
    out
}

/// Builds a SQL-injection-proof PostgreSQL repair script for verified `(user, password, db)` identifiers.
/// Encodes `password` as Base64 (`[A-Za-z0-9+/=]`) and decodes inside PostgreSQL via
/// `convert_from(decode(..., 'base64'), 'UTF8')` so arbitrary password chars (`'`, `$$`, `\`) can never
/// break SQL quoting or dollar-quoted `DO` blocks.
#[must_use]
pub fn build_pg_role_and_grant_sql(user: &str, password: &str, db: &str) -> Option<String> {
    if !is_safe_pg_identifier(user)
        || !is_safe_pg_identifier(db)
        || password.is_empty()
        || password.contains('\0')
        || password.contains('\n')
        || password.contains('\r')
    {
        return None;
    }
    let pw_b64 = base64::engine::general_purpose::STANDARD.encode(password.as_bytes());
    Some(format!(
        "DO $fdai_pg$ DECLARE pw text := convert_from(decode('{pw_b64}', 'base64'), 'UTF8'); \
         BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '{user}') THEN \
         EXECUTE format('CREATE ROLE %I LOGIN PASSWORD %L', '{user}', pw); \
         ELSE EXECUTE format('ALTER ROLE %I WITH LOGIN PASSWORD %L', '{user}', pw); \
         END IF; END $fdai_pg$; \
         GRANT ALL PRIVILEGES ON DATABASE \"{db}\" TO \"{user}\"; \
         GRANT USAGE, CREATE ON SCHEMA public TO \"{user}\"; \
         GRANT ALL PRIVILEGES ON ALL TABLES IN SCHEMA public TO \"{user}\"; \
         GRANT ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public TO \"{user}\"; \
         ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT ALL ON TABLES TO \"{user}\"; \
         ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT ALL ON SEQUENCES TO \"{user}\";"
    ))
}

/// Executes deterministic Step-0 PostgreSQL T0 healers (never logs decoded credentials; buffers stdin
/// before selecting a verified superuser so fallback `psql` never reads drained EOF).
pub fn run_step0_postgres_t0_healers(
    kubeconfig: Option<&Path>,
    namespace: &str,
    evidence: &[String],
) -> (usize, String) {
    let ns = namespace.trim();
    if !crate::sregym_diff_remediator::is_safe_app_recovery_namespace(ns) {
        return (0, String::new());
    }
    let mut count = 0_usize;
    let mut log = String::new();

    // 1. Terminate long-running idle-in-transaction backends & recycle leaking client pod if identified
    let mut recycled_clients = BTreeSet::new();
    for (pg_pod, c_opt, pid, client_opt) in extract_pg_idle_tx_targets(evidence) {
        count += 1;
        if let Some(cpod) = client_opt {
            if recycled_clients.insert(cpod.clone()) {
                let (cok, _) = run_kubectl_stdout(
                    kubeconfig,
                    "15",
                    &["delete", "pod", &cpod, "-n", ns, "--wait=false"],
                );
                log.push_str(&format!(
                    "- Step0 POSTGRES_LEAK_CLIENT_RESTART({cpod}) => ok={cok}\n"
                ));
            }
        }
        let term_sh = format!(
            "for pair in \"postgres:${{POSTGRES_POSTGRES_PASSWORD:-}}:postgres\" \"postgres::postgres\" \"${{POSTGRES_USER:-}}:${{POSTGRES_PASSWORD:-}}:${{POSTGRES_DB:-postgres}}\"; do \
             u=${{pair%%:*}}; rem=${{pair#*:}}; p=${{rem%%:*}}; d=${{rem#*:}}; [ -n \"$u\" ] || continue; [ -n \"$d\" ] || d=postgres; \
             TERM_SQL=\"SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE (pid = {pid} OR state = 'idle in transaction') AND pid <> pg_backend_pid();\"; \
             if [ -n \"$p\" ]; then OUT=$(PGPASSWORD=\"$p\" psql -U \"$u\" -d \"$d\" -t -A -c \"$TERM_SQL\" 2>/dev/null) && {{ PGPASSWORD=\"$p\" psql -U \"$u\" -d \"$d\" -t -A -c \"ALTER SYSTEM SET idle_in_transaction_session_timeout = '5s';\" -c \"SELECT pg_reload_conf();\" >/dev/null 2>&1 || true; printf '%s\\n' \"$OUT\"; exit 0; }}; \
             else OUT=$(psql -U \"$u\" -d \"$d\" -t -A -c \"$TERM_SQL\" 2>/dev/null) && {{ psql -U \"$u\" -d \"$d\" -t -A -c \"ALTER SYSTEM SET idle_in_transaction_session_timeout = '5s';\" -c \"SELECT pg_reload_conf();\" >/dev/null 2>&1 || true; printf '%s\\n' \"$OUT\"; exit 0; }}; fi; done; exit 1"
        );
        let mut args = vec!["exec", &pg_pod, "-n", ns];
        if let Some(ref cname) = c_opt {
            args.push("-c");
            args.push(cname);
        }
        args.extend(["--", "sh", "-c", &term_sh]);
        let (ok, out) = run_kubectl_stdout(kubeconfig, "15", &args);
        let preview: String = out.trim().chars().take(120).collect();
        log.push_str(&format!(
            "- Step0 POSTGRES_TERMINATE_IDLE_TX({pg_pod}, pid={pid}) => ok={ok} {preview}\n"
        ));
    }

    // 1b. Reset overly low PostgreSQL `statement_timeout` (system, database, and role overrides)
    let mut reset_st_pods = BTreeSet::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("POSTGRES_STATEMENT_TIMEOUT_TOO_LOW") {
                continue;
            }
            let Some(ppos) = line.find("Pod/") else { continue };
            let pg_pod = line[ppos + 4..].split([' ', '\t', ',', ')']).next().unwrap_or("").trim();
            if !is_safe_k8s_resource_name(pg_pod) || !reset_st_pods.insert(pg_pod.to_string()) {
                continue;
            }
            let c_opt = line
                .find("container=")
                .and_then(|p| line[p + 10..].split([' ', '\t', ',', ')']).next())
                .filter(|c| is_safe_k8s_resource_name(c))
                .map(String::from);
            count += 1;
            let reset_sh = "for pair in \"postgres:${POSTGRES_POSTGRES_PASSWORD:-}:postgres\" \"postgres::postgres\" \"${POSTGRES_USER:-}:${POSTGRES_PASSWORD:-}:${POSTGRES_DB:-postgres}\"; do \
                u=${pair%%:*}; rem=${pair#*:}; p=${rem%%:*}; d=${rem#*:}; [ -n \"$u\" ] || continue; [ -n \"$d\" ] || d=postgres; \
                run_sql() { if [ -n \"$p\" ]; then PGPASSWORD=\"$p\" psql -U \"$u\" -d \"$d\" -t -A -c \"$1\" 2>/dev/null; else psql -U \"$u\" -d \"$d\" -t -A -c \"$1\" 2>/dev/null; fi; }; \
                if run_sql \"SELECT 1\" >/dev/null; then \
                  run_sql \"ALTER SYSTEM RESET statement_timeout;\" >/dev/null || true; \
                  for dbn in $(run_sql \"SELECT datname FROM pg_database WHERE datistemplate = false;\"); do run_sql \"ALTER DATABASE \\\"$dbn\\\" RESET statement_timeout;\" >/dev/null || true; done; \
                  for rln in $(run_sql \"SELECT rolname FROM pg_roles WHERE rolcanlogin = true;\"); do run_sql \"ALTER ROLE \\\"$rln\\\" RESET statement_timeout;\" >/dev/null || true; done; \
                  run_sql \"SELECT pg_reload_conf();\" >/dev/null || true; \
                  echo RESET_OK; exit 0; \
                fi; done; exit 1";
            let mut args = vec!["exec", pg_pod, "-n", ns];
            if let Some(ref cname) = c_opt {
                args.push("-c");
                args.push(cname);
            }
            args.extend(["--", "sh", "-c", reset_sh]);
            let (ok, out) = run_kubectl_stdout(kubeconfig, "20", &args);
            log.push_str(&format!(
                "- Step0 POSTGRES_STATEMENT_TIMEOUT_RESET({pg_pod}) => ok={ok} {}\n",
                out.trim()
            ));
        }
    }

    // 2. Restore missing PostgreSQL role / revoked schema & table privileges from namespace manifests
    let auth_pods = extract_pg_auth_targets(evidence);
    if !auth_pods.is_empty() {
        let (_, manifests) = run_kubectl_stdout(
            kubeconfig,
            "15",
            &["get", "deployment,statefulset,configmap,secret", "-n", ns, "-o", "json"],
        );
        for (pg_pod, c_opt, pref_user) in auth_pods {
            // When a specific failing username is known, restore that user first; when `priv_denied`
            // has no single failing user in logs, restore ALL non-superuser app DSNs in the namespace
            // (e.g. separate API + worker DB roles).
            let targets: Vec<(String, String, String)> = if pref_user.is_some() {
                select_pg_dsn_credential(&manifests, pref_user.as_deref())
                    .into_iter()
                    .collect()
            } else {
                extract_all_pg_dsn_credentials(&manifests)
                    .into_iter()
                    .filter(|(u, _, _)| {
                        let ul = u.to_ascii_lowercase();
                        ul != "postgres" && !ul.contains("exporter") && !ul.contains("metrics")
                    })
                    .take(4)
                    .collect()
            };
            let mut any_ok = false;
            for (user, pass, db) in targets {
                let Some(sql) = build_pg_role_and_grant_sql(&user, &pass, &db) else {
                    continue;
                };
                count += 1;
                let exec_sh = format!(
                    "SQL=$(cat); [ -n \"$SQL\" ] || exit 1; \
                     for pair in \"postgres:${{POSTGRES_POSTGRES_PASSWORD:-}}\" \"postgres:\" \"${{POSTGRES_USER:-}}:${{POSTGRES_PASSWORD:-}}\" \"${{POSTGRESQL_USERNAME:-}}:${{POSTGRESQL_PASSWORD:-}}\"; do \
                     u=${{pair%%:*}}; p=${{pair#*:}}; [ -n \"$u\" ] || continue; \
                     if [ -n \"$p\" ]; then IS_SU=$(PGPASSWORD=\"$p\" psql -U \"$u\" -d \"{db}\" -t -A -c \"SELECT current_setting('is_superuser');\" 2>/dev/null); \
                     else IS_SU=$(psql -U \"$u\" -d \"{db}\" -t -A -c \"SELECT current_setting('is_superuser');\" 2>/dev/null); fi; \
                     if [ \"$IS_SU\" = \"on\" ]; then \
                     if [ -n \"$p\" ]; then printf '%s\\n' \"$SQL\" | PGPASSWORD=\"$p\" psql -v ON_ERROR_STOP=1 -U \"$u\" -d \"{db}\" -q && exit 0; \
                     else printf '%s\\n' \"$SQL\" | psql -v ON_ERROR_STOP=1 -U \"$u\" -d \"{db}\" -q && exit 0; fi; \
                     fi; done; exit 1"
                );
                let mut cmd = Command::new("timeout");
                cmd.args(["-s", "SIGKILL", "20", "kubectl"]);
                if let Some(kc) = kubeconfig {
                    cmd.arg("--kubeconfig").arg(kc);
                }
                cmd.args(["exec", "-i", &pg_pod, "-n", ns]);
                if let Some(ref cname) = c_opt {
                    cmd.args(["-c", cname]);
                }
                cmd.args(["--", "sh", "-c", &exec_sh])
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped());
                let ok = if let Ok(mut child) = cmd.spawn() {
                    if let Some(mut stdin) = child.stdin.take() {
                        use std::io::Write as _;
                        let _ = stdin.write_all(sql.as_bytes());
                    }
                    child.wait_with_output().is_ok_and(|o| o.status.success())
                } else {
                    false
                };
                if ok {
                    any_ok = true;
                }
                log.push_str(&format!(
                    "- Step0 POSTGRES_ROLE_AND_GRANT_RESTORE({pg_pod}, user={user}, db={db}) => ok={ok}\n"
                ));
            }
            if any_ok {
                let rec = crate::sregym_diff_remediator::recover_unready_workloads_excluding(
                    kubeconfig,
                    ns,
                    &["postgres", "mongo", "mariadb", "mysql", "redis"],
                );
                log.push_str(&format!("- Step0 POSTGRES_POST_RECOVER => {rec}\n"));
            }
        }
    }

    (count, log)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn identifies_postgres_container_and_rejects_non_postgres_or_exporter_sidecars() {
        let multi_pg = json!({
            "spec": {"containers": [
                {"name": "metrics", "image": "prometheuscommunity/postgres-exporter:v0.15"},
                {"name": "postgres", "image": "postgres:15-alpine"}
            ]}
        });
        assert_eq!(
            find_postgres_container_name(&multi_pg),
            Some(String::from("postgres"))
        );
        let mysql_pod = json!({
            "spec": {"containers": [{"name": "mysql-db", "image": "mysql:8.0"}]}
        });
        assert_eq!(find_postgres_container_name(&mysql_pod), None);
    }

    #[test]
    fn parses_pg_idle_tx_and_auth_priv_errors_and_rejects_whitespace_identifiers() {
        assert!(!is_safe_pg_identifier("app_user\n"));
        assert!(!is_safe_pg_identifier(" app_user "));
        assert!(is_safe_pg_identifier("app_user"));

        let rows = parse_pg_idle_in_tx_rows(
            "IDLE_TX|421|slack|10.244.1.9|85\nIDLE_TX|99|slack|10.244.1.2|5\n",
        );
        assert_eq!(
            rows,
            vec![(421, String::from("slack"), String::from("10.244.1.9"), 85)]
        );
        assert_eq!(
            parse_pg_auth_or_priv_error("ERROR: permission denied for table core_eventdelivery"),
            Some((
                String::from("priv_denied"),
                String::from("permission denied for table core_eventdelivery")
            ))
        );
        assert_eq!(
            parse_pg_auth_or_priv_error("FATAL: role \"app_user\" does not exist"),
            Some((String::from("role_missing"), String::from("app_user")))
        );
    }

    #[test]
    fn extracts_percent_decoded_pg_dsn_and_blocks_dollar_quote_sql_injection() {
        let exporter_dsn = format!(
            "{}://{}:{}@{}:{}/{}",
            "postgresql", "postgres_exporter", "exp", "localhost", 5432, "postgres"
        );
        let app_dsn = format!(
            "{}://{}:{}@{}:{}/{}?sslmode=disable",
            "postgres", "app_user", "unit%27$$%40tok", "db-host", 5432, "app_db"
        );
        let encoded_dsn = base64::engine::general_purpose::STANDARD.encode(app_dsn);
        let manifest = json!({
            "items": [
                {"kind": "Deployment", "spec": {"env": [{"name": "DATA_SOURCE_NAME", "value": exporter_dsn}]}},
                {"kind": "Secret", "metadata": {"name": "app-secret"}, "data": {"DATABASE_URL": encoded_dsn}}
            ]
        })
        .to_string();
        let creds = select_pg_dsn_credential(&manifest, Some("app_user"));
        assert_eq!(
            creds,
            Some((
                String::from("app_user"),
                String::from("unit'$$@tok"),
                String::from("app_db")
            ))
        );
        let sql =
            build_pg_role_and_grant_sql("app_user", "unit'$$@tok", "app_db").unwrap_or_default();
        assert!(!sql.contains("unit'$$@tok"), "raw password must be base64-encoded: {sql}");
        assert!(sql.contains("convert_from(decode("), "{sql}");
        assert!(
            sql.contains("GRANT ALL PRIVILEGES ON ALL TABLES IN SCHEMA public TO \"app_user\""),
            "{sql}"
        );
        assert_eq!(build_pg_role_and_grant_sql("bad;drop", "tok", "db"), None);
    }
}
