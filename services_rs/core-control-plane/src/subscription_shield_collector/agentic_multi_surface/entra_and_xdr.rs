// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Entra ID / Microsoft Graph, Defender XDR / EDR / Identity / Cloud, and Dataplane PII Cadence
//! deterministic telemetry detectors.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use fdai_http_runtime::serde_json::{self, json, Value};

use super::time_and_decode::{
    contains_ascii_token, normalize_telemetry_rows, str_field, ts_ms_field, u64_field,
};
use fdai_domain_core::identity_containment_engine::{
    evaluate_oauth_permission_grant, OAuthGrantObservation,
};
use fdai_domain_core::subscription_security_shield::{
    evaluate_entra_signin_csv, evaluate_entra_signin_records, evaluate_m365_audit_csv,
    evaluate_threat_text, parse_entra_signin_record_from_json, parse_m365_audit_record_from_json, quiet_directory_rows,
    EntraSignInRecord, ThreatSurface,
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

/// Deterministically parses the 5 Wave-1 Microsoft Graph posture/identity surfaces
/// (`oauth2PermissionGrants`, `conditionalAccessPolicies`, `authenticationMethodsPolicy`,
/// `authorizationPolicy`, `riskyUsers`) so live collected payloads never silently drop.
#[must_use]
pub fn parse_wave1_entra_posture_payload(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let mut out = Vec::new();

    if let Some(grants) = payload
        .get("oauth2PermissionGrants")
        .and_then(Value::as_array)
    {
        for (idx, g) in grants.iter().enumerate() {
            let grant_id = str_field(g, &["id", "grantId"]);
            let client_id = str_field(g, &["clientId", "appId"]);
            let principal_id = str_field(g, &["principalId"]);
            let consent = str_field(g, &["consentType"]);
            let scope_raw = str_field(g, &["scope"]);
            let scopes: Vec<String> = scope_raw
                .split_whitespace()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
            let obs = OAuthGrantObservation {
                grant_id: if grant_id.is_empty() {
                    format!("grant-{idx}")
                } else {
                    grant_id.to_string()
                },
                client_id: if client_id.is_empty() {
                    String::from("unknown-oauth-app")
                } else {
                    client_id.to_string()
                },
                principal_id: principal_id.to_string(),
                consent_type: if consent.is_empty() {
                    String::from("Principal")
                } else {
                    consent.to_string()
                },
                scopes,
                app_verified_publisher: g
                    .get("publisherVerified")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                admin_approved_in_catalog: g
                    .get("inApprovedAppCatalog")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            };
            // Consent of an administrator for all users to harmless scopes is how every internal application works,
            // and Microsoft Graph does not name the publisher in a grant.
            let knows_publisher = g.get("publisherVerified").is_some();
            let proposal = evaluate_oauth_permission_grant(&obs)
                .filter(|p| knows_publisher || p.matched_signals.iter().any(|s| s.starts_with("high_risk_scope:")));
            if let Some(proposal) = proposal {
                out.push(SecurityActivitySignal {
                    signal_id: format!("wave1-oauth-grant-{idx}-{default_ts_ms}"),
                    event_time_ms: default_ts_ms,
                    actor_id: obs.client_id,
                    target_node_id: format!("entra:oauth2PermissionGrant:{}", obs.grant_id),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: 580,
                    detail: format!(
                        "High-risk Entra oauth2PermissionGrant (trend={}; action={}; signals={}; scopes={scope_raw})",
                        proposal.trend_id,
                        proposal.action_type,
                        proposal.matched_signals.join(",")
                    ),
                });
            }
        }
    }

    if let Some(policies) = payload
        .get("conditionalAccessPolicies")
        .and_then(Value::as_array)
    {
        for (idx, pol) in policies.iter().enumerate() {
            let name = str_field(pol, &["displayName", "id"]);
            let state = str_field(pol, &["state"]).to_ascii_lowercase();
            let excluded_users_arr = pol
                .pointer("/conditions/users/excludeUsers")
                .and_then(Value::as_array);
            let excluded_groups_arr = pol
                .pointer("/conditions/users/excludeGroups")
                .and_then(Value::as_array);
            let excluded_users = excluded_users_arr.map_or(0, Vec::len);
            let excluded_groups = excluded_groups_arr.map_or(0, Vec::len);
            let excludes_all = excluded_users_arr.is_some_and(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .any(|s| s.eq_ignore_ascii_case("All") || s.eq_ignore_ascii_case("GuestsOrExternalUsers"))
            });
            // Standard Microsoft break-glass guidance excludes 1-2 emergency accounts (or 1 break-glass group).
            // Alert only on disabled/report-only policies, wildcard exclusions, or excessive exclusions.
            let excessive_exclusions = excludes_all || excluded_users > 2 || excluded_groups > 1;
            if state == "disabled"
                || state == "enabledforreportingbutnotenforced"
                || excessive_exclusions
            {
                out.push(SecurityActivitySignal {
                    signal_id: format!("wave1-ca-drift-{idx}-{default_ts_ms}"),
                    event_time_ms: default_ts_ms,
                    actor_id: String::from("entra-ca-posture"),
                    target_node_id: format!(
                        "entra:conditionalAccessPolicy:{}",
                        if name.is_empty() { "unnamed" } else { name }
                    ),
                    kind: ActivitySignalKind::PolicyAssignmentDeleted,
                    anomaly_score_x100: if state == "disabled" { 610 } else { 490 },
                    detail: format!(
                        "Changed Conditional Access setting on `{name}` (state={state}, exclude_users={excluded_users}, exclude_groups={excluded_groups})"
                    ),
                });
            }
        }
    }

    if let Some(auth_pol) = payload.get("authenticationMethodsPolicy") {
        if let Some(cfgs) = auth_pol
            .get("authenticationMethodConfigurations")
            .and_then(Value::as_array)
        {
            for (idx, cfg) in cfgs.iter().enumerate() {
                let id_low = str_field(cfg, &["id"]).to_ascii_lowercase();
                let state_low = str_field(cfg, &["state"]).to_ascii_lowercase();
                let weak_enabled =
                    (id_low == "sms" || id_low == "voice") && state_low == "enabled";
                let fido_disabled = id_low == "fido2" && state_low == "disabled";
                if weak_enabled || fido_disabled {
                    out.push(SecurityActivitySignal {
                        signal_id: format!("wave1-auth-method-{id_low}-{idx}-{default_ts_ms}"),
                        event_time_ms: default_ts_ms,
                        actor_id: String::from("entra-auth-methods-policy"),
                        target_node_id: format!("entra:authenticationMethod:{id_low}"),
                        kind: ActivitySignalKind::PolicyAssignmentDeleted,
                        anomaly_score_x100: 540,
                        detail: format!(
                            "Changed authentication method setting (`{id_low}` state=`{state_low}`)"
                        ),
                    });
                }
            }
        }
    }

    if let Some(authz) = payload.get("authorizationPolicy") {
        let allow_apps = authz
            .pointer("/defaultUserRolePermissions/allowedToCreateApps")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let legacy_consent = authz
            .pointer("/defaultUserRolePermissions/permissionGrantPoliciesAssigned")
            .and_then(Value::as_array)
            .is_some_and(|arr| {
                arr.iter().filter_map(Value::as_str).any(|s| {
                    let low = s.to_ascii_lowercase();
                    low.contains("legacy") || low.contains("microsoft-user-default-recommended")
                })
            });
        if allow_apps || legacy_consent {
            out.push(SecurityActivitySignal {
                signal_id: format!("wave1-authz-policy-{default_ts_ms}"),
                event_time_ms: default_ts_ms,
                actor_id: String::from("entra-authorization-policy"),
                target_node_id: String::from("entra:authorizationPolicy"),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 530,
                detail: format!(
                    "Tenant authorizationPolicy permits risky self-service consent/app creation (allowedToCreateApps={allow_apps}, legacyConsent={legacy_consent})"
                ),
            });
        }
    }

    if let Some(risky_users) = payload.get("riskyUsers").and_then(Value::as_array) {
        for (idx, ru) in risky_users.iter().enumerate() {
            let upn = str_field(ru, &["userPrincipalName", "userDisplayName", "id"]);
            let level = str_field(ru, &["riskLevel"]).to_ascii_lowercase();
            let state = str_field(ru, &["riskState"]).to_ascii_lowercase();
            if (level == "high" || level == "medium")
                && (state == "atrisk" || state == "confirmedcompromised")
            {
                out.push(SecurityActivitySignal {
                    signal_id: format!("wave1-risky-user-{idx}-{default_ts_ms}"),
                    event_time_ms: default_ts_ms,
                    actor_id: if upn.is_empty() {
                        format!("risky-user-{idx}")
                    } else {
                        upn.to_string()
                    },
                    target_node_id: String::from("entra:identityProtection:riskyUsers"),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: if level == "high" { 650 } else { 520 },
                    detail: format!(
                        "Entra Identity Protection active risky user `{upn}` (riskLevel={level}, riskState={state})"
                    ),
                });
            }
        }
    }

    out
}

/// Log Analytics returns nested columns as text and fills columns that belong to other tables with
/// nothing. An empty `initiatedBy` would make every sign-in look like a directory change.
fn unpack_entra_row(mut row: Value) -> Value {
    if let Some(obj) = row.as_object_mut() {
        for (from, to) in [
            ("initiatedBy", "initiatedBy"),
            ("InitiatedBy", "initiatedBy"),
            ("targetResources", "targetResources"),
            ("TargetResources", "targetResources"),
            ("additionalDetails", "additionalDetails"),
            ("AdditionalDetails", "additionalDetails"),
        ] {
            let value = match obj.remove(from) {
                Some(Value::String(s)) => match serde_json::from_str::<Value>(s.trim()) {
                    Ok(v) if v.is_object() || v.is_array() => v,
                    _ if s.trim().is_empty() => continue,
                    _ => Value::String(s),
                },
                Some(Value::Null) | None => continue,
                Some(v) => v,
            };
            obj.entry(to).or_insert(value);
        }
    }
    row
}

pub fn parse_entra_and_graph_agentic_logs(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows: Vec<Value> = normalize_telemetry_rows(payload).into_iter().map(unpack_entra_row).collect();
    let mut signals = crate::subscription_shield_collector::parse_entra_signin_and_audit_logs(
        &json!({ "value": rows }),
        default_ts_ms,
    );
    signals.extend(parse_wave1_entra_posture_payload(payload, default_ts_ms));
    // Refused changes, role activations and their echo need no finding of their own.
    let changes: Vec<_> = rows.iter().map(|r| parse_m365_audit_record_from_json(r, default_ts_ms)).collect();
    let quiet = quiet_directory_rows(&changes);

    let mut graph_recon_by_app: BTreeMap<String, usize> = BTreeMap::new();
    let mut signin_records: Vec<EntraSignInRecord> = Vec::with_capacity(rows.len());
    let mut audit_records: Vec<fdai_domain_core::subscription_security_shield::M365AuditRecord> =
        Vec::new();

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
                row.pointer("/initiatedBy/user/userPrincipalName")
                    .or_else(|| row.pointer("/initiatedBy/app/displayName"))
                    .or_else(|| row.pointer("/initiatedBy/app/appId"))
                    .or_else(|| row.pointer("/InitiatedBy/user/userPrincipalName"))
                    .or_else(|| row.pointer("/InitiatedBy/app/displayName"))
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

        // Pre-aggregated Log Analytics spray / MFA-prompt / SP-secret summary row support
        let is_agg_row = row.get("distinctFailedUsers").is_some()
            || row.get("distinct_failed_users").is_some()
            || row.get("mfaChallengeCount").is_some()
            || row.get("revokedSecretCount").is_some();
        if is_agg_row {
            let agg_distinct_failed = u64_field(row, &["distinctFailedUsers", "distinct_failed_users"]);
            let agg_cred_fails = u64_field(row, &["credFailCount", "cred_fail_count"]);
            let agg_mfa_challenges = u64_field(row, &["mfaChallengeCount", "mfa_challenge_count"]);
            let agg_revoked_secrets = u64_field(row, &["revokedSecretCount", "revoked_secret_count"]);
            let agg_succ_users = u64_field(row, &["distinctSuccessUsers", "distinct_success_users"]);
            // How many of the accounts whose password failed got in from the same address. Older rows do
            // not say; there any success counts.
            let got_in = if row.get("compromisedUsers").is_some() {
                u64_field(row, &["compromisedUsers"])
            } else {
                agg_succ_users
            };
            if agg_distinct_failed >= 5 {
                // Where people get in as well as mistype sits an office, not an attacker.
                let is_nat = agg_distinct_failed < 100 && agg_succ_users * 2 >= agg_distinct_failed;
                if !is_nat {
                    let (kind, score, prefix) = if got_in > 0 {
                        (
                            ActivitySignalKind::RbacEscalation,
                            615_u32,
                            "COMPROMISE: Log Analytics IP-fanout Password Spray with success",
                        )
                    } else if agg_mfa_challenges >= 3 {
                        (
                            ActivitySignalKind::RbacEscalation,
                            575_u32,
                            "HIGH-RISK: Log Analytics Password Spray with valid-password MFA prompts (50074/50076)",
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
                            "{prefix} (distinct_failed_users={agg_distinct_failed}, cred_fails={agg_cred_fails}, mfa_challenges={agg_mfa_challenges}, distinct_succeeded_users={agg_succ_users}, got_in_after_failing={got_in})"
                        ),
                    });
                }
            }
            if agg_revoked_secrets >= 2 {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-la-revoked-sp-secret-{actor}-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor.to_string(),
                    target_node_id: String::from("entra:applications"),
                    kind: ActivitySignalKind::StealthPersistenceMutated,
                    anomaly_score_x100: 560,
                    detail: format!(
                        "Log Analytics revoked/invalid Service Principal secret replay burst (7000215/7000216 count={agg_revoked_secrets}) from `{actor}`"
                    ),
                });
            } else if agg_mfa_challenges >= 3 && agg_distinct_failed < 5 && agg_succ_users == 0 {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-la-mfa-challenge-burst-{actor}-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor.to_string(),
                    target_node_id: String::from("entra:tenant"),
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    anomaly_score_x100: 495,
                    detail: format!(
                        "Log Analytics MFA challenge burst (50074/50076/50079 count={agg_mfa_challenges}) from `{actor}`"
                    ),
                });
            }
            continue;
        }

        // Normalize Unicode en-dash (`–` U+2013) -> ASCII `-` for real Graph `activityDisplayName`
        let activity_norm =
            fdai_domain_core::subscription_security_shield::normalize_entra_operation_name(
                &activity_low,
            );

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

        if quiet[idx] {
            continue;
        }

        let is_privileged_role_target = target_role_low.contains("global administrator")
            || target_role_low.contains("company administrator")
            || target_role_low.contains("privileged role")
            || target_role_low.contains("privileged authentication administrator")
            || target_role_low.contains("authentication policy administrator")
            || target_role_low.contains("security administrator")
            || target_role_low.contains("user administrator")
            || target_role_low.contains("conditional access administrator")
            || target_role_low.contains("cloud application administrator")
            || target_role_low.contains("application administrator")
            || target_role_low.contains("exchange administrator")
            || target_role_low.contains("hybrid identity administrator")
            || target_role_low.contains("rolemanagement.readwrite.directory");
        let role_escalation = (activity_norm.contains("add member to role")
            || activity_norm.contains("add scoped member to role")
            || activity_norm.contains("add app role assignment")
            || activity_norm.contains("add eligible member")
            || activity_norm.contains("role assignment"))
            && is_privileged_role_target;
        if role_escalation {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-global-admin-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: String::from("entra:directory-roles"),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 560,
                detail: format!(
                    "Entra privileged role / Administrator assignment detected (`{activity_norm}` -> `{target_role_low}`)"
                ),
            });
        }

        let app_cred_add = activity_norm.contains("add application credentials")
            || activity_norm.contains("add service principal credentials")
            || activity_norm.contains("add service principal password")
            || activity_norm.contains("add key credential")
            || (activity_norm.contains("certificates and secrets management") && !changes[idx].adds_no_key())
            || activity_norm.contains("add federated identity credential")
            || activity_norm.contains("add owner to application")
            || activity_norm.contains("add owner to service principal");
        if app_cred_add {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-app-cred-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: String::from("entra:applications"),
                kind: ActivitySignalKind::StealthPersistenceMutated,
                anomaly_score_x100: 540,
                detail: format!("Entra OAuth application credential / ownership mutated (`{activity_norm}`)"),
            });
        }

        // A help desk removes a sign-in method, hands out an access pass or closes a risk every day. The
        // audit rules look at how many, for whom and by whom; here only the rules of the tenant count.
        let is_policy_or_mfa_tamper = activity_norm.contains("conditional access policy")
            || activity_norm.contains("named location")
            || activity_norm.contains("authorization policy")
            || activity_norm.contains("authentication methods policy")
            || activity_norm.contains("security defaults")
            || activity_norm.contains("cross-tenant")
            || activity_norm.contains("crosstenant")
            || activity_norm.contains("multitenantorg")
            || activity_norm.contains("multi-tenant organization")
            || activity_norm.contains("b2b direct");
        if is_policy_or_mfa_tamper {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-policy-mfa-tamper-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: String::from("entra:conditional-access"),
                kind: ActivitySignalKind::PolicyAssignmentDeleted,
                anomaly_score_x100: 575,
                detail: format!("Entra Conditional Access / sign-in / cross-tenant policy change (`{activity_norm}`)"),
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

        if !activity_norm.is_empty() || !target_role_low.is_empty() || !request_uri_low.is_empty() {
            // The name of a key list record alone matches a rule about a new key.
            let told = if changes[idx].adds_no_key() { "" } else { activity_norm.as_str() };
            let row_audit_text = format!("{told} {target_role_low} {request_uri_low}");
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

        // Strict surface routing (prevents directoryAudits / riskDetections / Wave-1 posture rows
        // from polluting Sign-in Password Spray or dropping riskDetection alerts).
        let source_table_low = str_field(row, &["SourceTable", "Type"]).to_ascii_lowercase();
        let is_posture_row = row.get("consentType").is_some()
            || row.get("grantControls").is_some()
            || row.get("authenticationMethodConfigurations").is_some()
            || row.get("defaultUserRolePermissions").is_some();
        let is_risk_detection_row = row.get("riskEventType").is_some()
            && row.get("status").is_none()
            && row.get("ResultType").is_none();
        let is_audit_row = source_table_low == "auditlogs"
            || source_table_low == "officeactivity"
            || row.get("initiatedBy").is_some()
            || row.get("InitiatedBy").is_some()
            || row.get("activityDateTime").is_some()
            || (source_table_low.is_empty()
                && !activity_norm.is_empty()
                && row.get("status").is_none()
                && row.get("ResultType").is_none()
                && row.get("errorCode").is_none()
                && row.get("createdDateTime").is_none());

        if is_posture_row {
            continue;
        }
        if is_risk_detection_row {
            let rl = str_field(row, &["riskLevel", "RiskLevel"]).to_ascii_lowercase();
            let rs = str_field(row, &["riskState", "RiskState"]).to_ascii_lowercase();
            let ev_type = str_field(row, &["riskEventType", "RiskEventType"]);
            if !matches!(rs.as_str(), "dismissed" | "remediated" | "confirmedsafe")
                && (matches!(rl.as_str(), "high" | "medium" | "critical")
                    || matches!(rs.as_str(), "atrisk" | "confirmedcompromised"))
            {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-risk-detection-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor.to_string(),
                    target_node_id: String::from("entra:identity-protection"),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: if rl == "high" || rs == "confirmedcompromised" { 620 } else { 520 },
                    detail: format!(
                        "Entra Identity Protection riskDetection `{ev_type}` (riskLevel={rl}, riskState={rs}) for `{actor}`"
                    ),
                });
            }
            continue;
        }
        if is_audit_row {
            let audit_rec =
                fdai_domain_core::subscription_security_shield::parse_m365_audit_record_from_json(
                    row,
                    default_ts_ms,
                );
            if !audit_rec.operation.trim().is_empty() {
                audit_records.push(audit_rec);
            }
            continue;
        }

        // Genuine sign-in row -> unified behavioral sign-in detector
        signin_records.push(parse_entra_signin_record_from_json(row, default_ts_ms));
    }

    if !audit_records.is_empty() {
        let audit_report =
            fdai_domain_core::subscription_security_shield::evaluate_m365_audit_records(
                &audit_records,
                default_ts_ms,
            );
        signals.extend(audit_report.signals);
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
    let mut counted = Vec::new();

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
        // Bytes are no records: one ordinary file would count as thousands of them.
        let records = u64_field(row, &["exportedRecords", "recordCount", "rowCount"]);
        // Counted in the workspace already: one row is everything one caller read from one store.
        let requests = u64_field(row, &["requests"]);
        if requests > 0 {
            let ms = |key: &str| row.get(key).and_then(Value::as_f64);
            if let Some(sig) = crate::subscription_shield_collector::judge_harvest_cadence(
                actor,
                target,
                usize::try_from(requests - 1).unwrap_or(usize::MAX),
                ms("meanGapMs").zip(ms("jitterMs")),
                records,
                ts,
            ) {
                counted.push(sig);
            }
            continue;
        }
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

    let mut out = counted;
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

/// Zero-Content L1 Positive Projection parser for tenant AI Agent discovery KQL queries:
/// - `AI_AGENT_APP_DEPENDENCIES_LOOP_KQL` (`AppDependencies` loop/throttle aggregates)
/// - `AI_AGENT_MI_COGNITIVE_SIGNIN_KQL` (`AADManagedIdentitySignInLogs` cognitive token activity)
/// - `AI_AGENT_GPU_VNET_FLOW_AGGREGATE_KQL` (`NTANetAnalytics` flows toward open-weight GPU LLM ports)
#[must_use]
pub fn parse_ai_agent_discovery_telemetry_logs(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = normalize_telemetry_rows(payload);
    let mut signals = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let ts = ts_ms_field(row, default_ts_ms);
        let resource_id = str_field(row, &["_ResourceId", "ResourceId", "resourceId"]);

        let call_count = u64_field(row, &["call_count", "callCount"]);
        let throttle_errors = u64_field(row, &["throttle_errors", "throttleErrors"]);
        if call_count >= 2 {
            let app_role = str_field(row, &["AppRoleName", "appRoleName"]);
            let op_id = str_field(row, &["OperationId", "operationId"]);
            let actor = if !app_role.is_empty() {
                app_role
            } else if !resource_id.is_empty() {
                resource_id
            } else {
                "workload-agent"
            };
            let target = if !resource_id.is_empty() {
                resource_id
            } else {
                actor
            };
            let is_runaway = call_count >= 8 || throttle_errors >= 15;
            signals.push(SecurityActivitySignal {
                signal_id: format!("ai-agent-loop-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: if is_runaway {
                    ActivitySignalKind::AutonomousAgentRecursionBurst
                } else {
                    ActivitySignalKind::AiEndpointUsageSpike
                },
                anomaly_score_x100: if is_runaway { 520 } else { 260 },
                detail: format!(
                    "Zero-Content AI agent AppDependencies loop observed (op={op_id}, calls={call_count}, throttle_429_503={throttle_errors})"
                ),
            });
            if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
                break;
            }
            continue;
        }

        let token_requests = u64_field(row, &["token_requests", "tokenRequests"]);
        if token_requests > 0 {
            let spn = str_field(row, &["ServicePrincipalId", "servicePrincipalId"]);
            let res_disp = str_field(row, &["ResourceDisplayName", "resourceDisplayName"]);
            let actor = if !spn.is_empty() { spn } else { "managed-identity" };
            let target = if !resource_id.is_empty() {
                resource_id
            } else if !res_disp.is_empty() {
                res_disp
            } else {
                "azure-ai-cognitive"
            };
            signals.push(SecurityActivitySignal {
                signal_id: format!("ai-agent-mi-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::AiEndpointUsageSpike,
                anomaly_score_x100: if token_requests >= 500 { 410 } else { 210 },
                detail: format!(
                    "Managed Identity cognitive/AI Foundry token acquisition observed (target={res_disp}, requests={token_requests})"
                ),
            });
            if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
                break;
            }
            continue;
        }

        let total_flows = u64_field(row, &["total_flows", "totalFlows", "AllowedOutFlows"]);
        let dest_port = u64_field(row, &["DestPort", "destPort"]);
        if total_flows > 0
            && matches!(
                dest_port,
                8000 | 8001 | 11434 | 30000 | 8080 | 4000 | 1234 | 9000 | 8081
            )
        {
            let vm = str_field(row, &["VM_s", "vm", "Subnet_s"]);
            let actor = if !vm.is_empty() { vm } else { "vnet-workload" };
            let target = if !resource_id.is_empty() {
                resource_id
            } else {
                "self-hosted-gpu-llm"
            };
            signals.push(SecurityActivitySignal {
                signal_id: format!("ai-agent-gpu-flow-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor.to_string(),
                target_node_id: target.to_string(),
                kind: ActivitySignalKind::AiEndpointUsageSpike,
                anomaly_score_x100: if total_flows >= 1_000 { 430 } else { 240 },
                detail: format!(
                    "VNet flow aggregate toward open-weight GPU LLM serving port {dest_port} (flows={total_flows})"
                ),
            });
            if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
                break;
            }
            continue;
        }

        let prompt_tokens = u64_field(row, &["promptTokens_d", "promptTokens"]);
        let completion_tokens = u64_field(row, &["completionTokens_d", "completionTokens"]);
        let auth_type = str_field(row, &["authType_s", "authType", "AuthType"]);
        if prompt_tokens > 0 || completion_tokens > 0 || !auth_type.is_empty() {
            let auth_low = auth_type.to_ascii_lowercase();
            let is_api_key = auth_low.contains("key") || auth_low.contains("subscription");
            let target = if !resource_id.is_empty() {
                resource_id
            } else {
                "azure-openai-diagnostics"
            };
            signals.push(SecurityActivitySignal {
                signal_id: format!("ai-agent-diag-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: target.to_string(),
                target_node_id: target.to_string(),
                kind: if is_api_key {
                    ActivitySignalKind::UnapprovedAiResourceCreated
                } else {
                    ActivitySignalKind::AiEndpointUsageSpike
                },
                anomaly_score_x100: if is_api_key { 390 } else { 220 },
                detail: format!(
                    "Zero-Content AzureDiagnostics LLM token/auth observation (prompt_tokens={prompt_tokens}, completion_tokens={completion_tokens}, auth={auth_type})"
                ),
            });
            if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
                break;
            }
        }
    }
    signals
}

/// Extracts structured Zero-Content `WorkloadTelemetryDeltaRecord` entries from any of the four
/// approved L1 AI agent discovery KQL query responses (`AppDependencies`, `AADManagedIdentitySignInLogs`,
/// `NTANetAnalytics`, `AzureDiagnostics`) for persistence into `state_kv` and inventory enrichment.
#[must_use]
pub fn extract_ai_agent_telemetry_deltas(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<fdai_contracts::ai_agent_discovery::WorkloadTelemetryDeltaRecord> {
    use fdai_contracts::ai_agent_discovery::{LlmEndpointAuthMode, WorkloadTelemetryDeltaRecord};

    let rows = normalize_telemetry_rows(payload);
    let mut out = Vec::new();
    for row in rows.iter().take(500) {
        let ts = ts_ms_field(row, default_ts_ms);
        let resource_id = str_field(row, &["_ResourceId", "ResourceId", "resourceId"]).to_string();
        let app_role_name = str_field(row, &["AppRoleName", "appRoleName"]).to_string();
        let call_count = u64_field(row, &["call_count", "callCount"]);
        if call_count >= 2 {
            let throttle_errors = u64_field(row, &["throttle_errors", "throttleErrors"]);
            let p95_duration_ms = u64_field(row, &["p95_duration_ms", "DurationMs"]);
            let distinct_targets = u64_field(row, &["distinct_targets", "distinctTargets"]);
            let mut targets = Vec::new();
            if let Some(arr) = row.get("targets").and_then(Value::as_array) {
                for t in arr.iter().take(16) {
                    if let Some(s) = t.as_str() {
                        if !s.trim().is_empty() {
                            targets.push(s.trim().to_string());
                        }
                    }
                }
            }
            if targets.is_empty() {
                let single = str_field(row, &["Target", "target"]);
                if !single.is_empty() {
                    targets.push(single.to_string());
                }
            }
            let loop_depth = u32::try_from(call_count.min(64)).unwrap_or(64);
            out.push(WorkloadTelemetryDeltaRecord {
                resource_id,
                app_role_name,
                dependency_targets: targets,
                operation_loop_depths: vec![loop_depth],
                tool_target_count: u32::try_from(distinct_targets.saturating_sub(1)).unwrap_or(0),
                call_count_24h: call_count,
                error_429_503_count_24h: throttle_errors,
                p95_duration_ms,
                event_time_ms: ts,
                observed_surfaces: vec![String::from("app_dependencies")],
                ..Default::default()
            });
            continue;
        }

        let token_requests = u64_field(row, &["token_requests", "tokenRequests"]);
        if token_requests > 0 {
            let principal_id =
                str_field(row, &["ServicePrincipalId", "servicePrincipalId"]).to_string();
            let caller_arm_id = str_field(row, &["_ResourceId"]).to_string();
            let res_disp = str_field(row, &["ResourceDisplayName", "resourceDisplayName"]);
            let audience = if !res_disp.is_empty() {
                res_disp.to_string()
            } else {
                String::from("Cognitive Services")
            };
            out.push(WorkloadTelemetryDeltaRecord {
                resource_id: if !caller_arm_id.is_empty() {
                    caller_arm_id
                } else if principal_id.is_empty() {
                    resource_id
                } else {
                    String::new()
                },
                app_role_name,
                principal_id,
                mi_cognitive_audiences: vec![audience],
                auth_mode: LlmEndpointAuthMode::ManagedIdentity,
                event_time_ms: ts,
                observed_surfaces: vec![String::from("mi_signin")],
                ..Default::default()
            });
            continue;
        }

        let total_flows = u64_field(row, &["total_flows", "totalFlows", "AllowedOutFlows"]);
        let dest_port = u64_field(row, &["DestPort", "destPort"]);
        if total_flows > 0
            && matches!(
                dest_port,
                8000 | 8001 | 11434 | 30000 | 8080 | 4000 | 1234 | 9000 | 8081
            )
        {
            let vm = str_field(row, &["VM_s", "vm"]).to_string();
            let src_subnet = str_field(row, &["Subnet_s", "subnet"]).to_string();
            let dest_ip = str_field(row, &["DestIP", "destIp", "DestIp"]).to_string();
            let dest_subnet = str_field(row, &["DestSubnet_s", "destSubnet"]).to_string();
            let caller_ref = if !vm.is_empty() { vm } else { src_subnet };
            let dest_ref = if !dest_ip.is_empty() {
                dest_ip
            } else if !dest_subnet.is_empty() {
                dest_subnet
            } else {
                String::new()
            };
            let vnet_dests = if dest_ref.is_empty() {
                Vec::new()
            } else {
                vec![(
                    dest_ref,
                    u16::try_from(dest_port).unwrap_or(8000),
                    total_flows,
                )]
            };
            out.push(WorkloadTelemetryDeltaRecord {
                resource_id: if !resource_id.is_empty() {
                    resource_id
                } else {
                    caller_ref.clone()
                },
                app_role_name: if !app_role_name.is_empty() {
                    app_role_name
                } else {
                    caller_ref
                },
                vnet_flow_destinations: vnet_dests,
                event_time_ms: ts,
                observed_surfaces: vec![String::from("vnet_flow")],
                ..Default::default()
            });
            continue;
        }

        let prompt_tokens = u64_field(row, &["promptTokens_d", "promptTokens"]);
        let completion_tokens = u64_field(row, &["completionTokens_d", "completionTokens"]);
        let auth_type = str_field(row, &["authType_s", "authType", "AuthType"]);
        if prompt_tokens > 0 || completion_tokens > 0 || !auth_type.is_empty() {
            let auth_low = auth_type.to_ascii_lowercase();
            let auth_mode = if auth_low.contains("aad")
                || auth_low.contains("entra")
                || auth_low.contains("managed")
                || auth_low.contains("oauth")
            {
                LlmEndpointAuthMode::ManagedIdentity
            } else if auth_low.contains("key") || auth_low.contains("subscription") {
                LlmEndpointAuthMode::ApiKey
            } else {
                LlmEndpointAuthMode::Unknown
            };
            let p95_duration_ms = u64_field(row, &["DurationMs", "durationMs"]);
            let status_code = str_field(row, &["ResultSignature", "ResultType"]);
            let is_throttle = status_code == "429" || status_code == "503";
            out.push(WorkloadTelemetryDeltaRecord {
                resource_id,
                app_role_name,
                prompt_token_series: if prompt_tokens > 0 {
                    vec![prompt_tokens]
                } else {
                    Vec::new()
                },
                call_count_24h: 1,
                est_prompt_tokens_24h: prompt_tokens,
                est_completion_tokens_24h: completion_tokens,
                error_429_503_count_24h: if is_throttle { 1 } else { 0 },
                p95_duration_ms,
                auth_mode,
                event_time_ms: ts,
                observed_surfaces: vec![String::from("azure_diagnostics")],
                ..Default::default()
            });
        }
    }
    out
}

/// Maximum retention window (24 hours) for persisted AI agent telemetry deltas.
pub const AI_AGENT_TELEMETRY_DELTA_TTL_MS: i64 = 86_400_000;
/// Bounded per-tenant workload delta cap sized for 50+ subscription fleets.
pub const MAX_TRACKED_AI_AGENT_DELTAS: usize = 2_048;

/// Deterministically merges raw per-row telemetry deltas into bounded per-workload aggregates,
/// optionally pruning records older than `AI_AGENT_TELEMETRY_DELTA_TTL_MS` when `now_ms > 0`
/// and aggregating duplicate `(dest, port)` VNet flow counters.
#[must_use]
pub fn merge_and_prune_ai_agent_telemetry_deltas(
    deltas: Vec<fdai_contracts::ai_agent_discovery::WorkloadTelemetryDeltaRecord>,
    now_ms: i64,
) -> Vec<fdai_contracts::ai_agent_discovery::WorkloadTelemetryDeltaRecord> {
    use fdai_contracts::ai_agent_discovery::{LlmEndpointAuthMode, WorkloadTelemetryDeltaRecord};

    let mut by_key: BTreeMap<String, WorkloadTelemetryDeltaRecord> = BTreeMap::new();
    for d in deltas {
        if now_ms > 0
            && d.event_time_ms > 0
            && now_ms.saturating_sub(d.event_time_ms) > AI_AGENT_TELEMETRY_DELTA_TTL_MS
        {
            continue;
        }
        let key = if !d.resource_id.trim().is_empty() {
            d.resource_id.trim().to_ascii_lowercase()
        } else if !d.principal_id.trim().is_empty() {
            format!("mi:{}", d.principal_id.trim().to_ascii_lowercase())
        } else if !d.app_role_name.trim().is_empty() {
            format!("role:{}", d.app_role_name.trim().to_ascii_lowercase())
        } else {
            continue;
        };
        if by_key.len() >= MAX_TRACKED_AI_AGENT_DELTAS && !by_key.contains_key(&key) {
            continue;
        }
        let entry = by_key.entry(key).or_insert_with(|| WorkloadTelemetryDeltaRecord {
            resource_id: d.resource_id.clone(),
            app_role_name: d.app_role_name.clone(),
            principal_id: d.principal_id.clone(),
            ..Default::default()
        });
        if entry.resource_id.is_empty() && !d.resource_id.is_empty() {
            entry.resource_id = d.resource_id;
        }
        if entry.app_role_name.is_empty() && !d.app_role_name.is_empty() {
            entry.app_role_name = d.app_role_name;
        }
        if entry.principal_id.is_empty() && !d.principal_id.is_empty() {
            entry.principal_id = d.principal_id;
        }
        for a in d.mi_cognitive_audiences {
            if entry.mi_cognitive_audiences.len() < 16 && !entry.mi_cognitive_audiences.contains(&a)
            {
                entry.mi_cognitive_audiences.push(a);
            }
        }
        for t in d.dependency_targets {
            if entry.dependency_targets.len() < 32 && !entry.dependency_targets.contains(&t) {
                entry.dependency_targets.push(t);
            }
        }
        for ld in d.operation_loop_depths {
            if entry.operation_loop_depths.len() < 64 {
                entry.operation_loop_depths.push(ld);
            }
        }
        entry.tool_target_count = entry.tool_target_count.max(d.tool_target_count);
        for (dest, port, cnt) in d.vnet_flow_destinations {
            if let Some(existing) = entry
                .vnet_flow_destinations
                .iter_mut()
                .find(|(ed, ep, _)| ed.eq_ignore_ascii_case(&dest) && *ep == port)
            {
                existing.2 = existing.2.saturating_add(cnt);
            } else if entry.vnet_flow_destinations.len() < 32 {
                entry.vnet_flow_destinations.push((dest, port, cnt));
            }
        }
        for pt in d.prompt_token_series {
            if entry.prompt_token_series.len() < 64 {
                entry.prompt_token_series.push(pt);
            }
        }
        entry.call_count_24h = entry.call_count_24h.saturating_add(d.call_count_24h);
        entry.est_prompt_tokens_24h = entry
            .est_prompt_tokens_24h
            .saturating_add(d.est_prompt_tokens_24h);
        entry.est_completion_tokens_24h = entry
            .est_completion_tokens_24h
            .saturating_add(d.est_completion_tokens_24h);
        entry.error_429_503_count_24h = entry
            .error_429_503_count_24h
            .saturating_add(d.error_429_503_count_24h);
        entry.p95_duration_ms = entry.p95_duration_ms.max(d.p95_duration_ms);
        if d.auth_mode == LlmEndpointAuthMode::ApiKey
            || (entry.auth_mode == LlmEndpointAuthMode::Unknown
                && d.auth_mode != LlmEndpointAuthMode::Unknown)
        {
            entry.auth_mode = d.auth_mode;
        }
        entry.event_time_ms = entry.event_time_ms.max(d.event_time_ms);
        for surf in d.observed_surfaces {
            if !entry.observed_surfaces.contains(&surf) {
                entry.observed_surfaces.push(surf);
            }
        }
    }
    by_key.into_values().collect()
}

/// Deterministically merges raw per-row telemetry deltas into bounded per-workload aggregates.
#[must_use]
pub fn merge_ai_agent_telemetry_deltas(
    deltas: Vec<fdai_contracts::ai_agent_discovery::WorkloadTelemetryDeltaRecord>,
) -> Vec<fdai_contracts::ai_agent_discovery::WorkloadTelemetryDeltaRecord> {
    merge_and_prune_ai_agent_telemetry_deltas(deltas, 0)
}
