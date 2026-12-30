// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Canonical deployment stage catalog, checkpoint parsing, and streaming execution for Bootstrap.

use super::ExecCommandSpec;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeployStageMeta {
    pub id: &'static str,
    pub title: &'static str,
    pub title_ko: &'static str,
    pub desc: &'static str,
    pub desc_ko: &'static str,
}

pub const CONSOLE_DEPLOY_STAGES: &[DeployStageMeta] = &[
    DeployStageMeta {
        id: "providers_rg",
        title: "Providers & Resource Group",
        title_ko: "리소스 공급자 및 리소스 그룹",
        desc: "Verify CLI extensions, register required Azure providers, and ensure target resource group",
        desc_ko: "Azure CLI 확장 확인, 필수 Azure 리소스 공급자 등록 및 대상 리소스 그룹 확인",
    },
    DeployStageMeta {
        id: "acr_images",
        title: "ACR & Container Images",
        title_ko: "ACR 및 컨테이너 이미지 준비",
        desc: "Ensure Azure Container Registry and import signed release images",
        desc_ko: "ACR 확인 및 서명된 릴리스 이미지 가져오기",
    },
    DeployStageMeta {
        id: "identities_rbac",
        title: "Managed Identities & RBAC",
        title_ko: "관리 ID 및 RBAC 권한 부여",
        desc: "Provision least-privilege UAMIs and verify required AcrPull/Reader RBAC assignments",
        desc_ko: "최소 권한 UAMI 생성 및 필수 AcrPull·Reader RBAC 역할 할당 검증",
    },
    DeployStageMeta {
        id: "database",
        title: "Database Provisioning",
        title_ko: "데이터베이스 프로비저닝",
        desc: "Provision Managed PostgreSQL Flexible Server (self-hosted DB is wired in Network & Runtime)",
        desc_ko: "Managed PostgreSQL 생성 (자체 호스팅 선택 시 런타임 인프라 단계에서 구성)",
    },
    DeployStageMeta {
        id: "entra_app",
        title: "Entra ID Authentication",
        title_ko: "Entra ID 인증 앱 구성",
        desc: "Create or reuse Entra ID Easy Auth v2 app registration",
        desc_ko: "Entra ID Easy Auth v2 앱 등록 및 구성",
    },
    DeployStageMeta {
        id: "runtime_infra",
        title: "Network & Runtime Infrastructure",
        title_ko: "네트워크 및 런타임 인프라",
        desc: "Provision VNet, Private Endpoints, ACA Environment or AKS Cluster",
        desc_ko: "VNet, Private Endpoint, ACA 환경 또는 AKS 클러스터 구성",
    },
    DeployStageMeta {
        id: "db_migrations",
        title: "Database Schema Migrations",
        title_ko: "데이터베이스 마이그레이션",
        desc: "Apply ordered SQL migrations and verify database schema",
        desc_ko: "순차 SQL 마이그레이션 적용 및 스키마 검증",
    },
    DeployStageMeta {
        id: "workloads_verify",
        title: "Workloads & Readiness Verification",
        title_ko: "워크로드 배포 및 정상 동작 검증",
        desc: "Deploy Core/Operator/Console apps, Easy Auth, and verify HTTPS readiness",
        desc_ko: "Core/Operator/Console 앱 배포, Easy Auth 설정 및 HTTPS 정상 응답 검증",
    },
];

pub const LIFECYCLE_HUB_DEPLOY_STAGES: &[DeployStageMeta] = &[
    DeployStageMeta {
        id: "providers_rg",
        title: "Resource Group",
        title_ko: "리소스 그룹 준비",
        desc: "Ensure target Azure resource group",
        desc_ko: "대상 Azure 리소스 그룹 확인",
    },
    DeployStageMeta {
        id: "acr_images",
        title: "Hub Container Image",
        title_ko: "Hub 컨테이너 이미지 준비",
        desc: "Resolve or build fdai-lifecycle-hub image in ACR",
        desc_ko: "ACR에서 fdai-lifecycle-hub 이미지 준비",
    },
    DeployStageMeta {
        id: "runtime_infra",
        title: "ACA Environment & Log Analytics",
        title_ko: "ACA 환경 및 Log Analytics",
        desc: "Ensure Log Analytics workspace and Container Apps environment",
        desc_ko: "Log Analytics 및 Container Apps 환경 구성",
    },
    DeployStageMeta {
        id: "database",
        title: "Durable State Storage",
        title_ko: "영구 상태 저장소 구성",
        desc: "Configure Azure Files share or Managed PostgreSQL Flexible Server",
        desc_ko: "Azure Files 공유 또는 Managed PostgreSQL 구성",
    },
    DeployStageMeta {
        id: "workloads_verify",
        title: "Deploy Lifecycle Hub App",
        title_ko: "Lifecycle Hub 앱 배포",
        desc: "Deploy or update fdai-hub Container App and lock HTTPS origin",
        desc_ko: "fdai-hub Container App 배포 및 HTTPS 오리진 고정",
    },
    DeployStageMeta {
        id: "verify",
        title: "Readiness Verification",
        title_ko: "정상 동작 검증",
        desc: "Verify HTTPS /healthz readiness and Phase 2 Entra handoff",
        desc_ko: "HTTPS /healthz 정상 응답 확인 및 Phase 2 핸드오프 생성",
    },
];

#[must_use]
pub fn deploy_stages_for_target(install_target: &str) -> &'static [DeployStageMeta] {
    if install_target == "lifecycle-hub" {
        LIFECYCLE_HUB_DEPLOY_STAGES
    } else {
        CONSOLE_DEPLOY_STAGES
    }
}

#[must_use]
pub fn find_deploy_stage(install_target: &str, stage_id: &str) -> Option<&'static DeployStageMeta> {
    deploy_stages_for_target(install_target)
        .iter()
        .find(|s| s.id == stage_id)
}

#[must_use]
pub fn deploy_stages_json(install_target: &str) -> Value {
    Value::Array(
        deploy_stages_for_target(install_target)
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "title": s.title,
                    "title_ko": s.title_ko,
                    "desc": s.desc,
                    "desc_ko": s.desc_ko,
                })
            })
            .collect(),
    )
}

pub fn validate_resume_stage(install_target: &str, stage: &str) -> Result<String, &'static str> {
    let trimmed = stage.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return Err("invalid_resume_stage");
    }
    if find_deploy_stage(install_target, &trimmed).is_some() {
        Ok(trimmed)
    } else {
        Err("invalid_resume_stage")
    }
}

pub fn append_resume_stage_to_spec(
    spec: &mut ExecCommandSpec,
    install_target: &str,
    stage: &str,
) -> Result<String, &'static str> {
    let valid = validate_resume_stage(install_target, stage)?;
    spec.argv.push(String::from("--resume-from"));
    spec.argv.push(valid.clone());
    Ok(valid)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StageProgressEvent {
    Started(String),
    Completed(String),
    Skipped(String),
    Repaired(String),
}

#[must_use]
pub fn parse_stage_marker(line: &str) -> Option<StageProgressEvent> {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix("FDAI_STAGE_START=") {
        let id = rest.trim();
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return Some(StageProgressEvent::Started(id.to_string()));
        }
    } else if let Some(rest) = trimmed.strip_prefix("FDAI_STAGE_DONE=") {
        let id = rest.trim();
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return Some(StageProgressEvent::Completed(id.to_string()));
        }
    } else if let Some(rest) = trimmed.strip_prefix("FDAI_STAGE_SKIPPED=") {
        let id = rest.trim();
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return Some(StageProgressEvent::Skipped(id.to_string()));
        }
    } else if let Some(rest) = trimmed.strip_prefix("FDAI_STAGE_REPAIRED=") {
        let id = rest.trim();
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return Some(StageProgressEvent::Repaired(id.to_string()));
        }
    }
    None
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BootstrapStageTiming {
    pub id: String,
    pub status: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[must_use]
pub fn init_stage_timings(
    install_target: &str,
    prior_completed: &[String],
) -> Vec<BootstrapStageTiming> {
    deploy_stages_for_target(install_target)
        .iter()
        .map(|st| {
            let done = prior_completed.iter().any(|c| c == st.id);
            BootstrapStageTiming {
                id: st.id.to_string(),
                status: String::from(if done { "completed" } else { "pending" }),
                started_at: None,
                finished_at: None,
            }
        })
        .collect()
}

#[must_use]
pub fn stages_before(install_target: &str, stage_id: &str, candidates: &[String]) -> Vec<String> {
    let stages = deploy_stages_for_target(install_target);
    let Some(target_idx) = stages.iter().position(|s| s.id == stage_id) else {
        return Vec::new();
    };
    stages[..target_idx]
        .iter()
        .filter(|s| candidates.iter().any(|c| c == s.id))
        .map(|s| s.id.to_string())
        .collect()
}

#[must_use]
pub fn resolve_failed_stage(
    install_target: &str,
    current_stage: Option<&str>,
    completed_stages: &[String],
    skipped_stages: &[String],
    resume_from_stage: Option<&str>,
    log_tail: &str,
) -> Option<String> {
    let is_done = |id: &str| {
        completed_stages.iter().any(|s| s == id) || skipped_stages.iter().any(|s| s == id)
    };
    if let Some(cur) = current_stage {
        if find_deploy_stage(install_target, cur).is_some() {
            return Some(cur.to_string());
        }
    }
    let mut last_started: Option<String> = None;
    let mut done_set = std::collections::HashSet::new();
    for line in log_tail.lines() {
        match parse_stage_marker(line) {
            Some(StageProgressEvent::Started(id)) => {
                done_set.remove(&id);
                last_started = Some(id);
            }
            Some(StageProgressEvent::Completed(id))
            | Some(StageProgressEvent::Skipped(id))
            | Some(StageProgressEvent::Repaired(id)) => {
                done_set.insert(id);
            }
            None => {}
        }
    }
    if let Some(st) = last_started {
        if find_deploy_stage(install_target, &st).is_some() && !done_set.contains(&st) {
            return Some(st);
        }
    }
    let stages = deploy_stages_for_target(install_target);
    if !completed_stages.is_empty() || !skipped_stages.is_empty() || !done_set.is_empty() {
        if let Some(next) = stages
            .iter()
            .find(|s| !is_done(s.id) && !done_set.contains(s.id))
        {
            return Some(next.id.to_string());
        }
    }
    if let Some(res) = resume_from_stage {
        if find_deploy_stage(install_target, res).is_some() {
            return Some(res.to_string());
        }
    }
    None
}

/// Strips repeated leading Azure CLI progress spinner frames (`[/|\-] Running ..`)
/// so real `ERROR:` / `WARNING:` text is never buried or truncated behind spinner noise.
pub(crate) fn strip_az_spinner_prefix(mut line: &str) -> &str {
    loop {
        let trimmed = line.trim_start();
        let bytes = trimmed.as_bytes();
        if bytes.len() >= 10 && matches!(bytes[0], b'/' | b'|' | b'\\' | b'-') {
            let after_spin = trimmed[1..].trim_start();
            let after_word = after_spin
                .strip_prefix("Running")
                .or_else(|| after_spin.strip_prefix("Starting"))
                .or_else(|| after_spin.strip_prefix("Finished"));
            if let Some(after_word) = after_word {
                let after_ws = after_word.trim_start();
                if after_ws.starts_with("..") {
                    let rest = after_ws.trim_start_matches(['.', ' ', '\t']);
                    if rest.len() < trimmed.len() {
                        line = rest;
                        continue;
                    }
                }
            }
        }
        return line;
    }
}

/// Normalizes terminal ANSI escapes, backspaces, and carriage-return (`\r`) line overwrites
/// while stripping Azure CLI progress spinner prefixes from each resulting line.
pub(crate) fn normalize_terminal_output(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    let mut pending_cr = false;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            i += 2;
            while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                pending_cr = false;
                out.push('\n');
                i += 2;
            } else {
                pending_cr = true;
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'\n' {
            pending_cr = false;
            out.push('\n');
            i += 1;
            continue;
        }
        if bytes[i] == 0x08 {
            if !pending_cr && !out.ends_with('\n') {
                out.pop();
            }
            i += 1;
            continue;
        }
        if pending_cr {
            if let Some(nl_pos) = out.rfind('\n') {
                out.truncate(nl_pos + 1);
            } else {
                out.clear();
            }
            pending_cr = false;
        }
        if let Some(ch) = raw[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            i += 1;
        }
    }
    let mut cleaned_lines: Vec<&str> = Vec::new();
    for line in out.split('\n') {
        let stripped = strip_az_spinner_prefix(line);
        if stripped.trim().is_empty() && !line.trim().is_empty() {
            continue;
        }
        cleaned_lines.push(stripped);
    }
    cleaned_lines.join("\n")
}

/// Selects context-aware EN/KO remediation copy for quota/SKU failures.
pub(crate) fn quota_remediation_messages(lower: &str) -> (&'static str, &'static str) {
    let is_aca_network_quota = lower.contains("microsoft.network")
        || lower.contains("publicip")
        || lower.contains("public ip")
        || lower.contains("managed environment operation failed")
        || lower.contains("virtualnetworks")
        || lower.contains("loadbalancers");
    let is_already_self_hosted = lower.contains("database=self-hosted")
        || lower.contains("postgres-aca")
        || lower.contains("postgres-aks");
    if is_aca_network_quota {
        (
            "Azure Container Apps or networking quota (such as Public IP Addresses, VNet, or Managed Environment limits) was exceeded in the target region. Free unused networking resources, request a Networking/ACA quota increase, or select another Azure region in Step 2.",
            "선택한 Azure 리전의 Container Apps 또는 네트워크 쿼터(예: 공용 IP 주소, VNet, Managed Environment 한도)가 부족합니다. 미사용 네트워크 리소스를 정리하거나 네트워크/ACA 쿼터 증설을 요청한 뒤 재시도하거나, 2단계에서 다른 Azure 리전을 선택하세요.",
        )
    } else if is_already_self_hosted {
        (
            "Target Azure region lacks compute, networking, or Container Apps/AKS SKU quota. Request a regional quota increase or select another Azure region in Step 2.",
            "선택한 Azure 리전의 컴퓨트·네트워크 또는 Container Apps/AKS SKU 쿼터가 부족합니다. 해당 리전의 쿼터 증설을 요청하거나 2단계에서 다른 Azure 리전을 선택하세요.",
        )
    } else {
        (
            "Target Azure region lacks VM or PostgreSQL SKU quota. Switch to Self-hosted PostgreSQL or select another Azure region in Step 2.",
            "선택한 Azure 리전의 VM 또는 PostgreSQL SKU 쿼터가 부족합니다. 2단계에서 자체 호스팅 PostgreSQL 또는 다른 Azure 리전을 선택하세요.",
        )
    }
}

/// Classifies non-quota ACA Managed Environment `Microsoft.Network` provisioning failures.
pub(crate) fn classify_aca_managed_env_network_failure(
    lower: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    if lower.contains("the managed environment operation failed")
        && (lower.contains("microsoft.network")
            || lower.contains("subnet")
            || lower.contains("vnet")
            || lower.contains("publicip")
            || lower.contains("public ip"))
    {
        Some((
            "aca_managed_environment_network_error",
            "Azure Container Apps Managed Environment failed during Microsoft.Network provisioning (see error detail below). Check regional Public IP/VNet quotas, Azure Policy rules on the managed MC_* resource group, and subnet/NSG/UDR settings, or select another Azure region in Step 2.",
            "Azure Container Apps Managed Environment 생성 중 Microsoft.Network 리소스 구성에 실패했습니다(아래 오류 원문 참고). 해당 리전의 공용 IP·VNet 쿼터, MC_* 관리 리소스 그룹에 적용된 Azure Policy, 서브넷·NSG·UDR 설정을 확인하거나 2단계에서 다른 Azure 리전을 선택하세요.",
        ))
    } else {
        None
    }
}

/// Classifies a setup that does not fit what already runs in the resource group, and a database whose objects do not match the version.
pub(crate) fn classify_changed_installation(
    lower: &str,
    err_lower: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    if lower.contains("already runs fdai in the ") && lower.contains("cannot be converted to --network-mode") {
        return Some((
            "network_mode_differs",
            "The FDAI in this resource group uses another network mode, and Azure cannot change it in place. In Step 2, choose the network mode of the existing installation, or another resource group.",
            "이 리소스 그룹에 설치된 FDAI는 다른 네트워크 모드를 사용하며, Azure에서는 설치한 뒤에 바꿀 수 없습니다. 2단계에서 기존 설치와 같은 네트워크 모드를 선택하거나 다른 리소스 그룹을 선택하세요.",
        ));
    }
    if lower.contains("an installation cannot go back to") {
        return Some((
            "older_release_version",
            "The selected version is older than the FDAI in this resource group (see error detail below). In Step 2, choose the installed version or a newer one.",
            "선택한 버전이 이 리소스 그룹에 설치된 FDAI보다 이전 버전입니다(아래 오류 원문 참고). 2단계에서 설치된 버전이나 더 새로운 버전을 선택하세요.",
        ));
    }
    // psql puts the object name in double quotes. Azure errors with the same words do not name such an object.
    let database_object = err_lower.lines().any(|line| {
        (line.contains("does not exist") || line.contains("already exists"))
            && !line.contains("skipping")
            && ["relation \"", "column \"", "database \"", "role \"", "type \"", "schema \"", "extension \""]
                .iter()
                .any(|object| line.contains(object))
    });
    database_object.then_some((
        "database_schema_mismatch",
        "The database has other objects than this version expects, for example after a migration that stopped halfway (see error detail below). Keep the database and its storage. Click Resume to run the migrations again, and if the same error returns, send the support log.",
        "데이터베이스에 있는 테이블이나 역할이 이 버전이 기대하는 것과 다릅니다. 마이그레이션이 중간에 멈춘 경우 등에 생깁니다(아래 오류 원문 참고). 데이터베이스와 스토리지는 삭제하지 마세요. '작업 재개'를 눌러 마이그레이션을 다시 실행하고, 같은 오류가 반복되면 지원 로그를 전달하세요.",
    ))
}

pub(crate) fn classify_pending_delete_failure(
    lower: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    if lower.contains("pending delete operation")
        || (lower.contains("failedidentityoperation")
            && (lower.contains("already exists")
                || lower.contains("conflict")
                || lower.contains("pending delete")))
    {
        Some((
            "transient_resource_pending_delete",
            "An Azure resource deletion is still finalizing on the Managed Identity plane (Conflict: pending delete operation). Wait 30-60 seconds and resume safely.",
            "이전 Azure 리소스 삭제가 관리 ID 컨트롤 플레인에서 아직 마무리 중입니다(Conflict: pending delete operation). 30~60초 후 안전하게 작업을 재개하세요.",
        ))
    } else {
        None
    }
}

pub(crate) fn classify_console_ingress_ip_restriction(
    lower: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    let is_envoy_rbac = lower.contains("rbac: access denied");
    let is_ip_restriction_403 = lower.contains("403")
        && (lower.contains("access-restriction")
            || lower.contains("console_allowed_cidrs")
            || lower.contains("ingress ip restriction"));
    if is_envoy_rbac || is_ip_restriction_403 {
        Some((
            "console_ingress_ip_restricted",
            "Console HTTPS access was blocked by Azure Container Apps Ingress IP restrictions (HTTP 403 'RBAC: access denied' from Envoy — NOT an Entra/Azure RBAC error). Clear Console HTTPS allowlist CIDRs or add your browser's public IP/CIDR, then resume.",
            "Console HTTPS 접속이 Azure Container Apps 인그레스 IP 제한(Envoy HTTP 403 'RBAC: access denied' — Entra/Azure RBAC 권한 오류가 아님)에 의해 차단되었습니다. Console HTTPS 허용 CIDR을 비우거나 브라우저의 공인 IP/CIDR을 추가한 뒤 재개하세요.",
        ))
    } else {
        None
    }
}

pub(crate) fn classify_transient_dns_failure(
    lower: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    if lower.contains("no such host")
        || lower.contains("could not resolve host")
        || lower.contains("name or service not known")
        || lower.contains("temporary failure in name resolution")
    {
        Some((
            "transient_dns_propagation",
            "Private DNS or ACR registry hostname resolution failed (no such host). Private Endpoint / Private DNS Zone VNet link propagation may still be completing, or the VNet uses custom DNS servers that do not forward privatelink.azurecr.io. Wait 30-60 seconds and resume.",
            "Private DNS 또는 ACR 레지스트리 호스트명 해석에 실패했습니다(no such host). Private Endpoint / Private DNS Zone VNet 링크 전파가 진행 중이거나 VNet의 사내 커스텀 DNS가 privatelink.azurecr.io를 포워딩하지 않을 수 있습니다. 30~60초 후 재개하세요.",
        ))
    } else {
        None
    }
}

/// Extracts a bounded `Retry-After` hint (seconds) from Azure CLI / ARM error text.
#[must_use]
pub(crate) fn parse_retry_after_secs(lower: &str) -> Option<u64> {
    let idx = lower.find("retry-after").or_else(|| lower.find("retry after"))?;
    let tail = &lower[idx + "retry-after".len()..];
    let digits: String = tail
        .trim_start_matches([':', '=', ' ', '"', '\'', '\t'])
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse::<u64>().ok().filter(|n| *n > 0).map(|n| n.min(3600))
}

/// Classifies ARM "operation already in progress / busy / throttled" conflicts as retryable
/// `transient_in_progress` with wait-before-resume guidance (EN/KO).
#[must_use]
pub(crate) fn classify_transient_in_progress(lower: &str) -> Option<(String, String)> {
    let in_progress = lower.contains("anotheroperationinprogress")
        || lower.contains("another operation is in progress")
        || lower.contains("deploymentactive")
        || (lower.contains("operationnotallowed") && lower.contains("in progress"))
        || lower.contains("serverbusy")
        || lower.contains("toomanyrequests")
        || lower.contains("subscriptionrequeststhrottled")
        || lower.contains("retryableerror")
        || lower.contains("retry-after");
    if !in_progress {
        return None;
    }
    let wait = parse_retry_after_secs(lower).unwrap_or(60).max(30);
    Some((
        format!(
            "Azure reported a conflicting in-progress operation or request throttling (AnotherOperationInProgress / DeploymentActive / ServerBusy / TooManyRequests). Nothing is wrong with the plan: wait about {wait} seconds for the running Azure operation to finish (check the resource group's Deployments / Activity log), then click Resume. Do not start a second deployment in parallel."
        ),
        format!(
            "Azure에서 진행 중인 다른 작업 충돌 또는 요청 제한(AnotherOperationInProgress / DeploymentActive / ServerBusy / TooManyRequests)을 보고했습니다. 계획 자체의 문제는 아닙니다. 진행 중인 Azure 작업이 끝나도록 약 {wait}초 기다린 뒤(리소스 그룹의 배포/활동 로그 확인) '작업 재개'를 누르세요. 동시에 두 번째 배포를 시작하지 마세요."
        ),
    ))
}

pub(crate) fn has_http_429_throttling(lower: &str) -> bool {
    lower.contains("http 429")
        || lower.contains("status 429")
        || lower.contains("statuscode\":429")
        || lower.contains("statuscode\": 429")
        || lower.contains("429 too many")
        || lower.contains("(429)")
        || lower.contains("too many requests")
        || lower.contains("temporarily unavailable")
        || lower.contains("timed out")
}

pub(crate) fn is_sensitive_log_key(key_lower: &str) -> bool {
    let k = key_lower.trim_matches(|c: char| matches!(c, '"' | '\'' | '{' | '[' | ',' | ';' | '(' | '-'));
    // These Microsoft Graph settings hold a number and a switch, and the sign-in handoff needs them.
    if k == "requestedaccesstokenversion" || k == "enableidtokenissuance" {
        return false;
    }
    // The `fdai:region-token` tag holds a public region short name; masking it breaks the printed command.
    if k == "region-token" || k == "fdai:region-token" {
        return false;
    }
    k.contains("password")
        || k.contains("passphrase")
        || k == "pwd"
        || k.contains("secret")
        || k.contains("token")
        || k.contains("accountkey")
        || k.contains("account_key")
        || k.contains("account-key")
        || k.contains("sharedaccesskey")
        || k.contains("sharedkey")
        || k.contains("shared_key")
        || k.contains("shared-key")
        || k.contains("workspacekey")
        || k.contains("workspace_key")
        || k.contains("workspace-key")
        || k.contains("connectionstring")
        || k.contains("connection_string")
        || k.contains("connection-string")
        || k.contains("apikey")
        || k.contains("api_key")
        || k.contains("api-key")
        || k.contains("private_key")
        || k.contains("private-key")
        || k == "sas"
        || k == "sig"
        || k.ends_with("_dsn")
        || k == "dsn"
        || (k.contains("authorization")
            && !k.contains("authorizationfailed")
            && !k.contains("authorization_requestdenied")
            && !k.contains("authorizationerror"))
}

pub(crate) fn is_pem_private_key_begin(lower: &str) -> bool {
    (lower.contains("begin ") && lower.contains("private key"))
        || lower.contains("begin pgp private key block")
}

pub(crate) fn is_pem_private_key_end(lower: &str) -> bool {
    (lower.contains("end ") && lower.contains("private key"))
        || lower.contains("end pgp private key block")
}

pub(crate) fn is_storage_key_context_line(lower: &str) -> bool {
    lower.contains("\"keyname\"")
        || lower.contains("storage account keys")
        || (lower.contains("\"permissions\"")
            && (lower.contains("\"key1\"") || lower.contains("\"key2\"") || lower.contains("\"full\"")))
}

fn looks_like_base64_storage_key(val: &str) -> bool {
    val.len() >= 60
        && val
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_'))
        && (val.ends_with("==") || val.contains('+') || val.contains('/'))
}

fn consume_secret_value(rest: &str, stop_chars: &[char]) -> (usize, usize, Option<char>) {
    let bytes = rest.as_bytes();
    let mut lead = 0usize;
    while lead < bytes.len() && matches!(bytes[lead], b' ' | b'\t') {
        lead += 1;
    }
    if lead < bytes.len() && matches!(bytes[lead], b'"' | b'\'') {
        let quote = bytes[lead] as char;
        let inner_start = lead + 1;
        let mut i = inner_start;
        let mut escaped = false;
        while i < bytes.len() {
            let b = bytes[i];
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == quote as u8 {
                return (inner_start, i, Some(quote));
            }
            i += 1;
        }
        return (inner_start, bytes.len(), Some(quote));
    }
    let mut end = lead;
    for (rel, ch) in rest[lead..].char_indices() {
        if ch.is_whitespace() || stop_chars.contains(&ch) {
            end = lead + rel;
            return (lead, end, None);
        }
        end = lead + rel + ch.len_utf8();
    }
    (lead, end, None)
}

fn redact_bearer_values(input: &str) -> String {
    let mut s = input.to_string();
    let mut scan = 0usize;
    while scan < s.len() {
        let lower = s.to_ascii_lowercase();
        if lower.len() != s.len() {
            break;
        }
        let Some(rel) = lower[scan..].find("bearer") else {
            break;
        };
        let pos = scan + rel;
        let prev_ok = pos == 0 || !s.as_bytes()[pos - 1].is_ascii_alphanumeric();
        let after = pos + 6;
        if !prev_ok || after >= s.len() || !matches!(s.as_bytes()[after], b' ' | b'\t') {
            scan = after.min(s.len());
            continue;
        }
        let rest = &s[after..];
        let (vstart, vend, _quote) = consume_secret_value(rest, &['"', '\'', ',', ';', ')', '}', ']']);
        let val = &rest[vstart..vend];
        if val.is_empty() || val == "[REDACTED]" {
            scan = after + vend;
            continue;
        }
        s = format!("{}[REDACTED]{}", &s[..after + vstart], &rest[vend..]);
        scan = after + vstart + "[REDACTED]".len();
    }
    s
}

fn redact_cli_secret_flags(input: &str) -> String {
    const FLAGS: &[&str] = &[
        "--admin-password",
        "--registry-password",
        "--logs-workspace-key",
        "--workspace-key",
        "--shared-key",
        "--password",
        "--client-secret",
        "--account-key",
        "--secret",
        "--token",
        "--sas-token",
        "--access-token",
        "--api-key",
        "--connection-string",
        "--passphrase",
        "--private-key",
        "-p",
    ];
    let mut s = input.to_string();
    for flag in FLAGS {
        let mut scan = 0usize;
        while scan < s.len() {
            let lower = s.to_ascii_lowercase();
            if lower.len() != s.len() {
                break;
            }
            let Some(rel) = lower[scan..].find(flag) else {
                break;
            };
            let pos = scan + rel;
            let after = pos + flag.len();
            let prev_ok = pos == 0 || s.as_bytes()[pos - 1].is_ascii_whitespace();
            let next_ok = after < s.len() && matches!(s.as_bytes()[after], b' ' | b'\t');
            if !prev_ok || !next_ok {
                scan = after.min(s.len());
                continue;
            }
            let rest = &s[after..];
            let (vstart, vend, quote) = consume_secret_value(rest, &[';', ',', ')', '}', ']']);
            let val = &rest[vstart..vend];
            if val.is_empty()
                || val == "[REDACTED]"
                || (quote.is_none() && val.starts_with('-'))
            {
                scan = after + vend;
                continue;
            }
            s = format!("{}[REDACTED]{}", &s[..after + vstart], &rest[vend..]);
            scan = after + vstart + "[REDACTED]".len();
        }
    }
    s
}

fn redact_url_userinfo(input: &str) -> String {
    let mut s = input.to_string();
    let mut scan = 0usize;
    while scan < s.len() {
        let Some(rel) = s[scan..].find("://") else {
            break;
        };
        let sep_pos = scan + rel;
        let mut scheme_start = sep_pos;
        while scheme_start > 0 {
            let b = s.as_bytes()[scheme_start - 1];
            if b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-') {
                scheme_start -= 1;
            } else {
                break;
            }
        }
        let authority_start = sep_pos + 3;
        if scheme_start == sep_pos || !s.as_bytes()[scheme_start].is_ascii_alphabetic() {
            scan = authority_start;
            continue;
        }
        let tail = &s[authority_start..];
        let auth_end = tail
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '/' | '?' | '#' | '"' | '\'' | ')' | ',' | ';')
            })
            .unwrap_or(tail.len());
        let authority = &tail[..auth_end];
        if let Some(at_idx) = authority.rfind('@') {
            let creds = &authority[..at_idx];
            if !creds.is_empty() && !creds.contains("[REDACTED]") {
                s = format!(
                    "{}[REDACTED]@{}",
                    &s[..authority_start],
                    &s[authority_start + at_idx + 1..]
                );
                scan = authority_start + "[REDACTED]@".len();
                continue;
            }
        }
        scan = authority_start + auth_end;
    }
    s
}

fn redact_json_secret_fields(input: &str, storage_key_ctx: bool) -> String {
    let lower_all = input.to_ascii_lowercase();
    let line_has_storage_ctx = storage_key_ctx || is_storage_key_context_line(&lower_all);
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let key_quote_start = i;
            let mut j = i + 1;
            let mut esc = false;
            while j < bytes.len() {
                if esc {
                    esc = false;
                } else if bytes[j] == b'\\' {
                    esc = true;
                } else if bytes[j] == b'"' {
                    break;
                }
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'"' {
                let key = &input[i + 1..j];
                let mut k = j + 1;
                while k < bytes.len() && matches!(bytes[k], b' ' | b'\t') {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b':' {
                    let key_low = key.to_ascii_lowercase();
                    let sensitive = is_sensitive_log_key(&key_low);
                    let maybe_storage_val = key_low == "value";
                    if sensitive || maybe_storage_val {
                        let mut v = k + 1;
                        while v < bytes.len() && matches!(bytes[v], b' ' | b'\t') {
                            v += 1;
                        }
                        if v < bytes.len() && bytes[v] == b'"' {
                            let val_start = v + 1;
                            let mut ve = val_start;
                            let mut vesc = false;
                            while ve < bytes.len() {
                                if vesc {
                                    vesc = false;
                                } else if bytes[ve] == b'\\' {
                                    vesc = true;
                                } else if bytes[ve] == b'"' {
                                    break;
                                }
                                ve += 1;
                            }
                            let val_str = &input[val_start..ve.min(bytes.len())];
                            let should_redact = sensitive
                                || (maybe_storage_val
                                    && (line_has_storage_ctx
                                        || looks_like_base64_storage_key(val_str)));
                            if should_redact && val_str != "[REDACTED]" && !val_str.is_empty() {
                                out.push_str(&input[key_quote_start..val_start]);
                                out.push_str("[REDACTED]");
                                if ve < bytes.len() {
                                    out.push('"');
                                    i = ve + 1;
                                } else {
                                    i = bytes.len();
                                }
                                continue;
                            }
                        } else if sensitive
                            && v < bytes.len()
                            && !matches!(bytes[v], b'{' | b'[' | b',' | b'}' | b']')
                        {
                            let mut ve = v;
                            while ve < bytes.len()
                                && !bytes[ve].is_ascii_whitespace()
                                && !matches!(bytes[ve], b',' | b'}' | b']' | b';')
                            {
                                ve += 1;
                            }
                            let val_str = &input[v..ve];
                            if !val_str.is_empty() && val_str != "null" && val_str != "[REDACTED]" {
                                out.push_str(&input[key_quote_start..v]);
                                out.push_str("\"[REDACTED]\"");
                                i = ve;
                                continue;
                            }
                        }
                    }
                }
                out.push_str(&input[key_quote_start..=j]);
                i = j + 1;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_sensitive_query_key(key_lower: &str) -> bool {
    matches!(
        key_lower,
        "sig"
            | "token"
            | "api_key"
            | "apikey"
            | "key"
            | "secret"
            | "password"
            | "sas"
            | "access_token"
            | "client_secret"
            | "refresh_token"
            | "id_token"
    ) || is_sensitive_log_key(key_lower)
}

fn redact_query_and_kv_secrets(input: &str) -> String {
    let mut s = input.to_string();
    let mut scan = 0usize;
    while scan < s.len() {
        let Some(rel) = s[scan..].find('=') else {
            break;
        };
        let eq_pos = scan + rel;
        let mut key_start = eq_pos;
        while key_start > 0 {
            let b = s.as_bytes()[key_start - 1];
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-') {
                key_start -= 1;
            } else {
                break;
            }
        }
        let key_low = s[key_start..eq_pos].to_ascii_lowercase();
        let is_query_delim =
            key_start > 0 && matches!(s.as_bytes()[key_start - 1], b'?' | b'&');
        let sensitive = if is_query_delim {
            is_sensitive_query_key(&key_low)
        } else {
            is_sensitive_log_key(&key_low)
        };
        if !sensitive || key_low.is_empty() {
            scan = eq_pos + 1;
            continue;
        }
        let val_pos = eq_pos + 1;
        let rest = &s[val_pos..];
        let trimmed_lead = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if rest[trimmed_lead..].starts_with("[REDACTED]") {
            scan = val_pos + trimmed_lead + "[REDACTED]".len();
            continue;
        }
        let (vstart, vend, _quote) =
            consume_secret_value(rest, &['&', ';', ',', ')', '}', ']', '"', '\'']);
        let val = &rest[vstart..vend];
        if val.is_empty() || val == "[REDACTED]" {
            scan = val_pos + vend;
            continue;
        }
        s = format!("{}[REDACTED]{}", &s[..val_pos + vstart], &rest[vend..]);
        scan = val_pos + vstart + "[REDACTED]".len();
    }
    s
}

fn redact_colon_header_secrets(input: &str) -> String {
    let mut s = input.to_string();
    let mut scan = 0usize;
    while scan < s.len() {
        let Some(rel) = s[scan..].find(':') else {
            break;
        };
        let col_pos = scan + rel;
        // Skip URL schemes like http:// or https://
        if s[col_pos..].starts_with("://") {
            scan = col_pos + 3;
            continue;
        }
        // Skip already-handled JSON `"key":`
        if col_pos > 0 && s.as_bytes()[col_pos - 1] == b'"' {
            scan = col_pos + 1;
            continue;
        }
        let mut key_start = col_pos;
        while key_start > 0 {
            let b = s.as_bytes()[key_start - 1];
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-') {
                key_start -= 1;
            } else {
                break;
            }
        }
        let key_low = s[key_start..col_pos].to_ascii_lowercase();
        if key_low.is_empty() || !is_sensitive_log_key(&key_low) {
            scan = col_pos + 1;
            continue;
        }
        let val_pos = col_pos + 1;
        let rest = &s[val_pos..];
        let trimmed_lead = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if rest[trimmed_lead..].starts_with("[REDACTED]") {
            scan = val_pos + trimmed_lead + "[REDACTED]".len();
            continue;
        }
        let (vstart, vend, _quote) =
            consume_secret_value(rest, &[';', ',', ')', '}', ']', '"', '\'']);
        let val = &rest[vstart..vend];
        if val.is_empty() || val == "[REDACTED]" {
            scan = val_pos + vend;
            continue;
        }
        let val_low = val.to_ascii_lowercase();
        if matches!(val_low.as_str(), "bearer" | "basic" | "token") {
            let after_scheme = &rest[vend..];
            let scheme_lead =
                after_scheme.len() - after_scheme.trim_start_matches([' ', '\t']).len();
            if after_scheme[scheme_lead..].starts_with("[REDACTED]") {
                scan = val_pos + vend + scheme_lead + "[REDACTED]".len();
                continue;
            }
            let (tstart, tend, _) =
                consume_secret_value(after_scheme, &[';', ',', ')', '}', ']', '"', '\'']);
            let tok = &after_scheme[tstart..tend];
            if !tok.is_empty() && tok != "[REDACTED]" {
                let abs_start = val_pos + vend + tstart;
                let abs_end = val_pos + vend + tend;
                s = format!("{}[REDACTED]{}", &s[..abs_start], &s[abs_end..]);
                scan = abs_start + "[REDACTED]".len();
                continue;
            }
            scan = val_pos + vend + tend;
            continue;
        }
        s = format!("{}[REDACTED]{}", &s[..val_pos + vstart], &rest[vend..]);
        scan = val_pos + vstart + "[REDACTED]".len();
    }
    s
}

fn redact_raw_jwts(input: &str, marker: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"eyJ")
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b'.'))
            {
                i += 1;
            }
            let candidate = &input[start..i];
            let parts: Vec<&str> = candidate.split('.').collect();
            if parts.len() == 3
                && parts[0].len() >= 10
                && parts[1].len() >= 10
                && parts[2].len() >= 8
            {
                out.push_str(marker);
                continue;
            }
            out.push_str(candidate);
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn redact_line_comprehensive(
    line: &str,
    jwt_marker: &str,
    pem_marker: &str,
    storage_key_ctx: bool,
) -> String {
    let lower = line.to_ascii_lowercase();
    if is_pem_private_key_begin(&lower) {
        return pem_marker.to_string();
    }
    let s = redact_bearer_values(line);
    let s = redact_cli_secret_flags(&s);
    let s = redact_url_userinfo(&s);
    let s = redact_json_secret_fields(&s, storage_key_ctx);
    let s = redact_query_and_kv_secrets(&s);
    let s = redact_colon_header_secrets(&s);
    redact_raw_jwts(&s, jwt_marker)
}

pub(crate) fn redact_multiline_secrets(raw: &str, jwt_marker: &str, pem_marker: &str) -> String {
    let mut out_lines = Vec::new();
    let mut in_pem_block = false;
    let mut storage_ctx_countdown: u8 = 0;
    for line in raw.lines() {
        let lower = line.to_ascii_lowercase();
        if in_pem_block {
            if is_pem_private_key_end(&lower) {
                in_pem_block = false;
            }
            out_lines.push(pem_marker.to_string());
            continue;
        }
        if is_pem_private_key_begin(&lower) {
            if !is_pem_private_key_end(&lower) {
                in_pem_block = true;
            }
            out_lines.push(pem_marker.to_string());
            continue;
        }
        if is_storage_key_context_line(&lower) {
            storage_ctx_countdown = 6;
        }
        let sanitized =
            redact_line_comprehensive(line, jwt_marker, pem_marker, storage_ctx_countdown > 0);
        storage_ctx_countdown = storage_ctx_countdown.saturating_sub(1);
        out_lines.push(sanitized);
    }
    out_lines.join("\n")
}

pub(crate) fn is_primary_error_line(lower: &str) -> bool {
    if lower.contains("rbac verified:") {
        return false;
    }
    lower.contains("requestdisallowedbypolicy")
        || lower.contains("disallowedbypolicy")
        || lower.contains("policyviolation")
        || lower.contains("policy identifiers")
        || lower.contains("disallowed by policy")
        || lower.contains("policyassignment")
        || lower.contains("policydefinition")
        || lower.contains("authorizationfailed")
        || lower.contains("authorization_requestdenied")
        || lower.contains("does not have authorization to perform action")
        || lower.contains("microsoft.authorization/roleassignments/write")
        || lower.contains("insufficient privileges")
        || lower.contains("rbac: access denied")
        || lower.contains("failedidentityoperation")
        || lower.contains("pending delete operation")
        || lower.contains("no such host")
        || lower.contains("could not resolve host")
        || lower.contains("psql: error:")
        || lower.starts_with("fatal:")
        || lower.contains("forbidden")
        || lower.contains("skunotavailable")
        || lower.contains("quotaexceeded")
        || lower.contains("quota exceeded")
        || lower.contains("operation results in exceeding quota")
        || lower.contains("exceeding approved")
        || lower.contains("insufficient quota")
        || lower.contains("publicipcountlimitreached")
        || lower.contains("the managed environment operation failed")
        || (lower.starts_with("error:") && !lower.contains("creation skipped"))
        || lower.contains("password authentication failed")
        || lower.contains("aadsts")
}

pub(crate) fn is_error_context_line(lower: &str) -> bool {
    lower.starts_with("message:")
        || lower.starts_with("code:")
        || lower.starts_with("target:")
        || lower.starts_with("policy")
        || lower.starts_with("additionalinfo")
        || lower.starts_with("\"message\":")
        || lower.starts_with("\"code\":")
        || lower.starts_with("\"name\":")
        || lower.starts_with("\"displayname\":")
        || lower.starts_with("\"detailedstatus\":")
        || lower.starts_with("\"detailederrormessage\":")
        || lower.starts_with("\"exitcode\":")
        || lower.starts_with("\"reason\":")
        || lower.starts_with("\"status\":")
        || lower.contains("does not have authorization")
        || lower.contains("over scope")
        || lower.contains("policyassignment")
        || lower.contains("policydefinition")
        || lower.contains("policy identifiers")
        || lower.contains("action '")
}

pub(crate) fn extract_error_detail_from_cleaned(cleaned: &str) -> Option<String> {
    const BEGIN_PREFIX: &str = "--- FDAI_PRIVILEGED_HANDOFF_BEGIN (";
    const END_MARKER: &str = "--- FDAI_PRIVILEGED_HANDOFF_END ---";
    const MAX_LINES: usize = 6;

    let mut in_handoff = false;
    let mut lines: Vec<&str> = Vec::new();
    for line in cleaned.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with(BEGIN_PREFIX) {
            in_handoff = true;
            continue;
        }
        if trimmed == END_MARKER || trimmed.starts_with("--- FDAI_PRIVILEGED_HANDOFF_END (") {
            in_handoff = false;
            continue;
        }
        if in_handoff || trimmed.is_empty() {
            continue;
        }
        lines.push(trimmed);
    }

    let stage_start = lines
        .iter()
        .rposition(|l| l.starts_with("FDAI_STAGE_START="))
        .unwrap_or(0);
    let scan_slice = if stage_start > 0 { &lines[stage_start..] } else { &lines[..] };

    let mut picked: Vec<String> = Vec::new();
    let collect_from = |slice: &[&str], out: &mut Vec<String>| {
        let mut follow_left = 0usize;
        let mut idx = 0usize;
        while idx < slice.len() {
            let line = slice[idx];
            let lower = line.to_ascii_lowercase();
            if is_primary_error_line(&lower) {
                if line.ends_with('{') && idx + 1 < slice.len() {
                    let mut buf = String::from("{");
                    let mut depth = 1i32;
                    let mut j = idx + 1;
                    while j < slice.len() && depth > 0 && buf.len() < 1200 {
                        let part = slice[j];
                        for ch in part.chars() {
                            if ch == '{' { depth += 1; } else if ch == '}' { depth -= 1; }
                        }
                        if !buf.ends_with('{') && !part.starts_with('}') {
                            buf.push(' ');
                        }
                        buf.push_str(part);
                        j += 1;
                    }
                    let prefix = line.trim_end_matches('{');
                    let merged = format!("{prefix}{buf}");
                    if !out.iter().any(|p| p == &merged) {
                        out.push(merged);
                    }
                    idx = j;
                    follow_left = 1;
                    if out.len() >= MAX_LINES { break; }
                    continue;
                }
                follow_left = 2;
                if !out.iter().any(|p| p == line) {
                    out.push(line.to_string());
                }
            } else if follow_left > 0 && is_error_context_line(&lower) {
                follow_left -= 1;
                if !out.iter().any(|p| p == line) {
                    out.push(line.to_string());
                }
            } else {
                follow_left = 0;
            }
            if out.len() >= MAX_LINES {
                break;
            }
            idx += 1;
        }
    };
    collect_from(scan_slice, &mut picked);
    if picked.is_empty() && stage_start > 0 {
        collect_from(&lines, &mut picked);
    }
    if picked.is_empty() {
        for line in lines.iter().rev() {
            let lower = line.to_ascii_lowercase();
            if !lower.contains("rbac verified:")
                && (lower.starts_with("error:") || lower.contains("failed:") || lower.contains("denied"))
                && !picked.iter().any(|p| p == *line)
            {
                picked.push((*line).to_string());
                if picked.len() >= 2 {
                    break;
                }
            }
        }
        picked.reverse();
    }
    if picked.is_empty() {
        return None;
    }
    Some(picked.join("\n"))
}

/// Azure refuses every public IP in some subscriptions until a feature is registered there.
pub(crate) fn public_ip_feature_failure(
    log_text: &str,
    error_detail: Option<String>,
    handoff_commands: Option<String>,
) -> crate::hub_bootstrap_exec::FailureClassification {
    // Azure names the subscription in the error, also when a service and not the installer made the address.
    let subscription = log_text
        .lines()
        .filter(|line| line.contains("AllowBringYourOwnPublicIpAddress"))
        .filter_map(|line| line.split("/subscriptions/").nth(1)?.get(..36))
        .find(|id| id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        .map(|id| format!(" --subscription \"{id}\""))
        .unwrap_or_default();
    let feature = "--namespace Microsoft.Network --name AllowBringYourOwnPublicIpAddress";
    let commands = format!(
        "az feature register {feature}{subscription}\naz feature show {feature}{subscription} --query properties.state -o tsv\naz provider register --namespace Microsoft.Network{subscription} --wait"
    );
    crate::hub_bootstrap_exec::FailureClassification {
        category: String::from("public_ip_feature_missing"),
        retryable: true,
        is_handoff: true,
        remediation: String::from("The outbound path NAT gateway creates one public IP, and Azure does not let this subscription create one. To install without a public IP, go back to Step 2 and choose Hub route (UDR): you can skip the commands below. Only to keep the NAT gateway, run them, repeat the second one until it prints Registered, then continue. If it stays Pending, open an Azure support request."),
        remediation_ko: String::from("아웃바운드 경로로 선택한 NAT 게이트웨이는 공인 IP를 1개 만드는데, Azure가 이 구독에서 공인 IP 생성을 허용하지 않습니다. 공인 IP 없이 설치하려면 2단계로 돌아가 '허브 경유(UDR)'를 선택하세요. 이때 아래 명령은 필요 없습니다. NAT 게이트웨이를 계속 쓸 때만 아래 명령을 실행하고, 두 번째 명령이 Registered를 출력할 때까지 반복한 뒤 계속 진행하세요. Pending에서 바뀌지 않으면 Azure 지원 요청을 여세요."),
        error_detail,
        handoff_role: Some(String::from("Azure Subscription Contributor or Owner (subscription scope)")),
        handoff_role_ko: Some(String::from("Azure 구독 Contributor 또는 Owner (구독 범위)")),
        handoff_commands: handoff_commands.or(Some(commands)),
        ..Default::default()
    }
}

/// Whether Azure finished the registration that lets the subscription create public IPs.
fn evaluate_public_ip_feature(feature: Option<&serde_json::Value>) -> crate::hub_bootstrap_permissions::HandoffVerificationResult {
    let state = feature.and_then(|f| f.pointer("/properties/state")).and_then(serde_json::Value::as_str).unwrap_or("Unknown");
    let verified = state.eq_ignore_ascii_case("Registered");
    let (summary, summary_ko) = if verified {
        (String::from("The feature is registered."), String::from("기능이 등록되었습니다."))
    } else {
        (
            format!("Azure reports '{state}' for the feature. Wait until it reports Registered, then check again."),
            format!("Azure가 알려 준 기능 상태는 '{state}'입니다. Registered가 될 때까지 기다린 뒤 다시 확인하세요."),
        )
    };
    crate::hub_bootstrap_permissions::HandoffVerificationResult {
        checked_at: crate::hub_state::format_unix_rfc3339(crate::hub_state::now_unix_secs()),
        category: String::from("public_ip_feature_missing"),
        verified,
        required_total: 1,
        required_verified: usize::from(verified),
        optional_total: 0,
        optional_verified: 0,
        items: vec![crate::hub_bootstrap_permissions::HandoffCheckItem {
            label: String::from("Microsoft.Network/AllowBringYourOwnPublicIpAddress"),
            required: true,
            verified,
            detail: String::from(state),
        }],
        summary,
        summary_ko,
    }
}

pub(crate) async fn verify_public_ip_feature(subscription_id: Option<&str>) -> crate::hub_bootstrap_permissions::HandoffVerificationResult {
    let mut args = vec![
        "feature", "show", "--namespace", "Microsoft.Network", "--name", "AllowBringYourOwnPublicIpAddress", "-o", "json",
    ];
    if let Some(sub) = subscription_id {
        args.extend(["--subscription", sub]);
    }
    evaluate_public_ip_feature(crate::hub_bootstrap_permissions::run_az_json(&args).await.as_ref())
}

#[cfg(test)]
#[test]
fn the_public_ip_feature_counts_only_when_azure_registered_it() {
    let answer = |state: &str| serde_json::json!({"properties": {"state": state}});
    assert!(evaluate_public_ip_feature(Some(&answer("Registered"))).verified);
    for other in [Some(answer("Pending")), Some(answer("Registering")), None] {
        let result = evaluate_public_ip_feature(other.as_ref());
        assert!(!result.verified && result.required_verified == 0);
    }
}

/// Causes that the error names itself. General words such as "aadsts" or "forbidden" in the same line
/// would send the operator to the wrong person.
pub(crate) fn classify_named_cause(lower: &str) -> Option<(&'static str, bool, &'static str, &'static str)> {
    if lower.contains("aadsts7000215") || lower.contains("aadsts7000222") {
        return Some((
            "entra_client_secret_invalid",
            true,
            "Entra refused the client secret of the Console app: it is wrong or expired. Create a new secret for the app, save only its value (no warning lines) in `~/.fdai/entra-client-secret`, then click Resume. You do not need to sign in to Azure CLI again.",
            "Entra가 콘솔 앱의 클라이언트 시크릿을 거부했습니다. 값이 틀렸거나 만료되었습니다. 앱에 새 시크릿을 만들고, 경고 문장 없이 그 값만 `~/.fdai/entra-client-secret` 파일에 저장한 뒤 '작업 재개'를 누르세요. Azure CLI에 다시 로그인할 필요는 없습니다.",
        ));
    }
    if lower.contains("aadsts50011") {
        return Some((
            "entra_redirect_not_ready",
            true,
            "Entra does not know the sign-in address of the Console yet. A new address can take a few minutes to appear. Wait, then click Resume. If it stays, add the address in the error detail to the redirect URIs of the app.",
            "Entra에 콘솔 로그인 주소가 아직 등록되지 않았습니다. 새 주소는 반영에 몇 분이 걸릴 수 있습니다. 잠시 뒤 '작업 재개'를 누르세요. 계속되면 아래 오류 원문의 주소를 앱의 리디렉션 URI에 추가하세요.",
        ));
    }
    // Azure starts no container in an environment whose outbound traffic is blocked.
    if lower.contains("webhookvalidationtimeout")
        || lower.contains("so azure cannot start containers there")
        || (lower.contains("authentication with azure key vault failed") && lower.contains("unable to resolve an endpoint"))
    {
        return Some((
            "outbound_blocked",
            true,
            "Azure could not start a container because outbound traffic from the FDAI VNet is blocked. Return to the network test: it shows each blocked address and the details for your network team. After they allow the addresses, click Resume. Finished stages and created resources are kept.",
            "FDAI VNet의 아웃바운드가 막혀 있어 Azure가 컨테이너를 시작하지 못했습니다. 네트워크 테스트를 다시 실행하면 막힌 주소와 네트워크 담당자에게 전달할 상세 내용이 나옵니다. 방화벽에서 주소를 허용한 뒤 '작업 재개'를 누르세요. 끝난 단계와 만들어진 자원은 그대로 유지됩니다.",
        ));
    }
    if lower.contains("lost its fdai side") {
        return Some((
            "hub_peering_dead",
            true,
            "The peering on the hub VNet lost its other side, and Azure cannot connect it again. An administrator of the hub deletes it with the command in the error detail. Then click Resume: the installation creates both sides again.",
            "허브 VNet의 피어링이 반대쪽을 잃어 Azure가 다시 연결할 수 없습니다. 허브 관리자가 아래 오류 원문의 명령으로 지운 뒤 '작업 재개'를 누르세요. 설치 프로그램이 양쪽을 다시 만듭니다.",
        ));
    }
    if lower.contains("policydefinitions/read") || lower.contains("policysetdefinitions/read") {
        return Some((
            "policy_read_denied",
            true,
            "This account cannot read the Azure Policy that stopped the installation. Ask the policy administrator which tags, values or settings it requires, enter them in Step 2, then click Resume.",
            "설치를 막은 Azure Policy의 내용을 이 계정으로 읽을 수 없습니다. 정책 관리자에게 필요한 태그, 허용 값, 설정을 확인해 2단계에 입력한 뒤 '작업 재개'를 누르세요.",
        ));
    }
    if lower.contains("non-recalled release matched version") || lower.contains("has no prebuilt oci container registry")
        || lower.contains("source build requires a full fdai repository checkout") {
        return Some((
            "release_not_installable",
            false,
            "Release Hub has no container images for this version. Return to Step 2 and choose another version from the list.",
            "Release Hub에 이 버전의 컨테이너 이미지가 없습니다. 2단계로 돌아가 목록에서 다른 버전을 선택하세요.",
        ));
    }
    None
}

pub(crate) fn classify_db_readiness_or_migration_failure(
    lower: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    if lower.contains("aca postgresql migration job did not succeed")
        || lower.contains("aks private postgresql migration job failed")
        || lower.contains("the database system is starting up")
        || lower.contains("private managed postgresql vnet migration job did not succeed")
        || (lower.contains("self-hosted postgresql container app")
            && (lower.contains("did not reach a ready revision") || lower.contains("failed provisioning")))
        || lower.contains("did not respond to pg_isready")
    {
        Some((
            "database_readiness_or_migration",
            "PostgreSQL did not become ready or the ACA migration job failed (see the Container App revision status and logs above). Verify PostgreSQL readiness, volume mount, and network reachability, then resume safely.",
            "PostgreSQL이 준비 상태에 도달하지 못했거나 ACA 마이그레이션 작업이 실패했습니다(위 Container App 리비전 상태 및 로그 참고). PostgreSQL 기동 상태, 스토리지 마운트, 네트워크 연결을 확인한 뒤 안전하게 작업을 재개하세요.",
        ))
    } else {
        None
    }
}
