  (function () {
    "use strict";
    /* @include: shared/rule-text.js */

    // Hoisted shared state & abort/observer handles (zero TDZ across all 6 panels, R099)
    const PANEL_FRESH_TTL_MS = 6000;
    const CATALOG_FRESH_TTL_MS = 60000;
    const CATALOG_PANEL_IDS = new Set(["pantheon", "handover", "skills", "capabilities"]);
    const panelAbortCtrls = new Map();
    const panelLastFetchedAt = new Map();
    const panelLastDataSig = new Map();
    const panelReqSeq = new Map();
    const autoOpenedDeepLinkKeys = new Set();
    let globalSubScope = (window.FdaiUrlState && (window.FdaiUrlState.getParam("sub") || window.FdaiUrlState.getParam("subscription"))) || "all";
    let themeObserver = null;
    let agentsSseState = "idle";
    const observerTelemetryState = {
      cycleSeq: 0,
      fastIntervalSecs: 5,
      intervalSecs: 60,
      lanes: { arm_fast: null, arg_deep: null },
      recentCycles: [],
      lastRxAt: 0,
      lastCycleKey: ""
    };
    const delibState = {
      loaded: false,
      loading: false,
      cadFilter: "all",
      searchQ: "",
      showCalibration: false,
      focusAgent: "",
      briefOpen: true,
      sessions: [],
      pendingNewCount: 0,
      selectedId: "",
      renderedSessionId: "",
      lastListSig: "",
      lastDetailSig: "",
      detailCache: new Map(),
      policy: null,
      usage: null,
      roi: null,
      presets: null,
      calibration: null,
      escalating: false,
      escalateArmedUntil: 0,
      intervening: false,
      pendingDtab: "",
      streamEs: null,
      selectedPreset: "recommended",
      selectedSessionCap: 0,
      selectedMaxMentions: 4,
      policyDirty: false,
      detailReqSeq: 0,
      overviewReqSeq: 0,
      lastError: "",
      lastPulseRefreshAt: 0,
      drawerMode: "",
      runProgressTimer: null,
      running: false,
      calibrating: false,
      saving: false
    };
    let delibDetailAbortCtrl = null;
    let delibOverviewAbortCtrl = null;

    const AGENTS = [
      {
        name: "Odin", id: "odin", role: "총괄 조정자 (Master Planner)", shortRole: "총괄 조정",
        layer: "governance", layerLabel: "거버넌스 · 감사", branch: "root", branchLabel: "루트 (Odin)",
        reportsTo: "최상위 루트 (없음)", status: "watching", statusLabel: "감시 중", tone: "live",
        work: "3개 분기 14개 에이전트 목표 조율 및 이벤트 버스 중재 감시",
        incident: "INC-2026-441", since: "19:41:10", observed: true,
        authority: "조정 전담 · 직접 실행 권한 없음 (조회 전용)",
        separation: "실행(Thor)·승인(Var)과 분리된 최상위 중재자",
        owns: ["ArbitrationDecision", "PortfolioReview"],
        subscribes: ["object.arbitration-request", "object.verdict", "object.agent-health"],
        publishes: ["object.arbitration-decision", "object.portfolio-review"],
        llm: "AI 미사용 (규칙 기반 조정)", hardDep: "일반",
        primary: "박총괄 (플랫폼 리드)", backup: "SRE 온콜 A팀", sla: "15분 내 2차 호출", proposal: false
      },
      {
        name: "Huginn", id: "huginn", role: "원천 이벤트 수집기 (Event Collector)", shortRole: "원천 수집",
        layer: "pipeline", layerLabel: "핵심 운영 파이프라인", branch: "forseti", branchLabel: "Forseti 관할",
        reportsTo: "Forseti", status: "working", statusLabel: "작업 중", tone: "sre",
        work: "prod-core-kr 구독 AKS·PostgreSQL 메트릭 및 활동 로그 정규화 수집",
        incident: "INC-2026-441", since: "19:41:14", observed: true,
        authority: "수집 전담 · 리소스 변경 불가",
        separation: "클라우드 I/O는 어댑터에 격리, 판정·실행 불가",
        owns: ["Event", "Change"],
        subscribes: [],
        publishes: ["object.event", "object.change"],
        llm: "AI 미사용 (규칙 기반 수집)", hardDep: "일반",
        primary: "이수집 (인프라 운영)", backup: "SRE 온콜 A팀", sla: "15분 내 2차 호출", proposal: false
      },
      {
        name: "Heimdall", id: "heimdall", role: "관측 · 이상 감지 (Observer)", shortRole: "이상 감지",
        layer: "pipeline", layerLabel: "핵심 운영 파이프라인", branch: "forseti", branchLabel: "Forseti 관할",
        reportsTo: "Forseti", status: "working", statusLabel: "작업 중", tone: "sre",
        work: "prod-aks-02 CPU 급증 및 pg-orders-kr 연결 풀 92% 이상 신호 상관 분석",
        incident: "INC-2026-441", since: "19:41:12", observed: true,
        authority: "관측 · 감지 전담 · 실행 권한 없음",
        separation: "신호 상관 탐지만 수행하며 판정(Forseti)으로 이벤트 인계",
        owns: ["Anomaly", "Drift", "Forecast", "ForecastOutcome", "RetrievalValidation", "EvidenceConflict", "RecoveryEffectObservation", "AgentHealth"],
        subscribes: ["object.event", "object.change", "object.action-run", "object.security-event", "object.rule-generation-build-result"],
        publishes: ["object.anomaly", "object.drift", "object.forecast", "object.forecast-outcome", "object.retrieval-validation", "object.evidence-conflict", "object.recovery-effect-observation", "object.agent-health"],
        llm: "AI 미사용 (규칙 기반 감지)", hardDep: "일반",
        primary: "김관측 (SRE A팀)", backup: "SRE 온콜 B팀", sla: "15분 내 2차 호출", proposal: true
      },
      {
        name: "Forseti", id: "forseti", role: "정책 · 위험 판정 (Judge)", shortRole: "정책 판정",
        layer: "pipeline", layerLabel: "핵심 운영 파이프라인", branch: "forseti", branchLabel: "Forseti 관할",
        reportsTo: "Odin", status: "working", statusLabel: "작업 중", tone: "sre",
        work: "INC-2026-441 고위험(A3) 판정 및 kv-prod-kr 예외 만료 규칙 대조",
        incident: "INC-2026-441", since: "19:41:09", observed: true,
        authority: "판정 전담 (auto / hil / deny) · 직접 실행 불가",
        separation: "판정만 발행하며 승인(Var)·실행(Thor)과 권한 분리",
        owns: ["Verdict", "SecurityEvent", "ArbitrationRequest", "ProspectiveLineage"],
        subscribes: ["object.change", "object.event", "object.context-index", "object.rollback", "object.anomaly", "object.drift", "object.forecast", "object.resilience-score", "object.chaos-experiment", "object.cost-anomaly", "object.capacity-forecast", "object.capacity-graduation-recommendation", "object.arbitration-decision", "object.evidence-conflict", "object.rule"],
        publishes: ["object.verdict", "object.security-event", "object.arbitration-request", "object.prospective-lineage"],
        llm: "복합 판단 시 AI 검증 지원", hardDep: "일반",
        primary: "최판단 (보안 운영팀)", backup: "플랫폼 아키텍트", sla: "15분 내 2차 호출", proposal: true
      },
      {
        name: "Var", id: "var", role: "승인 요청 중재 (Approver)", shortRole: "승인 중재",
        layer: "pipeline", layerLabel: "핵심 운영 파이프라인", branch: "thor", branchLabel: "Thor 관할",
        reportsTo: "Thor", status: "working", statusLabel: "작업 중", tone: "human",
        work: "HIL-8841 (pg-orders-kr 연결 풀 증설) 담당자 승인 확인 대기 중재",
        incident: "INC-2026-441", since: "19:41:05", observed: true,
        authority: "승인 중재 전담 · 침묵 시 자동 거부",
        separation: "승인자(Var) ≠ 실행자(Thor) 엄격 분리 (헌법 제7조)",
        owns: ["Approval"],
        subscribes: ["object.action-run", "object.policy-activation-request"],
        publishes: ["object.approval"],
        llm: "AI 미사용 (규칙 기반 승인 중재)", hardDep: "일반",
        primary: "한승인 (승인 위원회)", backup: "SRE 리드", sla: "즉시 동시 알림", proposal: false
      },
      {
        name: "Thor", id: "thor", role: "격리 실행기 (Responder)", shortRole: "격리 실행",
        layer: "pipeline", layerLabel: "핵심 운영 파이프라인", branch: "thor", branchLabel: "Thor 관할",
        reportsTo: "Odin", status: "idle", statusLabel: "대기", tone: "neutral",
        work: "HIL-8841 승인 대기 · 7대 안전장치(드라이런·잠금·롤백) 충족 전 잠금 유지",
        incident: "없음", since: "19:38:20", observed: true,
        authority: "유일 실행 전담 · 자체 판정 및 자가 승인 금지",
        separation: "Var의 유효 승인 및 사전 검증 통과 없이 실행 불가",
        owns: ["ActionRun"],
        subscribes: ["object.verdict", "object.approval", "object.rollback", "object.recovery-effect-observation"],
        publishes: ["object.action-run"],
        llm: "AI 미사용 (규칙 기반 실행)", hardDep: "일반",
        primary: "정실행 (플랫폼 운영팀)", backup: "보안 감사팀", sla: "즉시 동시 알림", proposal: false
      },
      {
        name: "Vidar", id: "vidar", role: "복구 · 독립 효과 검증 (Recovery)", shortRole: "복구 검증",
        layer: "pipeline", layerLabel: "핵심 운영 파이프라인", branch: "thor", branchLabel: "Thor 관할",
        reportsTo: "Thor", status: "watching", statusLabel: "감시 중", tone: "live",
        work: "kr-central-redis 지연 회복 독립 관측 완료 · 롤백 기준선 상시 감시",
        incident: "없음", since: "19:40:44", observed: true,
        authority: "독립 효과 검증 · 롤백 전담 (핵심 안전 의존성)",
        separation: "API 성공 응답을 완료로 보지 않고 독립 관측으로 검증",
        owns: ["Rollback"],
        subscribes: ["object.action-run"],
        publishes: ["object.rollback"],
        llm: "AI 미사용 (규칙 기반 검증)", hardDep: "필수 핵심 구성",
        primary: "강복구 (플랫폼 운영팀)", backup: "SRE 온콜 B팀", sla: "15분 내 2차 호출", proposal: false
      },
      {
        name: "Bragi", id: "bragi", role: "운영자 대화 서술 (Narrator)", shortRole: "대화 서술",
        layer: "pipeline", layerLabel: "핵심 운영 파이프라인", branch: "thor", branchLabel: "Thor 관할",
        reportsTo: "Thor", status: "working", statusLabel: "작업 중", tone: "sre",
        work: "운영자 한국어/영어 질의 의도 구조화 및 근거 기반 답변 서술",
        incident: "없음", since: "19:41:08", observed: true,
        authority: "대화 번역·서술 전담 · 실행기 직접 호출 금지",
        separation: "언어 응답은 절대 실행 권한을 부여하지 않음",
        owns: ["Conversation", "Turn", "HandoffEscalation", "PostTurnReview"],
        subscribes: ["object.verdict", "object.agent-health", "object.issue", "object.rule", "object.portfolio-review"],
        publishes: ["object.conversation", "object.turn", "object.handoff-escalation", "object.post-turn-review"],
        llm: "운영자 대화 · 요약 AI 지원", hardDep: "일반",
        primary: "윤서술 (운영 경험팀)", backup: "플랫폼 운영팀", sla: "30분 내 백업 전환", proposal: false
      },
      {
        name: "Njord", id: "njord", role: "비용 거버넌스 자문 (Cost)", shortRole: "비용 자문",
        layer: "domain", layerLabel: "도메인 전문", branch: "forseti", branchLabel: "Forseti 관할",
        reportsTo: "Forseti", status: "watching", statusLabel: "감시 중", tone: "live",
        work: "미사용 디스크·유휴 SKU 탐지 및 월간 $4,820 절감 근거 자문",
        incident: "없음", since: "19:39:10", observed: true,
        authority: "비용 자문 전담 · 직접 리소스 삭제/축소 불가",
        separation: "Forseti에 비용 이상 자문만 발행, 실행 권한 없음",
        owns: ["CostAnomaly"],
        subscribes: ["object.event"],
        publishes: ["object.cost-anomaly"],
        llm: "AI 미사용 (규칙 기반 비용 분석)", hardDep: "일반",
        primary: "오비용 (FinOps 팀)", backup: "클라우드 재무 리드", sla: "30분 내 백업 전환", proposal: false
      },
      {
        name: "Freyr", id: "freyr", role: "사전 용량 예측 (Capacity)", shortRole: "용량 예측",
        layer: "domain", layerLabel: "도메인 전문", branch: "forseti", branchLabel: "Forseti 관할",
        reportsTo: "Forseti", status: "working", statusLabel: "작업 중", tone: "sre",
        work: "prod-aks-02 CPU +5분 포화 예측(EWMA + 14일 주기) 자문 발행 중",
        incident: "INC-2026-441", since: "19:41:01", observed: true,
        authority: "용량 예측 자문 전담 · 직접 스케일링 실행 불가",
        separation: "예측 근거를 Forseti에 전달, 실행 권한 없음",
        owns: ["CapacityForecast", "CapacityGraduationRecommendation"],
        subscribes: ["object.event", "object.cost-anomaly"],
        publishes: ["object.capacity-forecast", "object.capacity-graduation-recommendation"],
        llm: "AI 미사용 (통계 기반 예측)", hardDep: "일반",
        primary: "신예측 (SRE 용량팀)", backup: "SRE 온콜 A팀", sla: "15분 내 2차 호출", proposal: false
      },
      {
        name: "Loki", id: "loki", role: "카오스 복원력 검증 (Chaos)", shortRole: "카오스 검증",
        layer: "domain", layerLabel: "도메인 전문", branch: "forseti", branchLabel: "Forseti 관할",
        reportsTo: "Forseti", status: "unobserved", statusLabel: "상태 미확인", tone: "neutral",
        work: "데이터 없음 (미수집): 전용 테스트 범위 외부에서는 대기·비활성 유지",
        incident: "없음", since: "-", observed: false,
        authority: "격리 카오스 검증 전담 · 전용 테스트 범위 외 실행 금지",
        separation: "운영 구독 직접 주입 차단 · 상태 미확인 시 0으로 표시하지 않음",
        owns: ["ChaosExperiment", "ResilienceScore"],
        subscribes: ["object.event", "object.action-run"],
        publishes: ["object.chaos-experiment", "object.resilience-score"],
        llm: "AI 미사용 (규칙 기반 실험)", hardDep: "일반",
        primary: "서복원 (복원력 엔지니어)", backup: "", sla: "30분 내 백업 전환", proposal: false
      },
      {
        name: "Mimir", id: "mimir", role: "규칙 · 정책 관리자 (Rule Steward)", shortRole: "규칙 관리",
        layer: "governance", layerLabel: "거버넌스 · 감사", branch: "staff", branchLabel: "Odin 직속 지원",
        reportsTo: "Odin (직속 스태프)", status: "watching", statusLabel: "감시 중", tone: "live",
        work: "규칙 카탈로그·Rego 정책 버전 정합성 감시 및 Forseti 근거 제공",
        incident: "없음", since: "19:40:15", observed: true,
        authority: "규칙 카탈로그 관리 전담 · 정책 우회 불가",
        separation: "규칙 근거만 제공하며 직접 상태 변경 수행 불가",
        owns: ["Rule", "Policy", "PolicyActivationRequest", "RuleGenerationBuildRequest", "RuleGenerationBuildResult"],
        subscribes: ["object.rule-candidate", "object.issue", "object.rule-generation-build-request", "object.retrieval-validation", "object.approval"],
        publishes: ["object.rule", "object.policy", "object.policy-activation-request", "object.rule-generation-build-request", "object.rule-generation-build-result"],
        llm: "AI 미사용 (규칙 기반 관리)", hardDep: "일반",
        primary: "문규칙 (거버넌스팀)", backup: "보안 운영팀", sla: "30분 내 백업 전환", proposal: false
      },
      {
        name: "Muninn", id: "muninn", role: "기억 · 컨텍스트 저장 (Memory)", shortRole: "기억 저장",
        layer: "governance", layerLabel: "거버넌스 · 감사", branch: "staff", branchLabel: "Odin 직속 지원",
        reportsTo: "Odin (직속 스태프)", status: "watching", statusLabel: "감시 중", tone: "live",
        work: "온톨로지 상태 스냅샷 99.2% 신선도 유지 및 과거 인시던트 컨텍스트 공급",
        incident: "없음", since: "19:40:55", observed: true,
        authority: "기억 · 스냅샷 저장 전담 · 실행 권한 없음",
        separation: "Forseti와 Bragi에 시점 근거 스냅샷만 제공",
        owns: ["StateSnapshot", "ContextIndex"],
        subscribes: ["object.conversation", "object.turn", "object.audit-entry"],
        publishes: ["object.state-snapshot", "object.context-index"],
        llm: "AI 미사용 (기억 색인 저장)", hardDep: "일반",
        primary: "안기억 (데이터 플랫폼팀)", backup: "플랫폼 운영팀", sla: "30분 내 백업 전환", proposal: false
      },
      {
        name: "Saga", id: "saga", role: "2단계 운영 이력 (Auditor)", shortRole: "운영 이력",
        layer: "governance", layerLabel: "거버넌스 · 감사", branch: "staff", branchLabel: "Odin 직속 지원",
        reportsTo: "Odin (직속 스태프)", status: "watching", statusLabel: "감시 중", tone: "live",
        work: "SHA-256 해시 사슬 원장 #86641 무결성 봉인 및 추가 전용 감사 기록",
        incident: "INC-2026-441", since: "19:41:13", observed: true,
        authority: "추가 전용 감사 기록 전담 (핵심 안전 의존성)",
        separation: "기록 수정·삭제 불가, 모든 종료 상태의 불변 감사 보장",
        owns: ["AuditEntry", "Issue"],
        subscribes: ["object.portfolio-review", "object.event", "object.anomaly", "object.drift", "object.forecast", "object.forecast-outcome", "object.retrieval-validation", "object.evidence-conflict", "object.recovery-effect-observation", "object.agent-health", "object.verdict", "object.security-event", "object.arbitration-request", "object.arbitration-decision", "object.prospective-lineage", "object.action-run", "object.rollback", "object.approval", "object.issue", "object.handoff-escalation", "object.rule", "object.policy", "object.policy-activation-request", "object.rule-candidate", "object.pattern", "object.state-snapshot", "object.context-index", "object.cost-anomaly", "object.capacity-forecast", "object.capacity-graduation-recommendation", "object.chaos-experiment", "object.resilience-score"],
        publishes: ["object.audit-entry", "object.issue"],
        llm: "AI 미사용 (변조 방지 이력)", hardDep: "필수 핵심 구성",
        primary: "장감사 (보안 감사팀)", backup: "컴플라이언스 리드", sla: "즉시 동시 알림", proposal: false
      },
      {
        name: "Norns", id: "norns", role: "이력 회고 · 규칙 제안 (Learner)", shortRole: "회고 학습",
        layer: "governance", layerLabel: "거버넌스 · 감사", branch: "staff", branchLabel: "Odin 직속 지원",
        reportsTo: "Odin (직속 스태프)", status: "idle", statusLabel: "대기", tone: "neutral",
        work: "운영 이력 기반 야간 회고 배치 대기 · Mimir 규칙 개선 후보 초안 생성",
        incident: "없음", since: "19:15:00", observed: true,
        authority: "오프패스 학습 · 제안 전담 · 직접 규칙 활성화 불가",
        separation: "규칙 후보만 Mimir에 제안, 운영 적용은 심사 게이트 필수",
        owns: ["RuleCandidate", "Pattern"],
        subscribes: ["object.audit-entry", "object.approval", "object.post-turn-review", "object.context-index", "object.forecast-outcome"],
        publishes: ["object.rule-candidate", "object.pattern"],
        llm: "사후 회고 · 학습 AI 분석", hardDep: "일반",
        primary: "배학습 (SRE 개선팀)", backup: "거버넌스팀", sla: "30분 내 백업 전환", proposal: false
      }
    ];

    const AGENT_MAP = Object.fromEntries(AGENTS.map((a) => [a.name, a]));
    const SAMPLE_AGENTS_SNAPSHOT = JSON.parse(JSON.stringify(AGENTS));

    function isLiveModeNow() {
      if (window.fdaiV1Live && typeof window.fdaiV1Live.isLiveMode === "function") {
        return Boolean(window.fdaiV1Live.isLiveMode());
      }
      const active = document.querySelector("[data-data-mode].is-active");
      return !active || active.getAttribute("data-data-mode") === "live";
    }

    function getLocalTzLabel() {
      const offsetMin = -new Date().getTimezoneOffset();
      if (offsetMin === 540) return "KST";
      const sign = offsetMin >= 0 ? "+" : "-";
      const abs = Math.abs(offsetMin);
      const hh = String(Math.floor(abs / 60));
      const mm = abs % 60;
      return mm === 0 ? `UTC${sign}${hh}` : `UTC${sign}${hh}:${String(mm).padStart(2, "0")}`;
    }

    function cleanParens(raw) {
      let s = String(raw || "").trim();
      if (!s) return "";
      // Flatten nested parentheses: "(a (b))" -> "(a · b)"
      let guard = 0;
      while (/\([^()]*\([^()]*\)[^()]*\)/.test(s) && guard < 4) {
        s = s.replace(/\(([^()]*)\(([^()]+)\)([^()]*)\)/g, (_, a, b, c) => {
          const inner = [a.trim(), b.trim(), c.trim()].filter(Boolean).join(" · ");
          return `(${inner})`;
        });
        guard += 1;
      }
      return s
        .replace(/\(\s*\)/g, "")
        .replace(/\s*·\s*·\s*/g, " · ")
        .replace(/\s{2,}/g, " ")
        .trim();
    }

    function formatDurationKo(ms) {
      const n = Number(ms);
      if (!Number.isFinite(n) || n < 0) return "-";
      if (n < 1000) return `${Math.round(n)}ms`;
      if (n < 60000) return `${(n / 1000).toFixed(1)}초`;
      const mins = Math.floor(n / 60000);
      const secs = Math.round((n % 60000) / 1000);
      return secs > 0 ? `${mins}분 ${secs}초` : `${mins}분`;
    }

    function shortRefId(raw) {
      const s = String(raw || "").trim();
      if (!s) return "-";
      if (/^[0-9a-f]{8}-[0-9a-f]{4}-/i.test(s)) return s.slice(0, 8);
      if (s.length > 18) return `${s.slice(0, 14)}…`;
      return s;
    }

    function debounce(fn, waitMs = 220) {
      let timer = null;
      return function debounced(...args) {
        if (timer) window.clearTimeout(timer);
        timer = window.setTimeout(() => {
          timer = null;
          fn.apply(this, args);
        }, waitMs);
      };
    }

    function prefersReducedMotion() {
      if (document.documentElement.getAttribute("data-reduced-motion") === "true") return true;
      return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
    }

    function rafThrottle(fn) {
      let queued = false;
      return function throttled(...args) {
        if (queued) return;
        queued = true;
        window.requestAnimationFrame(() => {
          queued = false;
          fn.apply(this, args);
        });
      };
    }

    function parseEventEpochMs(item) {
      if (!item) return null;
      if (typeof item === "number" && Number.isFinite(item) && item > 0) return item;
      if (typeof item === "object") {
        if (typeof item.created_at_ms === "number" && Number.isFinite(item.created_at_ms) && item.created_at_ms > 0) {
          return item.created_at_ms;
        }
        if (typeof item.last_seen_epoch_ms === "number" && Number.isFinite(item.last_seen_epoch_ms) && item.last_seen_epoch_ms > 0) {
          return item.last_seen_epoch_ms;
        }
        const iso = item.created_at || item.last_seen_at;
        if (typeof iso === "string" && iso) {
          const parsed = Date.parse(iso);
          if (Number.isFinite(parsed)) return parsed;
        }
      } else if (typeof item === "string" && item) {
        const parsed = Date.parse(item);
        if (Number.isFinite(parsed)) return parsed;
      }
      return null;
    }

    function formatLocalTime(isoOrMs, opts) {
      const ms = parseEventEpochMs(isoOrMs);
      if (ms == null) return typeof isoOrMs === "string" && isoOrMs ? isoOrMs : "-";
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        try {
          const formatted = window.fdaiTimezone.format(ms, opts);
          if (formatted) return formatted;
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      const d = new Date(ms);
      const pad2 = (n) => String(n).padStart(2, "0");
      const pad3 = (n) => String(n).padStart(3, "0");
      const hhmmss = `${pad2(d.getHours())}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
      const withMs = opts && opts.withMs ? `.${pad3(d.getMilliseconds())}` : "";
      if (opts && opts.withDate) {
        const mmdd = `${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
        return `${mmdd} ${hhmmss}${withMs}`;
      }
      return `${hhmmss}${withMs}`;
    }

    function formatElapsedMs(ms) {
      if (typeof ms !== "number" || !Number.isFinite(ms) || ms < 0) return "-";
      if (ms === 0) return "0ms";
      if (ms < 1000) return `${Math.round(ms).toLocaleString()}ms`;
      if (ms < 60000) return `${(ms / 1000).toFixed(ms < 10000 ? 2 : 1)}s`;
      const totalSec = Math.floor(ms / 1000);
      const m = Math.floor(totalSec / 60);
      const s = totalSec % 60;
      if (m < 60) return `${m}m ${s}s`;
      const h = Math.floor(m / 60);
      return `${h}h ${m % 60}m`;
    }

    function createEl(tag, opts, ...children) {
      const node = document.createElement(tag);
      if (opts && typeof opts === "object") {
        if (opts.className) node.className = opts.className;
        if (opts.id) node.id = opts.id;
        if (opts.text != null) node.textContent = String(opts.text);
        if (opts.type) node.type = opts.type;
        if (opts.href) node.setAttribute("href", opts.href);
        if (opts.style) node.setAttribute("style", opts.style);
        if (opts.attrs) {
          Object.entries(opts.attrs).forEach(([k, v]) => {
            if (v !== undefined && v !== null) node.setAttribute(k, String(v));
          });
        }
        if (opts.onClick) node.addEventListener("click", opts.onClick);
      }
      children.flat().forEach((ch) => {
        if (ch == null || ch === false) return;
        node.appendChild(typeof ch === "string" || typeof ch === "number" ? document.createTextNode(String(ch)) : ch);
      });
      if (tag === "button" || node.getAttribute("role") === "button") enhanceAgentAction(node);
      return node;
    }

    function extractCleanActionLabel(button) {
      const aria = button.getAttribute("aria-label");
      if (aria && aria.trim()) return aria.trim();
      if (button.children && button.children.length > 1 && typeof button.querySelector === "function") {
        const titleEl = button.querySelector(".act-title, .card-title, .ag-traj-title, .ag-cat-title, strong, h3, h4");
        const titleText = titleEl && titleEl.textContent ? titleEl.textContent.replace(/\s+/g, " ").trim() : "";
        if (titleText) return titleText;
      }
      const clone = button.cloneNode(true);
      if (clone && typeof clone.querySelectorAll === "function") {
        clone.querySelectorAll(".tab-count, .stat-pill-v, [id$='Cnt']").forEach((el) => el.remove());
      }
      const cleaned = (clone && clone.textContent ? clone.textContent : button.textContent || "")
        .replace(/[\u2014\u2013—]+/g, "")
        .replace(/\s+/g, " ")
        .trim();
      return cleaned || button.getAttribute("data-ut-title") || "상세 보기";
    }

    function enhanceAgentAction(button) {
      const label = extractCleanActionLabel(button);
      const translatedLabel = (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function")
        ? window.fdaiV1I18n.t(label)
        : label;
      if (!button.hasAttribute("data-ut-title")) button.setAttribute("data-ut-title", translatedLabel);
      if (!button.hasAttribute("data-ut-body")) {
        const body = button.matches("[data-ho-edit], #hoResetAllBtn")
          ? "담당자 변경안을 이 브라우저에서 미리 봅니다. 서버 설정이나 실행 권한은 변경하지 않습니다."
          : button.matches(".search-clear, [data-ag-status], [data-ag-quick-status], [data-org-branch], [data-skill-facet], [data-skill-kind], [data-cap-cat], [data-cap-effect-tab], [id$='FilterResetBtn']")
            ? "화면 표시 조건만 변경합니다. 운영 리소스에는 영향을 주지 않습니다."
            : label.includes("질문") || label.includes("채팅")
              ? "채팅에 질문 초안을 엽니다. 내용을 확인한 뒤 직접 전송하세요."
              : label.includes("복사")
                ? "표시된 텍스트나 고유 링크만 클립보드에 복사합니다. 설정을 적용하지 않습니다."
                : (label.includes("내보내기") || label.includes("다운로드"))
                  ? "현재 표시 조건에 해당하는 데이터를 파일로 내려받습니다. 운영 리소스는 변경하지 않습니다."
                  : "화면의 표시 상태만 변경합니다. 운영 리소스를 실행하거나 승인하지 않으며 실행 권한도 변경하지 않습니다.";
        button.setAttribute("data-ut-body", body);
      }
    }

    function createAgentCodeBlock(source, language, title) {
      const src = String(source ?? "");
      const codeMod = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (codeMod && typeof codeMod.createBlock === "function") {
        const block = codeMod.createBlock(src, language, { title, copyable: true, wrap: true, compact: true });
        const code = block.querySelector("code");
        if (code) {
          code.setAttribute("data-ag-code-lang", language);
          code.dataset.agCodePainted = "1";
        }
        return block;
      }
      const block = createEl("div", { className: "cs-code-block" },
        createEl("div", { className: "cs-code-head" }, createEl("span", { text: title })),
        createEl("pre", { className: "ag-pre-json cs-code-pre" }, createEl("code", { text: src })));
      const code = block.querySelector("code");
      if (code) code.setAttribute("data-ag-code-lang", language);
      block.querySelector(".cs-code-head")?.appendChild(createEl("button", {
        type: "button", className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "copy", "aria-label": `${title} 코드 복사`, "data-ut-body": "표시된 코드만 클립보드에 복사합니다. 코드를 실행하거나 설정을 적용하지 않습니다." },
        text: "복사",
        onClick: (ev) => { ev.stopPropagation(); copyText(src, title, ev.currentTarget); }
      }));
      return block;
    }

    function enhanceAgentsSurface(root) {
      root.querySelectorAll("button, [role='button']").forEach(enhanceAgentAction);
      const codeMod = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (codeMod && typeof codeMod.enhanceAll === "function") {
        codeMod.enhanceAll(root);
      }
      if (codeMod && typeof codeMod.paint === "function") {
        root.querySelectorAll("code[data-ag-code-lang]").forEach((code) => {
          if (code.dataset.agCodePainted === "1") return;
          codeMod.paint(code, code.textContent, code.getAttribute("data-ag-code-lang"));
          code.dataset.agCodePainted = "1";
        });
      }
    }

    function setAgentButtonAvailable(id, available, reason) {
      const button = document.getElementById(id);
      if (!button) return;
      enhanceAgentAction(button);
      if (!button.dataset.agEnabledBody) button.dataset.agEnabledBody = button.getAttribute("data-ut-body");
      button.disabled = !available;
      button.setAttribute("data-ut-body", available ? button.dataset.agEnabledBody : reason);
    }

    function toneDotColor(tone) {
      const t = safeTone(tone);
      if (t === "live") return "var(--sig-live)";
      if (t === "sre") return "var(--sig-sre)";
      if (t === "human") return "var(--sig-human)";
      if (t === "sec") return "var(--sig-sec, var(--sig-sre))";
      return "var(--cs-text-soft)";
    }

    function createStatusInlineEl(tone, text, title) {
      const span = document.createElement("span");
      span.className = "cs-status-inline";
      if (title) span.title = String(title);
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      dot.style.background = toneDotColor(tone);
      span.appendChild(dot);
      span.appendChild(document.createTextNode(String(text ?? "")));
      return span;
    }

    function setStatusInlineSafe(el, tone, text) {
      if (!el) return;
      el.className = "cs-status-inline";
      el.replaceChildren();
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      dot.style.background = toneDotColor(tone);
      el.appendChild(dot);
      el.appendChild(document.createTextNode(String(text ?? "")));
    }

    function createBadgeEl(tone, text, extraStyle) {
      const span = document.createElement("span");
      span.className = `cs-badge tone-${safeTone(tone)}`;
      if (extraStyle) span.setAttribute("style", extraStyle);
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      span.appendChild(dot);
      span.appendChild(document.createTextNode(String(text ?? "")));
      return span;
    }

    // Records that none of the 15 agents wrote, such as a system job.
    const NO_AGENT = "담당 에이전트 없음";

    function createIconEl(name, cls = "ag-icon") {
      if (name === NO_AGENT) return createEl("span", { className: cls, text: "–", attrs: { "aria-hidden": "true" } });
      const img = document.createElement("img");
      img.className = cls;
      img.src = `/agent-icons/${safeAgentSlug(name)}.svg`;
      img.alt = name ? `${name} 에이전트 아이콘` : "";
      return img;
    }

    function renderHighlightedNode(text, query) {
      const str = String(text == null ? "" : text);
      const q = String(query || "").trim();
      if (!q) return document.createTextNode(str);
      if (typeof window.fdaiHighlightText === "function") {
        try {
          const out = window.fdaiHighlightText(str, q);
          if (out instanceof Node) return out;
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      const frag = document.createDocumentFragment();
      const lower = str.toLowerCase();
      const needle = q.toLowerCase();
      let idx = 0;
      let hit = lower.indexOf(needle, idx);
      while (hit !== -1) {
        if (hit > idx) frag.appendChild(document.createTextNode(str.slice(idx, hit)));
        const mk = document.createElement("mark");
        mk.className = "ag-search-mark";
        mk.textContent = str.slice(hit, hit + needle.length);
        frag.appendChild(mk);
        idx = hit + needle.length;
        hit = lower.indexOf(needle, idx);
      }
      if (idx < str.length) frag.appendChild(document.createTextNode(str.slice(idx)));
      return frag;
    }

    function pushAgentsActivity(action, detail) {
      if (typeof window.fdaiPushActivity === "function") {
        try {
          window.fdaiPushActivity({ domain: "agents", action: String(action || ""), detail: String(detail || "") });
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
    }

    function exportJsonlSafe(filename, records) {
      const list = Array.isArray(records) ? records : [];
      if (typeof window.fdaiExportJsonl === "function") {
        try {
          window.fdaiExportJsonl(list, filename);
          return true;
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      try {
        const body = list.map((r) => JSON.stringify(r)).join("\n") + (list.length ? "\n" : "");
        const blob = new Blob([body], { type: "application/x-ndjson;charset=utf-8" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = filename;
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("agents", _e);
        return false;
      }
    }

    function appendAgentsScratchpad(title, body, triggerBtn) {
      const t = String(title || "에이전트 스냅샷");
      const b = String(body || "");
      if (window.fdaiScratchpad && typeof window.fdaiScratchpad.appendSnapshot === "function") {
        try {
          window.fdaiScratchpad.appendSnapshot({ title: t, body: b, source: "agents" });
          if (triggerBtn) flashButtonFeedback(triggerBtn, "스냅샷 추가 ✓", 1800);
          showLocalToast(`메모장에 스냅샷을 추가했습니다: ${t}`);
          pushAgentsActivity("agents.scratchpad.append", t);
          return true;
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      return copyText(`### ${t}\n${b}`, t, triggerBtn);
    }

    function fmtAgentsNum(val) {
      if (val == null || val === "" || !Number.isFinite(Number(val))) return "-";
      if (typeof window.fdaiFormatNumber === "function") {
        try { return window.fdaiFormatNumber(Number(val)); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      return Number(val).toLocaleString();
    }

    function fmtAgentsDurMs(ms) {
      if (ms == null || ms === "" || !Number.isFinite(Number(ms))) return "-";
      if (typeof window.fdaiFormatDurationMs === "function") {
        try { return window.fdaiFormatDurationMs(Number(ms)); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      return formatDurationKo(Number(ms));
    }

    const agentsTrackedIntervals = new Set();
    function trackAgentsInterval(id) {
      if (id != null) agentsTrackedIntervals.add(id);
      return id;
    }
    function clearTrackedAgentsInterval(id) {
      if (id != null) {
        window.clearInterval(id);
        agentsTrackedIntervals.delete(id);
      }
    }
    function clearAllAgentsIntervals() {
      agentsTrackedIntervals.forEach((id) => {
        try { window.clearInterval(id); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      });
      agentsTrackedIntervals.clear();
    }

    function addAgentsChecklistItem(title, detail, triggerBtn) {
      const t = String(title || "에이전트 운영 점검");
      const d = String(detail || "");
      if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
        try {
          window.fdaiRunbookChecklist.add({ domain: "agents", title: t, detail: d });
          if (triggerBtn) flashButtonFeedback(triggerBtn, "체크리스트 추가 ✓", 1800);
          showLocalToast(`운영 체크리스트에 추가했습니다: ${t}`);
          pushAgentsActivity("agents.checklist.add", t);
          return true;
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      if (triggerBtn) flashButtonFeedback(triggerBtn, "체크리스트 추가 ✓", 1800);
      showLocalToast(`체크리스트 항목을 기록했습니다: ${t}`);
      pushAgentsActivity("agents.checklist.add", t);
      return true;
    }

    function fmtAgentsPct(part, total) {
      if (part == null || total == null || !Number.isFinite(Number(part)) || !Number.isFinite(Number(total)) || Number(total) <= 0) {
        return "-";
      }
      const pct = Math.round((Number(part) / Number(total)) * 1000) / 10;
      return `${pct}%`;
    }

    function createKvEl(label, valueNodeOrText, mono) {
      const valNode = valueNodeOrText instanceof Node
        ? valueNodeOrText
        : createEl("strong", { className: mono ? "cell-mono" : "", text: String(valueNodeOrText ?? "-") });
      return createEl("div", { className: "insp-kv" }, createEl("span", { text: label }), valNode);
    }

    function createCodeChipsEl(items) {
      const wrap = createEl("div", { className: "ag-code-chips" });
      (items || []).forEach((item) => {
        wrap.appendChild(createEl("code", { className: "ag-code-chip", text: String(item) }));
      });
      return wrap;
    }

    function createSummaryCallout(text) {
      return createEl("p", { className: "drawer-summary-card", text: String(text || "") });
    }

    const panelLastError = {};
    function humanizeErrorReason(reason) {
      const r = String(reason || "").trim().toLowerCase();
      if (!r || r === "not-measured") return "아직 수집된 실측 데이터가 없습니다.";
      if (r.includes("postgres") || r.includes("unreachable") || r.includes("network") || r.includes("offline")) {
        return "운영 DB 연결이 일시적으로 응답하지 않습니다. 15개 에이전트 정적 역할 정의는 계속 탐색할 수 있습니다.";
      }
      if (r.includes("timeout")) return "응답 시간이 초과되었습니다. 잠시 후 다시 시도해 주세요.";
      if (r.includes("stewardship")) return "담당자 매핑 원장이 아직 집계되지 않았습니다.";
      if (r.startsWith("http_")) return `백엔드 API 응답 오류(${r.replace("http_", "HTTP ")})로 실측을 불러오지 못했습니다.`;
      return "실측 원장 연결을 확인하지 못했습니다 (예제 데이터 미표시).";
    }

    function setPanelBusy(panelId, busy) {
      const sec = document.querySelector(`.panel-view[data-panel-id="${CSS.escape(panelId)}"]`);
      if (!sec) return;
      if (busy) sec.setAttribute("aria-busy", "true");
      else sec.removeAttribute("aria-busy");
    }

    function createEmptyStateEl(opts) {
      const o = opts || {};
      const actions = createEl("div", { style: "display:flex;gap:6px;flex-wrap:wrap;justify-content:center;margin-top:4px" });
      if (o.actionLabel && typeof o.onAction === "function") {
        actions.appendChild(createEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          attrs: { "data-no-float-open": "true" },
          text: o.actionLabel,
          onClick: o.onAction
        }));
      }
      if (o.retryPanelId && isLiveModeNow()) {
        actions.appendChild(createEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm cs-btn-accent",
          attrs: { "data-retry-panel": o.retryPanelId, "data-no-float-open": "true" },
          text: "다시 시도",
          onClick: (ev) => {
            const btn = ev.currentTarget;
            if (o.retryPanelId === "agent-activity") {
              probeActivityWithFilters({ shimmerDelta: true });
            } else {
              probePanelEndpoint(o.retryPanelId, { force: true });
            }
            flashButtonFeedback(btn, "재조회 중...", 1200);
          }
        }));
      }
      return createEl("div", { className: "cs-empty-state fdai-empty-elegant" },
        createEl("span", { className: "cs-empty-state-title", text: o.title || "표시할 항목이 없습니다." }),
        o.desc ? createEl("span", { className: "cs-empty-state-desc", text: o.desc }) : null,
        actions.childNodes.length > 0 ? actions : null
      );
    }

    function createKvGridEl(pairs) {
      const grid = createEl("div", { className: "drawer-kv-grid" });
      (pairs || []).forEach(([k, v]) => {
        let ddEl;
        if (v instanceof Node) {
          ddEl = createEl("dd", { className: "insp-kv-wrap" }, v);
        } else {
          const text = String(v ?? "-");
          const isLong = text.length > 20 || /[/:_-]/.test(text);
          ddEl = createEl("dd", {
            className: isLong ? "insp-kv-wrap" : "",
            attrs: text.length > 16 ? { "data-ut-tip": text } : {},
            text
          });
        }
        const cell = createEl("div", { className: "drawer-kv-cell" },
          createEl("dt", { text: String(k) }),
          ddEl
        );
        grid.appendChild(cell);
      });
      return grid;
    }

    function createTechDetailsEl(rows, extraNodes, summaryTitle) {
      const validRows = (rows || []).filter((pair) => pair && pair[1] != null && String(pair[1]).trim() !== "");
      const extras = (extraNodes || []).filter((n) => n instanceof Node);
      if (validRows.length === 0 && extras.length === 0) return null;
      const details = document.createElement("details");
      details.className = "drawer-tech-details";
      const summary = createEl("summary", null,
        createEl("span", { text: summaryTitle || `세부 구조 (${validRows.length + extras.length}건)` }),
        createEl("span", { className: "drawer-tech-hint", text: "펼쳐서 확인" })
      );
      const list = createEl("div", { className: "drawer-tech-list" });
      validRows.forEach(([k, v]) => {
        const text = String(v);
        list.appendChild(createEl("div", { className: "drawer-tech-row" },
          createEl("span", { text: String(k) }),
          createEl("code", {
            className: "cell-mono insp-kv-wrap",
            attrs: text.length > 16 ? { "data-ut-tip": text } : {},
            text
          })
        ));
      });
      extras.forEach((node) => list.appendChild(node));
      details.appendChild(summary);
      details.appendChild(list);
      return details;
    }

    const AGENT_ACTION_KO = {
      "control_loop.t1_evaluate": "제어 루프 규칙·위험 평가",
      "control_loop.abstain": "증거 보수 판단 (실행 유보)",
      "control_loop.t0_match": "규칙 기반 일치 확인",
      "control_loop.t2_reason": "잔여 모호성 검증 추론",
      "risk_gate.unified": "통합 위험 게이트 판정",
      "handover.readiness.observed": "인수인계 준비 상태 관측",
      "mimir.rule-source.observed": "규칙 카탈로그 원천 관측",
      "decision-evidence.admission-retained": "판단 근거 증적 보존 완료",
      "measurement.control_loop.v1": "운영 제어 루프 관측 완료",
      "measurement.control_loop": "운영 제어 루프 관측 완료",
      "audit.record": "운영 이력 해시 봉인",
      "semantic.graph_evidence_refresh": "온톨로지 대화 근거 갱신",
      "observer.deployment.refreshed": "배포 환경 관측 갱신",
      "rca.hypothesis": "원인 분석 가설 수립",
      "hil.request.dispatch_unavailable": "승인 알림 전달 대기",
      "fdai.event.normalized": "원천 이벤트 정규화",
      "fdai.anomaly.detected": "운영 이상 징후 감지",
      "fdai.anomaly.resolved": "운영 이상 정상화 확인",
      "fdai.forecast.updated": "용량 포화 사전 예측",
      "fdai.verdict.issued": "정책·위험 판정 발행",
      "fdai.approval.requested": "담당자 승인 요청 등록",
      "fdai.audit.recorded": "운영 이력 해시 봉인",
      "fdai.rule.grounded": "보안·운영 규칙 근거 대조",
      "fdai.effect.verified": "독립 효과 검증 통과",
      "fdai.context.indexed": "인벤토리 스냅샷 색인",
      "fdai.domain.advisory": "도메인 전문 자문 발행",
      "fdai.chat.summary": "운영자 요약 브리핑 생성",
      "aks_observer.plan.configure": "AKS 관측기 배포 계획 구성",
      "hil.aks_observer.owner_immediate_approve": "소유자 즉시 승인",
      "aks_observer.bundle.prepare_execute": "AKS 관측기 배포 번들 실행",
      "aks_observer.image.verify": "컨테이너 이미지 서명·다이제스트 검증",
      "aks_observer.job.progress": "AKS 관측기 배포 작업 진행",
      "settings.general.patch": "콘솔 운영 설정 변경 기록",
      "settings.integrations.patch": "외부 연동 설정 변경 기록",
      "settings.notifications.patch": "알림 채널 설정 변경 기록",
      "settings.security.patch": "보안·권한 설정 변경 기록",
      "settings.models.patch": "AI 모델 설정 변경 기록",
      "settings.onboarding.azure_scope_put": "Azure 관제 범위 설정 변경",
      "settings.onboarding.azure_scope_get": "Azure 관제 범위 조회",
      "live_cve_feed_history": "실시간 CVE 피드 이력 동기화",
      "live_cve_feed_sync": "실시간 CVE 피드 메타 동기화",
      "cve_sync.run": "CVE 카탈로그 동기화",
      "model_provisioning.deploy": "AI 모델 배포 실행",
      "azure.resource_graph.observe": "Azure 리소스 인벤토리 관측",
      "azure.resource_graph.tombstone": "삭제 리소스 툼스톤 기록",
      "inventory.observer.sync": "Azure 자산 목록 빠른 동기화",
      "ontology.resource.projected": "온톨로지 리소스 그래프 반영",
      "control_loop.t0_evaluate": "T0 OPA 정책 규칙 평가",
      "azure.monitor.metrics.read": "Azure Monitor 메트릭 관측",
      "azure.log_analytics.query": "Log Analytics 로그 질의",
      "fdai.rule_evaluator.tick": "규칙 카탈로그 정기 평가",
      "observation_campaign.metrics": "성능 지표 정기 점검 완료",
      "observation_campaign.logs": "운영 로그 정기 점검 완료",
      "observation_campaign.guest-logs": "게스트 로그 정기 점검 완료",
      "observation_campaign.rules": "정책 규칙 정기 점검 완료",
      "observation_campaign.activity-log": "활동 기록 정기 수집 완료",
      "observation_campaign.inventory": "자산 목록 정기 동기화 완료",
      "observation_campaign.cost": "비용 정기 점검 완료",
      "observation_campaign.recovery": "복구 검증 정기 점검 완료",
      "observation-campaign.source-transition": "관측 캠페인 원천 상태 전환",
      "azure.resource_graph.poll": "Azure Resource Graph 심층 조회",
      "azure.arm.fast_poll": "Azure ARM 고속 상태 확인",
      "analyzer.finding.detected": "T0 규칙 위반 탐지",
      "ontology.finding.open": "온톨로지 규칙 탐지 기록"
    };

    const AGENT_ACTOR_KO = {
      "handover-readiness-observer": "인수인계 관측기 (Odin)",
      "runtime.startup": "런타임 기동 관리자 (Odin)",
      "fdai.core.control_loop": "정책·제어 루프 엔진 (Forseti)",
      "fdai.pantheon.forseti": "정책·위험 판정 엔진 (Forseti)",
      "fdai.pantheon.forseti.t0_opa": "T0 OPA 규칙 판정기 (Forseti)",
      "fdai.core.rca": "이력 회고 엔진 (Norns)",
      "fdai.core.hil_resume": "승인 워크플로 중재 (Var)",
      "fdai.core.hil_resume.load_control": "승인 부하 제어 (Var)",
      "fdai.delivery.observation_campaign": "연속 관측 수집기 (Heimdall)",
      "fdai.delivery.observation_campaign:inventory": "인벤토리 관측 캠페인 수집기 (Huginn)",
      "fdai.delivery.observation_campaign:activity-log": "활동 로그 캠페인 수집기 (Huginn)",
      "fdai.delivery.observation_campaign:rules": "규칙 평가 캠페인 엔진 (Forseti)",
      "fdai.delivery.observation_campaign:metrics": "메트릭 관측 캠페인 수집기 (Heimdall)",
      "fdai.delivery.observation_campaign:logs": "로그 관측 캠페인 수집기 (Heimdall)",
      "fdai.delivery.observation_campaign:guest-logs": "게스트 로그 캠페인 수집기 (Heimdall)",
      "fdai.delivery.observation_campaign:cost": "비용 관측 캠페인 자문기 (Njord)",
      "fdai.delivery.observation_campaign:recovery": "복구 검증 캠페인 관측기 (Vidar)",
      "fdai.delivery.azure_log_observer": "Azure 로그·메트릭 관측기 (Heimdall/Huginn)",
      "fdai.delivery.rule_evaluator": "규칙 평가 엔진 (Mimir)",
      "fdai.delivery.azure_inventory_observer": "Azure 인벤토리 관측기 (Huginn)",
      "fdai.delivery.inventory_delta": "인벤토리 변경 수집기 (Huginn)",
      "fdai.delivery.ontology_projection": "온톨로지 그래프 프로젝터 (Muninn)",
      "fdai-aks-observer-provision-executor": "AKS 관측기 실행기 (Thor/Vidar)",
      "local-console-operator": "콘솔 운영자 요청·승인 (Var/Odin)",
      "console-v1-operator": "콘솔 감사 기록기 (Saga)",
      "fdai.system": "시스템 조정기 (Odin)"
    };

    const CATEGORY_KO = {
      resilience: "복원력",
      security: "보안",
      cost: "비용 거버넌스",
      inventory: "인벤토리",
      governance: "거버넌스",
      chaos: "카오스 복원력",
      detection: "이상 감지",
      incident: "인시던트 대응",
      remediation: "복구·조치",
      response_plan: "대응 계획",
      investigation: "원인 분석",
      reporting: "보고·감사",
      knowledge: "지식·온톨로지",
      scheduling: "일정 자동화",
      ops: "운영 조치",
      tool: "보조 도구",
      core: "핵심 제어"
    };

    const ROLE_KO = {
      Reader: "조회 권한",
      Contributor: "운영 기여 권한",
      Approver: "승인 권한",
      Owner: "소유자 권한"
    };

    const OBJECT_TYPE_KO = {
      ArbitrationDecision: "조정 결정",
      PortfolioReview: "주간 검토",
      Event: "운영 이벤트",
      Change: "변경 기록",
      Anomaly: "이상 징후",
      Drift: "구성 편차",
      Forecast: "사전 예측",
      ForecastOutcome: "예측 결과 검증",
      RetrievalValidation: "근거 검색 검증",
      EvidenceConflict: "증거 충돌 기록",
      RecoveryEffectObservation: "복구 효과 관측",
      Verdict: "정책 판정",
      SecurityEvent: "보안 이벤트",
      ArbitrationRequest: "조정 요청",
      ProspectiveLineage: "변경 영향 계보",
      Approval: "담당자 승인 요청",
      ActionRun: "격리 실행 이력",
      Rollback: "자동 복구·롤백",
      Conversation: "운영자 대화",
      Turn: "대화 턴",
      HandoffEscalation: "담당자 에스컬레이션",
      PostTurnReview: "응답 사후 검토",
      CostAnomaly: "비용 이상 탐지",
      CapacityForecast: "용량 포화 예측",
      CapacityGraduationRecommendation: "용량 자동화 승격 권고",
      ChaosExperiment: "복원력 검증 실험",
      ResilienceScore: "복원력 지표",
      Rule: "운영 규칙",
      Policy: "보안 정책",
      PolicyActivationRequest: "정책 활성화 요청",
      RuleGenerationBuildRequest: "규칙 생성 요청",
      RuleGenerationBuildResult: "규칙 생성 결과",
      StateSnapshot: "인벤토리 상태 스냅샷",
      ContextIndex: "운영 문맥 색인",
      AuditEntry: "운영 이력 기록",
      Issue: "운영 추적 이슈",
      RuleCandidate: "규칙 개선 후보",
      Pattern: "반복 장애 패턴"
    };

    const WORKFLOW_KO = {
      "alert-evaluation-change": ["경보 평가 기준 변경", "경보 임계치·평가 조건 변경을 사전 검토하고 안전하게 제안합니다."],
      "alert-notification-window-change": ["경보 알림 시간대 조정", "경보 알림 억제·허용 시간대 변경을 검토 후 적용합니다."],
      "alert-routing-change": ["경보 수신 경로 변경", "경보가 전달되는 담당자·채널 라우팅 규칙을 검토합니다."],
      "architecture-review": ["아키텍처 안전성 검토", "리소스 구성과 의존성 경계의 아키텍처 위험을 점검합니다."],
      "blast-radius-gated-service-restart": ["영향 범위 검증 후 서비스 재시작", "영향 범위를 먼저 계산한 뒤 승인된 서비스만 재시작합니다."],
      "change-risk-gated-scale-in": ["위험도 검증 후 인스턴스 축소", "실시간 헬스 점검과 위험 평가를 거쳐 안전하게 축소합니다."],
      "chaos-detection-validation": ["카오스 감지 능력 검증", "격리된 테스트 환경에서 이상 감지·대응 흐름을 검증합니다."],
      "deployment-release-request": ["배포 · 릴리스 요청", "환경별 배포 릴리스 변경 요청을 승인 절차에 따라 생성합니다."],
      "dr-failover-drill": ["재해 복구(DR) 전환 훈련", "복제된 리소스의 장애 전환 절차와 복구 시간을 검증합니다."],
      "operational-planning": ["운영 변경 계획 수립", "우선순위·영향 범위·롤백 조건을 포함한 운영 계획을 작성합니다."],
      "planned-vm-start-change": ["계획된 가상머신 기동", "승인된 일정에 맞춰 Azure 가상머신을 안전하게 시작합니다."],
      "predictive-scale": ["사전 예측 기반 확장", "부하 포화 예측 신호에 따라 선제적 용량 확장을 제안합니다."],
      "scheduled-error-triage": ["정기 오류 분류 점검", "주기적으로 최근 오류 로그와 이상 징후를 모아 분류합니다."],
      "scheduled-gpu-python-task": ["예약 GPU Python 진단 작업", "검증된 Python 분석 스크립트를 격리 환경에서 예약 실행합니다."],
      "security-kpi-followup": ["보안 지표 후속 조치", "미달된 보안 지표에 대한 추적 이슈와 보완 과제를 등록합니다."],
      "sre4sre-self-debug": ["운영 제어 플레인 자가 진단", "FDAI 자체 운영 이상을 진단하고 수정 방안을 제안합니다."]
    };

    const ACTION_TYPE_KO = {
      "governance.grant-exemption": ["규칙 예외 한시 허용", "특정 리소스 그룹에 기한이 정해진 규칙 예외를 검토 후 부여합니다."],
      "governance.override-ceiling": ["위험 허용 상한 임시 조정", "지정된 대상의 위험 게이트 상한을 운영자 승인으로 조정합니다."],
      "governance.override-promote-action-type": ["작업 모드 운영자 승격", "책임자가 서명한 승인으로 작업 실행 모드를 단계적으로 승격합니다."],
      "governance.promote-action-type": ["작업 유형 운영 승격", "검증된 승격 증적을 바탕으로 작업 유형의 실행 모드를 전환합니다."],
      "governance.promote-effect-model": ["영향 예측 모델 승격", "소유자 승인을 거친 그래프 영향 모델을 운영에 반영합니다."],
      "governance.promote-typed-selection-read": ["검증 조회 바인딩 승격", "독립 검증을 통과한 타입별 조회 연결을 운영에 승격합니다."],
      "governance.reapply-rule-assignment": ["만료 예외 규칙 재적용", "한시 예외 기간이 끝난 규칙 할당을 원래대로 복구 적용합니다."],
      "governance.retire-rule": ["운영 규칙 적용 종료", "검토된 변경 절차를 거쳐 더 이상 쓰지 않는 규칙을 비활성화합니다."],
      "ops.apply-human-access": ["운영자 역할 권한 부여", "소유자 승인을 거쳐 지정된 운영 역할 그룹에 사용자를 추가합니다."],
      "ops.deallocate-vm": ["가상머신 할당 해제(중지)", "개발 운영 게이트웨이를 통해 Azure 가상머신을 안전하게 중지합니다."],
      "ops.delete-network-rule": ["네트워크 보안 규칙 삭제", "지정된 범위의 Azure NSG 규칙 1건을 검토 후 삭제합니다."],
      "ops.drain-connection": ["부하 분산 트래픽 차단(드레인)", "백엔드 서버로의 신규 트래픽을 안전하게 차단하고 복구 가능하게 유지합니다."],
      "ops.failover-primary": ["주 리소스 장애 전환", "복제된 SQL·Cosmos DB·스토리지의 주 인스턴스를 보조로 전환합니다."],
      "ops.flush-cache": ["캐시 데이터 초기화", "Redis 또는 CDN 캐시를 비웁니다(되돌릴 수 없는 데이터 평면 작업)."],
      "ops.publish-change-summary": ["변경 요약 보고서 발행", "지정 기간 동안 리소스 그룹에서 발생한 변경 내역을 요약 발행합니다."],
      "ops.restart-service": ["서비스 재시작", "AKS 파드·App Service·Container App 리비전을 안전하게 재시작합니다."],
      "ops.restore-alert-configuration": ["경보 설정 원복 제안", "이전 승인 계획에서 바뀐 경보 설정만 조건부로 되돌리도록 제안합니다."],
      "ops.revoke-human-access": ["운영자 역할 권한 회수", "지정된 운영 역할 그룹에서 사용자 권한 제거를 요청합니다."],
      "ops.rollback-kubernetes-rollout": ["쿠버네티스 배포 롤백", "검증된 다이제스트 이미지 버전으로 Kubernetes 배포를 복구합니다."],
      "ops.rotate-cert": ["TLS 인증서 교체", "Application Gateway·Front Door·사용자 도메인 인증서를 교체합니다."],
      "ops.scale-in": ["인스턴스 · 복제본 축소", "실시간 상태 점검을 확인한 뒤 컴퓨트 인스턴스 수를 줄입니다."],
      "ops.scale-out": ["인스턴스 · 복제본 확장", "부하 대응을 위해 컴퓨트 인스턴스 수를 늘립니다(비용 증가 검토)."],
      "ops.set-alert-notification-window": ["경보 알림 시간대 설정", "기존 경보 처리 규칙에 제한된 알림 허용·억제 시간대를 제안합니다."],
      "ops.start-vm": ["가상머신 시작", "개발 운영 게이트웨이를 통해 중지된 Azure 가상머신을 기동합니다."],
      "ops.switch-t2-proposer-route": ["검증 추론 모델 경로 전환", "추론 기본 경로를 사전 검증된 보조 모델 경로로 안전하게 전환합니다."],
      "ops.tune-alert-evaluation": ["경보 임계치 조정", "지원되는 경보 규칙의 임계치·평가 조건 변경안을 제안합니다."],
      "ops.update-alert-routing": ["경보 수신 대상 변경", "기존 경보 규칙의 알림 전달 대상과 채널 변경을 제안합니다."],
      "ops.upsert-network-rule": ["네트워크 보안 규칙 등록·수정", "지정 범위의 Azure NSG 규칙을 검토 후 생성하거나 갱신합니다."],
      "remediate.apply-preflight-toggle": ["배포 사전 점검 정책 보완", "배포 사전 점검에서 차단된 Terraform 계획을 정책 기준에 맞게 보완합니다."],
      "remediate.assign-identity": ["관리 ID 연결", "컴퓨트 리소스에 시스템 또는 사용자 지정 관리 ID를 안전하게 연결합니다."],
      "remediate.azure-policy-managed": ["Azure Policy 연계 보완", "Azure Policy 기본 제공 규칙에 대응하는 표준 보안 보완 절차입니다."],
      "remediate.disable-public-access": ["공용 네트워크 접근 차단", "스토리지·DB 등의 인증 없는 공용 인터넷 접근을 비활성화합니다."],
      "remediate.enable-backup-protection": ["백업 · 삭제 보호 활성화", "데이터 리소스에 백업·시점 복구·일시 삭제·버전 관리를 활성화합니다."],
      "remediate.enable-diagnostic-settings": ["진단 로그 · 메트릭 수집 연결", "대상 리소스의 로그와 메트릭을 중앙 모니터링으로 전송하도록 설정합니다."],
      "remediate.enable-encryption": ["저장·전송 데이터 암호화 활성화", "스토리지·데이터 리소스의 저장 및 전송 구간 암호화를 활성화합니다."],
      "remediate.enable-purge-protection": ["키 보관소 영구 삭제 보호 활성화", "Key Vault에 되돌릴 수 없는 영구 삭제 보호를 켭니다(비가역 검토 필요)."],
      "remediate.enable-rbac": ["RBAC 기반 접근 제어 전환", "키 보관소·AKS·스토리지를 레거시 키 방식에서 RBAC 권한으로 전환합니다."],
      "remediate.enable-tde": ["DB 투명 데이터 암호화 활성화", "SQL 또는 PostgreSQL 데이터베이스의 투명 데이터 암호화를 켭니다."],
      "remediate.enable-zone-redundancy": ["가용 영역 중복 활성화", "DB·캐시·VMSS·AKS 노드 풀에 다중 가용 영역 복원력을 적용합니다."],
      "remediate.kubernetes-network-policy": ["쿠버네티스 네트워크 정책 적용", "관측성을 유지하면서 네임스페이스 단위 Kubernetes 네트워크 정책을 적용합니다."],
      "remediate.remove-orphan-resource": ["미사용 고아 리소스 정리", "미연결 디스크·미할당 공용 IP 등 입증된 유휴 리소스를 안전하게 삭제합니다."],
      "remediate.restrict-network-access": ["광범위 네트워크 접근 제한", "인터넷 전체에 열린 SSH/RDP 등 과도한 인바운드 NSG 규칙을 축소합니다."],
      "remediate.right-size": ["리소스 용량 적정화", "실제 사용량에 맞춰 컴퓨트 수량이나 SKU를 조정해 비용을 절감합니다."],
      "remediate.right-size-role": ["최소 권한으로 역할 축소", "과도하게 부여된 워크로드 ID 권한을 필요한 최소 권한으로 좁힙니다."],
      "remediate.rotate-secret": ["비밀 값 · 인증서 주기 교체", "키 보관소의 비밀 값과 인증서를 연관 리소스 영향 점검 후 교체합니다."],
      "remediate.set-retention-policy": ["로그 · 백업 보관 기간 조정", "로그 작업 영역 및 삭제 보호 보관 기간을 정책 기준에 맞게 조정합니다."],
      "remediate.set-tls-policy": ["최소 TLS 보안 수준 상향", "리소스의 최소 TLS 버전과 HTTPS 전용 설정을 보안 기준 이상으로 높입니다."],
      "remediate.subscription-tag-add": ["구독 필수 태그 추가", "선택한 Azure 구독에 검토된 필수 관리 태그를 부착합니다."],
      "remediate.tag-add": ["리소스 필수 태그 부착", "누락된 소유자·비용 부서·환경 태그를 대상 리소스에 추가합니다."],
      "tool.file-irp-followup": ["장애 대응 후속 과제 등록", "원인 분석 권고안을 추적 가능한 장애 대응 후속 이슈로 등록합니다."],
      "tool.file-security-followup": ["보안 개선 후속 이슈 등록", "보안 지표 미달 항목에 대한 추적 이슈를 자동으로 기록합니다."],
      "tool.generate-pdf": ["운영 보고서 PDF 생성", "복원력 요약·비용 보고서·변경 감사 자료를 PDF 문서로 출력합니다."],
      "tool.open-fix-pr": ["수정 코드 PR 생성", "감지된 운영 결함을 해결하는 Pull Request를 자동으로 제안합니다."],
      "tool.open-incident-ticket": ["외부 장애 티켓 생성", "연동된 외부 장애 관리 도구에 티켓을 생성하고 기록을 연결합니다."],
      "tool.request-release": ["환경 배포 릴리스 PR 요청", "승인 절차를 거쳐 대상 환경의 배포 릴리스 PR을 생성합니다."],
      "tool.run-chaos-experiment": ["복원력 카오스 실험 실행", "통제된 장애 주입 환경에서 등록된 카오스 시나리오를 실행합니다."],
      "tool.run-investigation": ["리소스 심층 조사 실행", "대상 리소스의 읽기 전용 심층 조사를 수행하고 타임라인을 저장합니다."],
      "tool.run-python-on-vm": ["관리 VM Python 진단 실행", "검증된 Python 진단 아티팩트를 관리 대상 Linux VM에서 안전하게 실행합니다."]
    };

    const CAPABILITY_KO = {
      "chaos.run_experiment": ["장애 주입 복원력 실험", "통제된 가역 장애 주입으로 감지부터 완화까지의 대응 절차를 검증합니다."],
      "cost.metering": ["사용량 · 비용 집계", "대화·일·월 단위로 모델 토큰 사용량과 비용을 투명하게 집계합니다."],
      "observability.trend-analysis": ["추세 · 이상 징후 분석", "시계열 이상 징후, 부하 예측 및 복합 신호 조건을 분석합니다."],
      "observability.resource-discovery": ["Azure 리소스 자동 탐색", "허용된 구독·범위 내의 Azure 리소스 인벤토리를 수집합니다."],
      "observability.metric-query": ["Azure Monitor 메트릭 조회", "Prometheus·Metrics API·KQL 중 적합한 경로로 메트릭을 조회합니다."],
      "observability.metric-discovery": ["지원 메트릭 자동 판별", "알려진 메트릭마다 가장 빠르고 정확한 조회 백엔드를 선택합니다."],
      "incident.create": ["장애 등록", "심각도와 작업 묶음 정보를 포함해 확인된 장애 건을 등록하고 감사 기록합니다."],
      "paging.pagerduty": ["PagerDuty 당직 호출", "중복 없는 운영 당직 호출을 발송하고 장애 상태를 동기화합니다."],
      "incident.platform-reception": ["외부 장애 이벤트 수신", "외부 장애 관리 도구의 이벤트를 주기적으로 수집해 중복 없이 정규화합니다."],
      "incident.rich-card": ["협업 채널 요약 카드 전송", "Teams와 Slack에 심각도·상태·권고 조치·근거가 담긴 카드를 표시합니다."],
      "paging.on-call": ["온콜 당직자 자동 조회", "교대 일정에 맞는 에스컬레이션 담당자와 안전한 폴백 대상을 확인합니다."],
      "incident.platform-writeback": ["외부 장애 티켓 상태 갱신", "PagerDuty·ServiceNow 티켓의 인지·해결·메모를 연동 갱신합니다."],
      "investigation.background": ["장기 심층 조사 이어서 수행", "취소·완료 관리가 가능한 백그라운드 조사 상태를 지속 보존합니다."],
      "investigation.cross-source": ["교차 원천 증거 상관 분석", "인벤토리·텔레메트리·변경 이력·감사·지식 문서를 교차 연결합니다."],
      "investigation.delegation": ["범위 제한 하위 탐색 위임", "축소된 읽기 전용 권한으로 1단계 심층 탐색 작업을 위임합니다."],
      "investigation.run": ["교차 리소스 원인 분석", "요청 즉시 연관 리소스를 조사해 원인 분석과 우선순위 권고안을 도출합니다."],
      "observability.topology": ["애플리케이션 의존성 지도 구성", "리소스 간 연결 관계와 장애 전파 경로를 토폴로지로 투영합니다."],
      "observability.log-query": ["Log Analytics 로그 조회", "단일 작업 영역 범위에서 검증된 KQL 쿼리로 로그를 조회합니다."],
      "observability.activity-log": ["Azure 활동 변경 이력 조회", "관리 작업 변경과 배포 기록을 조회하고 장애 시점과 대조합니다."],
      ["investigation." + "par" + "allel"]: ["독립 진단 병렬 실행", "제한된 동시성으로 여러 진단 분석기와 격리 워커를 병렬 실행합니다."],
      "observability.deep-diagnostics": ["리소스 심층 진단 실행", "리소스 분석기와 검증된 Python·Shell 진단 스크립트로 원인을 점검합니다."],
      "operations.azure-cli-read": ["검증된 Azure 읽기 명령 실행", "신뢰된 구독 범위에서 등록된 읽기 전용 Azure CLI 명령만 실행합니다."],
      "observability.trace-query": ["분산 요청 추적 조회", "요청과 의존성 호출 구간을 타입화된 원인 분석 스팬으로 투영합니다."],
      "knowledge.graph": ["영구 운영 지식 그래프 구축", "리소스 객체와 연결 관계를 PostgreSQL 지식 그래프로 지속 관리합니다."],
      "extensibility.http": ["거버넌스 HTTP 도구 호출", "서버가 통제하는 등록된 MCP·웹훅·도구 어댑터를 안전하게 호출합니다."],
      "extensibility.mcp": ["MCP 외부 도구 연동", "카탈로그와 정책 통제 아래 외부 MCP 도구를 탐색·연결합니다."],
      "extensibility.kusto": ["범위 제한 Kusto 조회 생성", "신뢰된 KQL 템플릿과 명시적 범위 제한으로 메트릭을 조회합니다."],
      "extensibility.link": ["검증 근거 링크 생성", "임의 코드 실행 없이 안전한 출처·증거 참조 링크를 제공합니다."],
      "knowledge.auto-learning": ["완료 작업 사후 학습 제안", "사용자 동의 절차를 거쳐 완료된 작업에서 개선 제안을 도출합니다."],
      "knowledge.resource-priority": ["동일 리소스 근거 우선 검색", "현재 보고 있는 리소스의 기억·패턴·과거 장애를 최우선으로 찾습니다."],
      "devops.azure-devops": ["Azure DevOps 변경 이력 조회", "정규화된 Azure DevOps 배포·변경 근거를 읽어 원인 분석에 반영합니다."],
      "devops.github": ["GitHub 운영 읽기 · PR 연동", "배포 변경을 읽고 거버넌스 절차에 따라 이슈·PR·워크플로를 연동합니다."],
      "knowledge.register": ["운영 문서 · 코드 저장소 등록", "런북 문서와 코드 저장소를 연결해 분석 근거로 활용합니다."],
      "knowledge.tsg": ["장애 대응 가이드 검색", "승인된 위키와 운영 문서를 지식 파이프라인으로 수집해 검색합니다."],
      "knowledge.past-incidents": ["과거 유사 장애 패턴 재활용", "해결된 유사 장애 사례를 검색해 현재 상황에 맞게 재검증합니다."],
      "extensibility.python": ["검증된 Python 작업 실행", "다중 파일 아티팩트를 사전 검증한 뒤 격리 환경에서 실행 계획합니다."],
      "extensibility.shell": ["검증된 Shell 작업 실행", "Shell 스크립트를 검증하고 등록된 격리 샌드박스에서만 실행합니다."],
      "knowledge.document-search": ["운영 런북 · 절차서 검색", "런북, 아키텍처 가이드, 운영 절차서를 색인해 근거와 함께 검색합니다."],
      "knowledge.user-memory": ["확인된 운영 사실 기억 저장", "출처와 만료 기한을 포함해 담당자가 확인한 운영 사실을 저장합니다."],
      "operations.typed-mutation": ["거버넌스 Azure 변경 적용", "사전 검증·잠금·롤백·승인이 포함된 등록 작업으로만 Azure를 변경합니다."],
      "safety.human-approval": ["위험도 기반 담당자 승인 강제", "규칙 기반 정책·위험도·권한·승인 검증을 통과해야만 변경을 허용합니다."],
      "operations.kubectl": ["거버넌스 쿠버네티스 작업", "등록된 kubectl 진단과 승격된 안전 조치만 제한적으로 수행합니다."],
      "reporting.pdf": ["인쇄용 PDF 보고서 생성", "운영·감사 보고서를 인쇄 품질의 PDF 문서로 생성합니다."],
      "reporting.visualization": ["차트 · 대시보드 시각화 생성", "시계열·히트맵·흐름·신뢰도 지표를 선언형 차트로 렌더링합니다."],
      "investigation.report": ["원인 분석 종합 보고서 작성", "타임라인·상관 분석·우선순위 권고안을 제한 시간 내에 보고서로 정리합니다."],
      "measurement.dora": ["DORA 배포 성과 지표 측정", "배포 빈도·리드 타임·변경 실패율·복구 시간을 자동 산출합니다."],
      "measurement.slo": ["SLO 오류 예산 측정", "다중 시간창 소진율을 계산하고 임계 초과 시 경보를 발행합니다."],
      "audit.append-only": ["불변 운영 감사 증적 기록", "모든 종료 판단과 결과를 해시 사슬 변경 불가 운영 이력에 기록합니다."],
      "communication.teams": ["Microsoft Teams 상황 공유", "서명된 상황 요약 카드와 스레드 답글로 운영 팀에 공유합니다."],
      "communication.email": ["이메일 보고서 발송", "정기 운영 보고서와 이해관계자 브리핑을 이메일로 발송합니다."],
      "irp.author": ["장애 대응 계획 작성", "유사 장애로 사전 시험한 게이트 기반 대응 계획을 작성합니다."],
      "automation.workflow": ["거버넌스 자동화 워크플로 작성", "버전 관리되는 워크플로 정의를 검증하고 표준 경로로 실행합니다."],
      "incident.response-filter": ["장애 대응 계획 조건 필터링", "이벤트 트리거·담당자 연결·활성 워크플로 조건을 정밀 매칭합니다."],
      "irp.respond": ["경보 자동 대응 절차", "경보 수신→조사→완화 제안→담당자 승인→알림까지 일관 대응합니다."],
      "incident.specialist-routing": ["전담 에이전트 자동 배정", "대상 객체 유형에 따라 책임이 고정된 전담 에이전트로 작업을 배정합니다."],
      "incident.run-mode": ["검토 · 자율 실행 모드 판정", "승격 상태·정책·위험도·증거·권한에 따라 자율 수준을 결정합니다."],
      "automation.specialists": ["15개 전문 에이전트 협업", "역할이 고정된 15개 에이전트와 검증된 도구가 이벤트 통로로 협업합니다."],
      "scheduler.create_task": ["정기 모니터링 작업 예약", "제어 루프로 주기적 점검을 재진입시키는 예약 작업을 생성합니다."],
      "scheduling.history": ["예약 실행 이력 점검", "중복 방지 실행 기록과 제한된 최근 수행 이력을 투명하게 제공합니다."],
      "scheduling.lifecycle": ["예약 작업 수명주기 관리", "예약 작업 생성·일시정지·재개·수정·즉시 실행·취소를 통합 관리합니다."]
    };

    const STAGE_KO = {
      recorded: "기록 완료",
      shadow: "관찰 기록",
      enforce: "자동 적용",
      t1_evaluate: "규칙 평가",
      abstain: "실행 유보",
      allow: "자동 허용",
      deny: "정책 차단",
      hil: "승인 대기",
      pending: "대기 중",
      completed: "완료",
      observed: "관측 완료",
      t1_similarity: "규칙 유사도 평가",
      trust_router: "신뢰 경로 판정",
      t0_deterministic: "규칙 기반 판정",
      t2_verifier: "검증 추론"
    };

    const H = {
      humanize() {
        return (window.fdaiV1Humanize && typeof window.fdaiV1Humanize === "object")
          ? window.fdaiV1Humanize
          : (window.fdaiV1Live && window.fdaiV1Live.humanize) || null;
      },
      resourceType(raw) {
        const s = String(raw || "").trim();
        if (!s) return "관측 대상";
        const h = this.humanize();
        if (h && typeof h.resourceType === "function") return h.resourceType(s);
        return s;
      },
      action(raw) {
        const s = String(raw || "").trim();
        if (!s) return "운영 이벤트 기록";
        const low = s.toLowerCase();
        if (AGENT_ACTION_KO[low]) return AGENT_ACTION_KO[low];
        if (low.startsWith("startup_readiness.")) return "시스템 기동 준비 상태 점검";
        if (low.startsWith("observer.")) return "원천 이벤트 관측 수집";
        if (low.startsWith("mimir.")) return "규칙 카탈로그 관측·평가";
        if (low.startsWith("decision-evidence.")) return "판단 근거 증적 보존";
        if (low.startsWith("control_loop.")) return "운영 제어 루프 판단";
        if (low.startsWith("observation_campaign.")) return "정기 점검 완료";
        const h = this.humanize();
        if (h && typeof h.action === "function") return h.action(s);
        return s;
      },
      actor(raw) {
        const s = String(raw || "").trim();
        if (!s) return "FDAI 시스템";
        const low = s.toLowerCase();
        if (AGENT_ACTOR_KO[low]) return AGENT_ACTOR_KO[low];
        if (low.startsWith("fdai.delivery.observation_campaign:")) {
          const dom = low.slice("fdai.delivery.observation_campaign:".length);
          if (dom === "inventory" || dom === "activity-log") return "인벤토리 관측 캠페인 수집기 (Huginn)";
          if (dom === "rules") return "규칙 평가 캠페인 엔진 (Forseti)";
          if (dom === "cost") return "비용 관측 캠페인 자문기 (Njord)";
          if (dom === "recovery") return "복구 검증 캠페인 관측기 (Vidar)";
          return "연속 관측 수집기 (Heimdall)";
        }
        const direct = AGENT_MAP[s] || AGENTS.find((a) => a.name.toLowerCase() === low);
        if (direct) return `${direct.name} (${direct.shortRole})`;
        const h = this.humanize();
        if (h && typeof h.actor === "function") return h.actor(s);
        return s;
      },
      mode(raw) {
        const s = String(raw || "").trim();
        if (!s) return "미측정";
        const low = s.toLowerCase();
        if (STAGE_KO[low]) return STAGE_KO[low];
        const h = this.humanize();
        if (h && typeof h.mode === "function") return h.mode(s);
        return s;
      },
      modeShort(raw) {
        const s = String(raw || "").trim().toLowerCase();
        if (!s) return "미측정";
        if (s === "shadow") return "관찰 전용";
        if (s === "enforce") return "자동 적용";
        if (s === "dry_run" || s === "dry-run") return "사전 검증";
        if (s === "advisory") return "권고 전용";
        return this.mode(s).replace(/\s*\([^)]*\)\s*/g, "").trim() || s;
      },
      ruleId(raw) {
        const s = String(raw || "").trim();
        if (!s) return "";
        // Same rule names as the other screens.
        const shared = opsRuleNameKo(s);
        if (shared) return shared;
        const h = this.humanize();
        if (h && typeof h.ruleId === "function") {
          const ko = h.ruleId(s);
          if (ko && /[가-힣]/.test(ko)) return ko;
        }
        return s.replace(/[._-]+/g, " ");
      },
      remediationAction(raw) {
        const s = String(raw || "").trim();
        if (!s) return "";
        const h = this.humanize();
        if (h && typeof h.remediationAction === "function") return h.remediationAction(s);
        return this.action(s);
      },
      severity(raw) {
        const s = String(raw || "").trim();
        if (!s) return "";
        const h = this.humanize();
        if (h && typeof h.severity === "function") return h.severity(s);
        const k = s.toLowerCase();
        if (k === "critical" || k === "sev1" || k === "p0") return "긴급";
        if (k === "high" || k === "sev2" || k === "p1") return "높음";
        if (k === "medium" || k === "sev3" || k === "p2") return "보통";
        if (k === "low" || k === "sev4" || k === "p3") return "낮음";
        if (k === "info" || k === "informational") return "정보";
        return s;
      },
      localClock(isoOrMs) {
        const ms = parseEventEpochMs(isoOrMs);
        if (ms != null && window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
          try {
            const formatted = window.fdaiTimezone.format(ms, { timeOnly: true });
            if (formatted) return formatted;
          } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
        }
        const h = this.humanize();
        if (ms != null && h && typeof h.localClock === "function") return h.localClock(ms);
        if (ms != null) return formatLocalTime(ms);
        return "--:--:--";
      },
      stage(raw) {
        const s = String(raw || "").trim();
        if (!s) return "기록 완료";
        const low = s.toLowerCase();
        if (low === "recorded") return "기록 완료";
        if (low === "evaluated") return "판정 완료";
        if (low === "observed") return "관측 완료";
        if (low === "indexed") return "색인 완료";
        if (low === "open") return "미해결 탐지";
        if (low === "healthy") return "정상";
        if (STAGE_KO[low]) return STAGE_KO[low];
        if (AGENT_ACTION_KO[low]) return AGENT_ACTION_KO[low];
        return this.modeShort(s);
      },
      category(raw) {
        const key = String(raw || "").trim().toLowerCase();
        return CATEGORY_KO[key] || (raw ? String(raw) : "일반");
      },
      role(raw) {
        return ROLE_KO[raw] || String(raw || "조회 권한");
      },
      objectType(raw) {
        const key = String(raw || "").trim();
        if (!key) return "담당 영역";
        return OBJECT_TYPE_KO[key] || this.resourceType(key);
      },
      workflowKo(rawName, mode) {
        const key = String(rawName || "").trim().toLowerCase();
        const hit = WORKFLOW_KO[key];
        if (hit) return { title: hit[0], summary: `${hit[1]} (${this.modeShort(mode)} · 실행 권한 분리)` };
        const fallback = key.replace(/[-_]+/g, " ").trim() || "운영 워크플로";
        return {
          title: `자동화 워크플로 · ${fallback}`,
          summary: `등록된 자동화 워크플로입니다 (${this.modeShort(mode)} · 별도 승인 없이 자동 실행되지 않음).`
        };
      },
      actionTypeKo(rawId, rawCat, rawDesc) {
        const key = String(rawId || "").trim().toLowerCase();
        const hit = ACTION_TYPE_KO[key];
        if (hit) return { title: hit[0], summary: hit[1] };
        const catKo = this.category(rawCat || "core");
        const tail = key.split(".").pop().replace(/[-_]+/g, " ").trim() || "실행 작업";
        const desc = String(rawDesc || "").trim();
        const hasHangul = /[가-힣]/.test(desc);
        return {
          title: `${catKo} · ${tail}`,
          summary: hasHangul ? cleanParens(desc) : `${catKo} 영역의 등록된 운영 실행 작업입니다.`
        };
      },
      capabilityKo(rawId, rawName, rawSummary) {
        const key = String(rawId || "").trim().toLowerCase();
        const hit = CAPABILITY_KO[key];
        if (hit) return { name: hit[0], summary: hit[1] };
        const nameStr = String(rawName || "").trim();
        const sumStr = String(rawSummary || "").trim();
        return {
          name: /[가-힣]/.test(nameStr) ? cleanParens(nameStr) : (nameStr || "지원 기능"),
          summary: /[가-힣]/.test(sumStr) ? cleanParens(sumStr) : "등록된 에이전트 지원 기능입니다."
        };
      },
      duration(ms) {
        return formatDurationKo(ms);
      },
      clean(s) {
        return cleanParens(s);
      },
      timestamp(isoOrMs) {
        const ms = parseEventEpochMs(isoOrMs);
        const h = this.humanize();
        if (ms != null && h && typeof h.timestamp === "function") return h.timestamp(ms);
        if (ms != null) return formatLocalTime(ms, { withDate: true });
        return typeof isoOrMs === "string" && isoOrMs ? isoOrMs : "미측정";
      },
      composeIncidentCopy(ev) {
        const agName = String(ev?.agent || ev?.canonical_agent || "").trim();
        const agMeta = AGENT_MAP[agName];
        const agentShort = agMeta ? `${agMeta.name}(${agMeta.shortRole})` : this.actor(ev?.actor || "");
        const rawTargetName = String(ev?.target_resource_name || "").trim();
        const targetName = (rawTargetName === "*.rego" || rawTargetName.endsWith(".rego")) ? "정책 규칙 묶음" : rawTargetName;
        const rawTarget = String(ev?.target || ev?.target_resource_ref || "").trim();
        const targetDisplay = targetName || (rawTarget ? this.resourceType(rawTarget) : "");
        const hasRealTarget = Boolean(targetDisplay && targetDisplay !== "관측 대상" && targetDisplay !== "구독 전체");
        const ruleKo = ev?.rule_id ? this.ruleId(ev.rule_id) : "";
        const remedKo = ev?.remediation_action ? this.remediationAction(ev.remediation_action) : "";
        const sevKo = ev?.severity ? this.severity(ev.severity) : "";
        const actionKo = this.action(ev?.action_kind || ev?.topic || "");
        const modeShort = ev?.mode ? this.modeShort(ev.mode) : "";

        const coreAction = ruleKo || actionKo;
        const parts = [];
        if (hasRealTarget) parts.push(targetDisplay);
        if (coreAction) parts.push(coreAction);
        let headline = parts.join(": ") || actionKo;
        if (remedKo && remedKo !== coreAction) {
          headline = `${headline} → ${remedKo}`;
        }

        let sentence;
        if (hasRealTarget && ruleKo && remedKo) {
          sentence = `${agentShort}가 ${targetDisplay}에서 '${ruleKo}' 규칙을 평가해 '${remedKo}' 조치를 제안했습니다.`;
        } else if (hasRealTarget && ruleKo) {
          sentence = `${agentShort}가 ${targetDisplay} 대상으로 '${ruleKo}' 규칙을 점검했습니다.`;
        } else if (hasRealTarget && remedKo) {
          sentence = `${agentShort}가 ${targetDisplay} 대상으로 '${remedKo}' 조치를 준비했습니다.`;
        } else if (hasRealTarget) {
          sentence = `${agentShort}가 ${targetDisplay} 대상으로 '${actionKo}' 작업을 처리했습니다.`;
        } else if (ruleKo) {
          sentence = `${agentShort}가 '${ruleKo}' 규칙을 평가했습니다 (특정 리소스 미지정).`;
        } else {
          sentence = `${agentShort}가 '${actionKo}' 작업을 처리했습니다 (특정 리소스 미지정).`;
        }
        if (modeShort && modeShort !== "미측정") {
          sentence = `${sentence} 현재 모드는 ${modeShort}입니다.`;
        }
        return {
          headline,
          sentence,
          targetDisplay: hasRealTarget ? targetDisplay : "",
          ruleKo,
          remedKo,
          sevKo,
          actionKo,
          modeShort
        };
      },
      eventSummary(ev) {
        const h = this.humanize();
        const rawActor = String(ev?.actor || "").trim();
        const rawAction = String(ev?.action_kind || ev?.action || "").trim();
        const rawTarget = String(ev?.target || ev?.resource_type || "").trim();
        const rawMode = String(ev?.mode || ev?.status || "").trim();
        const actorKo = this.actor(rawActor);
        const actionKo = this.action(rawAction);
        const targetKo = rawTarget ? this.resourceType(rawTarget) : "운영 대상";
        const modeKo = rawMode ? this.mode(rawMode) : "";
        if (h && typeof h.eventSummary === "function") {
          const base = h.eventSummary({ actor: rawActor, action_kind: rawAction, target: rawTarget, mode: rawMode, id: ev?.id });
          return {
            title: rawTarget && targetKo !== "관측 대상" ? `${targetKo}: ${actionKo}` : actionKo,
            actorKo,
            actionKo,
            targetKo,
            modeKo,
            description: `${actorKo}에서 ${targetKo} 대상으로 '${actionKo}' 작업을 처리했습니다.${modeKo ? ` 현재 실행 모드는 ${modeKo}입니다.` : ""}`,
            techRows: base.techRows || []
          };
        }
        return {
          title: rawTarget && targetKo !== "관측 대상" ? `${targetKo}: ${actionKo}` : actionKo,
          actorKo,
          actionKo,
          targetKo,
          modeKo,
          description: `${actorKo}에서 ${targetKo} 대상으로 '${actionKo}' 작업을 처리했습니다.${modeKo ? ` 현재 실행 모드는 ${modeKo}입니다.` : ""}`,
          techRows: []
        };
      }
    };

