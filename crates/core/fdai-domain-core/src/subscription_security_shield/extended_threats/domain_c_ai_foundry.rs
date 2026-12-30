// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain C: Azure OpenAI, AI Foundry & LLMjacking Detectors (`DET-023`..`DET-033`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_u64, is_in_list_ci, make_finding, ExtendedTelemetryBundle,
    ExtendedThreatDomain, ExtendedThreatFinding,
};

const DOM: ExtendedThreatDomain = ExtendedThreatDomain::DomainCAiFoundry;
const DAY_MS: i64 = 24 * 3_600 * 1_000;

#[must_use]
pub fn evaluate_domain_c(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_023_batch_finetune(bundle, &mut out);
    detect_det_024_secondary_key2(bundle, &mut out);
    detect_det_025_foundry_listsecrets(bundle, &mut out);
    detect_det_026_soft_deleted_restore(bundle, &mut out);
    detect_det_027_multiregion_ptu(bundle, &mut out);
    detect_det_028_ai_search_rag_exfil(bundle, &mut out);
    detect_det_029_rai_policy_weaken(bundle, &mut out);
    detect_det_030_aml_public_datastore(bundle, &mut out);
    detect_det_031_model_artifact_rce(bundle, &mut out);
    detect_det_032_assistant_cross_tenant(bundle, &mut out);
    detect_det_033_apim_static_proxy(bundle, &mut out);
    out
}

fn detect_det_023_batch_finetune(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "aoai_batch_or_finetune_job" {
            let tokens = attr_u64(&ev.attributes, "estimated_tokens").unwrap_or(0);
            let export = attr_bool(&ev.attributes, "weight_export_requested");
            if tokens >= 1_000_000 || export {
                out.push(make_finding("DET-023", DOM, AttackPathSeverity::Critical, &["T1496"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "AOAI Batch/Fine-Tuning async billing burst or weight export", "Azure OpenAI Batch/Fine-Tuning 비동기 과금 폭주 또는 가중치 추출 징후가 탐지되었습니다.", vec![format!("tokens={tokens}"), format!("export={export}")]));
            }
        }
    }
}

fn detect_det_024_secondary_key2(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut listed = BTreeSet::new();
    let (mut rot1, mut rot2) = (BTreeSet::new(), BTreeSet::new());
    for a in &b.arm_activities {
        if a.operation.to_ascii_lowercase().contains("cognitiveservices/accounts/listkeys") {
            listed.insert(a.resource_id.to_ascii_lowercase());
        }
    }
    for ev in &b.runtime_events {
        if ev.event_type == "ai_key_regenerated" {
            let r = ev.target_resource.to_ascii_lowercase();
            match attr(&ev.attributes, "key_slot").to_ascii_lowercase().as_str() {
                "key1" => { rot1.insert(r); }
                "key2" => { rot2.insert(r); }
                _ => {}
            }
        }
    }
    for res in listed {
        if rot1.contains(&res) && !rot2.contains(&res) {
            out.push(make_finding("DET-024", DOM, AttackPathSeverity::High, &["T1552.001"], "key-rotation-gap", &res, "", b.now_ms, None, false, "Secondary AI API key (key2) unrotated after listKeys and key1 rotation", "listKeys 이후 key1만 회전되고 보조 키(key2)가 미회전 상태로 잔존하고 있습니다.", vec![format!("resource={res}")]));
        }
    }
}

fn detect_det_025_foundry_listsecrets(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut calls: BTreeMap<String, Vec<(i64, String, String)>> = BTreeMap::new();
    for a in &b.arm_activities {
        let op = a.operation.to_ascii_lowercase();
        if op.contains("connections/listsecrets") && (op.contains("machinelearning") || op.contains("cognitiveservices")) {
            calls.entry(a.caller.to_ascii_lowercase()).or_default().push((a.timestamp_ms, a.resource_id.clone(), a.subscription_id.clone()));
        }
    }
    for (actor, rows) in calls {
        if rows.len() >= 3 {
            out.push(make_finding("DET-025", DOM, AttackPathSeverity::Critical, &["T1552.001"], actor, &rows[0].1, &rows[0].2, rows[0].0, Some(rows[rows.len() - 1].0), false, "Bulk AI Foundry connections/listSecrets harvesting", "단일 주체가 AI Foundry 연결 자격증명을 연속 일괄 추출했습니다.", vec![format!("count={}", rows.len())]));
        }
    }
}

fn detect_det_026_soft_deleted_restore(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "ai_soft_deleted_restore" && attr_u64(&ev.attributes, "hours_since_delete").unwrap_or(0) <= 48 {
            out.push(make_finding("DET-026", DOM, AttackPathSeverity::Critical, &["T1098"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Soft-deleted Cognitive Services AI account restored within 48h", "삭제 격리된 AI 리소스가 48시간 이내 restore=true로 무단 복원되었습니다.", vec![format!("resource={}", ev.target_resource)]));
        }
    }
}

fn detect_det_027_multiregion_ptu(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut by_actor: BTreeMap<String, Vec<(i64, String, String)>> = BTreeMap::new();
    for ev in &b.runtime_events {
        let sku = attr(&ev.attributes, "sku_name").to_ascii_lowercase();
        if ev.event_type == "ai_model_deployment_quota" && (sku.contains("ptu") || sku.contains("provisioned") || sku.contains("globalstandard")) {
            by_actor.entry(ev.actor.to_ascii_lowercase()).or_default().push((ev.timestamp_ms, attr(&ev.attributes, "region").to_ascii_lowercase(), ev.subscription_id.clone()));
        }
    }
    for (actor, mut rows) in by_actor {
        rows.sort_by_key(|r| r.0);
        let mut left = 0usize;
        for right in 0..rows.len() {
            while rows[right].0 - rows[left].0 > DAY_MS { left += 1; }
            let regs: BTreeSet<&str> = rows[left..=right].iter().map(|r| r.1.as_str()).filter(|s| !s.is_empty()).collect();
            if regs.len() >= 3 {
                out.push(make_finding("DET-027", DOM, AttackPathSeverity::Critical, &["T1496"], actor.clone(), format!("regions:{}", regs.len()), &rows[right].2, rows[left].0, Some(rows[right].0), false, "Multi-region PTU/GlobalStandard quota arbitrage within 24h", "24시간 내 3개 이상 리전에 PTU/Global Standard 쿼터 분산 생성이 탐지되었습니다.", regs.into_iter().map(str::to_string).collect()));
                break;
            }
        }
    }
}

fn detect_det_028_ai_search_rag_exfil(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "ai_search_rag_exfil" && attr_bool(&ev.attributes, "sensitive_datasource_added") && attr_u64(&ev.attributes, "external_query_volume").unwrap_or(0) >= 500 {
            out.push(make_finding("DET-028", DOM, AttackPathSeverity::Critical, &["AML.T0025"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Azure AI Search MI datasource expanded for indirect RAG exfiltration", "AI Search 인덱서(MI) 민감 저장소 확장 후 외부 대량 RAG 검색 유출이 탐지되었습니다.", vec![format!("queries={}", attr(&ev.attributes, "external_query_volume"))]));
        }
    }
}

fn detect_det_029_rai_policy_weaken(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "ai_rai_policy_write" && (attr_bool(&ev.attributes, "prompt_shield_disabled") || attr_bool(&ev.attributes, "severity_threshold_lowered")) {
            out.push(make_finding("DET-029", DOM, AttackPathSeverity::High, &["AML.T0054"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Content Safety / Prompt Shield raiPolicies weakened or disabled", "Content Safety/Prompt Shield(raiPolicies) 차단 임계치가 완화·비활성화되었습니다.", vec![format!("resource={}", ev.target_resource)]));
        }
    }
}

fn detect_det_030_aml_public_datastore(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &b.resource_snapshots {
        if snap.resource_type.eq_ignore_ascii_case("Microsoft.MachineLearningServices/workspaces/computes")
            && attr_bool(&snap.properties, "enableNodePublicIp")
            && attr_bool(&snap.properties, "datastore_list_secrets_observed")
        {
            out.push(make_finding("DET-030", DOM, AttackPathSeverity::Critical, &["T1552.001"], "aml-compute", &snap.resource_id, &snap.subscription_id, b.now_ms, None, false, "Public Azure ML compute paired with Datastore listSecrets dump", "공용 IP가 노출된 Azure ML 컴퓨트에서 Datastore 시크릿 덤프가 관측되었습니다.", vec![format!("compute={}", snap.resource_id)]));
        }
    }
}

fn detect_det_031_model_artifact_rce(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "ml_model_endpoint_anomaly"
            && !is_in_list_ci(&b.approved_registries, attr(&ev.attributes, "model_registry"))
            && (attr_bool(&ev.attributes, "imds_access_attempted") || attr_bool(&ev.attributes, "unexpected_outbound_c2"))
        {
            out.push(make_finding("DET-031", DOM, AttackPathSeverity::Critical, &["AML.T0010"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Unapproved model artifact triggered inference container IMDS/C2 RCE", "비승인 모델 아티팩트 로딩 후 추론 컨테이너에서 IMDS/C2 RCE 징후가 탐지되었습니다.", vec![format!("registry={}", attr(&ev.attributes, "model_registry"))]));
        }
    }
}

fn detect_det_032_assistant_cross_tenant(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in &b.runtime_events {
        if ev.event_type == "ai_assistant_vector_access" && attr_bool(&ev.attributes, "cross_context_id_mismatch") {
            out.push(make_finding("DET-032", DOM, AttackPathSeverity::High, &["AML.T0025"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Cross-context AI Foundry Assistant Thread or Vector Store ID access", "상이한 사용자·테넌트 컨텍스트에서 Assistant Thread/Vector Store 교차 열람이 감지되었습니다.", vec![format!("id={}", ev.target_resource)]));
        }
    }
}

fn detect_det_033_apim_static_proxy(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &b.resource_snapshots {
        if snap.resource_type.eq_ignore_ascii_case("Microsoft.ApiManagement/service/apis")
            && attr_bool(&snap.properties, "targets_disable_local_auth_aoai")
            && attr_bool(&snap.properties, "exposes_static_subscription_key")
        {
            out.push(make_finding("DET-033", DOM, AttackPathSeverity::High, &["T1562"], "apim-proxy", &snap.resource_id, &snap.subscription_id, b.now_ms, None, false, "APIM static-key proxy bypasses AOAI disableLocalAuth=true", "disableLocalAuth=true AOAI 앞단에 정적 구독키 APIM 프록시가 우회 배치되었습니다.", vec![format!("api={}", snap.resource_id)]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_security_shield::ArmActivityRecord;
    use crate::subscription_security_shield::extended_threats::types::{ExtendedResourceSnapshot, ExtendedRuntimeEvent};

    fn ev(t: &str, target: &str, ts: i64, pairs: &[(&str, &str)]) -> ExtendedRuntimeEvent {
        let mut attributes = BTreeMap::new();
        for (k, v) in pairs { attributes.insert((*k).to_string(), (*v).to_string()); }
        ExtendedRuntimeEvent { event_type: t.to_string(), actor: "u@example.invalid".to_string(), target_resource: target.to_string(), timestamp_ms: ts, attributes, ..Default::default() }
    }

    fn snap(rt: &str, id: &str, pairs: &[(&str, &str)]) -> ExtendedResourceSnapshot {
        let mut properties = BTreeMap::new();
        for (k, v) in pairs { properties.insert((*k).to_string(), (*v).to_string()); }
        ExtendedResourceSnapshot { resource_type: rt.to_string(), resource_id: id.to_string(), properties, ..Default::default() }
    }

    #[test]
    fn domain_c_fires_all_11_detectors_and_stays_clean_on_empty() {
        assert!(evaluate_domain_c(&ExtendedTelemetryBundle::default()).is_empty());
        let base = 1_760_000_000_000_i64;
        let b = ExtendedTelemetryBundle {
            now_ms: base + 10_000,
            arm_activities: vec![
                ArmActivityRecord { timestamp_ms: base, caller: "u@example.invalid".to_string(), operation: "Microsoft.CognitiveServices/accounts/listKeys/action".to_string(), resource_id: "aoai-24".to_string(), ..Default::default() },
                ArmActivityRecord { timestamp_ms: base, caller: "u@example.invalid".to_string(), operation: "Microsoft.MachineLearningServices/workspaces/connections/listsecrets/action".to_string(), resource_id: "c1".to_string(), ..Default::default() },
                ArmActivityRecord { timestamp_ms: base + 1000, caller: "u@example.invalid".to_string(), operation: "Microsoft.MachineLearningServices/workspaces/connections/listsecrets/action".to_string(), resource_id: "c2".to_string(), ..Default::default() },
                ArmActivityRecord { timestamp_ms: base + 2000, caller: "u@example.invalid".to_string(), operation: "Microsoft.MachineLearningServices/workspaces/connections/listsecrets/action".to_string(), resource_id: "c3".to_string(), ..Default::default() },
            ],
            resource_snapshots: vec![
                snap("Microsoft.MachineLearningServices/workspaces/computes", "aml-30", &[("enableNodePublicIp", "true"), ("datastore_list_secrets_observed", "true")]),
                snap("Microsoft.ApiManagement/service/apis", "apim-33", &[("targets_disable_local_auth_aoai", "true"), ("exposes_static_subscription_key", "true")]),
            ],
            runtime_events: vec![
                ev("aoai_batch_or_finetune_job", "aoai-23", base, &[("estimated_tokens", "2000000")]),
                ev("ai_key_regenerated", "aoai-24", base + 5000, &[("key_slot", "key1")]),
                ev("ai_soft_deleted_restore", "aoai-26", base, &[("hours_since_delete", "6")]),
                ev("ai_model_deployment_quota", "d1", base, &[("sku_name", "GlobalStandard"), ("region", "eastus")]),
                ev("ai_model_deployment_quota", "d2", base + 60_000, &[("sku_name", "GlobalStandard"), ("region", "westus")]),
                ev("ai_model_deployment_quota", "d3", base + 120_000, &[("sku_name", "ProvisionedManaged"), ("region", "swedencentral")]),
                ev("ai_search_rag_exfil", "srch-28", base, &[("sensitive_datasource_added", "true"), ("external_query_volume", "800")]),
                ev("ai_rai_policy_write", "rai-29", base, &[("prompt_shield_disabled", "true")]),
                ev("ml_model_endpoint_anomaly", "ep-31", base, &[("model_registry", "untrusted.invalid"), ("imds_access_attempted", "true")]),
                ev("ai_assistant_vector_access", "vs-32", base, &[("cross_context_id_mismatch", "true")]),
            ],
            ..Default::default()
        };
        let ids: BTreeSet<String> = evaluate_domain_c(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 23..=33 {
            assert!(ids.contains(&format!("DET-{n:03}")), "missing DET-{n:03}");
        }
    }
}
