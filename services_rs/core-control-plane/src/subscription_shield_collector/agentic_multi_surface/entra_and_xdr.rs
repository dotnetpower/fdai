//! Entra ID / Microsoft Graph, Defender XDR / EDR / Identity / Cloud, and Dataplane PII Cadence
//! deterministic telemetry detectors.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use fdai_http_runtime::serde_json::Value;

use super::time_and_decode::{
    contains_ascii_token, normalize_telemetry_rows, str_field, ts_ms_field, u64_field,
};
use fdai_domain_core::subscription_security_shield::{
    evaluate_entra_signin_csv, evaluate_entra_signin_records, evaluate_m365_audit_csv,
    evaluate_threat_text, parse_entra_signin_record_from_json, EntraSignInRecord, ThreatSurface,
};

use super::{
    GRAPH_RECON_BURST_THRESHOLD, MAX_MULTI_SURFACE_SIGNALS, MAX_TRACKED_ACTORS_PER_BATCH,
};

/// Parses a flattened Entra ID Sign-in CSV export through the shared zero-I/O behavioral detector.
#[must_use]
pub fn parse_entra_signin_csv_logs(csv_text: &str, default_ts_ms: i64) -> Vec<SecurityActivitySignal> {
    let mut signals = evaluate_entra_signin_csv(csv_text, default_ts_ms).signals;
    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    signals
}

/// Parses a Microsoft 365 / Purview Unified Audit Log CSV export (Korean/English headers + embedded
/// `auditData` JSON) through the shared zero-I/O behavioral detector.
#[must_use]
pub fn parse_m365_audit_csv_logs(csv_text: &str, default_ts_ms: i64) -> Vec<SecurityActivitySignal> {
    let mut signals = evaluate_m365_audit_csv(csv_text, default_ts_ms).signals;
    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    signals
}

/// Parses Entra ID `signInLogs`, `directoryAudits`, `riskDetections`, and Microsoft Graph activity
/// logs (including nested `initiatedBy`/`targetResources`/`additionalDetails`, JSON Array
/// `riskEventTypes_v2`, dot-notation flattened keys, and Log Analytics summary aggregates).
#[must_use]
pub fn parse_entra_and_graph_agentic_logs(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let mut signals =
        crate::subscription_shield_collector::parse_entra_signin_and_audit_logs(payload, default_ts_ms);
    let rows = normalize_telemetry_rows(payload);

    let mut graph_recon_by_app: BTreeMap<String, usize> = BTreeMap::new();
    let mut signin_records: Vec<EntraSignInRecord> = Vec::with_capacity(rows.len());

    for (idx, row) in rows.iter().enumerate() {
        let actor = {
            let a = str_field(
                row,
                &[
                    "userPrincipalName",
                    "UserPrincipalName",
                    "servicePrincipalName",
                    "appDisplayName",
                    "appId",
                    "ipAddress",
                    "IPAddress",
                    "actor",
                ],
            );
            if !a.is_empty() {
                a
            } else {
                row.pointer("/initiatedBy/app/displayName")
                    .or_else(|| row.pointer("/initiatedBy/user/userPrincipalName"))
                    .or_else(|| row.pointer("/initiatedBy/app/appId"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("unknown-entra-actor")
            }
        };
        let ts = ts_ms_field(row, default_ts_ms);
        let activity_low = str_field(row, &["activityDisplayName", "operationName", "operation"])
            .to_ascii_lowercase();
        let mut target_role_parts: Vec<String> = Vec::new();
        let flat_role = str_field(row, &["targetRole", "roleName", "additionalDetails"]);
        if !flat_role.is_empty() {
            target_role_parts.push(flat_role.to_ascii_lowercase());
        }
        if let Some(trs) = row.get("targetResources").and_then(Value::as_array) {
            for tr in trs {
                if let Some(dn) = tr.get("displayName").and_then(Value::as_str) {
                    target_role_parts.push(dn.to_ascii_lowercase());
                }
                if let Some(mps) = tr.get("modifiedProperties").and_then(Value::as_array) {
                    for mp in mps {
                        if let Some(nv) = mp.get("newValue").and_then(Value::as_str) {
                            target_role_parts.push(nv.to_ascii_lowercase());
                        }
                    }
                }
            }
        }
        if let Some(details) = row.get("additionalDetails").and_then(Value::as_array) {
            for d in details {
                if let Some(v) = d.get("value").and_then(Value::as_str) {
                    target_role_parts.push(v.to_ascii_lowercase());
                }
            }
        }
        let target_role_low = target_role_parts.join(" ");
        let request_uri_low = str_field(row, &["requestUri", "endpoint", "resourceDisplayName"])
            .to_ascii_lowercase();
        let ua_low = str_field(row, &["userAgent", "clientAppUsed"]).to_ascii_lowercase();

        // Pre-aggregated Log Analytics spray summary row support (high-volume tenants)
        let agg_distinct_failed = u64_field(row, &["distinctFailedUsers", "distinct_failed_users"]);
        if agg_distinct_failed >= 5 {
            let agg_cred_fails = u64_field(row, &["credFailCount", "cred_fail_count"]);
            let agg_succ_users = u64_field(row, &["distinctSuccessUsers", "distinct_success_users"]);
            let is_nat = agg_succ_users >= 50
                && agg_succ_users >= agg_distinct_failed.saturating_mul(5)
                && agg_distinct_failed < 100;
            if !is_nat {
                let (kind, score, prefix) = if agg_succ_users > 0 {
                    (
                        ActivitySignalKind::RbacEscalation,
                        615_u32,
                        "COMPROMISE: Log Analytics IP-fanout Password Spray with success",
                    )
                } else {
                    (
                        ActivitySignalKind::DeniedProbeAttempt,
                        525_u32,
                        "Log Analytics IP-fanout Password Spray aggregate",
                    )
                };
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-la-spray-{actor}-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor.to_string(),
                    target_node_id: String::from("entra:tenant"),
                    kind,
                    anomaly_score_x100: score,
                    detail: format!(
                        "{prefix} (distinct_failed_users={agg_distinct_failed}, cred_fails={agg_cred_fails}, distinct_succeeded_users={agg_succ_users})"
                    ),
                });
            }
            continue;
        }

        if actor.to_ascii_lowercase().contains("honeytoken")
            || target_role_low.contains("honeytoken")
            || request_uri_low.contains("honeytoken")
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-canary-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: String::from("entra:canary-identity"),
                kind: ActivitySignalKind::CanaryHoneytokenTouched,
                anomaly_score_x100: 999,
                detail: String::from("Entra deception canary/honeytoken identity accessed"),
            });
            continue;
        }

        let role_escalation = (activity_low.contains("add member to role")
            || activity_low.contains("add app role assignment")
            || activity_low.contains("add eligible member")
            || activity_low.contains("role assignment"))
            && (target_role_low.contains("global administrator")
                || target_role_low.contains("privileged role")
                || target_role_low.contains("rolemanagement.readwrite.directory")
                || target_role_low.contains("application administrator"));
        if role_escalation {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-global-admin-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: String::from("entra:directory-roles"),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 530,
                detail: format!(
                    "Entra privileged role / Global Administrator assignment detected (`{activity_low}` -> `{target_role_low}`)"
                ),
            });
        }

        let app_cred_add = activity_low.contains("add application credentials")
            || activity_low.contains("add service principal password")
            || activity_low.contains("add key credential");
        if app_cred_add {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-app-cred-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: String::from("entra:applications"),
                kind: ActivitySignalKind::StealthPersistenceMutated,
                anomaly_score_x100: 490,
                detail: format!("Entra OAuth application credential added (`{activity_low}`)"),
            });
        }

        let is_graph_recon_path = request_uri_low.contains("/v1.0/users")
            || request_uri_low.contains("/v1.0/serviceprincipals")
            || request_uri_low.contains("/v1.0/applications")
            || request_uri_low.contains("/v1.0/directoryroles")
            || request_uri_low.contains("/v1.0/sites")
            || request_uri_low.contains("/v1.0/drives");
        if is_graph_recon_path {
            if graph_recon_by_app.len() < MAX_TRACKED_ACTORS_PER_BATCH
                || graph_recon_by_app.contains_key(actor)
            {
                let c = graph_recon_by_app.entry(actor.to_string()).or_insert(0);
                *c = c.saturating_add(1);
            }
            if ua_low.contains("artex-enrich/") || ua_low.contains("norma/") {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("graph-ua-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor.to_string(),
                    target_node_id: String::from("entra:graph-api"),
                    kind: ActivitySignalKind::AgenticPiiHarvestCadence,
                    anomaly_score_x100: 500,
                    detail: format!("Agentic offensive UA querying Microsoft Graph `{request_uri_low}`"),
                });
            }
        }

        if !activity_low.is_empty() || !target_role_low.is_empty() || !request_uri_low.is_empty() {
            let row_audit_text = format!("{activity_low} {target_role_low} {request_uri_low}");
            for (mi, m) in evaluate_threat_text(ThreatSurface::CloudIam, &row_audit_text)
                .iter()
                .take(2)
                .enumerate()
            {
                signals.push(m.to_activity_signal(
                    format!("cloud-iam-sig-{}-{idx}-{mi}-{ts}", m.rule.id),
                    ts,
                    actor,
                    "entra:cloud-iam",
                ));
            }
        }

        // Feed row into unified behavioral sign-in detector (noise-filtered, IP-spray, travel, MFA, breakout)
        signin_records.push(parse_entra_signin_record_from_json(row, default_ts_ms));
    }

    let behavioral = evaluate_entra_signin_records(&signin_records, default_ts_ms);
    signals.extend(behavioral.signals);

    for (app, recon_count) in graph_recon_by_app {
        if recon_count >= GRAPH_RECON_BURST_THRESHOLD {
            signals.push(SecurityActivitySignal {
                signal_id: format!("graph-recon-burst-{app}-{default_ts_ms}"),
                event_time_ms: default_ts_ms,
                actor_id: app,
                target_node_id: String::from("entra:graph-api"),
                kind: ActivitySignalKind::AgenticPiiHarvestCadence,
                anomaly_score_x100: 475,
                detail: format!("High-velocity Microsoft Graph directory/data enumeration ({recon_count} calls)"),
            });
        }
    }

    signals.sort_by(|a, b| {
        b.anomaly_score_x100
            .cmp(&a.anomaly_score_x100)
            .then_with(|| a.event_time_ms.cmp(&b.event_time_ms))
            .then_with(|| a.signal_id.cmp(&b.signal_id))
    });
    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    signals
}

/// Parses Microsoft Defender XDR, Endpoint, Identity, and Cloud alerts/events.
#[must_use]
pub fn parse_defender_xdr_and_edr_alerts(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = normalize_telemetry_rows(payload);
    let mut signals = Vec::new();
    let mut webshell_drops_by_host: BTreeMap<String, (usize, String, i64)> = BTreeMap::new();

    for (idx, row) in rows.iter().enumerate() {
        let alert_name = str_field(row, &["alertName", "AlertName", "title", "ActionType"]);
        let desc = str_field(
            row,
            &["description", "Description", "ProcessCommandLine", "RemoteUrl", "detail"],
        );
        let parent = str_field(row, &["parentProcess", "InitiatingProcessFileName"]);
        let proc_name = str_field(row, &["processName", "FileName"]);
        let folder = str_field(row, &["folderPath", "FolderPath"]);
        let actor = {
            let a = str_field(row, &["actor", "AccountName", "CompromisedEntity", "DeviceName"]);
            if a.is_empty() { "unknown-host" } else { a }
        };
        let target = {
            let t = str_field(row, &["resourceId", "_ResourceId", "DeviceId", "target"]);
            if t.is_empty() { "defender-xdr" } else { t }
        };
        let ts = ts_ms_field(row, default_ts_ms);

        let alert_low = alert_name.to_ascii_lowercase();
        let desc_low = desc.to_ascii_lowercase();
        let parent_low = parent.to_ascii_lowercase();
        let proc_low = proc_name.to_ascii_lowercase();
        let folder_low = folder.to_ascii_lowercase();
        let combined = format!("{alert_low} {desc_low}");

        if combined.contains("signed_cicd_pipeline") || actor.eq_ignore_ascii_case("AzureBackup") {
            continue;
        }

        if combined.contains("honeytoken") || combined.contains("canary-decoy") {
            signals.push(SecurityActivitySignal {
                signal_id: format!("xdr-canary-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::CanaryHoneytokenTouched,
                anomaly_score_x100: 999,
                detail: format!("Defender XDR deception honeytoken triggered (`{alert_name}`)"),
            });
            continue;
        }

        let is_webserver_parent = matches!(
            parent_low.as_str(),
            "w3wp.exe" | "php-fpm" | "httpd" | "apache2" | "nginx" | "java" | "java.exe" | "node" | "dotnet"
        );
        let is_shell_child = matches!(
            proc_low.as_str(),
            "sh" | "bash" | "dash" | "cmd.exe" | "powershell.exe" | "powershell" | "pwsh"
        );
        let is_web_script_file = proc_low.ends_with(".php")
            || proc_low.ends_with(".jsp")
            || proc_low.ends_with(".jspx")
            || proc_low.ends_with(".asp")
            || proc_low.ends_with(".aspx")
            || proc_low.ends_with(".ashx");
        let is_webshell_drop = (folder_low.contains("wwwroot")
            || folder_low.contains("/var/www")
            || folder_low.contains("upload")
            || alert_low.contains("web server compromise")
            || alert_low.contains("webshell"))
            && (is_web_script_file
                || alert_low.contains("webshell")
                || alert_low.contains("web server compromise"));
        let is_db_log_webshell_or_dump = combined.contains("general_log_file")
            || combined.contains("into outfile")
            || combined.contains("into dumpfile")
            || combined.contains("to program")
            || contains_ascii_token(&combined, "mysqldump")
            || contains_ascii_token(&combined, "pg_dump")
            || (contains_ascii_token(&combined, "sqlcmd") && combined.contains("-o"))
            || (contains_ascii_token(&combined, "bcp") && combined.contains(" out "));
        let is_rat_or_c2 = contains_ascii_token(&combined, "adaptixc2")
            || contains_ascii_token(&combined, "vshell")
            || contains_ascii_token(&combined, "wisp")
            || contains_ascii_token(&combined, "artexai")
            || combined.contains("webhook.site")
            || combined.contains("reverse shell")
            || combined.contains("/dev/tcp/")
            || ((combined.contains("curl")
                || combined.contains("wget")
                || combined.contains("certutil")
                || combined.contains("netcat")
                || combined.contains(" nc "))
                && (combined.contains("| sh")
                    || combined.contains("| bash")
                    || combined.contains("chmod +x")
                    || combined.contains("-e /bin/")));
        let is_obfuscated_shell_or_py_revshell = ((combined.contains("base64 -d")
            || combined.contains("base64 --decode"))
            && (combined.contains("| sh")
                || combined.contains("| bash")
                || combined.contains("eval")))
            || ((combined.contains("powershell") || combined.contains("pwsh"))
                && (combined.contains(" -enc ")
                    || combined.contains("-encodedcommand")
                    || combined.contains("frombase64string")))
            || ((combined.contains("python") || combined.contains("python3"))
                && (combined.contains("pty.spawn")
                    || (combined.contains("import socket")
                        && (combined.contains("subprocess")
                            || combined.contains("/bin/sh")
                            || combined.contains("/bin/bash")))));
        let is_lateral_movement_tool = contains_ascii_token(&combined, "impacket")
            || contains_ascii_token(&combined, "psexec")
            || contains_ascii_token(&combined, "sshpass")
            || combined.contains("evil-winrm")
            || (combined.contains("remote desktop session")
                && (alert_low.contains("suspicious")
                    || alert_low.contains("lateral")
                    || alert_low.contains("anomalous")
                    || desc_low.contains("credential reuse")))
            || (contains_ascii_token(&combined, "winrm")
                && (combined.contains("lateral") || combined.contains("suspicious")));
        let is_ad_cred_attack = combined.contains("kerberoasting")
            || combined.contains("dcsync")
            || combined.contains("spn enumeration")
            || combined.contains("golden ticket")
            || combined.contains("ldap reconnaissance");
        let is_sensitive_file_or_kv = combined.contains("/etc/shadow")
            || combined.contains(".env")
            || combined.contains("id_rsa")
            || combined.contains("suspicious secret listing")
            || combined.contains("high volume of operations in a key vault")
            || combined.contains("tor exit node");
        let is_wallet_or_ai_abuse = combined.contains("wallet attack")
            || combined.contains("access anomaly in ai resource");

        if is_webserver_parent && is_shell_child {
            signals.push(SecurityActivitySignal {
                signal_id: format!("edr-webshell-exec-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::PolymorphicExecutionDrift,
                anomaly_score_x100: 510,
                detail: format!("Web server `{parent}` spawned interactive shell `{proc_name}`"),
            });
        } else if is_webshell_drop || alert_low.contains("cron job creation") {
            if is_web_script_file
                && (webshell_drops_by_host.len() < MAX_TRACKED_ACTORS_PER_BATCH
                    || webshell_drops_by_host.contains_key(target))
            {
                let entry = webshell_drops_by_host
                    .entry(target.to_string())
                    .or_insert_with(|| (0, actor.to_string(), ts));
                entry.0 = entry.0.saturating_add(1);
                entry.2 = entry.2.max(ts);
            }
            signals.push(SecurityActivitySignal {
                signal_id: format!("edr-webshell-persist-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::StealthPersistenceMutated,
                anomaly_score_x100: 500,
                detail: format!("Webshell or host persistence artifact detected (`{alert_name}` `{folder}/{proc_name}`)"),
            });
        } else if is_db_log_webshell_or_dump {
            let is_log_webshell = combined.contains("general_log_file")
                || combined.contains("into outfile")
                || combined.contains("into dumpfile")
                || combined.contains("to program");
            signals.push(SecurityActivitySignal {
                signal_id: format!("edr-db-abuse-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: if is_log_webshell {
                    ActivitySignalKind::StealthPersistenceMutated
                } else {
                    ActivitySignalKind::AnomalousOutboundExfiltration
                },
                anomaly_score_x100: 510,
                detail: format!("Database log-redirection webshell or bulk extraction detected (`{alert_name}`)"),
            });
        } else if is_obfuscated_shell_or_py_revshell {
            signals.push(SecurityActivitySignal {
                signal_id: format!("edr-obf-exec-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::PolymorphicExecutionDrift,
                anomaly_score_x100: 515,
                detail: format!(
                    "Obfuscated Base64/PowerShell -EncodedCommand or Python reverse shell detected (`{alert_name}`)"
                ),
            });
        } else if is_rat_or_c2 {
            signals.push(SecurityActivitySignal {
                signal_id: format!("edr-rat-c2-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::PolymorphicExecutionDrift,
                anomaly_score_x100: 525,
                detail: format!("Agentic RAT/C2 staging or reverse shell detected (`{alert_name}`)"),
            });
            signals.push(SecurityActivitySignal {
                signal_id: format!("edr-rat-exfil-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: 515,
                detail: format!("Suspicious C2/webhook outbound channel associated with `{alert_name}`"),
            });
        } else if is_lateral_movement_tool {
            signals.push(SecurityActivitySignal {
                signal_id: format!("edr-lateral-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 505,
                detail: format!(
                    "SSH/WinRM/RDP credential-reuse lateral movement tooling detected (`{alert_name}`)"
                ),
            });
        } else if is_ad_cred_attack {
            signals.push(SecurityActivitySignal {
                signal_id: format!("mdi-ad-attack-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 520,
                detail: format!("Defender for Identity AD credential/privilege attack detected (`{alert_name}`)"),
            });
        } else if is_sensitive_file_or_kv {
            signals.push(SecurityActivitySignal {
                signal_id: format!("xdr-secret-access-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::KeyVaultMassSecretRead,
                anomaly_score_x100: 490,
                detail: format!("Sensitive credential/secret store or Tor-origin Key Vault access (`{alert_name}`)"),
            });
        } else if is_wallet_or_ai_abuse {
            signals.push(SecurityActivitySignal {
                signal_id: format!("mdc-ai-abuse-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::AiEndpointUsageSpike,
                anomaly_score_x100: 485,
                detail: format!("Defender for Cloud AI threat / wallet abuse detected (`{alert_name}`)"),
            });
        } else {
            let sig_matches = evaluate_threat_text(
                ThreatSurface::EndpointEdrXdr,
                &format!("{alert_name} {desc} {parent} {proc_name} {folder}"),
            );
            for (mi, m) in sig_matches.iter().take(2).enumerate() {
                signals.push(m.to_activity_signal(
                    format!("xdr-sig-{}-{idx}-{mi}-{ts}", m.rule.id),
                    ts,
                    actor,
                    target,
                ));
            }
        }

        if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
            break;
        }
    }

    for (target, (drop_count, actor, latest_ts)) in webshell_drops_by_host {
        if drop_count >= 2 {
            signals.push(SecurityActivitySignal {
                signal_id: format!("edr-incremental-webshell-{target}-{latest_ts}"),
                event_time_ms: latest_ts,
                actor_id: actor,
                target_node_id: target,
                kind: ActivitySignalKind::PolymorphicExecutionDrift,
                anomaly_score_x100: 520,
                detail: format!(
                    "Iterative short-lived webshell deployment burst ({drop_count} script files created)"
                ),
            });
        }
    }

    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    signals
}

/// Parses Kubernetes audit, container runtime, and CI/CD supply-chain telemetry logs
/// through the canonical 20-rule Microsoft K8s Threat Matrix & Supply Chain engine.
#[must_use]
pub fn parse_k8s_and_supply_chain_logs(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = normalize_telemetry_rows(payload);
    let mut signals = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let ts = ts_ms_field(row, default_ts_ms);
        let actor = {
            let a = str_field(row, &["actor", "user", "username", "serviceAccount"]);
            if a.is_empty() { "k8s-actor" } else { a }
        };
        let target = {
            let t = str_field(row, &["resource", "target_resource", "namespace", "pod", "cluster"]);
            if t.is_empty() { "k8s-cluster" } else { t }
        };
        let raw_text = row.to_string();
        for (mi, m) in evaluate_threat_text(ThreatSurface::KubernetesSupplyChain, &raw_text)
            .iter()
            .take(2)
            .enumerate()
        {
            signals.push(m.to_activity_signal(
                format!("k8s-sig-{}-{idx}-{mi}-{ts}", m.rule.id),
                ts,
                actor,
                target,
            ));
        }
        if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
            break;
        }
    }
    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    signals
}

/// Parses AI / LLM gateway, RAG vector store, and MCP tool-execution telemetry logs
/// through the canonical 14-rule OWASP LLM Top 10 (2025) & MITRE ATLAS engine.
#[must_use]
pub fn parse_ai_llm_and_mcp_logs(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = normalize_telemetry_rows(payload);
    let mut signals = Vec::new();
    let mut aoai_diag_rows = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let ts = ts_ms_field(row, default_ts_ms);
        let actor = {
            let a = str_field(row, &["actor", "CallerIPAddress", "user", "session_id", "agent_id", "mcp_server"]);
            if a.is_empty() { "ai-session" } else { a }
        };
        let target = {
            let t = str_field(row, &["ResourceId", "_ResourceId", "target_resource", "model", "tool_name", "endpoint"]);
            if t.is_empty() { "ai-gateway" } else { t }
        };
        let category = str_field(row, &["Category", "category"]);
        let op_name = str_field(row, &["OperationName", "operationName"]);
        let auth_type = str_field(row, &["authType", "authType_s", "AuthType"]);
        let caller_ip = str_field(row, &["CallerIPAddress", "callerIpAddress"]);
        let prompt_tokens = row
            .get("promptTokens")
            .or_else(|| row.get("promptTokens_d"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let completion_tokens = row
            .get("completionTokens")
            .or_else(|| row.get("completionTokens_d"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if !auth_type.is_empty()
            || prompt_tokens > 0
            || completion_tokens > 0
            || category.eq_ignore_ascii_case("RequestResponse")
            || category.eq_ignore_ascii_case("Audit")
        {
            aoai_diag_rows.push(
                fdai_domain_core::subscription_security_shield::AoaiDiagnosticRecord {
                    timestamp_ms: ts,
                    resource_id: target.to_string(),
                    category: category.to_string(),
                    operation_name: op_name.to_string(),
                    caller_ip: caller_ip.to_string(),
                    auth_type: auth_type.to_string(),
                    status_code: str_field(row, &["StatusCode", "ResultSignature"]).to_string(),
                    prompt_tokens,
                    completion_tokens,
                },
            );
        }
        let raw_text = row.to_string();
        for (mi, m) in evaluate_threat_text(ThreatSurface::AiLlmMcp, &raw_text)
            .iter()
            .take(2)
            .enumerate()
        {
            signals.push(m.to_activity_signal(
                format!("ai-sig-{}-{idx}-{mi}-{ts}", m.rule.id),
                ts,
                actor,
                target,
            ));
        }
        if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
            break;
        }
    }
    if !aoai_diag_rows.is_empty() {
        signals.extend(
            fdai_domain_core::subscription_security_shield::evaluate_aoai_diagnostic_records(
                &aoai_diag_rows,
                default_ts_ms,
            ),
        );
    }
    signals.truncate(MAX_MULTI_SURFACE_SIGNALS);
    signals
}

/// Bridges dataplane access log rows into `detect_agentic_pii_harvest_cadence`.
#[must_use]
pub fn extract_dataplane_pii_harvest_signals(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = normalize_telemetry_rows(payload);
    let mut grouped: BTreeMap<(String, String), (Vec<i64>, u64)> = BTreeMap::new();

    for row in &rows {
        let actor = {
            let a = str_field(row, &["actor", "CallerIpAddress", "identity", "principalId"]);
            if a.is_empty() { "unknown-dataplane-actor" } else { a }
        };
        if actor.eq_ignore_ascii_case("AzureBackup") {
            continue;
        }
        let target = {
            let t = str_field(row, &["resourceId", "_ResourceId", "target"]);
            if t.is_empty() { "dataplane-store" } else { t }
        };
        let ts = ts_ms_field(row, default_ts_ms);
        let records = u64_field(row, &["exportedRecords", "recordCount", "rowCount", "ResponseBodySize"]);
        let key = (actor.to_string(), target.to_string());
        if grouped.len() >= MAX_TRACKED_ACTORS_PER_BATCH && !grouped.contains_key(&key) {
            continue;
        }
        let entry = grouped.entry(key).or_insert_with(|| (Vec::new(), 0));
        if entry.0.len() < 256 {
            entry.0.push(ts);
        }
        entry.1 = entry.1.saturating_add(records);
    }

    let mut out = Vec::new();
    for ((actor, target), (mut timestamps, total_records)) in grouped {
        timestamps.sort_unstable();
        let iats: Vec<u64> = timestamps
            .windows(2)
            .map(|w| u64::try_from(w[1].saturating_sub(w[0])).unwrap_or(0))
            .collect();
        if let Some(sig) = crate::subscription_shield_collector::detect_agentic_pii_harvest_cadence(
            &actor,
            &target,
            &iats,
            total_records,
            default_ts_ms,
        ) {
            out.push(sig);
            if out.len() >= MAX_MULTI_SURFACE_SIGNALS {
                break;
            }
        }
    }
    out
}
