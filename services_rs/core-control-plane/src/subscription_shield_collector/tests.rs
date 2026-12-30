// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_shield_gateway::project_azure_inventory_to_snapshot;
    use fdai_domain_core::subscription_security_shield::evaluate_subscription_defense;

    #[test]
    fn arm_url_validator_blocks_ssrf_and_allows_management_azure_com() {
        assert!(validate_arm_base_url("https://management.azure.com/", false).is_ok());
        assert!(validate_arm_base_url("https://evil.example.com", false).is_err());
        assert!(validate_arm_base_url("http://169.254.169.254", true).is_err());
        assert!(validate_arm_base_url("http://127.0.0.1:18080", false).is_err());
        assert!(validate_arm_base_url("http://127.0.0.1:18080", true).is_ok());
        assert!(validate_arm_base_url("http://127.0.0.1:80@evil.example", true).is_err());

        // ARM resource ID validator blocks path traversal, query injection, and cross-sub scope escape
        assert!(validate_azure_arm_resource_id(
            "/subscriptions/sub-01/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-1",
            "sub-01"
        )
        .is_ok());
        assert!(validate_azure_arm_resource_id(
            "/subscriptions/sub-02/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-1",
            "sub-01"
        )
        .is_err());
        assert!(validate_azure_arm_resource_id(
            "/subscriptions/sub-01/resourceGroups/../other?api-version=1",
            "sub-01"
        )
        .is_err());

        // Read-only probe payload evaluators across Azure resource classes
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::DatabasePrivateAndAadAuth,
                &json!({ "properties": { "publicNetworkAccess": "Enabled", "authConfig": { "activeDirectoryAuth": "Disabled" } } })
            )
            .0,
            Some(true)
        );
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::AcrSignedRegistryAndPrivateAccess,
                &json!({ "properties": { "adminUserEnabled": false, "publicNetworkAccess": "Disabled", "policies": { "trustPolicy": { "status": "enabled" } } } })
            )
            .0,
            Some(false)
        );
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::DiagnosticTelemetryWatchdog,
                &json!({ "value": [] })
            )
            .0,
            Some(true)
        );
        // Wave-2 Red-Team assertions (AZHC-W2-03, 04, 07, 11, 15, 16, 20, 22)
        assert!(validate_azure_arm_resource_id(
            "/subscriptions/sub-01/resourceGroups/%2e%2e/providers/Microsoft.KeyVault/vaults/kv-1",
            "sub-01"
        )
        .is_err());
        assert_eq!(
            arm_api_version_for_probe(AzureReadOnlyProbeKind::KeyVaultPurgeAndPrivateEndpoint),
            "2023-07-01"
        );
        assert_eq!(
            arm_api_version_for_probe(AzureReadOnlyProbeKind::StorageImmutabilityAndPublicAccess),
            "2023-05-01"
        );
        // Human Owner does NOT falsely trigger ManagedIdentityImdsScope
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::ManagedIdentityImdsScope,
                &json!({ "value": [{ "properties": { "principalType": "User", "roleDefinitionId": ".../8e3af657-a8ff-443c-a75c-2fe8c4bcb635" } }] })
            )
            .0,
            Some(false)
        );
        // ServicePrincipal Owner WITHOUT ABAC DOES trigger ManagedIdentityImdsScope
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::ManagedIdentityImdsScope,
                &json!({ "value": [{ "properties": { "principalType": "ServicePrincipal", "roleDefinitionId": ".../8e3af657-a8ff-443c-a75c-2fe8c4bcb635" } }] })
            )
            .0,
            Some(true)
        );
        // ArmCheckAccess catches broad Owner roleAssignments
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::ArmCheckAccess,
                &json!({ "value": [{ "properties": { "roleDefinitionId": ".../8e3af657-a8ff-443c-a75c-2fe8c4bcb635" } }] })
            )
            .0,
            Some(true)
        );
    }

    #[test]
    fn parses_real_arm_resource_graph_rbac_and_activity_log_into_defense_assessment() {
        let rg_payload = json!({
            "data": [
                {
                    "id": "/subscriptions/sub-01/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-app",
                    "type": "microsoft.keyvault/vaults",
                    "name": "kv-app",
                    "resourceGroup": "rg-app",
                    "properties": {
                        "enablePurgeProtection": false,
                        "enableRbacAuthorization": true,
                        "publicNetworkAccess": "Enabled"
                    },
                    "identity": {},
                    "tags": {}
                },
                {
                    "id": "/subscriptions/sub-01/resourceGroups/rg-app/providers/Microsoft.Network/networkSecurityGroups/nsg-app",
                    "type": "microsoft.network/networksecuritygroups",
                    "name": "nsg-app",
                    "resourceGroup": "rg-app",
                    "properties": {
                        "subnets": [{ "id": "/subscriptions/sub-01/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-app" }],
                        "securityRules": [{
                            "properties": {
                                "direction": "Inbound",
                                "access": "Allow",
                                "sourceAddressPrefix": "AzureCloud",
                                "destinationPortRange": "80"
                            }
                        }]
                    }
                }
            ]
        });

        let rbac_payload = json!({
            "value": [{
                "properties": {
                    "principalId": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                    "scope": "/subscriptions/sub-01",
                    "roleDefinitionId": "/subscriptions/sub-01/providers/Microsoft.Authorization/roleDefinitions/18d7d88d-d35e-4fb5-a5c3-7773c20a72d9"
                }
            }]
        });

        let act_payload = json!({
            "value": [{
                "operationName": { "value": "Microsoft.Authorization/locks/delete" },
                "resourceId": "/subscriptions/sub-01/resourceGroups/rg-app/providers/Microsoft.KeyVault/vaults/kv-app",
                "caller": "compromised-sp@example.invalid",
                "status": { "value": "Succeeded" },
                "eventTimestampMs": 1_750_000_500_000_i64,
                "properties": { "message": "CanNotDelete lock removed" }
            }]
        });

        let parsed_rg = parse_resource_graph_response(&rg_payload, &BTreeSet::new());
        let bindings = parse_role_assignments_response(&rbac_payload, &BTreeMap::new());
        let signals = parse_activity_log_events(&act_payload, 1_750_000_500_000);

        assert_eq!(parsed_rg.resources.len(), 2);
        assert_eq!(parsed_rg.nsg_exposures.len(), 1);
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].role_definition_name, "User Access Administrator");
        assert_eq!(signals.len(), 1);

        let bundle = AzureSubscriptionTelemetryBundle {
            subscription_id: String::from("sub-01"),
            observed_at_ms: 1_750_000_505_000,
            freshness_seconds: 5,
            azure_policy_guardrail_enabled: parsed_rg.azure_policy_guardrail_enabled,
            defender_for_cloud_enabled: parsed_rg.defender_for_cloud_enabled,
            resources: parsed_rg.resources,
            role_bindings: bindings,
            nsg_exposures: parsed_rg.nsg_exposures,
            activity_signals: signals,
            available_channels: None,
        };
        let snap = project_azure_inventory_to_snapshot(&bundle);
        let assessment = evaluate_subscription_defense(&snap);
        assert_eq!(assessment.posture_grade, "ACTIVE_THREAT");
        assert!(assessment.attack_paths.iter().any(|f| f.signature_id == "AP-01"));
        assert!(assessment.attack_paths.iter().any(|f| f.signature_id == "AP-02"));
        assert!(assessment.attack_paths.iter().any(|f| f.signature_id == "AP-04"));
        assert!(assessment.attack_paths.iter().any(|f| f.signature_id == "AP-12"));
    }

    #[test]
    fn parses_readonly_probes_eventgrid_entra_ueba_and_connected_systems() {
        let nsg = parse_effective_security_rules(
            &json!({"value":[{"effectiveSecurityRules":[{"direction":"Inbound","access":"Allow","sourceAddressPrefix":"AzureCloud","destinationPortRange":"80"}]}]}),
            "nic-web-01",
        );
        assert_eq!(nsg.len(), 1);

        let rbac = parse_arm_check_access(
            &json!({"value":[{"accessDecision":"Allowed","action":{"id":"Microsoft.Authorization/roleAssignments/write"}}]}),
            "sp-1",
            "/subscriptions/sub-01",
        );
        assert_eq!(rbac.len(), 1);

        let sar = parse_k8s_subject_access_review(
            &json!({"spec":{"resourceAttributes":{"verb":"list","resource":"secrets"}},"status":{"allowed":true}}),
            "system:serviceaccount:ingress-nginx:ingress-nginx",
        );
        assert!(sar.is_some());

        let eg = parse_eventgrid_delta(
            &json!([
                {"eventType":"Microsoft.Resources.ResourceWriteSuccess","subject":"/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Logic/workflows/wf1","data":{"operationName":"Microsoft.Logic/workflows/write","claims":{"upn":"attacker@example.invalid"}}},
                {"eventType":"Microsoft.Resources.ResourceWriteSuccess","subject":"/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/shadow-aoai-01","data":{"operationName":"Microsoft.CognitiveServices/accounts/write","claims":{"upn":"shadow-op@example.invalid"}}},
                {"eventType":"Microsoft.Resources.ResourceWriteSuccess","subject":"/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/shadow-aoai-01/deployments/gpt-4o-burst","data":{"operationName":"Microsoft.CognitiveServices/accounts/deployments/write","claims":{"upn":"shadow-op@example.invalid"}}}
            ]),
            1_760_000_000_000,
        );
        assert_eq!(eg.len(), 3);
        assert!(eg.iter().any(|s| s.kind == ActivitySignalKind::UnapprovedAiResourceCreated && s.target_node_id.ends_with("/shadow-aoai-01")));
        assert!(eg.iter().any(|s| s.kind == ActivitySignalKind::UnauthorizedModelDeploymentBurst && s.target_node_id.ends_with("/deployments/gpt-4o-burst")));

        let entra = parse_entra_signin_and_audit_logs(
            &json!({"signInLogs":[{"userPrincipalName":"admin@example.invalid","authenticationProtocol":"deviceCode"},{"userPrincipalName":"ops@example.invalid","asnMismatch":true}]}),
            1_760_000_000_000,
        );
        assert_eq!(entra.len(), 2);

        let conn = parse_connected_systems_telemetry(&json!({
            "federatedIdentityCredentials":[{"name":"gh-fic","properties":{"subject":"repo:org/repo:*"}}],
            "oauth2PermissionGrants":[{"clientId":"drift-app","scope":"Directory.ReadWrite.All Mail.ReadWrite"}]
        }));
        assert_eq!(conn.len(), 2);

        // PII-HC-04..07: Verify all 4 new read-only PII exfiltration ARM probes (Storm-2949, DB/Backup, AMPLS, API/RAG)
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
                &json!({ "properties": { "allowCrossTenantReplication": true, "allowSharedKeyAccess": true } })
            )
            .0,
            Some(true)
        );
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
                &json!({ "properties": { "allowCrossTenantReplication": false, "allowBlobPublicAccess": false, "allowSharedKeyAccess": false, "sasPolicy": { "sasExpirationPeriod": "00.01:00:00" }, "networkAcls": { "defaultAction": "Deny", "bypass": "None" } } })
            )
            .0,
            Some(false)
        );
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking,
                &json!({ "properties": { "transparentDataEncryption": false, "allowAzureIps": true } })
            )
            .0,
            Some(true)
        );
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
                &json!({ "properties": { "accessModeSettings": { "ingestionAccessMode": "Open", "queryAccessMode": "Open" } } })
            )
            .0,
            Some(true)
        );
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
                &json!({ "properties": { "accessModeSettings": { "ingestionAccessMode": "PrivateOnly", "queryAccessMode": "PrivateOnly" } } })
            )
            .0,
            Some(false)
        );
        assert_eq!(
            evaluate_arm_probe_payload(
                AzureReadOnlyProbeKind::ApiGatewayAndRagPiiBoundary,
                &json!({ "properties": { "outboundDataExfiltration": "Allowed", "cors": { "allowedOrigins": ["*"] } } })
            )
            .0,
            Some(true)
        );
    }

    #[tokio::test]
    async fn live_arm_subresource_fanout_detects_sql_firewall_ampls_and_blob_policy(
    ) -> Result<(), String> {
        use fdai_http_runtime::axum::{routing::get, Json, Router};
        let sub_id = "sub-arm-sub-01";
        let sql_path =
            "/subscriptions/sub-arm-sub-01/resourceGroups/rg-pii/providers/Microsoft.Sql/servers/sql-prod";
        let st_path =
            "/subscriptions/sub-arm-sub-01/resourceGroups/rg-pii/providers/Microsoft.Storage/storageAccounts/stprod";

        let mock_arm = Router::new()
            // SQL parent returns clean properties, while child /firewallRules exposes 0.0.0.0 AllowAzureIps!
            .route(sql_path, get(|| async { Json(json!({ "properties": { "publicNetworkAccess": "Disabled" } })) }))
            .route(
                &format!("{sql_path}/firewallRules"),
                get(|| async {
                    Json(json!({
                        "value": [{ "name": "AllowAllWindowsAzureIps", "properties": { "startIpAddress": "0.0.0.0", "endIpAddress": "0.0.0.0" } }]
                    }))
                }),
            )
            .route(
                &format!("{sql_path}/auditingSettings/default"),
                get(|| async { Json(json!({ "properties": { "state": "Enabled" } })) }),
            )
            .route(
                &format!("{sql_path}/databases/master/transparentDataEncryption/current"),
                get(|| async { Json(json!({ "properties": { "state": "Enabled" } })) }),
            )
            // AMPLS returns Open mode -> must confirm absent/exposed (`Some(true)`)
            .route(
                "/subscriptions/sub-arm-sub-01/providers/Microsoft.Insights/privateLinkScopes",
                get(|| async {
                    Json(json!({
                        "value": [{ "name": "ampls-prod", "properties": { "accessModeSettings": { "ingestionAccessMode": "Open", "queryAccessMode": "Open" } } }]
                    }))
                }),
            )
            .route(
                "/subscriptions/sub-arm-sub-01/providers/Microsoft.Insights/diagnosticSettings",
                get(|| async { Json(json!({ "value": [] })) }),
            )
            // Hardened Storage + child /blobServices/default -> confirmed protected (`Some(false)`)
            .route(
                st_path,
                get(|| async {
                    Json(json!({
                        "properties": {
                            "allowCrossTenantReplication": false,
                            "allowBlobPublicAccess": false,
                            "allowSharedKeyAccess": false,
                            "sasPolicy": { "sasExpirationPeriod": "00.01:00:00" },
                            "networkAcls": { "defaultAction": "Deny", "bypass": "None" }
                        }
                    }))
                }),
            )
            .route(
                &format!("{st_path}/blobServices/default"),
                get(|| async {
                    Json(json!({
                        "properties": { "deleteRetentionPolicy": { "enabled": true }, "isVersioningEnabled": true }
                    }))
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, mock_arm).await;
        });

        let plans = vec![
            AzureReadOnlyProbePlanContract {
                probe_id: String::from("p-sql-fw"),
                hypothesis_id: String::from("h-sql"),
                target_resource_id: sql_path.to_string(),
                target_resource_kind: String::from("Microsoft.Sql/servers"),
                probe_kind: AzureReadOnlyProbeKind::DatabaseBackupAndDataMasking,
                guard_predicate: String::from("sql::db_backup_encryption_and_masking"),
                expected_evidence_signal: String::from("SQL firewallRules 0.0.0.0"),
                reason_ko: String::from("SQL 하위 리소스 팬아웃 검증"),
                read_only_guaranteed: true,
                execution_authority: false,
            },
            AzureReadOnlyProbePlanContract {
                probe_id: String::from("p-ampls"),
                hypothesis_id: String::from("h-ampls"),
                target_resource_id: String::from("law-prod"),
                target_resource_kind: String::from("Microsoft.OperationalInsights/workspaces"),
                probe_kind: AzureReadOnlyProbeKind::MonitorAmplsAndDiagnosticExfil,
                guard_predicate: String::from("law::monitor_ampls_private_only"),
                expected_evidence_signal: String::from("AMPLS Open mode"),
                reason_ko: String::from("AMPLS 하위 리소스 팬아웃 검증"),
                read_only_guaranteed: true,
                execution_authority: false,
            },
            AzureReadOnlyProbePlanContract {
                probe_id: String::from("p-st"),
                hypothesis_id: String::from("h-st"),
                target_resource_id: st_path.to_string(),
                target_resource_kind: String::from("Microsoft.Storage/storageAccounts"),
                probe_kind: AzureReadOnlyProbeKind::StorageSasAndCrossTenantPolicy,
                guard_predicate: String::from("st::storage_sas_and_cross_tenant_locked"),
                expected_evidence_signal: String::from("Storage hardened"),
                reason_ko: String::from("Storage blobServices 팬아웃 검증"),
                read_only_guaranteed: true,
                execution_authority: false,
            },
        ];

        let base = format!("http://{addr}");
        let (outcomes, exhausted) =
            execute_azure_readonly_probes_live(sub_id, &plans, Some(&base), true).await;
        server.abort();

        assert!(!exhausted);
        assert_eq!(outcomes.len(), 3);
        let sql_res = outcomes.iter().find(|o| o.probe_id == "p-sql-fw");
        assert_eq!(sql_res.and_then(|o| o.control_confirmed_absent), Some(true));
        let ampls_res = outcomes.iter().find(|o| o.probe_id == "p-ampls");
        assert_eq!(ampls_res.and_then(|o| o.control_confirmed_absent), Some(true));
        let st_res = outcomes.iter().find(|o| o.probe_id == "p-st");
        assert_eq!(st_res.and_then(|o| o.control_confirmed_absent), Some(false));
        Ok(())
    }

    #[test]
    fn parses_disk_snapshot_restore_capture_and_cross_sub_disk_access() {
        // 1. Activity Log captures restorePoints/write, virtualMachines/capture, and FAILED beginGetAccess recon
        let act = json!({
            "value": [
                {
                    "operationName": { "value": "Microsoft.Compute/restorePointCollections/restorePoints/write" },
                    "resourceId": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Compute/restorePointCollections/rpc1/restorePoints/rp1",
                    "caller": "attacker@example.invalid",
                    "status": { "value": "Succeeded" },
                    "eventTimestampMs": 1_760_000_000_000_i64
                },
                {
                    "operationName": { "value": "Microsoft.Compute/virtualMachines/capture/action" },
                    "resourceId": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-prod",
                    "caller": "attacker@example.invalid",
                    "status": { "value": "Succeeded" },
                    "eventTimestampMs": 1_760_000_001_000_i64
                },
                {
                    "operationName": { "value": "Microsoft.Compute/snapshots/beginGetAccess/action" },
                    "resourceId": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Compute/snapshots/snap1",
                    "caller": "attacker@example.invalid",
                    "status": { "value": "Failed" },
                    "eventTimestampMs": 1_760_000_002_000_i64
                }
            ]
        });
        let sigs = parse_activity_log_events(&act, 1_760_000_000_000);
        assert_eq!(sigs.len(), 3);
        assert_eq!(sigs[0].kind, ActivitySignalKind::DiskSnapshotCreated);
        assert_eq!(sigs[1].kind, ActivitySignalKind::DiskImageOrGalleryExported);
        assert_eq!(sigs[2].kind, ActivitySignalKind::DiskSnapshotSasExported);
        assert!(sigs[2].detail.starts_with("denied_attempt:"));

        // 2. Omitted networkAccessPolicy & dataAccessAuthMode fail-closed as exposed (implicit AllowAll)
        let (v_implicit, _) = evaluate_arm_probe_payload(
            AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
            &json!({ "properties": { "diskState": "Unattached" } }),
        );
        assert_eq!(v_implicit, Some(true));

        // 3. Cross-subscription diskAccessId Private Link hijack is caught as exposed
        let (v_hijack, _) = evaluate_arm_probe_payload(
            AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
            &json!({
                "properties": {
                    "networkAccessPolicy": "AllowPrivate",
                    "publicNetworkAccess": "Disabled",
                    "dataAccessAuthMode": "AzureActiveDirectory",
                    "diskAccessId": "/subscriptions/sub-attacker/resourceGroups/rg/providers/Microsoft.Compute/diskAccesses/evil",
                    "cross_sub_disk_access": true
                }
            }),
        );
        assert_eq!(v_hijack, Some(true));

        // 4. Hardened DenyAll + AzureActiveDirectory + non-ActiveSAS confirms protected (`Some(false)`)
        let (v_hardened, msg) = evaluate_arm_probe_payload(
            AzureReadOnlyProbeKind::ComputeDiskSnapshotExportBoundary,
            &json!({
                "properties": {
                    "networkAccessPolicy": "DenyAll",
                    "publicNetworkAccess": "Disabled",
                    "dataAccessAuthMode": "AzureActiveDirectory",
                    "diskState": "Attached",
                    "encryption": { "type": "EncryptionAtRestWithCustomerKey" }
                }
            }),
        );
        assert_eq!(v_hardened, Some(false));
        assert!(msg.contains("EncryptionAtRestWithCustomerKey"));
    }

    #[test]
    fn a_decoy_is_known_by_its_name_and_a_gradual_release_is_not_one() {
        let kinds = |message: &str| {
            let payload = json!({ "value": [{
                "operationName": { "value": "Microsoft.Storage/storageAccounts/listKeys/action" },
                "resourceId": "/subscriptions/sub-01/resourceGroups/rg/providers/Microsoft.Storage/storageAccounts/st1",
                "caller": "someone@example.invalid",
                "status": { "value": "Succeeded" },
                "eventTimestampMs": 1_760_000_000_000_i64,
                "properties": { "message": message }
            }] });
            parse_activity_log_events(&payload, 1_760_000_000_000)
                .iter()
                .any(|signal| signal.kind == ActivitySignalKind::CanaryHoneytokenTouched)
        };
        for name in ["CanaryToken-storage", "canary-token", "honeytoken key"] {
            assert!(kinds(name), "{name}");
        }
        assert!(!kinds("canary deployment 10%"));
    }
}
