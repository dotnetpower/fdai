// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* =======================================================================
       WORK COPY: one plain title and one plain sentence for every recorded kind of work.
       Lists, timelines and drawers all read this table, so the same record has the same name everywhere.
       ======================================================================= */
    const isEnUi = () => Boolean(window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn());
    const T = (ko, en) => (isEnUi() ? en : ko);
    const HANGUL_RE = /[가-힣]/;
    /** Translated catalog text; on the English screen a text without a translation gives the fallback instead of Korean. */
    const textOr = (ko, fallbackEn) => {
      const out = i18nText(ko);
      return isEnUi() && HANGUL_RE.test(out) ? (fallbackEn || "") : out;
    };
    const countText = (n) => T(`${Number(n).toLocaleString()}건`, Number(n).toLocaleString());

    // <agent-work-text>
    const REASON_KO = {
      no_rule_matches_resource_and_signal_type: "해당 리소스·신호 유형에 일치하는 운영 규칙 없음",
      no_rule_denied: "차단 정책 위반 없음 (준수 확인)",
      dispatch_unavailable: "외부 승인 알림 채널 미구성 (콘솔 대기열 유지)",
      abstain: "증거 보수 판단 (실행 유보)",
      hil_required: "고위험 또는 변경 수반 작업으로 담당자 승인 필요",
      policy_denied: "보안·거버넌스 정책에 의해 차단됨",
      shadow_only: "관찰 전용 모드 (실제 변경 미실행)",
      api_server_public: "AKS API 서버가 공용 인터넷에 노출됨",
      no_private_endpoint: "프라이빗 엔드포인트가 구성되지 않음",
      purge_protection_disabled: "영구 삭제 보호(Purge Protection)가 비활성화됨",
      ha_disabled: "고가용성(HA) 구성이 비활성화됨",
      high_availability_disabled: "고가용성(HA) 구성이 비활성화됨",
      ha_not_zone_redundant: "영역 중복 고가용성(Zone-Redundant HA) 미구성",
      no_managed_identity: "관리 ID(Managed Identity)가 할당되지 않음",
      managed_identity_missing: "관리 ID(Managed Identity)가 할당되지 않음",
      "missing_required_tag:owner": "필수 소유자(owner) 태그 누락",
      "missing_required_tag:cost_center": "필수 비용센터(cost_center) 태그 누락",
      "missing_required_tag:environment": "필수 환경(environment) 태그 누락"
    };
    /** `kind: [title ko, title en, sentence ko, sentence en]`. */
    const WORK_TEXT = {
      "control_loop.t0_evaluate": ["규칙 위반 판정", "Rule check verdict", "등록된 규칙과 비교해 어떻게 처리할지 판정했습니다.", "Compared the finding with the registered rules and decided how to handle it."],
      "control_loop.t0_match": ["규칙 일치 확인", "Rule match", "등록된 규칙과 맞는지 확인했습니다.", "Checked whether a registered rule applies."],
      "control_loop.t1_evaluate": ["비슷한 과거 사례 비교", "Comparison with past cases", "비슷한 과거 사례와 비교해 판정했습니다.", "Compared the finding with similar past cases."],
      "control_loop.t2_reason": ["AI 추가 판단", "AI review", "규칙만으로 판단하기 어려워 AI로 한 번 더 검토했습니다.", "The rules were not enough, so an AI model reviewed it."],
      "control_loop.abstain": ["판단 보류", "Decision held back", "근거가 부족하거나 맞는 규칙이 없어 조치하지 않았습니다.", "Took no action because no rule applied or the evidence was too thin."],
      "control_loop.compliant": ["이상 없음 확인", "No problem found", "규칙에 어긋나는 점이 없음을 확인했습니다.", "Confirmed that nothing breaks the rule."],
      "measurement.control_loop.v1": ["판정 과정 측정", "Decision run measured", "판정에 걸린 시간과 결과를 측정해 남겼습니다.", "Recorded how long the decision took and how it ended."],
      "measurement.control_loop": ["판정 과정 측정", "Decision run measured", "판정에 걸린 시간과 결과를 측정해 남겼습니다.", "Recorded how long the decision took and how it ended."],
      "risk_gate.unified": ["위험도 판정", "Risk check", "조치해도 안전한지 위험도를 판정했습니다.", "Judged whether an action would be safe."],
      "analyzer.finding.detected": ["규칙 위반 발견", "Rule violation found", "자산을 점검해 규칙 위반을 찾았습니다.", "Found a rule violation while checking the resource."],
      "ontology.finding.open": ["해결되지 않은 위반", "Open finding", "아직 해결되지 않은 위반으로 표시했습니다.", "Marked the finding as still open."],
      "ontology.resource.projected": ["자산 관계도에 반영", "Resource map updated", "자산의 최신 상태를 관계도에 반영했습니다.", "Wrote the latest state of the resource to the resource map."],
      "azure.resource_graph.observe": ["Azure 자산 확인", "Azure resource read", "Azure에서 자산의 지금 상태를 읽었습니다.", "Read the current state of the resource from Azure."],
      "azure.resource_graph.poll": ["Azure 자산 전체 확인", "Full Azure resource check", "Azure 자산 목록 전체를 다시 읽었습니다.", "Read the whole Azure resource list again."],
      "azure.arm.fast_poll": ["Azure 자산 빠른 확인", "Quick Azure resource check", "Azure 자산이 바뀌었는지 빠르게 확인했습니다.", "Checked quickly whether Azure resources changed."],
      "azure.resource_graph.tombstone": ["삭제된 자산 표시", "Deleted resource marked", "Azure에서 사라진 자산을 삭제된 것으로 표시했습니다.", "Marked a resource that is gone from Azure as deleted."],
      "inventory.observer.sync": ["Azure 자산 목록 맞춤", "Azure resource list synced", "Azure 자산 목록을 최신 상태로 맞췄습니다.", "Brought the Azure resource list up to date."],
      "azure.monitor.metrics.read": ["성능 지표 확인", "Metrics read", "Azure Monitor에서 성능 지표를 읽었습니다.", "Read performance metrics from Azure Monitor."],
      "azure.log_analytics.query": ["로그 조회", "Log query", "Log Analytics에서 로그를 조회했습니다.", "Queried logs in Log Analytics."],
      "fdai.rule_evaluator.tick": ["전체 규칙 점검", "All rules checked", "등록된 규칙 전체를 다시 점검했습니다.", "Checked every registered rule again."],
      "observation_campaign.metrics": ["정기 점검: 성능 지표", "Regular check: metrics", "성능 지표를 정기 점검했습니다.", "Ran the regular check of performance metrics."],
      "observation_campaign.logs": ["정기 점검: 운영 로그", "Regular check: logs", "운영 로그를 정기 점검했습니다.", "Ran the regular check of operation logs."],
      "observation_campaign.guest-logs": ["정기 점검: 서버 안의 로그", "Regular check: guest logs", "서버 안에서 남긴 로그를 정기 점검했습니다.", "Ran the regular check of logs from inside the servers."],
      "observation_campaign.rules": ["정기 점검: 운영 규칙", "Regular check: rules", "자산이 운영 규칙을 지키는지 정기 점검했습니다.", "Ran the regular check of resources against the rules."],
      "observation_campaign.activity-log": ["정기 점검: 변경 기록", "Regular check: activity log", "Azure 변경 기록을 정기적으로 모았습니다.", "Collected the Azure activity log."],
      "observation_campaign.inventory": ["정기 점검: 자산 목록", "Regular check: resource list", "Azure 자산 목록을 정기 점검했습니다.", "Ran the regular check of the Azure resource list."],
      "observation_campaign.cost": ["정기 점검: 비용", "Regular check: cost", "비용 변화를 정기 점검했습니다.", "Ran the regular check of cost."],
      "observation_campaign.recovery": ["정기 점검: 복구 준비", "Regular check: recovery", "복구할 수 있는 상태인지 정기 점검했습니다.", "Ran the regular check that recovery is possible."],
      "observation_campaign.resource-health": ["정기 점검: 자산 상태", "Regular check: resource health", "Azure가 알려 주는 자산 상태를 정기 점검했습니다.", "Ran the regular check of resource health reported by Azure."],
      "observation_campaign.service-health": ["정기 점검: Azure 서비스 상태", "Regular check: service health", "Azure 서비스 장애와 공지를 정기 점검했습니다.", "Ran the regular check of Azure outages and notices."],
      "observation_campaign.network-config": ["정기 점검: 네트워크 구성", "Regular check: network setup", "네트워크 구성을 정기 점검했습니다.", "Ran the regular check of the network setup."],
      "observation-campaign.source-transition": ["점검 원천 상태 변경", "Check source changed state", "정기 점검이 읽는 원천의 상태가 바뀌었습니다.", "A source read by the regular checks changed state."],
      "hil.requested": ["담당자 승인 요청", "Approval requested", "담당자의 승인이 필요해 요청을 올렸습니다.", "Asked a person to approve the action."],
      "hil.approved": ["담당자 승인", "Approved", "담당자가 승인했습니다.", "A person approved the action."],
      "hil.rejected": ["담당자 반려", "Rejected", "담당자가 반려했습니다.", "A person rejected the action."],
      "hil.timeout": ["승인 기한 지남", "Approval expired", "정해진 시간 안에 승인이 없어 요청이 끝났습니다.", "The request ended because nobody approved it in time."],
      "hil.expired": ["승인 기한 지남", "Approval expired", "정해진 시간 안에 승인이 없어 요청이 끝났습니다.", "The request ended because nobody approved it in time."],
      "hil.request.dispatch_unavailable": ["승인 알림을 보내지 못함", "Approval notice not sent", "연결된 알림 채널이 없어 승인 알림을 보내지 못했습니다. 요청은 콘솔에 남아 있습니다.", "No notification channel is connected, so the notice was not sent. The request stays in the console."],
      "hil.aks_observer.owner_immediate_approve": ["소유자 즉시 승인", "Approved by the owner", "소유자가 바로 승인했습니다.", "The owner approved it right away."],
      "agent.action_run.planned": ["조치 계획 작성", "Action planned", "조치 계획을 만들었습니다. 아직 실행하지 않았습니다.", "Prepared an action plan. Nothing has run yet."],
      "agent.action_run.awaiting_approval": ["조치 승인 대기", "Action waiting for approval", "조치 계획이 담당자 승인을 기다립니다. 아직 실행하지 않았습니다.", "The action plan waits for a person to approve it. Nothing has run yet."],
      "agent.action_run.recommended": ["권장 조치 안내", "Action recommended", "문제를 고칠 방법을 권장 조치로 남겼습니다. 리소스는 바꾸지 않았습니다.", "Left the fix as a recommended action. No resource was changed."],
      "agent.action_run.superseded": ["이전 조치 계획 대체", "Older plan replaced", "더 새로운 계획이 나와 이 계획은 쓰지 않습니다.", "A newer plan replaced this one."],
      "agent.action_run.recorded": ["조치 결과 기록", "Action result recorded", "조치가 어떻게 끝났는지 남겼습니다.", "Recorded how the action ended."],
      "agent.rollback": ["되돌리기 준비", "Rollback prepared", "문제가 생기면 되돌릴 방법을 미리 준비했습니다.", "Prepared a way back in case the action causes a problem."],
      "agent.drift": ["설정 변화 감지", "Setting change detected", "자산의 설정이 기준에서 벗어난 것을 찾았습니다.", "Noticed that the settings of a resource moved away from the baseline."],
      "agent.anomaly": ["이상 징후 감지", "Anomaly detected", "평소와 다른 움직임을 찾았습니다.", "Noticed behaviour that differs from normal."],
      "agent.event": ["변경 신호 접수", "Change signal received", "들어온 변경 신호를 접수했습니다.", "Received a change signal."],
      "agent.prospective-lineage": ["변경 영향 예상", "Change impact estimated", "이 변경이 어디에 영향을 주는지 미리 정리했습니다.", "Worked out in advance what the change would affect."],
      "agent.handoff-escalation": ["담당자에게 알림", "Escalated to a person", "사람이 확인해야 할 일이라 담당자에게 알렸습니다.", "Told a person, because this needs a human look."],
      "agent.agent-health": ["에이전트 상태 변경", "Agent state changed", "에이전트의 작동 상태가 바뀌었습니다.", "The running state of an agent changed."],
      "agent.state-snapshot": ["상태 저장", "State saved", "나중에 비교할 수 있도록 지금 상태를 저장했습니다.", "Saved the current state for later comparison."],
      "agent.context-index": ["운영 기록 색인", "Context indexed", "나중에 찾을 수 있도록 운영 기록을 색인했습니다.", "Indexed operation records so they can be found later."],
      "agent.issue": ["확인할 일 등록", "Issue recorded", "이어서 확인할 일로 등록했습니다.", "Recorded something to follow up."],
      "agent.cost-anomaly": ["비용 이상 감지", "Cost anomaly detected", "평소보다 비용이 크게 달라진 것을 찾았습니다.", "Noticed that cost differs clearly from normal."],
      "agent.resilience-score": ["복원력 점수 계산", "Resilience scored", "장애를 얼마나 잘 견디는지 점수를 계산했습니다.", "Scored how well the system would survive a failure."],
      "agent.chaos-experiment": ["장애 대비 실험 제안", "Failure drill proposed", "장애에 대비한 실험을 제안했습니다. 승인 전에는 실행하지 않습니다.", "Proposed a failure drill. It does not run without approval."],
      "agent.policy": ["규칙 초안 작성", "Rule draft written", "새 규칙의 초안을 만들었습니다. 아직 적용하지 않았습니다.", "Drafted a new rule. It is not in use yet."],
      "agent.rule-candidate": ["새 규칙 제안", "New rule proposed", "반복되는 신호를 보고 새 규칙을 제안했습니다.", "Proposed a new rule because a signal keeps coming back."],
      "agent.capacity-forecast": ["용량 예측", "Capacity forecast", "용량이 언제 모자랄지 예측했습니다.", "Estimated when capacity will run short."],
      "agent.anomaly.resolved": ["이상 해소 확인", "Anomaly cleared", "이상 징후가 사라진 것을 확인했습니다.", "Confirmed that the anomaly is gone."],
      "incident.open": ["장애 등록", "Incident opened", "확인이 필요한 장애로 등록했습니다.", "Opened an incident that needs a look."],
      "operations.incident.intervention": ["장애에 사람이 개입", "Person stepped into an incident", "담당자가 장애 처리에 직접 개입한 내용을 남겼습니다.", "Recorded that a person stepped into the incident."],
      "rca.hypothesis": ["원인 추정", "Possible cause found", "모은 근거로 가능한 원인을 추정했습니다.", "Suggested a possible cause from the evidence."],
      "runtime.operational-state-recorded": ["작동 상태 기록", "Running state recorded", "FDAI의 작동 상태를 남겼습니다.", "Recorded the running state of FDAI."],
      "pantheon.deliberation.sealed": ["에이전트 토론 결과 보관", "Agent discussion kept", "에이전트들이 함께 검토한 결과를 보관했습니다.", "Kept the result of a discussion between agents."],
      "chat_question": ["채팅 질문 기록", "Chat question recorded", "채팅에서 받은 질문을 남겼습니다.", "Recorded a question asked in chat."],
      "chat_session_save": ["대화 저장", "Chat saved", "채팅 대화를 저장했습니다.", "Saved a chat conversation."],
      "semantic.graph_evidence_refresh": ["답변 근거 갱신", "Answer sources refreshed", "채팅 답변에 쓰는 근거를 최신으로 바꿨습니다.", "Refreshed the sources used for chat answers."],
      "handover.readiness.observed": ["인수인계 준비 확인", "Handover readiness checked", "인수인계에 필요한 준비가 되었는지 확인했습니다.", "Checked whether handover is ready."],
      "observer.deployment.refreshed": ["배포 정보 갱신", "Deployment details refreshed", "배포된 구성 정보를 최신으로 바꿨습니다.", "Refreshed the details of the deployment."],
      "audit.record": ["운영 이력 기록", "Operation recorded", "운영 이력을 바꿀 수 없는 형태로 남겼습니다.", "Kept the operation in a record that cannot be changed."],
      "createwebsite": ["웹 앱 만들기 감지", "Web app creation seen", "Azure에서 웹 앱을 만든 기록을 읽었습니다.", "Read an Azure record of a web app being created."],
      "deletewebsite": ["웹 앱 삭제 감지", "Web app deletion seen", "Azure에서 웹 앱을 지운 기록을 읽었습니다.", "Read an Azure record of a web app being deleted."],
      "settings.onboarding.azure_scope_put": ["관리할 Azure 범위 변경", "Azure scope changed", "FDAI가 볼 Azure 범위가 바뀌었습니다.", "The Azure scope FDAI watches was changed."]
    };

    /** Kinds with a common beginning, checked in order after the table above. */
    const WORK_PREFIX_TEXT = [
      [/^settings\./, ["콘솔 설정 변경", "Console setting changed", "콘솔 설정이 바뀐 것을 남겼습니다.", "Recorded a change to the console settings."]],
      [/^startup_readiness\./, ["시작 준비 확인", "Startup check", "FDAI가 시작할 준비가 되었는지 확인했습니다.", "Checked that FDAI was ready to start."]],
      [/^observation_campaign[.:]/, ["정기 점검", "Regular check", "정기 점검을 했습니다.", "Ran a regular check."]],
      [/^microsoft\.resourcehealth\//, ["Azure 상태 알림 접수", "Azure health notice", "Azure가 보낸 상태 알림을 읽었습니다.", "Read a health notice from Azure."]],
      [/^microsoft\.advisor\//, ["Azure 권장 사항 접수", "Azure recommendation", "Azure Advisor의 권장 사항을 읽었습니다.", "Read a recommendation from Azure Advisor."]],
      [/^microsoft\..*\/delete(?:\/action)?$/, ["Azure 자산 삭제 감지", "Azure deletion seen", "Azure에서 자산을 지운 기록을 읽었습니다.", "Read an Azure record of a deletion."]],
      [/^microsoft\..*\/write(?:\/action)?$/, ["Azure 자산 변경 감지", "Azure change seen", "Azure에서 자산을 만들거나 바꾼 기록을 읽었습니다.", "Read an Azure record of a creation or change."]],
      [/^microsoft\./, ["Azure 작업 감지", "Azure operation seen", "Azure에서 일어난 작업 기록을 읽었습니다.", "Read an Azure record of an operation."]],
      [/^hil\./, ["승인 절차 기록", "Approval step recorded", "승인 절차의 진행을 남겼습니다.", "Recorded a step of the approval."]],
      [/^aks_observer\./, ["AKS 점검 도구 배포", "AKS checker deployment", "AKS 점검 도구를 배포하는 과정을 남겼습니다.", "Recorded a step of deploying the AKS checker."]],
      [/^incident\./, ["장애 진행 기록", "Incident update", "장애의 진행 상황을 남겼습니다.", "Recorded progress on an incident."]]
    ];

    /** English names of the record types an agent owns (Korean names are in OBJECT_TYPE_KO). */
    function objectTypeWords(type) {
      if (type === "Drift") return "Changed setting";
      const words = String(type || "").replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase();
      return words.charAt(0).toUpperCase() + words.slice(1);
    }
    const OBJECT_TYPE_EXTRA_KO = { AgentHealth: "에이전트 상태", PostTurnReview: "답변 품질 검토" };

    /** Name of a record type in the language of the screen, never the internal type name in Korean. */
    function objectTypeText(type) {
      const key = String(type || "").trim();
      const ko = OBJECT_TYPE_EXTRA_KO[key] || (typeof OBJECT_TYPE_KO === "object" ? OBJECT_TYPE_KO[key] : "");
      return T(ko || objectTypeWords(key), objectTypeWords(key));
    }

    /** `[title ko, title en, sentence ko, sentence en]` for any recorded kind. */
    function workCopy(rawKind) {
      const kind = String(rawKind || "").trim().toLowerCase();
      if (!kind) return ["운영 작업 기록", "Operation record", "운영 작업을 남겼습니다.", "Recorded an operation."];
      if (WORK_TEXT[kind]) return WORK_TEXT[kind];
      const run = kind.match(/^agent\.action_run\.(.+)$/);
      if (run) return WORK_TEXT["agent.action_run.recorded"];
      const typed = kind.match(/^(?:object|agent)\.([a-z-]+)$/);
      if (typed) {
        const same = WORK_TEXT[`agent.${typed[1]}`];
        if (same) return same;
        const type = typed[1].split("-").map((w) => w.charAt(0).toUpperCase() + w.slice(1)).join("");
        const ko = OBJECT_TYPE_EXTRA_KO[type] || (typeof OBJECT_TYPE_KO === "object" ? OBJECT_TYPE_KO[type] : "");
        const en = objectTypeWords(type);
        if (typed[1] === "change") return ["자산 변경 감지", "Resource change seen", "자산이 바뀐 것을 감지해 다른 에이전트에 알렸습니다.", "Noticed that a resource changed and told the other agents."];
        if (typed[1] === "action-run") return ["조치 진행 기록", "Action progress recorded", "조치가 어디까지 진행되었는지 남겼습니다.", "Recorded how far the action got."];
        if (typed[1] === "verdict") return ["판정 결과 전달", "Verdict passed on", "판정 결과를 다음 에이전트에 넘겼습니다.", "Passed the verdict to the next agent."];
        if (typed[1] === "audit-entry") return ["운영 이력 기록", "Operation recorded", "운영 이력을 바꿀 수 없는 형태로 남겼습니다.", "Kept the operation in a record that cannot be changed."];
        if (typed[1] === "approval") return ["승인 진행 기록", "Approval progress recorded", "승인 요청의 진행을 남겼습니다.", "Recorded the progress of an approval request."];
        if (ko) return [`${ko} 기록`, `${en} recorded`, `${ko} 내용을 남겼습니다.`, `Recorded this ${en.toLowerCase()}.`];
      }
      const pre = WORK_PREFIX_TEXT.find(([rx]) => rx.test(kind));
      if (pre) return pre[1];
      const older = typeof AGENT_ACTION_KO === "object" ? AGENT_ACTION_KO[kind] : "";
      if (older) return [older, "", "", ""];
      return ["운영 작업 기록", "Operation record", "운영 작업을 남겼습니다.", "Recorded an operation."];
    }
    const workTitleKo = (kind) => workCopy(kind)[0];
    function workTitleText(kind) {
      const [ko, en] = workCopy(kind);
      return isEnUi() ? (en || textOr(ko, "Operation record")) : ko;
    }
    function workSentenceText(kind) {
      const [ko, , koS, enS] = workCopy(kind);
      return isEnUi() ? enS : (koS || `${ko} 작업을 했습니다.`);
    }
    // </agent-work-text>

    /** Plain name of a rule for lists (Korean source text; the page translates it). Never a policy number. */
    function ruleNameKo(raw) {
      const s = String(raw || "").trim();
      if (!s) return "";
      const known = opsRuleNameKo(s);
      if (known) return known;
      const id = s.toLowerCase().replace(/^(?:rule:|analyzer:)/, "");
      const pol = id.match(/^azure[-_.]policy[.:/](.+)$/);
      if (pol) return AZURE_POLICY_DEF_KO[pol[1]] || AZURE_POLICY_NAME_KO[pol[1]] || "Azure Policy 권장 사항";
      if (SIGNAL_RULE_KO[id]) return SIGNAL_RULE_KO[id];
      if (id.startsWith("signal.")) return "운영 신호 규칙";
      const h = H.humanize();
      const ko = h && typeof h.ruleId === "function" ? h.ruleId(s) : "";
      return ko && HANGUL_RE.test(ko) ? ko : "";
    }
    const AZURE_POLICY_NAME_KO = {
      "loggingcontrols-diagnosticsetting-audit": "진단 로그 설정 점검"
    };
    const SIGNAL_RULE_KO = {
      "signal.resilience": "복원력 점검 신호",
      "signal.cost-anomaly": "비용 이상 신호",
      "signal.anomaly.anomaly": "이상 징후 신호",
      "signal.anomaly": "이상 징후 신호",
      "signal.drift": "설정 변화 신호",
      "signal.capacity": "용량 부족 신호"
    };
    function ruleNameText(raw) {
      const ko = ruleNameKo(raw);
      return ko ? textOr(ko, "") : "";
    }

    /** Reasons that only the agent records use; the others come from the shared rule text. */
    const WORK_REASON_TEXT = {
      reported_by_the_cloud_provider: ["Azure가 직접 알려 준 문제", "Reported by Azure itself"],
      a_repeated_signal_has_no_action: ["같은 신호가 반복되지만 정해진 조치가 없음", "The same signal keeps coming back and has no action"],
      no_rule_matches_resource_and_signal_type: ["이 자산과 신호에 맞는 규칙이 없음", "No rule applies to this resource and signal"],
      no_rule_denied: ["규칙에 어긋나는 점이 없음", "No rule is broken"],
      dispatch_unavailable: ["연결된 알림 채널이 없음", "No notification channel is connected"],
      abstain: ["근거가 부족해 보류", "Held back because the evidence is thin"],
      hil_required: ["변경이 필요해 담당자 승인이 있어야 함", "A change is needed, so a person must approve it"],
      policy_denied: ["정책에서 막음", "Blocked by policy"],
      shadow_only: ["관찰만 하도록 설정됨", "Set to watch only"]
    };
    function reasonPair(raw) {
      const s = String(raw || "").trim();
      if (!s) return null;
      const low = s.toLowerCase();
      if (WORK_REASON_TEXT[low]) return WORK_REASON_TEXT[low];
      const score = s.match(/^resilience score (\d+) of (\d+)$/i);
      if (score) return [`복원력 점수 ${score[2]}점 중 ${score[1]}점`, `Resilience score ${score[1]} of ${score[2]}`];
      if (/^(?:postgres|sqlx|database)\b.*error/i.test(s)) return ["데이터베이스 응답 오류", "The database returned an error"];
      if (/timeout|timed out/i.test(s)) return ["응답 시간 초과", "The request timed out"];
      const ko = opsReasonKo(s) || REASON_KO[low] || "";
      if (ko) return [ko, textOr(ko, "")];
      if (HANGUL_RE.test(s)) return [s, textOr(s, "")];
      return null;
    }
    const reasonText = (raw) => {
      const pair = reasonPair(raw);
      return pair ? T(pair[0], pair[1]) : "";
    };

    /** Splits a stored resource path into name, type and resource group. */
    // <agent-short-name>
    /** Azure adds a generated id to names it makes itself (`pep.nic.<id>`). The words in front are enough to read. */
    function withoutGeneratedId(name) {
      const short = String(name || "").replace(/(?:\.nic)?[-._][0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i, "");
      return short.length >= 4 ? short : String(name || "");
    }
    // </agent-short-name>

    function resourceFromRef(rawRef, rawName) {
      const ref = String(rawRef || "").trim();
      const low = ref.toLowerCase();
      let name = String(rawName || "").trim().replace(/^AR[MG] \w+ /, "");
      if (name === "*.rego" || name.endsWith(".rego")) name = T("정책 규칙 묶음", "Policy rule set");
      const isPath = /^(?:scope-|\/?subscriptions?\/)/.test(low) || low.includes("/providers/");
      if (!isPath) return { name: withoutGeneratedId(name), fullName: name, type: "", typeText: "", group: "", ref: "" };
      const parts = ref.split("/").filter(Boolean);
      const lowParts = parts.map((p) => p.toLowerCase());
      const gi = lowParts.findIndex((p) => p === "resource-group" || p === "resourcegroups");
      const pi = lowParts.lastIndexOf("providers");
      const group = gi >= 0 ? (parts[gi + 1] || "") : "";
      let type = "";
      if (pi >= 0 && parts.length > pi + 2) {
        const kinds = [];
        for (let i = pi + 2; i < parts.length; i += 2) kinds.push(lowParts[i]);
        type = `${lowParts[pi + 1]}/${kinds.join("/")}`;
        if (!name) name = parts[parts.length - 1];
      } else if (group && !name) {
        name = group;
      }
      const typeKo = H.resourceType(ref);
      const typeText = typeKo && typeKo !== "관측 대상" && typeKo !== ref ? textOr(typeKo, "Azure resource") : "";
      // A role assignment and a few other resources are named by an ID only. The kind says more.
      const idOnly = typeText && /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(name);
      return { name: idOnly ? typeText : withoutGeneratedId(name), fullName: name, type, typeText: idOnly ? "" : typeText, group: group === name ? "" : group, ref };
    }

    /** What an agent does and what it is not allowed to do, in plain words. */
    const AGENT_ABOUT = {
      Odin: ["에이전트들의 의견이 갈릴 때 최종 방향을 정합니다.", "Settles the direction when agents disagree.", "직접 실행하거나 승인하지 않습니다.", "It never runs or approves anything itself."],
      Huginn: ["Azure 자산과 변경 기록을 계속 모읍니다.", "Keeps collecting Azure resources and change records.", "읽기만 하며 자산을 바꾸지 않습니다.", "It only reads and never changes a resource."],
      Heimdall: ["상태, 지표, 로그를 지켜보며 이상을 찾습니다.", "Watches health, metrics and logs for anything unusual.", "찾아서 알리기만 하며 조치하지 않습니다.", "It reports what it finds and takes no action."],
      Forseti: ["찾은 문제를 규칙과 비교해 위험도와 처리 방법을 판정합니다.", "Compares findings with the rules and decides the risk and the next step.", "판정만 하며 직접 실행하지 않습니다.", "It only decides and never runs an action."],
      Thor: ["승인된 조치를 실행하고 진행 상황을 남깁니다.", "Runs approved actions and records their progress.", "담당자가 승인한 작업만 실행합니다.", "It runs only what a person approved."],
      Var: ["실행 전에 담당자의 승인을 받습니다.", "Gets a person's approval before anything runs.", "대신 승인하거나 직접 실행하지 않습니다.", "It never approves on a person's behalf or runs an action."],
      Vidar: ["조치 결과를 확인하고 되돌릴 방법을 준비합니다.", "Checks the result of actions and prepares a way back.", "조치를 실행한 에이전트와 따로 확인합니다.", "It checks separately from the agent that ran the action."],
      Bragi: ["담당자와 대화하고 사람이 봐야 할 일을 알립니다.", "Talks with people and tells them what needs a look.", "안내만 하며 자산을 바꾸지 않습니다.", "It informs only and never changes a resource."],
      Njord: ["비용 변화를 살펴 줄일 수 있는 부분을 찾습니다.", "Watches cost and looks for savings.", "제안만 하며 자산을 바꾸지 않습니다.", "It suggests only and never changes a resource."],
      Freyr: ["용량이 모자라거나 남는 시점을 예측합니다.", "Forecasts when capacity will run short or sit idle.", "예측만 하며 크기를 직접 바꾸지 않습니다.", "It forecasts only and never resizes anything."],
      Loki: ["장애를 견디는지 확인하는 실험을 제안합니다.", "Proposes drills that show whether the system survives a failure.", "담당자 승인 없이는 실험하지 않습니다.", "No drill runs without a person's approval."],
      Mimir: ["운영 규칙을 관리하고 새 규칙의 초안을 만듭니다.", "Looks after the rules and drafts new ones.", "초안은 검토를 거쳐야 적용됩니다.", "A draft is used only after review."],
      Muninn: ["자산 상태와 관계를 저장해 다른 에이전트에 제공합니다.", "Keeps resource states and relations for the other agents.", "저장과 조회만 합니다.", "It only stores and looks things up."],
      Saga: ["모든 작업을 바꿀 수 없는 이력으로 남깁니다.", "Keeps every piece of work in a record that cannot be changed.", "기록을 고치거나 지울 수 없습니다.", "It cannot edit or delete a record."],
      Norns: ["지난 기록에서 배워 새 규칙을 제안합니다.", "Learns from past records and proposes new rules.", "제안만 하며 규칙을 직접 켜지 않습니다.", "It proposes only and never turns a rule on."]
    };
    const agentDoes = (a) => { const t = AGENT_ABOUT[a.name]; return t ? T(t[0], t[1]) : ""; };
    const agentLimit = (a) => { const t = AGENT_ABOUT[a.name]; return t ? T(t[2], t[3]) : ""; };

    /** Korean particle after a word: withParticle("Huginn", "이", "가"). Words that do not end in Hangul take the vowel form of their sound. */
    const AGENT_ENDS_IN_CONSONANT = new Set(["Odin", "Huginn", "Heimdall", "Muninn", "Norns"]);
    function withParticle(word, afterConsonant, afterVowel) {
      const s = String(word || "").trim();
      const last = s.charCodeAt(s.length - 1);
      const hard = last >= 0xAC00 && last <= 0xD7A3 ? (last - 0xAC00) % 28 !== 0 : AGENT_ENDS_IN_CONSONANT.has(s);
      return `${s}${hard ? afterConsonant : afterVowel}`;
    }

    (() => {
      const catalog = {
        "Azure Policy 권장 사항": "Azure Policy recommendation",
        "진단 로그 설정 점검": "Diagnostic log settings",
        "운영 신호 규칙": "Signal rule",
        "복원력 점검 신호": "Resilience signal",
        "비용 이상 신호": "Cost anomaly signal",
        "이상 징후 신호": "Anomaly signal",
        "설정 변화 신호": "Setting change signal",
        "용량 부족 신호": "Capacity signal",
        "정책 규칙 묶음": "Policy rule set",
        "최근 자산 확인 추이": "Recent resource checks",
        "전체 확인": "Full check",
        "빠른 확인": "Quick check",
        "최근 Azure 자산 확인": "Latest Azure resource check",
        "Azure 자산 확인": "Azure resource check",
        "확인할 작업": "To check",
        "자산 확인": "Resource checks",
        "규칙 점검": "Rule checks",
        "여러 기록만": "Several records only",
        "확인 기록 보기": "Show the checks",
        "함께 일하는 경로 표시": "Show who works together",
        "한 줄을 누르면 상세가 열립니다.": "Select a row to open its details.",
        "처리 흐름 보기": "Show the whole flow",
        "작업 번호": "Work ID",
        "묶음": "Group",
        "맡은 일": "Looks after",
        "기록": "Records",
        "처리 순서": "Order of work",
        "맡은 일·에이전트 찾기...": "Find an area or agent...",
        "에이전트별 맡은 일": "What each agent looks after",
        "Azure 자산 확인 포함": "Include Azure resource checks",
        "칸을 누르면 그 시간대의 작업만 보입니다.": "Select a cell to show only the work of that time.",
        "최근 7일 작업": "Last 7 days",
        "최근 7일 시간대별 기록": "Records by hour, last 7 days",
        "바로 가기": "Go to",
        "마지막 작업": "Latest work",
        "마지막 기록": "Last record",
        "◌ 기록 전": "\u25cc Before the first record",
        "· 0건": "\u00b7 0 records",
        "역할 필터": "Role filter",
        "역할: 전체": "Role: all",
        "한 일": "What it did",
        "대상 · 규칙": "Target \u00b7 rule",
        "결과": "Result",
        "펼치기": "Show",
        "에이전트 상태를 확인하는 중입니다.": "Reading the state of the agents.",
        "에이전트 목록을 불러오는 중입니다.": "Loading the agents.",
        "작업 이력을 불러오는 중입니다.": "Loading the work history.",
        "실시간 로그를 불러오는 중입니다.": "Loading the live log.",
        "막대를 누르면 아래에서 그 기록이 펼쳐집니다.": "Select a bar to open that record below.",
        "표 다운로드": "Download table",
        "표 내려받기": "Download table",
        "실시간 로그": "Live log"
      };
      const add = (copy) => {
        if (copy[1]) catalog[copy[0]] = copy[1];
        if (copy[3]) catalog[copy[2]] = copy[3];
      };
      Object.values(WORK_TEXT).forEach(add);
      WORK_PREFIX_TEXT.forEach(([, copy]) => add(copy));
      Object.keys(OBJECT_TYPE_KO).forEach((type) => add(workCopy(`object.${type.replace(/([a-z])([A-Z])/g, "$1-$2").toLowerCase()}`)));
      ["object.agent-health", "object.change", "object.verdict", "object.approval", "object.action-run", ""].forEach((k) => add(workCopy(k)));
      Object.values(WORK_REASON_TEXT).forEach(([ko, en]) => { catalog[ko] = en; });
      const i18n = window.fdaiV1I18n;
      if (i18n && typeof i18n.registerCatalog === "function") i18n.registerCatalog(catalog);
      else (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(catalog);
    })();

