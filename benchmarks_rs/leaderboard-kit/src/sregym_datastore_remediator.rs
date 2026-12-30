// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Smart feature-flag consumer restart guard & MongoDB authentication T0 remediator.
//!
//! 1. Prevents blind restarts of healthy Ready JVM/Kafka consumers after `flagd` updates
//!    (avoiding cold-start `HighRequestLatency` and `MessageConsumerLag` spikes).
//! 2. Deterministically repairs unregistered/revoked MongoDB application users when live
//!    MongoDB pod logs confirm client authentication failures (`MONGODB_AUTH_REQUIRED`).

#![forbid(unsafe_code)]

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// Returns `true` only when a consumer workload is unhealthy and genuinely needs a restart.
/// Healthy Ready workloads (`ready >= desired && restarts < 3` and healthy status) return `false`
/// so `flagd` gRPC updates converge without JVM/broker cold-start latency spikes.
#[must_use]
pub fn should_restart_flagd_consumer_workload(
    ready_replicas: i64,
    desired_replicas: i64,
    restart_count: i64,
    status_reason: &str,
) -> bool {
    if desired_replicas > 0 && ready_replicas < desired_replicas {
        return true;
    }
    if restart_count >= 3 {
        return true;
    }
    let low = status_reason.to_ascii_lowercase();
    [
        "crashloop",
        "oom",
        "error",
        "failed",
        "pending",
        "evicted",
        "backoff",
        "unhealthy",
        "progressdeadline",
        "minimumreplicasunavailable",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

/// Validates a MongoDB database, user, or pod identifier (strictly ASCII `[A-Za-z0-9_-]`, `1..=64`).
#[must_use]
pub fn is_safe_mongo_identifier(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && t.len() <= 64
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Extracts deduplicated MongoDB pod names from `MONGODB_AUTH_REQUIRED` anomaly evidence.
#[must_use]
pub fn extract_mongodb_auth_targets(evidence: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in evidence {
        for line in item.lines() {
            if !line.contains("MONGODB_AUTH_REQUIRED") {
                continue;
            }
            let Some(pos) = line.find("Pod/") else {
                continue;
            };
            let pod = line[pos + 4..]
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | ':' | ']' | '!'))
                .next()
                .unwrap_or("")
                .trim();
            if is_safe_mongo_identifier(pod) && seen.insert(pod.to_string()) {
                out.push(pod.to_string());
            }
        }
    }
    out
}

/// Parses failing client `(username, db_name)` from MongoDB server/app logs, supporting both
/// MongoDB 4.4+ structured JSON logs (`attr.principalName` / `attr.authenticationDatabase`) and
/// legacy plain-text SCRAM / `UserNotFound` log lines.
#[must_use]
pub fn parse_mongodb_failed_auth_principal(logs: &str) -> Option<(String, String)> {
    for line in logs.lines().rev() {
        let trimmed = line.trim();
        // Priority 1: MongoDB 4.4+ structured JSON logs
        if trimmed.starts_with('{') {
            if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                let u = v
                    .pointer("/attr/principalName")
                    .or_else(|| v.pointer("/attr/user"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let db = v
                    .pointer("/attr/authenticationDatabase")
                    .or_else(|| v.pointer("/attr/db"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if is_safe_mongo_identifier(u) && is_safe_mongo_identifier(db) {
                    return Some((u.to_string(), db.to_string()));
                }
            }
        }
        // Priority 2: SCRAM-SHA-256 authentication failed for <user> on <db>
        if let Some(fpos) = line.find("authentication failed for ") {
            let rest = &line[fpos + "authentication failed for ".len()..];
            let mut parts = rest.split_whitespace();
            let raw_user = parts
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '\\'));
            if parts.next() == Some("on") {
                let raw_db = parts
                    .next()
                    .unwrap_or("")
                    .trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '.' | '}' | '\\'));
                if is_safe_mongo_identifier(raw_user) && is_safe_mongo_identifier(raw_db) {
                    return Some((raw_user.to_string(), raw_db.to_string()));
                }
            }
        }
        // Priority 3: Could not find user "<user>" for db "<db>" (plain or JSON-escaped)
        if let Some(upos) = line.find("Could not find user ") {
            let rest = &line[upos + "Could not find user ".len()..];
            let raw_user = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '\\'));
            if let Some(dpos) = rest.find("for db ") {
                let raw_db = rest[dpos + "for db ".len()..]
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '.' | '}' | '\\'));
                if is_safe_mongo_identifier(raw_user) && is_safe_mongo_identifier(raw_db) {
                    return Some((raw_user.to_string(), raw_db.to_string()));
                }
            }
        }
        // Priority 4: `not authorized on <target_db> to execute command` (revoked roles on authenticated user)
        if let Some(npos) = line.find("not authorized on ") {
            let raw_db = line[npos + "not authorized on ".len()..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .split('.')
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '.' | '}' | '\\'));
            if is_safe_mongo_identifier(raw_db) {
                return Some((String::from("admin"), raw_db.to_string()));
            }
        }
    }
    None
}

/// Infers candidate target MongoDB database names (beyond `admin`) from logs and pod naming
/// (e.g. `not authorized on rate-db`, or pod `mongodb-geo-...` -> `geo-db`).
#[must_use]
pub fn infer_mongodb_target_dbs(logs: &str, mongo_pod: &str, auth_db: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_db = |cand: &str| {
        let c = cand.trim();
        if is_safe_mongo_identifier(c) && !out.iter().any(|x: &String| x == c) {
            out.push(c.to_string());
        }
    };
    for line in logs.lines().rev() {
        if let Some(npos) = line.find("not authorized on ") {
            let raw = line[npos + "not authorized on ".len()..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .split('.')
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '.' | '}' | '\\'));
            push_db(raw);
        }
    }
    let base = crate::sregym_probes::infer_workload_base_from_pod(mongo_pod);
    if let Some(svc) = base.strip_prefix("mongodb-").or_else(|| base.strip_prefix("mongo-")) {
        if is_safe_mongo_identifier(svc) {
            push_db(&format!("{svc}-db"));
            push_db(svc);
        }
    }
    push_db(auth_db);
    out
}

fn collect_json_string_leaves(val: &serde_json::Value, out: &mut Vec<String>) {
    match val {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(arr) => {
            for item in arr {
                collect_json_string_leaves(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                collect_json_string_leaves(v, out);
            }
        }
        _ => {}
    }
}

/// Extracts the configured MongoDB password for `user` from namespace ConfigMaps/Deployments
/// (e.g. `mongodb://<user>:<pass>@...` connection URIs or `"<user>":"<pass>"` / `pwd: "<pass>"`).
/// Returns `None` when no real password can be verified (never fabricates a guessed password).
#[must_use]
pub fn extract_mongodb_password_for_user(manifest_text: &str, user: &str) -> Option<String> {
    if !is_safe_mongo_identifier(user) {
        return None;
    }
    // Losslessly decode JSON payloads (`kubectl get configmap,deployment -o json`) via serde_json
    // so escaped shell/JS quotes inside ConfigMap data values are preserved without corrupting backslashes.
    let decoded_storage: String;
    let text = if let Ok(json_val) = serde_json::from_str::<serde_json::Value>(manifest_text) {
        let mut leaves = Vec::new();
        collect_json_string_leaves(&json_val, &mut leaves);
        // Also strip one shell-quote layer (`\"` -> `"`) inside decoded script leaves.
        let normalized: Vec<String> = leaves
            .into_iter()
            .map(|s| s.replace("\\\"", "\"").replace("\\'", "'").replace('\r', ""))
            .collect();
        decoded_storage = normalized.join("\n");
        decoded_storage.as_str()
    } else {
        decoded_storage = manifest_text.replace('\r', "");
        decoded_storage.as_str()
    };
    // 1. URI form: mongodb://<user>:<pass>@ or mongodb+srv://<user>:<pass>@
    for scheme in ["mongodb://", "mongodb+srv://"] {
        let needle = format!("{scheme}{user}:");
        if let Some(pos) = text.find(&needle) {
            let after = &text[pos + needle.len()..];
            if let Some(at) = after.find('@') {
                let pw = after[..at].trim();
                if !pw.is_empty() && pw.len() <= 128 && !pw.contains('\n') && !pw.contains('\r') {
                    return Some(pw.to_string());
                }
            }
        }
    }
    // 2. JS/JSON user-creation, config object, or shell env assignment containing user + pwd/password nearby
    for (idx, _) in text.match_indices(user) {
        let end = (idx + 240).min(text.len());
        let mut safe_end = end;
        while safe_end > idx && !text.is_char_boundary(safe_end) {
            safe_end -= 1;
        }
        let window = &text[idx..safe_end];
        for key in [
            "\"pwd\"",
            "'pwd'",
            "pwd:",
            "\"password\"",
            "'password'",
            "password:",
            "PWD=",
            "PASSWORD=",
        ] {
            if let Some(kp) = window.find(key) {
                let after = window[kp + key.len()..].trim_start_matches(|c: char| {
                    c.is_whitespace() || c == ':' || c == '='
                });
                let quote = after.chars().next();
                if matches!(quote, Some('"') | Some('\'')) {
                    let q = quote.unwrap_or('"');
                    if let Some(close) = after[1..].find(q) {
                        let pw = after[1..1 + close].trim();
                        if !pw.is_empty()
                            && pw.len() <= 128
                            && !pw.contains('\n')
                            && !pw.contains('\r')
                        {
                            return Some(pw.to_string());
                        }
                    }
                } else {
                    let pw = after
                        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ')' | '}'))
                        .next()
                        .unwrap_or("")
                        .trim();
                    if !pw.is_empty()
                        && pw.len() <= 128
                        && !pw.starts_with('$')
                        && !pw.contains('\n')
                        && !pw.contains('\r')
                    {
                        return Some(pw.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Builds a strictly validated, idempotent MongoDB JS script that manages `user` inside `auth_db`
/// (e.g. `admin` when authenticating against `--authenticationDatabase admin`) and grants
/// `readWrite` + `dbAdmin` across every validated `target_dbs` entry.
#[must_use]
pub fn build_mongodb_grant_eval_js_for_dbs(
    auth_db: &str,
    target_dbs: &[String],
    user: &str,
    pass: Option<&str>,
) -> Option<String> {
    let adb = auth_db.trim();
    let u = user.trim();
    if !is_safe_mongo_identifier(adb) || !is_safe_mongo_identifier(u) {
        return None;
    }
    let mut role_items = Vec::new();
    let mut seen_dbs = BTreeSet::new();
    for tdb in target_dbs.iter().map(|s| s.trim()) {
        if is_safe_mongo_identifier(tdb) && seen_dbs.insert(tdb.to_string()) {
            role_items.push(format!("{{role:'readWrite', db:'{tdb}'}}"));
            role_items.push(format!("{{role:'dbAdmin', db:'{tdb}'}}"));
        }
    }
    if seen_dbs.insert(adb.to_string()) {
        role_items.push(format!("{{role:'readWrite', db:'{adb}'}}"));
        role_items.push(format!("{{role:'dbAdmin', db:'{adb}'}}"));
    }
    let roles_arr = role_items.join(", ");
    // Grant each role inside its own try/catch so a single disallowed optional role (e.g. dbAdmin on admin)
    // never rolls back the required `readWrite` grant on the target application database.
    let grant_loop = format!(
        "var granted = 0; \
         for (var i = 0; i < roles.length; i++) {{ \
           try {{ d.grantRolesToUser('{u}', [roles[i]]); granted++; }} catch (ge) {{}} \
         }} \
         if (granted > 0) {{ print('GRANT_OK:{u}@{adb}:' + granted); }}"
    );
    let create_branch = match pass {
        Some(raw_pw) => {
            let pw = raw_pw.trim();
            if pw.is_empty() || pw.len() > 128 || pw.contains('\n') || pw.contains('\r') {
                return None;
            }
            let esc_pw = pw.replace('\\', "\\\\").replace('\'', "\\'");
            format!(
                "var created = false; \
                 try {{ d.createUser({{user:'{u}', pwd:'{esc_pw}', roles: [roles[0]]}}); created = true; }} catch (ce) {{}} \
                 {grant_loop} \
                 if (created && granted === 0) {{ print('GRANT_OK:{u}@{adb}:created'); }}"
            )
        }
        None => format!("print('MISSING_USER_NO_PASSWORD:{u}@{adb}');"),
    };
    Some(format!(
        "var d = db.getSiblingDB('{adb}'); \
         var roles = [{roles_arr}]; \
         var existing = null; \
         try {{ existing = d.getUser('{u}'); }} catch (ue) {{}} \
         if (existing) {{ \
           {grant_loop} \
         }} else {{ {create_branch} }}"
    ))
}

/// Backward-compatible single-DB helper delegating to `build_mongodb_grant_eval_js_for_dbs`.
#[must_use]
pub fn build_mongodb_grant_eval_js(
    db_name: &str,
    user: &str,
    pass: Option<&str>,
) -> Option<String> {
    build_mongodb_grant_eval_js_for_dbs(db_name, &[db_name.to_string()], user, pass)
}

/// Queries live deployment replicas, conditions, AND backing pods' max `restartCount` / container
/// failure reasons to decide whether a `flagd` consumer workload genuinely needs a restart.
#[must_use]
pub fn inspect_deployment_needs_restart(
    kubeconfig: Option<&Path>,
    namespace: &str,
    deployment_name: &str,
) -> (bool, String) {
    let mut cmd = Command::new("timeout");
    cmd.args(["-s", "SIGKILL", "12", "kubectl"]);
    if let Some(kc) = kubeconfig {
        cmd.arg("--kubeconfig").arg(kc);
    }
    cmd.args(["get", "deployment", deployment_name, "-n", namespace, "-o", "json"]);
    let Ok(out) = cmd.output() else {
        return (false, String::from("inspect_spawn_err"));
    };
    if !out.status.success() {
        return (false, format!("inspect_rc={:?}", out.status.code()));
    }
    let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) else {
        return (false, String::from("inspect_bad_json"));
    };
    let desired = val.pointer("/spec/replicas").and_then(Value::as_i64).unwrap_or(1);
    let ready = val
        .pointer("/status/readyReplicas")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let mut reason = val
        .pointer("/status/conditions")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|c| c.get("status").and_then(Value::as_str) == Some("False"))
                .and_then(|c| c.get("reason").and_then(Value::as_str))
        })
        .unwrap_or("Ready")
        .to_string();
    let mut max_restarts = 0_i64;
    if let Some(labels) = val
        .pointer("/spec/selector/matchLabels")
        .and_then(Value::as_object)
    {
        let selector: String = labels
            .iter()
            .filter_map(|(k, v)| v.as_str().map(|vs| format!("{k}={vs}")))
            .collect::<Vec<_>>()
            .join(",");
        if !selector.is_empty() {
            let mut pcmd = Command::new("timeout");
            pcmd.args(["-s", "SIGKILL", "12", "kubectl"]);
            if let Some(kc) = kubeconfig {
                pcmd.arg("--kubeconfig").arg(kc);
            }
            pcmd.args(["get", "pods", "-n", namespace, "-l", &selector, "-o", "json"]);
            if let Ok(pout) = pcmd.output() {
                if let Ok(pv) = serde_json::from_slice::<Value>(&pout.stdout) {
                    if let Some(items) = pv.get("items").and_then(Value::as_array) {
                        for pod in items {
                            if let Some(css) =
                                pod.pointer("/status/containerStatuses").and_then(Value::as_array)
                            {
                                for cs in css {
                                    let rc = cs
                                        .get("restartCount")
                                        .and_then(Value::as_i64)
                                        .unwrap_or(0);
                                    max_restarts = max_restarts.max(rc);
                                    if let Some(wr) = cs
                                        .pointer("/state/waiting/reason")
                                        .or_else(|| cs.pointer("/lastState/terminated/reason"))
                                        .and_then(Value::as_str)
                                    {
                                        if !wr.is_empty() {
                                            reason = wr.to_string();
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let needs = should_restart_flagd_consumer_workload(ready, desired, max_restarts, &reason);
    (
        needs,
        format!("ready={ready}/{desired},restarts={max_restarts},reason={reason}"),
    )
}

/// Restores unregistered/revoked MongoDB application user credentials/grants inside `mongo_pod`
/// using real credentials discovered from namespace ConfigMaps/Deployments (never fabricating
/// passwords) and restarts unready app deployments.
pub fn remediate_mongodb_auth_t0(
    kubeconfig: Option<&Path>,
    namespace: &str,
    mongo_pod: &str,
) -> (bool, String) {
    let ns = namespace.trim();
    let mp = mongo_pod.trim();
    if !crate::sregym_diff_remediator::is_safe_app_recovery_namespace(ns)
        || !is_safe_mongo_identifier(mp)
    {
        return (false, format!("rejected_unsafe_mongo_target={ns}/{mp}"));
    }
    let mut log_cmd = Command::new("timeout");
    log_cmd.args(["-s", "SIGKILL", "12", "kubectl"]);
    if let Some(kc) = kubeconfig {
        log_cmd.arg("--kubeconfig").arg(kc);
    }
    log_cmd.args(["logs", mp, "-n", ns, "--tail=120"]);
    let logs = log_cmd
        .output()
        .map(|o| {
            format!(
                "{}\n{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        })
        .unwrap_or_default();
    let Some((app_user, app_db)) = parse_mongodb_failed_auth_principal(&logs) else {
        return (false, format!("mongo_principal_not_in_logs={mp}"));
    };
    let mut cfg_cmd = Command::new("timeout");
    cfg_cmd.args(["-s", "SIGKILL", "12", "kubectl"]);
    if let Some(kc) = kubeconfig {
        cfg_cmd.arg("--kubeconfig").arg(kc);
    }
    cfg_cmd.args(["get", "configmap,deployment", "-n", ns, "-o", "json"]);
    let manifest_blob = cfg_cmd
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let discovered_pw = extract_mongodb_password_for_user(&manifest_blob, &app_user);
    // When `app_user` is `admin` or authenticating on `admin`, manage user in `admin` DB and grant
    // roles on inferred `<service>-db` target databases (e.g. `rate-db`, `geo-db`).
    let auth_db = if app_user == "admin" || app_db == "admin" {
        "admin"
    } else {
        app_db.as_str()
    };
    let target_dbs = infer_mongodb_target_dbs(&logs, mp, &app_db);
    let Some(eval_js) =
        build_mongodb_grant_eval_js_for_dbs(auth_db, &target_dbs, &app_user, discovered_pw.as_deref())
    else {
        return (false, format!("rejected_mongo_principal={app_user}@{auth_db}"));
    };
    let exec_sh = "CLI=$(command -v mongosh || command -v mongo); [ -n \"$CLI\" ] || exit 1; \
        for PAIR in \"root:root\" \"${MONGO_INITDB_ROOT_USERNAME:-admin}:${MONGO_INITDB_ROOT_PASSWORD:-admin}\" \"admin:admin\"; do \
          U=\"${PAIR%%:*}\"; P=\"${PAIR#*:}\"; \
          OUT=$($CLI admin --quiet --authenticationDatabase admin -u \"$U\" -p \"$P\" --eval \"$FDAI_MONGO_JS\" 2>&1); \
          if printf '%s' \"$OUT\" | grep -q 'GRANT_OK:'; then printf '%s' \"$OUT\"; exit 0; fi; \
        done; \
        $CLI admin --quiet --eval \"$FDAI_MONGO_JS\" 2>&1";
    let mut ecmd = Command::new("timeout");
    ecmd.args(["-s", "SIGKILL", "25", "kubectl"]);
    if let Some(kc) = kubeconfig {
        ecmd.arg("--kubeconfig").arg(kc);
    }
    ecmd.args([
        "exec",
        mp,
        "-n",
        ns,
        "--",
        "env",
        &format!("FDAI_MONGO_JS={eval_js}"),
        "sh",
        "-c",
        exec_sh,
    ]);
    match ecmd.output() {
        Ok(o) => {
            let full_stdout = String::from_utf8_lossy(&o.stdout);
            let ok = o.status.success() && full_stdout.contains("GRANT_OK:");
            let out_s: String = full_stdout.trim().chars().take(140).collect();
            let rec = if ok {
                crate::sregym_diff_remediator::recover_unready_workloads_excluding(
                    kubeconfig,
                    ns,
                    &["mongo", "mariadb", "mysql", "redis"],
                )
            } else {
                String::from("skipped")
            };
            (
                ok,
                format!("pod={mp} principal={app_user}@{app_db} pw_found={} ok={ok} rec={rec} out={out_s}", discovered_pw.is_some()),
            )
        }
        Err(e) => (false, format!("pod={mp} spawn_err={e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flagd_consumer_restart_guard_preserves_healthy_ready_workloads() {
        assert!(!should_restart_flagd_consumer_workload(1, 1, 0, "Running"));
        assert!(!should_restart_flagd_consumer_workload(2, 2, 1, "Ready"));
        assert!(should_restart_flagd_consumer_workload(0, 1, 0, "Running"));
        assert!(should_restart_flagd_consumer_workload(1, 1, 3, "Running"));
        assert!(should_restart_flagd_consumer_workload(1, 1, 0, "CrashLoopBackOff"));
        assert!(should_restart_flagd_consumer_workload(1, 1, 0, "OOMKilled"));
    }

    #[test]
    fn mongo_identifier_and_grant_js_reject_injection_and_escape_passwords() {
        assert!(is_safe_mongo_identifier("geo_user-1"));
        assert!(!is_safe_mongo_identifier(""));
        assert!(!is_safe_mongo_identifier("admin'; drop();"));
        assert!(!is_safe_mongo_identifier("geo.db"));
        let js = build_mongodb_grant_eval_js("geo-db", "geo_app", Some("p'a\\ss"));
        assert!(js.as_deref().is_some_and(|s| {
            s.contains("getSiblingDB('geo-db')")
                && s.contains("p\\'a\\\\ss")
                && s.contains("getUser('geo_app')")
                && s.contains("grantRolesToUser('geo_app'")
                && !s.contains("updateUser(")
        }));
        let js_no_pw = build_mongodb_grant_eval_js("geo-db", "geo_app", None);
        assert!(js_no_pw.as_deref().is_some_and(|s| {
            s.contains("grantRolesToUser('geo_app'")
                && s.contains("MISSING_USER_NO_PASSWORD")
                && !s.contains("createUser(")
        }));
        assert!(build_mongodb_grant_eval_js("bad;db", "geo_app", Some("pw")).is_none());
        assert!(build_mongodb_grant_eval_js("geo-db", "geo_app", Some("line1\nline2")).is_none());
    }

    #[test]
    fn extracts_mongodb_auth_targets_json_logs_and_real_passwords() {
        let ev = vec![String::from(
            "ANOMALY [MONGODB_AUTH_REQUIRED] Pod/mongodb-geo-0 logs show auth fail\n\
             ANOMALY [MONGODB_AUTH_REQUIRED] Pod/mongodb-rate-0 logs show auth fail\n\
             ANOMALY [MONGODB_AUTH_REQUIRED] Pod/mongodb-geo-0 duplicate",
        )];
        assert_eq!(
            extract_mongodb_auth_targets(&ev),
            vec![String::from("mongodb-geo-0"), String::from("mongodb-rate-0")]
        );
        let json_log = r#"{"t":{"$date":"2026-12-09"},"msg":"Authentication failed","attr":{"principalName":"rate_app","authenticationDatabase":"rate-db","result":"UserNotFound: Could not find user \"rate_app\" for db \"rate-db\""}}"#;
        assert_eq!(
            parse_mongodb_failed_auth_principal(json_log),
            Some((String::from("rate_app"), String::from("rate-db")))
        );
        let log1 = "SCRAM-SHA-256 authentication failed for geo_svc on geo-db from client 10.244.0.9";
        assert_eq!(
            parse_mongodb_failed_auth_principal(log1),
            Some((String::from("geo_svc"), String::from("geo-db")))
        );
        let log2 = r#"UserNotFound: Could not find user \"geo_user\" for db \"geo-db\""#;
        assert_eq!(
            parse_mongodb_failed_auth_principal(log2),
            Some((String::from("geo_user"), String::from("geo-db")))
        );
        assert_eq!(parse_mongodb_failed_auth_principal("normal startup ok"), None);

        let uri_manifest = r#"{"GeoMongoAddress": "mongodb://geo_svc:s3cr3t_pw@mongodb-geo:27017/geo-db"}"#;
        assert_eq!(
            extract_mongodb_password_for_user(uri_manifest, "geo_svc"),
            Some(String::from("s3cr3t_pw"))
        );
        let script_manifest = r#"db.createUser({user: 'rate_app', pwd: 'rate_real_pw', roles: ['readWrite']});"#;
        assert_eq!(
            extract_mongodb_password_for_user(script_manifest, "rate_app"),
            Some(String::from("rate_real_pw"))
        );
        assert_eq!(extract_mongodb_password_for_user("unrelated config", "rate_app"), None);
        // Verify JSON-escaped ConfigMap payload from `kubectl get configmap -o json`
        let json_cm = r#"{"data":{"init.sh":"mongo --eval \"db.createUser({user: 'admin', pwd: \\\"admin_pw99\\\", roles: []})\"\n"}}"#;
        assert_eq!(
            extract_mongodb_password_for_user(json_cm, "admin"),
            Some(String::from("admin_pw99"))
        );

        // Verify `not authorized on rate-db` parsing + cross-DB auth_db='admin' -> target_db='rate-db' grant
        let na_log = "Command failed: not authorized on rate-db to execute command { count: \"inventory\" }";
        assert_eq!(
            parse_mongodb_failed_auth_principal(na_log),
            Some((String::from("admin"), String::from("rate-db")))
        );
        let tdbs = infer_mongodb_target_dbs(na_log, "mongodb-rate-5c644cc9d5-x8b9q", "rate-db");
        assert!(tdbs.iter().any(|d| d == "rate-db"), "{tdbs:?}");
        let cross_js = build_mongodb_grant_eval_js_for_dbs("admin", &tdbs, "admin", None);
        assert!(cross_js.as_deref().is_some_and(|s| {
            s.contains("getSiblingDB('admin')")
                && s.contains("{role:'readWrite', db:'rate-db'}")
                && s.contains("grantRolesToUser('admin'")
        }));
    }
}
