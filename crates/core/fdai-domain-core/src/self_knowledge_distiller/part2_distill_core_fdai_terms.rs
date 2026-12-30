// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_distill_core_fdai_terms` split from `self_knowledge_distiller`.

#[allow(unused_imports)]
use super::*;


/// Core canonical FDAI acronyms/concepts grounded in live repository documents.
pub(super) fn distill_core_fdai_terms(workspace_root: &Path) -> Vec<ProductKnowledgeAtom> {
    let mut atoms = Vec::new();
    let constitution_rel = "docs/roadmap/architecture/fdai-constitution.md";
    let constitution_text = read_bounded_utf8(&workspace_root.join(constitution_rel));
    let constitution_hash = constitution_text
        .as_deref()
        .map_or_else(|| "missing".to_string(), content_hash_hex);

    if constitution_text.is_some() {
        atoms.push(ProductKnowledgeAtom {
            atom_id: "concept.trust-tiers".to_string(),
            kind: "ArchitectureComponent".to_string(),
            canonical_name_en: "T0 / T1 / T2 Deterministic-First Trust Tiers".to_string(),
            canonical_name_ko: "T0 / T1 / T2 신뢰 계층 (Deterministic-First Routing)".to_string(),
            acronyms: vec![
                "T0".to_string(),
                "T1".to_string(),
                "T2".to_string(),
                "Deterministic-first".to_string(),
            ],
            question_aliases: vec![
                "T0 T1 T2가 뭐야?".to_string(),
                "T0/T1/T2 차이가 뭐야?".to_string(),
                "신뢰 계층 설명해줘".to_string(),
                "What are T0, T1, and T2 in FDAI?".to_string(),
                "How does FDAI enforce deterministic-first reasoning?".to_string(),
                "deterministic-first reasoning".to_string(),
            ],
            disambiguation_not: vec!["telecom T1/T2 lines".to_string()],
            one_line_summary_ko: "반복 가능한 운영 판단은 T0(규칙/정책)와 T1(규칙 기반 모델/그래프)로 우선 해결하고, 잔여 모호성만 검증·승인 게이트가 붙은 T2(LLM 추론)로 라우팅하는 FDAI 핵심 추론 계층입니다.".to_string(),
            one_line_summary_en: "FDAI's deterministic-first reasoning tiers: T0 rules/policies, T1 deterministic analytical models, and T2 verifier-checked LLM reasoning only for residual ambiguity.".to_string(),
            core_definition_ko: "FDAI는 **규칙 우선(Deterministic-first)** 원칙에 따라 의사결정과 응답을 세 계층으로 분리합니다. **T0**는 OPA/Rego 규칙·정책 및 검증된 정형 카탈로그(0ms, $0)로 즉시 판정하고, **T1**은 온톨로지 그래프·시계열·인과 분석 모델로 규칙 기반 진단을 수행하며, **T2**는 잔여 모호성이 남을 때만 근거 팩·품질 검증기·리스크/승인 게이트 아래에서 LLM 추론을 사용합니다.".to_string(),
            core_definition_en: "FDAI separates operational reasoning into T0 (deterministic rules/policies and compiled catalogs), T1 (deterministic graph and analytical models), and T2 (grounded, verifier-checked, risk- and approval-gated LLM reasoning for residual ambiguity only).".to_string(),
            logic_steps_ko: vec![
                "T0: OPA/Rego 정책 평가 및 정형 카탈로그/고속 경로로 100% 재현 가능한 판정".to_string(),
                "T1: 온톨로지 계통·인과 사슬·이상 탐지 모델 기반 규칙 분석".to_string(),
                "T2: 근거 팩 + 근거 대조 검증기 + 승인 게이트 통제 하의 잔여 모호성 추론".to_string(),
            ],
            logic_steps_en: vec![
                "T0: Deterministic OPA/Rego policy evaluation and compiled fast paths".to_string(),
                "T1: Deterministic ontology graph and causal/analytical models".to_string(),
                "T2: Verifier-checked, approval-gated LLM reasoning for residual ambiguity".to_string(),
            ],
            grammar_facts_ko: Vec::new(),
            grammar_facts_en: Vec::new(),
            boundaries_ko: vec![
                "T0/T1/T2는 런타임 추론 계층이며, 어느 계층도 단독으로 사람 승인 없는 위험 실행 권한을 부여하지 않습니다.".to_string(),
            ],
            boundaries_en: vec![
                "None of T0, T1, or T2 bypasses human approval or the seven execution safeguards.".to_string(),
            ],
            status: "implemented".to_string(),
            owner: "TrustRouter · QualityGate".to_string(),
            related_atoms: vec!["sys.semantic-routing".to_string(), "behavior.architecture.trust-tier-routing".to_string()],
            sources: vec![KnowledgeSourceRef {
                source_kind: "doc".to_string(),
                authority_role: "design".to_string(),
                path: constitution_rel.to_string(),
                symbol: "FDAI Constitution - Deterministic-first".to_string(),
                line_start: 1,
                line_end: 40,
                content_hash: constitution_hash.clone(),
            }],
            execution_authority: false,
            is_tenant_observation: false,
        });

        atoms.push(ProductKnowledgeAtom {
            atom_id: "concept.hil".to_string(),
            kind: "PolicyInvariant".to_string(),
            canonical_name_en: "Human-in-the-Loop (HIL) & Seven Safeguards".to_string(),
            canonical_name_ko: "사람 승인 게이트 (HIL · Human-in-the-Loop) 및 7대 안전장치".to_string(),
            acronyms: vec![
                "HIL".to_string(),
                "Safeguards".to_string(),
                "Seven-Safeguards".to_string(),
            ],
            question_aliases: vec![
                "HIL이 뭐야?".to_string(),
                "7대 안전장치가 뭐야?".to_string(),
                "What is HIL in FDAI?".to_string(),
                "What are the seven safeguards required before Thor executes any action?".to_string(),
                "seven safeguards".to_string(),
            ],
            disambiguation_not: vec!["Hardware-in-the-Loop (embedded/automotive testing)".to_string()],
            one_line_summary_ko: "상태 변경 실행 전 명시적 사람 승인(HIL)과 7대 안전장치(중단 조건·검증된 롤백·영향 범위 제한·드라이런·논리 대상 잠금·멱등키·2단계 감사)를 강제하는 안전 자율성 경계입니다.".to_string(),
            one_line_summary_en: "FDAI's Human-in-the-Loop approval gate enforcing explicit human authorization and all seven safeguards before state mutation.".to_string(),
            core_definition_ko: "FDAI에서 **HIL(Human-in-the-Loop)**은 침묵은 결코 권한을 부여하지 않는다는 헌법 원칙 아래, 모든 상태 변경에 명시적 사람 승인과 **7대 안전장치**(중단 조건, 검증된 롤백, 영향 범위 제한, 드라이런 성공, 논리 대상 잠금, 안정 멱등키, 2단계 감사)를 강제하는 승인 경계입니다. 승인자 신원과 실행자 신원은 항상 분리됩니다.".to_string(),
            core_definition_en: "In FDAI, HIL enforces explicit human approval and all seven safeguards (stop condition, tested rollback, blast-radius limit, dry-run, logical-target lock, stable idempotency key, two-phase audit) with distinct approver and executor identities.".to_string(),
            logic_steps_ko: vec![
                "1. 위험도/정책 평가(Forseti, RiskGate) 후 승인 필요 여부 결정".to_string(),
                "2. Var 승인 대기열 등록 및 7대 안전장치 증적 검증".to_string(),
                "3. 별도 실행 주체(Thor/Isolated Executor) 실행 및 독립 재관측 검증(Vidar/Saga)".to_string(),
            ],
            logic_steps_en: vec![
                "1. Risk and policy assessment (Forseti, RiskGate)".to_string(),
                "2. Approval queue registration (Var) with seven safeguards".to_string(),
                "3. Distinct executor execution and independent effect verification".to_string(),
            ],
            grammar_facts_ko: Vec::new(),
            grammar_facts_en: Vec::new(),
            boundaries_ko: vec![
                "자연어 요청이나 지식 검색 결과는 결코 실행 승인(HIL)을 대체할 수 없습니다.".to_string(),
            ],
            boundaries_en: vec![
                "Natural language or retrieved knowledge never substitutes for explicit HIL approval.".to_string(),
            ],
            status: "implemented".to_string(),
            owner: "Var · RiskGate · Thor · Vidar · Saga".to_string(),
            related_atoms: vec!["sys.action-safety".to_string(), "sys.seven-safeguard-execution-boundary".to_string()],
            sources: vec![KnowledgeSourceRef {
                source_kind: "doc".to_string(),
                authority_role: "design".to_string(),
                path: constitution_rel.to_string(),
                symbol: "FDAI Constitution - Safely autonomous".to_string(),
                line_start: 1,
                line_end: 60,
                content_hash: constitution_hash.clone(),
            }],
            execution_authority: false,
            is_tenant_observation: false,
        });

        atoms.push(ProductKnowledgeAtom {
            atom_id: "concept.effect-verification".to_string(),
            kind: "PolicyInvariant".to_string(),
            canonical_name_en: "Vidar Independent Effect Verification & Rollback".to_string(),
            canonical_name_ko: "Vidar 독립 효과 검증 (Effect Verification) 및 복구".to_string(),
            acronyms: vec![
                "Vidar".to_string(),
                "Effect-verified".to_string(),
                "Effect-Verification".to_string(),
            ],
            question_aliases: vec![
                "Vidar의 독립 효과 검증(Effect Verification)은 어떻게 동작하나요?".to_string(),
                "FDAI의 Effect-verified 원칙을 한 문단으로 설명해 줘".to_string(),
                "Effect-verified 원칙".to_string(),
                "Vidar 역할이 뭐야?".to_string(),
                "독립 효과 검증 설명해줘".to_string(),
                "How does Vidar effect verification work?".to_string(),
            ],
            disambiguation_not: Vec::new(),
            one_line_summary_ko: "Thor의 조치 실행 직후 API 성공 응답만 믿지 않고, Vidar가 독립된 권위 관측 소스를 재조회해 실제 의도한 운영 효과가 달성되었는지 검증하고 미충족 시 롤백·에스컬레이션하는 안전 체계입니다.".to_string(),
            one_line_summary_en: "After Thor executes an action, Vidar independently re-observes authoritative telemetry and state rather than trusting API acceptance, triggering rollback or escalation when expected effects are unmet.".to_string(),
            core_definition_ko: "FDAI 헌법 제8원칙(**효과 검증, Effect-verified**)에 따라, 브로커 수락이나 클라우드 API 200 응답은 운영 성공으로 간주하지 않습니다. 실행 주체(Thor)와 권한이 분리된 검증 에이전트 **Vidar**가 독립된 권위 관측 원장을 다시 읽어 실제 상태 전이와 기대 효과를 확인하며, 기대 효과가 검증되지 않거나 중지 조건에 도달하면 사전 검증된 롤백 또는 운영자 에스컬레이션을 발동합니다.".to_string(),
            core_definition_en: "Under FDAI's Effect-verified principle, dispatch or API 200 acceptance is never treated as operational success. Vidar, separated from executor Thor, independently re-reads authoritative observations to verify expected state transitions and triggers tested rollback or human escalation on mismatch.".to_string(),
            logic_steps_ko: vec![
                "1. Thor가 승인된 조치를 멱등성 키와 논리 타깃 잠금 아래 실행하고 1차 감사 기록을 남김".to_string(),
                "2. Vidar가 실행 응답이 아닌 독립된 권위 관측 소스(온톨로지·텔레메트리·상태 전이)를 재조회해 기대 효과 대조".to_string(),
                "3. 효과 충족 시 최종 완료 기록(Saga 2단계 감사), 미충족·이상 시 검증된 롤백 또는 즉시 에스컬레이션 수행".to_string(),
            ],
            logic_steps_en: vec![
                "1. Thor executes the approved action under an idempotency key and logical target lock.".to_string(),
                "2. Vidar independently re-observes authoritative state and telemetry instead of trusting dispatch status.".to_string(),
                "3. Records verified completion in Saga two-phase audit or triggers tested rollback and escalation on drift.".to_string(),
            ],
            grammar_facts_ko: Vec::new(),
            grammar_facts_en: Vec::new(),
            boundaries_ko: vec![
                "디스패치 성공 또는 클라우드 API 수락 응답만으로 운영 성공을 확정할 수 없습니다.".to_string(),
            ],
            boundaries_en: vec![
                "API or broker acceptance alone never proves operational success without independent observation.".to_string(),
            ],
            status: "implemented".to_string(),
            owner: "Vidar · Thor · Saga".to_string(),
            related_atoms: vec!["concept.hil".to_string(), "concept.agent-pantheon".to_string()],
            sources: vec![KnowledgeSourceRef {
                source_kind: "doc".to_string(),
                authority_role: "design".to_string(),
                path: constitution_rel.to_string(),
                symbol: "FDAI Constitution - Effect-verified".to_string(),
                line_start: 1,
                line_end: 80,
                content_hash: constitution_hash,
            }],
            execution_authority: false,
            is_tenant_observation: false,
        });
    }

    atoms
}

pub(super) fn list_yaml_stems(workspace_root: &Path, dir_rel: &str) -> Vec<String> {
    let dir_abs = workspace_root.join(dir_rel);
    if !dir_abs.is_dir() {
        return Vec::new();
    }
    let mut files = Vec::new();
    walk_allowed_dir(workspace_root, &dir_abs, &["yaml", "yml"], &mut files);
    files
        .into_iter()
        .filter_map(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        })
        .collect()
}

pub(super) fn distill_ontology_catalog_summary(workspace_root: &Path) -> Vec<ProductKnowledgeAtom> {
    let mut atoms = Vec::new();
    let obj_types = list_yaml_stems(workspace_root, "rule-catalog/vocabulary/object-types");
    let link_types = list_yaml_stems(workspace_root, "rule-catalog/vocabulary/link-types");
    let fn_types = list_yaml_stems(workspace_root, "rule-catalog/vocabulary/function-types");
    let action_types = list_yaml_stems(workspace_root, "rule-catalog/action-types");

    if !obj_types.is_empty() || !link_types.is_empty() || !fn_types.is_empty() {
        let mut facts_ko = Vec::new();
        let mut facts_en = Vec::new();
        if !obj_types.is_empty() {
            let sample = obj_types.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
            facts_ko.push(format!("ObjectType ({}종): `{sample}` 등", obj_types.len()));
            facts_en.push(format!("ObjectTypes ({}): {sample}", obj_types.len()));
        }
        if !link_types.is_empty() {
            let sample = link_types.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
            facts_ko.push(format!("LinkType ({}종): `{sample}` 등", link_types.len()));
            facts_en.push(format!("LinkTypes ({}): {sample}", link_types.len()));
        }
        if !fn_types.is_empty() {
            let sample = fn_types.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
            facts_ko.push(format!("FunctionType ({}종): `{sample}` 등", fn_types.len()));
            facts_en.push(format!("FunctionTypes ({}): {sample}", fn_types.len()));
        }
        let summary_sig = format!(
            "obj={} link={} fn={}",
            obj_types.len(),
            link_types.len(),
            fn_types.len()
        );
        atoms.push(ProductKnowledgeAtom {
            atom_id: "concept.ontology-catalog".to_string(),
            kind: "ArchitectureComponent".to_string(),
            canonical_name_en: "Ontology Metamodel Catalog (ObjectType / LinkType / FunctionType)".to_string(),
            canonical_name_ko: "온톨로지 메타모델 카탈로그 (ObjectType · LinkType · FunctionType)".to_string(),
            acronyms: vec![
                "ObjectType".to_string(),
                "LinkType".to_string(),
                "FunctionType".to_string(),
            ],
            question_aliases: vec![
                "ObjectType이 뭐야?".to_string(),
                "LinkType이 뭐야?".to_string(),
                "FunctionType이 뭐야?".to_string(),
                "What is ObjectType in FDAI?".to_string(),
            ],
            disambiguation_not: Vec::new(),
            one_line_summary_ko: "FDAI 운영 온톨로지의 객체·관계·무권한 함수 계약을 Catalog-as-Code YAML로 선언하는 메타모델 카탈로그입니다.".to_string(),
            one_line_summary_en: "Catalog-as-code YAML declarations for FDAI's ObjectTypes, LinkTypes, and read-only FunctionTypes.".to_string(),
            core_definition_ko: "FDAI 운영 온톨로지는 `rule-catalog/vocabulary/` 아래에 **ObjectType**(소유권·신선도 계약), **LinkType**(관계 방향성·인과/의미 특성), **FunctionType**(`execution_authority=false` 무권한 계산 함수)을 선언적으로 정의합니다.".to_string(),
            core_definition_en: "FDAI defines ObjectTypes, LinkTypes, and zero-authority FunctionTypes declaratively under rule-catalog/vocabulary/.".to_string(),
            logic_steps_ko: vec![
                "1. 카탈로그 로더가 JSON Schema로 ObjectType/LinkType/FunctionType YAML을 검증합니다.".to_string(),
                "2. 모든 FunctionType은 execution_authority=false를 강제하며 읽기 전용 분석만 수행합니다.".to_string(),
            ],
            logic_steps_en: vec![
                "1. Schema validation freezes ObjectType/LinkType/FunctionType declarations at startup.".to_string(),
                "2. FunctionTypes enforce execution_authority=false.".to_string(),
            ],
            grammar_facts_ko: facts_ko,
            grammar_facts_en: facts_en,
            boundaries_ko: vec![
                "온톨로지 선언은 의미를 검증할 뿐 실행 권한을 부여하지 않습니다 (`execution_authority=false`).".to_string(),
            ],
            boundaries_en: vec![
                "Ontology declarations validate meaning and never grant execution authority.".to_string(),
            ],
            status: "implemented".to_string(),
            owner: "Muninn · Ontology Catalog".to_string(),
            related_atoms: vec!["sys.operating-ontology".to_string(), "concept.iql".to_string()],
            sources: vec![KnowledgeSourceRef {
                source_kind: "catalog".to_string(),
                authority_role: "configuration".to_string(),
                path: "rule-catalog/vocabulary/README.md".to_string(),
                symbol: "ontology-vocabulary-catalog".to_string(),
                line_start: 1,
                line_end: 1,
                content_hash: content_hash_hex(&summary_sig),
            }],
            execution_authority: false,
            is_tenant_observation: false,
        });
    }

    if !action_types.is_empty() {
        let sample = action_types
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        atoms.push(ProductKnowledgeAtom {
            atom_id: "concept.action-type".to_string(),
            kind: "PolicyInvariant".to_string(),
            canonical_name_en: "ActionType Catalog (Governed Operations)".to_string(),
            canonical_name_ko: "액션 타입 카탈로그 (ActionType · 거버넌스 실행 계약)".to_string(),
            acronyms: vec!["ActionType".to_string()],
            question_aliases: vec![
                "ActionType이 뭐야?".to_string(),
                "액션 타입이 뭐야?".to_string(),
                "What is an ActionType in FDAI?".to_string(),
            ],
            disambiguation_not: Vec::new(),
            one_line_summary_ko: "위험 등급·사전조건·롤백 계약·영향 범위 제한을 명시하는 FDAI의 타입 지정 실행 계약입니다.".to_string(),
            one_line_summary_en: "Typed action contract declaring risk class, preconditions, rollback contract, and blast-radius bounds.".to_string(),
            core_definition_ko: "FDAI에서 **ActionType**은 `rule-catalog/action-types/`에 선언된 타입 지정 작업 계약으로, 모든 상태 변경이 리스크 평가·사람 승인(HIL)·7대 안전장치·검증된 롤백 없이 실행되지 못하도록 경계를 강제합니다.".to_string(),
            core_definition_en: "In FDAI, ActionType declarations under rule-catalog/action-types/ bind every state mutation to risk evaluation, HIL approval, and rollback contracts.".to_string(),
            logic_steps_ko: vec![
                "1. 제안된 작업은 반드시 등록된 ActionType ID에 매핑되어야 합니다.".to_string(),
                "2. 신규 ActionType은 Shadow Mode로 시작하며 승인된 실제 적용 등록부를 통해서만 모드가 전환됩니다.".to_string(),
            ],
            logic_steps_en: vec![
                "1. Every proposed change binds to a registered ActionType.".to_string(),
                "2. New ActionTypes start in shadow mode and promote only through governed registries.".to_string(),
            ],
            grammar_facts_ko: vec![format!(
                "등록된 ActionType YAML (총 {}종): `{sample}` 등",
                action_types.len()
            )],
            grammar_facts_en: vec![format!(
                "Registered ActionTypes ({}): {sample}",
                action_types.len()
            )],
            boundaries_ko: vec![
                "ActionType 정의가 존재한다고 해서 운영 실행 권한이 부여되지 않습니다 (`execution_authority=false`).".to_string(),
            ],
            boundaries_en: vec![
                "Existence of an ActionType declaration never grants runtime execution authority.".to_string(),
            ],
            status: "implemented".to_string(),
            owner: "Forseti · Var · Thor · Vidar".to_string(),
            related_atoms: vec!["sys.action-safety".to_string(), "concept.hil".to_string()],
            sources: vec![KnowledgeSourceRef {
                source_kind: "catalog".to_string(),
                authority_role: "configuration".to_string(),
                path: "rule-catalog/action-types/README.md".to_string(),
                symbol: "action-types-catalog".to_string(),
                line_start: 1,
                line_end: 1,
                content_hash: content_hash_hex(&sample),
            }],
            execution_authority: false,
            is_tenant_observation: false,
        });
    }

    atoms
}

pub(super) fn distill_pantheon_stewardship(workspace_root: &Path) -> Option<ProductKnowledgeAtom> {
    let rel = "config/agent-stewardship.yaml";
    let text = read_bounded_utf8_confined(workspace_root, &workspace_root.join(rel))?;
    let mut agent_names = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("agent:") {
            let name = rest.trim().trim_matches('"').trim_matches('\'');
            if !name.is_empty() && !agent_names.iter().any(|x| x == name) {
                agent_names.push(name.to_string());
            }
        } else if let Some(rest) = t.strip_prefix("- agent_id:") {
            let name = rest.trim().trim_matches('"').trim_matches('\'');
            if !name.is_empty() && !agent_names.iter().any(|x| x == name) {
                agent_names.push(name.to_string());
            }
        }
    }
    let count = agent_names.len();
    let roster = if agent_names.is_empty() {
        "Odin, Forseti, Var, Thor, Vidar, Saga, Muninn, Huginn, Bragi, Heimdall, Mimir, Skuld, Urd, Verdandi, Loki".to_string()
    } else {
        agent_names.join(", ")
    };
    Some(ProductKnowledgeAtom {
        atom_id: "concept.agent-pantheon".to_string(),
        kind: "AgentRole".to_string(),
        canonical_name_en: "FDAI 15-Agent Pantheon & Stewardship".to_string(),
        canonical_name_ko: "FDAI 에이전트 15종 (Agent Pantheon) 및 스튜어드십".to_string(),
        acronyms: vec![
            "Pantheon".to_string(),
            "Odin".to_string(),
            "Forseti".to_string(),
            "Var".to_string(),
            "Thor".to_string(),
            "Muninn".to_string(),
            "Huginn".to_string(),
            "Bragi".to_string(),
            "Heimdall".to_string(),
            "Mimir".to_string(),
            "Skuld".to_string(),
            "Urd".to_string(),
            "Verdandi".to_string(),
            "Loki".to_string(),
        ],
        question_aliases: vec![
            "판테온이 뭐야?".to_string(),
            "15 에이전트 역할 알려줘".to_string(),
            "What is the FDAI Agent Pantheon?".to_string(),
        ],
        disambiguation_not: Vec::new(),
        one_line_summary_ko: "관측·판단·승인·실행·복구·감사·설명을 스키마 검증 이벤트 버스로 분리해 담당하는 FDAI 고정 15개 에이전트 체계입니다.".to_string(),
        one_line_summary_en: "FDAI's fixed 15 accountable agents collaborating solely through schema-validated pub/sub events.".to_string(),
        core_definition_ko: "**FDAI 에이전트 15종**은 각 운영 책임을 독립 실행 가능한 에이전트에 배정하고, 권한이 수반되는 협업은 직접 호출이나 공유 가변 상태 없이 스키마 검증된 이벤트 버스 pub/sub으로만 수행합니다.".to_string(),
        core_definition_en: "FDAI assigns every operational capability to an independently runnable agent in its fixed 15-agent pantheon, communicating authority-bearing state solely over schema-validated pub/sub events.".to_string(),
        logic_steps_ko: vec![
            "직접 에이전트 호출 금지 · 이벤트 버스 pub/sub으로만 상태 전이".to_string(),
            "판단(Forseti)·승인(Var)·실행(Thor)·검증/복구(Vidar)·감사(Saga)·계통(Muninn)·표현(Bragi) 권한 분리".to_string(),
        ],
        logic_steps_en: vec![
            "Authority-bearing collaboration uses schema-validated event-bus pub/sub only.".to_string(),
            "Judge, approver, executor, verifier, auditor, lineage, and narrator roles remain strictly separated.".to_string(),
        ],
        grammar_facts_ko: vec![format!("스튜어드십 등록 에이전트 ({count}개): `{roster}`")],
        grammar_facts_en: vec![format!("Stewardship agents ({count}): {roster}")],
        boundaries_ko: vec![
            "포크나 커스터마이징에서 15개 에이전트 이름을 변경하거나 역할 연결을 임의로 재지정할 수 없습니다.".to_string(),
        ],
        boundaries_en: vec![
            "Forks cannot rename Pantheon agents or repoint their role bindings.".to_string(),
        ],
        status: "implemented".to_string(),
        owner: "Odin · Pantheon Governance".to_string(),
        related_atoms: vec!["sys.pantheon".to_string(), "sys.action-safety".to_string()],
        sources: vec![KnowledgeSourceRef {
            source_kind: "config".to_string(),
            authority_role: "configuration".to_string(),
            path: rel.to_string(),
            symbol: "agent-stewardship".to_string(),
            line_start: 1,
            line_end: text.lines().count().clamp(1, 120),
            content_hash: content_hash_hex(&text),
        }],
        execution_authority: false,
        is_tenant_observation: false,
    })
}

pub(super) fn load_implementation_ledger_statuses(workspace_root: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let root = workspace_root.join("docs/roadmap-implementation");
    if !root.is_dir() {
        return map;
    }
    let mut files = Vec::new();
    walk_allowed_dir(workspace_root, &root, &["md"], &mut files);
    for rel in files {
        let Some(text) = read_bounded_utf8_confined(workspace_root, &workspace_root.join(&rel))
        else {
            continue;
        };
        let rel_str = rel.to_string_lossy();
        let key = rel_str
            .strip_prefix("docs/roadmap-implementation/")
            .unwrap_or(&rel_str)
            .trim_end_matches(".md")
            .to_string();

        let mut has_implemented = false;
        let mut has_incomplete = false;
        for line in text.lines() {
            if !line.contains('|') {
                continue;
            }
            for cell in line.split('|') {
                let norm = cell.trim().to_ascii_lowercase();
                match norm.as_str() {
                    "implemented" | "validated" => has_implemented = true,
                    "in-progress" | "in_progress" | "planned" | "not-started" | "not_started"
                    | "deferred" => has_incomplete = true,
                    _ => {}
                }
            }
        }
        let status = if has_implemented && !has_incomplete {
            "implemented"
        } else if has_implemented || has_incomplete {
            "partially_implemented"
        } else {
            "designed_only"
        };
        map.insert(key, status.to_string());
    }
    map
}

pub(super) fn distill_markdown_docs(
    workspace_root: &Path,
    watched: &[PathBuf],
    impl_statuses: &BTreeMap<String, String>,
) -> Vec<ProductKnowledgeAtom> {
    // Pair English docs with `-ko.md` counterparts so each design topic yields one bilingual atom.
    let mut paired: BTreeMap<String, (Option<PathBuf>, Option<PathBuf>)> = BTreeMap::new();
    for rel in watched {
        let s = rel.to_string_lossy();
        if !(s.starts_with("docs/roadmap/") || s.starts_with("docs/user-guide/")) {
            continue;
        }
        if s.ends_with("README.md") || s.ends_with("README-ko.md") {
            continue;
        }
        if let Some(base) = s.strip_suffix("-ko.md") {
            let entry = paired.entry(base.to_string()).or_insert((None, None));
            entry.1 = Some(rel.clone());
        } else if let Some(base) = s.strip_suffix(".md") {
            let entry = paired.entry(base.to_string()).or_insert((None, None));
            entry.0 = Some(rel.clone());
        }
    }

    let mut out = Vec::new();
    for (base_key, (en_rel, ko_rel)) in paired {
        let en_text = en_rel.as_ref().and_then(|p| read_bounded_utf8(&workspace_root.join(p)));
        let ko_text = ko_rel.as_ref().and_then(|p| read_bounded_utf8(&workspace_root.join(p)));
        if en_text.is_none() && ko_text.is_none() {
            continue;
        }

        let en_parsed = en_text.as_deref().map(parse_markdown_essence);
        let ko_parsed = ko_text.as_deref().map(parse_markdown_essence);

        let title_en = en_parsed
            .as_ref()
            .map(|p| p.title.clone())
            .filter(|t| !t.is_empty())
            .or_else(|| ko_parsed.as_ref().map(|p| p.title.clone()))
            .unwrap_or_else(|| base_key.clone());
        let title_ko = ko_parsed
            .as_ref()
            .map(|p| p.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| title_en.clone());

        let summary_en = en_parsed
            .as_ref()
            .map(|p| p.lead_paragraph.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("FDAI design document: {title_en}"));
        let summary_ko = ko_parsed
            .as_ref()
            .map(|p| p.lead_paragraph.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| summary_en.clone());

        let mut acronyms = BTreeSet::new();
        for a in extract_acronyms_from_text(&title_en) {
            acronyms.insert(a);
        }
        if let Some(ref ep) = en_parsed {
            for a in &ep.acronyms {
                acronyms.insert(a.clone());
            }
        }
        if let Some(ref kp) = ko_parsed {
            for a in &kp.acronyms {
                acronyms.insert(a.clone());
            }
        }

        let mut aliases = vec![title_en.clone()];
        if title_ko != title_en {
            aliases.push(title_ko.clone());
        }
        for ac in &acronyms {
            aliases.push(format!("{ac}가 뭐야?"));
            aliases.push(format!("What is {ac}?"));
        }

        let mut boundaries_ko = Vec::new();
        let mut boundaries_en = Vec::new();
        if let Some(ref kp) = ko_parsed {
            boundaries_ko.extend(kp.boundaries.clone());
        }
        if let Some(ref ep) = en_parsed {
            boundaries_en.extend(ep.boundaries.clone());
            if boundaries_ko.is_empty() {
                boundaries_ko.extend(ep.boundaries.clone());
            }
        }
        if boundaries_ko.is_empty() {
            boundaries_ko.push(
                "이 항목은 FDAI 설계 문서에서 증류된 읽기 전용 제품 지식(`execution_authority=false`)이며 실시간 운영 관측이나 실행 권한을 대체하지 않습니다.".to_string(),
            );
        }

        let mut logic_ko = Vec::new();
        if let Some(ref kp) = ko_parsed {
            for s in kp.section_summaries.iter().take(8) {
                logic_ko.push(s.clone());
            }
            if logic_ko.is_empty() {
                for h in kp.section_headings.iter().take(6) {
                    logic_ko.push(format!("핵심 영역: {h}"));
                }
            }
        } else if let Some(ref ep) = en_parsed {
            for s in ep.section_summaries.iter().take(8) {
                logic_ko.push(s.clone());
            }
            if logic_ko.is_empty() {
                for h in ep.section_headings.iter().take(6) {
                    logic_ko.push(format!("핵심 영역: {h}"));
                }
            }
        }
        let logic_en: Vec<String> = en_parsed
            .as_ref()
            .map(|ep| {
                if !ep.section_summaries.is_empty() {
                    ep.section_summaries.iter().take(8).cloned().collect()
                } else {
                    ep.section_headings
                        .iter()
                        .take(6)
                        .map(|h| format!("Section: {h}"))
                        .collect()
                }
            })
            .unwrap_or_default();

        let mut sources = Vec::new();
        if let (Some(rel), Some(txt)) = (ko_rel.as_ref(), ko_text.as_deref()) {
            sources.push(KnowledgeSourceRef {
                source_kind: "doc".to_string(),
                authority_role: "design".to_string(),
                path: rel.to_string_lossy().to_string(),
                symbol: title_ko.clone(),
                line_start: 1,
                line_end: txt.lines().count().clamp(1, 120),
                content_hash: content_hash_hex(txt),
            });
        }
        if let (Some(rel), Some(txt)) = (en_rel.as_ref(), en_text.as_deref()) {
            sources.push(KnowledgeSourceRef {
                source_kind: "doc".to_string(),
                authority_role: "design".to_string(),
                path: rel.to_string_lossy().to_string(),
                symbol: title_en.clone(),
                line_start: 1,
                line_end: txt.lines().count().clamp(1, 120),
                content_hash: content_hash_hex(txt),
            });
        }

        let ledger_key = base_key
            .strip_prefix("docs/roadmap/")
            .unwrap_or(&base_key);
        let status = impl_statuses
            .get(ledger_key)
            .cloned()
            .unwrap_or_else(|| {
                if base_key.starts_with("docs/user-guide/") {
                    "implemented".to_string()
                } else {
                    "designed_only".to_string()
                }
            });

        let slug = base_key
            .trim_start_matches("docs/")
            .replace(['/', ' '], ".");

        out.push(ProductKnowledgeAtom {
            atom_id: format!("doc.{slug}"),
            kind: "TermConcept".to_string(),
            canonical_name_en: title_en,
            canonical_name_ko: title_ko,
            acronyms: acronyms.into_iter().collect(),
            question_aliases: aliases,
            disambiguation_not: Vec::new(),
            one_line_summary_ko: truncate_chars(&summary_ko, 220),
            one_line_summary_en: truncate_chars(&summary_en, 220),
            core_definition_ko: truncate_chars(&summary_ko, 420),
            core_definition_en: truncate_chars(&summary_en, 420),
            logic_steps_ko: logic_ko,
            logic_steps_en: logic_en,
            grammar_facts_ko: Vec::new(),
            grammar_facts_en: Vec::new(),
            boundaries_ko,
            boundaries_en,
            status,
            owner: "FDAI Architecture Docs (Distilled)".to_string(),
            related_atoms: Vec::new(),
            sources,
            execution_authority: false,
            is_tenant_observation: false,
        });
    }
    out
}

pub(super) struct MarkdownEssence {
    pub(super) title: String,
    pub(super) lead_paragraph: String,
    pub(super) boundaries: Vec<String>,
    pub(super) section_headings: Vec<String>,
    pub(super) section_summaries: Vec<String>,
    pub(super) acronyms: Vec<String>,
}

pub(super) fn parse_markdown_essence(md: &str) -> MarkdownEssence {
    let mut title = String::new();
    let mut lead_lines = Vec::new();
    let mut boundaries = Vec::new();
    let mut section_headings = Vec::new();
    let mut section_summaries = Vec::new();
    let mut current_section: Option<String> = None;
    let mut current_section_captured = false;
    let mut in_frontmatter = false;
    let mut in_code_block = false;
    let mut seen_h1 = false;
    let mut lead_done = false;
    let mut extra_acronyms: Vec<String> = Vec::new();

    for (idx, raw_line) in md.lines().enumerate() {
        let trimmed = raw_line.trim();
        if idx == 0 && trimmed == "---" {
            in_frontmatter = true;
            continue;
        }
        if in_frontmatter {
            if trimmed == "---" {
                in_frontmatter = false;
            } else if title.is_empty() {
                if let Some(rest) = trimmed.strip_prefix("title:") {
                    title = rest.trim().trim_matches('"').trim_matches('\'').to_string();
                }
            }
            continue;
        }
        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            continue;
        }
        if in_code_block {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("# ") {
            if !seen_h1 {
                title = rest.trim().to_string();
                seen_h1 = true;
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("## ").or_else(|| trimmed.strip_prefix("### ")) {
            lead_done = true;
            let h = rest.trim();
            if !h.is_empty() {
                if section_headings.len() < 12 {
                    section_headings.push(h.to_string());
                }
                for ac in extract_acronyms_from_text(h) {
                    if !extra_acronyms.contains(&ac) {
                        extra_acronyms.push(ac);
                    }
                }
                current_section = Some(h.to_string());
                current_section_captured = false;
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            let lower = rest.to_ascii_lowercase();
            if lower.contains("authority")
                || lower.contains("safety")
                || lower.contains("scope")
                || rest.contains("권한")
                || rest.contains("안전")
                || rest.contains("범위")
            {
                let cleaned = rest.replace("**", "").trim().to_string();
                if !cleaned.is_empty() && boundaries.len() < 4 {
                    boundaries.push(truncate_chars(&cleaned, 240));
                }
            }
            continue;
        }
        if !lead_done && seen_h1 {
            if trimmed.is_empty() {
                if !lead_lines.is_empty() {
                    lead_done = true;
                }
            } else if !trimmed.starts_with('!') && !trimmed.starts_with('|') && !trimmed.starts_with('<') {
                lead_lines.push(trimmed.to_string());
            }
        } else if let Some(ref sec_title) = current_section {
            if !current_section_captured
                && !trimmed.is_empty()
                && !trimmed.starts_with('!')
                && !trimmed.starts_with('|')
                && !trimmed.starts_with('<')
                && section_summaries.len() < 10
            {
                let cleaned = trimmed.trim_start_matches("- ").trim_start_matches("* ");
                for ac in extract_acronyms_from_text(cleaned) {
                    if !extra_acronyms.contains(&ac) {
                        extra_acronyms.push(ac);
                    }
                }
                section_summaries.push(format!(
                    "{sec_title}: {}",
                    truncate_chars(cleaned, 180)
                ));
                current_section_captured = true;
            }
        }
    }

    let lead_paragraph = lead_lines.join(" ");
    let mut acronyms = extract_acronyms_from_text(&title);
    for a in extract_acronyms_from_text(&lead_paragraph)
        .into_iter()
        .chain(extra_acronyms)
    {
        if !acronyms.contains(&a) {
            acronyms.push(a);
        }
    }
    MarkdownEssence {
        title,
        lead_paragraph,
        boundaries,
        section_headings,
        section_summaries,
        acronyms,
    }
}

pub(super) fn first_meaningful_paragraph(md: &str) -> String {
    let mut buf = Vec::new();
    for line in md.lines() {
        let t = line.trim();
        if t.is_empty() {
            if !buf.is_empty() {
                break;
            }
            continue;
        }
        if t.starts_with('#') || t.starts_with("```") || t.starts_with('|') {
            if !buf.is_empty() {
                break;
            }
            continue;
        }
        buf.push(t);
    }
    buf.join(" ")
}

pub(super) fn is_valid_acronym_token(tok: &str) -> bool {
    (2..=10).contains(&tok.len())
        && tok
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
        && tok.chars().any(|c| c.is_ascii_uppercase())
}

pub(super) fn extract_acronyms_from_text(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let before_open = rest[..open].trim_end();
        let prefix_rev: String = before_open
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '-')
            .collect();
        let prefix_tok: String = prefix_rev.chars().rev().collect();
        if is_valid_acronym_token(&prefix_tok) && !out.iter().any(|x| x == &prefix_tok) {
            out.push(prefix_tok);
        }

        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let inside = after[..close].trim();
        if is_valid_acronym_token(inside) && !out.iter().any(|x| x == inside) {
            out.push(inside.to_string());
        }
        rest = &after[close + 1..];
    }
    out
}

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}

/// Classifies whether a user prompt is a pure FDAI product-concept/self-knowledge query,
/// a hybrid query combining concept explanation with live operational reads, or not self-knowledge.
pub fn classify_self_knowledge_intent(prompt: &str) -> SelfKnowledgeIntent {
    let nfc = crate::korean_text::normalize_korean_security_text(prompt);
    let trimmed = nfc.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return SelfKnowledgeIntent::NotSelfKnowledge;
    }
    let lower = trimmed.to_ascii_lowercase();
    let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();

    // Never route mutation/execution commands into read-only self-knowledge fast-path,
    // while preserving read-only procedural/concept questions (e.g. "삭제 절차 설명해줘", "how to delete safely").
    const READONLY_HOWTO_CUES: &[&str] = &[
        "방법", "절차", "원리", "정책", "안전장치", "가이드", "프로세스",
        "how to ", "procedure for ", "policy for ", "workflow for ", "safeguards for ",
    ];
    let is_readonly_howto = READONLY_HOWTO_CUES
        .iter()
        .any(|c| lower.contains(c) || trimmed.contains(c));
    const MUTATION_VERBS: &[&str] = &[
        "삭제해", "재시작해", "중지해", "종료해", "스케일해", "복구해", "생성해",
        "변경해줘", "적용해줘", "실행해줘", "delete ", "drop ", "restart ", "stop ",
        "terminate ", "apply ", "mutate ", "deallocate ",
    ];
    if !is_readonly_howto
        && MUTATION_VERBS.iter().any(|v| {
            let v_compact: String = v.chars().filter(|c| !c.is_whitespace()).collect();
            lower.contains(v)
                || trimmed.contains(v)
                || (!v.is_ascii() && compact.contains(&v_compact))
        })
    {
        return SelfKnowledgeIntent::NotSelfKnowledge;
    }

    const CONCEPT_PATTERNS_KO: &[&str] = &[
        "뭐야", "뭔가", "뭔지", "무엇인가", "무엇이야", "무슨 뜻", "무슨 의미",
        "이란?", "란?", "이란 뭐", "란 뭐", "이 뭐", "가 뭐",
        "설명해", "정의", "개념", "문법", "구조가 어떻", "어떻게 동작", "어떻게 작동",
        "동작 방식", "원리가", "차이가 뭐", "차이점", "비교해", "역할이 뭐", "무슨 역할",
        "어떤 역할", "지원해", "어디에 쓰", "어디에 사용", "용도가", "알려줘",
    ];
    const CONCEPT_PATTERNS_EN: &[&str] = &[
        "what is ", "what's ", "what are ", "what does ", "meaning of ",
        "define ", "explain ", "how does ", "how do ", "difference between ",
        "compare ", " vs ", "overview of ", "architecture of ", "syntax of ",
    ];

    const KNOWN_FDAI_CONCEPT_ANCHORS: &[&str] = &[
        "iql", "inventory query language", "인벤토리 질의 언어",
        "t0/t1/t2", "t0", "t1", "t2", "trust tier", "신뢰 계층",
        "risk tier", "risk tiers", "리스크 티어",
        "hil", "human-in-the-loop", "7대 안전장치", "seven safeguards", "deterministic-first",
        "v-claim", "vclaim", "dsse", "rego", "opa",
        "behavior knowledge", "행동 지식", "system knowledge", "시스템 지식",
        "operating ontology", "운영 온톨로지", "메타 온톨로지", "meta-ontology",
        "pantheon", "판테온", "bragi", "muninn", "huginn", "odin", "forseti",
        "thor", "vidar", "saga", "var", "heimdall", "mimir", "skuld", "urd", "verdandi",
        "shadow mode", "섀도우 모드", "actiontype", "objecttype", "linktype", "functiontype",
        "mcsb", "wara", "aprl", "fdai 헌법", "constitution",
    ];

    const LIVE_OPS_TARGETS: &[&str] = &[
        "지금 ", "지금상태", "지금장애", "현재", "내 구독", "우리 구독", "현재 구독", "실시간", "목록", "몇 개",
        "중지된", "멈춘", "실패한", "비정상", "할당 해제", "최근 24시간", "최근24시간", "오늘 ", "오늘발생", "오늘장애",
        "조회해", "보여줘", "찾아줘", "점검해", "진단해", "rg-", "aks-", "vm-", "kv-", "pg-",
        "문제", "원인", "이유", "장애", "오류", "에러", "이슈", "이상", "고장",
        "지연", "병목", "경보", "알림", "인시던트", "시급", "긴급", "결론", "핵심",
        "상황", "현황", "상태", "영향",
        "currently ", "right now", "in my subscription", "list my", "show my",
        "how many ", "stopped ", "failed ", "unhealthy ", "deallocated ", "active incident",
        "problem", "issue", "wrong", "root cause", "cause", "error", "incident",
        "outage", "alert", "bottleneck", "urgent", "happening",
    ];

    const DISCOURSE_FOLLOWUP_CUES: &[&str] = &[
        "그래서", "그럼", "그러면", "결국", "방금", "그거", "그게", "이게", "여기서", "거기서",
        "so what", "then what",
    ];

    let has_concept_cue = CONCEPT_PATTERNS_KO.iter().any(|p| trimmed.contains(p))
        || CONCEPT_PATTERNS_EN.iter().any(|p| lower.contains(p));

    let has_anchor = KNOWN_FDAI_CONCEPT_ANCHORS.iter().any(|anchor| {
        if anchor.len() <= 3 && anchor.is_ascii() {
            tokenize_normalized(&lower).iter().any(|t| t == anchor)
        } else {
            lower.contains(anchor) || trimmed.contains(anchor)
        }
    });

    // Short bare acronym/term lookup like "IQL" or "IQL?"
    let stripped_bare = lower
        .trim_matches(|c: char| c.is_whitespace() || matches!(c, '?' | '!' | '.'));
    let is_bare_anchor = stripped_bare.chars().count() <= 32
        && KNOWN_FDAI_CONCEPT_ANCHORS.contains(&stripped_bare);

    if !has_concept_cue && !is_bare_anchor {
        return SelfKnowledgeIntent::NotSelfKnowledge;
    }

    // "알려줘" alone is too broad unless paired with an FDAI concept anchor or explicit definition phrase
    let only_generic_tell_me = trimmed.contains("알려줘")
        && !CONCEPT_PATTERNS_KO
            .iter()
            .filter(|&&p| p != "알려줘")
            .any(|p| trimmed.contains(p))
        && !CONCEPT_PATTERNS_EN.iter().any(|p| lower.contains(p));
    if only_generic_tell_me && !has_anchor {
        return SelfKnowledgeIntent::NotSelfKnowledge;
    }

    let has_live_ops_target = LIVE_OPS_TARGETS
        .iter()
        .any(|p| lower.contains(p) || trimmed.contains(p));
    let has_discourse_followup = DISCOURSE_FOLLOWUP_CUES
        .iter()
        .any(|p| lower.contains(p) || trimmed.contains(p));

    if has_discourse_followup && !has_anchor {
        return SelfKnowledgeIntent::NotSelfKnowledge;
    }

    if has_live_ops_target {
        if has_anchor {
            SelfKnowledgeIntent::HybridConceptAndOps
        } else {
            SelfKnowledgeIntent::NotSelfKnowledge
        }
    } else if has_anchor || is_bare_anchor || trimmed.contains("fdai") || trimmed.contains("설계") || trimmed.contains("아키텍처") {
        SelfKnowledgeIntent::PureProductConcept
    } else {
        // Explicit "X이 뭐야?" / "What is X?" still gets checked against the compiled catalog;
        // if no atom matches above threshold, the caller gracefully falls through.
        let explicit_definition_q = trimmed.contains("뭐야")
            || trimmed.contains("무엇")
            || trimmed.contains("이란")
            || trimmed.contains("설명해")
            || lower.starts_with("what is ")
            || lower.starts_with("explain ")
            || lower.starts_with("define ");
        if explicit_definition_q {
            SelfKnowledgeIntent::PureProductConcept
        } else {
            SelfKnowledgeIntent::NotSelfKnowledge
        }
    }
}

pub(super) fn tokenize_normalized(text: &str) -> Vec<String> {
    let mut out = crate::korean_text::tokenize_korean_search_terms(text);
    out.sort();
    out.dedup();
    out
}

/// Integer IDF weight for a body-prose token based on catalog document frequency (`df`).
/// Prevents ubiquitous words (>25% of docs) from accumulating false match scores without
/// requiring endless manual stopword lists.
pub(super) fn idf_body_token_weight(catalog: &CompiledSelfKnowledgeCatalog, tok: &str) -> i64 {
    let total_docs = catalog.atoms.len().max(1) as u32;
    let df = catalog.token_df.get(tok).copied().unwrap_or(1);
    if df <= 3 {
        55
    } else if df <= 15 {
        35
    } else if df.saturating_mul(4) <= total_docs {
        20
    } else {
        5
    }
}

/// Deterministically retrieves top matching L0-Meta self-knowledge atoms for `prompt`.
pub fn query_self_knowledge(
    catalog: &CompiledSelfKnowledgeCatalog,
    prompt: &str,
    max_hits: usize,
) -> Vec<SelfKnowledgeHit> {
    if max_hits == 0 || prompt.trim().is_empty() {
        return Vec::new();
    }
    let nfc_prompt = crate::korean_text::normalize_hangul_nfc(prompt);
    let lower_prompt = nfc_prompt.trim().to_ascii_lowercase();
    let q_tokens = tokenize_normalized(&lower_prompt);
    let stop_tokens: BTreeSet<&str> = [
        "뭐야", "무엇", "설명", "설명해", "설명해줘", "알려줘", "what", "is", "are",
        "the", "in", "of", "how", "does", "explain", "define", "fdai", "about", "어떻게",
        "그래서", "그럼", "그러면", "결국", "도대체", "문제", "원인", "이유", "상황",
        "현황", "상태", "지금", "현재", "여기", "이거", "그거", "이게", "그게", "무슨",
        "어떤", "왜", "있어", "있나", "없어",
        "problem", "issue", "wrong", "cause", "reason", "status", "situation", "so",
        "then", "why", "this", "that",
    ]
    .into_iter()
    .collect();
    let meaningful_tokens: Vec<String> = q_tokens
        .into_iter()
        .filter(|t| !stop_tokens.contains(t.as_str()))
        .collect();

    let mut hits = Vec::new();
    for atom in &catalog.atoms {
        let mut score: i64 = 0;
        let mut reasons = Vec::new();

        // 1. Exact acronym match
        for ac in &atom.acronyms {
            let ac_low = ac.to_ascii_lowercase();
            if meaningful_tokens.iter().any(|t| t == &ac_low) {
                score += 1000;
                reasons.push(format!("exact_acronym:{ac}"));
                break;
            }
        }

        // 2. Exact atom_id or canonical name containment
        let name_en_low = atom.canonical_name_en.to_ascii_lowercase();
        let name_ko_low = atom.canonical_name_ko.to_ascii_lowercase();
        let id_tail = atom.atom_id.split('.').next_back().unwrap_or(&atom.atom_id).to_ascii_lowercase();
        if lower_prompt.contains(&name_en_low) || lower_prompt.contains(&name_ko_low) {
            score += 800;
            reasons.push("canonical_name_match".to_string());
        } else if meaningful_tokens.iter().any(|t| t == &id_tail) {
            score += 550;
            reasons.push(format!("atom_id_match:{id_tail}"));
        }

        // 3. Exact or high-overlap question alias match
        for alias in &atom.question_aliases {
            let al_low = alias.trim().to_ascii_lowercase();
            if al_low == lower_prompt {
                score += 900;
                reasons.push("exact_alias".to_string());
                break;
            }
            if !al_low.is_empty() && (lower_prompt.contains(&al_low) || al_low.contains(&lower_prompt)) {
                score += 360;
                reasons.push("alias_substring".to_string());
                break;
            }
        }

        // 4. Token overlap across canonical names, summary, definition, and grammar facts
        let title_tokens = tokenize_normalized(&format!("{} {}", atom.canonical_name_en, atom.canonical_name_ko));
        let body_text = format!(
            "{} {} {} {} {} {}",
            atom.one_line_summary_ko,
            atom.one_line_summary_en,
            atom.core_definition_ko,
            atom.core_definition_en,
            atom.logic_steps_ko.join(" "),
            atom.grammar_facts_ko.join(" ")
        );
        let body_tokens = tokenize_normalized(&body_text);
        let mut title_hits: i64 = 0;
        let mut title_min_df: u32 = u32::MAX;
        let mut body_hits: i64 = 0;
        let mut body_idf_score: i64 = 0;
        for tok in &meaningful_tokens {
            if title_tokens.iter().any(|t| t == tok) {
                title_hits += 1;
                let df = catalog.token_df.get(tok).copied().unwrap_or(1);
                if df < title_min_df {
                    title_min_df = df;
                }
            } else if body_tokens.iter().any(|t| t == tok) {
                body_hits += 1;
                body_idf_score += idf_body_token_weight(catalog, tok);
            }
        }
        let had_strong_anchor = score > 0;
        let high_df_generic_title = !had_strong_anchor
            && title_hits == 1
            && meaningful_tokens.len() > 1
            && title_min_df > 10;
        let title_idf_ok = !high_df_generic_title;
        if title_hits > 0 && title_idf_ok {
            score += (title_hits * 110).min(440);
            reasons.push(format!("title_tokens:{title_hits}"));
        }
        let capped_body_score = body_idf_score.min(180);
        if body_hits > 0 {
            score += capped_body_score;
            reasons.push(format!("body_tokens:{body_hits}"));
        }

        // Prevent incidental body-prose word collisions from hijacking unrelated questions:
        // body-only matches require at least 3 distinct domain tokens AND non-trivial IDF score.
        let has_structural = score > capped_body_score;
        if !has_structural && (body_hits < 3 || capped_body_score < MIN_MATCH_SCORE) {
            continue;
        }

        if score < MIN_MATCH_SCORE {
            continue;
        }

        // Prefer dedicated DSL/concept/system contracts over broad generic doc matches on ties
        match atom.kind.as_str() {
            "DslSpec" => score += 90,
            "PolicyInvariant" | "BehaviorContract" => score += 50,
            "ArchitectureComponent" => score += 40,
            _ => {}
        }
        match atom.status.as_str() {
            "implemented" => score += 25,
            "partially_implemented" => score += 10,
            _ => {}
        }

        hits.push(SelfKnowledgeHit {
            atom: atom.clone(),
            score,
            match_reason: reasons.join(","),
        });
    }

    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.atom.atom_id.cmp(&b.atom.atom_id))
    });
    hits.truncate(max_hits);
    hits
}

pub(super) fn is_english_prompt(prompt: &str) -> bool {
    let has_hangul = prompt
        .chars()
        .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c) || ('\u{3131}'..='\u{318E}').contains(&c));
    !has_hangul
}

pub(super) fn human_status_ko(status: &str) -> &'static str {
    match status {
        "implemented" => "구현됨 (Implemented)",
        "partially_implemented" => "부분 구현 (Partially Implemented)",
        "designed_only" => "설계 명세 (Designed Only)",
        "deprecated" => "폐기 예정 (Deprecated)",
        _ => "상태 확인 필요",
    }
}

pub(super) fn is_comparison_prompt(prompt: &str) -> bool {
    let low = prompt.to_ascii_lowercase();
    prompt.contains("차이")
        || prompt.contains("비교")
        || low.contains(" vs ")
        || low.contains("versus")
        || low.contains("difference")
        || low.contains("compare")
}

/// Renders a crisp, deterministic T0 explanation answer grounded solely in distilled L0-Meta atoms.
pub fn render_t0_concept_answer_ko(
    prompt: &str,
    hits: &[SelfKnowledgeHit],
    catalog_revision: u64,
) -> String {
    let Some(primary) = hits.first() else {
        return String::new();
    };
    let a = &primary.atom;
    let en = is_english_prompt(prompt);
    let comparing = is_comparison_prompt(prompt);
    let mut md = String::new();

    if comparing {
        if let Some(second) = hits.get(1) {
            let b = &second.atom;
            if en {
                md.push_str(&format!(
                    "### Comparison: {} vs {}\n\n",
                    a.canonical_name_en, b.canonical_name_en
                ));
                md.push_str(&format!(
                    "- **{}** (`{}` · {}): {}\n",
                    a.canonical_name_en, a.status, a.owner, a.one_line_summary_en
                ));
                md.push_str(&format!(
                    "- **{}** (`{}` · {}): {}\n\n",
                    b.canonical_name_en, b.status, b.owner, b.one_line_summary_en
                ));
                if !b.logic_steps_en.is_empty() || !b.boundaries_en.is_empty() {
                    md.push_str(&format!("**{} — Key Logic & Boundaries**\n", b.canonical_name_en));
                    for step in b.logic_steps_en.iter().take(2) {
                        md.push_str(&format!("- {step}\n"));
                    }
                    for bd in b.boundaries_en.iter().take(2) {
                        md.push_str(&format!("- Boundary: {bd}\n"));
                    }
                    md.push('\n');
                }
            } else {
                md.push_str(&format!(
                    "### 개념 비교: {} vs {}\n\n",
                    a.canonical_name_ko, b.canonical_name_ko
                ));
                md.push_str(&format!(
                    "- **{}** ({} · 책임 `{}`): {}\n",
                    a.canonical_name_ko,
                    human_status_ko(&a.status),
                    a.owner,
                    a.one_line_summary_ko
                ));
                md.push_str(&format!(
                    "- **{}** ({} · 책임 `{}`): {}\n\n",
                    b.canonical_name_ko,
                    human_status_ko(&b.status),
                    b.owner,
                    b.one_line_summary_ko
                ));
                if !b.logic_steps_ko.is_empty() || !b.boundaries_ko.is_empty() {
                    md.push_str(&format!("**{} 핵심 로직 · 안전 경계**\n", b.canonical_name_ko));
                    for step in b.logic_steps_ko.iter().take(2) {
                        md.push_str(&format!("- {step}\n"));
                    }
                    for bd in b.boundaries_ko.iter().take(2) {
                        md.push_str(&format!("- 경계: {bd}\n"));
                    }
                    md.push('\n');
                }
            }
        }
    }

    if en {
        md.push_str(&format!("### {}\n\n", a.canonical_name_en));
        md.push_str(&format!("{}\n\n", a.core_definition_en));
        if !a.logic_steps_en.is_empty() {
            md.push_str("**How it works in FDAI**\n");
            for step in &a.logic_steps_en {
                md.push_str(&format!("- {step}\n"));
            }
            md.push('\n');
        }
        if !a.grammar_facts_en.is_empty() {
            md.push_str("**Current Catalog Facts**\n");
            for fact in &a.grammar_facts_en {
                md.push_str(&format!("- {fact}\n"));
            }
            md.push('\n');
        }
        if !a.boundaries_en.is_empty() {
            md.push_str("**Governance & Safety Boundaries**\n");
            for b in &a.boundaries_en {
                md.push_str(&format!("- {b}\n"));
            }
            md.push('\n');
        }
        if !a.disambiguation_not.is_empty() {
            md.push_str(&format!(
                "> **Disambiguation:** Within FDAI this does **not** refer to {}.\n\n",
                a.disambiguation_not.join(", ")
            ));
        }
        if hits.len() > 1 {
            let related_names: Vec<String> = hits[1..]
                .iter()
                .map(|h| format!("`{}` ({})", h.atom.canonical_name_en, h.atom.status))
                .collect();
            md.push_str(&format!("**Related FDAI Concepts:** {}\n\n", related_names.join(" · ")));
        }
        md.push_str(&format!(
            "- **Status:** `{}` · **Owner:** `{}` · **Authority:** `execution_authority=false` (L0-Meta rev `{}`)\n",
            a.status, a.owner, catalog_revision
        ));
    } else {
        md.push_str(&format!("### {}\n\n", a.canonical_name_ko));
        md.push_str(&format!("{}\n\n", a.core_definition_ko));

        if !a.logic_steps_ko.is_empty() {
            md.push_str("**FDAI 내부 동작 로직**\n");
            for step in &a.logic_steps_ko {
                md.push_str(&format!("- {step}\n"));
            }
            md.push('\n');
        }

        if !a.grammar_facts_ko.is_empty() {
            md.push_str("**현재 카탈로그에서 자동 증류된 스펙**\n");
            for fact in &a.grammar_facts_ko {
                md.push_str(&format!("- {fact}\n"));
            }
            md.push('\n');
        }

        if !a.boundaries_ko.is_empty() {
            md.push_str("**권한 · 안전 경계**\n");
            for b in &a.boundaries_ko {
                md.push_str(&format!("- {b}\n"));
            }
            md.push('\n');
        }

        if !a.disambiguation_not.is_empty() {
            md.push_str(&format!(
                "> **용어 구분 안내:** FDAI 문맥에서 이 용어는 외부의 {}을(를) 의미하지 않습니다.\n\n",
                a.disambiguation_not.join(", ")
            ));
        }

        if hits.len() > 1 {
            let related_names: Vec<String> = hits[1..]
                .iter()
                .map(|h| format!("`{}` ({})", h.atom.canonical_name_ko, human_status_ko(&h.atom.status)))
                .collect();
            md.push_str(&format!("**연관 FDAI 개념:** {}\n\n", related_names.join(" · ")));
        }

        md.push_str(&format!(
            "- **구현 상태:** {} · **책임 주체:** `{}` · **권한:** 읽기 전용 제품 지식(`execution_authority=false`, 지식 리비전 `rev.{}`)\n",
            human_status_ko(&a.status),
            a.owner,
            catalog_revision
        ));
    }

    if !a.sources.is_empty() {
        let cited: Vec<String> = a
            .sources
            .iter()
            .take(3)
            .map(|s| format!("`{}` (L{}-L{})", s.path, s.line_start, s.line_end))
            .collect();
        if en {
            md.push_str(&format!("- **Distilled Sources:** {}\n", cited.join(", ")));
        } else {
            md.push_str(&format!("- **증류 근거 문서/카탈로그:** {}\n", cited.join(", ")));
        }
    }

    md
}

/// Builds a closed L0-Meta evidence pack to inject into T2 LLM prompts for hybrid queries,
/// explicitly forbidding external homonym hallucination (e.g., Jira JQL or Implicit Q-Learning).
pub fn build_closed_evidence_pack(hits: &[SelfKnowledgeHit]) -> String {
    if hits.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "--- FDAI L0-Meta Self-Knowledge Evidence Pack (read-only, execution_authority=false) ---\n\
         Use ONLY the verified FDAI product definitions below when explaining FDAI terms or logic.\n\
         Never substitute unrelated external acronyms listed in disambiguation_not.\n\n",
    );
    for (idx, h) in hits.iter().enumerate() {
        let a = &h.atom;
        out.push_str(&format!(
            "[META-{}] {} ({}) | status={} | owner={} | execution_authority=false\n",
            idx + 1,
            a.canonical_name_ko,
            a.atom_id,
            a.status,
            a.owner
        ));
        out.push_str(&format!("Definition: {}\n", a.core_definition_ko));
        if !a.disambiguation_not.is_empty() {
            out.push_str(&format!(
                "DO NOT confuse with: {}\n",
                a.disambiguation_not.join(", ")
            ));
        }
        for fact in a.grammar_facts_ko.iter().take(4) {
            out.push_str(&format!("Fact: {fact}\n"));
        }
        for b in a.boundaries_ko.iter().take(3) {
            out.push_str(&format!("Boundary: {b}\n"));
        }
        for s in a.sources.iter().take(2) {
            out.push_str(&format!(
                "Source: {} (L{}-L{}, {})\n",
                s.path, s.line_start, s.line_end, s.content_hash
            ));
        }
        out.push('\n');
    }
    out
}

/// Builds honest L0-Meta citation entries for the Console chat UI with dual path + content_hash
/// independent-lineage deduplication. Never fabricates citations on empty hits.
pub fn build_meta_citations_json(hits: &[SelfKnowledgeHit]) -> Vec<Value> {
    let mut cites = Vec::new();
    let mut id_counter: usize = 1;
    let mut seen_paths = BTreeSet::new();
    let mut seen_hashes = BTreeSet::new();

    for hit in hits {
        let atom = &hit.atom;
        for src in &atom.sources {
            let dedup_key = format!("{}#{}", src.path, src.line_start);
            if !seen_paths.insert(dedup_key) {
                continue;
            }
            if !src.content_hash.is_empty() && !seen_hashes.insert(src.content_hash.clone()) {
                continue;
            }
            cites.push(json!({
                "id": id_counter,
                "label": format!(
                    "FDAI 제품 지식 · {} ({}:L{})",
                    atom.canonical_name_ko, src.path, src.line_start
                ),
                "ref_id": format!("meta:{}", atom.atom_id),
                "panel_id": "knowledge",
                "item_id": src.path,
                "source_layer": "l0_meta_self_knowledge",
                "source_kind": src.source_kind,
                "authority_role": src.authority_role,
                "status": atom.status,
                "content_hash": src.content_hash,
                "execution_authority": false,
                "href": "/governance/knowledge",
            }));
            id_counter += 1;
            if cites.len() >= 5 {
                return cites;
            }
        }
    }
    cites
}
