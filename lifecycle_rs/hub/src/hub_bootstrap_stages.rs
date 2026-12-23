//! Canonical deployment stage catalog, checkpoint parsing, and streaming execution for Bootstrap.

use super::{redact_log_secrets, ExecCommandSpec};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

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
        if find_deploy_stage(install_target, cur).is_some() && !is_done(cur) {
            return Some(cur.to_string());
        }
    }
    let mut last_started: Option<String> = None;
    let mut done_set = std::collections::HashSet::new();
    for line in log_tail.lines() {
        match parse_stage_marker(line) {
            Some(StageProgressEvent::Started(id)) => last_started = Some(id),
            Some(StageProgressEvent::Completed(id))
            | Some(StageProgressEvent::Skipped(id))
            | Some(StageProgressEvent::Repaired(id)) => {
                done_set.insert(id);
            }
            None => {}
        }
    }
    if let Some(st) = last_started {
        if find_deploy_stage(install_target, &st).is_some() && !done_set.contains(&st) && !is_done(&st) {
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

pub async fn run_exec_spec_streaming<F>(
    spec: &ExecCommandSpec,
    timeout_secs: u64,
    serial: Option<String>,
    on_stage: F,
) -> (i32, String, Option<String>)
where
    F: Fn(StageProgressEvent) + Send + Sync + 'static,
{
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};

    let mut cmd = Command::new(&spec.script_path);
    cmd.env("AZURE_EXTENSION_USE_DYNAMIC_INSTALL", "yes_without_prompt");
    if serial.is_some() {
        if spec.dry_run {
            return (
                1,
                "Customer enrollment requires live approval.".into(),
                Some("enrollment_requires_live".into()),
            );
        }
        let Ok(helper) = std::env::current_exe() else {
            return (
                1,
                "Customer enrollment helper unavailable.".into(),
                Some("enrollment_helper_unavailable".into()),
            );
        };
        cmd.env("FDAI_ENROLLMENT_HELPER", helper);
    }
    cmd.args(&spec.argv)
        .stdin(if serial.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = {
        let mut attempt = 0u8;
        loop {
            match cmd.spawn() {
                Ok(c) => break c,
                Err(err) if err.raw_os_error() == Some(26) && attempt < 6 => {
                    attempt = attempt.saturating_add(1);
                    tokio::time::sleep(Duration::from_millis(15)).await;
                }
                Err(err) => {
                    return (
                        127,
                        redact_log_secrets(&format!("failed_to_spawn_executor: {err}")),
                        Some(String::from("executor_spawn_failed")),
                    );
                }
            }
        }
    };

    if let Some(serial_val) = serial.as_deref() {
        let Some(mut input) = child.stdin.take() else {
            return (
                1,
                "Customer enrollment input unavailable.".into(),
                Some("enrollment_input_unavailable".into()),
            );
        };
        match tokio::time::timeout(Duration::from_secs(2), input.write_all(serial_val.as_bytes()))
            .await
        {
            Ok(Ok(())) => {}
            _ => {
                return (
                    1,
                    "Could not deliver the private installation serial.".into(),
                    Some("enrollment_input_failed".into()),
                );
            }
        }
        drop(input);
    }

    let combined = Arc::new(Mutex::new(String::new()));
    let on_stage = Arc::new(on_stage);

    let stdout_task = child.stdout.take().map(|out| {
        let buf = Arc::clone(&combined);
        let cb = Arc::clone(&on_stage);
        tokio::spawn(async move {
            let mut reader = BufReader::new(out);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if let Some(ev) = parse_stage_marker(&line) {
                            cb(ev);
                        }
                        if let Ok(mut guard) = buf.lock() {
                            guard.push_str(&line);
                        }
                    }
                }
            }
        })
    });

    let stderr_task = child.stderr.take().map(|err_io| {
        let buf = Arc::clone(&combined);
        let cb = Arc::clone(&on_stage);
        tokio::spawn(async move {
            let mut reader = BufReader::new(err_io);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if let Some(ev) = parse_stage_marker(&line) {
                            cb(ev);
                        }
                        if let Ok(mut guard) = buf.lock() {
                            guard.push_str(&line);
                        }
                    }
                }
            }
        })
    });

    let dur = Duration::from_secs(timeout_secs.clamp(5, 3600));
    let wait_res = tokio::time::timeout(dur, child.wait()).await;
    match wait_res {
        Ok(Ok(status)) => {
            if let Some(t) = stdout_task {
                let _ = t.await;
            }
            if let Some(t) = stderr_task {
                let _ = t.await;
            }
            let code = status.code().unwrap_or(1);
            let mut raw = combined.lock().map(|g| g.clone()).unwrap_or_default();
            if let Some(serial_val) = serial.as_deref() {
                raw = raw
                    .replace(serial_val, "[redacted]")
                    .replace(&serial_val.to_ascii_lowercase(), "[redacted]");
            }
            let sanitized = redact_log_secrets(&raw);
            let err_code = if code == 0 {
                None
            } else {
                Some(format!("executor_exit_{code}"))
            };
            (code, sanitized, err_code)
        }
        Ok(Err(err)) => {
            if let Some(t) = stdout_task {
                t.abort();
            }
            if let Some(t) = stderr_task {
                t.abort();
            }
            (
                1,
                redact_log_secrets(&format!("executor_wait_failed: {err}")),
                Some(String::from("executor_wait_failed")),
            )
        }
        Err(_) => {
            let _ = child.start_kill();
            if let Some(t) = stdout_task {
                t.abort();
            }
            if let Some(t) = stderr_task {
                t.abort();
            }
            let mut partial = combined.lock().map(|g| g.clone()).unwrap_or_default();
            if let Some(serial_val) = serial.as_deref() {
                partial = partial
                    .replace(serial_val, "[redacted]")
                    .replace(&serial_val.to_ascii_lowercase(), "[redacted]");
            }
            if !partial.is_empty() && !partial.ends_with('\n') {
                partial.push('\n');
            }
            partial.push_str(
                "Bootstrap execution exceeded bounded wall-clock timeout and was terminated.",
            );
            (
                124,
                redact_log_secrets(&partial),
                Some(String::from("executor_timeout")),
            )
        }
    }
}
