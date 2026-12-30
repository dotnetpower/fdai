// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Included by part4_friendly_safe_summary_fallba.rs to keep the parent source below the 2,000-line SRP ceiling.
pub(super) fn build_conversational_reply(
    req: &ParsedStreamRequest,
    kind: ConversationalKind,
    history_turns: usize,
) -> (String, Vec<Value>, Option<Value>, Vec<String>, &'static str) {
    let english =
        is_english_dominant_prompt(&req.raw_prompt);
    let followups = if english {
        vec![
            "/risks Summarize active incidents and top risks".to_string(),
            "/ontology Inspect observed resource topology".to_string(),
            "/approvals Check pending approvals and safeguards".to_string(),
        ]
    } else {
        vec![
            "/risks 현재 진행 중인 인시던트와 우선 리스크 요약해 줘".to_string(),
            "/ontology 관측 중인 리소스 분포와 연결 관계 알려줘".to_string(),
            "/approvals 승인 대기 항목과 7대 안전장치 확인해 줘".to_string(),
        ]
    };

    let answer = match kind {
        ConversationalKind::Greeting => {
            if english {
                if history_turns > 0 {
                    "Hello again! I'm **Bragi**, your FDAI operations assistant. What would you like to check next: active incidents, resource topology, pending approvals, or recent audit records?".to_string()
                } else {
                    "Hello! I'm **Bragi**, the FDAI operational assistant.\n\nFeel free to ask me naturally about your environment, or try a quick command:\n- `/risks`: Active incidents and top operational risks\n- `/approvals`: Pending human approvals and the 7 safeguards\n- `/ontology`: Observed resources and dependency lineage\n- `/trace`: Recent audit ledger and policy activity\n\nWhat can I help you look into today?".to_string()
                }
            } else if history_turns > 0 {
                "안녕하세요! 계속 이어서 도와드릴게요. 현재 진행 중인 인시던트, 리소스 연결 관계, 승인 대기 항목, 최근 감사 기록 중 어떤 내용을 먼저 살펴볼까요?".to_string()
            } else {
                "안녕하세요! FDAI 운영 어시스턴트 **Bragi**입니다.\n\n운영 현황이나 궁금한 점을 편하게 말씀해 주세요. 바로 확인하실 수 있는 대표 질문은 다음과 같습니다:\n- `/risks`: 진행 중인 인시던트와 우선 대응 리스크 요약\n- `/approvals`: 승인 대기 항목과 7대 안전장치 상태 점검\n- `/ontology`: 관측 중인 리소스 분포와 연결 계통 조회\n- `/trace`: 최근 운영 이력 활동과 운영 규칙 확인\n\n무엇부터 살펴볼까요?".to_string()
            }
        }
        ConversationalKind::ThanksOrAck => {
            if english {
                "You're welcome! Let me know anytime if you want to inspect incidents, resource relationships, approvals, or audit history.".to_string()
            } else {
                "네, 도움이 되어 다행입니다! 추가로 점검할 리소스나 인시던트, 감사 기록이 있으면 언제든 편하게 물어봐 주세요.".to_string()
            }
        }
        ConversationalKind::IdentityOrCapability => {
            if english {
                "I'm **Bragi**, FDAI's read-only operational explanation assistant.\n\nI can help you inspect live observed resources and topology (`/ontology`), summarize active incidents and risks (`/risks`), check pending approval requests and the 7 safeguards (`/approvals`), and trace audit ledger events (`/trace`). I never mutate infrastructure directly from chat; any change goes through the approval queue (`/operations/hil-queue`).".to_string()
            } else {
                "저는 FDAI 자율 운영 제어 평면의 조회 전용 어시스턴트 **Bragi**입니다.\n\n- **리소스 · 계통 조회** (`/ontology`): 실측 온톨로지 리소스와 연결 관계(IQL) 확인\n- **리스크 · 인시던트 요약** (`/risks`): 진행 중인 인시던트와 우선 대응 항목 정리\n- **승인 · 안전장치 확인** (`/approvals`): 7대 안전장치 검증 상태와 승인 대기열 안내\n- **감사 · 실행 추적** (`/trace`): 2단계 운영 이력과 발동된 운영 규칙 요약\n\n채팅에서는 인프라를 직접 변경하지 않으며, 모든 변경은 승인 대기열(`/operations/hil-queue`)의 명시적 승인을 통해서만 실행됩니다.".to_string()
            }
        }
        ConversationalKind::UserIdentity => {
            if english {
                "For privacy and least-privilege boundaries, AI Chat does not read, store, or guess your personal identity, email, private notes, or cross-session personal memory.\n\nYou are connected to the FDAI Operations Console as an active **operator session** (with access scoped to this session's conversation history only). To inspect your signed-in account, role bindings, and permissions, open **Settings > Users & Access (`/settings/iam`)**.\n\nAsk me anytime if you'd like to check active incidents, observed resources, pending approvals, or audit history!".to_string()
            } else {
                "채팅 세션은 최소 권한·프라이버시 경계에 따라 사용자님의 개인 이름, 이메일, 팀원 명단, 개인 메모나 이전 세션의 사적인 기억을 임의로 읽거나 추측하지 않습니다.\n\n현재 FDAI 운영 콘솔에 연결된 **운영자 세션**으로 대화 중이며(현재 세션 내 대화 문맥만 참조), 로그인된 계정·역할·권한 정보는 **설정 > 사용자 · 권한 (`/settings/iam`)** 화면에서 직접 확인하실 수 있습니다.\n\n진행 중인 인시던트, 리소스 현황, 승인 대기 항목이나 궁금한 점이 있으면 편하게 말씀해 주세요!".to_string()
            }
        }
        ConversationalKind::PingOrTest => {
            if english {
                "Loud and clear! Bragi chat is responsive and ready. Ask me anything about your operational posture whenever you're ready.".to_string()
            } else {
                "잘 들리고 있습니다! Bragi 채팅 응답 채널이 정상 동작 중입니다. 점검하고 싶은 운영 현황이나 질문을 입력해 주세요.".to_string()
            }
        }
        ConversationalKind::GeneralOpenEnded | ConversationalKind::Operational => {
            let preview: String = req.prompt.trim().chars().take(60).collect();
            if english {
                format!(
                    "I received your message (\"{preview}\").\n\nRight now Console v1 is running in **local operational ledger mode** without an active upstream conversational AI model (`operator-service` LLM), so open-ended general Q&A isn't available in this standalone mode. I can still answer live operational questions about your observed resources, incidents, approvals, policies, and audit records right away!"
                )
            } else {
                format!(
                    "말씀하신 내용(\"{preview}\")을 확인했습니다.\n\n현재 Console v1는 상위 AI 대화 모델(`operator-service` LLM) 없이 **로컬 운영 원장 조회 모드**로 단독 실행 중이라, 일반적인 자유 주제 대화에는 직접 답하기 어렵습니다.\n\n대신 현재 연결된 실측 운영 데이터를 바탕으로 인시던트, 리소스 연결 관계, 승인 대기, 운영 이력 질문에는 바로 답변해 드릴 수 있습니다. 아래 추천 질문을 눌러보시거나 운영 관련 질문을 입력해 주세요."
                )
            }
        }
    };

    let topic = if matches!(kind, ConversationalKind::GeneralOpenEnded) {
        "general_chat"
    } else {
        "chitchat"
    };
    (answer, Vec::new(), None, followups, topic)
}

pub(super) fn intent_label_for_topic(topic: &str) -> &'static str {
    match topic {
        "chitchat" => "일반 대화 · 인사",
        "general_chat" => "일반 대화 · 안내",
        "help" => "명령 및 사용 안내",
        "resource_groups" => "리소스 그룹 목록 · 분포 조회",
        "inventory_types" => "리소스 유형 · 리전별 인벤토리 집계",
        "resource_states" => "리소스 운영 · 전원 · 장애 상태 점검",
        "recent_changes" => "최근 24시간 변경 · 데이터 신선도 조회",
        "governance_rag" => "거버넌스 문서 · RAG 근거 검색",
        "security" => "보안 · 컴플라이언스 포스처 점검",
        "iam_identity" => "구독 RBAC · 사용자 주체 현황 및 미관측 경계",
        "risks" => "리스크 · 인시던트 우선순위 분석",
        "hil" => "승인 요청 · 7대 안전장치 검증",
        "rules" => "운영 규칙 · 정책 준수 평가",
        "trace" => "운영 이력 · 실행 추적 조회",
        "focused_item" => "선택 항목 · 운영 원장 분석",
        "live_monitor" => "실시간 모니터링 · 관측 소스 헬스 요약",
        "telemetry_unavailable" => "미수집 실시간 지표 경계 진단",
        "unavailable" => "미수집 지표 진단",
        "policy_blocked" => "조회 전용 경계 차단",
        _ => "온톨로지 리소스 · 계통 분석",
    }
}

pub(super) fn iql_quote_literal(raw: &str) -> String {
    let escaped = raw.replace('\\', "\\\\").replace('\'', "\\'");
    format!("'{escaped}'")
}

pub(super) fn derive_ontology_iql(
    q: &crate::repos::chat::ChatExecutedQuery,
    ev: &ChatDbEvidence,
) -> String {
    if q.stage == "ontology_links" {
        if !ev.matched_resources.is_empty() {
            let ids: Vec<String> = ev
                .matched_resources
                .iter()
                .take(5)
                .map(|r| iql_quote_literal(&r.id))
                .collect();
            let in_list = ids.join(", ");
            return format!(
                "ontology_link\n| where from_id in ({in_list}) or to_id in ({in_list})\n| sort created_at desc\n| limit 8"
            );
        }
        return "ontology_link\n| sort created_at desc\n| limit 6".to_string();
    }
    if ev.keywords.is_empty() {
        "ontology_resource\n| where object_type == 'Resource'\n| sort updated_at desc\n| limit 6"
            .to_string()
    } else {
        let conds: Vec<String> = ev
            .keywords
            .iter()
            .take(4)
            .map(|kw| {
                let lit = iql_quote_literal(kw);
                format!("(name ~ {lit} or object_type ~ {lit} or id ~ {lit})")
            })
            .collect();
        format!(
            "ontology_resource\n| where {}\n| sort updated_at desc\n| limit 6",
            conds.join(" or ")
        )
    }
}

/// Names the operator service reports when no model is bound. Its `/chat/stream` then returns a
/// fixed English sentence, unrelated to the question, and marks it as verified.
pub(super) fn is_runtime_placeholder_model(model: &str) -> bool {
    matches!(
        model.trim(),
        "rust-axum-runtime" | "deterministic-runtime" | "rust-axum-native"
    )
}

/// The service was reached, but nothing it sent answers the question.
pub(super) fn no_model_answer_result(status: u16) -> UpstreamStreamResult {
    UpstreamStreamResult {
        reachable: true,
        status,
        answer: None,
        model: None,
        source: None,
        usage: None,
        verification: None,
        prompt: None,
        elapsed_ms: 0,
    }
}

/// True only when the operator service reports a real model binding.
pub(super) fn chat_model_connected(health: &Value) -> bool {
    let text = |key: &str| health.get(key).and_then(Value::as_str).unwrap_or("").trim();
    health.get("available").and_then(Value::as_bool) == Some(true)
        && !text("model").is_empty()
        && !is_runtime_placeholder_model(text("model"))
        && !is_runtime_placeholder_model(text("mode"))
}

/// FDAI's own limit for the use of models is reached.
pub(super) const MODEL_LIMIT: u16 = 524;

/// How a call of the model ended, from the error that the operator reported.
pub(super) fn status_of_failed_call(error: &Value) -> u16 {
    match error.pointer("/error/code").and_then(Value::as_str) {
        Some("model_unreachable") => MODEL_UNREACHABLE,
        Some("model_budget_reached") => MODEL_LIMIT,
        _ => error.pointer("/error/status").and_then(Value::as_u64).and_then(|s| u16::try_from(s).ok()).unwrap_or(502),
    }
}

pub(super) const NO_MODEL_ANSWER_REASON: &str = "no_model_answer";

/// Plain statement that no model answered and, when it is known, why. `has_records` tells whether ledger
/// records follow it, and `status` how the call ended.
pub(super) fn no_model_answer_notice(english: bool, has_records: bool, status: u16) -> String {
    let title = if english { "No AI model answer" } else { "AI 모델 답변 없음" };
    let reason = match (english, status) {
        (true, MODEL_UNREACHABLE) => MODEL_UNREACHABLE_EN,
        (false, MODEL_UNREACHABLE) => MODEL_UNREACHABLE_KO,
        (true, MODEL_LIMIT) => "The limit that FDAI sets for the use of AI models is reached. Answers come again when earlier use is an hour or a day old.",
        (false, MODEL_LIMIT) => "FDAI에 정해 둔 AI 모델 사용량 한도에 도달했습니다. 앞서 쓴 양이 한도 기간(1시간 또는 하루)을 지나면 다시 답합니다.",
        (true, _) => "No AI model answered this question.",
        (false, _) => "이 질문에 답한 AI 모델이 없습니다.",
    };
    let records = match (english, has_records) {
        (true, true) => " The text below only lists records read from the operational ledger, without model analysis.",
        (false, true) => " 아래는 모델 분석 없이 운영 원장에서 읽은 내용만 정리했습니다.",
        _ => "",
    };
    format!("> **[{title}]** {reason}{records}")
}

pub(super) const MODEL_UNREACHABLE_EN: &str =
    "FDAI cannot connect to the AI model: the network between them is blocked. [System diagnostics](/settings/diagnostics) shows the blocked address.";
pub(super) const MODEL_UNREACHABLE_KO: &str =
    "FDAI에서 AI 모델까지 네트워크가 연결되지 않습니다. 막힌 주소는 [시스템 상태 진단](/settings/diagnostics)에서 볼 수 있습니다.";

/// Saved turns may still hold the runtime's fixed sentence as a measured answer. Show them as
/// unanswered; the stored record itself is not changed.
pub(super) fn mark_turns_without_model_answer(session: &mut Value) {
    let Some(turns) = session.get_mut("turns").and_then(Value::as_array_mut) else {
        return;
    };
    for turn in turns.iter_mut().filter_map(Value::as_object_mut) {
        if !turn
            .get("model")
            .and_then(Value::as_str)
            .is_some_and(is_runtime_placeholder_model)
        {
            continue;
        }
        let english = turn
            .get("user_message")
            .and_then(Value::as_str)
            .is_some_and(is_english_dominant_prompt);
        turn.insert(
            String::from("assistant_answer"),
            json!(no_model_answer_notice(english, false, 200)),
        );
        turn.insert(String::from("measurement_status"), json!("not-measured"));
        turn.insert(String::from("source"), json!("console-v1-rust"));
        turn.insert(String::from("citations"), json!([]));
        turn.insert(String::from("trajectory"), json!([]));
        for key in [
            "model",
            "proposal_draft",
            "session_insight",
            "constitutional",
            "verification",
        ] {
            if turn.contains_key(key) {
                turn.insert(String::from(key), Value::Null);
            }
        }
    }
}
