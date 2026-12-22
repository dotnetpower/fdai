//! Bootstrap preflight, logs, abort, rollback-plan, and naming-preview HTTP handlers.
//! Extracted from `hub_bootstrap.rs` to preserve single-responsibility module boundaries.

use super::*;

pub(super) async fn handle_setup_api_preflight(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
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
        build_toolchain_requirements(&toolchain, &guard.runtime_platform, &guard.database_placement);
    let rg_is_custom = rg_mode == "custom" || guard.naming.is_custom_active();
    let vnet_cidr_en = guard.vnet_cidr.as_deref().unwrap_or("auto-select free /24");
    let vnet_cidr_ko = guard.vnet_cidr.as_deref().unwrap_or("빈 /24 자동 선택");
    let checks = vec![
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
    let ready_for_plan =
        matrix_ok && rg_ok && vnet_ok && net_mode_ok && naming_ok && hub_url_ok && edition_ok;
    json_resp(
        StatusCode::OK,
        &json!({
            "schema_version": "fdai.bootstrap-preflight.v1",
            "checked_at": format_unix_rfc3339(now_unix_secs()),
            "ready_for_plan": ready_for_plan,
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
) -> (Vec<Value>, Vec<String>, Vec<String>, Vec<String>) {
    let is_aks = runtime_platform == "aks";
    let is_managed_pg = database_placement == "postgres-flex";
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
            is_managed_pg,
            if is_managed_pg {
                "Required for Managed PostgreSQL Flexible Server migrations"
            } else {
                "Optional (self-hosted PostgreSQL runs migrations inside its container)"
            },
            if is_managed_pg {
                "관리형 PostgreSQL Flexible Server 마이그레이션에 필수"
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
    guard.phase = String::from("interrupted");
    guard.deployment_ready = false;
    guard.error_code = Some(String::from("operator_aborted"));
    guard.message = String::from(
        "Bootstrap execution aborted by operator confirmation. Inspect retained state and review the rollback checklist before resuming.",
    );
    guard.push_log("warn", "abort", "Operator requested explicit bootstrap abort.");
    record_bootstrap_audit(&ctx.hub, "bootstrap_aborted", &guard.edition);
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
