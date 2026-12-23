//! Bootstrap preflight, logs, abort, rollback-plan, and naming-preview HTTP handlers.
//! Extracted from `hub_bootstrap.rs` to preserve single-responsibility module boundaries.

use super::*;

pub(super) async fn handle_setup_api_preflight(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
    fdai_http_runtime::axum::extract::Query(q): fdai_http_runtime::axum::extract::Query<
        std::collections::BTreeMap<String, String>,
    >,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
    }
    let force_refresh = q
        .get("refresh")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let probe_target = {
        let Ok(mut guard) = ctx.session.write() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        sync_accounts_with_hub_entra(&mut guard, &ctx.hub);
        let (sub_id, _) = guard.active_subscription();
        let user = guard.accounts.first().and_then(account_identity_key);
        let sel_probe = BootstrapMatrixSelection {
            runtime_platform: guard.runtime_platform.clone(),
            database_placement: guard.database_placement.clone(),
            deployment_mode: guard.deployment_mode.clone(),
            region: guard.region.clone(),
        };
        let planned_probe = resolve_planned_resources_with_network(
            &sel_probe,
            sub_id.as_deref(),
            guard.resource_group.as_deref(),
            guard.vnet_name.as_deref(),
            guard.vnet_cidr.as_deref(),
            &guard.network_access_mode,
            &guard.naming,
        );
        let (eff_rg_base, _, _) = guard.effective_resource_group_for(
            &guard.runtime_platform,
            &guard.region,
            sub_id.as_deref(),
        );
        let target_rg = planned_probe
            .iter()
            .find(|r| r.key == "resource_group")
            .map(|r| r.name.clone())
            .unwrap_or(eff_rg_base);
        let matrix_key = format!(
            "{}|{}|{}",
            guard.runtime_platform, guard.database_placement, guard.network_access_mode
        );
        let needs_probe = sub_id.as_deref().is_some_and(|sid| {
            guard.permissions_probe.as_ref().is_none_or(|p| {
                let user_changed = match (p.account_user.as_deref(), user.as_deref()) {
                    (Some(a), Some(b)) => !a.eq_ignore_ascii_case(b),
                    (None, None) => false,
                    _ => true,
                };
                let matrix_changed = p.probed_matrix_key.as_deref() != Some(matrix_key.as_str());
                let rg_changed = p.permission_scope.as_deref() != Some("subscription")
                    && p.probed_resource_group.as_deref() != Some(target_rg.as_str());
                let rp_probe_unknown = p.policy_and_providers == "unknown";
                force_refresh
                    || p.subscription_id != sid
                    || user_changed
                    || matrix_changed
                    || rg_changed
                    || rp_probe_unknown
            })
        });
        if needs_probe {
            sub_id.map(|sid| {
                (
                    sid,
                    user,
                    target_rg,
                    guard.runtime_platform.clone(),
                    guard.database_placement.clone(),
                    guard.network_access_mode.clone(),
                )
            })
        } else {
            None
        }
    };
    if let Some((sid, user, target_rg, runtime_platform, database_placement, network_access_mode)) =
        probe_target
    {
        if let Some(probed) =
            crate::hub_bootstrap_permissions::probe_azure_bootstrap_permissions_for_target(
                &sid,
                user.as_deref(),
                Some(target_rg.as_str()),
                &runtime_platform,
                &database_placement,
                &network_access_mode,
            )
            .await
        {
            if let Ok(mut guard) = ctx.session.write() {
                guard.permissions_probe = Some(probed);
            }
        }
    }
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    sync_accounts_with_hub_entra(&mut guard, &ctx.hub);
    let matrix_ok = validate_bootstrap_matrix(
        &guard.runtime_platform,
        &guard.database_placement,
        &guard.deployment_mode,
        &guard.region,
    )
    .is_ok();
    let hub_url_ok = validate_release_hub_url(&guard.release_hub_url).is_ok();
    let edition_ok = validate_bootstrap_edition(&guard.edition).is_ok();
    let (active_sub_id, _) = guard.active_subscription();
    let (effective_rg, rg_mode, _) = guard.effective_resource_group_for(
        &guard.runtime_platform,
        &guard.region,
        active_sub_id.as_deref(),
    );
    let vnet_name_ok = guard
        .vnet_name
        .as_deref()
        .map_or(true, |v| validate_vnet_name(v).is_ok());
    let vnet_cidr_ok = guard
        .vnet_cidr
        .as_deref()
        .map_or(true, |v| validate_vnet_cidr(v).is_ok());
    let sel_pf = BootstrapMatrixSelection {
        runtime_platform: guard.runtime_platform.clone(),
        database_placement: guard.database_placement.clone(),
        deployment_mode: guard.deployment_mode.clone(),
        region: guard.region.clone(),
    };
    let pf_planned = resolve_planned_resources_with_network(
        &sel_pf,
        active_sub_id.as_deref(),
        guard.resource_group.as_deref(),
        guard.vnet_name.as_deref(),
        guard.vnet_cidr.as_deref(),
        &guard.network_access_mode,
        &guard.naming,
    );
    let net_mode_ok = validate_network_access_mode(&guard.network_access_mode).is_ok()
        && validate_vnet_cidr_for_network_mode(
            guard.vnet_cidr.as_deref(),
            &guard.runtime_platform,
            &guard.network_access_mode,
        )
        .is_ok()
        && (guard.network_access_mode == "public"
            || guard.private_dns_mode != "existing"
            || guard
                .private_dns_resource_group
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()));
    let pf_effective_rg = pf_planned
        .iter()
        .find(|r| r.key == "resource_group")
        .map(|r| r.name.as_str())
        .unwrap_or(effective_rg.as_str());
    let rg_ok = validate_azure_resource_group(pf_effective_rg).is_ok();
    let pf_effective_vnet = pf_planned
        .iter()
        .find(|r| r.key == "vnet")
        .map(|r| r.name.as_str())
        .or(guard.vnet_name.as_deref())
        .unwrap_or("auto-generated");
    let vnet_ok = vnet_name_ok
        && vnet_cidr_ok
        && pf_planned
            .iter()
            .find(|r| r.key == "vnet")
            .map_or(true, |r| r.valid);
    let naming_ok = pf_planned.iter().all(|r| r.valid);
    let has_account = !guard.accounts.is_empty();
    let is_lite_free = guard.edition == "lite-observe-alert"
        || guard
            .stencil_profile_summary
            .as_ref()
            .and_then(|v| v.get("watermark_free"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let toolchain = probe_local_toolchain();
    let (toolchain_meta, required_present, required_missing, optional_missing) =
        build_toolchain_requirements(
            &toolchain,
            &guard.runtime_platform,
            &guard.database_placement,
            &guard.network_access_mode,
        );
    let rg_is_custom = rg_mode == "custom" || guard.naming.is_custom_active();
    let vnet_cidr_en = guard.vnet_cidr.as_deref().unwrap_or("auto-select free /24");
    let vnet_cidr_ko = guard.vnet_cidr.as_deref().unwrap_or("빈 /24 자동 선택");
    let mut checks = vec![
        json!({
            "id": "azure-subscription",
            "label": "Active Azure CLI subscription",
            "label_ko": "활성 Azure CLI 구독 확인",
            "status": if has_account { "pass" } else { "warn" },
            "detail": if has_account {
                format!("{} active subscription(s) detected", guard.accounts.len())
            } else {
                String::from("No subscription refreshed yet; click 'Refresh active subscription' or sign in.")
            },
            "detail_ko": if has_account {
                format!("활성 구독 {}개 확인됨", guard.accounts.len())
            } else {
                String::from("연결된 구독이 아직 없습니다. '현재 구독 새로 고침' 또는 Azure 로그인을 실행하세요.")
            },
        }),
        json!({
            "id": "local-toolchain",
            "label": "Local CLI toolchain for selected target",
            "label_ko": "선택 대상용 로컬 CLI 도구 준비 상태",
            "status": if required_missing.is_empty() { "pass" } else { "warn" },
            "detail": if !required_missing.is_empty() {
                format!("Missing required CLI tool(s): {}", required_missing.join(", "))
            } else if optional_missing.is_empty() {
                format!("All required and optional CLI tools installed ({})", required_present.join(", "))
            } else {
                format!(
                    "Required tools ready ({}) · optional tools not needed for this target: {}",
                    required_present.join(", "),
                    optional_missing.join(", ")
                )
            },
            "detail_ko": if !required_missing.is_empty() {
                format!("필수 CLI 도구 미설치: {}", required_missing.join(", "))
            } else if optional_missing.is_empty() {
                format!("필수 및 선택 CLI 도구 모두 준비됨 ({})", required_present.join(", "))
            } else {
                format!(
                    "필수 도구 준비됨 ({}) · 현재 구성에 불필요한 선택 도구: {}",
                    required_present.join(", "),
                    optional_missing.join(", ")
                )
            },
        }),
        json!({
            "id": "matrix-colocation",
            "label": "2x2 same-region runtime & PostgreSQL matrix",
            "label_ko": "2×2 동일 리전 런타임·PostgreSQL 정합성",
            "status": if matrix_ok { "pass" } else { "fail" },
            "detail": format!("{} + {} in {}", guard.runtime_platform, guard.database_placement, guard.region),
            "detail_ko": format!("{} + {} · 리전 {}", guard.runtime_platform, guard.database_placement, guard.region),
        }),
        json!({
            "id": "target-resource-group",
            "label": "Target Azure resource group",
            "label_ko": "대상 Azure 리소스 그룹",
            "status": if rg_ok { "pass" } else { "fail" },
            "detail": format!(
                "{} ({})",
                pf_effective_rg,
                if rg_is_custom {
                    "custom · created automatically if absent"
                } else {
                    "auto-created if absent"
                }
            ),
            "detail_ko": format!(
                "{} ({})",
                pf_effective_rg,
                if rg_is_custom {
                    "사용자 지정 · 없으면 자동 생성"
                } else {
                    "기본 자동 생성 · 없으면 자동 생성"
                }
            ),
        }),
        json!({
            "id": "target-vnet",
            "label": "Virtual Network & CIDR range",
            "label_ko": "가상 네트워크(VNet) 및 CIDR 대역",
            "status": if vnet_ok { "pass" } else { "fail" },
            "detail": format!("{pf_effective_vnet} · {vnet_cidr_en}"),
            "detail_ko": format!("{pf_effective_vnet} · {vnet_cidr_ko}"),
        }),
        json!({
            "id": "private-endpoints",
            "label": "Network isolation & Private Endpoints",
            "label_ko": "네트워크 격리 및 Private Endpoint",
            "status": if !net_mode_ok { "fail" } else if guard.network_access_mode == "full-private" { "warn" } else { "pass" },
            "detail": match guard.network_access_mode.as_str() {
                "private-backends" => String::from("private-backends (ACR Premium PE + DB/Storage PE; public HTTPS Console + Easy Auth)"),
                "full-private" => String::from("full-private (All backend PEs + Private Console Ingress; VPN/Bastion/VNet access required)"),
                _ => String::from("public (default compatibility profile)"),
            },
            "detail_ko": match guard.network_access_mode.as_str() {
                "private-backends" => String::from("백엔드 Private Endpoint (ACR Premium PE + DB/스토리지 PE · 콘솔 HTTPS + Easy Auth)"),
                "full-private" => String::from("완전 폐쇄망 (백엔드 PE + 콘솔 내부 전용 진입점 · VPN/Bastion/VNet 접속 필요)"),
                _ => String::from("공개 기본 프로필 (하위 호환)"),
            },
        }),
        json!({
            "id": "resource-naming",
            "label": "Pre-creation Azure resource naming rules",
            "label_ko": "생성 전 Azure 리소스 명명 규칙 검증",
            "status": if naming_ok { "pass" } else { "fail" },
            "detail": format!(
                "{} ({} planned resources validated)",
                if guard.naming.is_custom_active() { "custom naming" } else { "Microsoft CAF default" },
                pf_planned.len()
            ),
            "detail_ko": format!(
                "{} ({}개 예정 리소스 이름 검증 완료)",
                if guard.naming.is_custom_active() { "사용자 지정 명명 규칙" } else { "Microsoft CAF 기본 규칙" },
                pf_planned.len()
            ),
        }),
        json!({
            "id": "release-hub-trust",
            "label": "Release Hub HTTPS endpoint & key trust",
            "label_ko": "Release Hub HTTPS 엔드포인트 및 신뢰 키",
            "status": if hub_url_ok { "pass" } else { "fail" },
            "detail": guard.release_hub_url,
            "detail_ko": guard.release_hub_url,
        }),
        json!({
            "id": "edition-stencil",
            "label": "Edition / Stencil overlay validation",
            "label_ko": "에디션 · Stencil 프로필 검증",
            "status": if edition_ok { "pass" } else { "fail" },
            "detail": if is_lite_free {
                format!("{} (Free, watermark-free Lite scope)", guard.edition)
            } else {
                format!("{} (Requires upstream Ed25519 entitlement; otherwise Trial watermark)", guard.edition)
            },
            "detail_ko": if is_lite_free {
                format!("{} (무료 · 워터마크 없는 경량 Lite 범위)", guard.edition)
            } else {
                format!("{} (업스트림 Ed25519 서명 권한 필요 · 미적용 시 체험판 워터마크)", guard.edition)
            },
        }),
        json!({
            "id": "approval-guard",
            "label": "Explicit plan digest & confirmation gate",
            "label_ko": "명시적 계획 다이제스트 및 확인 게이트",
            "status": "pass",
            "detail": "128-bit nonce, 15-minute review TTL, constant-time confirmation check",
            "detail_ko": "128비트 논스, 15분 검토 만료 시간, 상수 시간 확인 검증",
        }),
    ];
    if let Some(ref probe) = guard.permissions_probe {
        let is_rg_scoped = probe.permission_scope.as_deref() == Some("resource_group");
        let has_writable_rgs = !probe.writable_resource_groups.is_empty();
        let active_acct = guard.accounts.first();
        let active_is_mi = active_acct.is_some_and(is_managed_identity_account);
        let active_principal_oid = active_acct
            .and_then(|a| a.get("principal_oid"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let active_user = active_acct
            .and_then(|a| a.get("user"))
            .and_then(Value::as_str)
            .unwrap_or("<installer-upn>");
        let sub_placeholder = active_sub_id.as_deref().unwrap_or("<subscription-id>");
        let rbac_commands: Option<String> = if probe.subscription_role == "missing" && !has_writable_rgs {
            let grant_cmd = crate::hub_bootstrap_identity::format_rg_contributor_grant_command(
                sub_placeholder,
                pf_effective_rg,
                active_user,
                active_is_mi,
                active_principal_oid,
            );
            let rg_tags_frag = crate::hub_bootstrap_tags::format_handoff_rg_tags_fragment(
                &guard.deployment_mode,
                &guard.region,
                &guard.install_target,
                &guard.resource_tags,
                probe.policy_inspection.as_ref().map(|p| p.required_tags.as_slice()),
            );
            Some(format!(
                "# Run as Azure Subscription Owner or User Access Administrator:\n\
                 az account set --subscription \"{sub_placeholder}\"\n\
                 az group create --name \"{pf_effective_rg}\" --location \"{region}\"{rg_tags_frag}\n\
                 {grant_cmd}",
                region = guard.region
            ))
        } else {
            None
        };
        let mut rbac_check = json!({
            "id": "azure-rbac-delegation",
            "label": "Azure subscription RBAC & UAMI delegation",
            "label_ko": "Azure 구독 RBAC 및 관리 ID 권한 위임",
            "status": if probe.subscription_role == "missing" && !has_writable_rgs {
                "fail"
            } else if probe.rbac_delegation == "verified" && !is_rg_scoped {
                "pass"
            } else {
                "warn"
            },
            "detail": if probe.subscription_role == "missing" && has_writable_rgs {
                format!(
                    "RG-scoped Contributor detected on existing resource group(s): {}. Apply one below to deploy without subscription-wide permissions.",
                    probe.writable_resource_groups.join(", ")
                )
            } else if probe.subscription_role == "missing" {
                String::from("Signed-in account lacks Contributor/Owner permissions on this subscription or target RG. Have a Subscription Admin create the RG and grant RG-scoped Contributor using the CLI below, or enter an existing RG where you hold Contributor.")
            } else if is_rg_scoped {
                format!(
                    "RG-scoped Contributor verified ({}): deployment in this existing resource group is ready; 1-time Subscription Admin handoff expected for UAMI RBAC (and unregistered RPs, if any).",
                    probe.probed_resource_group.as_deref().unwrap_or(pf_effective_rg)
                )
            } else if probe.rbac_delegation == "verified" {
                String::from("Signed-in account holds both resource provisioning and roleAssignments/write permissions.")
            } else {
                String::from("Contributor split-privilege mode detected: deployment will pause once for Azure Subscription Owner / User Access Administrator to run RBAC commands.")
            },
            "detail_ko": if probe.subscription_role == "missing" && has_writable_rgs {
                format!(
                    "기존 리소스 그룹({})에 대한 RG 범위 Contributor 권한이 감지되었습니다. 아래 버튼을 눌러 해당 RG를 선택하면 구독 전체 권한 없이 배포할 수 있습니다.",
                    probe.writable_resource_groups.join(", ")
                )
            } else if probe.subscription_role == "missing" {
                String::from("로그인된 계정에 구독 또는 대상 RG 배포 권한(Contributor/Owner)이 없습니다. 아래 명령을 구독 관리자가 실행해 RG 범위 Contributor를 부여하거나, 권한이 있는 기존 RG 이름을 2단계에 입력하세요.")
            } else if is_rg_scoped {
                format!(
                    "RG 범위 Contributor 권한 확인됨 ({}): 기존 리소스 그룹 배포는 가능하며, UAMI RBAC(및 미등록 RP가 있는 경우)만 구독 관리자 CLI 1회 실행이 필요합니다.",
                    probe.probed_resource_group.as_deref().unwrap_or(pf_effective_rg)
                )
            } else if probe.rbac_delegation == "verified" {
                String::from("로그인된 계정에 리소스 배포와 RBAC 역할 할당(roleAssignments/write) 권한이 모두 확인되었습니다.")
            } else {
                String::from("Contributor 분리 권한(협업 설치) 모드: 배포 중 Azure 구독 Owner 또는 User Access Administrator의 RBAC CLI 1회 실행이 필요합니다.")
            },
        });
        if probe.subscription_role == "missing" && has_writable_rgs {
            rbac_check["suggested_rgs"] = json!(probe.writable_resource_groups);
        }
        if let Some(cmds) = rbac_commands {
            rbac_check["action_commands"] = Value::String(cmds);
        }
        checks.push(rbac_check);
        let pre_app_configured = guard.console_entra_app_id.as_deref().is_some_and(|s| !s.is_empty());
        let planned_entra_name = pf_planned
            .iter()
            .find(|r| r.key == "entra_app")
            .map(|r| r.name.as_str())
            .unwrap_or("fdai-app-console");
        let mut entra_check = json!({
            "id": "entra-app-registration",
            "label": "Microsoft Entra ID Easy Auth app registration",
            "label_ko": "Microsoft Entra ID Easy Auth 앱 등록 권한",
            "status": if pre_app_configured || probe.entra_directory == "verified" {
                "pass"
            } else {
                "warn"
            },
            "detail": if pre_app_configured {
                format!("Pre-provisioned Entra App ID configured ({})", guard.console_entra_app_id.as_deref().unwrap_or(""))
            } else if probe.entra_directory == "verified" {
                String::from("Signed-in account can create and configure Microsoft Entra ID app registrations.")
            } else if active_is_mi {
                String::from("VM Managed Identity typically lacks Microsoft Graph app permissions. Have an Entra Admin pre-create the Entra App ID below (paste into Step 2) and provide its client secret via FDAI_ENTRA_CLIENT_SECRET_FILE or grant Graph Application.ReadWrite.OwnedBy.")
            } else if probe.entra_directory == "handoff_required" {
                String::from("Tenant restricts regular users from creating Entra apps: copy the pre-provision CLI below for an Entra Cloud Application Administrator and paste the App ID into Step 2.")
            } else {
                String::from("Entra directory policy could not be read; app creation will be attempted during deployment, or an Entra Admin can pre-provision the App ID below and paste it into Step 2.")
            },
            "detail_ko": if pre_app_configured {
                format!("사전 등록된 Entra App ID가 설정되었습니다 ({})", guard.console_entra_app_id.as_deref().unwrap_or(""))
            } else if probe.entra_directory == "verified" {
                String::from("로그인된 계정으로 Microsoft Entra ID 앱 등록 및 구성이 가능합니다.")
            } else if active_is_mi {
                String::from("VM Managed Identity는 기본적으로 Microsoft Graph 앱 등록 권한이 없습니다. 아래 명령으로 Entra 관리자가 앱을 사전 생성(2단계에 App ID 입력)하고 클라이언트 시크릿 파일(FDAI_ENTRA_CLIENT_SECRET_FILE)을 전달하거나, Managed Identity에 Graph Application.ReadWrite.OwnedBy 권한을 부여하세요.")
            } else if probe.entra_directory == "handoff_required" {
                String::from("테넌트 정책상 일반 사용자의 Entra 앱 생성이 제한되어 있습니다. 아래 명령을 Entra 앱 관리자가 실행한 뒤 출력된 App ID를 2단계에 입력하세요.")
            } else {
                String::from("Entra 디렉터리 정책을 조회할 수 없어 배포 단계에서 앱 생성 권한을 확인합니다. 필요 시 아래 명령으로 Entra 관리자가 사전 생성한 App ID를 2단계에 미리 입력할 수 있습니다.")
            },
        });
        if !pre_app_configured && probe.entra_directory != "verified" {
            let active_tenant_id = active_acct
                .and_then(|a| a.get("tenant_id"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let tenant_note = match active_tenant_id {
                Some(tid) => format!(
                    "# Target Entra tenant: {tid} (if tenantId below differs, run: az login --tenant \"{tid}\")\n"
                ),
                None => String::new(),
            };
            let tenant_err_suffix = match active_tenant_id {
                Some(tid) => format!(" in tenant {tid}"),
                None => String::new(),
            };
            let region = guard.region.as_str();
            let cli_text = if active_is_mi {
                let oid_expr = active_principal_oid.unwrap_or("<MANAGED_IDENTITY_OBJECT_ID>");
                format!(
                    "# Pre-provision for VM Managed Identity (run as Entra Application Developer or Cloud Application Administrator):\n\
                     {tenant_note}\
                     az account show --query \"{{user:user.name,tenantId:tenantId}}\" -o table\n\
                     APP_ID=$(az ad app list --display-name \"{planned_entra_name}\" --query \"[0].appId\" -o tsv)\n\
                     if [ -z \"$APP_ID\" ]; then APP_ID=$(az ad app create --display-name \"{planned_entra_name}\" --sign-in-audience AzureADMyOrg --enable-id-token-issuance true --query appId -o tsv); fi\n\
                     if [ -n \"$APP_ID\" ]; then\n\
                       az ad app owner add --id \"$APP_ID\" --owner-object-id \"{oid_expr}\" 2>/dev/null || true\n\
                       az ad sp create --id \"$APP_ID\" -o none 2>/dev/null || true\n\
                       # If the VM Managed Identity lacks Graph write permission, save the printed secret on the VM (chmod 600) as FDAI_ENTRA_CLIENT_SECRET_FILE:\n\
                       az ad app credential reset --id \"$APP_ID\" --display-name \"aca-easy-auth-{region}\" --years 1 --query password -o tsv\n\
                       echo \"Enter this Entra App ID in Step 2: $APP_ID\"\n\
                     else\n\
                       echo \"ERROR: Entra app creation failed. Verify active Entra role (Application Developer / Cloud Application Administrator){tenant_err_suffix}.\" >&2\n\
                     fi"
                )
            } else {
                format!(
                    "# Optional upfront pre-provision (run as Entra Application Developer or Cloud Application Administrator, then paste App ID in Step 2):\n\
                     {tenant_note}\
                     az account show --query \"{{user:user.name,tenantId:tenantId}}\" -o table\n\
                     APP_ID=$(az ad app list --display-name \"{planned_entra_name}\" --query \"[0].appId\" -o tsv)\n\
                     if [ -z \"$APP_ID\" ]; then APP_ID=$(az ad app create --display-name \"{planned_entra_name}\" --sign-in-audience AzureADMyOrg --enable-id-token-issuance true --query appId -o tsv); fi\n\
                     if [ -n \"$APP_ID\" ]; then\n\
                       OWNER_OID=$(az ad user show --id \"{active_user}\" --query id -o tsv 2>/dev/null || true)\n\
                       [ -n \"$OWNER_OID\" ] && az ad app owner add --id \"$APP_ID\" --owner-object-id \"$OWNER_OID\" 2>/dev/null || true\n\
                       az ad sp create --id \"$APP_ID\" -o none 2>/dev/null || true\n\
                       echo \"Enter this Entra App ID in Step 2: $APP_ID\"\n\
                     else\n\
                       echo \"ERROR: Entra app creation failed. Verify active Entra role (Application Developer / Cloud Application Administrator){tenant_err_suffix}.\" >&2\n\
                     fi"
                )
            };
            entra_check["action_commands"] = Value::String(cli_text);
        }
        checks.push(entra_check);
        let (rp_check, rt_rp_check) = build_rp_preflight_checks(probe, sub_placeholder);
        checks.push(rp_check);
        checks.push(rt_rp_check);

        // C9/P7: Zero-mutation read-only Azure Policy inspection summary
        if let Some(pol) = &probe.policy_inspection {
            let has_constraints = pol.has_any_constraint();
            let pol_status = if pol.status != "measured" || has_constraints {
                "warn"
            } else {
                "pass"
            };
            let recommended_network_mode: Option<&str> =
                if (pol.public_network_access_restricted || pol.private_endpoint_mandated)
                    && guard.network_access_mode == "public"
                {
                    Some("private-backends")
                } else {
                    None
                };
            let recommended_region: Option<&str> = if pol.allowed_locations_restricted
                && !pol.allowed_locations.is_empty()
                && !pol
                    .allowed_locations
                    .iter()
                    .any(|loc| loc.eq_ignore_ascii_case(&guard.region))
            {
                pol.allowed_locations.first().map(String::as_str)
            } else {
                None
            };
            let recommended_storage_type: Option<&str> = if pol.https_only_storage_mandated {
                Some("AzureFile")
            } else {
                None
            };
            let recommended_overrides = json!({
                "network_access_mode": recommended_network_mode,
                "region": recommended_region,
                "storage_type": recommended_storage_type,
                "aks_disable_local_accounts": pol.aks_local_accounts_disabled,
                "aks_node_rg_tag_warning": pol.tag_or_naming_restricted && guard.runtime_platform == "aks",
                "required_tags": pol.required_tags,
                "allowed_tag_values": pol.allowed_tag_values,
            });
            let detail_en = if pol.status != "measured" {
                format!(
                    "Read-only policy inspection unavailable ({})",
                    pol.error.as_deref().unwrap_or("not_measured")
                )
            } else if !has_constraints {
                format!(
                    "Scanned {} Azure Policy assignment(s): no blocking public-access/PE/region/storage/auth constraints detected",
                    pol.total_assignments_scanned
                )
            } else {
                format!(
                    "Scanned {} assignment(s) · {} constraint(s): {}",
                    pol.total_assignments_scanned,
                    pol.constraints.len(),
                    pol.recommendations.join(" | ")
                )
            };
            let detail_ko = if pol.status != "measured" {
                format!(
                    "읽기 전용 Azure Policy 점검 불가 ({})",
                    pol.error.as_deref().unwrap_or("not_measured")
                )
            } else if !has_constraints {
                format!(
                    "Azure Policy 할당 {}건 스캔 완료: 차단성 네트워크/PE/리전/스토리지/인증 정책 미감지",
                    pol.total_assignments_scanned
                )
            } else {
                format!(
                    "Policy {}건 스캔 · 제약 {}건 감지: {}",
                    pol.total_assignments_scanned,
                    pol.constraints.len(),
                    pol.recommendations_ko.join(" | ")
                )
            };
            checks.push(json!({
                "id": "azure-readonly-policy-inspection",
                "label": "Azure Policy Constraints (Read-Only Inspection)",
                "label_ko": "Azure Policy 제약 사전 점검 (읽기 전용)",
                "status": pol_status,
                "detail": detail_en,
                "detail_ko": detail_ko,
                "policy_inspection": pol,
                "recommended_overrides": recommended_overrides,
            }));
        }
    }
    let ready_for_plan =
        matrix_ok && rg_ok && vnet_ok && net_mode_ok && naming_ok && hub_url_ok && edition_ok;
    json_resp(
        StatusCode::OK,
        &json!({
            "schema_version": "fdai.bootstrap-preflight.v1",
            "checked_at": format_unix_rfc3339(now_unix_secs()),
            "ready_for_plan": ready_for_plan,
            "permissions_probe": guard.permissions_probe,
            "toolchain": toolchain,
            "toolchain_meta": toolchain_meta,
            "checks": checks,
        }),
    )
}

fn build_toolchain_requirements(
    toolchain: &Value,
    runtime_platform: &str,
    database_placement: &str,
    network_access_mode: &str,
) -> (Vec<Value>, Vec<String>, Vec<String>, Vec<String>) {
    let is_aks = runtime_platform == "aks";
    let is_managed_pg = database_placement == "postgres-flex";
    let is_public_net = network_access_mode == "public";
    let needs_local_psql = is_managed_pg && is_public_net;
    let specs: &[(&str, bool, &str, &str)] = &[
        (
            "az",
            true,
            "Azure CLI (required for all deployments)",
            "Azure CLI (모든 배포에 필수)",
        ),
        (
            "curl",
            true,
            "HTTPS client for Release Hub catalog & probes",
            "Release Hub 카탈로그 및 헬스 프로브에 필수",
        ),
        (
            "jq",
            true,
            "JSON processor for Azure CLI/ARM payloads",
            "Azure CLI/ARM JSON 처리에 필수",
        ),
        (
            "openssl",
            true,
            "Signature verification & secret generation",
            "서명 검증 및 비밀 값 생성에 필수",
        ),
        (
            "kubectl",
            is_aks,
            if is_aks {
                "Required for AKS cluster deployment"
            } else {
                "Optional (only required for AKS runtime)"
            },
            if is_aks {
                "AKS 클러스터 배포에 필수"
            } else {
                "선택 (AKS 런타임 선택 시에만 필요)"
            },
        ),
        (
            "psql",
            needs_local_psql,
            if needs_local_psql {
                "Required for public Managed PostgreSQL Flexible Server migrations"
            } else if is_managed_pg {
                "Optional (Private Managed PostgreSQL runs migrations inside VNet via ACA/AKS Job)"
            } else {
                "Optional (self-hosted PostgreSQL runs migrations inside its container)"
            },
            if needs_local_psql {
                "공용 관리형 PostgreSQL Flexible Server 마이그레이션에 필수"
            } else if is_managed_pg {
                "선택 (Private 관리형 PG는 VNet 내부 ACA/AKS Job에서 마이그레이션 실행)"
            } else {
                "선택 (자체 호스팅 PG는 컨테이너 내부에서 마이그레이션 실행)"
            },
        ),
        (
            "docker",
            false,
            "Optional (only required for --source local builds; Release Hub images use az acr import)",
            "선택 (--source 소스 빌드 시에만 필요 · Release Hub 이미지는 az acr import 사용)",
        ),
    ];
    let mut meta = Vec::with_capacity(specs.len());
    let mut req_present = Vec::new();
    let mut req_missing = Vec::new();
    let mut opt_missing = Vec::new();
    for &(tool, required, reason, reason_ko) in specs {
        let present = toolchain
            .get(tool)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if required {
            if present {
                req_present.push(tool.to_string());
            } else {
                req_missing.push(tool.to_string());
            }
        } else if !present {
            opt_missing.push(tool.to_string());
        }
        let status = if present {
            "pass"
        } else if required {
            "fail"
        } else {
            "optional"
        };
        meta.push(json!({
            "tool": tool,
            "present": present,
            "required": required,
            "status": status,
            "reason": reason,
            "reason_ko": reason_ko,
        }));
    }
    (meta, req_present, req_missing, opt_missing)
}

pub(super) async fn handle_setup_api_logs(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
    fdai_http_runtime::axum::extract::Query(q): fdai_http_runtime::axum::extract::Query<
        std::collections::BTreeMap<String, String>,
    >,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
    }
    let level_filter = q
        .get("level")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "all" | "info" | "warn" | "error"))
        .unwrap_or_else(|| String::from("all"));
    let since_seq = q
        .get("since_seq")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let Ok(guard) = ctx.session.read() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    let entries: Vec<Value> = guard
        .logs
        .iter()
        .filter(|e| e.seq > since_seq && (level_filter == "all" || e.level == level_filter))
        .map(|e| {
            json!({
                "seq": e.seq,
                "timestamp": e.timestamp,
                "level": e.level,
                "stage": e.stage,
                "message": e.message,
            })
        })
        .collect();
    json_resp(
        StatusCode::OK,
        &json!({
            "phase": guard.phase,
            "latest_seq": guard.log_seq,
            "redacted": true,
            "entries": entries,
        }),
    )
}

pub(super) async fn handle_setup_api_abort(
    State(ctx): State<Arc<BootstrapContext>>,
    req: Request,
) -> Response {
    let (headers, body) = match read_setup_json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let expected_csrf = {
        let Ok(g) = ctx.session.read() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "bootstrap_state_unavailable"}),
            );
        };
        g.csrf_token.clone()
    };
    if let Err(resp) = require_csrf(&headers, &expected_csrf, ctx.hub.remote_policy.is_remote_mode()) {
        return resp;
    }
    let conf = body
        .get("confirmation")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if conf != "ABORT" {
        return json_resp(
            StatusCode::UNPROCESSABLE_ENTITY,
            &json!({"error": "abort_confirmation_required", "expected": "ABORT"}),
        );
    }
    if let Ok(mut tg) = ctx.active_task.lock() {
        if let Some(handle) = tg.take() {
            handle.abort();
        }
    }
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    if let Some(ref mut exec) = guard.execution {
        if exec.status == "running" {
            let now = format_unix_rfc3339(now_unix_secs());
            exec.status = String::from("cancelled");
            exec.finished_at = Some(now.clone());
            exec.error_code = Some(String::from("operator_aborted"));
            let failed_st = resolve_failed_stage(
                &exec.install_target,
                exec.current_stage.as_deref(),
                &exec.completed_stages,
                &exec.skipped_stages,
                exec.resume_from_stage.as_deref(),
                &exec.log_tail,
            );
            if let Some(ref st_id) = failed_st {
                if let Some(t) = exec.stage_timings.iter_mut().find(|t| t.id == *st_id) {
                    t.status = String::from("blocked");
                    t.finished_at = Some(now);
                }
            }
            exec.failed_stage = failed_st;
        }
    }
    guard.phase = String::from("interrupted");
    guard.deployment_ready = false;
    guard.error_code = Some(String::from("operator_aborted"));
    guard.message = String::from(
        "Bootstrap execution aborted by operator confirmation. Inspect retained state and review the rollback checklist before resuming.",
    );
    guard.push_log("warn", "abort", "Operator requested explicit bootstrap abort.");
    record_bootstrap_audit(&ctx.hub, "bootstrap_aborted", &guard.edition);
    checkpoint::persist_if_resumable(&guard, ctx.checkpoint_path.as_deref());
    let rollback = build_rollback_plan_json(&guard);
    json_resp(
        StatusCode::OK,
        &json!({
            "aborted": true,
            "status": render_status_payload(&guard, &ctx.hub),
            "rollback_plan": rollback,
        }),
    )
}

pub(super) fn build_rollback_plan_json(guard: &BootstrapSessionState) -> Value {
    let (active_sub_id, _) = guard.active_subscription();
    let (mut effective_rg, _, _) = guard.effective_resource_group_for(
        &guard.runtime_platform,
        &guard.region,
        active_sub_id.as_deref(),
    );
    let sel = BootstrapMatrixSelection {
        runtime_platform: guard.runtime_platform.clone(),
        database_placement: guard.database_placement.clone(),
        deployment_mode: guard.deployment_mode.clone(),
        region: guard.region.clone(),
    };
    let planned = resolve_planned_resources_with_network(
        &sel,
        active_sub_id.as_deref(),
        guard.resource_group.as_deref(),
        guard.vnet_name.as_deref(),
        guard.vnet_cidr.as_deref(),
        &guard.network_access_mode,
        &guard.naming,
    );
    if guard.naming.is_custom_active() {
        if let Some(rg_row) = planned.iter().find(|r| r.key == "resource_group") {
            effective_rg = rg_row.name.clone();
        }
    }
    let ca_console = planned
        .iter()
        .find(|r| r.key == "ca_console")
        .map(|r| r.name.as_str());
    build_rollback_plan_payload_with_target_and_app(
        &guard.runtime_platform,
        &guard.database_placement,
        &guard.region,
        &guard.edition,
        Some(&effective_rg),
        ca_console,
    )
}

pub(super) async fn handle_setup_api_naming_preview(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
    body: fdai_http_runtime::axum::body::Bytes,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
    }
    let payload: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => return json_resp(StatusCode::BAD_REQUEST, &json!({"error": "invalid_json"})),
    };
    let Ok(guard) = ctx.session.read() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    let runtime = payload
        .get("runtime_platform")
        .and_then(Value::as_str)
        .unwrap_or(&guard.runtime_platform);
    let db = payload
        .get("database_placement")
        .and_then(Value::as_str)
        .unwrap_or(&guard.database_placement);
    let region = payload
        .get("region")
        .and_then(Value::as_str)
        .unwrap_or(&guard.region);
    let sel = match validate_bootstrap_matrix(runtime, db, &guard.deployment_mode, region) {
        Ok(s) => s,
        Err(code) => return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
    };
    let naming = match payload.get("naming") {
        Some(v) if !v.is_null() => match parse_and_validate_naming_convention(v) {
            Ok(n) => n,
            Err(code) => return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
        },
        _ => guard.naming.clone(),
    };
    let explicit_rg = payload
        .get("resource_group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let explicit_vnet = payload
        .get("vnet_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let explicit_cidr = payload
        .get("vnet_cidr")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let network_mode = match payload.get("network_access_mode") {
        Some(v) if !v.is_null() => match v.as_str().ok_or("invalid_network_access_mode").and_then(validate_network_access_mode) {
            Ok(m) => m,
            Err(code) => return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
        },
        _ => guard.network_access_mode.clone(),
    };
    let (active_sub_id, _) = guard.active_subscription();
    let install_target = payload
        .get("install_target")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&guard.install_target);
    let private_dns_mode = payload
        .get("private_dns_mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&guard.private_dns_mode);
    let private_dns_rg = payload
        .get("private_dns_resource_group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(guard.private_dns_resource_group.as_deref());
    let console_allowed_cidrs = payload
        .get("console_allowed_cidrs")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(guard.console_allowed_cidrs.as_deref());
    let hub_app_name = payload
        .get("hub_app_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| guard.effective_hub_app_name(&sel.region, active_sub_id.as_deref()));
    let planned = resolve_planned_resources_with_network(
        &sel,
        active_sub_id.as_deref(),
        explicit_rg,
        explicit_vnet,
        explicit_cidr,
        &network_mode,
        &naming,
    );
    let effective_rg = planned
        .iter()
        .find(|r| r.key == "resource_group")
        .map(|r| r.name.clone())
        .unwrap_or_else(|| {
            guard
                .effective_resource_group_for(&sel.runtime_platform, &sel.region, active_sub_id.as_deref())
                .0
        });
    let effective_release_hub = resolve_effective_release_hub_url(&guard, &ctx.hub);
    let network_whitelist = crate::hub_bootstrap_whitelist::build_network_whitelist_manifest(
        &crate::hub_bootstrap_whitelist::NetworkWhitelistInput {
            install_target,
            runtime_platform: &sel.runtime_platform,
            database_placement: &sel.database_placement,
            region: &sel.region,
            resource_group: &effective_rg,
            network_access_mode: &network_mode,
            private_dns_mode,
            private_dns_rg,
            vnet_name: explicit_vnet,
            vnet_cidr: explicit_cidr,
            console_allowed_cidrs,
            release_hub_url: &effective_release_hub,
            hub_app_name: Some(&hub_app_name),
            planned_resources: &planned,
            actuals: None,
        },
    );
    let invalid_count = planned.iter().filter(|r| !r.valid).count();
    json_resp(
        StatusCode::OK,
        &json!({
            "valid": invalid_count == 0,
            "invalid_count": invalid_count,
            "network_access_mode": network_mode,
            "planned_resources": planned_resources_to_json(&planned),
            "fixed_resources": fixed_azure_resources_with_network(&sel, &network_mode),
            "network_whitelist": network_whitelist,
        }),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_session_network_whitelist(
    s: &BootstrapSessionState,
    st: &LifecycleHubState,
    sel: &BootstrapMatrixSelection,
    effective_rg: &str,
    effective_vnet_name: Option<&str>,
    effective_hub_app_name: &str,
    planned_resources: &[PlannedResourceName],
    include_actuals: bool,
) -> Value {
    let release_hub_url = resolve_effective_release_hub_url(s, st);
    let actuals = if include_actuals {
        s.execution
            .as_ref()
            .filter(|e| !e.dry_run && e.status == "succeeded")
            .and_then(|e| crate::hub_bootstrap_whitelist::extract_network_actuals(&e.log_tail))
    } else {
        None
    };
    crate::hub_bootstrap_whitelist::build_network_whitelist_manifest(
        &crate::hub_bootstrap_whitelist::NetworkWhitelistInput {
            install_target: &s.install_target,
            runtime_platform: &sel.runtime_platform,
            database_placement: &sel.database_placement,
            region: &sel.region,
            resource_group: effective_rg,
            network_access_mode: &s.network_access_mode,
            private_dns_mode: &s.private_dns_mode,
            private_dns_rg: s.private_dns_resource_group.as_deref(),
            vnet_name: effective_vnet_name,
            vnet_cidr: s.vnet_cidr.as_deref(),
            console_allowed_cidrs: s.console_allowed_cidrs.as_deref(),
            release_hub_url: &release_hub_url,
            hub_app_name: Some(effective_hub_app_name),
            planned_resources,
            actuals: actuals.as_ref(),
        },
    )
}

pub(super) async fn handle_setup_api_rollback_plan(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
    }
    let Ok(guard) = ctx.session.read() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    json_resp(StatusCode::OK, &build_rollback_plan_json(&guard))
}

/// Merge accepted local catalog releases with live Release Hub published releases,
/// deduplicated by `release_id` and sorted newest SemVer first.
pub(super) fn collect_sorted_available_releases(
    s: &BootstrapSessionState,
    st: &LifecycleHubState,
) -> Vec<Value> {
    let mut by_id: std::collections::BTreeMap<String, Value> = std::collections::BTreeMap::new();
    if let Ok(guard) = st.data.read() {
        if let Some(c) = guard.accepted_catalog.as_ref() {
            for r in c.releases.iter().filter(|r| !r.recalled) {
                let mut channels: Vec<String> = r
                    .channels
                    .iter()
                    .filter(|ch| st.dev_channel_enabled || !ch.eq_ignore_ascii_case("DEV"))
                    .cloned()
                    .collect();
                crate::hub_catalog::sort_channels_in_place(&mut channels);
                if !st.dev_channel_enabled && !r.channels.is_empty() && channels.is_empty() {
                    continue;
                }
                by_id.insert(
                    r.release_id.clone(),
                    json!({
                        "release_id": r.release_id,
                        "channels": channels,
                        "platform_tag": r.platform_tag,
                        "digest": r.digest,
                        "image_count": r.images.len(),
                        "source": "accepted",
                    }),
                );
            }
        }
    }
    for live in &s.live_catalog_releases {
        let Some(rid) = live.get("release_id").and_then(Value::as_str) else {
            continue;
        };
        if let Some(existing) = by_id.get_mut(rid) {
            // Union channels so newly promoted channels on Release Hub appear immediately.
            let mut chs: Vec<String> = existing
                .get("channels")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                .unwrap_or_default();
            if let Some(live_chs) = live.get("channels").and_then(Value::as_array) {
                for c in live_chs.iter().filter_map(Value::as_str) {
                    if !chs.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                        chs.push(c.to_string());
                    }
                }
            }
            crate::hub_catalog::sort_channels_in_place(&mut chs);
            if let Some(obj) = existing.as_object_mut() {
                obj.insert(String::from("channels"), json!(chs));
            }
        } else {
            by_id.insert(rid.to_string(), live.clone());
        }
    }
    let mut out: Vec<Value> = by_id.into_values().collect();
    out.sort_by(|a, b| {
        let a_id = a.get("release_id").and_then(Value::as_str).unwrap_or("");
        let b_id = b.get("release_id").and_then(Value::as_str).unwrap_or("");
        crate::hub_state::compare_semver(b_id, a_id)
    });
    out
}

pub(super) async fn handle_setup_api_releases(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
    }
    let (endpoint, needs_refresh) = {
        let Ok(guard) = ctx.session.read() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "bootstrap_state_unavailable"}),
            );
        };
        let ep = resolve_effective_release_hub_url(&guard, &ctx.hub);
        let stale = guard.live_catalog_releases.is_empty()
            || now_unix_secs().saturating_sub(guard.live_catalog_fetched_at_unix) > 60;
        (ep, stale)
    };
    let mut live_reachable = false;
    if needs_refresh {
        let preview = crate::hub_catalog::fetch_release_hub_catalog_preview(
            &endpoint,
            &[],
            ctx.hub.dev_channel_enabled,
        )
        .await;
        if preview.get("reachable").and_then(Value::as_bool) == Some(true) {
            live_reachable = true;
            let parsed_live: Vec<Value> = preview
                .get("releases")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter(|r| r.get("state").and_then(Value::as_str) != Some("recalled"))
                        .filter_map(|r| {
                            let id = r.get("id").and_then(Value::as_str)?.trim();
                            if id.is_empty() {
                                return None;
                            }
                            let mut channels: Vec<String> = r
                                .get("channels")
                                .and_then(Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(Value::as_str)
                                        .filter(|ch| {
                                            ctx.hub.dev_channel_enabled
                                                || !ch.eq_ignore_ascii_case("DEV")
                                        })
                                        .map(String::from)
                                        .collect()
                                })
                                .unwrap_or_default();
                            crate::hub_catalog::sort_channels_in_place(&mut channels);
                            if !ctx.hub.dev_channel_enabled && channels.is_empty() {
                                return None;
                            }
                            Some(json!({
                                "release_id": id,
                                "channels": channels,
                                "platform_tag": preview
                                    .get("release_details")
                                    .and_then(|d| d.get(id))
                                    .and_then(|d| d.get("stencil_id"))
                                    .and_then(Value::as_str)
                                    .unwrap_or(""),
                                "digest": r.get("digest").and_then(Value::as_str).unwrap_or(""),
                                "image_count": 3,
                                "source": "release_hub",
                            }))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if let Ok(mut guard) = ctx.session.write() {
                guard.live_catalog_releases = parsed_live;
                guard.live_catalog_fetched_at_unix = now_unix_secs();
            }
        }
    } else {
        live_reachable = true;
    }
    let Ok(guard) = ctx.session.read() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    let available = collect_sorted_available_releases(&guard, &ctx.hub);
    let latest_release_id = available
        .first()
        .and_then(|r| r.get("release_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    json_resp(
        StatusCode::OK,
        &json!({
            "endpoint": endpoint,
            "live_reachable": live_reachable,
            "latest_release_id": latest_release_id,
            "available_releases": available,
        }),
    )
}

pub(super) fn render_status_payload_impl(s: &BootstrapSessionState, st: &LifecycleHubState) -> Value {
    let active_entra = st.entra_session.read().ok().and_then(|g| g.clone());
    let (active_sub_id, _active_sub_name) = s.active_subscription();
    let (effective_rg, rg_mode, default_rg) = s.effective_resource_group_for(
        &s.runtime_platform,
        &s.region,
        active_sub_id.as_deref(),
    );
    let sel_for_plan = BootstrapMatrixSelection {
        runtime_platform: s.runtime_platform.clone(),
        database_placement: s.database_placement.clone(),
        deployment_mode: s.deployment_mode.clone(),
        region: s.region.clone(),
    };
    let planned_resources = resolve_planned_resources_with_network(
        &sel_for_plan,
        active_sub_id.as_deref(),
        s.resource_group.as_deref(),
        s.vnet_name.as_deref(),
        s.vnet_cidr.as_deref(),
        &s.network_access_mode,
        &s.naming,
    );
    let effective_rg = if s.naming.is_custom_active() {
        planned_resources
            .iter()
            .find(|r| r.key == "resource_group")
            .map(|r| r.name.clone())
            .unwrap_or(effective_rg)
    } else {
        effective_rg
    };
    let rg_mode = if rg_mode == "custom" || (s.naming.is_custom_active() && effective_rg != default_rg) {
        "custom"
    } else {
        "auto"
    };
    let default_vnet_name = planned_resources
        .iter()
        .find(|r| r.key == "vnet")
        .map(|r| r.name.clone())
        .unwrap_or_else(|| {
            let rt_slug = if s.runtime_platform == "container-apps" { "aca" } else { "aks" };
            format!("vnet-fdai-{rt_slug}-{}", crate::hub_bootstrap_naming::region_short_token(&s.region))
        });
    let effective_vnet_name = s
        .vnet_name
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| default_vnet_name.clone());
    let vnet_name_mode = if s.vnet_name.as_deref().is_some_and(|v| !v.trim().is_empty())
        || s.naming.is_custom_active()
    {
        "custom"
    } else {
        "auto"
    };
    let mut telemetry = build_bootstrap_telemetry_with_permissions(
        active_entra.as_ref().map(|e| e.principal.as_str()),
        active_entra.as_ref().map(|e| e.auth_method.as_str()),
        &s.accounts,
        &s.runtime_platform,
        &s.region,
        s.permissions_probe.as_ref(),
    );
    if let Some(tel_obj) = telemetry.as_object_mut() {
        tel_obj.insert(
            String::from("deploy_stages"),
            deploy_stages_json(&s.install_target),
        );
        let resume_checkpoint = if let (Some(plan), Some(exec)) = (
            s.retained_plan.as_ref(),
            s.execution.as_ref().filter(|e| {
                matches!(s.phase.as_str(), "failed" | "blocked" | "interrupted")
                    || (s.phase == "unverified" && !e.dry_run)
            }),
        ) {
            let target_stages = deploy_stages_for_target(&plan.install_target);
            let resume_stage = exec.failed_stage.clone().or_else(|| {
                resolve_failed_stage(
                    &plan.install_target,
                    exec.current_stage.as_deref(),
                    &exec.completed_stages,
                    &exec.skipped_stages,
                    exec.resume_from_stage.as_deref(),
                    &exec.log_tail,
                )
            });
            let stage_meta = resume_stage
                .as_deref()
                .and_then(|st| find_deploy_stage(&plan.install_target, st));
            let mut combined_done = exec.completed_stages.clone();
            for sk in &exec.skipped_stages {
                if !combined_done.iter().any(|c| c == sk) {
                    combined_done.push(sk.clone());
                }
            }
            for rp in &exec.repaired_stages {
                if !combined_done.iter().any(|c| c == rp) {
                    combined_done.push(rp.clone());
                }
            }
            let completed_before = match resume_stage.as_deref() {
                Some(st) => stages_before(&plan.install_target, st, &combined_done),
                None => combined_done,
            };
            let current_build = crate::hub_build_info();
            let current_sha = current_build.git_sha.unwrap_or("");
            let restored = s.restored_checkpoint.as_ref();
            let persisted_across_restart =
                restored.is_some_and(|m| m.persisted_across_restart);
            let saved_hub_build_sha = restored.and_then(|m| m.saved_hub_build_sha.clone());
            let hub_upgraded = saved_hub_build_sha
                .as_deref()
                .is_some_and(|prev| !prev.is_empty() && prev != current_sha);
            json!({
                "can_resume_in_place": true,
                "install_target": plan.install_target,
                "resume_from_stage": resume_stage,
                "resume_from_stage_title": stage_meta.map(|m| m.title),
                "resume_from_stage_title_ko": stage_meta.map(|m| m.title_ko),
                "completed_stages": completed_before,
                "completed_count": completed_before.len(),
                "total_stages": target_stages.len(),
                "failed_stage": exec.failed_stage,
                "live_apply": !exec.dry_run,
                "persisted_across_restart": persisted_across_restart,
                "saved_at": restored.and_then(|m| m.saved_at.clone()),
                "saved_hub_build_sha": saved_hub_build_sha,
                "current_hub_build_sha": current_build.git_sha,
                "hub_upgraded_since_checkpoint": hub_upgraded,
                "resource_group": plan.resource_group,
                "subscription_id": plan.subscription_id,
            })
        } else {
            Value::Null
        };
        tel_obj.insert(String::from("resume_checkpoint"), resume_checkpoint);
    }
    let effective_release_hub_url = resolve_effective_release_hub_url(s, st);
    let available_releases = collect_sorted_available_releases(s, st);
    let effective_hub_app_name = s.effective_hub_app_name(&s.region, active_sub_id.as_deref());
    let hub_entra_handoff = if s.install_target == "lifecycle-hub" {
        Some(build_hub_entra_handoff_payload(s.console_url.as_deref(), &effective_rg, &effective_hub_app_name, s.hub_entra_tenant_id.as_deref(), s.hub_entra_client_id.as_deref(), s.hub_entra_operator_scope.as_deref(), s.hub_entra_operator_ids.as_deref(), s.hub_entra_bound))
    } else { None };
    let guided_profile = json!({
        "install_target": s.install_target,
        "hub_app_name": effective_hub_app_name,
        "hub_image": s.hub_image,
        "hub_entra": {
            "tenant_id": s.hub_entra_tenant_id,
            "client_id": s.hub_entra_client_id,
            "operator_scope": s.hub_entra_operator_scope,
            "operator_ids": s.hub_entra_operator_ids,
            "bound": s.hub_entra_bound
        },
        "region": s.region,
        "resource_group": effective_rg,
        "resource_tags": s.resource_tags,
        "resource_tags_text": crate::hub_bootstrap_tags::format_resource_tags_input(&s.resource_tags),
        "default_resource_group": default_rg,
        "resource_group_mode": rg_mode,
        "vnet_name": s.vnet_name,
        "default_vnet_name": default_vnet_name,
        "effective_vnet_name": effective_vnet_name,
        "vnet_name_mode": vnet_name_mode,
        "vnet_cidr": s.vnet_cidr,
        "network_access_mode": s.network_access_mode,
        "private_dns_mode": s.private_dns_mode,
        "private_dns_resource_group": s.private_dns_resource_group,
        "console_allowed_cidrs": s.console_allowed_cidrs,
        "console_entra_app_id": s.console_entra_app_id,
        "console_owner_id": s.console_owner_id,
        "naming": s.naming,
        "planned_resources": planned_resources_to_json(&planned_resources),
        "fixed_resources": fixed_azure_resources_with_network(&sel_for_plan, &s.network_access_mode),
        "network_whitelist": build_session_network_whitelist(s, st, &sel_for_plan, &effective_rg, Some(&effective_vnet_name), &effective_hub_app_name, &planned_resources, true),
        "runtime_platform": s.runtime_platform,
        "database_placement": s.database_placement,
        "deployment_mode": s.deployment_mode,
        "monthly_cost_ceiling": s.monthly_cost_ceiling,
        "artifact_source": "hub",
        "release_hub_url": effective_release_hub_url,
        "release_version": s.release_version,
        "release_channel": s.release_channel,
        "edition": s.edition,
        "default_lang": s.default_lang,
        "edition_watermark_free": s.edition == "lite-observe-alert"
            || s.stencil_profile_summary
                .as_ref()
                .and_then(|v| v.get("watermark_free"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
        "stencil_profile_loaded": s.stencil_profile_json.is_some(),
        "stencil_profile_summary": s.stencil_profile_summary,
        "approval_mode": "continuous",
        "trust_configured": true,
        "same_region_colocation": true
    });
    let supported_matrix = json!({
        "install_targets": ["console", "lifecycle-hub"],
        "runtimes": ["container-apps", "aks"],
        "databases": {
            "container-apps": ["postgres-aca", "postgres-flex"],
            "aks": ["postgres-flex", "postgres-aks"]
        },
        "deployment_modes": ["production", "test"],
        "regions": fdai_contracts::azure_naming::reviewed_azure_region_short_names().into_keys().collect::<Vec<_>>(),
        "editions": [
            "lite-observe-alert",
            "standard-sre",
            "full-enterprise",
            "role-sre-agent",
            "role-change-management",
            "role-security-watch",
            "role-finops-cost"
        ]
    });
    let console_owner_handoff = if s.install_target == "console" && s.phase == "ready" && s.deployment_ready {
        s.execution
            .as_ref()
            .filter(|e| !e.dry_run && e.status == "succeeded")
            .and_then(|e| crate::hub_bootstrap_whitelist::extract_network_actuals(&e.log_tail))
            .and_then(|a| a.owner_role_handoff)
    } else {
        None
    };
    let build = crate::hub_build_info();
    json!({
        "phase": s.phase,
        "csrf_token": s.csrf_token,
        "request_id": s.request_id,
        "action": s.action,
        "error_code": s.error_code,
        "console_url": s.console_url,
        "message": s.message,
        "deployment_ready": s.deployment_ready,
        "accounts": s.accounts,
        "entra_session": active_entra,
        "telemetry": telemetry,
        "hub_key_id": st.hub_key_id,
        "hub_version": build.version,
        "hub_git_sha": build.git_sha,
        "hub_built_at": build.built_at,
        "hub_build_label": build.build_label,
        "hub_revision": build.revision,
        "dev_channel_enabled": st.dev_channel_enabled,
        "allowed_channels": st.allowed_channels(),
        "available_releases": available_releases,
        "guided_profile": guided_profile,
        "log_count": s.logs.len(),
        "log_summary": {
            "count": s.logs.len(),
            "has_errors": s.logs.iter().any(|e| e.level == "error")
                || matches!(s.phase.as_str(), "failed" | "blocked")
                || s.error_code.is_some(),
            "has_warnings": s.logs.iter().any(|e| e.level == "warn")
                || matches!(s.phase.as_str(), "interrupted" | "unverified"),
            "has_exec_output": s.execution.as_ref().is_some_and(|e| !e.log_tail.trim().is_empty()),
        },
        "supported_matrix": supported_matrix,
        "review": s.review,
        "last_decision": s.last_decision,
        "last_failure_diagnosis": s.last_failure_diagnosis,
        "handoff_verification": s.handoff_verification,
        "hub_entra_handoff": hub_entra_handoff,
        "console_owner_handoff": console_owner_handoff,
        "execution": s.execution
    })
}

pub(super) async fn handle_verify_handoff_action(
    ctx: &Arc<BootstrapContext>,
    payload: &Map<String, Value>,
) -> Response {
    let supplied_entra_app_id = match payload
        .get("console_entra_app_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match validate_optional_uuid(raw, "invalid_console_entra_app_id") {
            Ok(valid) if !valid.is_empty() => Some(valid),
            Ok(_) => None,
            Err(code) => {
                return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code}));
            }
        },
        None => None,
    };
    let verify_input = {
        let Ok(mut guard) = ctx.session.write() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        if let Some(ref app_id) = supplied_entra_app_id {
            guard.console_entra_app_id = Some(app_id.clone());
            if let Some(ref mut plan) = guard.retained_plan {
                plan.console_entra_app_id = Some(app_id.clone());
            }
            checkpoint::persist_if_resumable(&guard, ctx.checkpoint_path.as_deref());
        }
        let diag = guard.last_failure_diagnosis.as_ref();
        let category = diag
            .and_then(|d| d.get("category"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let commands = diag
            .and_then(|d| d.get("handoff_commands"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let (active_sub_id, _) = guard.active_subscription();
        let configured_entra_app_id = guard.console_entra_app_id.clone();
        let active_is_mi = guard.accounts.first().is_some_and(is_managed_identity_account);
        (category, commands, active_sub_id, configured_entra_app_id, active_is_mi)
    };
    let (Some(category), Some(commands), active_sub_id, configured_entra_app_id, active_is_mi) = verify_input else {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "no_active_handoff_to_verify"}));
    };
    let result = verify_privileged_handoff_with_context(
        &category,
        &commands,
        active_sub_id.as_deref(),
        configured_entra_app_id.as_deref(),
        active_is_mi,
    )
    .await;
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    guard.action = Some(String::from("verify_handoff"));
    guard.message = result.summary.clone();
    guard.push_log(
        if result.verified { "info" } else { "warn" },
        "verify_handoff",
        &result.summary,
    );
    guard.handoff_verification = Some(result);
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

pub(super) async fn handle_managed_identity_login_action(
    ctx: &Arc<BootstrapContext>,
    mi_id: Option<String>,
    req_tenant: Option<String>,
) -> Response {
    let mi_res = run_az_login_managed_identity(mi_id.as_deref()).await;
    let refreshed = if mi_res.is_ok() {
        probe_active_azure_accounts_with_preference(None, req_tenant.as_deref()).await
    } else {
        Vec::new()
    };
    if let Some(first) = refreshed.first() {
        sync_hub_entra_from_account(&ctx.hub, first);
    }
    let (target_rg, rt, db, net) = ctx
        .session
        .read()
        .ok()
        .map(|s| {
            let sub_opt = refreshed
                .first()
                .and_then(|a| a.get("id"))
                .and_then(Value::as_str);
            let sel = BootstrapMatrixSelection {
                runtime_platform: s.runtime_platform.clone(),
                database_placement: s.database_placement.clone(),
                deployment_mode: s.deployment_mode.clone(),
                region: s.region.clone(),
            };
            let planned = resolve_planned_resources_with_network(
                &sel,
                sub_opt,
                s.resource_group.as_deref(),
                s.vnet_name.as_deref(),
                s.vnet_cidr.as_deref(),
                &s.network_access_mode,
                &s.naming,
            );
            let rg = planned
                .iter()
                .find(|r| r.key == "resource_group")
                .map(|r| r.name.clone())
                .or_else(|| s.resource_group.clone());
            (
                rg,
                s.runtime_platform.clone(),
                s.database_placement.clone(),
                s.network_access_mode.clone(),
            )
        })
        .unwrap_or_else(|| {
            (
                None,
                String::from("container-apps"),
                String::from("postgres-flex"),
                String::from("private-backends"),
            )
        });
    let perm_probe = if let Some(first) = refreshed.first() {
        let sub_id = first.get("id").and_then(Value::as_str).unwrap_or("");
        let user_key = account_identity_key(first);
        probe_azure_bootstrap_permissions_for_target(
            sub_id,
            user_key.as_deref(),
            target_rg.as_deref(),
            &rt,
            &db,
            &net,
        )
        .await
    } else {
        None
    };
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    guard.action = Some(String::from("login"));
    guard.phase = String::from("idle");
    match mi_res {
        Ok(_) if !refreshed.is_empty() => {
            guard.accounts = refreshed;
            guard.synced_from_entra = false;
            guard.permissions_probe = perm_probe;
            guard.error_code = None;
            guard.message = String::from(
                "Signed in with VM Managed Identity. Review the active subscription and choose AKS or ACA.",
            );
            guard.push_log(
                "info",
                "login",
                "Azure CLI Managed Identity sign-in succeeded and subscription refreshed.",
            );
        }
        Ok(_) => {
            guard.accounts = Vec::new();
            guard.permissions_probe = None;
            guard.error_code = Some(String::from("azure_login_no_subscriptions"));
            guard.message = String::from(
                "Managed Identity sign-in succeeded, but no enabled Azure subscription is assigned to this identity. Grant at least Contributor on the target RG or subscription.",
            );
            guard.push_log(
                "warn",
                "login",
                "Azure Managed Identity sign-in returned 0 subscriptions.",
            );
        }
        Err(err) => {
            let hint = if mi_id.is_none() && err.to_ascii_lowercase().contains("multiple") {
                " Multiple Managed Identities are attached to this VM — enter the User-Assigned Managed Identity Client ID or Resource ID under Sign-in options."
            } else {
                ""
            };
            let err_msg = format!("Azure Managed Identity sign-in failed ({err}).{hint}");
            guard.error_code = Some(String::from("azure_login_failed"));
            guard.message = err_msg.clone();
            guard.push_log("error", "login", &err_msg);
        }
    }
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

pub(super) async fn handle_register_providers_action(ctx: &Arc<BootstrapContext>) -> Response {
    let reg_input = {
        let Ok(guard) = ctx.session.read() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        let (sub_id, _) = guard.active_subscription();
        let missing = guard
            .permissions_probe
            .as_ref()
            .map(|p| {
                let mut combined = p.missing_providers.clone();
                for rt_ns in &p.runtime_discovery_missing_providers {
                    if !combined.iter().any(|x| x.eq_ignore_ascii_case(rt_ns)) {
                        combined.push(rt_ns.clone());
                    }
                }
                combined
            })
            .unwrap_or_default();
        let user = guard.accounts.first().and_then(account_identity_key);
        let sel = BootstrapMatrixSelection {
            runtime_platform: guard.runtime_platform.clone(),
            database_placement: guard.database_placement.clone(),
            deployment_mode: guard.deployment_mode.clone(),
            region: guard.region.clone(),
        };
        let planned = resolve_planned_resources_with_network(
            &sel,
            sub_id.as_deref(),
            guard.resource_group.as_deref(),
            guard.vnet_name.as_deref(),
            guard.vnet_cidr.as_deref(),
            &guard.network_access_mode,
            &guard.naming,
        );
        let target_rg = planned
            .iter()
            .find(|r| r.key == "resource_group")
            .map(|r| r.name.clone())
            .or_else(|| guard.resource_group.clone());
        (
            sub_id,
            missing,
            user,
            target_rg,
            guard.runtime_platform.clone(),
            guard.database_placement.clone(),
            guard.network_access_mode.clone(),
        )
    };
    let (Some(sub_id), missing, user, target_rg, rt, db, net) = reg_input else {
        return json_resp(StatusCode::CONFLICT, &json!({"error": "no_active_subscription"}));
    };
    if missing.is_empty() {
        let Ok(guard) = ctx.session.read() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        return json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub));
    }
    let (succeeded, failed, first_err) =
        crate::hub_bootstrap_permissions::register_missing_resource_providers(&sub_id, &missing)
            .await;
    let refreshed_probe =
        crate::hub_bootstrap_permissions::probe_azure_bootstrap_permissions_for_target(
            &sub_id,
            user.as_deref(),
            target_rg.as_deref(),
            &rt,
            &db,
            &net,
        )
        .await;
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    if let Some(p) = refreshed_probe {
        guard.permissions_probe = Some(p);
    }
    guard.action = Some(String::from("register_providers"));
    if failed.is_empty() {
        let msg = format!(
            "Initiated Azure Resource Provider registration for {} provider(s): {}. Re-check Preflight in ~30s once registration completes.",
            succeeded.len(),
            succeeded.join(", ")
        );
        guard.message = msg.clone();
        guard.push_log("info", "providers", &msg);
    } else {
        let err_suffix = first_err
            .as_deref()
            .map(|e| format!(" ({e})"))
            .unwrap_or_default();
        let msg = format!(
            "Could not register {} Resource Provider(s) ({}){err_suffix}. Have an Azure Subscription Contributor/Owner run the `az provider register` commands in Preflight.",
            failed.len(),
            failed.join(", ")
        );
        guard.message = msg.clone();
        guard.push_log("warn", "providers", &msg);
    }
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

fn build_rp_preflight_checks(
    probe: &AzurePermissionsProbe,
    sub_placeholder: &str,
) -> (Value, Value) {
    let rp_unknown = probe.policy_and_providers == "unknown";
    let mut rp_check = json!({
        "id": "azure-resource-providers",
        "label": "Required Azure Resource Providers",
        "label_ko": "필수 Azure 리소스 공급자(RP) 등록 상태",
        "status": if probe.policy_and_providers == "verified" { "pass" } else { "warn" },
        "detail": if rp_unknown {
            String::from("Could not query Azure Resource Provider status (CLI timeout or transient error). Refresh preflight or verify during deployment.")
        } else if probe.missing_providers.is_empty() {
            format!("{}/{} core Azure Resource Providers registered", probe.registered_providers, probe.total_providers)
        } else {
            format!(
                "{}/{} registered · missing: {}",
                probe.registered_providers,
                probe.total_providers,
                probe.missing_providers.join(", ")
            )
        },
        "detail_ko": if rp_unknown {
            String::from("Azure 리소스 공급자(RP) 등록 상태를 실시간으로 조회하지 못했습니다(시간 초과 또는 일시적 오류). 새로고침하거나 배포 단계에서 다시 확인합니다.")
        } else if probe.missing_providers.is_empty() {
            format!("필수 Azure 리소스 공급자 {}/{}개 등록 완료", probe.registered_providers, probe.total_providers)
        } else {
            format!(
                "{}/{}개 등록됨 · 미등록: {}",
                probe.registered_providers,
                probe.total_providers,
                probe.missing_providers.join(", ")
            )
        },
    });
    if !rp_unknown && !probe.missing_providers.is_empty() {
        let mut lines = vec![
            String::from("# Run as Azure Subscription Contributor or Owner (subscription scope):"),
            format!("az account set --subscription \"{sub_placeholder}\""),
        ];
        for ns in &probe.missing_providers {
            lines.push(format!(
                "az provider register --namespace \"{ns}\" --subscription \"{sub_placeholder}\" --wait"
            ));
        }
        rp_check["action_commands"] = Value::String(lines.join("\n"));
        rp_check["can_auto_fix"] = Value::Bool(probe.can_register_providers);
    }

    // C6: Runtime discovery Resource Providers check (non-blocking for deployment, proactive handoff for FDAI observation)
    let mut rt_rp_check = json!({
        "id": "azure-runtime-discovery-providers",
        "label": "Runtime Discovery Resource Providers (7 domains)",
        "label_ko": "런타임 리소스 탐지용 Azure RP 등록 상태 (7개)",
        "status": if !rp_unknown && probe.runtime_discovery_missing_providers.is_empty() { "pass" } else { "warn" },
        "detail": if rp_unknown {
            String::from("Could not query runtime discovery Resource Provider status (CLI timeout or transient error).")
        } else if probe.runtime_discovery_missing_providers.is_empty() {
            format!(
                "{}/{} runtime discovery Resource Providers registered",
                probe.runtime_discovery_registered_providers,
                probe.runtime_discovery_total_providers
            )
        } else {
            format!(
                "{}/{} registered · missing for full observation: {}",
                probe.runtime_discovery_registered_providers,
                probe.runtime_discovery_total_providers,
                probe.runtime_discovery_missing_providers.join(", ")
            )
        },
        "detail_ko": if rp_unknown {
            String::from("런타임 탐지용 Azure RP 등록 상태를 실시간으로 조회하지 못했습니다(시간 초과 또는 일시적 오류).")
        } else if probe.runtime_discovery_missing_providers.is_empty() {
            format!(
                "런타임 탐지용 Azure RP {}/{}개 등록 완료",
                probe.runtime_discovery_registered_providers,
                probe.runtime_discovery_total_providers
            )
        } else {
            format!(
                "{}/{}개 등록됨 · 전체 탐지용 미등록 RP: {}",
                probe.runtime_discovery_registered_providers,
                probe.runtime_discovery_total_providers,
                probe.runtime_discovery_missing_providers.join(", ")
            )
        },
    });
    if !rp_unknown && !probe.runtime_discovery_missing_providers.is_empty() {
        let mut lines = vec![
            String::from("# Run as Azure Subscription Contributor or Owner (enables full ARG/Policy/Defender/Cost/Monitor discovery):"),
            format!("az account set --subscription \"{sub_placeholder}\""),
        ];
        for ns in &probe.runtime_discovery_missing_providers {
            lines.push(format!(
                "az provider register --namespace \"{ns}\" --subscription \"{sub_placeholder}\""
            ));
        }
        rt_rp_check["action_commands"] = Value::String(lines.join("\n"));
        rt_rp_check["can_auto_fix"] = Value::Bool(probe.can_register_providers);
    }

    (rp_check, rt_rp_check)
}

#[cfg(test)]
#[path = "hub_bootstrap_diagnostics_tests.rs"]
mod account_sync_tests;
