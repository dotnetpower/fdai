// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
    // The hub check of the wizard needs a new answer about the network only.
    let force_network = q.get("refresh").is_some_and(|v| v == "network");
    let probe_target = {
        let Ok(mut guard) = ctx.session.write() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        sync_accounts_with_hub_entra(&mut guard, &ctx.hub);
        let user = guard.accounts.first().and_then(account_identity_key);
        let target = accounts::probe_target_for(&guard, None);
        let matrix_key = target.matrix_key();
        let needs_probe = target.subscription_id.as_deref().is_some_and(|sid| {
            guard.permissions_probe.as_ref().is_none_or(|p| {
                let user_changed = match (p.account_user.as_deref(), user.as_deref()) {
                    (Some(a), Some(b)) => !a.eq_ignore_ascii_case(b),
                    (None, None) => false,
                    _ => true,
                };
                let matrix_changed = p.probed_matrix_key.as_deref() != Some(matrix_key.as_str());
                let rg_changed = p.permission_scope.as_deref() != Some("subscription")
                    && p.probed_resource_group.as_deref() != Some(target.resource_group.as_str());
                let rp_probe_unknown = p.policy_and_providers == "unknown";
                force_refresh
                    || !p.subscription_id.eq_ignore_ascii_case(sid)
                    || user_changed
                    || matrix_changed
                    || rg_changed
                    || rp_probe_unknown
            })
        });
        needs_probe.then(|| (target, user, guard.session_generation))
    };
    let probe = async {
        let Some((target, user, probe_gen)) = probe_target else { return };
        if let Some(probed) = accounts::run_permissions_probe(&target, user.as_deref()).await {
            if let Ok(mut guard) = ctx.session.write() {
                if guard.session_generation == probe_gen {
                    guard.permissions_probe = Some(probed);
                }
            }
        }
    };
    // None of these reads needs the result of another one.
    tokio::join!(
        probe,
        network_test::refresh_preflight_checks(&ctx, force_refresh || force_network),
        azure_facts::refresh(&ctx, force_refresh),
        global_names::refresh(&ctx, force_refresh),
    );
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
    let (active_sub_id, _) = guard.target_subscription();
    let (effective_rg, rg_mode, _) = guard.effective_resource_group_for(
        &guard.runtime_platform,
        &guard.region,
        active_sub_id.as_deref(),
    );
    let vnet_name_ok = guard
        .vnet_name
        .as_deref()
        .is_none_or(|v| validate_vnet_name(v).is_ok());
    let vnet_cidr_ok = guard
        .vnet_cidr
        .as_deref()
        .is_none_or(|v| validate_vnet_cidr(v).is_ok());
    let sel_pf = BootstrapMatrixSelection {
        runtime_platform: guard.runtime_platform.clone(),
        database_placement: guard.database_placement.clone(),
        deployment_mode: guard.deployment_mode.clone(),
        region: guard.region.clone(),
    };
    let pf_planned = guard.planned_resources(&sel_pf, active_sub_id.as_deref());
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
    let internal_ingress = guard.egress.internal_ingress(&guard.network_access_mode);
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
            .is_none_or(|r| r.valid);
    let naming_ok = pf_planned.iter().all(|r| r.valid);
    let (sub_status, sub_detail, sub_detail_ko) = accounts::subscription_check(&guard);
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
    let rg_is_custom = rg_mode == "custom";
    let vnet_cidr_en = guard.vnet_cidr.as_deref().unwrap_or("auto-select free /24");
    let vnet_cidr_ko = guard.vnet_cidr.as_deref().unwrap_or("빈 /24 자동 선택");
    let mut checks = vec![
        json!({
            "id": "azure-subscription",
            "label": "Target Azure subscription",
            "label_ko": "대상 Azure 구독 확인",
            "status": sub_status,
            "detail": sub_detail,
            "detail_ko": sub_detail_ko,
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
            "status": if !net_mode_ok { "fail" } else if internal_ingress { "warn" } else { "pass" },
            "detail": match guard.network_access_mode.as_str() {
                "private-backends" if internal_ingress => String::from("private-backends (ACR Premium PE + DB/Storage PE; internal Console, VPN or a connected network required)"),
                "private-backends" => String::from("private-backends (ACR Premium PE + DB/Storage PE; existing Console HTTPS ingress kept + Easy Auth)"),
                "full-private" => String::from("full-private (All backend PEs + Private Console Ingress; VPN/Bastion/VNet access required)"),
                _ => String::from("public (default compatibility profile)"),
            },
            "detail_ko": match guard.network_access_mode.as_str() {
                "private-backends" if internal_ingress => String::from("백엔드 Private Endpoint (ACR Premium PE + DB/스토리지 PE · 내부 전용 콘솔, VPN 또는 연결된 네트워크 필요)"),
                "private-backends" => String::from("백엔드 Private Endpoint (ACR Premium PE + DB/스토리지 PE · 기존 콘솔 HTTPS 진입점 유지 + Easy Auth)"),
                "full-private" => String::from("완전 폐쇄망 (백엔드 PE + 콘솔 내부 전용 진입점 · VPN/Bastion/VNet 접속 필요)"),
                _ => String::from("공개 프로필"),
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
    let facts = azure_facts::current(&guard);
    // Azure knows the version now. The record of this Hub can be missing or old.
    let installed = facts.installed_release.clone().or_else(|| ctx.hub.data.read().ok().and_then(|state| {
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        state
            .azure_direct_installations
            .values()
            .find(|i| same(&i.resource_group, pf_effective_rg) && active_sub_id.as_deref().is_some_and(|id| same(&i.subscription_id, id)))
            .and_then(|i| i.current_release.clone())
    }));
    let version_check = release_version_check(guard.release_version.as_deref(), &guard.live_catalog_releases, installed.as_deref());
    let version_ok = version_check.is_none();
    checks.extend(version_check);
    if let Some(ref probe) = guard.permissions_probe {
        let is_rg_scoped = probe.permission_scope.as_deref() == Some("resource_group");
        let has_writable_rgs = !probe.writable_resource_groups.is_empty();
        // A role on the resource group cannot assign the read roles of a wider observation scope.
        let needs_wider_read = needs_wider_read_scope(probe.permission_scope.as_deref(), &guard.observe.observe_scope);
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
            } else if probe.rbac_delegation == "verified" && !needs_wider_read {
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
            } else if needs_wider_read && probe.rbac_delegation == "verified" {
                format!(
                    "This account can create resources and assign roles in the existing resource group ({}). The selected read scope is wider than that, so the installation goes on and its log shows the read role commands for a subscription Owner. To need no one else, choose \"Selected resource groups\" as the read scope in Step 2.",
                    probe.probed_resource_group.as_deref().unwrap_or(pf_effective_rg)
                )
            } else if is_rg_scoped && probe.rbac_delegation == "verified" {
                format!(
                    "This account can create resources and assign roles in the existing resource group ({}).",
                    probe.probed_resource_group.as_deref().unwrap_or(pf_effective_rg)
                )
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
            } else if needs_wider_read && probe.rbac_delegation == "verified" {
                format!(
                    "이 계정으로 기존 리소스 그룹({})에 리소스를 만들고 역할을 할당할 수 있습니다. 다만 선택한 읽기 범위가 리소스 그룹보다 넓어서, 설치는 계속되고 구독 Owner가 실행할 읽기 역할 명령이 실행 로그에 나옵니다. 다른 사람의 도움 없이 끝내려면 2단계의 읽기 권한 범위에서 '선택한 리소스 그룹'을 고르세요.",
                    probe.probed_resource_group.as_deref().unwrap_or(pf_effective_rg)
                )
            } else if is_rg_scoped && probe.rbac_delegation == "verified" {
                format!(
                    "이 계정으로 기존 리소스 그룹({})에 리소스를 만들고 역할을 할당할 수 있습니다.",
                    probe.probed_resource_group.as_deref().unwrap_or(pf_effective_rg)
                )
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
        let entered_app = guard.console_entra_app_id.as_deref().filter(|s| !s.is_empty())
            .map(|id| azure_facts::entered_app_row(id, facts.entra_app_exists));
        let planned_entra_name = pf_planned
            .iter()
            .find(|r| r.key == "entra_app")
            .map(|r| r.name.as_str())
            .unwrap_or("fdai-app-console");
        let mut entra_check = json!({
            "id": "entra-app-registration",
            "label": "Entra app for Console sign-in",
            "label_ko": "콘솔 로그인용 Entra 앱 등록",
            // Everything else is installed without it. An Entra administrator can add the sign-in afterwards.
            "reference": entered_app.as_ref().is_none_or(|row| row.1),
            "status": if let Some(row) = &entered_app {
                row.0
            } else if probe.entra_directory == "verified" {
                "pass"
            } else {
                "warn"
            },
            "detail": if let Some(row) = &entered_app {
                row.2.clone()
            } else if probe.entra_directory == "verified" {
                String::from("The signed-in account can create the app. The installation uses this permission once and gives the managed identities no Entra role.")
            } else if active_is_mi {
                String::from("The VM managed identity needs no Entra role, so do not give it Cloud Application Administrator. A person who may register apps (Application Developer, Cloud Application Administrator, Application Administrator or Global Administrator) runs the commands below once. Then enter the App ID in Step 2 and save the client secret on the VM as ~/.fdai/entra-client-secret. The secret expires after one year.")
            } else if probe.entra_directory == "handoff_required" {
                String::from("You can start the installation now. This tenant does not let regular users register apps, so everything else is installed and the last page shows the command for an Entra administrator. To have the sign-in at once, ask an Entra Cloud Application Administrator to run the commands below and enter the App ID in Step 2.")
            } else {
                String::from("Entra directory policy could not be read; app creation will be attempted during deployment, or an Entra Admin can pre-provision the App ID below and paste it into Step 2.")
            },
            "detail_ko": if let Some(row) = &entered_app {
                row.3.clone()
            } else if probe.entra_directory == "verified" {
                String::from("로그인한 계정으로 앱을 만들 수 있습니다. 이 권한은 설치할 때 한 번만 쓰고, 관리 ID에는 Entra 역할을 주지 않습니다.")
            } else if active_is_mi {
                String::from("VM의 관리 ID에는 Entra 역할이 필요 없으므로 Cloud Application Administrator를 부여하지 마세요. 앱을 등록할 수 있는 사람(Application Developer, Cloud Application Administrator, Application Administrator, Global Administrator 중 하나)이 아래 명령을 한 번 실행합니다. 그다음 App ID를 2단계에 입력하고 클라이언트 시크릿을 VM의 ~/.fdai/entra-client-secret 파일로 저장하세요. 시크릿은 1년 뒤 만료됩니다.")
            } else if probe.entra_directory == "handoff_required" {
                String::from("지금 설치를 시작할 수 있습니다. 이 테넌트에서는 일반 사용자가 앱을 등록할 수 없어, 다른 설치를 모두 마친 뒤 마지막 화면에서 Entra 관리자가 실행할 명령을 안내합니다. 처음부터 로그인할 수 있게 하려면 Entra 관리자(Cloud Application Administrator)가 아래 명령을 미리 실행하고, 출력된 App ID를 2단계에 입력하세요.")
            } else {
                String::from("Entra 디렉터리 정책을 조회할 수 없어 배포 단계에서 앱 생성 권한을 확인합니다. 필요 시 아래 명령으로 Entra 관리자가 사전 생성한 App ID를 2단계에 미리 입력할 수 있습니다.")
            },
        });
        if entered_app.is_none() && probe.entra_directory != "verified" {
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
                       # If the VM Managed Identity lacks Graph write permission, save the printed secret on the VM as ~/.fdai/entra-client-secret.\n\
                       # To save the secret on the VM, run this there, paste the secret, then press Enter and Ctrl+D: ( umask 077; cat > ~/.fdai/entra-client-secret )\n\
                       az ad app credential reset --id \"$APP_ID\" --append --display-name \"aca-easy-auth-{region}\" --years 1 --query password -o tsv\n\
                       echo \"Enter this Entra App ID in /setup: $APP_ID\"\n\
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
                       echo \"Enter this Entra App ID in /setup: $APP_ID\"\n\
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
            let conflict = crate::hub_bootstrap_policy_inspector::evaluate_plan_against_policy(
                &guard.region,
                &guard.deployment_mode,
                &guard.install_target,
                &guard.network_access_mode,
                &guard.resource_tags,
                pol,
            );
            let satisfied = conflict.is_none() && pol.is_met_when_plan_has_no_conflict();
            let pol_status = if conflict.is_some() {
                "fail"
            } else if pol.status == "measured" && (!has_constraints || satisfied) {
                "pass"
            } else {
                "warn"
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
            } else if let Some(c) = &conflict {
                c.setup_text(&guard.resource_tags, false)
            } else if satisfied {
                format!("Scanned {} assignment(s): the region, network and tags of this setup meet the policies", pol.total_assignments_scanned)
            } else if pol.constraints.is_empty() {
                format!("Scanned {} assignment(s): {}", pol.total_assignments_scanned, pol.recommendations.join(" | "))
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
            } else if let Some(c) = &conflict {
                c.setup_text(&guard.resource_tags, true)
            } else if satisfied {
                format!("Policy {}건 스캔 완료: 이 설정의 리전, 네트워크, 태그가 정책에 맞습니다", pol.total_assignments_scanned)
            } else if pol.constraints.is_empty() {
                format!("Policy {}건 스캔: {}", pol.total_assignments_scanned, pol.recommendations_ko.join(" | "))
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
    let (network_rows, network_ok) = network_test::preflight_rows(&guard);
    checks.extend(network_rows);
    let (global_names_row, global_names_ok) = global_names::preflight_row(&guard);
    checks.extend(global_names_row);
    let ready_for_plan = matrix_ok
        && rg_ok
        && vnet_ok
        && net_mode_ok
        && naming_ok
        && hub_url_ok
        && edition_ok
        && version_ok
        && global_names_ok
        && network_ok;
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
    let abort_out = {
        let Ok(mut guard) = ctx.session.write() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "bootstrap_state_unavailable"}),
            );
        };
        if !guard.is_busy() && matches!(guard.phase.as_str(), "ready" | "idle" | "review") {
            return json_resp(
                StatusCode::CONFLICT,
                &json!({"error": "no_active_execution"}),
            );
        }
        if let Some(info) = stop::live_orphan_child(&guard) {
            crate::hub_bootstrap_exec::spawn_terminate_group_detached(
                info.pgid,
                std::time::Duration::from_secs(crate::hub_bootstrap_exec::TERMINATE_GRACE_SECS),
            );
        }
        if network_test::cancel_running(ctx.as_ref(), &mut guard) {
            return json_resp(StatusCode::OK, &json!({"aborted": true, "status": render_status_payload(&guard, &ctx.hub)}));
        }
        ctx.abort_active_task();
        guard.bump_generation();
        let in_flight = stop::mark_execution_stopped(&mut guard, "cancelled", "operator_aborted");
        guard.phase = String::from("interrupted");
        guard.deployment_ready = false;
        guard.error_code = Some(String::from("operator_aborted"));
        guard.message = String::from(
            "Bootstrap execution aborted by operator confirmation. Inspect retained state and review the rollback checklist before resuming.",
        );
        guard.push_log("warn", "abort", "Operator requested explicit bootstrap abort.");
        record_bootstrap_audit(&ctx.hub, "bootstrap_aborted", &guard.edition);
        let ckpt_snap = checkpoint::snapshot_for_persist(&guard, ctx.checkpoint_path.as_deref());
        let rollback = network::build_rollback_plan_json(&guard);
        let status_payload = render_status_payload(&guard, &ctx.hub);
        let summary = stop::stop_summary_json(&guard, in_flight.as_deref(), "operator_aborted");
        (ckpt_snap, rollback, status_payload, summary)
    };
    let (ckpt_snap, rollback, status_payload, summary) = abort_out;
    checkpoint::persist_checkpoint_async(ckpt_snap, Arc::clone(&ctx.checkpoint_io_lock)).await;
    json_resp(
        StatusCode::OK,
        &json!({
            "aborted": true,
            "status": status_payload,
            "stop_summary": summary,
            "rollback_plan": rollback,
        }),
    )
}

pub(super) use super::network::build_rollback_plan_json;

pub(super) async fn handle_setup_api_naming_preview(
    State(ctx): State<Arc<BootstrapContext>>,
    req: Request,
) -> Response {
    let (headers, payload) = match read_setup_json(req).await {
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
    let install_target = payload
        .get("install_target")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&guard.install_target);
    let naming = match payload.get("naming") {
        Some(v) if !v.is_null() => match parse_and_validate_naming_convention(v) {
            Ok(n) => n,
            Err(code) => return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": code})),
        },
        _ if install_target == "lifecycle-hub" => NamingConvention::default(),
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
    let (active_sub_id, _) = guard.target_subscription();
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
    // The preview runs while the operator types, so incomplete egress input falls back to the
    // selected mode alone instead of failing the whole preview.
    let egress = match EgressProfile::from_payload(&payload) {
        Ok(Some(e)) => e,
        Ok(None) => guard.egress.clone(),
        Err(_) => EgressProfile {
            egress_mode: payload.get("egress_mode").and_then(Value::as_str).map(str::to_string),
            ..EgressProfile::default()
        },
    };
    let observe = ObserveProfile::from_payload(&payload).ok().flatten().unwrap_or_else(|| guard.observe.clone());
    let ai_model = AiModelMode::from_payload(&payload).ok().flatten().unwrap_or(guard.ai_model);
    let edition = payload
        .get("edition")
        .and_then(Value::as_str)
        .and_then(|raw| validate_bootstrap_edition(raw).ok())
        .unwrap_or_else(|| guard.edition.clone());
    let console_allowed_cidrs = console_allowed_cidrs.filter(|_| egress.accepts_allowed_cidrs(&network_mode));
    let hub_app_name = payload
        .get("hub_app_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| guard.effective_hub_app_name(&sel.region, active_sub_id.as_deref()));
    let mut planned = super::target_names::planned_resources_for(
        install_target,
        &sel,
        active_sub_id.as_deref(),
        explicit_rg,
        explicit_vnet,
        explicit_cidr,
        &network_mode,
        &naming,
        Some(&hub_app_name),
    );
    ai_model.filter_planned(&mut planned);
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
            egress: &egress,
            edition: &edition,
            observe: &observe,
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
            egress: &s.egress,
            edition: &s.edition,
            observe: &s.observe,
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
    let (endpoint, needs_refresh, rel_gen) = {
        let Ok(guard) = ctx.session.read() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "bootstrap_state_unavailable"}),
            );
        };
        let ep = resolve_effective_release_hub_url(&guard, &ctx.hub);
        let stale = guard.live_catalog_releases.is_empty()
            || now_unix_secs().saturating_sub(guard.live_catalog_fetched_at_unix) > 60;
        (ep, stale, guard.session_generation)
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
                            let detail = preview.get("release_details").and_then(|d| d.get(id));
                            // Exclude Stencil-only or metadata-only releases that have no published
                            // OCI container registry (e.g. distributions: null); selecting them in
                            // standalone fdai-hub cannot import prebuilt images and has no cargo.
                            if detail
                                .and_then(|d| d.get("prebuilt_ready"))
                                .and_then(Value::as_bool)
                                == Some(false)
                            {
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
                if guard.session_generation == rel_gen
                    && resolve_effective_release_hub_url(&guard, &ctx.hub) == endpoint
                {
                    guard.live_catalog_releases = parsed_live;
                    guard.live_catalog_fetched_at_unix = now_unix_secs();
                }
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
    let (active_sub_id, _active_sub_name) = s.target_subscription();
    let effective_sub_id = active_sub_id
        .or_else(|| s.retained_plan.as_ref().and_then(|p| p.subscription_id.clone()));
    let (effective_rg, rg_mode, default_rg) = s.effective_resource_group_for(
        &s.runtime_platform,
        &s.region,
        effective_sub_id.as_deref(),
    );
    let sel_for_plan = BootstrapMatrixSelection {
        runtime_platform: s.runtime_platform.clone(),
        database_placement: s.database_placement.clone(),
        deployment_mode: s.deployment_mode.clone(),
        region: s.region.clone(),
    };
    let mut planned_resources = s.planned_resources(&sel_for_plan, effective_sub_id.as_deref());
    s.ai_model.filter_planned(&mut planned_resources);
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
            let region = crate::hub_bootstrap_naming::region_short_token(&s.region);
            match s.runtime_platform.as_str() {
                _ if s.install_target == "lifecycle-hub" => super::target_names::hub_vnet_name(&region),
                "container-apps" => format!("vnet-fdai-aca-{region}"),
                _ => format!("vnet-fdai-aks-{region}"),
            }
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
    let effective_hub_app_name = s.effective_hub_app_name(&s.region, effective_sub_id.as_deref());
    let hub_entra_handoff = if s.install_target == "lifecycle-hub" {
        Some(build_hub_entra_handoff_payload(s.console_url.as_deref(), &effective_rg, &effective_hub_app_name, s.hub_entra_tenant_id.as_deref(), s.hub_entra_client_id.as_deref(), s.hub_entra_operator_scope.as_deref(), s.hub_entra_operator_ids.as_deref(), s.hub_entra_bound))
    } else { None };
    let mut guided_profile = json!({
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
    // False only when the operator entered the name, so the wizard knows what may follow the naming rules.
    guided_profile["resource_group_generated"] =
        json!(s.resource_group.as_deref().is_none_or(|v| v.trim().is_empty()));
    guided_profile["other_target_names"] = s.other_target_names.to_json();
    guided_profile["names_restored"] = json!(s.saved_names.restored);
    s.egress.insert_into(&mut guided_profile);
    s.observe.insert_into(&mut guided_profile);
    guided_profile["ai_model"] = json!(s.ai_model);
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
    let ready_actuals = if s.install_target == "console" && s.phase == "ready" && s.deployment_ready {
        s.execution
            .as_ref()
            .filter(|e| !e.dry_run && e.status == "succeeded")
            .and_then(|e| crate::hub_bootstrap_whitelist::extract_network_actuals(&e.log_tail))
    } else {
        None
    };
    let console_dns_link_cli = ready_actuals.as_ref().and_then(|a| a.hub_dns_link_cli.clone());
    let console_pending_access_cli = ready_actuals.as_ref().and_then(|a| a.pending_access_cli.clone());
    let console_owner_handoff = ready_actuals.and_then(|a| a.owner_role_handoff);
    let build = crate::hub_build_info();
    let plan_on_screen = dry_run::plan_on_screen(s, st);
    let mut status = json!({
        "phase": s.phase,
        "csrf_token": s.csrf_token,
        "request_id": s.request_id,
        "action": s.action,
        "error_code": s.error_code,
        "console_url": s.console_url,
        "message": s.message,
        "deployment_ready": s.deployment_ready,
        "accounts": s.accounts,
        "detected_accounts": if s.is_busy() { Vec::new() } else { crate::hub_security_helpers::detect_workstation_accounts() },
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
        "log_seq": s.log_seq,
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
        "console_dns_link_cli": console_dns_link_cli,
        "execution": s.execution,
        "bind_execution": s.bind_execution,
        "network_test": network_test::status_json(s, plan_on_screen.as_ref()),
        "dry_run": dry_run::status_json(s, plan_on_screen.as_ref()),
        "plan_findings": dry_run::stopped_checks_json(s),
        "target_subscription_id": s.target_subscription().0,
        "subscriptions": accounts::known_subscriptions(s),
        "subscription_locked": s.retained_plan.is_some(),
    });
    // Outside of the block above, because the macro is at its limit.
    status["console_pending_access_cli"] = json!(console_pending_access_cli);
    status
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
    let (verify_input, ckpt_snap) = {
        let Ok(mut guard) = ctx.session.write() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        let diag = guard.last_failure_diagnosis.as_ref();
        let category = diag
            .and_then(|d| d.get("category"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let commands = diag
            .and_then(|d| d.get("handoff_commands"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let Some((category, commands)) = category.zip(commands) else {
            return json_resp(StatusCode::CONFLICT, &json!({"error": "no_active_handoff_to_verify"}));
        };
        let mut next = guard.clone();
        let mut snap = None;
        if let Some(ref app_id) = supplied_entra_app_id {
            next.console_entra_app_id = Some(app_id.clone());
            if let Some(ref mut plan) = next.retained_plan {
                plan.console_entra_app_id = Some(app_id.clone());
            }
            snap = checkpoint::snapshot_for_persist(&next, ctx.checkpoint_path.as_deref());
        }
        *guard = next;
        let (active_sub_id, _) = guard.target_subscription();
        let configured_entra_app_id = guard.console_entra_app_id.clone();
        let active_is_mi = guard.accounts.first().is_some_and(is_managed_identity_account);
        (
            (category, commands, active_sub_id, configured_entra_app_id, active_is_mi, guard.session_generation),
            snap,
        )
    };
    checkpoint::persist_checkpoint_async(ckpt_snap, Arc::clone(&ctx.checkpoint_io_lock)).await;
    let (category, commands, active_sub_id, configured_entra_app_id, active_is_mi, verify_gen) = verify_input;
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
    if guard.session_generation == verify_gen {
        guard.action = Some(String::from("verify_handoff"));
        guard.message = result.summary.clone();
        guard.push_log(
            if result.verified { "info" } else { "warn" },
            "verify_handoff",
            &result.summary,
        );
        guard.handoff_verification = Some(result);
    }
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

pub(super) async fn handle_managed_identity_login_action(
    ctx: &Arc<BootstrapContext>,
    mi_id: Option<String>,
    req_tenant: Option<String>,
) -> Response {
    let (restore_phase, login_gen) = {
        let Ok(mut guard) = ctx.session.write() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "bootstrap_state_unavailable"}),
            );
        };
        if guard.is_busy() {
            return json_resp(
                StatusCode::CONFLICT,
                &json!({"error": "execution_already_running"}),
            );
        }
        if guard.phase == "ready" || guard.deployment_ready {
            guard.clear_completed_session_if_ready();
        }
        let prev = if matches!(guard.phase.as_str(), "failed" | "blocked" | "interrupted" | "ready") {
            guard.phase.clone()
        } else {
            String::from("idle")
        };
        let gen = guard.bump_generation();
        guard.phase = String::from("working");
        guard.action = Some(String::from("login"));
        guard.error_code = None;
        guard.message = String::from("Signing in with Azure VM Managed Identity...");
        (prev, gen)
    };
    let mi_res = run_az_login_managed_identity(mi_id.as_deref()).await;
    let refreshed = if mi_res.is_ok() {
        probe_active_azure_accounts_with_preference(None, req_tenant.as_deref()).await
    } else {
        Vec::new()
    };
    let subscriptions = accounts::list_subscriptions(&refreshed).await;
    if let Some(first) = refreshed.first() {
        sync_hub_entra_from_account(&ctx.hub, first);
    }
    let target = ctx
        .session
        .read()
        .ok()
        .map(|s| accounts::probe_target_for(&s, accounts::subscription_after_refresh(&s, &refreshed, &subscriptions).as_deref()));
    let user_key = refreshed.first().and_then(account_identity_key);
    let perm_probe = match target.as_ref() {
        Some(t) if !refreshed.is_empty() => accounts::run_permissions_probe(t, user_key.as_deref()).await,
        _ => None,
    };
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    if guard.session_generation == login_gen
        && guard.phase == "working"
        && guard.action.as_deref() == Some("login")
    {
        guard.phase = restore_phase;
        match mi_res {
            Ok(_) if !refreshed.is_empty() => {
                accounts::apply_accounts(&mut guard, refreshed, subscriptions);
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
                accounts::apply_accounts(&mut guard, Vec::new(), Vec::new());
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
    }
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

pub(super) async fn handle_register_providers_action(ctx: &Arc<BootstrapContext>) -> Response {
    let reg_input = {
        let Ok(guard) = ctx.session.read() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        let target = accounts::probe_target_for(&guard, None);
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
        (target.subscription_id.clone(), missing, user, target, guard.session_generation)
    };
    let (Some(sub_id), missing, user, target, reg_gen) = reg_input else {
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
    let refreshed_probe = accounts::run_permissions_probe(&target, user.as_deref()).await;
    let Ok(mut guard) = ctx.session.write() else {
        return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    };
    if guard.session_generation == reg_gen {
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
    }
    json_resp(StatusCode::OK, &render_status_payload(&guard, &ctx.hub))
}

/// A version that Release Hub does not list fails only after the resource group exists, and an older
/// version cannot use the database of the installed one. Both are known before the plan.
fn release_version_check(chosen: Option<&str>, catalog: &[Value], installed: Option<&str>) -> Option<Value> {
    let chosen = chosen.map(str::trim).filter(|v| !v.is_empty())?;
    let listed = catalog.iter().any(|r| r.get("release_id").and_then(Value::as_str) == Some(chosen));
    let (detail, detail_ko) = if let Some(now) = installed.filter(|now| crate::hub_state::compare_semver(chosen, now).is_lt()) {
        (
            format!("This resource group runs FDAI {now}. An installation cannot go back to {chosen}. Choose {now} or a newer version."),
            format!("이 리소스 그룹에는 FDAI {now}이 설치되어 있습니다. 설치로 이전 버전({chosen})으로 되돌릴 수 없습니다. {now} 이상의 버전을 선택하세요."),
        )
    } else if !catalog.is_empty() && !listed {
        (
            format!("Release Hub has no version {chosen}. Choose a version from the list."),
            format!("Release Hub에 {chosen} 버전이 없습니다. 목록에서 버전을 선택하세요."),
        )
    } else {
        return None;
    };
    Some(json!({
        "id": "release-version",
        "label": "FDAI version",
        "label_ko": "FDAI 버전",
        "status": "fail",
        "detail": detail,
        "detail_ko": detail_ko,
    }))
}

fn needs_wider_read_scope(permission_scope: Option<&str>, observe_scope: &str) -> bool {
    permission_scope == Some("resource_group") && observe_scope != "rg"
}

use super::network::build_rp_preflight_checks;

#[cfg(test)]
#[path = "hub_bootstrap_diagnostics_tests.rs"]
mod account_sync_tests;
