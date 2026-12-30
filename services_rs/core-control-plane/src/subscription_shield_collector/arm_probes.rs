// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;

/// Evaluates raw provider-observed Azure ARM read-only JSON into a deterministic tri-state verdict:
/// `Some(true)` = defensive guard confirmed ABSENT/broken; `Some(false)` = guard confirmed ACTIVE;
/// `None` = inconclusive (fail-closed honest abstention).
#[must_use]
pub fn evaluate_arm_probe_payload(
    kind: AzureReadOnlyProbeKind,
    payload: &Value,
) -> (Option<bool>, String) {
    let props = payload.get("properties").unwrap_or(payload);
    match kind {
        AzureReadOnlyProbeKind::KeyVaultPurgeAndPrivateEndpoint => {
            let purge = props.get("enablePurgeProtection").and_then(Value::as_bool);
            let soft_delete = props.get("enableSoftDelete").and_then(Value::as_bool);
            let rbac_auth = props.get("enableRbacAuthorization").and_then(Value::as_bool);
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("");
            let exposed = purge == Some(false)
                || soft_delete == Some(false)
                || rbac_auth == Some(false)
                || pna.eq_ignore_ascii_case("enabled");
            let hardened = purge == Some(true)
                && soft_delete != Some(false)
                && rbac_auth != Some(false)
                && pna.eq_ignore_ascii_case("disabled");
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!(
                    "KeyVault purgeProtection={purge:?}, softDelete={soft_delete:?}, rbac={rbac_auth:?}, publicNetworkAccess={pna}"
                ),
            )
        }
        AzureReadOnlyProbeKind::StorageImmutabilityAndPublicAccess => {
            let blob_pub = props.get("allowBlobPublicAccess").and_then(Value::as_bool);
            let shared_key = props.get("allowSharedKeyAccess").and_then(Value::as_bool);
            let https_only = props.get("supportsHttpsTrafficOnly").and_then(Value::as_bool);
            let min_tls = props
                .get("minimumTlsVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let weak_tls = !min_tls.is_empty() && !min_tls.eq_ignore_ascii_case("TLS1_2") && !min_tls.eq_ignore_ascii_case("TLS1_3");
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("");
            let worm = props
                .pointer("/immutableStorageWithVersioning/enabled")
                .and_then(Value::as_bool);
            let exposed = blob_pub == Some(true)
                || shared_key == Some(true)
                || https_only == Some(false)
                || weak_tls
                || pna.eq_ignore_ascii_case("enabled")
                || worm == Some(false);
            let hardened = blob_pub == Some(false)
                && shared_key == Some(false)
                && https_only != Some(false)
                && !weak_tls
                && pna.eq_ignore_ascii_case("disabled")
                && worm == Some(true);
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!(
                    "Storage blobPublic={blob_pub:?}, sharedKey={shared_key:?}, httpsOnly={https_only:?}, minTls={min_tls}, pna={pna}, worm={worm:?}"
                ),
            )
        }
        AzureReadOnlyProbeKind::DatabasePrivateAndAadAuth => {
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .or_else(|| props.pointer("/network/publicNetworkAccess").and_then(Value::as_str))
                .unwrap_or("");
            let aad_only = props
                .pointer("/administrators/azureADOnlyAuthentication")
                .and_then(Value::as_bool)
                .or_else(|| {
                    props
                        .pointer("/authConfig/activeDirectoryAuth")
                        .and_then(Value::as_str)
                        .map(|s| s.eq_ignore_ascii_case("enabled"))
                });
            let pwd_auth = props
                .pointer("/authConfig/passwordAuth")
                .and_then(Value::as_str)
                .map(|s| s.eq_ignore_ascii_case("enabled"));
            let exposed = pna.eq_ignore_ascii_case("enabled")
                || aad_only == Some(false)
                || pwd_auth == Some(true);
            let hardened = pna.eq_ignore_ascii_case("disabled")
                && aad_only == Some(true)
                && pwd_auth != Some(true);
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!("Database pna={pna}, aadOnly={aad_only:?}, pwdAuth={pwd_auth:?}"),
            )
        }
        AzureReadOnlyProbeKind::AcrSignedRegistryAndPrivateAccess => {
            let admin_en = props.get("adminUserEnabled").and_then(Value::as_bool);
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("");
            let trust = props
                .pointer("/policies/trustPolicy/status")
                .and_then(Value::as_str)
                .unwrap_or("");
            let exposed = admin_en == Some(true)
                || pna.eq_ignore_ascii_case("enabled")
                || trust.eq_ignore_ascii_case("disabled");
            let hardened = admin_en == Some(false)
                && pna.eq_ignore_ascii_case("disabled")
                && trust.eq_ignore_ascii_case("enabled");
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!("ACR adminUser={admin_en:?}, pna={pna}, trustPolicy={trust}"),
            )
        }
        AzureReadOnlyProbeKind::AiEndpointPrivateAndManagedAuth => {
            let disable_local = props.get("disableLocalAuth").and_then(Value::as_bool);
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("");
            let exposed = disable_local == Some(false) || pna.eq_ignore_ascii_case("enabled");
            let hardened = disable_local == Some(true) && pna.eq_ignore_ascii_case("disabled");
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!("AI Endpoint disableLocalAuth={disable_local:?}, pna={pna}"),
            )
        }
        AzureReadOnlyProbeKind::K8sSubjectAccessReview => {
            let rbac = props.get("enableRBAC").and_then(Value::as_bool);
            let local_disabled = props.get("disableLocalAccounts").and_then(Value::as_bool);
            let priv_cluster = props
                .pointer("/apiServerAccessProfile/enablePrivateCluster")
                .and_then(Value::as_bool);
            if let Some(sar) = parse_k8s_subject_access_review(payload, "aks-workload") {
                return (Some(sar.exposed), sar.detail);
            }
            let exposed = rbac == Some(false)
                || local_disabled == Some(false)
                || priv_cluster == Some(false);
            let hardened = rbac == Some(true)
                && local_disabled == Some(true)
                && priv_cluster == Some(true);
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!("AKS rbac={rbac:?}, disableLocalAccounts={local_disabled:?}, privateCluster={priv_cluster:?}"),
            )
        }
        AzureReadOnlyProbeKind::EffectiveNsgRules => {
            let findings = parse_effective_security_rules(payload, "arm-effective-nsg");
            if !findings.is_empty() {
                (Some(true), findings[0].detail.clone())
            } else if payload.get("value").and_then(Value::as_array).is_some() {
                (Some(false), String::from("No open Internet/AzureCloud inbound allow rules in effective NSG"))
            } else {
                (None, String::from("Inconclusive effective NSG response"))
            }
        }
        AzureReadOnlyProbeKind::ArmCheckAccess => {
            let findings = parse_arm_check_access(payload, "principal", "scope");
            if !findings.is_empty() {
                return (Some(true), findings[0].detail.clone());
            }
            if let Some(arr) = payload.get("value").and_then(Value::as_array) {
                let has_broad_role = arr.iter().any(|r| {
                    let role = r
                        .pointer("/properties/roleDefinitionId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let has_abac = r
                        .pointer("/properties/condition")
                        .and_then(Value::as_str)
                        .is_some_and(|c| !c.trim().is_empty());
                    !has_abac
                        && (role.contains("8e3af657-a8ff-443c-a75c-2fe8c4bcb635")
                            || role.contains("b24988ac-6180-42a0-ab88-20f7382dd24c")
                            || role.contains("18d7d88d-d35e-4fb5-a5c3-7773c20a72d9"))
                });
                if has_broad_role {
                    (
                        Some(true),
                        String::from("ARM roleAssignments confirmed broad Owner/Contributor/UAA without ABAC condition"),
                    )
                } else {
                    (
                        Some(false),
                        String::from("ARM checkAccess/roleAssignments confirmed least-privilege scoping"),
                    )
                }
            } else {
                (None, String::from("Inconclusive ARM checkAccess response"))
            }
        }
        AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog => {
            let count = payload
                .get("value")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            if payload.get("value").and_then(Value::as_array).is_some() {
                if count == 0 {
                    (
                        Some(true),
                        String::from("Zero active Azure Diagnostic Settings detected (telemetry blindspot)"),
                    )
                } else {
                    (
                        Some(false),
                        format!("{count} active Azure Diagnostic Settings verified"),
                    )
                }
            } else {
                (None, String::from("Inconclusive diagnostic settings response"))
            }
        }
        AzureReadOnlyProbeKind::ManagedIdentityImdsScope => {
            let role_count = payload
                .get("value")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            // Hardened (`AZHC-W2-04`): filter strictly to ServicePrincipal/ManagedIdentity assignments
            // lacking ABAC conditions so break-glass human Owners never trigger false-positive MI alerts.
            let has_priv = payload
                .get("value")
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter().any(|r| {
                        let ptype = r
                            .pointer("/properties/principalType")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let is_sp = ptype.eq_ignore_ascii_case("ServicePrincipal");
                        let has_abac = r
                            .pointer("/properties/condition")
                            .and_then(Value::as_str)
                            .is_some_and(|c| !c.trim().is_empty());
                        let role = r
                            .pointer("/properties/roleDefinitionId")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        is_sp
                            && !has_abac
                            && (role.contains("8e3af657-a8ff-443c-a75c-2fe8c4bcb635")
                                || role.contains("b24988ac-6180-42a0-ab88-20f7382dd24c")
                                || role.contains("18d7d88d-d35e-4fb5-a5c3-7773c20a72d9"))
                    })
                });
            if has_priv {
                (
                    Some(true),
                    format!("ServicePrincipal/Managed Identity holds broad Owner/Contributor/UAA role without ABAC ({role_count} assignments)"),
                )
            } else if payload.get("value").and_then(Value::as_array).is_some() {
                (
                    Some(false),
                    format!("ServicePrincipal/Managed Identity scoped without broad Owner/Contributor/UAA ({role_count} assignments)"),
                )
            } else {
                (None, String::from("Inconclusive Managed Identity RBAC scope response"))
            }
        }
        AzureReadOnlyProbeKind::DanglingDnsCheck => {
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("");
            let custom_domains_exposed = props
                .get("customDomains")
                .or_else(|| props.get("hostNames"))
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter().any(|d| {
                        d.get("dangling").and_then(Value::as_bool) == Some(true)
                            || d.get("verificationStatus")
                                .and_then(Value::as_str)
                                .is_some_and(|s| s.eq_ignore_ascii_case("unverified"))
                    })
                });
            if custom_domains_exposed {
                (Some(true), String::from("Unverified/dangling customDomains or hostNames detected"))
            } else if pna.eq_ignore_ascii_case("enabled") {
                (Some(true), String::from("Public endpoint exposed; verify DNS CNAME ownership"))
            } else if pna.eq_ignore_ascii_case("disabled") {
                (Some(false), String::from("Public endpoint disabled (no external DNS takeover surface)"))
            } else {
                (None, String::from("Inconclusive DNS probe response"))
            }
        }
        AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy => {
            // Hardened (`PII-HC-04`, Storm-2949 / offline SAS / cross-tenant copy):
            let cross_tenant = props
                .get("allowCrossTenantReplication")
                .and_then(Value::as_bool);
            let blob_pub = props.get("allowBlobPublicAccess").and_then(Value::as_bool);
            let shared_key = props.get("allowSharedKeyAccess").and_then(Value::as_bool);
            let sas_period = props
                .pointer("/sasPolicy/sasExpirationPeriod")
                .and_then(Value::as_str)
                .unwrap_or("");
            let default_act = props
                .pointer("/networkAcls/defaultAction")
                .and_then(Value::as_str)
                .unwrap_or("");
            let bypass = props
                .pointer("/networkAcls/bypass")
                .and_then(Value::as_str)
                .unwrap_or("");
            let exposed = cross_tenant == Some(true)
                || blob_pub == Some(true)
                || shared_key == Some(true)
                || default_act.eq_ignore_ascii_case("allow")
                || bypass.to_ascii_lowercase().contains("azureservices");
            let hardened = cross_tenant == Some(false)
                && blob_pub == Some(false)
                && shared_key == Some(false)
                && !sas_period.is_empty()
                && default_act.eq_ignore_ascii_case("deny")
                && !bypass.to_ascii_lowercase().contains("azureservices");
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!(
                    "StoragePII crossTenant={cross_tenant:?}, blobPub={blob_pub:?}, sharedKey={shared_key:?}, sasPeriod={sas_period}, aclDefault={default_act}, bypass={bypass}"
                ),
            )
        }
        AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking => {
            // Hardened (`PII-HC-05`, `AZHC-W3-08`, `AZHC-W3-25`, Snowflake/NPD/LastPass backup & unencrypted DB dump):
            let tde = props
                .get("transparentDataEncryption")
                .or_else(|| props.get("tdeEnabled"))
                .and_then(Value::as_bool);
            let allow_azure_ips = props.get("allowAzureIps").and_then(Value::as_bool);
            let auditing = props.get("auditingEnabled").and_then(Value::as_bool);
            let masking = props.get("dynamicDataMasking").and_then(Value::as_bool);
            let secure_transport = props
                .get("require_secure_transport")
                .and_then(Value::as_str)
                .unwrap_or("");
            let backup_retention_days = props
                .pointer("/backup/backupRetentionDays")
                .or_else(|| props.get("backupRetentionDays"))
                .and_then(Value::as_u64);
            let short_backup_retention = backup_retention_days.is_some_and(|d| d < 7);
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("");
            let exposed = tde == Some(false)
                || allow_azure_ips == Some(true)
                || auditing == Some(false)
                || masking == Some(false)
                || secure_transport.eq_ignore_ascii_case("off")
                || short_backup_retention
                || pna.eq_ignore_ascii_case("enabled");
            let hardened = tde == Some(true)
                && allow_azure_ips != Some(true)
                && auditing == Some(true)
                && masking != Some(false)
                && !secure_transport.eq_ignore_ascii_case("off")
                && !short_backup_retention
                && pna.eq_ignore_ascii_case("disabled");
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!(
                    "DbBackupPII tde={tde:?}, allowAzureIps={allow_azure_ips:?}, auditing={auditing:?}, masking={masking:?}, require_secure_transport={secure_transport}, backupRetentionDays={backup_retention_days:?}, pna={pna}"
                ),
            )
        }
        AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil => {
            // Hardened (`PII-HC-06`, `AZHC-W3-14`, AMPLS Open Mode cross-tenant exfil & cross-subscription diagnostic sinks):
            let ingest_mode = props
                .pointer("/accessModeSettings/ingestionAccessMode")
                .and_then(Value::as_str)
                .unwrap_or("");
            let query_mode = props
                .pointer("/accessModeSettings/queryAccessMode")
                .and_then(Value::as_str)
                .unwrap_or("");
            let cross_sub_sink = props
                .get("cross_subscription_diag_sink")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let external_diag_sink = cross_sub_sink
                || payload
                    .get("value")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| {
                        arr.iter().any(|d| {
                            d.pointer("/properties/eventHubAuthorizationRuleId")
                                .and_then(Value::as_str)
                                .is_some_and(|s| s.to_ascii_lowercase().contains("external"))
                                || d.pointer("/properties/storageAccountId")
                                    .and_then(Value::as_str)
                                    .is_some_and(|s| s.to_ascii_lowercase().contains("external"))
                        })
                    });
            let open_mode = ingest_mode.eq_ignore_ascii_case("open")
                || query_mode.eq_ignore_ascii_case("open");
            let private_only = ingest_mode.eq_ignore_ascii_case("PrivateOnly")
                && query_mode.eq_ignore_ascii_case("PrivateOnly")
                && !external_diag_sink;
            let verdict = if open_mode || external_diag_sink {
                Some(true)
            } else if private_only {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!(
                    "MonitorAmplsPII ingestionAccessMode={ingest_mode}, queryAccessMode={query_mode}, externalDiagSink={external_diag_sink}, crossSubSink={cross_sub_sink}"
                ),
            )
        }
        AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary => {
            // Hardened (`PII-HC-07`, `AZHC-W3-24`, APIM/App CORS `*`, FTPS/HTTPS/TLS, AI/RAG/MCP outboundDataExfiltration):
            let disable_local = props.get("disableLocalAuth").and_then(Value::as_bool);
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("");
            let outbound_exfil = props
                .get("outboundDataExfiltration")
                .and_then(Value::as_str)
                .unwrap_or("");
            let wildcard_cors = props
                .pointer("/cors/allowedOrigins")
                .and_then(Value::as_array)
                .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some("*")));
            let ftps_state = props
                .get("ftpsState")
                .and_then(Value::as_str)
                .unwrap_or("");
            let https_only = props.get("httpsOnly").and_then(Value::as_bool);
            let min_tls = props
                .get("minTlsVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let weak_transport = ftps_state.eq_ignore_ascii_case("AllAllowed")
                || https_only == Some(false)
                || matches!(min_tls, "1.0" | "1.1");
            let exposed = disable_local == Some(false)
                || pna.eq_ignore_ascii_case("enabled")
                || outbound_exfil.eq_ignore_ascii_case("allowed")
                || wildcard_cors
                || weak_transport;
            let hardened = disable_local == Some(true)
                && pna.eq_ignore_ascii_case("disabled")
                && !outbound_exfil.eq_ignore_ascii_case("allowed")
                && !wildcard_cors
                && !weak_transport;
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!(
                    "ApiRagPII disableLocalAuth={disable_local:?}, pna={pna}, outboundDataExfiltration={outbound_exfil}, wildcardCors={wildcard_cors}, ftpsState={ftps_state}, httpsOnly={https_only:?}, minTlsVersion={min_tls}"
                ),
            )
        }
        AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary => {
            // Hardened (`DISK-SNAP-08`, `DS-RT-03, 04, 11, 13, 16`, `PII-EXF-06`, `PII-EXF-57..60`):
            // Azure runtime defaults omitted `networkAccessPolicy` to `AllowAll` and omitted `dataAccessAuthMode` to `None`!
            let net_policy = props
                .get("networkAccessPolicy")
                .and_then(Value::as_str)
                .unwrap_or("");
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("");
            let auth_mode = props
                .get("dataAccessAuthMode")
                .and_then(Value::as_str)
                .unwrap_or("");
            let disk_state = props
                .get("diskState")
                .and_then(Value::as_str)
                .unwrap_or("");
            let disk_access_id = props
                .get("diskAccessId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let encryption_type = props
                .pointer("/encryption/type")
                .and_then(Value::as_str)
                .unwrap_or("EncryptionAtRestWithPlatformKey");
            let cross_sub_copy = props
                .get("cross_subscription_source")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let cross_sub_disk_access = props
                .get("cross_sub_disk_access")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let active_sas = disk_state.eq_ignore_ascii_case("ActiveSAS")
                || props
                    .get("any_active_sas_snapshot")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                || props
                    .get("any_active_sas_disk")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            let fanout_allow_all = props
                .get("any_allow_all_snapshot_or_disk")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let has_any_disk_props = !props.as_object().map_or(true, |m| m.is_empty());
            // Fail-closed Azure default (`DS-RT-03`): omitted networkAccessPolicy when pna != Disabled means AllowAll
            let implicit_allow_all =
                has_any_disk_props && net_policy.is_empty() && !pna.eq_ignore_ascii_case("Disabled");
            let missing_private_link =
                net_policy.eq_ignore_ascii_case("AllowPrivate") && disk_access_id.trim().is_empty();
            let unauth_sas = has_any_disk_props
                && (auth_mode.is_empty() || !auth_mode.eq_ignore_ascii_case("AzureActiveDirectory"));
            let exposed = active_sas
                || fanout_allow_all
                || cross_sub_copy
                || cross_sub_disk_access
                || net_policy.eq_ignore_ascii_case("AllowAll")
                || implicit_allow_all
                || pna.eq_ignore_ascii_case("Enabled")
                || unauth_sas
                || missing_private_link;
            let locked_net = net_policy.eq_ignore_ascii_case("DenyAll")
                || (net_policy.eq_ignore_ascii_case("AllowPrivate")
                    && !disk_access_id.trim().is_empty()
                    && !cross_sub_disk_access);
            let hardened = locked_net
                && !pna.eq_ignore_ascii_case("Enabled")
                && auth_mode.eq_ignore_ascii_case("AzureActiveDirectory")
                && !active_sas
                && !fanout_allow_all
                && !cross_sub_copy
                && !cross_sub_disk_access;
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!(
                    "ComputeDiskSnap networkAccessPolicy={net_policy}, implicitAllowAll={implicit_allow_all}, pna={pna}, dataAccessAuthMode={auth_mode}, diskState={disk_state}, activeSas={active_sas}, crossSub={cross_sub_copy}, crossSubDiskAccess={cross_sub_disk_access}, encryptionType={encryption_type}"
                ),
            )
        }
        AzureReadOnlyProbeKind::ConditionalAccessRopcPolicy => {
            let block_legacy = props
                .get("blocksLegacyAuthOrRopc")
                .and_then(Value::as_bool);
            let verdict = match block_legacy {
                Some(false) => Some(true),
                Some(true) => Some(false),
                None => None,
            };
            (
                verdict,
                format!("ConditionalAccessRopcPolicy blocksLegacyAuthOrRopc={block_legacy:?}"),
            )
        }
        AzureReadOnlyProbeKind::AiDiagnosticSettingsCoverage => {
            let settings = payload.get("value").and_then(Value::as_array);
            let has_ai_logs = settings.is_some_and(|arr| {
                arr.iter().any(|s| {
                    s.pointer("/properties/logs")
                        .and_then(Value::as_array)
                        .is_some_and(|logs| {
                            logs.iter().any(|l| {
                                let enabled = l.get("enabled").and_then(Value::as_bool).unwrap_or(false);
                                let cat = l.get("category").or_else(|| l.get("categoryGroup")).and_then(Value::as_str).unwrap_or("");
                                enabled && (cat.eq_ignore_ascii_case("RequestResponse") || cat.eq_ignore_ascii_case("Audit") || cat.eq_ignore_ascii_case("allLogs"))
                            })
                        })
                })
            });
            let verdict = match settings {
                Some(_) if has_ai_logs => Some(false),
                Some(_) => Some(true),
                None => None,
            };
            (
                verdict,
                format!("AiDiagnosticSettingsCoverage hasRequestResponseOrAudit={has_ai_logs}"),
            )
        }
        AzureReadOnlyProbeKind::AiPolicyAndLocalAuth => {
            let disable_local = props.get("disableLocalAuth").and_then(Value::as_bool);
            let pna = props
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("");
            let net_default_allow = props
                .pointer("/networkAcls/defaultAction")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case("Allow"));
            let defender_disabled = props
                .get("defenderForAiDisabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let weak_rai_policy = props
                .get("weakRaiPolicyObserved")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let high_cap_deployment = props
                .get("highCapacityDeploymentObserved")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            // Azure Cognitive Services / AOAI defaults: omitted `disableLocalAuth` = false (local keys ENABLED),
            // omitted `publicNetworkAccess` = Enabled. Treat omitted properties fail-closed as exposed!
            let local_auth_enabled = !disable_local.unwrap_or(false);
            let public_enabled = pna.is_empty() || pna.eq_ignore_ascii_case("Enabled");
            let exposed = local_auth_enabled
                || public_enabled
                || net_default_allow
                || defender_disabled
                || weak_rai_policy
                || high_cap_deployment;
            let hardened = disable_local == Some(true)
                && pna.eq_ignore_ascii_case("Disabled")
                && !net_default_allow
                && !defender_disabled
                && !weak_rai_policy;
            let verdict = if exposed {
                Some(true)
            } else if hardened {
                Some(false)
            } else {
                None
            };
            (
                verdict,
                format!(
                    "AiPolicyAndLocalAuth disableLocalAuth={disable_local:?}, publicNetworkAccess={pna}, networkDefaultAllow={net_default_allow}, defenderDisabled={defender_disabled}, weakRai={weak_rai_policy}, highCapDep={high_cap_deployment}"
                ),
            )
        }
        AzureReadOnlyProbeKind::ManagementGroupNestedRbac => {
            let standing_bypass = payload
                .get("value")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter().any(|ra| {
                        let scope = ra.pointer("/properties/scope").and_then(Value::as_str).unwrap_or("");
                        let role = ra.pointer("/properties/roleDefinitionId").and_then(Value::as_str).unwrap_or("");
                        let is_mg = scope == "/" || scope.to_ascii_lowercase().contains("managementgroups");
                        let is_priv = role.ends_with("8e3af657-a8ff-443c-a75c-2fe8c4bcb635")
                            || role.ends_with("36243c78-bf99-498c-9df9-86d9f8d28608")
                            || role.ends_with("18d7d88d-d35e-4fb5-a5c3-7773c20a72d9");
                        is_mg && is_priv
                    })
                });
            (
                standing_bypass,
                format!("ManagementGroupNestedRbac standingPolicyBypass={standing_bypass:?}"),
            )
        }
        AzureReadOnlyProbeKind::EntraAppCredentialAndConsent => {
            let has_secret_or_risky_grant = props
                .get("passwordCredentials")
                .and_then(Value::as_array)
                .map(|creds| !creds.is_empty());
            (
                has_secret_or_risky_grant,
                format!("EntraAppCredentialAndConsent hasPasswordCredentials={has_secret_or_risky_grant:?}"),
            )
        }
    }
}

/// Executes planned zero-mutation read-only Azure probes (`Method::GET` / read-only `POST` only;
/// never `PUT`/`PATCH`/`DELETE`) using Keyless Azure OAuth and produces signed `sha256:`
/// `AzureReadOnlyProbeOutcomeContract` receipts plus a `budget_exhausted` flag.
pub async fn execute_azure_readonly_probes_live(
    subscription_id: &str,
    plans: &[AzureReadOnlyProbePlanContract],
    arm_base_override: Option<&str>,
    allow_loopback_test: bool,
) -> (Vec<AzureReadOnlyProbeOutcomeContract>, bool) {
    let Ok(arm_base) = validate_arm_base_url(
        arm_base_override.unwrap_or(AZURE_ARM_BASE_URL),
        allow_loopback_test,
    ) else {
        return (Vec::new(), false);
    };
    let Ok(adapter) = KeylessAzureAdapter::try_new(None) else {
        return (Vec::new(), false);
    };
    let imds_override = std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok();
    let token = if allow_loopback_test && arm_base_override.is_some() {
        String::from("loopback-readonly-probe-token")
    } else {
        match adapter
            .acquire_bearer_token(AZURE_ARM_RESOURCE_SCOPE, imds_override.as_deref())
            .await
        {
            Ok(t) => t,
            Err(_) => return (Vec::new(), false),
        }
    };

    let started = std::time::Instant::now();
    let mut budget_exhausted = false;
    let mut outcomes = Vec::new();
    let mut seen_live_probe_keys: BTreeSet<(String, AzureReadOnlyProbeKind)> = BTreeSet::new();

    for plan in plans.iter().take(MAX_AUTONOMOUS_PROBES_PER_CYCLE) {
        if started.elapsed() >= MAX_PROBE_CYCLE_BUDGET {
            budget_exhausted = true;
            break;
        }
        if !plan.read_only_guaranteed || plan.execution_authority {
            continue;
        }
        if !seen_live_probe_keys.insert((plan.target_resource_id.trim().to_string(), plan.probe_kind))
        {
            continue;
        }

        let api_ver = arm_api_version_for_probe(plan.probe_kind);
        let now_ms = current_unix_ms();

        let is_sub_level_probe = matches!(
            plan.probe_kind,
            AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog
                | AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil
                | AzureReadOnlyProbeKind::ArmCheckAccess
                | AzureReadOnlyProbeKind::ManagedIdentityImdsScope
        );
        let target_path = if is_sub_level_probe {
            format!("/subscriptions/{}", subscription_id.trim())
        } else {
            match validate_azure_arm_resource_id(&plan.target_resource_id, subscription_id) {
                Ok(p) => p,
                Err(_) => {
                    // Hardened (`AZHC-W2-03`): NEVER fall back to subscription root for resource-specific probes!
                    let digest = fdai_domain_core::ontology_catalog::sha256_prefixed(
                        format!("invalid_or_unqualified_arm_resource_id:{}:{now_ms}", plan.probe_id)
                            .as_bytes(),
                    );
                    outcomes.push(AzureReadOnlyProbeOutcomeContract {
                        probe_id: plan.probe_id.clone(),
                        hypothesis_id: plan.hypothesis_id.clone(),
                        target_resource_id: plan.target_resource_id.clone(),
                        probe_kind: plan.probe_kind,
                        control_confirmed_absent: None,
                        observed_at_ms: now_ms,
                        freshness_seconds: 0,
                        source_authority: trusted_authority_for_probe(plan.probe_kind).to_string(),
                        evidence_digest: digest,
                        detail: String::from("invalid_or_unqualified_arm_resource_id"),
                    });
                    continue;
                }
            }
        };

        let (method, url, body) = match plan.probe_kind {
            AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog => (
                Method::GET,
                format!(
                    "{arm_base}/subscriptions/{}/providers/Microsoft.Insights/diagnosticSettings?api-version={api_ver}",
                    subscription_id.trim()
                ),
                None,
            ),
            AzureReadOnlyProbeKind::AiDiagnosticSettingsCoverage => (
                Method::GET,
                format!(
                    "{arm_base}{target_path}/providers/Microsoft.Insights/diagnosticSettings?api-version=2021-05-01-preview"
                ),
                None,
            ),
            AzureReadOnlyProbeKind::ManagementGroupNestedRbac => (
                Method::GET,
                format!(
                    "{arm_base}/subscriptions/{}/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01",
                    subscription_id.trim()
                ),
                None,
            ),
            AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil => (
                Method::GET,
                format!(
                    "{arm_base}/subscriptions/{}/providers/Microsoft.Insights/privateLinkScopes?api-version=2021-07-01-preview",
                    subscription_id.trim()
                ),
                None,
            ),
            AzureReadOnlyProbeKind::EffectiveNsgRules => (
                Method::POST,
                format!("{arm_base}{target_path}/effectiveNetworkSecurityGroups?api-version={api_ver}"),
                Some(json!({})),
            ),
            AzureReadOnlyProbeKind::ArmCheckAccess
            | AzureReadOnlyProbeKind::ManagedIdentityImdsScope => (
                Method::GET,
                format!(
                    "{arm_base}/subscriptions/{}/providers/Microsoft.Authorization/roleAssignments?api-version={api_ver}",
                    subscription_id.trim()
                ),
                None,
            ),
            _ => (
                Method::GET,
                format!("{arm_base}{target_path}?api-version={api_ver}"),
                None,
            ),
        };

        match tokio::time::timeout(
            LIVE_PROBE_REQUEST_TIMEOUT,
            send_arm_json(method, &url, &token, body),
        )
        .await
        {
            Ok(Ok(mut payload)) => {
                // Real Azure ARM sub-resource GET fan-out (`REAL-EXEC-04`):
                // Enrich parent resource JSON with Azure's separate child ARM endpoints where
                // SQL firewall/auditing/TDE, AMPLS/diagnosticSettings, Storage blobServices,
                // and AppService/APIM web CORS policies actually live.
                if started.elapsed() < MAX_PROBE_CYCLE_BUDGET {
                    enrich_arm_probe_with_subresources(
                        plan.probe_kind,
                        &arm_base,
                        subscription_id.trim(),
                        &target_path,
                        &token,
                        &mut payload,
                    )
                    .await;
                }
                let canonical = payload.to_string();
                let digest =
                    fdai_domain_core::ontology_catalog::sha256_prefixed(canonical.as_bytes());
                let (verdict, detail) = evaluate_arm_probe_payload(plan.probe_kind, &payload);
                outcomes.push(AzureReadOnlyProbeOutcomeContract {
                    probe_id: plan.probe_id.clone(),
                    hypothesis_id: plan.hypothesis_id.clone(),
                    target_resource_id: plan.target_resource_id.clone(),
                    probe_kind: plan.probe_kind,
                    control_confirmed_absent: verdict,
                    observed_at_ms: now_ms,
                    freshness_seconds: 0,
                    source_authority: trusted_authority_for_probe(plan.probe_kind).to_string(),
                    evidence_digest: digest,
                    detail: detail.chars().take(500).collect(),
                });
            }
            _ => {
                let digest = fdai_domain_core::ontology_catalog::sha256_prefixed(
                    format!("probe-inconclusive:{}:{now_ms}", plan.probe_id).as_bytes(),
                );
                outcomes.push(AzureReadOnlyProbeOutcomeContract {
                    probe_id: plan.probe_id.clone(),
                    hypothesis_id: plan.hypothesis_id.clone(),
                    target_resource_id: plan.target_resource_id.clone(),
                    probe_kind: plan.probe_kind,
                    control_confirmed_absent: None,
                    observed_at_ms: now_ms,
                    freshness_seconds: 0,
                    source_authority: trusted_authority_for_probe(plan.probe_kind).to_string(),
                    evidence_digest: digest,
                    detail: String::from(
                        "Read-only probe timed out, unreachable, or permission-denied (inconclusive)",
                    ),
                });
            }
        }
    }
    (outcomes, budget_exhausted)
}

/// Strictly read-only (`Method::GET`) Azure ARM sub-resource fan-out enriching parent ARM JSON
/// with real Azure child endpoints (`REAL-EXEC-04`):
/// - SQL: `/firewallRules`, `/auditingSettings/default`, `/databases/master/transparentDataEncryption/current`
/// - Monitor AMPLS: `/providers/Microsoft.Insights/privateLinkScopes` + `/diagnosticSettings`
/// - Storage: `/blobServices/default`
/// - AppService/API: `/config/web`
pub(super) async fn enrich_arm_probe_with_subresources(
    kind: AzureReadOnlyProbeKind,
    arm_base: &str,
    sub_id: &str,
    target_path: &str,
    token: &str,
    payload: &mut Value,
) {
    if !payload.get("properties").is_some_and(Value::is_object) {
        if let Some(obj) = payload.as_object_mut() {
            obj.entry("properties").or_insert_with(|| json!({}));
        }
    }

    match kind {
        AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking => {
            // 1. SQL/PG Firewall Rules: detect 0.0.0.0 AllowAllWindowsAzureIps or wide 0.0.0.0-255.255.255.255
            let fw_url = format!("{arm_base}{target_path}/firewallRules?api-version=2023-08-01-preview");
            if let Ok(Ok(fw)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &fw_url, token, None),
            )
            .await
            {
                let allow_azure_ips = fw
                    .get("value")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| {
                        arr.iter().any(|r| {
                            let s = r
                                .pointer("/properties/startIpAddress")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let e = r
                                .pointer("/properties/endIpAddress")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            s == "0.0.0.0" && (e == "0.0.0.0" || e == "255.255.255.255")
                        })
                    });
                if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                    props.insert(String::from("allowAzureIps"), Value::Bool(allow_azure_ips));
                }
            }
            // 2. Auditing Settings
            let aud_url = format!(
                "{arm_base}{target_path}/auditingSettings/default?api-version=2023-08-01-preview"
            );
            if let Ok(Ok(aud)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &aud_url, token, None),
            )
            .await
            {
                if let Some(st) = aud.pointer("/properties/state").and_then(Value::as_str) {
                    if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                        props.insert(
                            String::from("auditingEnabled"),
                            Value::Bool(st.eq_ignore_ascii_case("Enabled")),
                        );
                    }
                }
            }
            // 3. Transparent Data Encryption (TDE) across user databases (`AZHC-W3-08`) + PostgreSQL TLS
            let mut tde_states: Vec<bool> = Vec::new();
            let dbs_url = format!("{arm_base}{target_path}/databases?api-version=2023-08-01-preview");
            let mut db_names: Vec<String> = Vec::new();
            if let Ok(Ok(dbs)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &dbs_url, token, None),
            )
            .await
            {
                if let Some(arr) = dbs.get("value").and_then(Value::as_array) {
                    for db in arr.iter().take(4) {
                        if let Some(name) = db.get("name").and_then(Value::as_str) {
                            if !name.eq_ignore_ascii_case("master")
                                && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                            {
                                db_names.push(String::from(name));
                            }
                        }
                    }
                }
            }
            if db_names.is_empty() {
                db_names.push(String::from("master"));
            }
            for db_name in db_names {
                let tde_url = format!(
                    "{arm_base}{target_path}/databases/{db_name}/transparentDataEncryption/current?api-version=2023-08-01-preview"
                );
                if let Ok(Ok(tde)) = tokio::time::timeout(
                    LIVE_PROBE_REQUEST_TIMEOUT,
                    send_arm_json(Method::GET, &tde_url, token, None),
                )
                .await
                {
                    if let Some(st) = tde.pointer("/properties/state").and_then(Value::as_str) {
                        tde_states.push(st.eq_ignore_ascii_case("Enabled"));
                    }
                }
            }
            if !tde_states.is_empty() {
                if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                    props.insert(
                        String::from("transparentDataEncryption"),
                        Value::Bool(tde_states.iter().all(|&b| b)),
                    );
                }
            }
            if target_path.to_ascii_lowercase().contains("flexibleservers") {
                let pg_tls_url = format!(
                    "{arm_base}{target_path}/configurations/require_secure_transport?api-version=2023-12-01-preview"
                );
                if let Ok(Ok(cfg)) = tokio::time::timeout(
                    LIVE_PROBE_REQUEST_TIMEOUT,
                    send_arm_json(Method::GET, &pg_tls_url, token, None),
                )
                .await
                {
                    if let Some(val) = cfg.pointer("/properties/value").and_then(Value::as_str) {
                        if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut)
                        {
                            props.insert(
                                String::from("require_secure_transport"),
                                Value::String(val.to_string()),
                            );
                        }
                    }
                }
            }
        }
        AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil => {
            // Normalize AMPLS list (`value[]`) into `properties.accessModeSettings`
            if let Some(arr) = payload.get("value").and_then(Value::as_array) {
                let any_open = arr.iter().any(|s| {
                    let ing = s
                        .pointer("/properties/accessModeSettings/ingestionAccessMode")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let qry = s
                        .pointer("/properties/accessModeSettings/queryAccessMode")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    ing.eq_ignore_ascii_case("open") || qry.eq_ignore_ascii_case("open")
                });
                let all_private = !arr.is_empty()
                    && arr.iter().all(|s| {
                        let ing = s
                            .pointer("/properties/accessModeSettings/ingestionAccessMode")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let qry = s
                            .pointer("/properties/accessModeSettings/queryAccessMode")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        ing.eq_ignore_ascii_case("PrivateOnly")
                            && qry.eq_ignore_ascii_case("PrivateOnly")
                    });
                if any_open || all_private {
                    let mode = if any_open { "Open" } else { "PrivateOnly" };
                    if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut)
                    {
                        props.insert(
                            String::from("accessModeSettings"),
                            json!({ "ingestionAccessMode": mode, "queryAccessMode": mode }),
                        );
                    }
                }
            }
            // Also fetch subscription diagnosticSettings to check cross-subscription export targets (`AZHC-W3-14`)
            let diag_url = format!(
                "{arm_base}/subscriptions/{sub_id}/providers/Microsoft.Insights/diagnosticSettings?api-version=2021-05-01-preview"
            );
            if let Ok(Ok(diag)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &diag_url, token, None),
            )
            .await
            {
                if let Some(val) = diag.get("value").cloned() {
                    let sub_low = sub_id.trim().to_ascii_lowercase();
                    let cross_sub_sink = val.as_array().is_some_and(|arr| {
                        arr.iter().any(|d| {
                            ["/properties/storageAccountId", "/properties/eventHubAuthorizationRuleId", "/properties/workspaceId"]
                                .iter()
                                .any(|ptr| {
                                    d.pointer(ptr).and_then(Value::as_str).is_some_and(|rid| {
                                        let rlow = rid.to_ascii_lowercase();
                                        if let Some(rest) = rlow.split("/subscriptions/").nth(1) {
                                            let sink_sub = rest.split('/').next().unwrap_or("");
                                            !sink_sub.is_empty() && sink_sub != sub_low
                                        } else {
                                            false
                                        }
                                    })
                                })
                        })
                    });
                    if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                        props.insert(
                            String::from("cross_subscription_diag_sink"),
                            Value::Bool(cross_sub_sink),
                        );
                    }
                    if let Some(obj) = payload.as_object_mut() {
                        obj.insert(String::from("value"), val);
                    }
                }
            }
        }
        AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy => {
            let blob_url = format!("{arm_base}{target_path}/blobServices/default?api-version=2023-05-01");
            if let Ok(Ok(bs)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &blob_url, token, None),
            )
            .await
            {
                let soft_del = bs
                    .pointer("/properties/deleteRetentionPolicy/enabled")
                    .and_then(Value::as_bool);
                let versioning = bs
                    .pointer("/properties/isVersioningEnabled")
                    .and_then(Value::as_bool);
                if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                    if let Some(v) = soft_del {
                        props.insert(String::from("blobSoftDeleteEnabled"), Value::Bool(v));
                    }
                    if let Some(v) = versioning {
                        props.insert(String::from("blobVersioningEnabled"), Value::Bool(v));
                    }
                }
            }
        }
        AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary => {
            let web_url = format!("{arm_base}{target_path}/config/web?api-version=2023-12-01");
            if let Ok(Ok(cfg)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &web_url, token, None),
            )
            .await
            {
                if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                    if let Some(cors) = cfg.pointer("/properties/cors").cloned() {
                        props.insert(String::from("cors"), cors);
                    }
                    if let Some(ftps) = cfg.pointer("/properties/ftpsState").cloned() {
                        props.insert(String::from("ftpsState"), ftps);
                    }
                    if let Some(tls) = cfg.pointer("/properties/minTlsVersion").cloned() {
                        props.insert(String::from("minTlsVersion"), tls);
                    }
                }
            }
        }
        AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary => {
            // Check cross-subscription `creationData.sourceResourceId` and `diskAccessId` (`DISK-SNAP-08`, `DS-RT-04, 13, 16`)
            let sub_low = sub_id.trim().to_ascii_lowercase();
            let is_other_sub = |rid: &str| -> bool {
                let rlow = rid.to_ascii_lowercase();
                if let Some(rest) = rlow.split("/subscriptions/").nth(1) {
                    let s = rest.split('/').next().unwrap_or("");
                    !s.is_empty() && s != sub_low
                } else {
                    false
                }
            };
            let src_cross_sub = payload
                .pointer("/properties/creationData/sourceResourceId")
                .and_then(Value::as_str)
                .is_some_and(is_other_sub);
            let disk_access_cross_sub = payload
                .pointer("/properties/diskAccessId")
                .and_then(Value::as_str)
                .is_some_and(is_other_sub);
            if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                if src_cross_sub {
                    props.insert(String::from("cross_subscription_source"), Value::Bool(true));
                }
                if disk_access_cross_sub {
                    props.insert(String::from("cross_sub_disk_access"), Value::Bool(true));
                }
            }
            let mut any_allow_all_snapshot_or_disk = false;
            // 1. Fan-out GET subscription snapshots list for `ActiveSAS` & `AllowAll`
            let snaps_url = format!(
                "{arm_base}/subscriptions/{sub_id}/providers/Microsoft.Compute/snapshots?api-version=2024-03-02"
            );
            if let Ok(Ok(snaps)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &snaps_url, token, None),
            )
            .await
            {
                if let Some(arr) = snaps.get("value").and_then(Value::as_array) {
                    let any_active_sas = arr.iter().any(|s| {
                        s.pointer("/properties/diskState")
                            .and_then(Value::as_str)
                            .is_some_and(|st| st.eq_ignore_ascii_case("ActiveSAS"))
                    });
                    if arr.iter().any(|s| {
                        s.pointer("/properties/networkAccessPolicy")
                            .and_then(Value::as_str)
                            .is_some_and(|p| p.eq_ignore_ascii_case("AllowAll"))
                    }) {
                        any_allow_all_snapshot_or_disk = true;
                    }
                    if any_active_sas {
                        if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut)
                        {
                            props.insert(String::from("any_active_sas_snapshot"), Value::Bool(true));
                        }
                    }
                }
            }
            // 2. Fan-out GET subscription Managed Disks list for direct disk `ActiveSAS` & `AllowAll` (`DS-RT-04`)
            let disks_url = format!(
                "{arm_base}/subscriptions/{sub_id}/providers/Microsoft.Compute/disks?api-version=2024-03-02"
            );
            if let Ok(Ok(disks)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &disks_url, token, None),
            )
            .await
            {
                if let Some(arr) = disks.get("value").and_then(Value::as_array) {
                    let any_active_sas_disk = arr.iter().any(|d| {
                        d.pointer("/properties/diskState")
                            .and_then(Value::as_str)
                            .is_some_and(|st| st.eq_ignore_ascii_case("ActiveSAS"))
                    });
                    if arr.iter().any(|d| {
                        d.pointer("/properties/networkAccessPolicy")
                            .and_then(Value::as_str)
                            .is_some_and(|p| p.eq_ignore_ascii_case("AllowAll"))
                    }) {
                        any_allow_all_snapshot_or_disk = true;
                    }
                    if any_active_sas_disk {
                        if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut)
                        {
                            props.insert(String::from("any_active_sas_disk"), Value::Bool(true));
                        }
                    }
                }
            }
            if any_allow_all_snapshot_or_disk {
                if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                    props.insert(
                        String::from("any_allow_all_snapshot_or_disk"),
                        Value::Bool(true),
                    );
                }
            }
        }
        AzureReadOnlyProbeKind::AiPolicyAndLocalAuth => {
            // 1. Model deployments: inspect SKU/TPM/PTU capacity
            let dep_url = format!("{arm_base}{target_path}/deployments?api-version=2023-10-01-preview");
            if let Ok(Ok(deps)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &dep_url, token, None),
            )
            .await
            {
                let mut dep_count = 0_u64;
                let mut high_cap = false;
                if let Some(arr) = deps.get("value").and_then(Value::as_array) {
                    dep_count = arr.len() as u64;
                    for d in arr {
                        let sku_name = d.pointer("/sku/name").and_then(Value::as_str).unwrap_or("");
                        let cap = d.pointer("/sku/capacity").and_then(Value::as_u64).unwrap_or(0);
                        if sku_name.eq_ignore_ascii_case("ProvisionedManaged")
                            || (sku_name.to_ascii_lowercase().contains("global") && cap >= 250)
                            || cap >= 500
                        {
                            high_cap = true;
                        }
                    }
                }
                if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                    props.insert(String::from("deploymentsCount"), json!(dep_count));
                    props.insert(String::from("highCapacityDeploymentObserved"), Value::Bool(high_cap));
                }
            }
            // 2. RAI Policies (Content Filters / Prompt Shields)
            let rai_url = format!("{arm_base}{target_path}/raiPolicies?api-version=2023-10-01-preview");
            if let Ok(Ok(rais)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &rai_url, token, None),
            )
            .await
            {
                let weak_rai = rais
                    .get("value")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| {
                        arr.iter().any(|r| {
                            let mode = r.pointer("/properties/mode").and_then(Value::as_str).unwrap_or("");
                            let txt = r.to_string().to_ascii_lowercase();
                            mode.eq_ignore_ascii_case("Asynchronous_filter")
                                || txt.contains("\"blocking\":false")
                                || txt.contains("\"enabled\":false")
                        })
                    });
                if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                    props.insert(String::from("weakRaiPolicyObserved"), Value::Bool(weak_rai));
                }
            }
            // 3. Defender for AI Settings
            let def_url = format!("{arm_base}{target_path}/defenderForAISettings?api-version=2024-06-01-preview");
            if let Ok(Ok(defs)) = tokio::time::timeout(
                LIVE_PROBE_REQUEST_TIMEOUT,
                send_arm_json(Method::GET, &def_url, token, None),
            )
            .await
            {
                let def_disabled = defs
                    .get("value")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| {
                        arr.is_empty()
                            || arr.iter().all(|s| {
                                s.pointer("/properties/state")
                                    .and_then(Value::as_str)
                                    .is_some_and(|st| st.eq_ignore_ascii_case("Disabled"))
                            })
                    });
                if let Some(props) = payload.get_mut("properties").and_then(Value::as_object_mut) {
                    props.insert(String::from("defenderForAiDisabled"), Value::Bool(def_disabled));
                }
            }
        }
        _ => {}
    }
}

