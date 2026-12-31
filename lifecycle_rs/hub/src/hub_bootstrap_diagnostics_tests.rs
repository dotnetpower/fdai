// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::hub_bootstrap_exec::build_bootstrap_telemetry_with_permissions;
use crate::hub_state::ActiveEntraSession;

#[test]
fn sync_hub_entra_updates_workstation_session_on_account_switch_and_preserves_msal() {
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let admin_acct = json!({
        "id": "sub-1",
        "name": "Prod Sub",
        "tenant_id": "11111111-1111-1111-1111-111111111111",
        "user": "admin@example.com",
        "state": "Enabled",
    });
    let contrib_acct = json!({
        "id": "sub-1",
        "name": "Prod Sub",
        "tenant_id": "11111111-1111-1111-1111-111111111111",
        "user": "contrib@example.com",
        "state": "Enabled",
    });

    sync_hub_entra_from_account(&hub, &admin_acct);
    assert_eq!(
        hub.entra_session
            .read()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.principal.clone()))
            .as_deref(),
        Some("admin@example.com")
    );

    // Switching workstation Azure CLI account updates entra-workstation session
    sync_hub_entra_from_account(&hub, &contrib_acct);
    assert_eq!(
        hub.entra_session
            .read()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.principal.clone()))
            .as_deref(),
        Some("contrib@example.com")
    );

    // Explicit browser MSAL session is preserved, while telemetry still shows active CLI user
    if let Ok(mut g) = hub.entra_session.write() {
        *g = Some(ActiveEntraSession {
            principal: String::from("msal-admin@example.com"),
            display_name: String::from("MSAL Admin"),
            tenant_id: String::from("11111111-1111-1111-1111-111111111111"),
            auth_method: String::from("entra-msal-pkce"),
            signed_in_at: String::from("2026-12-22T00:00:00Z"),
        });
    }
    sync_hub_entra_from_account(&hub, &contrib_acct);
    assert_eq!(
        hub.entra_session
            .read()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.principal.clone()))
            .as_deref(),
        Some("msal-admin@example.com")
    );

    let tel = build_bootstrap_telemetry_with_permissions(
        Some("msal-admin@example.com"),
        Some("entra-msal-pkce"),
        &[contrib_acct],
        "container-apps",
        "koreacentral",
        None,
    );
    assert_eq!(tel["operator_user"], "contrib@example.com");

    let tel_fallback = build_bootstrap_telemetry_with_permissions(
        Some("msal-admin@example.com"),
        Some("entra-msal-pkce"),
        &[],
        "container-apps",
        "koreacentral",
        None,
    );
    assert_eq!(tel_fallback["operator_user"], "msal-admin@example.com");

    // VM Managed Identity must NEVER overwrite human Entra ID operator session
    let uami_acct = json!({
        "id": "sub-mi",
        "name": "VM Sub",
        "tenant_id": "22222222-2222-2222-2222-222222222222",
        "user": "userAssignedIdentity",
        "is_managed_identity": true,
        "assigned_identity_info": "MSI@50342",
        "state": "Enabled",
    });
    sync_hub_entra_from_account(&hub, &uami_acct);
    assert_eq!(
        hub.entra_session
            .read()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.principal.clone()))
            .as_deref(),
        Some("msal-admin@example.com")
    );
    let tel_uami = build_bootstrap_telemetry_with_permissions(
        Some("msal-admin@example.com"),
        Some("entra-msal-pkce"),
        std::slice::from_ref(&uami_acct),
        "container-apps",
        "koreacentral",
        None,
    );
    assert_eq!(tel_uami["is_managed_identity"], true);
    assert_eq!(tel_uami["azure_account_type"], "managed_identity");
    assert_eq!(tel_uami["operator_user"], "msal-admin@example.com");

    // When no human Entra session exists, UAMI must leave hub.entra_session empty
    if let Ok(mut g) = hub.entra_session.write() {
        *g = None;
    }
    sync_hub_entra_from_account(&hub, &uami_acct);
    assert!(hub.entra_session.read().ok().and_then(|g| g.clone()).is_none());
}

#[test]
fn sync_accounts_preserves_explicit_cli_account_and_surfaces_identity_in_rbac_error() {
    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    if let Ok(mut g) = hub.entra_session.write() {
        *g = Some(ActiveEntraSession {
            principal: String::from("admin@example.com"),
            display_name: String::from("Admin"),
            tenant_id: String::from("11111111-1111-1111-1111-111111111111"),
            auth_method: String::from("entra-msal-pkce"),
            signed_in_at: String::from("2026-12-22T00:00:00Z"),
        });
    }
    let mut session = new_bootstrap_session(BootstrapDefaults::from_env());
    session.accounts = vec![json!({
        "id": "sub-1",
        "name": "Prod Sub",
        "tenant_id": "11111111-1111-1111-1111-111111111111",
        "user": "contrib@example.com",
        "state": "Enabled",
    })];
    session.synced_from_entra = false;

    sync_accounts_with_hub_entra(&mut session, &hub);
    assert_eq!(session.accounts.len(), 1);
    assert_eq!(session.accounts[0]["user"], "contrib@example.com");
    assert!(!session.synced_from_entra);

    let diag = classify_bootstrap_failure(
        "[deploy-console-azure] Active Azure CLI identity: contrib@example.com (type=user, subscription=sub-1)\n\
         ERROR: Current Azure identity (contrib@example.com) lacks Microsoft.Authorization/roleAssignments/write (uami-console -> Cognitive Services OpenAI User @ /subscriptions/sub-1/resourceGroups/rg-common/providers/Microsoft.CognitiveServices/accounts/oai-1): AuthorizationFailed\n\
         --- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_rbac_admin) ---\n\
         az role assignment create --assignee-object-id \"111\" --role \"Cognitive Services OpenAI User\" --scope \"/subscriptions/sub-1/resourceGroups/rg-common/providers/Microsoft.CognitiveServices/accounts/oai-1\"\n\
         --- FDAI_PRIVILEGED_HANDOFF_END ---",
    );
    assert_eq!(diag.category, "rbac_role_assignment_denied");
    let detail = diag.error_detail.as_deref().unwrap_or("");
    assert!(detail.contains("contrib@example.com"));
    assert!(detail.contains("Cognitive Services OpenAI User"));
}

#[test]
fn rp_preflight_checks_report_unknown_without_misleading_zero_registered_counts() {
    let base_probe = |status: &str, reg: usize, missing: Vec<String>| AzurePermissionsProbe {
        checked_at: String::from("2026-12-23T05:00:00Z"),
        subscription_id: String::from("11111111-1111-1111-1111-111111111111"),
        account_user: Some(String::from("ops@example.com")),
        permission_scope: Some(String::from("subscription")),
        probed_resource_group: None,
        writable_resource_groups: Vec::new(),
        can_register_providers: true,
        probed_matrix_key: Some(String::from("container-apps|postgres-aca|private-backends")),
        subscription_role: String::from("verified"),
        rbac_delegation: String::from("verified"),
        entra_directory: String::from("verified"),
        policy_and_providers: String::from(status),
        split_privilege_mode: false,
        registered_providers: reg,
        total_providers: 7,
        missing_providers: missing,
        rp_register_commands: Vec::new(),
        runtime_discovery_registered_providers: if status == "unknown" { 0 } else { 7 },
        runtime_discovery_total_providers: 7,
        runtime_discovery_missing_providers: Vec::new(),
        runtime_discovery_rp_commands: Vec::new(),
        policy_inspection: None,
        detail: String::new(),
        detail_ko: String::new(),
    };

    let (rp_unknown, rt_unknown) = build_rp_preflight_checks(
        &base_probe("unknown", 0, Vec::new()),
        "11111111-1111-1111-1111-111111111111",
    );
    assert_eq!(rp_unknown["status"], "warn");
    let rp_u_en = rp_unknown["detail"].as_str().unwrap_or("");
    let rp_u_ko = rp_unknown["detail_ko"].as_str().unwrap_or("");
    assert!(!rp_u_en.is_empty() && !rp_u_en.contains("0/7"));
    assert!(!rp_u_ko.is_empty() && !rp_u_ko.contains("0/7") && !rp_u_ko.contains("등록 완료"));
    assert!(rp_unknown.get("action_commands").is_none());
    assert_eq!(rt_unknown["status"], "warn");
    let rt_u_ko = rt_unknown["detail_ko"].as_str().unwrap_or("");
    assert!(!rt_u_ko.is_empty() && !rt_u_ko.contains("0/7") && !rt_u_ko.contains("등록 완료"));

    let (rp_verified, rt_verified) = build_rp_preflight_checks(
        &base_probe("verified", 7, Vec::new()),
        "11111111-1111-1111-1111-111111111111",
    );
    assert_eq!(rp_verified["status"], "pass");
    assert!(rp_verified["detail_ko"].as_str().unwrap_or("").contains("7/7개 등록 완료"));
    assert_eq!(rt_verified["status"], "pass");
    assert!(rt_verified["detail_ko"].as_str().unwrap_or("").contains("7/7개 등록 완료"));

    let (rp_missing, _) = build_rp_preflight_checks(
        &base_probe("missing", 6, vec![String::from("Microsoft.App")]),
        "11111111-1111-1111-1111-111111111111",
    );
    assert_eq!(rp_missing["status"], "warn");
    assert!(rp_missing["detail_ko"].as_str().unwrap_or("").contains("6/7개 등록됨"));
    assert!(rp_missing["action_commands"]
        .as_str()
        .unwrap_or("")
        .contains("az provider register --namespace \"Microsoft.App\""));
    assert_eq!(rp_missing["can_auto_fix"], true);
}

#[test]
fn classify_bootstrap_failure_prefers_cli_argument_error_over_private_networking() {
    let cli_arg_err = classify_bootstrap_failure(
        "[deploy-console-azure] Binding ACR Private Endpoint (pe-acr-1) and disabling public network access on acr1...\n\
         ERROR: unrecognized arguments: --public-network-access Disabled",
    );
    assert_eq!(cli_arg_err.category, "azure_cli_argument_error");
    assert!(!cli_arg_err.retryable);
    assert!(
        cli_arg_err
            .error_detail
            .as_deref()
            .unwrap_or("")
            .contains("unrecognized arguments: --public-network-access Disabled")
    );

    let shorthand_err = classify_bootstrap_failure(
        "FDAI_STAGE_START=identities_rbac\n\
         ERROR: Failed to parse '--tags' argument: Shorthand Syntax Error: Redundant tail:\n\
         fdai:managed=true",
    );
    assert_eq!(shorthand_err.category, "azure_cli_argument_error");
    assert!(!shorthand_err.retryable);
    assert!(
        shorthand_err
            .error_detail
            .as_deref()
            .unwrap_or("")
            .contains("Shorthand Syntax Error")
    );

    let immutable_err = classify_bootstrap_failure(
        "FDAI_STAGE_START=runtime_infra\n\
         ERROR: FDAI_IMMUTABLE_DRIFT: ACA Environment 'cae-fdai-prod' — is public (internal=false) and cannot be converted to --network-mode full-private in place",
    );
    assert_eq!(immutable_err.category, "immutable_resource_drift");
    assert!(!immutable_err.retryable);
    assert!(
        immutable_err
            .error_detail
            .as_deref()
            .unwrap_or("")
            .contains("FDAI_IMMUTABLE_DRIFT")
    );
    assert!(immutable_err.remediation.contains("Automatic deletion is blocked"));
    assert!(immutable_err.remediation_ko.contains("자동 삭제하지 않았으므로"));
}

#[test]
fn embedded_deploy_scripts_implement_state_driven_reconcile_and_repair() {
    for (name, script) in [
        ("deploy-console-azure.sh", crate::hub_bootstrap_exec::EMBEDDED_DEPLOY_SCRIPT),
        (
            "deploy-lifecycle-hub-azure.sh",
            crate::hub_bootstrap_exec::EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT,
        ),
    ] {
        assert!(
            script.contains("emit_stage_repaired()"),
            "{name} must emit FDAI_STAGE_REPAIRED markers on drift repair"
        );
        assert!(
            script.contains("can_auto_skip_stage()"),
            "{name} must support state-verified auto-skip even without --resume-from"
        );
        assert!(
            script.contains("verify_private_endpoint_and_dns()") || script.contains("lib/private-endpoint.sh"),
            "{name} must verify PE provisioningState, target, and DNS zone group before skipping"
        );
        assert!(
            script.contains("fail_immutable_drift()"),
            "{name} must fail-closed on immutable stateful resource conflicts"
        );
        assert!(
            script.contains("cleanup_failed_containerapp()"),
            "{name} must auto-heal stateless Container Apps stuck in Failed provisioningState"
        );
        assert!(
            script.contains("--force-reconcile)"),
            "{name} must accept --force-reconcile flag"
        );
    }
}

#[test]
fn embedded_deploy_script_uses_supported_acr_and_subnet_private_endpoint_cli_flags() {
    let script = crate::hub_bootstrap_exec::EMBEDDED_DEPLOY_SCRIPT;
    assert!(script.contains(
        "az acr update -g \"$ACR_RG\" -n \"$ACR_NAME\" --public-network-enabled false --allow-trusted-services true -o none"
    ));
    assert!(
        !script.lines().any(|line| {
            line.contains("az acr update") && line.contains("--public-network-access")
        }),
        "az acr update must use --public-network-enabled false, not --public-network-access"
    );
    assert!(
        !script.contains("--disable-private-endpoint-network-policies"),
        "subnet create should use --private-endpoint-network-policies Disabled"
    );
}

#[test]
fn embedded_deploy_scripts_use_json_tags_for_aaz_shorthand_commands() {
    let aaz_cmds = [
        "az identity create",
        "az network vnet create",
        "az network private-endpoint create",
        "az network private-dns zone create",
        "az network private-dns link vnet create",
        "az monitor log-analytics workspace create",
    ];
    for (name, script) in [
        ("deploy-console-azure.sh", crate::hub_bootstrap_exec::EMBEDDED_DEPLOY_SCRIPT),
        (
            "deploy-lifecycle-hub-azure.sh",
            crate::hub_bootstrap_exec::EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT,
        ),
    ] {
        let lines: Vec<&str> = script.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') || trimmed.starts_with("echo ") {
                continue;
            }
            if let Some(cmd) = aaz_cmds.iter().find(|c| line.contains(**c)) {
                let mut block = String::from(*line);
                let mut cur = idx;
                while lines[cur].trim_end().ends_with('\\') && cur + 1 < lines.len() {
                    cur += 1;
                    block.push('\n');
                    block.push_str(lines[cur]);
                }
                assert!(
                    !block.contains("{AZ_TAG_CLI_ARGS") && !block.contains("{AZ_COMP_TAG_CLI_ARGS"),
                    "{name}:{} ({cmd}) must use AZ_AAZ_TAG_CLI_ARGS / AZ_COMP_AAZ_TAG_CLI_ARGS JSON tags (colon keys like fdai:managed=true break AAZ shorthand syntax)",
                    idx + 1
                );
                assert!(
                    block.contains("AZ_AAZ_TAG_CLI_ARGS")
                        || block.contains("AZ_COMP_AAZ_TAG_CLI_ARGS"),
                    "{name}:{} ({cmd}) should pass AAZ JSON tag args",
                    idx + 1
                );
            }
        }
    }
}

#[test]
fn embedded_deploy_script_hardens_private_endpoint_reruns_and_subnet_reuse() {
    let script = [crate::hub_bootstrap_exec::EMBEDDED_DEPLOY_SCRIPT, crate::hub_update_exec::EMBEDDED_PRIVATE_ENDPOINT_LIB].concat();
    assert!(
        script.contains("temporarily_allow_acr_public_for_ops")
            && script.contains("restore_acr_private_if_temporarily_opened")
            && script.contains("RESTORE_ACR_PRIVATE_ON_EXIT"),
        "private ACR reruns must temporarily unlock for tag check/import and re-lock on exit"
    );
    assert!(
        script.contains("existing_pe_target")
            && script.contains("az network private-endpoint delete"),
        "ensure_private_endpoint_and_dns must recreate stale Private Endpoints whose target changed"
    );
    assert!(
        !script.contains("if ! az network private-endpoint dns-zone-group show"),
        "dns-zone-group show returns empty JSON with rc=0 when missing; must check via dns-zone-group list"
    );
    assert!(
        script.contains("az network private-endpoint dns-zone-group list"),
        "ensure_private_endpoint_and_dns must check existing DNS zone group via list"
    );
    assert!(
        script.contains("type: \"Startup\"") && script.contains("failureThreshold: 30"),
        "self-hosted ACA Postgres must declare a generous Startup probe so NFS initdb is not interrupted"
    );
    assert!(
        script.contains("MIG_ENSURE_DB_CMD")
            && script.contains("DB_EXISTS=")
            && script.contains(r#"CREATE DATABASE :"dbname";"#)
            && !script.contains(r#"-tAc "SELECT 1 FROM pg_database WHERE datname = :"#),
        "ACA migration job must pipe psql variable queries via stdin (psql -c does not interpolate :var) and fail fast on psql errors"
    );
    assert!(
        script.contains("dump_aca_migration_job_logs"),
        "ACA migration job failures must query Log Analytics console/system logs for support diagnostics"
    );
    assert!(
        !script.contains(r#"--args "-c""#),
        "az containerapp job create rejects leading-dash -c args; use ARM REST PUT JSON for migration job"
    );
    assert!(
        script.contains("LLM_ENV_ARGS=()")
            && !script.contains(r#"LLM_ENV_ARGS=("AZURE_CLIENT_ID="#),
        "ACA LLM_ENV_ARGS must not duplicate AZURE_CLIENT_ID already set per container app"
    );
    assert!(
        script.contains("pick_free_subnet_26_in_vnet")
            && script.contains("existing_env_subnet_id"),
        "ACA runtime_infra must reuse existing ACA/PE subnets or pick non-overlapping /26 prefixes"
    );
    assert!(
        script.contains("Waiting for Microsoft Graph scope replication before preAuthorizedApplications PATCH")
            && script.contains("az acr repository list -n \"$ACR_NAME\" -o none </dev/null"),
        "deploy-console-azure.sh must retry Graph preAuthorizedApplications PATCH on scope replication lag and probe/poll private ACR data-plane readiness with stdin closed"
    );
    assert!(
        script.contains("ACR_DATA_PLANE_UNREACHABLE=1")
            && script.contains("strict private-only ARM import mode")
            && script.contains("--public-network-enabled false --allow-trusted-services true"),
        "deploy-console-azure.sh must only attempt temporary ACR public access when unreachable and fall back cleanly to private-only ARM import when Azure Policy blocks publicNetworkAccess"
    );
    assert!(
        script.contains("validate_entra_client_secret")
            && script.contains("AADSTS7000215")
            && script.contains("concurrent requests"),
        "deploy-console-azure.sh must validate Entra Easy Auth client secrets against OAuth2 before deployment and retry credential reset on transient Graph concurrency"
    );
    assert!(
        script.contains("--console-owner)")
            && script.contains("ENTRA_OWNER_ROLE_ASSIGNED")
            && script.contains("owner_role_handoff"),
        "deploy-console-azure.sh must support --console-owner and emit owner_role_handoff metadata in FDAI_NETWORK_ACTUALS_JSON"
    );
}

#[test]
fn console_owner_validation_argv_forwarding_and_actuals_handoff_work() {
    use crate::hub_bootstrap_validation::validate_optional_console_owner;
    assert_eq!(validate_optional_console_owner("").unwrap(), "");
    assert_eq!(
        validate_optional_console_owner("00000000-0000-0000-0000-00000000A0C0").unwrap(),
        "00000000-0000-0000-0000-00000000a0c0"
    );
    assert_eq!(
        validate_optional_console_owner("admin@contoso.com").unwrap(),
        "admin@contoso.com"
    );
    assert!(validate_optional_console_owner("admin@contoso.com; rm -rf /").is_err());
    assert!(validate_optional_console_owner("not-an-email-or-uuid").is_err());

    let spec = crate::hub_bootstrap_exec::prepare_exec_spec_with_target(
        &crate::hub_bootstrap_exec::BootstrapExecTarget {
            runtime_platform: "container-apps",
            database_placement: "postgres-aca",
            deployment_mode: Some("production"),
            region: "koreacentral",
            subscription_id: Some("00000000-1111-2222-3333-444444444444"),
            resource_group: Some("rg-owner-test"),
            resource_tags: None,
            vnet_name: None,
            vnet_cidr: None,
            network_access_mode: Some("private-backends"),
            private_dns_mode: Some("auto"),
            private_dns_resource_group: None,
            console_allowed_cidrs: None, egress: None, observe: None, ai_model: None, installation_report: None,
            console_entra_app_id: None,
            console_owner_id: Some("00000000-0000-0000-0000-00000000a0c0"),
            naming: None,
            planned_resources: None,
            release_hub_url: Some("https://hub.msfdai.com"),
            release_version: Some("0.5.5"),
            release_channel: Some("RELEASE"),
            edition: Some("lite-observe-alert"),
            default_lang: Some("ko"),
            stencil_profile_path: None,
            live_apply_requested: false,
        },
    )
    .expect("exec spec with console_owner_id");
    let pos = spec
        .argv
        .iter()
        .position(|a| a == "--console-owner")
        .expect("--console-owner arg");
    assert_eq!(spec.argv[pos + 1], "00000000-0000-0000-0000-00000000a0c0");

    let actuals = crate::hub_bootstrap_whitelist::extract_network_actuals(
        r#"FDAI_NETWORK_ACTUALS_JSON={"console_fqdn":"web.example.com","owner_role_handoff":{"assigned":false,"entra_app_id":"00000000-0000-0000-0000-00000000a0d0","grant_cli":"az rest --method POST ..."}}"#,
    )
    .expect("actuals with owner_role_handoff");
    let handoff = actuals.owner_role_handoff.expect("owner_role_handoff");
    assert!(!handoff.assigned);
    assert_eq!(
        handoff.entra_app_id.as_deref(),
        Some("00000000-0000-0000-0000-00000000a0d0")
    );
    assert_eq!(handoff.grant_cli.as_deref(), Some("az rest --method POST ..."));
}

#[test]
fn embedded_deploy_script_wave2_pe_acr_dns_cidr_and_aks_parity() {
    let script = [crate::hub_bootstrap_exec::EMBEDDED_DEPLOY_SCRIPT, crate::hub_update_exec::EMBEDDED_PRIVATE_ENDPOINT_LIB].concat();
    assert!(
        script.contains(r#"if [[ "$DATABASE_MODE" == "self-hosted" || "$NETWORK_MODE" != "public" ]]; then"#),
        "ACR prebuilt import must import fdai-pg-migrator and fdai-pgvector for Managed PG + Private Endpoint modes too"
    );
    assert!(
        script.contains("validate_console_allowed_cidrs")
            && script.contains("0.0.0.0/0 is rejected"),
        "deploy-console-azure.sh must validate --console-allowed-cidrs early and reject 0.0.0.0/0"
    );
    assert!(
        script.contains("existing_linked_vnet")
            && script.contains("az network private-dns link vnet list"),
        "ensure_private_endpoint_and_dns must check existing Private DNS VNet links by virtualNetwork.id"
    );
    assert!(
        script.contains("FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_dns_admin)")
            && script.contains("az network private-dns record-set a remove-record"),
        "ACA full-private Private DNS must emit DNS admin handoff on zone RBAC failure and sync stale A records"
    );
    assert!(
        script.contains("az containerapp ingress access-restriction remove")
            && script.contains("LIVE_IP_RESTRICTED=1"),
        "ACA private-backends must prune stale allow-cidr-* rules and treat verified HTTP 403 restriction cleanly"
    );
    assert!(
        script.contains("loadBalancerSourceRanges:")
            && script.contains(r#"AKS_PG_IMAGE="${ACR_LOGIN}/fdai-pgvector:pg16""#)
            && script.contains("kubectl --request-timeout=10s get namespace default"),
        "AKS private mode must apply loadBalancerSourceRanges, use ACR pgvector image, and pre-check private API reachability"
    );
    assert_eq!(
        crate::hub_bootstrap_validation::validate_optional_cidr_list("0.0.0.0/0"),
        Err("invalid_console_allowed_cidrs"),
        "0.0.0.0/0 must be rejected in Console HTTPS allowed CIDRs"
    );
    assert_eq!(
        crate::hub_bootstrap_validation::validate_optional_cidr_list("203.0.113.0/24, 198.51.100.10/32"),
        Ok(String::from("203.0.113.0/24,198.51.100.10/32")),
        "valid canonical CIDRs must normalize cleanly"
    );
}

#[test]
fn wave3_lifecycle_hub_pe_script_dns_handoff_and_private_permissions() {
    let hub_script = crate::hub_bootstrap_exec::EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT;
    assert!(
        hub_script.contains("ensure_private_endpoint_and_dns")
            && hub_script.contains("privatelink.file.core.windows.net")
            && hub_script.contains("privatelink.postgres.database.azure.com")
            && hub_script.contains("privatelink.azurecr.io"),
        "deploy-lifecycle-hub-azure.sh must provision Storage File, PostgreSQL, and ACR Private Endpoints"
    );
    assert!(
        !hub_script.contains(r#"[[ "$NETWORK_MODE" == "full-private" ]] && HUB_INGRESS="internal""#),
        "full-private ACA Hub inside --internal-only env must keep --ingress external for VNet ILB reachability"
    );
    assert!(
        hub_script.contains("verify_hub_readiness")
            && hub_script.contains("set_hub_vnet_subnets")
            && hub_script.contains("validate_hub_allowed_cidrs"),
        "deploy-lifecycle-hub-azure.sh must use ARM readiness verify, pure-Bash subnet splitting, and CIDR validation"
    );

    let dns_log = "ERROR: failed to create ACA internal Private DNS Zone\n\
--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_dns_admin) ---\n\
az network private-dns zone create -g rg-dns -n example.internal\n\
--- FDAI_PRIVILEGED_HANDOFF_END (azure_dns_admin) ---\n";
    let diag = crate::hub_bootstrap_exec::classify_bootstrap_failure(dns_log);
    assert_eq!(diag.category, "azure_private_dns_handoff_required");
    assert!(diag.is_handoff);
    assert!(diag.handoff_commands.as_deref().unwrap_or("").contains("private-dns zone create"));

    let net_contrib = serde_json::json!({
        "value": [{ "actions": ["Microsoft.Network/*"], "notActions": [] }]
    });
    assert_eq!(
        crate::hub_bootstrap_permissions::evaluate_private_network_permissions_json(&net_contrib),
        (true, true, true)
    );
    let reader = serde_json::json!({
        "value": [{ "actions": ["*/read"], "notActions": [] }]
    });
    assert_eq!(
        crate::hub_bootstrap_permissions::evaluate_private_network_permissions_json(&reader),
        (false, false, false)
    );
    let console_script = crate::hub_bootstrap_exec::EMBEDDED_DEPLOY_SCRIPT;
    assert!(
        console_script.contains("privatelink.openai.azure.com")
            && console_script.contains("OAI_PUB_ACCESS"),
        "deploy-console-azure.sh must detect publicNetworkAccess=Disabled Azure OpenAI accounts in private mode"
    );
}

#[test]
fn embedded_update_script_resolves_and_enforces_safe_update_guards() -> Result<(), &'static str> {
    let script = [crate::hub_update_exec::EMBEDDED_UPDATE_SCRIPT, crate::hub_update_exec::EMBEDDED_DATABASE_JOB_LIB].concat();
    assert!(
        script.contains("https://hub.msfdai.com")
            && script.contains("verify-installation-release")
            && script.contains("--only")
            && script.contains("--direct-pull")
            && script.contains("rollback_updated_components")
            && !script.contains("--public-network-enabled true")
            && script.contains("CONSOLE_INGRESS_EXTERNAL")
            && script.contains("runAsNonRoot: true")
            && script.contains("fdai_ledger_migrator_cmd"),
        "update-console-azure.sh must support hub.msfdai.com latest discovery, optional key verify, --only, --direct-pull, a registry that stays private, full-private ACA readback, AKS securityContext, and rollback"
    );
    let resolved = crate::hub_update_exec::resolve_update_script()?;
    assert!(
        resolved.path().is_file(),
        "resolved update script path must exist: {}",
        resolved.path().display()
    );
    Ok(())
}

#[test]
fn enterprise_azure_policy_hardening_guards_and_classifiers() {
    let console_script = crate::hub_bootstrap_exec::EMBEDDED_DEPLOY_SCRIPT;
    let hub_script = crate::hub_bootstrap_exec::EMBEDDED_LIFECYCLE_HUB_DEPLOY_SCRIPT;
    let licensing_script = include_str!("../../../scripts/deployment/azure/console-installation-licensing.sh");
    let common_script = include_str!("../../../scripts/deployment/azure/lib/az-common.sh");

    assert!(
        console_script.contains("ensure_subnet_nsg_id")
            && console_script.contains("--allow-shared-key-access false")
            && console_script.contains("--default-action Deny")
            && console_script.contains("apply_managed_pg_settings || exit 1")
            && common_script.contains("ssl_min_protocol_version")
            && console_script.contains("--aks-disable-local-accounts")
            && console_script.contains("--skip-dns-vnet-link")
            && console_script.contains("--logs-destination none"),
        "deploy-console-azure.sh must enforce enterprise Azure Policy hardening flags"
    );
    assert!(
        hub_script.contains("ensure_hub_subnet_nsg_id")
            && hub_script.contains("ACR_DATA_PLANE_UNREACHABLE")
            && hub_script.contains("--allow-shared-key-access false")
            && hub_script.contains("--default-action Deny")
            && hub_script.contains("ssl_min_protocol_version")
            && hub_script.contains("--skip-dns-vnet-link")
            && hub_script.contains("--logs-destination none"),
        "deploy-lifecycle-hub-azure.sh must enforce enterprise Azure Policy hardening parity"
    );
    assert!(
        licensing_script.contains("allowInsecure:false")
            && !licensing_script.contains("allowInsecure:true"),
        "console-installation-licensing.sh must keep Core ACA ingress allowInsecure=false"
    );

    let https_denial = crate::hub_bootstrap_exec::classify_bootstrap_failure(
        "ERROR: (RequestDisallowedByPolicy) Resource 'stfdai' disallowed: supportsHttpsTrafficOnly must be true",
    );
    assert_eq!(https_denial.category, "azure_policy_denied");
    assert!(!https_denial.retryable);
    assert!(https_denial.remediation.contains("AzureFile"));

    let pna_denial = crate::hub_bootstrap_exec::classify_bootstrap_failure(
        "ERROR: (RequestDisallowedByPolicy) publicNetworkAccess must be Disabled",
    );
    assert_eq!(pna_denial.category, "azure_policy_denied");
    assert!(pna_denial.retryable);
    assert_eq!(pna_denial.recommended_network_mode.as_deref(), Some("private-backends"));
    assert!(pna_denial.remediation.contains("private-backends"));

    let nsg_denial = crate::hub_bootstrap_exec::classify_bootstrap_failure(
        "ERROR: (RequestDisallowedByPolicy) Subnets should be associated with a network security group",
    );
    assert_eq!(nsg_denial.category, "azure_policy_denied");
    assert!(!nsg_denial.retryable);
    assert!(nsg_denial.remediation.contains("--subnet-nsg-id"));

    let pol = crate::hub_bootstrap_policy_inspector::inspect_policy_assignments_from_json(
        &serde_json::json!([
            {
                "name": "https-storage",
                "displayName": "Secure transfer to storage accounts should be enabled",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
            },
            {
                "name": "aks-no-local",
                "displayName": "AKS disableLocalAccounts",
                "enforcementMode": "Default",
                "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
            }
        ]),
    );
    let mut aca_argv = vec![String::from("--runtime"), String::from("aca")];
    crate::hub_bootstrap_policy_inspector::apply_policy_inspection_argv_overrides(
        &mut aca_argv,
        "container-apps",
        "postgres-aca",
        Some(&pol),
    );
    assert!(aca_argv.windows(2).any(|w| w == ["--storage-type", "AzureFile"]));

    let mut aks_argv = vec![String::from("--runtime"), String::from("aks")];
    crate::hub_bootstrap_policy_inspector::apply_policy_inspection_argv_overrides(
        &mut aks_argv,
        "aks",
        "postgres-flex",
        Some(&pol),
    );
    assert!(aks_argv.iter().any(|a| a == "--aks-disable-local-accounts"));
}

#[test]
fn classify_bootstrap_failure_maps_aca_unable_to_pull_image_without_quota_false_positive() {
    let log = "\
[deploy-console-azure] Creating Azure Files share (az storage share-rm create --quota 32 --enabled-protocols SMB)\n\
[deploy-console-azure] Applying Log Analytics daily cap (--law-daily-quota-gb 1)\n\
ERROR: Bad Request({\"error\":{\"code\":\"InvalidParameterValueInContainerTemplate\",\"message\":\"Field 'template.containers.contoso2-fdai-caj-mig-poc.image' is invalid with details: 'Invalid value: \\\"contoso2fdaipocacr.azurecr.io/fdai-pg-migrator:0.5.6\\\": unable to pull image using Managed identity /subscriptions/s/resourcegroups/rg/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-console for registry contoso2fdaipocacr.azurecr.io';.\"}})";
    let diag = classify_bootstrap_failure(log);
    assert_eq!(diag.category, "acr_pull_rbac_propagation");
    assert!(diag.retryable);
    assert!(diag.remediation_ko.contains("ACR"));

    let real_quota = classify_bootstrap_failure(
        "ERROR: Operation results in exceeding quota limits of Core. Maximum allowed: 4",
    );
    assert_eq!(real_quota.category, "quota_or_sku_unavailable");

    let sku_err = classify_bootstrap_failure("ERROR: SkuNotAvailable in koreacentral");
    assert_eq!(sku_err.category, "quota_or_sku_unavailable");
}

#[test]
fn classify_bootstrap_failure_handles_aca_network_quota_and_spinner_noise() {
    let spinner_prefix = "/ Running ..\r| Running ..\r\\ Running ..\r- Running ..\r".repeat(12);
    let raw_log = format!(
        "[deploy-console-azure] subscription=sub-1 runtime=aca database=self-hosted(postgres-aca) region=koreacentral rg=rg-demo\n\
         {spinner_prefix}ERROR: The managed environment operation failed because the Microsoft.Network/publicIPAddresses resource returned QuotaExceeded: Cannot create more than 10 public IP addresses for this subscription in this region."
    );
    let diag = classify_bootstrap_failure(&raw_log);
    assert_eq!(diag.category, "quota_or_sku_unavailable");
    assert!(diag.retryable);
    assert!(
        !diag.remediation.contains("--database self-hosted"),
        "already-self-hosted ACA network quota must not suggest --database self-hosted: {}",
        diag.remediation
    );
    assert!(diag.remediation.contains("Public IP") || diag.remediation.contains("networking quota"));
    assert!(diag.remediation_ko.contains("다른 Azure 리전"));
    let detail = diag.error_detail.expect("error_detail must be extracted cleanly");
    assert!(!detail.contains("/ Running .."), "spinner frames leaked into error_detail: {detail}");
    assert!(detail.contains("Microsoft.Network/publicIPAddresses"), "error_detail truncated: {detail}");
    assert!(detail.contains("QuotaExceeded"), "error_detail missing root error code: {detail}");

    // Non-quota ACA Managed Environment Microsoft.Network error gets a dedicated actionable category.
    let net_log = "\
[deploy-console-azure] subscription=sub-1 runtime=aca database=self-hosted(postgres-aca) region=koreacentral rg=rg-demo\n\
/ Running .. | Running .. \\ Running .. - Running .. / Running ..ERROR: The managed environment operation failed because the Microsoft.Network/virtualNetworks/subnets delegation validation failed for subnet snet-aca.";
    let net_diag = classify_bootstrap_failure(net_log);
    assert_eq!(net_diag.category, "aca_managed_environment_network_error");
    assert!(net_diag.retryable);
    let net_detail = net_diag.error_detail.expect("net error_detail extracted");
    assert!(!net_detail.contains("/ Running .."));
    assert!(net_detail.contains("delegation validation failed"));

    // Legitimate bullet lines starting with "- Running " must NOT be stripped as CLI spinners.
    let preserved = crate::hub_bootstrap_exec::normalize_terminal_output(
        "- Running database migrations\n/ Starting .. | Running .. ERROR: boom\n",
    );
    assert!(preserved.contains("- Running database migrations"), "preserved={preserved}");
    assert!(preserved.contains("\nERROR: boom"), "preserved={preserved}");
    assert!(!preserved.contains("/ Starting .."), "preserved={preserved}");

    // Policy denial mentioning "quota" must remain azure_policy_denied, not quota_or_sku_unavailable.
    let pol_quota = classify_bootstrap_failure(
        "ERROR: (RequestDisallowedByPolicy) Resource disallowed by policy 'enforce-network-quota-policy'.",
    );
    assert_eq!(pol_quota.category, "azure_policy_denied");
}

#[tokio::test]
async fn setup_status_exposes_supported_regions_and_configure_preserves_database() {
    use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
    use fdai_http_runtime::hyper::body::Bytes;
    use fdai_http_runtime::hyper::Request as HyperRequest;
    use fdai_http_runtime::hyper_util::client::legacy::Client;
    use fdai_http_runtime::hyper_util::rt::TokioExecutor;

    let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let app = build_bootstrap_routes_with_defaults(Arc::clone(&hub), BootstrapDefaults::from_env())
        .with_state(hub);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, app).await;
    });
    let origin = format!("http://127.0.0.1:{port}");
    let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
    let send = |method: &'static str, path: &'static str, extra: Vec<(&'static str, String)>, body: Option<String>| {
        let c = client.clone();
        async move {
            let mut b = HyperRequest::builder()
                .method(method)
                .uri(format!("http://127.0.0.1:{port}{path}"));
            if body.is_some() {
                b = b.header("content-type", "application/json");
            }
            for (k, v) in extra {
                b = b.header(k, v);
            }
            let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).unwrap();
            let resp = c.request(req).await.unwrap();
            let status = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
        }
    };

    let (st_code, st_json) = send("GET", "/setup/api/status", vec![], None).await;
    assert_eq!(st_code, StatusCode::OK);
    if std::env::var("FDAI_BOOTSTRAP_REGION").is_err() {
        assert_eq!(st_json["guided_profile"]["region"], "koreacentral");
    }
    let csrf = st_json["csrf_token"].as_str().unwrap().to_string();
    let regions = st_json["supported_matrix"]["regions"]
        .as_array()
        .expect("supported_matrix.regions must be an array");
    assert!(regions.len() >= 45);
    assert!(regions.iter().any(|r| r == "koreacentral"));
    assert!(regions.iter().any(|r| r == "japaneast"));
    assert!(regions.iter().any(|r| r == "westus3"));

    let (cfg1_code, cfg1_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
        Some(
            json!({
                "action": "configure",
                "payload": {
                    "runtime_platform": "container-apps",
                    "database_placement": "postgres-flex",
                    "region": "koreacentral"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(cfg1_code, StatusCode::OK);
    assert_eq!(cfg1_json["guided_profile"]["database_placement"], "postgres-flex");
    assert_eq!(cfg1_json["guided_profile"]["region"], "koreacentral");

    let (cfg2_code, cfg2_json) = send(
        "POST",
        "/setup/api/actions",
        vec![("origin", origin), ("x-fdai-csrf", csrf)],
        Some(
            json!({
                "action": "configure",
                "payload": {
                    "region": "japaneast"
                }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(cfg2_code, StatusCode::OK);
    assert_eq!(cfg2_json["guided_profile"]["region"], "japaneast");
    assert_eq!(
        cfg2_json["guided_profile"]["database_placement"],
        "postgres-flex",
        "region-only configure must preserve existing database_placement"
    );

    srv.abort();
}

#[test]
fn embedded_deploy_script_hardens_self_hosted_postgres_readiness_delete_and_password_sync() {
    let script = crate::hub_bootstrap_exec::EMBEDDED_DEPLOY_SCRIPT;
    assert!(
        script.contains("FailedIdentityOperation|pending delete operation")
            && script.contains("while [[ \"$_del_wait\" -lt 30 ]]"),
        "deploy-console-azure.sh must wait for failed Container App deletion and retry pending-delete MSI conflicts"
    );
    assert!(
        script.contains("PG_READY_OK=1")
            && script.contains("if [[ \"$PG_PROV\" != \"Succeeded\" || \"$PG_READY_OK\" -ne 1 ]]; then")
            && script.contains("dump_aca_app_diagnostics \"$CA_POSTGRES_NAME\""),
        "deploy-console-azure.sh must fail fast with Postgres revision diagnostics when latestReadyRevisionName never becomes ready"
    );
    assert!(
        script.contains("_PG_APP_READY=")
            && script.contains("\"${_PG_APP_READY}\" != \"$_PG_APP_LATEST\"")
            || (script.contains("_PG_APP_READY=") && script.contains("$_PG_APP_READY\" != \"$_PG_APP_LATEST")),
        "runtime_infra auto-skip must verify self-hosted Postgres latestReadyRevisionName matches latestRevisionName"
    );
    assert!(
        script.contains("PG_STARTUP_WRAPPER=")
            && script.contains("pg_isready -h 127.0.0.1 -p 5432 -q")
            && script.contains("if printf \"SET log_statement =")
            && script.contains("exec docker-entrypoint.sh postgres"),
        "self-hosted Postgres must reconcile POSTGRES_PASSWORD against existing PGDATA with retry after TCP startup while keeping docker-entrypoint.sh as PID 1"
    );
    assert!(
        script.contains("PG_REV_RUN=")
            && (script.contains("if [[ \"$PG_REV_RUN\" == \"Failed\" ]]; then")
                || script.contains("if [[ \"${PG_REV_RUN:-}\" == \"Failed\" ]]; then")),
        "self-hosted Postgres readiness poll must fail fast when latest revision enters Failed runningState"
    );
    assert!(
        script.contains("pg_isready -t 5 -h \"$PGHOST\"")
            && !script.contains("replicaTimeout: 420")
            && script.matches("replicaTimeout: $secs").count() == 2
            && script.contains("did not start within ${FDAI_DB_START_SECS:-450} seconds")
            && script.contains("did not respond to pg_isready after 30 retries"),
        "ACA migration job must bound pg_isready with -t 5, give a large database hours but a job that never starts only minutes, and log explicit connection/auth diagnostics"
    );
}

#[test]
fn resolve_failed_stage_reports_restarted_stage_during_resume_drift_repair() {
    let completed = vec![
        String::from("providers_rg"),
        String::from("acr_images"),
        String::from("identities_rbac"),
        String::from("database"),
        String::from("entra_app"),
        String::from("runtime_infra"),
    ];
    let skipped = vec![String::from("identities_rbac"), String::from("database")];
    let log_tail = "\
FDAI_STAGE_START=providers_rg\n\
FDAI_STAGE_REPAIRED=providers_rg\n\
FDAI_STAGE_START=runtime_infra\n\
ERROR: Conflict(FailedIdentityOperation pending delete operation)\n";

    // When runtime_infra restarts for drift repair on a resume from db_migrations and fails,
    // failed_stage must point to runtime_infra rather than falsely reporting db_migrations.
    let failed_via_current = resolve_failed_stage(
        "console",
        Some("runtime_infra"),
        &completed,
        &skipped,
        Some("db_migrations"),
        log_tail,
    );
    assert_eq!(failed_via_current.as_deref(), Some("runtime_infra"));

    let failed_via_log = resolve_failed_stage(
        "console",
        None,
        &completed,
        &skipped,
        Some("db_migrations"),
        log_tail,
    );
    assert_eq!(failed_via_log.as_deref(), Some("runtime_infra"));
}

#[test]
fn classify_bootstrap_failure_maps_pending_delete_and_aca_postgres_migration_failures() {
    let pending_delete_log = "\
[deploy-console-azure] Provisioning Private Endpoint for ACR\n\
ERROR: Conflict({\"error\":{\"code\":\"FailedIdentityOperation\",\"message\":\"Request specified that resource '/subscriptions/s/resourcegroups/rg/providers/Microsoft.App/containerApps/ca-fdai-postgres' is new, but resource already exists. This may be due to a pending delete operation, try again later.\"}})";
    let pending_diag = classify_bootstrap_failure(pending_delete_log);
    assert_eq!(pending_diag.category, "transient_resource_pending_delete");
    assert!(pending_diag.retryable);

    let mig_log = "\
[deploy-console-azure] Private ACR 'acr1' data-plane is not directly reachable\n\
[deploy-console-azure] Provisioning Private Endpoint (privatelink.file.core.windows.net)\n\
ERROR: ACA PostgreSQL migration job did not succeed (execution=caj-mig-1, status=Failed): {\"status\":\"Failed\"}";
    let mig_diag = classify_bootstrap_failure(mig_log);
    assert_eq!(mig_diag.category, "database_readiness_or_migration");
    assert!(mig_diag.retryable);

    let pg_ready_log = "\
[deploy-console-azure] Container App 'ca-fdai-postgres' revision status: [{\"health\":\"Unhealthy\"}]\n\
ERROR: Self-hosted PostgreSQL Container App 'ca-fdai-postgres' did not reach a ready revision (provisioningState=Succeeded, latestReadyRevision=none, latestRevision=ca-fdai-postgres--rev1, image=acr1.azurecr.io/fdai-pgvector:pg16). Inspect the revision status and logs above (registry access, startup probe, or storage volume mount), then resume.";
    let pg_diag = classify_bootstrap_failure(pg_ready_log);
    assert_eq!(pg_diag.category, "database_readiness_or_migration");
    assert!(pg_diag.retryable);
}

#[test]
fn readonly_policy_inspector_detects_private_endpoint_shared_key_and_allowed_locations() {
    use crate::hub_bootstrap_policy_inspector::inspect_policy_assignments_from_json;
    let raw = json!([
        {
            "name": "deny-public-network-access",
            "displayName": "Storage accounts should disable public network access",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
        },
        {
            "name": "enforce-pe-kv",
            "displayName": "Key Vault should use Private Endpoint",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-prod"
        },
        {
            "name": "deny-shared-key",
            "displayName": "Storage accounts should prevent shared key access",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
        },
        {
            "name": "allowed-regions",
            "displayName": "Allowed locations",
            "enforcementMode": "Default",
            "scope": "/providers/Microsoft.Management/managementGroups/mg-corp",
            "parameters": {
                "listOfAllowedLocations": {
                    "value": ["koreacentral", "koreasouth"]
                }
            }
        },
        {
            "name": "ignored-disabled-policy",
            "displayName": "Disable public network access (audit only)",
            "enforcementMode": "DoNotEnforce",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
        }
    ]);

    let report = inspect_policy_assignments_from_json(&raw);
    assert_eq!(report.status, "measured");
    assert_eq!(report.total_assignments_scanned, 5);
    assert!(report.public_network_access_restricted);
    assert!(report.private_endpoint_mandated);
    assert!(report.shared_key_or_dataplane_restricted);
    assert!(report.allowed_locations_restricted);
    assert_eq!(report.allowed_locations, vec!["koreacentral", "koreasouth"]);
    assert_eq!(report.constraints.len(), 4);
    assert!(report.recommendations.len() >= 3);
}

#[test]
fn readonly_policy_inspector_extracts_required_tags_from_builtin_and_korean_policies() {
    use crate::hub_bootstrap_policy_inspector::inspect_policy_assignments_from_json;
    let raw = json!([
        {
            "name": "require-rg-env-tag",
            "displayName": "Require a tag on resource groups",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001",
            "parameters": { "tagName": { "value": "env" } }
        },
        {
            "name": "require-rg-service-tag-ko",
            "displayName": "리소스 그룹에 service 태그 필수",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
        },
        {
            "name": "9eb3494ab7a9459bb937e555",
            "displayName": "Tag 입력 필수 = \"owner\", 값 입력 필수 = \"담당자 Name\" to Resourcegroups",
            "enforcementMode": "Default",
            "scope": "/providers/Microsoft.Management/managementGroups/mg-root",
            "parameters": {}
        }
    ]);
    let report = inspect_policy_assignments_from_json(&raw);
    assert_eq!(report.status, "measured");
    assert!(report.tag_or_naming_restricted);
    assert_eq!(report.required_tags, vec!["env", "owner", "service"]);
    assert!(report.recommendations.iter().any(|r| r.contains("env, owner, service")));
    assert!(report.recommendations_ko.iter().any(|r| r.contains("env, owner, service")));
}

#[test]
fn readonly_policy_inspector_detects_builtin_guids_and_multi_category_initiatives() {
    use crate::hub_bootstrap_policy_inspector::inspect_policy_assignments_from_json;
    let raw = json!([
        {
            "name": "corp-lz-initiative",
            "displayName": "Enterprise Landing Zone Public Network Access & Tag Initiative",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001",
            "parameters": { "tagName": { "value": "costcenter" }, "effect": { "value": "Deny" } }
        },
        {
            "name": "guid-only-https-storage",
            "displayName": "AZ-SEC-001",
            "policyDefinitionId": "/providers/Microsoft.Authorization/policyDefinitions/404c3081-a854-4457-ae30-26a93ef643f9",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001",
            "parameters": { "effect": { "value": "Deny" } }
        },
        {
            "name": "guid-only-subnet-nsg",
            "displayName": "AZ-NET-002",
            "policyDefinitionId": "/providers/Microsoft.Authorization/policyDefinitions/e71308d3-144b-4262-b144-efdc3cc90517",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
        },
        {
            "name": "guid-only-aks-local-accounts",
            "displayName": "AZ-AKS-003",
            "policyDefinitionId": "/providers/Microsoft.Authorization/policyDefinitions/1a5b4dca-0b6f-4cf5-907c-56316bc1bf3d",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001"
        },
        {
            "name": "disabled-effect-assignment",
            "displayName": "Storage defaultAction Deny (disabled)",
            "policyDefinitionId": "/providers/Microsoft.Authorization/policyDefinitions/2a1a9cdf-e04d-429a-8416-3bfb72a1b26f",
            "enforcementMode": "Default",
            "scope": "/subscriptions/00000000-0000-0000-0000-000000000001",
            "parameters": { "effect": { "value": "Disabled" } }
        }
    ]);
    let report = inspect_policy_assignments_from_json(&raw);
    assert_eq!(report.status, "measured");
    assert!(report.public_network_access_restricted);
    assert!(report.tag_or_naming_restricted);
    assert_eq!(report.required_tags, vec!["costcenter"]);
    assert!(report.https_only_storage_mandated);
    assert!(report.subnet_nsg_mandated);
    assert!(report.aks_local_accounts_disabled);
    assert!(report.local_auth_disabled_mandated);
    assert!(!report.storage_default_deny_mandated, "Disabled effect assignment must be skipped");
    assert!(report.has_any_constraint());
    assert_eq!(
        report
            .constraints
            .iter()
            .find(|c| c.assignment_name == "guid-only-https-storage")
            .and_then(|c| c.effect.as_deref()),
        Some("Deny")
    );
}

#[test]
fn merges_custom_policy_definition_rule_allowed_tag_values_and_evaluates_plan() {
    use crate::hub_bootstrap_policy_inspector::{
        evaluate_plan_against_policy, inspect_policy_assignments_from_json,
        merge_policy_definition_rule_into_inspection,
    };
    let assignments = json!([
        {
            "name": "9eb3494ab7a9459bb937e555",
            "displayName": "Tag 입력 필수 = \"env\", 값 입력 필수 = \"운영환경 Name\" to Resourcegroups",
            "enforcementMode": "Default",
            "scope": "/providers/Microsoft.Management/managementGroups/mg-customer",
            "policyDefinitionId": "/providers/Microsoft.Management/managementGroups/mg-customer/providers/Microsoft.Authorization/policyDefinitions/custom-env-tag",
            "parameters": {}
        }
    ]);
    let mut ins = inspect_policy_assignments_from_json(&assignments);
    assert_eq!(ins.required_tags, vec!["env"]);
    assert!(ins.allowed_tag_values.is_empty());

    let custom_def = json!({
        "properties": {
            "policyRule": {
                "if": {
                    "allOf": [
                        { "field": "type", "equals": "Microsoft.Resources/subscriptions/resourceGroups" },
                        { "not": { "field": "tags['env']", "in": ["prd", "dev", "qas", "poc", "com"] } }
                    ]
                },
                "then": { "effect": "deny" }
            }
        }
    });
    merge_policy_definition_rule_into_inspection(&mut ins, &custom_def, None, None);
    assert_eq!(
        ins.allowed_tag_values.get("env").cloned().unwrap_or_default(),
        vec!["prd", "dev", "qas", "poc", "com"]
    );

    let audit_def = json!({
        "properties": {
            "policyRule": {
                "if": { "field": "tags['costCenter']", "exists": "false" },
                "then": { "effect": "audit" }
            }
        }
    });
    merge_policy_definition_rule_into_inspection(&mut ins, &audit_def, None, None);
    assert!(!ins.required_tags.iter().any(|k| k.eq_ignore_ascii_case("costCenter")));

    let mut prod_tags = std::collections::BTreeMap::new();
    prod_tags.insert(String::from("env"), String::from("prod"));
    prod_tags.insert(String::from("service"), String::from("fdai"));
    let conflict = evaluate_plan_against_policy(
        "koreacentral",
        "production",
        "console",
        "private-backends",
        &prod_tags,
        &ins,
    )
    .expect("env=prod should be flagged during dry-run");
    assert_eq!(conflict.category, "azure_policy_denied");
    assert!(conflict.retryable);
    assert_eq!(conflict.missing_tags, vec!["env"]);
    assert_eq!(
        conflict.allowed_tag_values.get("env").cloned().unwrap_or_default(),
        vec!["prd", "dev", "qas", "poc", "com"]
    );
    assert!(conflict.remediation.contains("'prod'"));

    let mut prd_tags = std::collections::BTreeMap::new();
    prd_tags.insert(String::from("env"), String::from("prd"));
    prd_tags.insert(String::from("service"), String::from("fdai"));
    assert!(evaluate_plan_against_policy(
        "koreacentral",
        "production",
        "console",
        "private-backends",
        &prd_tags,
        &ins,
    )
    .is_none());

    ins.allowed_locations_restricted = true;
    ins.allowed_locations = vec![String::from("koreacentral"), String::from("koreasouth")];
    let loc_conflict = evaluate_plan_against_policy(
        "eastus",
        "production",
        "console",
        "private-backends",
        &prd_tags,
        &ins,
    )
    .expect("disallowed region should be flagged");
    assert_eq!(loc_conflict.allowed_locations, vec!["koreacentral", "koreasouth"]);

    ins.public_network_access_restricted = true;
    let net_conflict = evaluate_plan_against_policy(
        "koreacentral",
        "production",
        "console",
        "public",
        &prd_tags,
        &ins,
    )
    .expect("public network mode should be flagged when PNA policy active");
    assert_eq!(
        net_conflict.recommended_network_mode.as_deref(),
        Some("private-backends")
    );
}

/// Issue #3258: an explicit handoff tag wins over keywords on earlier lines, for every tag.
#[test]
fn classify_bootstrap_failure_explicit_handoff_tag_wins_over_earlier_keywords() {
    let earlier = [
        "WARNING: previous attempt: executor_timeout",
        "WARNING: RequestDisallowedByPolicy on an optional resource, continuing",
        "WARNING: SkuNotAvailable, trying the next size",
        "ERROR: QuotaExceeded in koreacentral, trying the next region",
        "WARNING: LocationIsOfferRestricted for PostgreSQL",
        "WARNING: Authorization_RequestDenied",
        "WARNING: another operation is in progress",
    ];
    let tags = [
        ("entra_app_admin", "entra_app_permission_denied"),
        ("azure_rbac_admin", "rbac_role_assignment_denied"),
        ("azure_provider_admin", "azure_provider_registration_denied"),
        ("azure_dns_admin", "azure_private_dns_handoff_required"),
        ("azure_network_admin", "azure_network_handoff_required"),
        ("azure_rg_admin", "azure_rg_creation_denied"),
    ];
    for (tag, category) in tags {
        for line in earlier {
            let log = format!(
                "{line}\n--- FDAI_PRIVILEGED_HANDOFF_BEGIN ({tag}) ---\naz example command\n--- FDAI_PRIVILEGED_HANDOFF_END ---\n"
            );
            let diag = classify_bootstrap_failure(&log);
            assert_eq!(diag.category, category, "tag {tag} after: {line}");
            assert!(diag.is_handoff);
            assert!(diag.handoff_commands.as_deref().unwrap_or("").contains("az example command"));
        }
    }
}

#[test]
fn classify_bootstrap_failure_still_reports_a_new_failure_after_a_handoff() {
    let handoff = "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (entra_app_admin) ---\naz example command\n--- FDAI_PRIVILEGED_HANDOFF_END ---\n";
    for (line, category) in [
        ("executor_timeout", "executor_timeout"),
        ("ERROR: SkuNotAvailable in koreacentral", "quota_or_sku_unavailable"),
    ] {
        let diag = classify_bootstrap_failure(&format!("{handoff}{line}\n"));
        assert_eq!(diag.category, category);
    }
}

#[test]
fn resource_group_owner_needs_an_administrator_only_for_a_wider_read_scope() {
    assert!(!needs_wider_read_scope(Some("resource_group"), "rg"));
    assert!(needs_wider_read_scope(Some("resource_group"), "subscription"));
    assert!(needs_wider_read_scope(Some("resource_group"), "management-group"));
    assert!(!needs_wider_read_scope(Some("subscription"), "subscription"));
}

#[test]
fn a_missing_or_older_version_fails_before_the_plan() {
    let catalog = [json!({"release_id": "0.6.64"}), json!({"release_id": "0.5.2"})];
    let detail = |c: Option<&str>, cat: &[Value], i: Option<&str>| {
        release_version_check(c, cat, i).map(|v| v["detail"].as_str().unwrap_or_default().to_string())
    };
    assert_eq!(detail(None, &catalog, Some("0.6.64")), None);
    assert_eq!(detail(Some("0.6.64"), &catalog, Some("0.6.37")), None);
    assert!(detail(Some("9.9.9"), &catalog, None).is_some_and(|d| d.contains("no version 9.9.9")));
    assert!(detail(Some("0.5.2"), &catalog, Some("0.6.37")).is_some_and(|d| d.contains("cannot go back to 0.5.2")));
    // An unread catalog says nothing about the version.
    assert_eq!(detail(Some("9.9.9"), &[], None), None);
}

#[test]
fn a_policy_that_the_setup_meets_needs_no_action_and_a_conflict_names_the_value() {
    let mut pol = crate::hub_bootstrap_policy_inspector::ReadOnlyPolicyInspection::not_measured("x");
    pol.status = String::from("measured");
    pol.tag_or_naming_restricted = true;
    assert!(!pol.is_met_when_plan_has_no_conflict(), "a tag rule without known keys needs a look");
    pol.required_tags = vec![String::from("env"), String::from("owner")];
    pol.allowed_tag_values = [(String::from("env"), vec![String::from("prd"), String::from("dev")])].into();
    assert!(pol.is_met_when_plan_has_no_conflict());
    let judge = |tags: &[(&str, &str)]| {
        let tags: std::collections::BTreeMap<String, String> = tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        crate::hub_bootstrap_policy_inspector::evaluate_plan_against_policy("koreacentral", "production", "console", "full-private", &tags, &pol)
            .map(|c| (c.setup_text(&tags, true), c.setup_text(&tags, false)))
    };
    assert_eq!(judge(&[("env", "prd"), ("owner", "me")]), None);
    let (ko, en) = judge(&[("env", "prod")]).unwrap();
    assert!(ko.contains("env=prod (허용 값: prd, dev)") && ko.contains("owner 없음"), "{ko}");
    assert!(en.contains("env=prod (allowed: prd, dev)") && en.contains("owner is missing"), "{en}");
    pol.local_auth_disabled_mandated = true;
    assert!(!pol.is_met_when_plan_has_no_conflict(), "the plan check does not cover this rule");
}

#[test]
fn classify_bootstrap_failure_names_the_missing_public_ip_feature() {
    let azure = "ERROR: (SubscriptionNotRegisteredForFeature) Subscription /subscriptions/11111111-1111-1111-1111-111111111111/resourceGroups//providers/Microsoft.Network/subscriptions/ is not registered for feature Microsoft.Network/AllowBringYourOwnPublicIpAddress required to carry out the requested operation.\n";
    let block = "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (azure_provider_admin) ---\naz feature register --from-script\n--- FDAI_PRIVILEGED_HANDOFF_END ---\n";
    for (log, command) in [
        (String::from(azure), "az feature register --namespace Microsoft.Network --name AllowBringYourOwnPublicIpAddress --subscription \"11111111-1111-1111-1111-111111111111\""),
        (format!("{azure}{block}"), "az feature register --from-script"),
    ] {
        let diag = classify_bootstrap_failure(&log);
        assert_eq!((diag.category.as_str(), diag.is_handoff), ("public_ip_feature_missing", true));
        assert!(diag.handoff_commands.unwrap().contains(command));
        // The way without a public IP comes before the commands.
        assert!(diag.remediation.find("Hub route (UDR)") < diag.remediation.find("keep the NAT gateway"));
        assert!(diag.error_detail.unwrap().contains("SubscriptionNotRegisteredForFeature"));
    }
}

#[test]
fn classify_bootstrap_failure_names_blocked_outbound_traffic() {
    // Azure CLI adds a crash of its own telemetry after the real error.
    let log = "\
FDAI_STAGE_DONE=runtime_infra\n\
FDAI_STAGE_START=db_migrations\n\
[deploy-console-azure] Running VNet-internal ACA migration job (caj-fdai-pg-migrate) against private PostgreSQL (psql.example:5432)...\n\
ERROR: Bad Request({\"error\":{\"code\":\"WebhookValidationTimeout\",\"message\":\"Validation of container app creation/update timed out, which might be caused by required network access being blocked. Please check network configuration.\"}})\n\
Traceback (most recent call last):\n\
  File \"/opt/az/lib/python3.14/json/encoder.py\", line 182, in default\n\
    raise TypeError(f'Object of type {o.__class__.__name__} '\n\
TypeError: Object of type HTTPError is not JSON serializable\n\
when serializing dict item 'properties'";
    let diag = classify_bootstrap_failure(log);
    assert_eq!((diag.category.as_str(), diag.retryable, diag.is_handoff), ("outbound_blocked", true, false));
    assert!(diag.remediation.contains("network test") && diag.remediation_ko.contains("네트워크 테스트"));
    assert!(diag.error_detail.unwrap().contains("WebhookValidationTimeout"));
}

#[test]
fn a_blocked_sign_in_address_is_a_network_cause_and_not_a_missing_role() {
    for error in [
        "ERROR: Container App 'ca-pg' was not updated: Error: authentication with Azure Key Vault failed using managed identity 'id-1'. Ensure the identity has the correct access policies or RBAC role assignments on the Key Vault: unable to resolve an endpoint: server response error",
        "ERROR: the new network still cannot reach login.microsoftonline.com over TCP 443, so Azure cannot start containers there. Allow these addresses on the firewall at 10.0.0.4, then resume.",
    ] {
        let diag = classify_bootstrap_failure(&format!("FDAI_STAGE_START=runtime_infra\n{error}\n"));
        assert_eq!((diag.category.as_str(), diag.retryable), ("outbound_blocked", true), "{error}");
    }
}

#[test]
fn a_dead_hub_peering_names_the_administrator_and_keeps_the_command() {
    let log = "FDAI_STAGE_START=providers_rg\nERROR: the hub peering 'p1' lost its FDAI side, and Azure cannot connect it again. An administrator of the hub must delete it, then test again: az network vnet peering delete -n \"p1\"\n";
    let diag = classify_bootstrap_failure(log);
    assert_eq!((diag.category.as_str(), diag.retryable), ("hub_peering_dead", true));
    assert!(diag.error_detail.unwrap().contains("peering delete"));
}
