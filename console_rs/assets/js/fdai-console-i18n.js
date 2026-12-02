/* FDAI Console v4 — Unified Client-Side i18n Engine (ko <-> en)
 *
 * Design invariants:
 * - Zero `innerHTML` mutations (DOM `Text.nodeValue`, safe `setAttribute`, `document.title` only).
 * - Lossless round-trip (`ko -> en -> ko`) backed by `WeakMap` original-Korean snapshots.
 * - Zero overhead in default Korean (`ko`) mode: MutationObserver stays disconnected.
 * - Protects code blocks, raw URLs, scripts, styles, and user-typed input values from translation.
 * - Single source of truth synced with `window.fdaiV4Prefs` (`fdai-console-browser-prefs.lang`).
 */
(function () {
  "use strict";

  const BROWSER_PREFS_KEY = "fdai-console-browser-prefs";
  const KO_RE = /[\uAC00-\uD7A3]/;
  const TRANSLATABLE_ATTRS = [
    "placeholder",
    "title",
    "aria-label",
    "aria-description",
    "data-panel-title",
    "data-panel-summary",
    "data-ut-title",
    "data-ut-body",
    "data-ut-meta",
    "data-ut-val",
    "data-ut-tip",
    "data-ut-chart-title",
    "data-domain-label",
    "data-tip",
    "data-tip-text",
    "data-cal-tip",
  ];

  // Stage 1: Exact phrase dictionary covering 8 domains, 65 panels, shared shell,
  // topbar, rail, explorer, drawer, settings overlay, chat, advisor, and common controls.
  const EXACT_MAP = new Map([
    // Brand & page titles
    ["운영 콘솔", "Operations Console"],
    ["FDAI 운영 콘솔", "FDAI Operations Console"],
    ["FDAI 운영 콘솔 — 전체 현황", "FDAI Operations Console — Overview"],
    ["FDAI 운영 콘솔 — 운영", "FDAI Operations Console — Operations"],
    ["FDAI 운영 콘솔 — 에이전트", "FDAI Operations Console — Agents"],
    ["FDAI 운영 콘솔 — 거버넌스", "FDAI Operations Console — Governance"],
    ["FDAI 운영 콘솔 — 감사 · 이력", "FDAI Operations Console — Evidence & Audit"],
    ["FDAI 운영 콘솔 — 설정", "FDAI Operations Console — Settings"],
    ["FDAI 운영 콘솔 — 실험실", "FDAI Operations Console — Labs"],
    ["FDAI 운영 콘솔 — AI 채팅", "FDAI Operations Console — AI Chat"],
    ["FDAI 운영 콘솔 — 컴포넌트 카탈로그", "FDAI Operations Console — Component Catalog"],
    ["FDAI 운영 콘솔 · 전체 현황", "FDAI Operations Console · Overview"],
    ["FDAI 운영 콘솔 · 운영", "FDAI Operations Console · Operations"],
    ["FDAI 운영 콘솔 · 에이전트", "FDAI Operations Console · Agents"],
    ["FDAI 운영 콘솔 · 거버넌스", "FDAI Operations Console · Governance"],
    ["FDAI 운영 콘솔 · 감사 · 이력", "FDAI Operations Console · Evidence & Audit"],
    ["FDAI 운영 콘솔 · 설정", "FDAI Operations Console · Settings"],
    ["FDAI 운영 콘솔 · 실험실", "FDAI Operations Console · Labs"],
    ["FDAI 운영 콘솔 · AI 채팅", "FDAI Operations Console · AI Chat"],
    ["FDAI 운영 콘솔 · 컴포넌트 카탈로그", "FDAI Operations Console · Component Catalog"],

    // Accessibility, topbar, rail, explorer, command palette, chat trigger
    ["본문으로 바로가기", "Skip to main content"],
    ["오버레이 모달 (Ctrl+,)", "Overlay modal (Ctrl+,)"],
    ["지금 새로고침", "Refresh now"],
    ["방금 전", "Just now"],
    ["메뉴 검색", "Search menu"],
    ["전체 메뉴 빠른 검색 (Ctrl+K)", "Quick search all menus (Ctrl+K)"],
    ["전체 메뉴 탐색", "Browse all menus"],
    ["기본 탐색", "Primary navigation"],
    ["데이터 모드", "Data mode"],
    ["채팅", "Chat"],
    ["AI 채팅", "AI Chat"],
    ["AI 채팅 열기 (Ctrl+J)", "Open AI Chat (Ctrl+J)"],
    ["에이전트 채팅", "Agent Chat"],
    ["라이트 다크 테마 전환", "Toggle light/dark theme"],
    ["백그라운드 작업", "Background Jobs"],
    ["백그라운드 작업 진행 상태 열기", "Open background jobs progress"],
    ["Sample 모드", "Sample Mode"],
    ["Live 모드", "Live Mode"],
    ["Live 인증 필요", "Live auth required"],
    ["인증 필요", "Auth required"],
    ["실측 데이터 미측정", "Live data not measured"],
    ["권한 확인 전까지 예제 값이나 0으로 대체하지 않고 미측정 상태로 보호합니다.",
      "Protected as not measured without substituting sample values or zero until authorization is verified."],
    ["실시간 데이터 조회 다시 시도", "Retry live data fetch"],
    ["모의(Sample) 체험 전환", "Switch to Sample mode"],
    ["모의 데이터 체험 모드로 전환", "Switch to simulated sample data mode"],
    ["모의(Sample) 표시 전환 (2단계 확인)", "Switch to Sample view (2-step confirm)"],
    ["실측 DB와 격리된 예시 데이터 표시로 전환할지 확인 바를 엽니다. 운영 데이터는 변경되지 않습니다.",
      "Opens a confirmation bar to switch to isolated sample data. Production data is not modified."],
    ["수집기 연동 설정", "Collector integrations"],
    ["수집기 연동 설정 이동", "Open collector integration settings"],
    ["데이터 수집기 및 연동 상태를 점검할 설정 화면으로 이동합니다.",
      "Navigate to Settings to inspect data collectors and integration status."],
    ["세부 관측 이벤트 모양 및 색조 안내", "Observed event shapes and color legend"],
    ["컴퓨트", "Compute"],
    ["네트워크·스토리지", "Network & Storage"],
    ["권한·보안", "IAM & Security"],
    ["삭제 감지", "Deletion detected"],
    ["실시간 관제 핑", "Live telemetry ping"],
    ["진행 장애 · 관측", "Active incidents & observations"],
    ["기준선 · 보안 신호", "Baselines & security signals"],
    ["정책·보안 점검", "Policy & security check"],
    ["운영 제어 루프 관측 완료", "Control-loop observation completed"],
    ["4초 간격 자동 갱신 · 클릭 시 일시정지", "Auto-refreshes every 4s · Click to pause"],
    ["클릭하여 해당 필러 규칙 보기", "Click to view rules for this pillar"],
    ["미측정 항목 · 0 대체 금지", "Not measured · Never substitute 0"],
    // Shared shell / live / advisor / chat-engine additions
    ["MCP · A2A 에이전트 연동", "MCP · A2A Agent Integrations"],
    ["대화 이력", "Chat History"],
    ["AI 에이전트에게 질문 입력", "Ask the AI agent"],
    ["운영 상태, 인시던트, 온톨로지 리소스를 질문하세요... (/ 명령어)",
      "Ask about operations status, incidents, or ontology resources... (/ commands)"],
    ["구독", "Subscription"],
    ["혼합", "Mixed"],
    ["검토 대기", "Pending Review"],
    ["소유자", "Owner"],
    ["승인자", "Approver"],
    ["조회자", "Viewer"],
    ["확인 필요", "Needs Review"],
    ["배치 동시성", "Batch Concurrency"],
    ["권한 매트릭스", "Permission Matrix"],
    ["미배정", "Unassigned"],
    ["미구성", "Not configured"],
    ["직접 지정 이메일", "Custom email"],
    ["인프라", "Infrastructure"],
    ["저하", "Degraded"],
    ["운영 메모", "Operations Memory"],
    ["읽기 전용 보호 모드", "Read-only protection mode"],
    ["권한 요청 검증 통과 (읽기 전용 모드)", "Access request validated (read-only mode)"],
    ["올바른 이메일 주소 형식(예: oncall@company.com)을 입력하세요.",
      "Enter a valid email address (e.g., oncall@company.com)."],
    ["실시간", "Live"],
    ["토큰", "Tokens"],
    ["예산", "Budget"],
    ["취약점", "Vulnerabilities"],
    ["알림", "Alerts"],
    ["위험", "Risk"],
    ["근거", "Evidence"],
    ["실측", "Live"],
    ["실행 중이거나 최근 완료된 백그라운드 작업이 없습니다.", "No running or recently completed background jobs."],
    ["진행 중", "In progress"],
    ["운영 · 배포 관리에서 보기 →", "View in Operations · Provisioning →"],
    ["매시간 정각", "Every hour on the hour"],
    ["권한 부여", "Grant permission"],
    ["변경 불가 운영 이력", "Immutable operations history"],
    ["담당자 승인", "Human approval"],
    ["아직 수집되지 않은 항목", "Items not yet collected"],
    ["데이터 출처 구분", "Data source distinction"],
    ["관련 화면 바로가기", "Jump to related view"],
    ["감사 원장", "Audit Ledger"],
    ["원인 분석", "Root Cause Analysis"],
    ["워크플로", "Workflow"],
    ["승인 필요", "Approval required"],
    ["말줄임 전체 원문", "Full truncated text"],
    // Advisor inline
    ["네트워크 오류가 발생했습니다.", "A network error occurred."],
    ["비용 데이터 없음", "No cost data"],
    ["거버넌스 규칙 화면에서 보기", "View in Governance Rules"],
    ["현재 규칙이 필터링된 Well-Architected 규칙 목록으로 이동합니다.",
      "Navigate to the Well-Architected rules list filtered to this rule."],
    ["Bragi AI 채팅으로 분석 요청", "Analyze in Bragi AI Chat"],
    ["실제 리소스를 변경하지 않고 채팅창을 열어 비용·신뢰성 트레이드오프 분석을 요청합니다.",
      "Opens AI Chat to analyze cost and reliability trade-offs without modifying resources."],
    ["알림 규칙 생성 화면으로 이동", "Open alert rule creation"],
    ["이 규칙과 필러가 사전 입력된 경보 품질 알림 규칙 생성 화면으로 이동합니다.",
      "Navigate to Alert Quality with this rule and pillar prefilled."],
    ["읽기 전용 안전 경계", "Read-only safety boundary"],
    ["콘솔에서 버튼 클릭만으로 Azure 리소스가 즉시 변경되지 않습니다. 모든 변경은 사전 검증과 담당자 승인(승인 관리) 또는 코드 변경 요청(PR) 병합을 거칩니다.",
      "Clicking buttons in the console never mutates Azure resources directly. All changes go through dry-run verification and human approval (HIL Queue) or PR merge."],
    ["온톨로지 근거 불러오는 중...", "Loading ontology evidence..."],
    ["권장사항 조회 실패", "Failed to load recommendations"],
    ["Fail-Closed 차단됨 (7대 안전장치 미충족)", "Blocked fail-closed (7 safeguards not satisfied)"],
    ["사전 검증 완료 · 실제 리소스 미변경", "Dry-run complete · No live resources modified"],
    ["IaC Fix PR 초안 (읽기 전용 미리보기)", "IaC Fix PR draft (read-only preview)"],
    ["완료 표시 (수동 준수 기록)", "Mark completed (manual compliance record)"],
    ["14일 연기", "Postpone 14d"],
    ["재활성화", "Reactivate"],
    ["권장사항 유용함 기록", "Record recommendation as helpful"],
    ["Norns 학습 큐에 긍정 피드백을 기록합니다. 리소스는 변경되지 않습니다.",
      "Records positive feedback to the Norns learning queue without modifying resources."],
    ["오탐 · 개선 필요 기록", "Report false positive / needs tuning"],
    ["Norns 학습 큐에 규칙 튜닝 요청을 기록합니다. 리소스는 변경되지 않습니다.",
      "Records a rule tuning request in the Norns learning queue without modifying resources."],
    ["완료·준수", "Completed / Compliant"],
    ["연기됨", "Postponed"],
    ["예외 처리", "Dismissed / Exception"],
    ["연기/예외 사유 (최소 8자)", "Postpone / exception reason (min 8 chars)"],
    ["거버넌스 완료 상태 기록", "Record governance completion"],
    ["Azure 리소스를 변경하지 않고 선택한 항목을 FDAI 거버넌스 원장에서 완료로 기록합니다 (2단계 확인 필요).",
      "Records selected items as completed in the FDAI governance ledger without modifying Azure resources (2-step confirmation required)."],
    ["14일 연기 기록", "Record 14-day postponement"],
    ["Azure 리소스를 변경하지 않고 선택한 항목의 권장사항 알림을 14일간 연기합니다 (사유·2단계 확인 필요).",
      "Postpones recommendation alerts for selected items for 14 days without modifying Azure resources (reason & 2-step confirmation required)."],
    ["예외 처리 기록", "Record exception"],
    ["Azure 리소스를 변경하지 않고 선택한 항목을 감사 사유와 함께 예외로 분류합니다 (2단계 확인 필요).",
      "Marks selected items as exceptions with an audit reason without modifying Azure resources (2-step confirmation required)."],
    ["2단계 안전 확인", "Two-step safety confirmation"],
    ["(사유 없음)", "(No reason)"],
    ["리소스 전체 선택", "Select all resources"],
    ["사전 검증할 대상 리소스가 없습니다.", "No target resources available for dry-run."],
    ["사전 검증 요청을 완료하지 못했습니다. 상단 오류 안내를 확인해 주세요.",
      "Could not complete the dry-run request. Check the error notice above."],
    ["대표 리소스", "Representative resource"],
    ["단일 리소스", "Single resource"],
    ["거버넌스 상태를 기록할 리소스를 왼쪽 체크박스에서 1개 이상 선택해 주세요.",
      "Select at least one resource using the checkboxes on the left to record governance status."],
    ["연기 또는 예외 처리 시 최소 8자 이상의 거버넌스 사유를 입력하세요.",
      "Enter a governance reason of at least 8 characters when postponing or recording an exception."],
    ["기록 중…", "Recording…"],
    ["포스처 미측정", "Posture not measured"],
    ["Advisor 포스처 요약", "Advisor posture summary"],
    ["PostgreSQL 실제 자산 목록 미연결 (미측정 유지)", "Live PostgreSQL inventory disconnected (kept not measured)"],
    ["연결된 실측 수집기가 없어 미측정 상태로 표시합니다 (0 대체 금지).",
      "Displayed as not measured because no live collector is connected (never substitute 0)."],
    ["Service Health 상태가 미수집되어 0이나 정상으로 대체하지 않고 미측정으로 분리 표시합니다.",
      "Service Health is not collected; shown separately as not measured rather than substituting 0 or healthy."],
    ["Well-Architected 핵심 요약", "Well-Architected Summary"],
    ["Well-Architected 필터", "Well-Architected Filters"],
    ["규칙 · 은퇴 · 리소스 검색...", "Search rules, retirements, resources..."],
    ["권장사항 검색", "Search recommendations"],
    ["필러 필터", "Pillar filter"],
    ["정렬 기준", "Sort by"],
    ["Well-Architected 5대 필러 개선 권장 목록", "Well-Architected 5-Pillar Recommendations"],
    ["예: Q4 핵심 워크로드 WARA 평가", "e.g., Q4 Core Workload WARA Review"],
    ["워크북 프리셋", "Workbook preset"],
    ["전체 스코프", "All scopes"],
    ["임원 스코어카드: 종합 Advisor 점수 · 5대 필러 변화 · 추정 절감액 · 긴급 은퇴 Top 3",
      "Executive Scorecard: Overall Advisor score · 5-pillar delta · estimated savings · Top 3 urgent retirements"],
    ["엔지니어 실행 목록: High 영향도 Fix PR 링크 · 은퇴 D-Day · 7대 안전장치 상태",
      "Engineer Action List: High-impact Fix PR links · Retirement D-Day · 7 safeguards status"],
    ["FinOps · GreenOps 리포트: RI(P1Y/P3Y) · Savings Plan · 고아 디스크 · 탄소(kgCO2e)",
      "FinOps · GreenOps Report: RI (P1Y/P3Y) · Savings Plan · orphaned disks · carbon (kgCO2e)"],
    // Chat engine
    ["복사 불가", "Copy unavailable"],
    ["자료 정리 · 답변 설계", "Organizing data · Drafting answer"],
    ["내용 확인 · 실시간 답변 출력", "Verifying details · Streaming answer"],
    ["결정적 데이터 분석", "Deterministic data analysis"],
    ["감사 이력 요약", "Audit history summary"],
    ["참고 출처", "References"],
    ["내용 확인", "Verification"],
    ["자료 정리", "Organizing"],
    ["자료 수집", "Data collection"],
    ["자료 조회", "Data lookup"],
    ["응답 준비 중", "Preparing response"],
    ["원문 SQL (서버 실행문)", "Raw SQL (server-executed query)"],
    ["읽기 전용 · SQL 기준 표현", "Read-only · SQL reference view"],
    // Humanizer pantheon actors, actions, rules & Rego target
    ["운영 제어 (Odin)", "Control Loop (Odin)"],
    ["작업 실행 (Thor)", "Execution (Thor)"],
    ["정책·보안 점검 (Forseti)", "Policy & Security (Forseti)"],
    ["자산 수집 (Huginn)", "Inventory Collection (Huginn)"],
    ["상태 모니터링 (Heimdall)", "Health Monitoring (Heimdall)"],
    ["승인 관리 (Var)", "Approval Governance (Var)"],
    ["독립 효과 검증 (Vidar)", "Independent Verification (Vidar)"],
    ["알림·대화 안내 (Bragi)", "Notifications & Narration (Bragi)"],
    ["운영 이력 관리 (Saga)", "Audit Ledger (Saga)"],
    ["원인 분석 (Mimir)", "Root Cause Analysis (Mimir)"],
    ["학습·예측 분석 (Norns)", "Learning & Forecast (Norns)"],
    ["자산 관계 저장소 (Muninn)", "Ontology & Memory (Muninn)"],
    ["비용 거버넌스 (Njord)", "Cost Governance (Njord)"],
    ["용량·예측 관리 (Freyr)", "Capacity & Forecast (Freyr)"],
    ["카오스 복원력 검증 (Loki)", "Chaos Resilience (Loki)"],
    ["운영자 (Console)", "Operator (Console)"],
    ["T0 OPA 정책 규칙 평가", "T0 OPA policy rule evaluation"],
    ["과거 유사 사례 비교 평가", "T1 historical case similarity evaluation"],
    ["근거 부족으로 조치 보류", "Action abstained due to insufficient evidence"],
    ["정책 준수 확인 완료", "Policy compliance verified"],
    ["운영 제어 루프 평가", "Control loop evaluation"],
    ["정책·이상 항목 탐지", "Policy & anomaly finding detected"],
    ["인벤토리 동기화", "Inventory synchronization"],
    ["정기 관측 캠페인", "Scheduled observation campaign"],
    ["통합 위험 게이트 평가", "Unified risk gate evaluation"],
    ["원인 분석 가설 도출", "Root cause hypothesis generated"],
    ["전체 정책 규칙 (OPA Rego)", "All Policy Rules (OPA Rego)"],
    ["AKS 비공개 클러스터 구성 기준", "AKS private cluster baseline"],
    ["스토리지 프라이빗 엔드포인트 필수 기준", "Storage private endpoint baseline"],
    ["프라이빗 엔드포인트 필수 기준", "Private endpoint baseline"],
    ["정책 가드: 변경 차단", "Policy guard: mutations blocked"],
    ["정책 가드: 조회 전용", "Policy guard: read-only"],
    ["System Prompt (안전 경계 · 그라운딩 규칙)", "System Prompt (safety boundaries & grounding rules)"],
    ["Grounding Context (온톨로지 · 인시던트 실측 주입)", "Grounding Context (live ontology & incident injection)"],
    ["User Prompt (입력 질의)", "User Prompt (user query)"],
    ["User Prompt (아래 전문)", "User Prompt (full text below)"],
    ["알 수 없음", "Unknown"],
    ["실행 기록", "Execution trace"],
    ["자료 조회 준비 중", "Preparing data lookup"],
    ["완료 단계", "Completed steps"],
    ["기록된 소요 합계", "Total recorded duration"],
    ["참조 조회", "Reference queries"],
    ["추정 입력 토큰", "Est. input tokens"],
    ["응답 경로", "Response path"],
    ["참조 중인 내용", "Currently referencing"],
    ["참조한 내용", "Referenced evidence"],
    ["참조한 내용 (응답 미완료)", "Referenced evidence (response incomplete)"],
    ["조회 준비 중", "Preparing query"],
    ["이 답변에 기록된 참조 조회가 없습니다.", "No reference queries recorded for this answer."],
    ["연결 자산", "Linked assets"],
    ["자산 관계", "Asset relationships"],
    ["장애 현황", "Incident status"],
    ["실시간 관측", "Live observation"],
    ["추적", "Trace"],
    ["미기록", "Unrecorded"],
    ["판단 흐름", "Reasoning flow"],
    ["응답", "Response"],
    ["검증", "Verification"],
    ["실측 확인", "Live verified"],
    ["중단됨", "Stopped"],
    ["조회 전용 · 실행 없음", "Read-only · No execution"],
    ["변경 차단 · 실행 없음", "Mutations blocked · No execution"],
    ["실행 결과 미측정", "Execution outcome not measured"],
    ["답변 내용을 출처와 대조해 확인한 상태입니다. 실제 실행 성공을 뜻하지 않습니다.",
      "Answer claims checked against cited sources. Does not attest actual execution success."],
    ["단계 기록", "Step trace"],
    ["입력 · 참조 · 모델 호출 · 응답 · 시간 · 토큰 · 오류", "Input · Refs · Model call · Response · Duration · Tokens · Errors"],
    ["입력", "Input"],
    ["참조", "References"],
    ["모델 호출", "Model call"],
    ["시간", "Duration"],
    ["기록된 오류 없음", "No recorded errors"],
    ["실패 · 오류 내용 미기록", "Failed · No error details recorded"],
    ["출처 상세", "Source details"],
    ["자료 종류", "Source type"],
    ["참조 ID", "Reference ID"],
    ["자료 내용", "Source content"],
    ["이 인용에는 자료 본문이 기록되지 않았습니다. 원본 보기에서 확인하세요.",
      "No inline body was recorded for this citation. Open the original source to inspect."],
    ["답변 본문에 이 출처를 인용한 문장이 없습니다.", "No sentence in the answer body cites this source."],
    ["화면", "View"],
    ["정책", "Policy"],
    ["기타 조회", "Other lookup"],
    ["결과 행", "Result rows"],
    ["단계 상태", "Step status"],
    ["읽기 전용 조회문", "Read-only query"],
    ["원본 보기", "View original"],
    ["이어서 묻기", "Follow up"],
    ["변경 차단 · 조회 전용", "Mutations blocked · Read-only"],
    ["검사", "Checks"],
    ["검증 상태", "Verification status"],
    ["검증 주체", "Verifier"],
    ["사유 코드", "Reason code"],
    ["참고 자료", "Reference data"],
    ["실패한 주장", "Failed claims"],
    ["이 응답에는 검증 기록이 전달되지 않았습니다.", "No verification record was attached to this response."],
    ["실측 운영 원장 및 조회 전용 경계 기준으로 응답을 구성했습니다.",
      "Response assembled from the live operations ledger under a read-only boundary."],
    ["모델 호출 추적이 꺼져 있어 단계 요약만 표시합니다. 설정 > 표시에서 켜면 단계별 IQL/SQL · 공개 프롬프트 · 입력/출력을 볼 수 있습니다.",
      "Model call tracing is off, showing step summaries only. Enable it in Settings > Display to view per-step IQL/SQL, public prompts, and I/O."],
    ["기록 소요", "Recorded duration"],
    ["추정 토큰", "Est. tokens"],
    ["기록 순서 누적 소요 기준 상대 위치(시작 시각 미측정)",
      "Relative position by cumulative recorded duration (start timestamp not measured)"],
    ["멀티 에이전트 협력 검토", "Multi-agent collaborative review"],
    ["조회 전용 검토 초안", "Read-only review draft"],
    ["검토 초안", "Review draft"],
    ["승인 워크플로 연계", "Approval workflow link"],
    ["승인 검토 →", "Review approval →"],
    ["계통 →", "Lineage →"],
    ["답변이 도움이 되었음", "Helpful answer"],
    ["출처·정확도 보완 필요", "Needs better sources / accuracy"],
    ["긍정 피드백을 기록했습니다.", "Recorded positive feedback."],
    ["보완 요청 피드백을 기록했습니다.", "Recorded feedback for improvement."],
    ["피드백 선택을 해제했습니다.", "Cleared feedback selection."],
    ["요청 ID", "Request ID"],
    ["세션 ID", "Session ID"],
    ["데이터 출처", "Data source"],
    ["정책 경계", "Policy boundary"],
    ["응답 모델", "Response model"],
    ["일반 대화", "General chat"],
    ["운영 서비스 실측", "Live Operator Service"],
    ["온톨로지 · 자료 조회 중…", "Querying ontology & evidence…"],
    ["직접 변경 차단 · 조회 전용", "Direct mutations blocked · Read-only"],
    ["프롬프트 조립 · 답변 생성 중…", "Assembling prompt & generating answer…"],
    ["답변 스트리밍 중…", "Streaming answer…"],
    ["응답 생성이 사용자 요청으로 중단되었습니다.", "Response generation was stopped by user request."],
    ["응답 연결 오류 · 미측정", "Response connection error · Not measured"],
    ["실시간 응답 채널에 연결하지 못했습니다. 미측정 상태를 유지합니다.",
      "Could not connect to the live response channel. Keeping status as not measured."],
    ["Advisor 포스처", "Advisor posture"],
    ["개선 권장 · 은퇴", "Recommendations · Retirements"],
    ["클릭 시 일시정지/재개", "Click to pause/resume"],
    ["새 기록 감지", "New event detected"],
    ["운영 엔진", "Operations engine"],
    ["클릭하여 위치·배율 100%로 초기화", "Click to reset pan & zoom to 100%"],
    ["운영 설정 (8)", "Operations Settings (8)"],
    ["좌측 카테고리 메뉴에서 8개 운영 설정 화면을 바로 전환할 수 있습니다.",
      "Switch directly across all 8 operations settings screens from the left category menu."],
    ["조회·초안 검토 (즉시 리소스 변경 없음)", "Read-only / Draft review (no live resource changes)"],
    ["화면 보기·필터·복사·초안 검토 기능입니다. 클릭해도 실제 리소스를 즉시 변경하지 않습니다.",
      "View, filter, copy, or draft-review action. Clicking never mutates live resources."],
    ["전역 설정 오버레이 (Ctrl+,)", "Global Settings Overlay (Ctrl+,)"],
    ["어느 화면에서든 현재 페이지를 이탈하지 않고 5개 그룹·8개 설정 화면을 중앙 모달로 열 수 있습니다.",
      "Open all 5 groups and 8 settings panels in a modal without leaving your current page."],
    ["미측정 ≠ 0 원칙", "Not Measured ≠ 0 Principle"],
    ["실측 연결 상태를 표시하며 측정되지 않은 값을 0으로 대체하지 않습니다.",
      "Shows live connection state and never substitutes unmeasured values with 0."],
    ["읽기 전용 실측 원장 · 운영 리소스 무변경", "Read-only live ledger · No operational mutations"],
    ["전체 연결 범위 (실측 로딩 중)", "All connected scopes (loading live data)"],
    ["이 화면의 표시 상태만 변경합니다. 운영 리소스에는 영향을 주지 않습니다.",
      "Changes display state on this view only. Does not affect live resources."],
    ["현재 화면이나 항목을 채팅에 전달합니다. 질문 작성만 도우며 자동 제출하지 않습니다.",
      "Sends this view or item as context to Chat. Helps draft a question without auto-submitting."],
    ["개발 전용 격리 워크스페이스로 전환합니다. 미저장 설정이 있으면 먼저 확인합니다.",
      "Switch to the isolated dev workspace. Prompts first if there are unsaved settings."],
    ["개발 전용 실험실로 이동", "Open Dev Labs"],
    ["화면 탐색", "Navigate view"],
    ["AI 어시스턴트 질문 (조회 전용)", "Ask AI Assistant (read-only)"],
    ["현재 화면과 선택 스코프를 문맥으로 전달해 읽기 전용 AI 채팅을 엽니다. 리소스를 직접 변경하지 않습니다.",
      "Opens read-only AI Chat with this view and selected scope as context. Never modifies resources."],
    ["실시간 데이터 새로고침 (조회 전용)", "Refresh live data (read-only)"],
    ["현재 패널의 실측 운영 원장·API 데이터를 다시 조회합니다. 시스템 상태는 변경하지 않습니다.",
      "Refetches live operations ledger and API data for the current panel without mutating system state."],
    ["실시간 연결 재시도 (조회 전용)", "Retry live connection (read-only)"],
    ["실시간 운영 원장 조회를 즉시 다시 요청합니다.", "Immediately retries the live operations ledger query."],
    ["참여 에이전트", "Participating agents"],
    ["없음", "None"],
    ["준수 진행률", "Compliance progress"],
    ["원본 리소스 유형", "Source resource type"],
    ["원본 ObjectType", "Source ObjectType"],
    ["원본 교정 액션", "Source remediation action"],
    ["평가 속성", "Evaluated property"],
    ["온톨로지 ID", "Ontology ID"],
    ["컨테이너 ID", "Container ID"],
    ["리비전", "Revision"],
    ["원본 대상 ID", "Source target ID"],
    ["조치 유형 키", "ActionType key"],
    ["원본 미충족 사유", "Source unmet reason"],
    ["워크플로 파일", "Workflow file"],
    ["정의 ID", "Definition ID"],
    ["원본 소유자", "Source owner"],
    ["원본 단계 키", "Source step key"],
    ["문서 ID", "Document ID"],
    ["컬렉션 키", "Collection key"],
    ["연결 원본 키", "Linked source key"],
    ["콘텐츠 해시", "Content hash"],
    ["방금 전 확인", "checked just now"],
    ["✓ 연결됨", "✓ Connected"],
    ["! 제한 있음", "! Limited"],
    ["✓ 완료", "✓ Completed"],
    ["Sample 모드로 체험", "Try Sample mode"],
    ["초기 설정 확인 →", "Check onboarding →"],
    ["대화 품질 점검 상세", "Conversation Assurance Details"],
    ["실측 새로고침", "Refresh live"],
    ["실측 스코프", "Live scope"],
    ["조건 일치 항목 없음", "No matching items"],
    ["설정 기준 이탈", "Baseline drift"],
    ["T0 정책 평가", "T0 Policy Evaluation"],
    ["연결 핑 정상", "ping Healthy"],
    ["운영 제어 루프 관측 completed", "Control-loop observation completed"],
    ["수집 캠페인", "Collection campaign"],
    ["아키텍처 변경 안전 검토", "Architecture change safety review"],
    ["복구", "Recovery"],
    ["이력 회고", "Retrospective"],
    ["담당자 · 인수인계에서 관리", "Manage in Stewardship & Handover"],
    ["유입 리소스", "Inbound resources"],
    ["유출 리소스", "Outbound resources"],
    ["RBAC 역할 할당", "RBAC Role Assignment"],
    ["이상 탐지 알림 규칙", "Anomaly alert rule"],
    ["API 게이트웨이", "API Gateway"],
    ["전체 실측 스코프", "Full live scope"],
    ["필수 활성화 (Critical/High — 비활성화 불가)", "Mandatory active (Critical/High — cannot disable)"],
    ["필수 활성 잠금 (기한부 HIL 예외만 허용)", "Mandatory active lock (time-bound HIL exception only)"],
    ["심각도 Critical/High 규칙은 항상 활성 유지", "Critical/High severity rules always stay active"],
    ["기준선 평가 결과 대기 중", "Awaiting baseline evaluation"],
    ["다음 인벤토리 수집 주기에서 결정론 평가가 수행됩니다.",
      "Deterministic evaluation will run on the next inventory collection cycle."],
    ["필수 규칙 · 비활성화 불가", "Mandatory rule · Cannot disable"],
    ["확인 전에는 저장 요청을 보내지 않습니다. Live에서는 서버 승인·저장·독립 재조회 후 표시를 바꾸며, Sample에서는 표본만 변경합니다.",
      "No save request is sent before confirmation. Live updates only after server approval, persistence, and independent re-query; Sample updates sample state only."],
    ["1. 트리거 (Heimdall)", "1. Trigger (Heimdall)"],
    ["2. Forseti 위험 가드", "2. Forseti Risk Guard"],
    ["3. Var 승인 필수", "3. Var Approval Required"],
    ["4. Thor 실행 (Shadow 잠금)", "4. Thor Execute (Shadow locked)"],
    ["4. Thor 실행 (Shadow lock)", "4. Thor Execute (Shadow locked)"],
    ["4. Thor 실행", "4. Thor Execute"],
    ["5. Vidar·Saga 독립 검증", "5. Vidar & Saga Independent Verification"],
    ["운영자 검토 판정 없음", "No operator review verdict"],
    ["가용 영역 중복 활성화 조치", "Enable Availability Zone redundancy action"],
    ["연결 리소스", "Connected resource"],
    ["연결 부착", "Attached to"],
    ["포함 관계", "Contains"],
    ["원본 온톨로지 ID", "Source Ontology ID"],
    ["구독/스코프", "Subscription / Scope"],
    ["실행 권한 부여 없음", "no execution authority granted"],
    ["Semantic validation only (실행 권한 부여 없음)", "Semantic validation only (no execution authority granted)"],
    ["이상 탐지 알림 규칙 ·…", "Anomaly Alert Rule ·…"],
    ["▲ 6. 운영 이력 봉인", "▲ 6. Audit Ledger Sealing"],
    ["운영 이력 봉인", "Audit Ledger Sealing"],
    ["1단계 감지·관측 사건 감지 및 상태 관측 (Heimdall · Odin)", "Stage 1 Detect & Observe · Event detection & state observation (Heimdall · Odin)"],
    ["2단계 정책·위험 평가 규칙 기반 정책 및 위험도 판정 (Forseti · Mimir)", "Stage 2 Policy & Risk · Rule-based policy & risk verdict (Forseti · Mimir)"],
    ["3단계 담당자 승인 경계 명시적 승인 확인 (Var · 미응답 시 실행 없음)", "Stage 3 Human Approval · Explicit approval check (Var · No Approval, No Execution)"],
    ["모든 상태 변경은 담당자의 명시적 승인이나 사전 위임 없이는 실행되지 않으며, 미응답 항목은 자동 승인되지 않습니다.", "No state change runs without explicit operator approval or prior delegation; unanswered requests are never auto-approved."],
    ["사유를 1자 이상 입력해야 기록할 수 있습니다 (미입력 시 자동 거부).", "Enter at least 1 character for the reason to record (empty input is rejected)."],
    ["운영자의 명시적 승인 없이는 절대 실행되지 않습니다(미응답 시 자동 거부).", "Never executes without explicit operator approval (unanswered requests are rejected)."],
    ["4~5단계 실행·독립 검증 안전 실행 및 독립 효과 검증 (Thor · Vidar)", "Stages 4–5 Execute & Verify · Safe execution & independent effect check (Thor · Vidar)"],
    ["6단계 운영 이력 봉인 변경 불가 운영 이력 기록 (Saga)", "Stage 6 Audit Seal · Immutable audit ledger sealing (Saga)"],
    ["샘플", "Sample"],
    ["Sample 표본 모드", "Sample mode"],
    ["Sample 시연 데이터", "Sample demo data"],
    ["자동·관측 처리", "Auto & Observe"],
    ["제어 루프 평가", "Control-loop evaluation"],
    ["AI 모델 토큰 소비", "AI model token usage"],
    ["클릭하여 6축 인스펙터 보기", "Click to open 6-axis inspector"],
    ["클릭하여 판단 근거 흐름 연동", "Click to sync evidence flow"],
    ["클릭 또는 Enter로 하단 근거 고정", "Click or press Enter to pin bottom evidence"],
    ["네트워크 인터페이스", "Network Interface"],
    ["가상 머신", "Virtual Machine"],
    ["관리 디스크", "Managed Disk"],
    ["역할 할당", "Role Assignment"],
    ["미국 서부 3", "West US 3"],
    ["비용 내보내기 수집기", "Cost export collector"],
    ["◈ 온톨로지", "◈ Ontology"],
    ["✓ 스크린샷", "✓ Screenshot"],
    ["✓ 텍스트", "✓ Text"],
    ["✓ 화면 구조", "✓ DOM structure"],
    ["근거 완료", "Evidence verified"],
    ["매칭 통과", "Match passed"],
    // Shell explorer & navigation labels
    ["세부 메뉴", "More menus"],
    ["자주 쓰는 메뉴", "Quick Access"],
    ["공용 컴포넌트 카탈로그", "Shared Component Catalog"],
    ["전체 메뉴 보기 전환", "Toggle all menus"],
    ["메뉴 닫기", "Close menu"],
    ["개발 전용 실험실", "Developer Labs"],
    ["시스템 설정", "System Settings"],
    ["현재", "Current"],
    ["할당 사유 (최소 10자 필수 ·", "Assignment reason (min 10 chars ·"],
    ["직접 유출 관계가 관측되지 않음", "No direct outbound relationships observed"],
    ["단계 추가 및 워크플로 순서", "Add Steps & Workflow Order"],
    ["+ Forseti 가드", "+ Forseti Guard"],
    ["+ Var 승인", "+ Var Approval"],
    ["+ Vidar 검증", "+ Vidar Verify"],
    ["알림 평가 기준 변경", "Alert Evaluation Threshold Change"],
    ["없음 (읽기 전용 조회만 표시)", "None (Read-only view)"],
    ["실제 운영 데이터 (읽기 전용 · 전체 연결 범위)", "Live operational data (Read-only · Full connected scope)"],
    ["(미연동)", "(Not connected)"],
    ["완전 (결손 0건)", "Complete (0 missing)"],
    ["전체 기록 · 누락 링크 0건", "Full ledger · 0 missing links"],
    ["관측 엔트리", "Observed entries"],
    ["관찰 윈도우", "Observation window"],
    ["사용자 문서", "User documents"],
    ["OCR 검토 중", "OCR reviewing"],
    ["탐지 운영 규칙", "Detection operating rules"],
    ["선택 유형 상세", "Selected type details"],
    ["선택 중심 운영 개념 · 클릭하여 직접 관계 탐색", "Selected center concept · Click to explore direct relationships"],
    ["변경 작업", "Change operations"],
    ["개념·상세 계통 로딩 중…", "Loading concept & detail lineage…"],
    ["실측 관측", "Live observed"],
    ["에지 · 로드밸런서 계층", "Edge & Load Balancer tier"],
    ["예측 기반 자동 확장", "Forecast-driven autoscaling"],
    ["정기 오류 분류 점검", "Scheduled error triage check"],
    ["정기 GPU Python 분석 작업", "Scheduled GPU Python analytics job"],
    ["보안 핵심 지표 후속 점검", "Security KPI follow-up check"],
    ["인벤토리 정합성 대사", "Inventory reconciliation"],
    ["운영 정책 규칙", "Operating policy rule"],
    ["DB 연결 풀 확장", "Scale DB connection pool"],
    ["Thor 격리 실행", "Thor isolated execution"],
    ["이상 탐지", "Anomaly detection"],
    ["상관 분석", "Correlation analysis"],
    ["정책 판정", "Policy verdict"],
    ["모의 검증", "Dry-run simulation"],
    ["승인 요청", "Approval request"],
    ["필터 조건에 일치하는 라우팅 이력이 없습니다.", "No routing records match the current filter."],
    ["조건에 일치하는 승격 심사 대상이 없습니다", "No promotion candidates match the current filter"],
    ["상태 필터나 검색어를 초기화하면 전체 관찰 대상 목록을 다시 볼 수 있습니다.",
      "Reset the status filter or search query to view all observed candidates."],
    ["노드를 클릭하거나 담당 영역 이름으로 검색해 담당 에이전트를 찾으세요.",
      "Click a node or search by responsibility area to locate the owning agent."],
    ["고정된 역할 정의를 지키며 중앙 이벤트 통로로만 협력합니다.",
      "Adheres to fixed role contracts and collaborates strictly over the central event bus."],
    ["승인자·실행자 분리 100% 준수", "100% approver/executor separation"],
    ["Live 실측 연동 · 실시간 운영 기록", "Live measured · Real-time operations ledger"],
    ["원장 · 기술 근거 스냅샷 (읽기 전용)", "Ledger & Technical Evidence Snapshot (Read-only)"],
    ["방향키 탐색 지원", "Arrow-key navigation supported"],
    ["근거 및 경계", "Evidence & boundaries"],
    ["운영 제어 평면 자가 진단", "Control plane self-diagnostics"],
    ["알림 발송 시간 창 변경", "Update alert delivery window"],
    ["영향 반경 범위", "Blast radius scope"],
    ["운영 대화 세션", "Operations chat session"],
    ["운영 워크로드", "Operations workload"],
    ["소유권 · 책임…", "Ownership & stewardship…"],
    ["모의 검증(Shadow) 4대 증거 요건을 모두 충족한 실측 ActionType 수입니다.",
      "Live ActionTypes satisfying all 4 Shadow-mode evidence requirements."],
    ["1. 관련 화면 열기", "1. Open related view"],
    ["2. 자동화 적용 심사 게이트 보기", "2. View automation promotion gates"],
    ["1. 비용 수집기 연동 설정", "1. Configure cost collector integration"],
    ["2. 승인 대기열에서 절감 초안 검토", "2. Review savings draft in Approval Queue"],
    ["1. 운영 규칙 카탈로그 열기", "1. Open operating rules catalog"],
    ["3. 감사 기록에서 호출 이력 확인", "3. Inspect call history in Audit Ledger"],
    ["2. 진단 로그 · Collector 연동 상태 점검", "2. Check diagnostic logs & collector integration"],
    ["1회 비활성 실행", "1 disabled run"],
    ["1회 실행 (관측 0건)", "1 run (0 observed)"],
    ["PostgreSQL 카탈로그 live", "PostgreSQL catalog live"],
    ["Open 클릭하여 우측 상세", "Click to open details on right"],
    ["클릭하여 우측 상세", "Click to open details on right"],
    ["운영 상태", "Operational state"],
    ["프로비저닝 상태", "Provisioning state"],
    ["방금 감지", "Just detected"],
    ["예산 한도", "Budget cap"],
    ["운영 의사결정", "Operating decision"],
    ["리소스 속성", "Resource property"],
    ["3초 요약", "Quick summary"],
    ["상세 필터 ▾", "More filters ▾"],
    ["전체 보기", "Show all"],
    ["확인 필요만", "Needs review only"],
    ["필수 보호 규칙", "Required safeguards"],
    ["보안 핵심", "Security essentials"],
    ["선택 제어 가능", "Toggleable rules"],
    ["규칙 점검", "Rule checks"],
    ["자산 수집", "Inventory sync"],
    ["핵심 알림 규칙", "Core alert rules"],
    ["분석기 세부 신호", "Analyzer detail signals"],
    ["시간순 실행 기록", "Chronological run log"],
    ["자동 규칙 처리 (T0 · AI 미사용)", "Automated rules (T0 · No AI)"],
    ["중지 조건·검증된 롤백·영향 반경·드라이런·잠금·멱등키·2단계 감사",
      "stop condition · tested rollback · blast radius · dry-run · lock · idempotency key · two-phase audit"],
    ["Azure Service Health 실시간 수집기 미연결: 미수집 상태에서는 장애 이벤트를 합성 표시하지 않습니다.",
      "Azure Service Health live collector disconnected: outage events are never synthesized when not collected."],
    ["각 필러 점수 = (영향도 가중 준수 리소스 합 ÷ 영향도 가중 평가 대상 리소스 합) × 100. 미측정 필러는 0%로 위조하지 않고 종합 평균에서 제외합니다.",
      "Pillar score = (impact-weighted compliant resources ÷ impact-weighted evaluated resources) × 100. Unmeasured pillars are excluded from the overall average rather than fabricated as 0%."],
    ["내장 템플릿", "Built-in template"],
    ["온톨로지 특화", "Ontology-specific"],
    ["에이전트 특화", "Agent-specific"],
    ["Reliability & Availability Zones 워크북", "Reliability & Availability Zones Workbook"],
    ["워크로드·리소스 유형별 가용성 영역 적용률, SPOF, WARA 393 준수 현황을 추적합니다.",
      "Tracks Availability Zone coverage, SPOFs, and WARA 393 compliance by workload and resource type."],
    ["Service & API Retirement 워크북", "Service & API Retirement Workbook"],
    ["은퇴 예정 서비스/API(Key Vault API, Logs Ingestion DCR, Basic SKU)의 D-day와 영향 리소스를 집계합니다.",
      "Aggregates D-day countdowns and impacted resources for retiring services and APIs (Key Vault API, Logs Ingestion DCR, Basic SKU)."],
    ["Cost Optimization & GreenOps 탄소 워크북", "Cost Optimization & GreenOps Carbon Workbook"],
    ["연간 절감액(Contractual/Retail), RI/Savings Plan, 고아 리소스, 탄소 감축량(kgCO2e)을 통합 분석합니다.",
      "Analyzes annual savings (Contractual/Retail), RI/Savings Plans, orphaned resources, and carbon reduction (kgCO2e)."],
    ["Cross-Pillar Trade-off & Odin 중재 워크북", "Cross-Pillar Trade-off & Odin Arbitration Workbook"],
    ["비용 영향이 없는(No Cost Impact) 고효율 신뢰성·보안·성능 개선 항목을 최우선 선별합니다.",
      "Prioritizes high-impact reliability, security, and performance improvements with no cost impact."],
    ["Security & Zero-Trust 하드닝 워크북", "Security & Zero-Trust Hardening Workbook"],
    ["Key Vault Purge Protection, Storage TLS/Public Access, VM 암호화/MI, NSG 갭을 추적합니다.",
      "Tracks Key Vault Purge Protection, Storage TLS/Public Access, VM encryption/Managed Identity, and NSG gaps."],
    ["에이전트 자동화 · Fix PR 준비도 워크북", "Agent Automation & Fix PR Readiness Workbook"],
    ["A0/A1 저위험 또는 IaC Fix PR 자동 생성이 가능한 권장사항을 선별해 즉시 실행 후보를 집계합니다.",
      "Selects low-risk A0/A1 or auto-generated IaC Fix PR recommendations as immediate execution candidates."],
    ["FDAI Console은 읽기 전용 경계를 유지합니다. 실제 Azure 리소스 변경은 7대 안전장치 충족 + Var 승인/Fix PR 병합 후 Thor 실행기에서만 수행됩니다.",
      "FDAI Console enforces a read-only boundary. Live Azure resource changes run only via the Thor executor after all 7 safeguards and Var approval or Fix PR merge."],
    ["VM 확장 집합", "VM Scale Set"],
    ["NAT 게이트웨이", "NAT Gateway"],
    ["Container Apps 환경", "Container Apps Environment"],
    ["Kubernetes 서비스", "Kubernetes Service"],
    ["가상 네트워크 서브넷", "Virtual Network Subnet"],
    ["App Service 플랜", "App Service Plan"],
    ["네트워크 리소스", "Network Resource"],
    ["구독 · 상시 컴퓨트", "Subscription · Always-on Compute"],
    ["구독 · 컴퓨트 풀", "Subscription · Compute Pool"],
    ["공용 IP 주소", "Public IP Address"],
    ["LLM 모델 배포", "LLM Model Deployment"],
    ["컨테이너 레지스트리", "Container Registry"],
    ["핵심 Azure 리소스", "Core Azure Resources"],
    ["AKS 노드풀", "AKS Node Pool"],
    ["[은퇴] Basic SKU Public IP · Load Balancer → Standard SKU 업그레이드",
      "[Retirement] Upgrade Basic SKU Public IP & Load Balancer to Standard SKU"],
    ["Storage Account 공용 Blob 차단 · HTTPS 전용 · 최소 TLS 1.2 강제",
      "Disable public Blob access, require HTTPS only, and enforce TLS 1.2+ on Storage Accounts"],
    ["서브넷 Network Security Group(NSG) 연결 및 최소 허용 규칙 적용",
      "Associate a Network Security Group (NSG) with subnets and apply least-privilege rules"],
    ["가용성 영역(AZ)은 독립된 전력·냉각·네트워크를 갖춘 데이터센터 단위로 단일 데이터센터 장애로부터 VM 워크로드를 격리합니다.",
      "Availability Zones (AZs) isolate VM workloads from single-datacenter failures with independent power, cooling, and networking."],
    ["VMSS가 단일 존에 편중되거나 애플리케이션 헬스 프로브가 누락되면 자동 복구 및 무중단 롤링 업그레이드가 실패합니다.",
      "Single-zone VMSS deployments or missing application health probes break automatic recovery and zero-downtime rolling upgrades."],
    ["단일 영역 NAT Gateway는 해당 영역 장애 시 서브넷 전체 아웃바운드 연결이 끊어지는 단일 장애점(SPOF)이 됩니다.",
      "A single-zone NAT Gateway creates a single point of failure (SPOF) that drops all subnet outbound traffic during a zone outage."],
    ["LRS(로컬 중복) 스토리지는 단일 데이터센터 장애 시 접근 불가 위험이 존재합니다. ZRS 또는 GZRS 전환으로 3개 가용성 영역에 동기 복제하세요.",
      "LRS storage risks unavailability during a single-datacenter outage. Switch to ZRS or GZRS for synchronous replication across 3 Availability Zones."],
    ["Soft Delete가 비활성화된 스토리지 계정은 애플리케이션 오류나 악의적 삭제로 인한 영구 데이터 손실 위험에 노출됩니다.",
      "Storage accounts without Soft Delete risk permanent data loss from application errors or malicious deletion."],
    ["zoneRedundant=false인 Container Apps 환경은 단일 존 장애 시 컨트롤 플레인과 컨테이너 앱 전체가 중단됩니다.",
      "Container Apps environments with zoneRedundant=false lose both the control plane and all apps during a single-zone failure."],
    ["AKS 클러스터가 Free 티어이거나 노드풀이 다중 가용성 영역에 분산되지 않으면 API 서버/노드 가용성 SLA를 보장할 수 없습니다.",
      "Free-tier AKS clusters or node pools not spread across multiple Availability Zones cannot guarantee API server or node availability SLAs."],
    ["LRS 비-존 디스크는 데이터센터 장애에 취약하며, 연결된 VM과 존이 불일치할 경우 장애 복구 및 지연 성능이 저하됩니다.",
      "Non-zonal LRS disks are vulnerable to datacenter failures, and zone mismatches with attached VMs degrade failover and latency."],
    ["기본 아웃바운드 액세스는 Azure에서 단계적으로 폐지 예정이며, 다수 워크로드 공유 시 SNAT 포트 고갈로 외부 API 호출 실패가 발생합니다.",
      "Default outbound access is being retired in Azure, and sharing it across workloads risks SNAT port exhaustion and outbound API failures."],
    ["단일 영역 또는 존 중복이 비활성화된 App Service Plan은 데이터센터 장애 시 웹/함수 앱 전체가 중단됩니다.",
      "Single-zone or non-zone-redundant App Service Plans experience full web/function app outages during a datacenter failure."],
    ["2026-02-01 이전 Key Vault 데이터/관리 플레인 API 버전이 은퇴 예정입니다. SDK 및 IaC 템플릿의 apiVersion을 최신 안정 버전으로 업그레이드해야 합니다.",
      "Key Vault data/management plane API versions prior to 2026-02-01 are retiring. Upgrade SDKs and IaC apiVersion fields to the latest stable release."],
    ["레거시 HTTP Data Collector API가 지원 종료됩니다. Data Collection Rule(DCR) 기반 Logs Ingestion API로 전환하지 않으면 커스텀 로그 수집이 중단됩니다.",
      "The legacy HTTP Data Collector API is retiring. Migrate to the DCR-based Logs Ingestion API to prevent custom log ingestion interruptions."],
    ["Basic SKU 네트워크 리소스는 가용성 영역과 기본 보안 폐쇄(Secure-by-default)를 지원하지 않으며 공식 은퇴 대상입니다.",
      "Basic SKU network resources lack Availability Zones and secure-by-default protection and are scheduled for official retirement."],
    ["설정된 CPU P95 임계치 미만 또는 장기간 유휴/비운영 VM에 자동 종료 스케줄과 적정 SKU를 적용해 컴퓨트 비용과 탄소 배출을 즉시 절감합니다.",
      "Apply auto-shutdown schedules and right-sized SKUs to underutilized or idle VMs below CPU P95 thresholds to cut compute cost and emissions."],
    ["지속 가동 중인 VM 및 AKS 노드풀 컴퓨트 사용량에 1년(P1Y) 또는 3년(P3Y) 예약 인스턴스를 적용하면 종량제 대비 32%~58% 절감할 수 있습니다.",
      "Applying 1-year (P1Y) or 3-year (P3Y) Reserved Instances to steady-state VMs and AKS node pools saves 32%–58% versus pay-as-you-go."],
    ["VM, Container Apps, AKS 노드풀, Functions 등 다양한 컴퓨트 패밀리에 걸쳐 시간당 약정 할인을 자동 적용해 리전·SKU 변경 유연성을 확보합니다.",
      "Automatically applies hourly commitment discounts across VMs, Container Apps, AKS node pools, and Functions while preserving region and SKU flexibility."],
    ["어느 VM에도 연결되지 않은 고아 Managed Disk는 매월 스토리지 고정 비용을 유발합니다. 스냅샷 백업 후 안전 정리 대상으로 분류합니다.",
      "Orphaned Managed Disks unattached to any VM incur ongoing monthly storage charges. Classify them for safe cleanup after snapshot backup."],
    ["NIC, Load Balancer, NAT Gateway 어디에도 바인딩되지 않은 유휴 Public IP가 지속 과금되고 있습니다.",
      "Idle Public IP addresses not bound to any NIC, Load Balancer, or NAT Gateway continue incurring charges."],
    ["고용량 LLM 모델 배포(GlobalStandard/PTU)의 TPM 할당량 대비 실제 사용률을 점검하고 저복잡도 작업의 경량 모델 라우팅 전환을 권장합니다.",
      "Review actual utilization against TPM quota on high-capacity LLM deployments (GlobalStandard/PTU) and route low-complexity workloads to lighter models."],
    ["Purge Protection 미설정 또는 공용 네트워크 허용 상태의 Key Vault는 영구 삭제 공격 및 외부 노출 위험이 높습니다.",
      "Key Vaults without Purge Protection or with public network access enabled face elevated risks of permanent deletion and external exposure."],
    ["공용 네트워크 접근 또는 익명 Blob 읽기, 구버전 TLS 허용 시 데이터 유출 및 중간자 공격 위험이 증가합니다.",
      "Allowing public network access, anonymous Blob reads, or legacy TLS increases the risk of data exfiltration and MITM attacks."],
    ["호스트 수준 암호화가 비활성화되거나 Managed Identity가 없는 VM은 임시 디스크/캐시 노출 및 정적 자격 증명 유출 위험이 존재합니다.",
      "VMs without encryption at host or Managed Identity risk temp disk/cache exposure and static credential leakage."],
    ["ACR 공유 관리자 계정이 활성화되거나 공용 접근이 열려 있으면 컨테이너 이미지 공급망 변조 위험이 높아집니다.",
      "Enabled ACR admin accounts or open public access increase container image supply-chain tampering risks."],
    ["NSG가 연결되지 않은 서브넷은 내부 횡적 이동(Lateral Movement) 및 비인가 포트 접근에 대한 L3/L4 방어선이 부재합니다.",
      "Subnets without an NSG lack L3/L4 protection against lateral movement and unauthorized port access."],
    ["환경(env)과 워크로드(workload) 태그가 누락된 리소스는 비용 배부(Showback), 담당자(Steward) 자동 라우팅, 환경별 안전 정책 적용이 불가능합니다.",
      "Resources missing env and workload tags cannot support cost showback, automatic steward routing, or environment-specific safety policies."],
    ["appInsightsConfiguration이 비어 있는 Container Apps 환경은 분산 추적(Distributed Tracing) 및 의존성 지연 분석이 불가능합니다.",
      "Container Apps environments without appInsightsConfiguration cannot perform distributed tracing or dependency latency analysis."],
    ["이상 탐지 알림 규칙이나 Action Group이 부족하면 리전 장애·할당 실패·성능 저하를 운영자가 사후에 인지하게 됩니다.",
      "Insufficient anomaly alert rules or Action Groups leave operators discovering regional outages, allocation failures, and degradations only after impact."],
    ["30일 단기 보존 또는 로컬 키 인증이 허용된 작업 영역은 장기 포스트모템 감사 추적과 보안 기준을 충족하지 못합니다.",
      "Workspaces with 30-day retention or local key auth fail long-term postmortem audit retention and security baselines."],
    ["Accelerated Networking(SR-IOV)이 비활성화된 NIC는 호스트 가상 스위치를 경유해 패킷 지연, 지터, CPU 오버헤드가 증가합니다.",
      "NICs without Accelerated Networking (SR-IOV) traverse the host virtual switch, increasing packet latency, jitter, and CPU overhead."],
    ["Basic SKU 레지스트리는 동시 이미지 Pull 제한이 낮아 AKS 스케일아웃·CI 병렬 빌드 시 스로틀링과 배포 지연을 유발합니다.",
      "Basic SKU registries have low concurrent image pull limits, causing throttling and deployment delays during AKS scale-out and concurrent CI builds."],
    ["고정 크기 노드풀은 트래픽 급증 시 파드 Pending 지연을 유발하고, 저부하 시에는 유휴 노드를 방치합니다.",
      "Fixed-size node pools cause Pod Pending delays under traffic spikes and leave idle nodes running during low load."],
    ["헬스 프로브가 비어 있는 Load Balancer는 응답 지연·장애 백엔드로 트래픽을 계속 전달해 테일 레이턴시(P99)를 악화시킵니다.",
      "Load Balancers without health probes keep routing traffic to slow or unhealthy backends, degrading P99 tail latency."],
    ["현재 시뮬레이션 표본 데이터를 표시 중입니다. 운영 근거 링크는 Live 원장을 기준으로 열리며 샘플 값을 입증하지 않습니다.",
      "Displaying simulated sample data. Operational evidence links open against the Live ledger and do not attest sample values."],
    ["이 화면 질문하기", "Ask about this view"],
    ["이 항목 채팅으로 질문", "Ask in chat"],
    ["상세 드로어 닫기", "Close detail drawer"],
    ["상세 패널 닫기", "Close detail panel"],
    ["설정 화면으로 이동", "Go to settings"],
    ["설정 화면으로 이동 (Ctrl+,)", "Go to settings (Ctrl+,)"],
    ["다음 행동", "Next actions"],
    ["현재 항목 링크 복사", "Copy link to this item"],
    ["고유 링크 복사", "Copy deep link"],
    ["링크 복사", "Copy link"],
    ["복사", "Copy"],
    ["복사됨 ✓", "Copied ✓"],
    ["복사 실패", "Copy failed"],
    ["닫기", "Close"],
    ["취소", "Cancel"],
    ["확인", "Confirm"],
    ["적용", "Apply"],
    ["저장", "Save"],
    ["삭제", "Delete"],
    ["삭제 확인", "Confirm delete"],
    ["초기화", "Reset"],
    ["필터 초기화", "Reset filters"],
    ["필터 해제 ×", "Clear filters ×"],
    ["검색어 지우기", "Clear search"],
    ["검색 지우기", "Clear search"],
    ["새로고침", "Refresh"],
    ["다시 시도", "Retry"],
    ["더보기", "Show more"],
    ["접기", "Collapse"],
    ["펼쳐서 확인", "Expand to inspect"],
    ["상세", "Details"],
    ["상세 보기", "View details"],
    ["열기 →", "Open →"],
    ["이전", "Previous"],
    ["다음", "Next"],
    ["전체", "All"],
    ["현재", "Current"],
    ["CSV 내보내기", "Export CSV"],
    ["내보내기 ▾", "Export ▾"],
    ["해시 복사", "Copy hash"],
    ["지문 복사", "Copy digest"],
    ["+ 새 대화", "+ New chat"],
    ["연결 상태 다시 확인", "Recheck connection"],
    ["지식 관리로 이동", "Go to Knowledge"],
    ["스트림 일시정지", "Pause stream"],
    ["스트림 재개", "Resume stream"],
    ["고정", "Pin"],
    ["고정 해제", "Unpin"],
    ["핀 고정", "Pin"],
    ["핀 해제", "Unpin"],
    ["전체 화면", "Expand"],

    // 8 Domains & 65 Panel titles
    ["전체 현황", "Overview"],
    ["대시보드", "Dashboard"],
    ["리소스 현황", "Resource Inventory"],
    ["운영 성과", "Operating Outcomes"],
    ["안전 통제 현황", "Control Assurance"],
    ["영역별 성과", "Vertical Outcomes"],
    ["비용 거버넌스", "Cost Governance"],
    ["AI 모델 비용", "AI Model Cost"],

    ["운영", "Operations"],
    ["실시간 모니터링", "Live Monitoring"],
    ["GPU 현황", "GPU Fleet"],
    ["장애 대응", "Incident Response"],
    ["코드 보안", "Code Security"],
    ["취약점 · 위험 예측", "Vulnerabilities & Risk Forecast"],
    ["설정 기준 관리", "Configuration Baselines"],
    ["승인 요청", "Approval Queue"],
    ["알림 품질", "Alert Quality"],
    ["탐지 커버리지", "Detection Readiness"],
    ["알림 전송 이력", "Notification Delivery"],
    ["자동화 실행", "Workflow Apps"],
    ["자동화 템플릿", "Automation Blueprints"],
    ["실행 중인 작업", "Active Processes"],
    ["정기 작업 이력", "Scheduler Runs"],
    ["예약된 후속 점검", "Scheduled Continuations"],
    ["배포 관리", "Provisioning"],
    ["변경 요청 관리", "Change Requests"],
    ["변경 캘린더 · 프리즈", "Change Calendar & Freeze"],
    ["초기 설정", "Onboarding"],

    ["에이전트", "Agents"],
    ["에이전트 현황", "Agent Status"],
    ["역할 · 담당 영역", "Roles & Pantheon"],
    ["담당자 · 인수인계", "Stewards & Handover"],
    ["에이전트 작업 이력", "Agent Activity"],
    ["에이전트 도구(스킬)", "Agent Skills"],
    ["지원 기능 목록", "Capabilities"],

    ["거버넌스", "Governance"],
    ["운영 규칙", "Operating Rules"],
    ["신뢰 라우팅", "Trust Routing"],
    ["신뢰 라우팅 →", "Trust Routing →"],
    ["자동 · AI 처리 비율", "Trust Routing"],
    ["온톨로지", "Ontology"],
    ["관리 대상 범위", "Managed Scope"],
    ["시스템 구성도", "Architecture"],
    ["변경 영향 분석", "Blast Radius"],
    ["자동화 적용 심사", "Promotion Gates"],
    ["변경 정책 · 표준 카탈로그", "Change Policies & Standard Catalog"],
    ["자동화 편집기", "Workflow Builder"],
    ["지식 관리", "Knowledge"],
    ["GitHub 연동", "GitHub Integration"],
    ["GitLab 연동", "GitLab Integration"],
    ["Azure DevOps 연동", "Azure DevOps Integration"],
    ["운영 문서", "Operational Documents"],

    ["감사 · 이력", "Evidence & Audit"],
    ["감사 로그", "Audit Log"],
    ["실행 추적", "Execution Trace"],
    ["원인 분석(RCA)", "Root Cause Analysis (RCA)"],
    ["웹 수집 기록", "Browser Evidence"],
    ["대화 이력 검색", "Conversation Search"],
    ["운영 보고서", "Operational Reports"],

    ["설정 · 실험실", "Settings & Labs"],
    ["설정", "Settings"],
    ["실험실", "Labs"],
    ["일반", "General"],
    ["실행 환경 · 수집기", "Environment & Collectors"],
    ["AI 모델", "AI Models"],
    ["운영 정책", "Runtime Policy"],
    ["사용자 · 권한", "Users & IAM"],
    ["외부 연동", "Integrations"],
    ["시스템 상태 진단", "System Diagnostics"],
    ["저장된 운영 메모", "Operational Memory"],
    ["실험실 개요", "Labs Overview"],
    ["AKS 데모 환경", "AKS Commerce Lab"],
    ["사전 검증 시뮬레이션", "Assurance Twin"],
    ["예측 모델 학습", "Forecast Learning"],
    ["대화 품질 점검", "Conversation Assurance"],
    ["참조 정보 비교", "Context Selection Comparisons"],
    ["컴포넌트 카탈로그", "Component Catalog"],

    // Panel summaries (all 65+ panels)
    ["에이전트 주도 Azure 구독 상시 관측, SRE·보안 리스크 감지 및 예측, 운영 거버넌스 유지 현황",
      "Continuous agent-driven Azure observation, SRE & security risk detection/forecasting, and governance posture."],
    ["구독·리소스 그룹별 상태 밀집 맵과 6축 기록 상태 인스펙터 기반 이상 리소스 드릴다운",
      "Subscription and resource-group health density map with 6-axis recorded-state anomaly drill-down."],
    ["1일·7일·30일·90일 기간별 규칙 기반 문제 탐지, 사람에게 보낸 핵심 알림 정밀도, 그리고 조치 권한 부여 범위의 자율 해결 성과",
      "Rule-based detection, high-precision operator alerting, and authorized autonomous resolution outcomes over 1d/7d/30d/90d."],
    ["Shadow → Enforce 성숙도 게이지, 6대 결정론적 가드 임계값 미터, 개입 필요 신호 및 카오스 롤백 검증",
      "Shadow-to-Enforce maturity gauge, 6 deterministic guard thresholds, intervention signals, and chaos rollback verification."],
    ["복원력(Resilience) · 변경 안전(Change Safety) · 비용 거버넌스(FinOps) 3축 심층 비교 스코어카드 및 드릴다운",
      "Three-pillar scorecard comparing Resilience, Change Safety, and Cost Governance (FinOps)."],
    ["구독별 비용 추이, 예산 가드, 유휴 리소스 절감 후보, 최적화 케이스 및 청구 검증 절감액 추적",
      "Per-subscription cost trends, budget guards, idle-resource savings candidates, optimization cases, and billing-verified savings."],
    ["UTC 기간별 T0/T1/T2 호출 절감, 모델 배포별 토큰 사용량, 프롬프트 캐시 적중률 및 추정 비용",
      "T0/T1/T2 call avoidance by UTC window, token usage by deployment, prompt-cache hit rate, and estimated cost."],
    ["제어 루프 이벤트 흐름, 관측 소스 헬스, 실시간 차단 및 에스컬레이션 스트림",
      "Control-loop event stream, observation source health, real-time blocks, and escalations."],
    ["GPU 노드 랙 매트릭스, VRAM·온도·전력·사용률 미터 및 미연결 수집기 안내",
      "GPU node rack matrix, VRAM/temperature/power/utilization meters, and disconnected collector guidance."],
    ["조사 → 승인 → 대응 → 검증 4단계 장애 대응 워크벤치, 상세 타임라인 및 수동 인시던트 생성",
      "Four-stage incident workbench (Investigate → Approve → Respond → Verify), timeline, and manual incident intake."],
    ["저장소 등록, 코드 정적 보안 검사(SAST) 취약점 탐지, 스캔 요청 및 코드 Diff 검토",
      "Repository registration, static security analysis (SAST), scan requests, and code diff review."],
    ["확정 취약점(CVE·KEV), 잠재 취약점(공격 경로·노출 결합), 미지 취약점 예측(가설·사전 신호)을 신뢰도 계단으로 분리 통합 관리",
      "Unified confidence-tiered management of confirmed CVEs/KEVs, latent attack paths, and predictive vulnerability hypotheses."],
    ["구독·리소스 설정 기준선 대비 변경 감지(Drift) 및 Before/After Diff 검토",
      "Configuration drift detection against baselines with before/after diff review."],
    ["승인 필수 변경(A3)의 조회 전용 근거, 7대 안전장치, 만료 카운트다운 및 명시적 승인·거절 기록",
      "Read-only evidence, 7 safeguards, expiry countdown, and explicit approve/deny records for A3 approval-gated changes."],
    ["오탐·중복 알림 억제 추이, 규칙별 노이즈 분해 및 단일 축 개선 제안 피드백",
      "False-positive and duplicate alert suppression trends, per-rule noise breakdown, and single-axis tuning proposals."],
    ["도메인·리소스 유형 × 신호 원천(메트릭·로그·진단·규칙·복구) 탐지 커버리지 매트릭스",
      "Detection coverage matrix across resource types and signal sources (metrics, logs, diagnostics, rules, recovery)."],
    ["Teams · Slack · Webhook · Email 채널별 전송 상태, 서킷 브레이커 및 재시도 이력",
      "Delivery status, circuit breakers, and retry history across Teams, Slack, Webhook, and Email channels."],
    ["승격 등록된 자동화 워크플로의 단계별 칸반 보드와 스케줄 타임라인 전환",
      "Promoted automation workflows with staged Kanban board and schedule timeline views."],
    ["검증된 자동화 템플릿 카드 카탈로그, 격리 프로필 및 추정 비용 확인",
      "Verified automation blueprint catalog with isolation profiles and estimated cost."],
    ["장기 운영 프로세스 인스턴스의 5단계 실행 흐름(DAG), 조사실 예산 및 계획실 후보 비교",
      "Five-stage DAG execution flow for long-running operational processes, investigation budgets, and plan candidates."],
    ["영구 스케줄러 원장 기반 정기 작업 실행 타임라인과 시도별 지연 상세",
      "Durable scheduler ledger timeline with per-attempt latency details."],
    ["비동기 조회 전용 심층 조사 큐, 단계 타임라인 및 새 조사 요청 등록",
      "Asynchronous read-only deep investigation queue, stage timeline, and new job intake."],
    ["승인 조치 후 효과 재검증 예약, 만료 시각 및 SHA-256 결과 다이제스트 추적",
      "Post-action effect verification schedule, expiry timestamps, and SHA-256 outcome digests."],
    ["Hub 서명 이미지 · 소스 빌드(--source) · 오프라인 패키지 3대 배포 경로 및 실시간 재생 진행률",
      "Three distribution paths (Hub signed images, --source build, offline package) with live deployment progress."],
    ["Standard · Normal · Emergency 변경 생애주기, 5대 결정론적 게이트, CI/CD 배포 게이팅, Heimdall CV 검증 및 Vidar 자동 롤백",
      "Standard/Normal/Emergency change lifecycle, 5 deterministic gates, CI/CD gating, Heimdall verification, and Vidar rollback."],
    ["유지보수(Maintenance) · 동결(Freeze) · 차단(Blackout) 창, 온톨로지 리소스 충돌 및 미승인 외부 변경(Unauthorized Change) 탐지",
      "Maintenance, Freeze, and Blackout windows, ontology conflict detection, and unauthorized external change alerts."],
    ["구독 읽기 권한, 관측 수집기, 알림 채널, 모의 실행 (Shadow) 안전 기준 단계별 체크리스트",
      "Step-by-step onboarding checklist for subscription read access, collectors, notification channels, and Shadow safety."],
    ["15개 에이전트의 실시간 작업 상태, 담당 영역 및 현재 처리 중인 항목",
      "Real-time status, owned domains, and active work across all 15 pantheon agents."],
    ["15개 에이전트의 협력 구조, 담당 리소스 유형 및 승인·실행 권한 분리 현황",
      "Collaboration model, resource ownership, and approval/execution separation across the 15-agent pantheon."],
    ["15개 에이전트별 주·백업 담당자 매핑, 단독 담당 위험 점검 및 교대 인수인계 체크리스트",
      "Primary/backup human stewards per agent, single-point-of-failure checks, and shift handover checklist."],
    ["에이전트 6단계 처리 흐름, 멀티 에이전트 스윔레인 및 이벤트 버스 페이로드 추적",
      "Six-stage agent processing flow, multi-agent swimlanes, and event-bus payload tracing."],
    ["설치된 에이전트 도구 카탈로그, 입력 스키마, 허용 에이전트 및 로드 적격성 진단",
      "Installed agent skills catalog, input schemas, allowed agents, and load eligibility diagnostics."],
    ["에이전트 기능별 5단계 준비·권한 점검(등록·동작·연결·역할·실행) 및 승격 근거 안내",
      "Five-stage capability readiness and authority checks (registered, active, wired, role, execution) with promotion evidence."],
    ["T0 결정론 탐지 규칙 카탈로그 · 프레임워크 기준 평가(MCSB/CAF/WARA/MSRC/WAF) · 모의 검증(Shadow)→자동 적용(Enforce) 활성화 심사",
      "T0 deterministic rule catalog, framework evaluations (MCSB/CAF/WARA/MSRC/WAF), and Shadow-to-Enforce review."],
    ["T0(규칙 즉시) · T1(정책·온톨로지) · T2(잔여 모호성 AI 추론) 신뢰 티어 라우팅 분포 및 독립 검증기 통과율",
      "T0 deterministic, T1 policy/ontology, and T2 residual AI trust-tier routing distribution and verifier pass rate."],
    ["표준 운영 온톨로지 객체·상태·관계 인스턴스 그래프 및 속성 인스펙터",
      "Canonical operating ontology objects, states, relationship instance graph, and attribute inspector."],
    ["구독·리소스 그룹·환경별 허용 관측 범위 vs 조치 허용 범위 2축 대조 및 초안 빌더",
      "Two-axis comparison of observation scope vs. action scope across subscriptions, resource groups, and environments."],
    ["계층별 클라우드 아키텍처 토폴로지, 네트워크 경로 검증 및 인스펙터",
      "Layered cloud architecture topology, network path validation, and resource inspector."],
    ["대상 리소스 변경 시 1~3홉 의존성 파급 영향 반경 조회 전용 시뮬레이션",
      "Read-only 1–3 hop dependency blast-radius impact simulation before changing a target resource."],
    ["모의 검증(Shadow) → 자동 적용(Enforce) 4대 증거 체크리스트 심사, 즉시 회수(Recall) · 강등 제어 및 감사 이력",
      "Shadow-to-Enforce 4-evidence promotion checklist, instant recall/demotion controls, and audit trail."],
    ["Multimodal Change Model(Standard/Normal/Emergency), Standard Change 카탈로그, Freeze/Active Incident Hold 정책, CI/CD 게이팅 및 ServiceNow/JSM 양방향 브리지",
      "Multimodal Change Model (Standard/Normal/Emergency), Standard Change catalog, Freeze/Incident Hold policies, CI/CD gating, and ServiceNow/JSM bridge."],
    ["5단계 순차 안전 관문 DAG 편집기 · 템플릿 선택 · YAML/드라이런 검증 · 모의 검증(Shadow) 잠금 및 검토 PR 안내",
      "Five-stage safety-gate DAG editor, template picker, YAML/dry-run validation, Shadow lock, and review PR guidance."],
    ["운영 런북, 아키텍처 문서, GitHub · GitLab · Azure DevOps 지식 원본 통합 거버넌스 및 검색 계약",
      "Unified knowledge governance and search contracts across runbooks, architecture docs, GitHub, GitLab, and Azure DevOps."],
    ["GitHub 조직 저장소 런북·기준선 읽기 전용 동기화, 커밋 SHA 증적 및 런북 인용 현황",
      "Read-only GitHub organization runbook/baseline sync, commit SHA evidence, and citation tracking."],
    ["GitLab 프로젝트 지식 소스 연동 상태 (미연결 시 0 대체 금지 및 3단계 준비 안내)",
      "GitLab project knowledge source status (never substitutes 0 when disconnected; includes 3-step setup guide)."],
    ["Azure DevOps Wiki · 파이프라인 · 저장소 연동 상태 (미연결 시 정직한 안내)",
      "Azure DevOps Wiki, Pipelines, and Repos integration status (honest not-measured state when disconnected)."],
    ["3단 운영 문서 라이브러리 · ClamAV 악성코드 검사 · 실시간 Markdown/OCR 청크 미리보기 · 인용 횟수 및 온톨로지 연결",
      "Three-column operational document library with ClamAV scan, live Markdown/OCR chunk preview, citations, and ontology links."],
    ["누가·언제·어떤 리소스에 무엇을 승인·실행·검증했는지 한눈에 추적하는 이벤트 스트림 (암호학적 지문은 감사관용 접이식 제공)",
      "Event stream tracking who approved, executed, and verified what, when, and on which resource (with collapsible cryptographic digests)."],
    ["하나의 운영 사건이 관측·판정·승인·감사까지 거친 단계별 흐름을 시간순으로 확인합니다",
      "Chronological trace of an operational event from observation through evaluation, approval, and audit."],
    ["시간 선행성 · 리소스 의존 관계 · 관측 근거를 대조해 검증된 원인과 관련 없는 이벤트를 명확히 분리합니다",
      "Correlates temporal precedence, resource dependencies, and evidence to separate verified root causes from unrelated events."],
    ["격리 브라우저 수집 아티팩트, 프롬프트 인젝션 차단, 3종 검증 지문 및 자동 삭제 중지(법적 보류)를 관리합니다",
      "Manages isolated browser evidence artifacts, prompt-injection blocks, triple verification digests, and legal holds."],
    ["권한이 승인된 운영자-에이전트 과거 대화 검색, 실시간 하이라이트, 앞뒤 문맥 및 근거 카드 조회",
      "Authorized search across past operator-agent conversations with live highlighting, surrounding turns, and evidence cards."],
    ["카탈로그 기반 보고서 라이브러리, 기간·구독 변수 바인딩, 실시간 문서 미리보기 및 서명 내보내기",
      "Catalog-driven report library with period/subscription binding, live preview, and signed exports."],
    ["실측 운영 원장을 바탕으로 실시간 답변과 조회 과정을 투명하게 제공하는 AI 운영 어시스턴트입니다.",
      "AI operations assistant grounded in the live operational ledger with transparent retrieval and verification steps."],
    ["언어(한국어/영어), 타임존, 모션 축소, 테마 및 표시 환경설정",
      "Language (Korean/English), timezone, reduced motion, theme, and display preferences."],
    ["로컬·배포 실행 환경, 수집기 준비 상태 및 설치 버전 수명주기",
      "Local/deployed runtime environment, collector readiness, and installed release lifecycle."],
    ["T0/T1/T2 라우팅 정책, 승인된 Azure OpenAI 카탈로그 및 기능별 모델 바인딩",
      "T0/T1/T2 routing policy, approved Azure OpenAI catalog, and capability model bindings."],
    ["Shadow 불변식, 자율성·위험 한도, 고영향 변경 위험 확인 및 실행 가드레일",
      "Shadow invariants, autonomy and risk limits, high-impact change confirmation, and execution guardrails."],
    ["승인자·실행자 분리 불변식, Owner/Operator/Viewer 권한 매트릭스, 담당자 배정 및 권한 요청 인박스",
      "Approver/executor separation invariant, Owner/Operator/Viewer matrix, steward assignments, and access request inbox."],
    ["A1 승인(Teams 양방향), A2/A4 알림(Slack·Webhook·Email), URL 마스킹/테스트 발송 및 이메일 미리보기",
      "A1 approvals (Teams bidirectional), A2/A4 notifications (Slack/Webhook/Email), URL masking, boundary tests, and email preview."],
    ["조회 전용 실시간 진단 — 핵심 6개 서비스 상태 표 및 주요 인프라 4종 연결 진단",
      "Read-only live diagnostics — 6 core services status table and 4 infrastructure connectivity probes."],
    ["범위별 운영 메모 필터, 만료 카운트다운·연장·삭제 확인 및 압축 이력",
      "Scoped operational memory filter, expiry countdown, extend/delete confirmation, and compaction history."],
    ["개발 전용 격리 검증 워크스페이스 — 5개 특화 실험 모듈 런처",
      "Development-only isolated verification workspace — launcher for 5 specialized lab modules."],
    ["공식 Azure 아이콘 마이크로서비스 토폴로지 및 3단계(사전검증→격리주입→즉시롤백) 카오스 리허설",
      "Azure microservice topology and 3-stage chaos rehearsal (Preflight → Isolated Injection → Instant Rollback)."],
    ["변경 적용 전/후 정책 비교, 영향 리소스 및 출처 해시 검증",
      "Before/after policy comparison, impacted resources, and source hash verification."],
    ["예측 정확도 검증 곡선, 요일·시간대별 관측 밀도 히트맵 및 커버리지 요약",
      "Forecast calibration curve, day-of-week/hour observation density heatmap, and coverage summary."],
    ["대화 품질 평가 케이스 표, 근거 충실도·환각 0건·안전 경계 통과율 및 케이스별 상세 심사",
      "Conversation assurance test cases, grounding fidelity, zero-hallucination and safety-boundary pass rates."],
    ["기준 정책(A)과 후보 정책(B)의 정확도·토큰 절감·응답 지연·근거 보존 비교",
      "A/B comparison of baseline vs. candidate context selection for accuracy, token savings, latency, and evidence retention."],

    // Settings domain & SettingsOverlay comprehensive labels
    ["설정 카테고리", "Settings Categories"],
    ["기본 · 실행 환경", "Basic & Runtime"],
    ["AI 모델 · 운영 정책", "AI Models & Policy"],
    ["권한 · 외부 연동", "IAM & Integrations"],
    ["진단 · 운영 메모", "Diagnostics & Memory"],
    ["개발 전용 실험실", "Dev Labs"],
    ["개발 전용 실험실 →", "Dev Labs →"],
    ["일반 설정", "General Settings"],
    ["브라우저 표시 환경과 계정별 응답 선호·브리핑 구독을 분리해 관리합니다.",
      "Manage browser display preferences separately from account response preferences and briefing subscriptions."],
    ["화면 · 표시 환경", "Display & Appearance"],
    ["이 브라우저에 즉시 저장", "Saved immediately in this browser"],
    ["브라우저에 저장됨", "Saved to browser"],
    ["화면 테마", "Color Theme"],
    ["라이트 또는 다크 화면 테마를 즉시 전환합니다.", "Switch between light and dark themes immediately."],
    ["테마 선택", "Choose theme"],
    ["라이트", "Light"],
    ["다크", "Dark"],
    ["표시 언어", "Display Language"],
    ["미번역 항목은 자동으로 영어 원문으로 대체됩니다.", "Changes the display language across all console screens immediately."],
    ["모션 축소", "Reduced Motion"],
    ["실시간 펄스 및 전환 애니메이션을 즉시 최소화합니다.", "Minimize live pulse and transition animations immediately."],
    ["채팅 실행 기록 기본 접힘", "Collapse Chat Trace by Default"],
    ["AI 채팅의 근거 처리 단계를 기본 접힘 상태로 유지합니다.", "Keep AI chat evidence processing steps collapsed by default."],
    ["토큰 사용량 · 지연 표시", "Show Token Usage & Latency"],
    ["에이전트 응답 하단에 모델 티어와 토큰 사용량을 표시합니다.", "Display model tier and token usage below agent replies."],
    ["모델 추론 추적 수집", "Capture Model Reasoning Trace"],
    ["AI 모델 호출 추적 기록", "Capture AI Model Call Trace"],
    ["이 브라우저의 대화 진단 추적 패널에 AI 모델 입출력 지표를 표시합니다.", "Display AI model input/output metrics in this browser's conversation diagnostics trace panel."],
    ["디버깅용 모델 추론 메타데이터 표시를 활성화합니다.", "Enable reasoning trace metadata display for troubleshooting."],
    ["운영자 답변 선호 · 일일 브리핑", "Operator Response Preferences & Daily Briefing"],
    ["계정 기본값 채우기", "Fill Account Defaults"],
    ["변경 시 새 채팅 응답의 요약 길이와 근거 나열 깊이가 달라집니다.", "Adjusts summary length and evidence depth for new chat replies."],
    ["기본 답변 형식 (7종)", "Default Answer Format (7 styles)"],
    ["AI 채팅 응답의 기본 구조화 선호를 지정합니다.", "Sets the default structured layout for AI chat replies."],
    ["표준 시간대 (예: Asia/Seoul)", "Timezone (e.g., Asia/Seoul)"],
    ["유효한 표준 시간대입니다 (Asia/Seoul).", "Valid IANA timezone (Asia/Seoul)."],
    ["표준 시간대 (IANA)", "Timezone (IANA)"],
    ["계정 응답 선호 · 브리핑", "Account Response Preferences & Briefings"],
    ["계정 동기화 · 자동 저장", "Account-synced · Auto-save"],
    ["변경 시 자동 저장", "Auto-saved on change"],
    ["일반 항목 자동 저장", "Auto-save standard fields"],
    ["저장 중...", "Saving..."],
    ["입력 확인 필요", "Check input"],
    ["위험 확인 필요", "Risk confirmation required"],
    ["저장 실패 · 재시도 필요", "Save failed · Retry needed"],
    ["저장 차단 · 규칙 확인", "Save blocked · Check policy"],
    ["저장 거부 · 확인 필요", "Save rejected · Review required"],
    ["JSON 형식 확인 필요", "Check JSON syntax"],
    ["Sample 모드 · 화면에만 적용됨", "Sample mode · Applied to preview only"],
    ["수신할 이메일 주소를 입력하면 저장 버튼 없이 자동으로 저장 및 미리보기에 반영됩니다.",
      "Enter a recipient email address to auto-save and update the preview without a Save button."],
    ["전용 온콜 이메일 주소를 입력하면 자동으로 저장됩니다.",
      "Enter a dedicated on-call email address to save automatically."],
    ["이메일을 입력하면 자동으로 저장됩니다.", "Enter an email address to auto-save."],
    ["이메일 입력 대기", "Waiting for email"],
    ["저장 실패 · 확인 필요", "Save failed · Check input"],
    ["계정 동기화 · 저장 필요", "Account-synced · Save required"],
    ["답변 상세도", "Answer Detail"],
    ["간결 (Concise)", "Concise"],
    ["표준 (Standard)", "Standard"],
    ["상세 (Detailed)", "Detailed"],
    ["답변 형식", "Answer Format"],
    ["혼합 (Mixed)", "Mixed"],
    ["서술형 (Prose)", "Prose"],
    ["글머리 (Bullets)", "Bullets"],
    ["단계별 (Steps)", "Steps"],
    ["체크리스트 (Checklist)", "Checklist"],
    ["표 (Table)", "Table"],
    ["경영진 요약 (Executive)", "Executive Summary"],
    ["타임존 (IANA)", "Timezone (IANA)"],
    ["시작 브리핑 자동 표시", "Auto-show Opening Briefing"],
    ["세션 시작 시 우선 검토가 필요한 리스크와 근거 현황을 요약합니다.", "Summarizes priority risks and evidence posture at the start of each session."],
    ["일일 브리핑 시각 (0~23)", "Daily Briefing Hour (0–23)"],
    ["학습기 데이터 공유 (선택)", "Share Data with Learner (Optional)"],
    ["학습기 데이터 공유는 개인정보·시크릿 제거 후 익명 패턴만 수집하며, 거부 시에도 모든 기능이 정상 동작합니다.",
      "Learner sharing collects anonymized patterns only after stripping PII and secrets; all features work normally if disabled."],
    ["계정 설정을 기본값으로 채우시겠습니까? (서버 저장은 별도 확인 필요)",
      "Fill account settings with default values? (Saving to the server requires separate confirmation.)"],
    ["기본값 적용", "Apply Defaults"],
    ["운영 거버넌스 유지", "Governance Posture"],
    ["정상 유지", "Healthy"],
    ["총괄 조정", "Orchestration"],
    ["무엇을 확인할까요?", "How can I help you today?"],
    ["실측 운영 원장을 바로 조회해 실시간 답변하고, 확인한 IQL 쿼리와 참고 자료를 투명하게 보여줍니다.",
      "Queries the live operational ledger in real time and transparently shows verified IQL queries and evidence."],
    ["지금 대응할 장애 · 리스크 보기", "View active incidents & risks"],
    ["진행 중인 장애의 대상 리소스, 심각도, 최근 감사 기록을 한눈에 정리합니다.",
      "Summarizes target resources, severity, and recent audit records for active incidents."],
    ["2. 프레임워크 기준 평가", "2. Framework Assessments"],
    ["3. 보안 취약점 · 0-Day 거버넌스", "3. Security Vulnerabilities & 0-Day Governance"],
    ["전체 CVE · 크로스워크", "All CVEs & Crosswalk"],
    ["실시간 연결", "Live Connected"],
    ["실측 연결", "Live Connected"],
    ["일주일", "7 Days"],
    ["체크리스트", "Checklist"],
    ["표준 시간대", "Timezone"],
    ["운영자", "Operator"],
    ["목록", "List"],
    ["리소스 그룹", "Resource Group"],
    ["보존 정책", "Retention Policy"],
    ["변경 안전", "Change Safety"],
    ["범위", "Scope"],
    ["검색", "Search"],
    ["메트릭", "Metrics"],
    ["연결됨", "Connected"],
    ["채널", "Channel"],
    ["지연", "Latency"],
    ["완료", "Completed"],
    ["대기", "Pending"],
    ["실행", "Executed"],
    ["승인", "Approval"],
    ["감사", "Audit"],
    ["대화", "Conversation"],
    ["예측", "Forecast"],
    ["지식", "Knowledge"],
    ["파일", "Files"],
    ["항목", "Items"],
    ["해시", "Hash"],
    ["출처", "Source"],
    ["환경", "Environment"],
    ["통과", "Passed"],
    ["판단", "Judgment"],
    ["시작", "Start"],
    ["수집", "Ingest"],
    ["순번", "Seq"],
    ["모듈", "Module"],
    ["미리보기", "Preview"],
    ["미확인", "Unverified"],
    ["사용 가능", "Available"],
    ["즉시 반영", "Applied immediately"],
    ["인시던트", "Incident"],
    ["안전 경계", "Safety Boundary"],
    ["경과 시간", "Elapsed"],
    ["확인 시각", "Checked At"],
    ["최종 상태", "Final State"],
    ["추론 티어", "Reasoning Tier"],
    ["최근 기록", "Latest Record"],
    ["상태 전이", "State Transitions"],
    ["상태 전이 커버리지", "State Transition Coverage"],
    ["관측 기록", "Observed Records"],
    ["감사 레코드", "Audit Records"],
    ["운영 이력", "Operations History"],
    ["보관 아티팩트", "Stored Artifacts"],
    ["사유 및 영향", "Reason & Impact"],
    ["표시 커버리지", "Displayed Coverage"],
    ["자동 적용", "Enforce"],
    ["정상 전환", "Healthy Transition"],
    ["실행 검증", "Execution Verification"],
    ["에이전트 전환", "Agent Handoff"],
    ["기록 단계", "Recorded Stage"],
    ["기록된 원장 필드", "Recorded Ledger Fields"],
    ["환경 프로파일", "Environment Profile"],
    ["JSON 인스펙터", "JSON Inspector"],
    ["VNet 피어링", "VNet Peering"],
    ["— 미연결", "— Disconnected"],
    ["0 대체 금지", "Never substitute 0"],
    ["정상 가용", "Available"],
    ["확인 불가", "Unknown"],
    ["성능 저하", "Degraded"],
    ["실측 데이터 조회 중…", "Loading live data…"],
    ["실측 운영 데이터를 조회하는 중입니다…", "Loading live operational data…"],
    ["실시간 감지 정상", "Live detection healthy"],
    ["실시간 관측 연결됨", "Live observation connected"],
    ["실시간 원장 검증됨", "Live ledger verified"],
    ["실시간 조회 완료", "Live query completed"],
    ["실시간 로그에서 보기", "View in live log"],
    ["이 흐름 질문하기", "Ask about this flow"],
    ["연속 단계 간 핸드오프", "Stage-to-stage handoff"],
    ["첫 기록부터 최근 기록까지", "From earliest to latest record"],
    ["근거 부족 보류", "Held (insufficient evidence)"],
    ["관측 중", "Observing"],
    ["관찰 전용 기록", "Shadow-only record"],
    ["담당자 승인 대기", "Awaiting steward approval"],
    ["단일 시점 기록 (0ms)", "Point-in-time record (0ms)"],
    ["구독·전역 스코프", "Subscription / Global scope"],
    ["기본 RI 약정", "Default RI commitment"],
    ["관측 리소스 스코프 (실측)", "Observed Resource Scopes (Live)"],
    ["리소스 그룹별 관측 규모 (실측 · 과금 금액 미수집)", "Observed Scale by Resource Group (Live · billing amount uncollected)"],
    ["AI 모델 누적 비용 (실측)", "Cumulative AI Model Cost (Live)"],
    ["AI 비용 최적화 · T0 결정론적 무토큰 처리", "AI Cost Optimization · T0 Deterministic Zero-Token Handling"],
    ["비용 분석 실행 (실측)", "Cost Analysis Runs (Live)"],
    ["유휴 리소스 절감 후보 (Azure 아이콘 · 승인 초안 연결)", "Idle Resource Savings Candidates (Azure icons · linked approval drafts)"],
    ["추정 절감액(권고/승인 대기)과 청구 원장으로 확인된 검증 절감액을 명확히 구분합니다.",
      "Clearly distinguishes estimated savings (recommended/pending) from billing-verified savings."],
    ["결정론적 우선 라우팅 (규칙 우선 · 경량 분류)", "Deterministic-first routing (rules first · lightweight classification)"],
    ["미구성 (독립 교차 검증기 미할당)", "Not configured (no independent cross-verifier assigned)"],
    ["미구성: T2 독립 교차 검증기(서로 다른 공급자)가 아직 할당되지 않았습니다.",
      "Not configured: No distinct-publisher T2 independent cross-verifier is assigned yet."],
    ["Advisor 평가 임계치 · Right-sizing 정책 (저CPU 5% · P3Y)", "Advisor Evaluation Thresholds · Right-Sizing Policy (Low CPU 5% · P3Y)"],
    ["VM 저CPU P95 임계치", "VM Low-CPU P95 Threshold"],
    ["5대 결정론적 게이트 (Fail-Closed)", "5 Deterministic Gates (Fail-Closed)"],
    ["결정론적 5대 게이트(Policy What-If · Drift · Blast Radius · Freeze/Conflict · Active Incident Hold) 통과 증거와 7대 안전장치를 확인합니다.",
      "Review pass evidence across the 5 deterministic gates (Policy What-If, Drift, Blast Radius, Freeze/Conflict, Active Incident Hold) and 7 safeguards."],
    ["기반 — Enforce 승격 + Change Success Score 임계치 + 사전 검증(Dry-Run) 통과 시에만 T0/T1 자동 승인을 허용합니다.",
      "Policy-based — Allows T0/T1 auto-approval only after Enforce promotion, Change Success Score threshold, and Dry-Run pass."],
    ["등록된 저장소 없음 (미수집)", "No registered repositories (uncollected)"],
    ["수집된 코드 보안 스캔 결과가 없습니다 (미측정 또는 0건).", "No code security scan results collected (not measured or 0)."],
    ["스캔 이력 미측정", "Scan history not measured"],
    ["저장된 웹 수집 아티팩트 없음 (0건 · 실측)", "No stored browser evidence artifacts (0 · Live)"],
    ["현재 운영 환경에 저장된 외부 웹 수집 아티팩트가 없습니다. 외부 웹 수집이 실행되면 원문 HTML·스크립트 실행을 차단하고 민감정보 마스킹 후 3종 지문(스크린샷·텍스트·화면 구조)과 법적 보류 정책을 자동 기록합니다.",
      "No external browser evidence artifacts are stored yet. When collected, raw HTML/script execution is blocked, sensitive data is masked, and triple digests (screenshot, text, DOM) plus legal hold policy are recorded automatically."],
    ["— 거버넌스 적용 문서와 읽기 전용 저장소 지식 원본의 연결 경계를 한눈에 확인합니다.",
      "— Inspect governed documents and read-only repository knowledge source boundaries at a glance."],
    ["예측 커버리지 · 벤치마크 보정 집계", "Forecast Coverage & Benchmark Calibration Summary"],
    ["참조 정보 선택 · 근거 채택 효율 비교", "Context Selection & Evidence Adoption Efficiency"],
    ["최근 7일 대화 품질 · 모델 호출 점검", "Last 7d Conversation Quality & Model Invocations"],
    ["자동 관측 탐지", "Auto-observed detection"],
    ["원본 대화 스레드", "Original conversation thread"],
    ["인벤토리 고속 동기화", "Fast inventory sync"],
    ["운영 활동", "Operational activity"],
    ["Azure 인벤토리 고속 동기화", "Azure fast inventory sync"],
    ["분석", "Analysis"],
    ["유보", "Held"],
    ["실패", "Failed"],
    ["로드 밸런서", "Load Balancer"],
    ["비공개 엔드포인트 (PE) ·…", "Private Endpoint (PE) ·…"],
    ["에서 구성한 작업 흐름", "configured workflow"],
    ["지금 프로비저닝 실패했거나 비정상 상태인 Azure 리소스 전부 알려줘",
      "Show all Azure resources with provisioning failures or unhealthy states"],
    ["에이전트 답변 — 배경색·박스 없는 완전 투명 에디토리얼 프로즈 (.agent-prose) + 슬림 승인 초안(.chat-proposal-compact) + 고스트 액션 바(.chat-action-bar)",
      "Agent reply — transparent editorial prose (.agent-prose) with no background fill + compact approval draft (.chat-proposal-compact) + ghost action bar (.chat-action-bar)"],
    ["+ 컨테이너 반복 재시작 급증 기준 → 5 (모의 실행 검토 초안)", "+ Container restart-loop threshold → 5 (Shadow review draft)"],
    ["- 컨테이너 반복 재시작 급증 기준 (기존 기준 유지)", "- Container restart-loop threshold (keep current baseline)"],
    ["표시 0 / 전체 0건 · 조건을 조정하거나 검색어를 초기화하세요.", "Showing 0 / 0 · Adjust filters or clear search."],
    ["실시간 스트림 연결", "Live stream connected"],
    ["실측 활성", "Live active"],
    ["승인 중재", "Approval Mediation"],
    ["승인 중재 · 담당자 승인 요청 · 승인자(Var) ≠ 실행자(Thor) 엄격 분리 (헌법 제7조)",
      "Approval mediation · Steward approval requests · Strict separation of Approver (Var) ≠ Executor (Thor) (Constitution Art. 7)"],
    ["전체 연결 범위 (실측)", "All Connected Scope (Live)"],
    ["무결성 미측정", "Integrity not measured"],
    ["보고서 라이브러리 (불러오는 중...)", "Report Library (Loading...)"],
    ["보고서 불러오는 중...", "Loading report..."],
    ["실시간 운영 보고서를 불러오는 중입니다...", "Loading live operational reports..."],
    ["운영 보고서 불러오는 중...", "Loading operational reports..."],
    ["실측 상태 점검 중...", "Checking live status..."],
    ["운영 승격 분리", "Isolated from production promotion"],
    ["실측 기준선", "Live baseline"],
    ["컨테이너 재시작 감지", "Container restart detection"],
    ["관리 ID 구독 범위 권한 상승 차단 점검", "Managed identity subscription privilege escalation guard check"],
    ["스코프: 전체 실측", "Scope: All Live"],
    ["배치", "Batches"],
    ["관측", "Observed"],
    ["미래 예측 (+5m)", "Forecast (+5m)"],
    ["예측 데이터 없음", "No forecast data"],
    ["예측 모델 연결 대기", "Waiting for forecast model"],
    ["+5분 (미측정)", "+5m (Not measured)"],
    ["실측 원장 연결 확인 중...", "Checking live ledger connection..."],
    ["Live 모드에서는 예제 산점도를 표시하지 않으며 실시간 이벤트를 감시 중입니다.",
      "Sample scatter points are hidden in Live mode while monitoring live events."],
    ["근거 보기", "View evidence"],
    ["전체 이력 →", "Full history →"],
    ["호스트 CPU 이상", "Host CPU anomaly"],
    ["장애", "Incident"],
    ["AST/컴파일러 검증", "AST / Compiler Verification"],
    ["조사", "Investigating"],
    ["Route 순회", "Path Traversal"],
    ["임의 파일 읽기/쓰기", "Arbitrary File Read/Write"],
    ["약점", "Weakness"],
    ["조치경계", "Action Boundary"],
    ["신뢰도", "Confidence"],
    ["패키지", "Packages"],
    ["KEV/EPSS 조치 기한 정책", "KEV/EPSS Remediation SLA Policy"],
    ["Route 순회 · 임의 파일 읽기/쓰기", "Path Traversal · Arbitrary File Read/Write"],
    ["Security Policy Catalog · 런타임 실측 CVE (79)", "Security Policy Catalog · Live Runtime CVEs (79)"],
    ["Reliability · 은퇴", "Reliability · Retirement"],
    ["Active / 평가", "Active / Evaluation"],
    ["은퇴", "Retirement"],
    ["평가", "Evaluation"],
    ["시작 브리핑 활성화", "Enable Opening Briefing"],
    ["매일 브리핑 시각 (시)", "Daily Briefing Hour"],
    ["학습 파이프라인 익명 공유", "Share Anonymized Feedback with Learner"],
    ["계정 기본값으로 초기화", "Reset to Account Defaults"],
    ["일반 설정 저장 요청", "Save General Settings"],
    ["변경 취소", "Discard Changes"],
    ["편집 가능", "Editable"],

    // Dashboard, Live, Agents, Governance, Evidence, Labs, Chat, Components high-visibility strings
    ["관측 중인 Azure 리소스", "Observed Azure Resources"],
    ["감지 · 예측된 리스크", "Detected & Predicted Risks"],
    ["사람 확인 필요", "Human Review Needed"],
    ["실시간 관측 중", "Live Observing"],
    ["실시간 실측 연결", "Live Connected"],
    ["권위 관측 데이터 연결됨.", "Authoritative observation data connected."],
    ["드롭 프레임", "Dropped Frames"],
    ["작업 중", "Working"],
    ["감시 중", "Watching"],
    ["별자리", "Constellation"],
    ["목록 표", "Table View"],
    ["카드 뷰", "Card View"],
    ["조직순", "By Group"],
    ["활성 순", "By Activity"],
    ["실시간 동기화 중", "Live Syncing"],
    ["필수 규칙 일괄 활성화 검토", "Review Bulk Activation of Required Rules"],
    ["1. 탐지 규칙", "1. Detection Rules"],
    ["전체 규칙", "All Rules"],
    ["수집 코퍼스", "Collected Corpus"],
    ["보안 규칙 전용", "Security Rules Only"],
    ["구독 보안 가드", "Subscription Security Guard"],
    ["승인 · 정책 차단", "Approval & Policy Blocks"],
    ["실행 · 롤백 복구", "Execution & Rollback Recovery"],
    ["원장 무결성", "Ledger Integrity"],
    ["검증됨", "Verified"],
    ["해결됨", "Resolved"],
    ["개발 전용 실험 모듈 런처", "Dev-Only Lab Module Launcher"],
    ["새 운영 대화", "New Operations Chat"],
    ["내 대화", "My Conversations"],
    ["활성 인시던트 · 운영 참조", "Active Incidents & Operations Context"],
    ["웹 콘솔 · 운영 안내", "Web Console · Operations Guide"],
    ["전체 UI 컴포넌트 모듈", "All UI Component Modules"],
    ["실소스 스캔", "Live Source Scan"],
    ["입력 · 드롭다운 · 폼 컨트롤", "Inputs · Dropdowns · Form Controls"],
    ["채팅 UI (Command Deck)", "Chat UI (Command Deck)"],
    ["FDAI 콘솔 전 화면에서 실제 사용되는 입력상자, 드롭다운, 채팅 UI(Command Deck), 모달, KPI, 차트 및 디자인 토큰",
      "Live inputs, dropdowns, Chat UI (Command Deck), modals, KPIs, charts, and design tokens used across all FDAI Console screens."],
    ["조회 전용", "Read-only"],
    ["읽기 전용", "Read-only"],
    ["읽기 전용 모드 · 저장 비활성화됨", "Read-only mode · Saving disabled"],
    ["조회", "View"],
    ["실행 환경 · 수집기", "Environment & Collectors"],
    ["AI 모델 · 라우팅 및 바인딩 정책", "AI Models · Routing & Binding Policy"],
    ["운영 정책 · 자율성 및 위험 한도", "Runtime Policy · Autonomy & Risk Limits"],
    ["사용자 · 권한 (IAM)", "Users & Permissions (IAM)"],
    ["외부 연동 · 전송 및 신뢰 경계 분리", "Integrations · Transport & Trust Boundaries"],
    ["저장된 운영 메모", "Operational Memory"],
    ["활성 운영 메모 목록 (개인정보 · 비밀값 저장 원천 차단)", "Active Operational Memories (PII & secret storage strictly blocked)"],
    ["운영 메모 · 보존 정책 안전 확인", "Operational Memory & Retention Safety Check"],
    ["연동 설정 저장 요청", "Save Integration Settings"],
    ["모델 설정 저장 요청", "Save Model Settings"],
    ["운영 정책 저장 요청", "Save Runtime Policy"],
    ["권한 그룹 초안 저장 요청", "Save Permission Group Draft"],
    ["T2 정책 검증", "Validate T2 Policy"],
    ["PR 초안 복사", "Copy PR Draft"],
    ["테스트 발송", "Test Delivery"],
    ["경계 점검", "Check Boundary"],
    ["표시", "Reveal"],
    ["숨김", "Mask"],
    ["일반텍스트", "Plain Text"],
    ["이메일 미리보기 (외부 스크립트 차단)", "Email Preview (External scripts blocked)"],
    ["조회 전용 알림", "Read-only notification"],
    ["문서 OCR 공급자 설정", "Document OCR Provider"],
    ["Rust OCR (기본 · 외부 전송 없음)", "Rust OCR (Default · No external transfer)"],
    ["+14일 연장", "Extend +14d"],
    ["감사 기록 자동 연계", "Audit logging auto-linked"],
    ["자가 승인 원천 차단", "Self-approval blocked"],
    ["최소 1개 채널 유지", "Keep at least 1 channel"],
    ["참조 전용 · 권한 비부여", "Reference only · Grants no authority"],
    ["인계 준비도 확인 중", "Checking handover readiness"],
    ["설정 초안 · 직접 변경 없음", "Config draft · No direct mutation"],
    ["자동 (가장 빠른 정상 배포)", "Auto (fastest healthy deployment)"],
    ["읽기 전용 정책 미리보기", "Read-only Policy Preview"],
    ["알림 이메일 · 일반텍스트", "Notification Email · Plain Text"],

    // Common status, badges, roles, severities, pillars
    ["미측정", "Not measured"],
    ["미수집", "Uncollected"],
    ["데이터 없음 (미수집)", "No data (uncollected)"],
    ["확인 중", "Checking"],
    ["조회 중...", "Loading..."],
    ["실측 조회 중", "Fetching live data"],
    ["정상", "Healthy"],
    ["정상 (200)", "Healthy (200)"],
    ["주의", "Warning"],
    ["저하 · 주의", "Degraded · Warning"],
    ["오류", "Error"],
    ["차단", "Blocked"],
    ["차단됨", "Blocked"],
    ["허용", "Allowed"],
    ["불가", "Denied"],
    ["활성", "Active"],
    ["비활성", "Inactive"],
    ["대기 중", "Pending"],
    ["승인 대기", "Pending Approval"],
    ["승인됨", "Approved"],
    ["거절됨", "Denied"],
    ["동기화 완료", "Synced"],
    ["미연결", "Disconnected"],
    ["미연결 · 설정 필요", "Disconnected · Setup required"],
    ["고정 보호", "Locked invariant"],
    ["이상 없음", "No anomalies"],
    ["자동 조치", "Auto-action"],
    ["감시 전용", "Observe only"],
    ["상태", "Status"],
    ["유형", "Type"],
    ["신선도", "Freshness"],
    ["심각도", "Severity"],
    ["심각도: 전체", "Severity: All"],
    ["역할: 전체", "Role: All"],
    ["권한: 전체", "Authority: All"],
    ["긴급 (Critical)", "Critical"],
    ["높음 (High)", "High"],
    ["보통 (Medium)", "Medium"],
    ["낮음 (Low)", "Low"],
    ["긴급", "Critical"],
    ["높음", "High"],
    ["보통", "Medium"],
    ["낮음", "Low"],
    ["조회자 (Reader)", "Reader"],
    ["엔지니어 (Contributor)", "Contributor"],
    ["승인자 (Approver)", "Approver"],
    ["소유자 (Owner)", "Owner"],
    ["복원력 (Resilience)", "Resilience"],
    ["변경 안전 (Change Safety)", "Change Safety"],
    ["비용 거버넌스 (FinOps)", "Cost Governance (FinOps)"],
    ["복원력", "Resilience"],
    ["보안", "Security"],
    ["비용", "Cost"],
    ["SRE 주의", "SRE Warning"],
    ["리소스", "Resource"],
    ["관측 리소스", "Observed Resources"],
    ["대상 리소스", "Target Resource"],
    ["도메인", "Domain"],
    ["영역", "Area"],
    ["영역 상세", "Area Details"],
    ["모드", "Mode"],
    ["맞춤", "Fit"],
    ["시각", "Time"],
    ["관측 시각", "Observed At"],
    ["판정", "Verdict"],
    ["결과", "Outcome"],
    ["단계", "Stage"],
    ["계층", "Layer"],
    ["담당 주체", "Accountable Owner"],
    ["감사 기록", "Audit Log"],
    ["실행 권한", "Execution Authority"],
    ["승인 권한", "Approval Authority"],
    ["제안에 반영", "Apply to Proposal"],
    ["최근 관측", "Last Observed"],
    ["연계 드릴다운", "Linked Drill-down"],
    ["연관 이동 · 공유", "Navigate & Share"],
    ["영향 요약", "Impact Summary"],
    ["Azure 구독 필터", "Azure Subscription Filter"],
    ["실시간 연결됨 · 실측 데이터", "Live Connected · Measured Data"],
    ["실시간 미연결 · 안전 읽기 전용", "Live Disconnected · Safe Read-Only"],
    ["실시간 미연결 · 미수집", "Live Disconnected · Uncollected"],
    ["1일", "1d"],
    ["7일", "7d"],
    ["30일", "30d"],
    ["90일", "90d"],
    ["24시간", "24h"],

    // High-frequency section/card headings across domains
    ["6대 결정론적 안전 가드 임계값 매트릭스", "6 Deterministic Safety Guard Thresholds"],
    ["탐지 규칙 카탈로그 · 전체 규칙", "Detection Rule Catalog · All Rules"],
    ["보안 벤치마크 (MCSB) 기준 평가", "Microsoft Cloud Security Benchmark (MCSB) Assessment"],
    ["보안 취약점 · CVE · 0-Day 거버넌스", "Security Vulnerabilities · CVE & 0-Day Governance"],
    ["Well-Architected 5대 필러 개선 권장 · 서비스 은퇴 · 워크로드 평가",
      "Well-Architected 5-Pillar Recommendations · Service Retirements · Workload Assessment"],
    ["통합 지식 원본 현황 (4종 · 카드 클릭 시 해당 탭 이동)",
      "Unified Knowledge Sources (4 sources · click a card to open tab)"],
    ["운영 문서 버전 라이브러리", "Operational Document Version Library"],
    ["24h 인용", "24h Citations"],
    ["Standard Change 사전 승인 카탈로그", "Pre-Approved Standard Change Catalog"],
    ["CI/CD 게이팅 · 외부 ITSM 브리지", "CI/CD Gating & External ITSM Bridge"],
    ["관측 허용 (읽기) vs 조치 허용 (변경) 2축 대조표",
      "Observation Scope (Read) vs. Action Scope (Mutate) Matrix"],
    ["관찰 전용 → 자동 적용 승격 심사", "Shadow → Enforce Promotion Review"],
    ["GitHub 저장소 연동 · 미연결 상태", "GitHub Repository Integration · Disconnected"],
    ["GitLab 저장소 연동 · 미연결 상태", "GitLab Repository Integration · Disconnected"],
    ["Azure DevOps 연동 · 미연결 상태", "Azure DevOps Integration · Disconnected"],
    ["설치된 에이전트 도구 목록", "Installed Agent Skills"],
    ["15개 에이전트 주 · 백업 담당자 매핑", "15-Agent Primary & Backup Steward Mapping"],
    ["에이전트별 인수인계 체크리스트", "Per-Agent Handover Checklist"],
    ["실시간 이벤트 버스 활동 로그", "Live Event-Bus Activity Log"],
    ["최근 7일 × 시간대 에이전트 활동 밀도 히트맵", "7-Day × Hourly Agent Activity Heatmap"],
    ["선언된 지원 기능 목록", "Declared Capabilities"],
    ["리소스 유형 × 신호 원천 탐지 매트릭스", "Resource Type × Signal Source Detection Matrix"],
    ["자동화 실행 파이프라인 보드", "Automation Pipeline Board"],
    ["자동화 템플릿 · 승격 후보 카탈로그", "Automation Blueprints · Promotion Candidates"],
    ["프로세스 실행 흐름 (5단계 DAG)", "Process Execution Flow (5-Stage DAG)"],
    ["최근 12시간 정기 실행 타임라인", "Last 12h Scheduled Runs Timeline"],
    ["예약된 후속 점검 앵커", "Scheduled Verification Anchors"],
    ["GPU 노드 랙 매트릭스 (VRAM · 사용률 · 온도 · 전력)", "GPU Node Rack Matrix (VRAM · Util · Temp · Power)"],
    ["설정 변경 감지 (Drift) 목록", "Configuration Drift List"],
    ["변경 요청 보드 (Change Requests)", "Change Requests Board"],
    ["5대 게이트 · 7대 안전장치 · 연계", "5 Gates · 7 Safeguards · Links"],
    ["코드 정적 보안 검사(SAST) · 의존성 취약점", "Static Code Security (SAST) & Dependency Vulnerabilities"],
    ["변경 캘린더 · Freeze / Blackout 창", "Change Calendar · Freeze / Blackout Windows"],
    ["미승인 변경 탐지 (외부 직접 변경)", "Unauthorized Change Detection (Direct External Changes)"],
    ["운영 활동 밀도", "Operational Activity Density"],
    ["관측 소스 헬스 · 최근 60초 처리 레인", "Observation Source Health · Last 60s Lane"],
    ["실시간 제어 루프 · 원천 관측 타일 월", "Live Control Loop · Source Observation Tile Wall"],
    ["초기 설정 단계별 체크리스트", "Onboarding Step-by-Step Checklist"],
    ["준비 상태 요약 · 누락 권한", "Readiness Summary & Missing Permissions"],
    ["Hub 서명 이미지 · 7단계 배포 재생 현황", "Hub Signed Images · 7-Stage Deployment Progress"],
    ["비공개 클러스터 연결 설정", "Private Cluster Connection Setup"],
    ["연결 설정이 필요한 비공개 클러스터가 있습니다", "Private clusters require connection setup"],
    ["배포 요약 · 최근 완료 노드", "Deployment Summary & Recently Completed Nodes"],
    ["최근 7일 알림 노이즈 억제 추이 및 오탐 상위 규칙", "7-Day Alert Noise Suppression & Top Noisy Rules"],
    ["단일 축 개선 제안 (모의 실행 · Shadow)", "Single-Axis Tuning Proposals (Shadow)"],
    ["채널별 전송 성공률 · 재시도 · 전송 실패 보관함(DLQ)", "Channel Delivery Rate · Retries · Dead-Letter Queue (DLQ)"],
    ["채널 서킷 브레이커 · 지연 지표", "Channel Circuit Breakers & Latency"],
    ["취약점 · 잠재 공격 경로 · 미지 취약점 예측 목록", "Vulnerabilities · Latent Attack Paths · Predictive Risks"],
    ["비동기 백그라운드 작업 큐", "Asynchronous Background Job Queue"],
    ["조회 전용 심층 조사 요청", "Request Read-Only Deep Investigation"],
    ["원인 분석(RCA) 불러오는 중...", "Loading Root Cause Analysis (RCA)..."],
    ["1. 트리거: 메트릭 임계", "1. Trigger: Metric Threshold"],
    ["2. Forseti 위험 가드", "2. Forseti Risk Guard"],
    ["3. Var 승인 필수", "3. Var Approval Required"],
    ["4. Thor 격리 실행", "4. Thor Isolated Execution"],
    ["5. Vidar · Saga 독립 검증", "5. Vidar · Saga Independent Verification"],
    ["브라우저 표시 설정이 즉시 적용되었습니다.", "Browser display preference applied immediately."],
    ["조건과 일치하는 저장된 운영 메모가 없습니다", "No saved operational memories match the current filter"],
  ]);

  // Stage 2: Dynamic pattern translators for parameterized live/runtime strings.
  const MONTHS_EN = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  const PATTERN_RULES = [
    [/^([▸▾])\s*세부\s*메뉴\s*\((\d+)\)$/, (_, arrow, n) => `${arrow} More menus (${n})`],
    [/^전체\s*메뉴\s*\((\d+)\)$/, (_, n) => `All menus (${n})`],
    [/^([0-9,]+)\s*\/\s*([0-9,]+)개\s*표시\s*중$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^(\d{1,2}\/\d{1,2})\s+([일월화수목금토])$/, (_, md, dow) => `${md} ${{ 일: "Sun", 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat" }[dow] || dow}`],
    [/^·\s*Live DB\s*([0-9,]+)\s*instances\s*\/\s*([0-9,]+)\s*links\s*·\s*중심\s*(\d+)\s*\+\s*직접\s*연결\s*([0-9,]+)건\s*전체\s*표시$/, (_, inst, lnk, c, d) => `· Live DB ${inst} instances / ${lnk} links · Center ${c} + all ${d} direct links shown`],
    [/^템플릿\s*·\s*(.+?)\s*저장된\s*정의\s*로드\s*완료\s*·\s*Shadow\s*잠금\s*유지$/, (_, tpl) => `Template · ${translateKoToEn(tpl)} saved definition loaded · Shadow lock preserved`],
    [/^\((\d{1,2})월\s*(\d{1,2})일\s*([0-9:]+)\)$/, (_, m, d, t) => `(${MONTHS_EN[Number(m)] || m} ${d} ${t})`],
    [/^(\d{1,2})월\s*(\d{1,2})일\s*([0-9:]+)$/, (_, m, d, t) => `${MONTHS_EN[Number(m)] || m} ${d} ${t}`],
    [/^최근\s+([A-Z][a-z]{2}\s+\d{1,2}\s+[0-9:]+)$/, (_, ts) => `Last ${ts}`],
    [/^\(미연동\)$/, () => "(Not connected)"],
    [/^실제\s*운영\s*데이터\s*\(읽기\s*전용\s*·\s*(.+)\)$/, (_, sc) => `Live operational data (Read-only · ${translateKoToEn(sc)})`],
    [/^FDAI\s*운영\s*콘솔\s*[—–\-·]\s*(.+)$/, (_, rest) => `FDAI Operations Console · ${translateKoToEn(rest)}`],
    [/^(.+?)\s+하위\s*메뉴\s*열기$/, (_, name) => `Open ${translateKoToEn(name)} submenu`],
    [/^(.+?)\s+메뉴\s*열기$/, (_, name) => `Open ${translateKoToEn(name)} menu`],
    [/^(.+?)\s+열기$/, (_, name) => `Open ${translateKoToEn(name)}`],
    [/^최근\s*안내\s*\((\d+)\)$/, (_, n) => `Recent notices (${n})`],
    [/^최근\s*운영\s*안내\s*(\d+)건?$/, (_, n) => `Recent ${n} operations notices`],
    [/^운영\s*안내\s*티커\s*\(마우스를\s*올리면\s*최근\s*(\d+)건\s*표시·일시정지\)$/, (_, n) => `Operations notice ticker (hover to pause and show last ${n})`],
    [/^(\d+)초\s*전에\s*갱신(?:됨|되었습니다)\.?$/, (_, n) => `Updated ${n}s ago`],
    [/^(\d+)분\s*전에\s*갱신(?:됨|되었습니다)\.?$/, (_, n) => `Updated ${n}m ago`],
    [/^(\d+)시간\s*전에\s*갱신(?:됨|되었습니다)\.?$/, (_, n) => `Updated ${n}h ago`],
    [/^최근\s*(\d+)초\s*SSE\s*(\d+)건\s*\(연결\s*핑\s*([^)]+)\)$/, (_, s, c, st) => `Last ${s}s SSE ${c} (ping ${translateKoToEn(st)})`],
    [/^최근\s*(\d+)초\s*SSE\s*(\d+)건?$/, (_, s, c) => `Last ${s}s SSE ${c}`],
    [/^리소스\s*([0-9,]+)개?$/, (_, n) => `${n} resources`],
    [/^관측\s*리소스\s*([0-9,]+)건?$/, (_, n) => `${n} observed resources`],
    [/^응답\s*(\d+)ms$/, (_, n) => `Latency ${n}ms`],
    [/^동기화\s*(\d{2}:\d{2}:\d{2})\s*\(KST\)$/, (_, t) => `Synced ${t} (KST)`],
    [/^승인된\s*모델\s*카탈로그\s*\((\d+)종\)\s*·\s*실\s*LLM\s*호출\s*([0-9,]+)건\s*\(([^)]+)\)$/, (_, c, n, cost) => `Approved Model Catalog (${c}) · ${n} Live LLM calls (${cost})`],
    [/^승인된\s*모델\s*카탈로그\s*\(수집된\s*배포\s*0종\s*·\s*실\s*LLM\s*호출\s*([0-9,]+)건\)$/, (_, n) => `Approved Model Catalog (0 deployments · ${n} Live LLM calls)`],
    [/^수집기\s*·\s*준비\s*점검\s*상태\s*\((\d+)건\s*·\s*실측\)$/, (_, n) => `Collectors & Readiness Probes (${n} · Live)`],
    [/^(.+?)\s*\(사용\s*가능\)$/, (_, name) => `${name} (Available)`],
    [/^(.+?)\s*\(실측\)$/, (_, name) => `${translateKoToEn(name)} (Live)`],
    [/^(.+?)\s*\((\d+)건\)$/, (_, name, n) => `${translateKoToEn(name)} (${n})`],
    [/^\$([0-9.,]+)\s*\((\d+)회\)$/, (_, amt, n) => `$${amt} (${n} calls)`],
    [/^(\d+)회\s*·\s*\$([0-9.,]+)$/, (_, n, amt) => `${n} calls · $${amt}`],
    [/^(\d+)회\s*\(비활성\)$/, (_, n) => `${n} calls (Inactive)`],
    [/^(\d+)회$/, (_, n) => `${n} calls`],
    [/^(\d+)일$/, (_, n) => `${n}d`],
    [/^(\d+)년\s*\(([^)]+)\)$/, (_, n, code) => `${n}y (${code})`],
    [/^(\d+)단계$/, (_, n) => `Stage ${n}`],
    [/^(\d+)종$/, (_, n) => `${n}`],
    [/^(\d+)턴$/, (_, n) => `${n} turns`],
    [/^(\d+)\s*렌즈$/, (_, n) => `${n} lenses`],
    [/^(\d+)분\s*(\d+)초$/, (_, m, s) => `${m}m ${s}s`],
    [/^([0-9.]+)초$/, (_, s) => `${s}s`],
    [/^(\d+)개\s*\((\d+)그룹\)$/, (_, a, b) => `${a} (${b} groups)`],
    [/^\(유형별\s*(\d+)개\s*묶음\)$/, (_, n) => `(grouped by ${n} per type)`],
    [/^(\d+)개\s*묶음$/, (_, n) => `Group of ${n}`],
    [/^(\d{1,2}\/\d{1,2})\s+(\d{2}:\d{2}:\d{2})\s*\((\d+)(초|분|시간|일)\s*전\)$/, (_, d, t, n, u) => `${d} ${t} (${n}${u === "초" ? "s" : u === "분" ? "m" : u === "시간" ? "h" : "d"} ago)`],
    [/^SSE\s*확인\s*(\d{2}:\d{2}:\d{2})\s*\(방금\s*전\s*확인\)$/, (_, t) => `SSE checked ${t} (just now)`],
    [/^최신:\s*(.+)$/, (_, r) => `Latest: ${translateKoToEn(r)}`],
    [/^컨테이너\s*앱\s*작업:\s*운영\s*제어\s*루프\s*관측\s*완료$/, () => "Container App Job: Operations control-loop observation completed"],
    [/^(.+?):\s*Azure\s*리소스\s*인벤토리\s*관측$/, (_, id) => `${id}: Azure resource inventory observed`],
    [/^(.+?):\s*삭제\s*리소스\s*툼스톤\s*기록$/, (_, id) => `${id}: Deleted resource tombstone recorded`],
    [/^(.+?):\s*온톨로지\s*리소스\s*그래프\s*반영$/, (_, id) => `${id}: Reflected in ontology resource graph`],
    [/^(.+?):\s*콘솔\s*운영\s*설정\s*변경\s*기록$/, (_, id) => `${id}: Console settings change recorded`],
    [/^(.+?)의\s*가용성\s*상태가\s*'([^']+)'에서\s*'([^']+)'\s*상태로\s*관측되었습니다\.$/, (_, id, a, b) => `${id} availability changed from '${translateKoToEn(a)}' to '${translateKoToEn(b)}'.`],
    [/^(\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2}:\d{2})에\s*동시\s*관측된\s*상태\s*전이이나\s*이\s*사건과의\s*직접\s*인과\s*경로가\s*입증되지\s*않아\s*원인에서\s*분리했습니다\.$/, (_, m, d, t) => `Concurrent state transition at ${MONTHS_EN[Number(m)] || m} ${d} ${t} without a proven direct causal path; excluded from root cause.`],
    [/^기준\s*(\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2}:\d{2})(?:\s*\(KST\))?$/, (_, m, d, t) => `As of ${MONTHS_EN[Number(m)] || m} ${d} ${t} (KST)`],
    [/^단위:\s*개$/, () => "Unit: count"],
    [/^시간별\s*상태\s*·\s*감사\s*타임라인\s*\(최신\s*관측:\s*(\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2}:\d{2})\)$/, (_, m, d, t) => `Hourly State & Audit Timeline (Latest: ${MONTHS_EN[Number(m)] || m} ${d} ${t})`],
    [/^반복\s*운영\s*판단\s*([0-9.]+%)가\s*AI\s*호출\s*없이\s*규칙·정책\(T0\+T1\)으로\s*즉시\s*처리되었습니다$/, (_, p) => `${p} of repeatable decisions resolved deterministically (T0+T1) with zero AI calls`],
    [/^동기화\s*(\d{2}:\d{2}:\d{2})\s*KST$/, (_, t) => `Synced ${t} KST`],
    [/^RBAC\s*역할\s*할당$/, () => "RBAC Role Assignment"],
    [/^대화\s*#(\d+)$/, (_, n) => `Conversation #${n}`],
    [/^(\d+)시간마다\s*정각$/, (_, n) => `Every ${n}h (:00)`],
    [/^임베딩\s*사전\s*분류\s*#(\d+)$/, (_, n) => `Embedding pre-classification #${n}`],
    [/^고급\s*추론\s*분석\s*#(\d+)$/, (_, n) => `Deep reasoning analysis #${n}`],
    [/^제어\s*평면\s*\((\d+)\s*토큰\)$/, (_, n) => `Control plane (${n} tokens)`],
    [/^검증\s*(\d{2}:\d{2}:\d{2})\s*\(KST\)$/, (_, t) => `Verified ${t} (KST)`],
    [/^표시\s*(\d+)\s*\/\s*전체\s*(\d+)건$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^표시:\s*(\d+)\s*\/\s*(\d+)\s*executed$/, (_, a, b) => `Showing: ${a} / ${b} executed`],
    [/^결손\s*(\d+)건?$/, (_, n) => `${n} gaps`],
    [/^배치\s*(\d+)$/, (_, n) => `Batch ${n}`],
    [/^정족수\s*(\d+)$/, (_, n) => `Quorum ${n}`],
    [/^유입\s*리소스\s*\((\d+)\)$/, (_, n) => `Inbound resources (${n})`],
    [/^유출\s*리소스\s*\((\d+)\)$/, (_, n) => `Outbound resources (${n})`],
    [/^규칙\s*(\d+)종$/, (_, n) => `${n} rules`],
    [/^활성\s*탐지\s*(\d+)건$/, (_, n) => `${n} active detections`],
    [/^제어루프\s*측정\s*(\d+)건$/, (_, n) => `${n} control-loop measurements`],
    [/^측정\s*(\d+)건$/, (_, n) => `${n} measurements`],
    [/^전환\s*(\d+)건$/, (_, n) => `${n} transitions`],
    [/^전환\s*배치\s*(\d+)건$/, (_, n) => `${n} transition batches`],
    [/^벤치마크\s*(\d+\/\d+)$/, (_, r) => `Benchmark ${r}`],
    [/^실측\s*(\d+)건$/, (_, n) => `${n} live`],
    [/^평가표\s*(\d+)건$/, (_, n) => `${n} rubrics`],
    [/^위반\s*(\d+)건$/, (_, n) => `${n} violations`],
    [/^은퇴\s*(\d+)건$/, (_, n) => `${n} retirements`],
    [/^포스처\s*([0-9.]+%)$/, (_, p) => `Posture ${p}`],
    [/^관찰\s*모드\s*([0-9.]+%)$/, (_, p) => `Shadow mode ${p}`],
    [/^최근7일\s*(\d+)호출$/, (_, n) => `7d ${n} calls`],
    [/^참여\s*에이전트\s*(\d+)명$/, (_, n) => `${n} participating agent(s)`],
    [/^·\s*단독\s*관측\s*(\d+)건\s*포함$/, (_, n) => `· includes ${n} standalone observations`],
    [/^·\s*실DB\s*전체\s*([0-9,]+)인스턴스\s*\/\s*([0-9,]+)링크$/, (_, a, b) => `· Live DB ${a} instances / ${b} links`],
    [/^중심\s*(\d+)\s*\+\s*연결\s*리소스\s*(\d+)개$/, (_, a, b) => `Focus ${a} + ${b} linked resources`],
    [/^평가\s*(\d+)건$/, (_, n) => `${n} evaluated`],
    [/^준수\s*(\d+)건$/, (_, n) => `${n} compliant`],
    [/^보류\s*(\d+)건$/, (_, n) => `${n} held`],
    [/^임베딩\s*(\d+)$/, (_, n) => `Embeddings ${n}`],
    [/^추론\s*(\d+)$/, (_, n) => `Reasoning ${n}`],
    [/^관계\s*(\d+)건?$/, (_, n) => `${n} relations`],
    [/^보정\s*영수증\s*(\d+)건$/, (_, n) => `${n} calibration receipts`],
    [/^보관\s*아티팩트\s*(\d+)건$/, (_, n) => `${n} stored artifacts`],
    [/^설정\s*(\d+)$/, (_, n) => `Config ${n}`],
    [/^비용\s*(\d+)$/, (_, n) => `Cost ${n}`],
    [/^(\d+)건\s*기록$/, (_, n) => `${n} recorded`],
    [/^(\d+)건\s*통합$/, (_, n) => `${n} consolidated`],
    [/^(\d+)개\s*실측\s*규칙$/, (_, n) => `${n} live rules`],
    [/^30일\s*주요\s*위반·승인\s*요청\s*상위\s*항목$/, () => "Top 30d violations & approval requests"],
    [/^승격\s*준비\s*완료\s*(\d+\/\d+)\s*기능$/, (_, r) => `${r} capabilities ready for promotion`],
    [/^심사\s*차단\s*(\d+)기능$/, (_, n) => `${n} blocked in review`],
    [/^관측\s*리소스\s*그룹\s*분포\s*\((\d+)개\s*스코프\s*·\s*([0-9,]+)개\s*리소스\)$/, (_, s, r) => `Observed Resource Group Distribution (${s} scopes · ${r} resources)`],
    [/^전체\s*실측\s*스코프\s*\(([0-9,]+)건\)$/, (_, n) => `All Live Scopes (${n})`],
    [/^관측\s*리소스\s*([0-9,]+)개와\s*상태\s*전환\s*배치\s*([0-9,]+)건을\s*격리\s*경계\(([^)]+)\)에서\s*확인합니다\.$/, (_, r, b, s) => `Inspect ${r} observed resources and ${b} state-transition batches inside the isolated ${s} boundary.`],
    [/^관측\s*범위\s*([0-9,]+)건과\s*벤치마크\s*검증\s*([0-9,]+)건의\s*예측\s*정확도와\s*시간대\s*분포를\s*분석합니다\.$/, (_, o, b) => `Analyze forecast accuracy and hourly distribution across ${o} observations and ${b} benchmark checks.`],
    [/^예측\s*정확도\s*&\s*벤치마크\s*검증\s*곡선\s*\(실측\s*원장\s*·\s*([0-9,]+)건\)$/, (_, n) => `Forecast Accuracy & Benchmark Calibration Curve (Live Ledger · ${n})`],
    [/^온톨로지\s*리비전\s*(\d+)\s*실측\s*원장을\s*([^\s]+)\s*격리\s*경계에서\s*읽기\s*전용으로\s*검증합니다\.$/, (_, rev, b) => `Verify live ontology revision ${rev} in read-only mode inside the ${b} isolated boundary.`],
    [/^기준선\s*#(\d+)\s*보안·정책\s*상태\s*점검$/, (_, n) => `Baseline #${n} Security & Policy Check`],
    [/^기준선\s*#(\d+)\(리소스\s*([0-9,]+)개\)과\s*정책\s*규칙\s*(\d+)종\s*기준으로\s*변경\s*영향을\s*사전\s*점검합니다\.$/, (_, n, r, rules) => `Pre-verify change impact against baseline #${n} (${r} resources) and ${rules} policy rules.`],
    [/^규칙·AI\s*단계별\s*제어루프\s*측정\s*(\d+)건,\s*보정\s*영수증\s*(\d+)건\s*기준\s*참조\s*효율을\s*비교합니다\.$/, (_, m, c) => `Compare context efficiency across ${m} control-loop measurements and ${c} calibration receipts.`],
    [/^승인\s*대기\s*([0-9,]+)건?$/, (_, n) => `${n} pending approval`],
    [/^◀\s*마지막\s*기록\s*구간\s*보기\s*\(([^·]+)\s*·\s*([0-9,]+)건\)$/, (_, t, n) => `◀ View latest recorded window (${t.trim()} · ${n})`],
    [/^실시간\s*([0-9]+[smhd])\s*\(로컬\s*시각\):\s*누적\s*감사\s*([0-9,]+)건$/, (_, w, n) => `Live ${w} (local time): ${n} total audit records`],
    [/^준수\s*([0-9,]+)$/, (_, n) => `Compliant ${n}`],
    [/^승인\s*([0-9,]+)$/, (_, n) => `Approved ${n}`],
    [/^보류\s*([0-9,]+)$/, (_, n) => `Held ${n}`],
    [/^정책위반\s*([0-9,]+)$/, (_, n) => `Policy violations ${n}`],
    [/^WebGL\s*실시간\s*관제\s*흐름$/, () => "WebGL Live Telemetry Stream"],
    [/^(\d+)분\s*실측\s*이벤트\s*([0-9,]+)건$/, (_, m, n) => `${m}m live events: ${n}`],
    [/^실시간\s*SSE\s*핑\s*([0-9,]+)건$/, (_, n) => `${n} live SSE pings`],
    [/^Ctrl\+스크롤로\s*초·0\.1초\s*단위\s*세분화\s*확대$/, () => "Ctrl+scroll to zoom down to 0.1s resolution"],
    [/^점\s*클릭\s*시\s*상세\s*근거\s*열림$/, () => "Click any point to inspect evidence"],
    [/^요청\s*([0-9,]+)건?$/, (_, n) => `${n} requests`],
    [/^관찰\s*([0-9.]+%)$/, (_, p) => `Shadow ${p}`],
    [/^실행\s*([0-9.]+%)$/, (_, p) => `Executed ${p}`],
    [/^규칙\s*([0-9,]+)개$/, (_, n) => `${n} rules`],
    [/^감사\s*([0-9,]+)건$/, (_, n) => `${n} audit records`],
    [/^최근\s*(\d+)일\s*모델\s*호출\s*(\d+)회\s*\(임베딩\s*(\d+)\s*·\s*추론\s*(\d+)\)$/, (_, d, t, e, r) => `Last ${d}d ${t} model calls (Embeddings ${e} · Reasoning ${r})`],
    [/^최근\s*(\d+)일\s*모델\s*호출\s*(\d+)회,\s*대화\s*평가\s*턴\s*(\d+)건,\s*평가\s*원장\s*(\d+)건을\s*점검합니다\.$/, (_, d, m, t, l) => `Inspect ${m} model calls, ${t} evaluated turns, and ${l} evaluation records over the last ${d} days.`],
    [/^대상\s*유형\s*(\d+)$/, (_, n) => `${n} object types`],
    [/^([0-9,]+)인스턴스$/, (_, n) => `${n} instances`],
    [/^연결률\s*([0-9.]+%)$/, (_, p) => `${p} linked`],
    [/^의미\s*검증\s*전용$/, () => "Semantic validation only"],
    [/^중심\s*리소스:\s*(.+?)\s*\(([^)]+)\)\s*·\s*개별\s*리소스를\s*클릭해\s*상세\s*속성을\s*확인하고\s*더블클릭으로\s*중심을\s*이동하세요\.$/, (_, id, meta) => `Focus resource: ${id} (${translateKoToEn(meta)}) · Click a resource for details or double-click to refocus.`],
    [/^중심\s*리소스$/, () => "Focus resource"],
    [/^Source:\s*운영\s*이력\s*(\d+)건$/, (_, n) => `Source: ${n} operations history`],
    [/^경로\s*(.+)$/, (_, p) => `Route ${p}`],
    [/^연결\s*(Sub\s+[0-9a-f]+…)\s*\(실측\)$/, (_, s) => `Connected ${s} (Live)`],
    [/^코드\s*보안\s*스캔$/, () => "Code Security Scan"],
    [/^Azure\s*인벤토리\s*고속\s*동기화\s*완료\s*\(([^,]+),\s*관측\s*([0-9,]+)건\s*\/\s*누적\s*([0-9,]+)건\)$/, (_, mode, o, t) => `Azure fast inventory sync completed (${mode}, ${o} observed / ${t} total)`],
    [/^FOCUS\s*분석\s*실행\s*검증$/, () => "FOCUS Analysis Verification"],
    [/^(.+?):\s*Azure\s*인벤토리\s*고속\s*동기화$/, (_, k) => `${k}: Azure fast inventory sync`],
    [/^리소스\s*그룹:\s*(.+)$/, (_, r) => `Resource Group: ${translateKoToEn(r)}`],
    [/^현재\((\d{2}\/\d{2})\s+[월화수목금토일]\s+(\d{2}:\d{2})\)\s*기준\s*롤링\s*(\d+)일\((\d+)칸\)\s*·\s*우하단\s*마지막\s*칸이\s*현재\s*구간입니다\.$/, (_, dt, tm, d, cells) => `Rolling ${d}d (${cells} buckets) as of ${dt} ${tm} · Bottom-right cell is the current window.`],
    [/^현재\s*(\d{2}:\d{2})$/, (_, t) => `Now ${t}`],
    [/^현재\s*구간\s*(\d{2}:\d{2})$/, (_, t) => `Current window ${t}`],
    [/^주요\s*대상:\s*(.+)$/, (_, r) => `Top target: ${r}`],
    [/^(\d+)분\s*단위\((\d+)칸\)$/, (_, m, c) => `${m}m buckets (${c} cells)`],
    [/^활성\s*(\d+)칸$/, (_, n) => `${n} active cells`],
    [/^마지막\s*칸\s*현재\s*(.+)$/, (_, r) => `Latest bucket ${r}`],
    [/^-\s*위반\s*기준:\s*(.+)$/, (_, r) => `- Violation: ${r}`],
    [/^-\s*대상\s*리소스:\s*(.+)$/, (_, r) => `- Target resource: ${r}`],
    [/^\+\s*제안\s*조치:\s*(.+)$/, (_, r) => `+ Proposed action: ${translateKoToEn(r)}`],
    [/^\+\s*롤백\s*기준:\s*(.+)$/, (_, r) => `+ Rollback reference: ${r}`],
    [/^연결\s*(.+?)\s*\(Live\)$/, (_, s) => `Connected ${s} (Live)`],
    [/^([A-Za-z]+)\s+관할$/, (_, a) => `${a} owned`],
    [/^전담\s*영역\s*(\d+)종$/, (_, n) => `${n} owned scope(s)`],
    [/^전체\s*실측\s*스코프\s*\(([0-9,]+)\)$/, (_, n) => `All Live Scopes (${n})`],
    [/^Live:\s*실측\s*연결\s*\(([^)]+)\)$/, (_, s) => `Live: Connected (${s})`],
    [/^Live:\s*로컬\s*DB\s*실측\s*\(([^)]+)\)$/, (_, s) => `Live: Local DB (${s})`],
    [/^코드\s*보안\s*이슈\s*번들\s*\((\d+)건\)$/, (_, n) => `Code Security Issue Bundle (${n})`],
    [/^관측\s*리소스\s*([0-9,]+)개$/, (_, n) => `${n} observed resources`],
    [/^실측\s*주요\s*관측\s*항목\s*및\s*감사\s*드릴다운\s*\(([0-9,]+)\)$/, (_, n) => `Key Live Observations & Audit Drill-Down (${n})`],
    [/^상위\s*(\d+)\s*\/\s*(\d+)건\s*표시$/, (_, a, b) => `Showing top ${a} / ${b}`],
    [/^더보기\s*\(\+(\d+)건\)$/, (_, n) => `Show more (+${n})`],
    [/^\+(\d+)건\s*더\s*보기\s*\(남은\s*([0-9,]+)건\)$/, (_, a, b) => `Load +${a} more (${b} remaining)`],
    [/^(복원력|변경\s*안전|비용\s*거버넌스|보안)\s+(긴급|높음|보통|낮음)\s+장애\s*#(\d+)$/, (_, pil, sev, id) => `${translateKoToEn(pil)} ${translateKoToEn(sev)} Incident #${id}`],
    [/^최근\s*감지\s*·\s*(.+)$/, (_, rest) => `Latest detection · ${translateKoToEn(rest)}`],
    [/^(.+?):\s*(복원력|변경\s*안전|비용\s*거버넌스|보안)\s*영역에서\s*'([^']+)'\s*수준\s*장애가\s*'([^']+)'\s*상태로\s*추적\s*중입니다\s*\(기록\s*(\d+)건\)\.$/, (_, title, pil, sev, st, n) => `${translateKoToEn(title)}: ${translateKoToEn(sev)}-severity ${translateKoToEn(pil)} incident tracked as '${translateKoToEn(st)}' (${n} record${n === "1" ? "" : "s"}).`],
    [/^기준\s*([0-9,]+)건$/, (_, n) => `${n} controls`],
    [/^규칙\s*([0-9,]+)건\s*연계$/, (_, n) => `${n} linked rule(s)`],
    [/^표시\s*([0-9,]+)\s*\/\s*([0-9,]+)개\s*기준$/, (_, a, b) => `Showing ${a} / ${b} controls`],
    [/^표시\s*([0-9,]+)\s*\/\s*선택\s*분류\s*([0-9,]+)건$/, (_, a, b) => `Showing ${a} / ${b} in category`],
    [/^표시\s*([0-9,]+)[–-]([0-9,]+)\s*\/\s*전체\s*([0-9,]+)건$/, (_, a, b, c) => `Showing ${a}–${b} / ${c}`],
    [/^표시\s*([0-9,]+)\s*\/\s*전체\s*([0-9,]+)건\s*\(([^)]+)\)$/, (_, a, b, note) => `Showing ${a} / ${b} (${translateKoToEn(note)})`],
    [/^로드됨\s*([0-9,]+)\s*\/\s*전체\s*([0-9,]+)건\s*·\s*스크롤하면\s*자동으로\s*이어서\s*로드됩니다$/, (_, a, b) => `Loaded ${a} / ${b} · Scroll to load more automatically`],
    [/^에이전트\s*인터뷰\s*\((\d+)건\s*미식별\)$/, (_, n) => `Agent Interview (${n} unidentified)`],
    [/^자동\s*관측\s*(\d+)\s*·\s*반자동\s*(\d+)\s*·\s*조직\/수동\s*(\d+)\s*\|\s*인터뷰\s*완료\s*(\d+)\s*·\s*미식별\(인터뷰\s*필요\)\s*(\d+)$/, (_, a, b, c, d, e) => `Auto-observed ${a} · Semi-auto ${b} · Org/Manual ${c} | Interviewed ${d} · Unidentified (Interview needed) ${e}`],
    [/^(자동\s*관측|반자동\s*관측|수동\s*증적)\s*·\s*선택지\s*(\d+)개$/, (_, mode, n) => `${translateKoToEn(mode)} · ${n} options`],
    [/^힌트\s*(\d+)\s*·\s*quorum\s*(\d+)$/, (_, a, b) => `Hint ${a} · quorum ${b}`],
    [/^(ap|inv)\s+(\d+)\s+기준$/, (_, p, n) => `${p.toUpperCase()}-${n} control`],
    [/^v([0-9.]+)\s*·\s*(\d+)항목$/, (_, v, n) => `v${v} · ${n} items`],
    [/^은퇴\s*D-(\d+)$/, (_, n) => `Retirement D-${n}`],
    [/^연\s*\$([0-9,]+)$/, (_, n) => `$${n}/yr`],
    [/^감사일\(KST\)\s*(\d{4}-\d{2}-\d{2})$/, (_, d) => `Audit Date (KST) ${d}`],
    [/^현재\s*\((\d{2}:\d{2}\s*KST)\)$/, (_, t) => `Now (${t})`],
    [/^\((\d{1,2}\/\d{1,2}\s+\d{2}:\d{2}:\d{2})\s*·\s*(\d+)(초|분|시간|일)\s*전\s*이후\s*DB\s*신규\s*유입\s*없음\s*·\s*새\s*이벤트\s*발생\s*시\s*자동\s*갱신\)$/, (_, ts, n, u) => `(${ts} · No new DB events in the last ${n}${u === "초" ? "s" : u === "분" ? "m" : u === "시간" ? "h" : "d"} · Auto-updates on new events)`],
    [/^원본\s*케이스\s*ID:\s*(.+)$/, (_, id) => `Source case ID: ${id}`],
    [/^통합\s*방식:\s*([^\s·]+)\s*·\s*라이선스:\s*(.+)$/, (_, m, lic) => `Integration: ${m} · License: ${translateKoToEn(lic)}`],
    [/^사내\s*정책\s*(.+)$/, (_, p) => `Internal policy ${p}`],
    [/^(.+?)\s+취약\s*종속성\s*보안\s*취약점\s*\(([^)]+)\)$/, (_, pkg, meta) => `${pkg} vulnerable dependency (${meta})`],
    [/^탐지\s*규칙\s*카탈로그\s*·\s*(.+)$/, (_, rest) => `Detection Rule Catalog · ${translateKoToEn(rest)}`],
    [/^보안\s*규칙\s*전용\s*\(([0-9,]+)건\)$/, (_, n) => `Security Rules Only (${n})`],
    [/^수집\s*코퍼스\s*\(([0-9,]+)건\)$/, (_, n) => `Collected Corpus (${n})`],
    [/^구독\s*보안\s*가드\s*\((\d+)건\s*·\s*절대\s*잠금\s*(\d+)종\)$/, (_, a, b) => `Subscription Security Guard (${a} · ${b} locked)`],
    [/^전체\s*규칙\s*([0-9,]+)건\s*중\s*보안\s*규칙\s*([0-9,]+)건\s*\(([0-9.]+%)\)\s*·\s*감사일자\(KST\)\s*(\d{4}-\d{2}-\d{2})$/, (_, a, b, p, d) => `${b} of ${a} rules are security rules (${p}) · Audit Date (KST) ${d}`],
    [/^전체\s*([0-9,]+)건\s*중\s*([0-9.]+%)$/, (_, a, p) => `${p} of ${a} total`],
    [/^(.+?)\s*·\s*(\d+)문항$/, (_, name, n) => `${translateKoToEn(name)} · ${n} questions`],
    [/^리소스\s*유형:\s*전체\s*\((\d+)\)$/, (_, n) => `Resource Type: All (${n})`],
    [/^필러:\s*전체\s*\((\d+)대\)$/, (_, n) => `Pillar: All (${n})`],
    [/^정책\s*(\d+)종\s*·\s*런타임\s*(\d+)\s*CVE$/, (_, a, b) => `${a} policies · ${b} runtime CVEs`],
    [/^실측\s*([0-9,]+)\s*\/\s*([0-9,]+)\s*CVE$/, (_, a, b) => `Live ${a} / ${b} CVEs`],
    [/^정족수\s*quorum=(\d+)\s*·\s*(\d+)개\s*언어$/, (_, q, l) => `Quorum=${q} · ${l} languages`],
    [/^비용\s*파급:\s*(.+)$/, (_, v) => `Cost impact: ${v}`],
    [/^분류:\s*(.+?)\s*×$/, (_, c) => `Category: ${translateKoToEn(c)} ×`],
    [/^런타임\s*실측\s*CVE\s*\((\d+)\)$/, (_, n) => `Live Runtime CVEs (${n})`],
    [/^✓\s*저장됨\s*·\s*([^\s(]+)\s*\(([^)]+)\)$/, (_, t, v) => `✓ Saved · ${t} (${v})`],
    [/^✓\s*저장됨\s*·\s*(.+)$/, (_, t) => `✓ Saved · ${t}`],
    [/^✓\s*저장된\s*수신자:\s*(.+)$/, (_, v) => `✓ Saved recipient: ${v}`],
    [/^이메일\s*수신자가\s*저장되었습니다\s*\(([^)]+)\)\s*·\s*(.+)$/, (_, v, t) => `Email recipient saved (${v}) · ${t}`],
    [/^외부\s*연동\s*설정이\s*저장되었습니다\s*·\s*(.+)$/, (_, t) => `Integration settings saved · ${t}`],
    [/^일반\s*설정이\s*저장되었습니다\s*·\s*(.+)$/, (_, t) => `General settings saved · ${t}`],
    [/^AI\s*모델\s*선호가\s*저장되었습니다\s*·\s*(.+)$/, (_, t) => `AI model preferences saved · ${t}`],
    [/^자동\s*저장됨\s*·\s*(.+)$/, (_, t) => `Auto-saved · ${t}`],
    [/^(.+?)\s+자동\s*저장\s*완료\s*·\s*(.+)$/, (_, lbl, t) => `${translateKoToEn(lbl)} auto-saved · ${t}`],
    [/^예상\s*실행:\s*매일\s*(\d{1,2}:\d{2})\s*\(([^)]+)\)$/, (_, t, tz) => `Next run: Daily ${t} (${tz})`],
    [/^총괄\s*조정\s*\((\d+)\)$/, (_, n) => `Orchestration (${n})`],
    [/^진행\s*장애\s*(\d+)건?$/, (_, n) => `${n} active incidents`],
    [/^보안\s*이슈\s*(\d+)건?$/, (_, n) => `${n} security issues`],
    [/^자동\s*준수\s*(\d+)건?$/, (_, n) => `${n} auto-compliant`],
    [/^(\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2}(?::\d{2})?)$/, (_, m, d, t) => `${MONTHS_EN[Number(m)] || m} ${d} ${t}`],
    [/^웹\s*콘솔\s*·\s*운영\s*안내\s*\((\d{1,2})월\s*(\d{1,2})일\s*(\d{2}:\d{2})\)$/, (_, m, d, t) => `Web Console · Operations Guide (${MONTHS_EN[Number(m)] || m} ${d} ${t})`],
    [/^유효한\s*표준\s*시간대입니다\s*\(([^)]+)\)\.?$/, (_, tz) => `Valid IANA timezone (${tz}).`],
    [/^커버리지\s*([0-9.]+%?)$/, (_, pct) => `Coverage ${pct}`],
    [/^판테온\s*\((\d+)\)$/, (_, n) => `Pantheon (${n})`],
    [/^분석\s*([0-9,]+)건?$/, (_, n) => `Analyzed ${n}`],
    [/^보안\s*([0-9,]+)건?$/, (_, n) => `Security ${n}`],
    [/^상태\s*미수집\s*([0-9,]+)개?$/, (_, n) => `${n} status uncollected`],
    [/^개시\s*(\d+)(초|분|시간|일)\s*전$/, (_, n, u) => `Opened ${n}${u === "초" ? "s" : u === "분" ? "m" : u === "시간" ? "h" : "d"} ago`],
    [/^보안\s*이슈\s*(\d+)$/, (_, n) => `${n} security issues`],
    [/^진행\s*장애\s*(\d+)$/, (_, n) => `${n} active incidents`],
    [/^대기\s*(\d+)$/, (_, n) => `${n} pending`],
    [/^만료\s*(\d+)$/, (_, n) => `${n} expired`],
    [/^자동\s*준수\s*(\d+)$/, (_, n) => `${n} auto-compliant`],
    [/^결손\s*(\d+)$/, (_, n) => `${n} gaps`],
    [/^(\d+)\s*실행$/, (_, n) => `${n} executed`],
    [/^필수\s*잠금\s*(\d+)$/, (_, n) => `Required locked ${n}`],
    [/^선택\s*활성\s*(\d+)$/, (_, n) => `Optional active ${n}`],
    [/^비활성\s*(\d+)$/, (_, n) => `Inactive ${n}`],
    [/^심각도\s*(긴급|높음|보통|낮음)$/, (_, lv) => `Severity ${translateKoToEn(lv)}`],
    [/^검증\s*시각\s*(.+)$/, (_, t) => `Verified at ${t}`],
    [/^최근\s*갱신:\s*(.+)$/, (_, r) => `Updated: ${r}`],
    [/^최근\s*DB\s*유입\s*(.+)$/, (_, r) => `Latest DB ingest ${translateKoToEn(r)}`],
    [/^(\d+)시간\s*([0-9,]+)건$/, (_, h, c) => `${h}h ${c}`],
    [/^([0-9,]+)\s*\(링크\s*([0-9,]+)\)$/, (_, a, b) => `${a} (${b} links)`],
    [/^(\d+)\s*\(수신\s*#(\d+)\)$/, (_, a, b) => `${a} (received #${b})`],
    [/^심볼\s*(\d+)$/, (_, n) => `${n} symbols`],
    [/^콤보박스\s*(\d+)곳$/, (_, n) => `${n} comboboxes`],
    [/^(\d+)개\s*모듈$/, (_, n) => `${n} modules`],
    [/^(\d+)개\s*파일$/, (_, n) => `${n} files`],
    [/^표시:\s*(\d+)\s*\/\s*(\d+)건$/, (_, a, b) => `Showing: ${a} / ${b}`],
    [/^구독:\s*전체\s*Azure\s*구독\s*\((\d+)\)$/, (_, n) => `Subscription: All Azure Subscriptions (${n})`],
    [/^구독:\s*전체\s*연결\s*구독\s*\((\d+)\s*·\s*실DB\)$/, (_, n) => `Subscription: All connected (${n} · Live DB)`],
    [/^구독:\s*실측\s*구독\s*조회\s*중\.\.\.$/, () => "Subscription: Loading live subscriptions..."],
    [/^구독:\s*연결된\s*실측\s*구독\s*없음\s*\(미측정\)$/, () => "Subscription: No live subscription connected (not measured)"],
    [/^구독:\s*(.+)$/, (_, s) => `Subscription: ${translateKoToEn(s)}`],
    [/^범위:\s*구독\s*\(([^)]+)\)$/, (_, s) => `Scope: Subscription (${s})`],
    [/^범위:\s*리소스 그룹\s*\(([^)]+)\)$/, (_, s) => `Scope: Resource Group (${s})`],
    [/^범위:\s*리소스\s*\(([^)]+)\)$/, (_, s) => `Scope: Resource (${s})`],
    [/^범위:\s*(.+)$/, (_, s) => `Scope: ${translateKoToEn(s)}`],
    [/^수신 대상:\s*(.+?)\s*\(로그인 계정\)$/, (_, s) => `Recipient: ${s} (Signed-in account)`],
    [/^수신 대상:\s*(.+?)\s*\(직접 지정\)$/, (_, s) => `Recipient: ${s} (Custom)`],
    [/^수신 대상:\s*(.+)$/, (_, s) => `Recipient: ${translateKoToEn(s)}`],
    [/^하위 메뉴\s*(\d+)개$/, (_, n) => `${n} sub-items`],
    [/^전체\s*\((\d+)(?:건|개)?\)$/, (_, n) => `All (${n})`],
    [/^상태:\s*전체\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Status: All (${n})`],
    [/^상태:\s*(.+)$/, (_, s) => `Status: ${translateKoToEn(s)}`],
    [/^정상\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Healthy (${n})`],
    [/^미수집\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Uncollected (${n})`],
    [/^주의\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Warning (${n})`],
    [/^오류\s*\((\d+)(?:건|개)?\)$/, (_, n) => `Error (${n})`],
    [/^만료\s*(\d+)일\s*남음\s*\(임박\)$/, (_, d) => `Expires in ${d}d (soon)`],
    [/^만료\s*(\d+)일\s*남음$/, (_, d) => `Expires in ${d}d`],
    [/^(\d+)일\s*(\d+)시간$/, (_, d, h) => `${d}d ${h}h`],
    [/^(\d+)시간\s*(\d+)분$/, (_, h, m) => `${h}h ${m}m`],
    [/^최근\s*(\d+)시간$/, (_, n) => `Last ${n}h`],
    [/^최근\s*(\d+)일$/, (_, n) => `Last ${n}d`],
    [/^최근\s*(\d+)분$/, (_, n) => `Last ${n}m`],
    [/^최근\s*(\d+)초$/, (_, n) => `Last ${n}s`],
    [/^(\d+)초\s*전$/, (_, n) => `${n}s ago`],
    [/^(\d+)분\s*전$/, (_, n) => `${n}m ago`],
    [/^(\d+)시간\s*전$/, (_, n) => `${n}h ago`],
    [/^(\d+)일\s*전$/, (_, n) => `${n}d ago`],
    [/^매일\s*(\d{1,2}:\d{2})\s*\(UTC\)$/, (_, t) => `Daily ${t} (UTC)`],
    [/^평일\s*(\d{1,2}:\d{2})\s*\(UTC\)$/, (_, t) => `Weekdays ${t} (UTC)`],
    [/^리비전\s*#?(\d+)$/, (_, n) => `Revision ${n}`],
    [/^리전\s*(.+)$/, (_, r) => `Region ${translateKoToEn(r)}`],
    [/^(\d+)건\s*변경$/, (_, n) => `${n} changed`],
    [/^(\d+)건\s*활성$/, (_, n) => `${n} active`],
    [/^총\s*([0-9,]+)건$/, (_, n) => `Total ${n}`],
    [/^([0-9,]+)건$/, (_, n) => `${n}`],
    [/^([0-9,]+)개$/, (_, n) => `${n}`],
    [/^([0-9,]+)명$/, (_, n) => `${n}`],
    [/^최근\s*(\d+)초\s*SSE\s*([0-9,]+)건$/, (_, sec, n) => `Last ${sec}s SSE ${n}`],
    [/^최근\s*(\d+)초\s*SSE\s*0건\(연결\s*핑\s*정상\)$/, (_, sec) => `Last ${sec}s SSE 0 (ping Healthy)`],
    [/^실시간\s*연결됨\s*\(DB\s*응답\s*([0-9.]+ms)\s*·\s*([^)]+)\)$/, (_, lat, sz) => `Live connected (DB ${lat} · ${sz})`],
    // Dates, weekdays, Advisor posture tooltips, edge tooltips, live sync status
    [/^Forecast coverage heatmap\s*·\s*(월|화|수|목|금|토|일)\s+(\S+)$/, (_, d, h) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `Forecast coverage heatmap · ${m[d] || d} ${h}`;
    }],
    [/^Pin\s+(.+?)\s+to\s+top$/, (_, title) => `Pin ${translateKoToEn(title)} to top`],
    [/^클릭하여\s*상세\s*보기$/, () => "Click for details"],
    [/^클릭하여\s*계약\s*확인$/, () => "Click to view contract"],
    [/^(\d{1,2}\/\d{1,2})\s+(월|화|수|목|금|토|일)\s+(.+)$/, (_, md, d, rest) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${md} ${m[d] || d} ${translateKoToEn(rest)}`;
    }],
    [/^Rolling 7d \((\d+) buckets\) as of (\d{1,2}\/\d{1,2})\s+(월|화|수|목|금|토|일)\s+(.+)$/, (_, b, md, d, rest) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `Rolling 7d (${b} buckets) as of ${md} ${m[d] || d} ${translateKoToEn(rest)}`;
    }],
    [/^관측\s*(\d{1,2})월\s*(\d{1,2})일\s+([0-9:]+)$/, (_, mo, day, t) => {
      const ms = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
      return `Observed ${ms[Number(mo)] || mo} ${day} ${t}`;
    }],
    [/^(\d{1,2})월\s*(\d{1,2})일\s+([0-9:]+)(.*)$/, (_, mo, day, t, tail) => {
      const ms = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
      return `${ms[Number(mo)] || mo} ${day} ${t}${tail ? translateKoToEn(tail) : ""}`;
    }],
    [/^No anomalies\s*·\s*Observed\s*(\d{1,2})월\s*(\d{1,2})일\s+([0-9:]+)\s*\(([^)]+)\)$/, (_, mo, day, t, tail) => {
      const ms = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
      return `No anomalies · Observed ${ms[Number(mo)] || mo} ${day} ${t} (${tail})`;
    }],
    [/^SSE checked\s+([0-9:]+)\s*\(방금 전 확인\)$/, (_, t) => `SSE checked ${t} (checked just now)`],
    [/^Now\s*구간\s*([0-9:]+)$/, (_, t) => `Now window ${t}`],
    [/^종합\s*([0-9.]+%)$/, (_, p) => `Overall ${p}`],
    [/^활성\s*권장\s*([0-9,/]+)$/, (_, n) => `${n} active recommendations`],
    [/^서비스\s*은퇴\s*([0-9,]+)건$/, (_, n) => `${n} service retirement${n === "1" ? "" : "s"}`],
    [/^연\s*추정\s*절감\s*(.+)$/, (_, v) => `Est. annual savings ${v}`],
    [/^(.+?)\s+실측\s*포스처\s*점수\s*([0-9.]+%)$/, (_, p, s) => `${translateKoToEn(p)} live posture score ${s}`],
    [/^개선\s*권장\s*([0-9,]+)건$/, (_, n) => `${n} recommendation${n === "1" ? "" : "s"}`],
    [/^([0-9,]+)\/([0-9,]+)\s*준수\s*\(([0-9.]+%)\)$/, (_, a, b, p) => `${a}/${b} compliant (${p})`],
    [/^누적\s*감사\s*([0-9,]+)건$/, (_, n) => `${n} total audit records`],
    [/^Type:\s*(\S+)\s*\(검증된\s*방향성\s*엣지\)$/, (_, t) => `Type: ${t} (verified directed edge)`],
    [/^관계\s*경로:\s*(.+)$/, (_, rest) => `Relationship path: ${translateKoToEn(rest)}`],
    [/^조직\s*보고\s*경로:\s*(.+)$/, (_, rest) => `Org reporting line: ${rest}`],
    [/^(기준선|현재)\s*([0-9].+)$/, (_, lbl, val) => `${lbl === "기준선" ? "Baseline" : "Current"} ${translateKoToEn(val)}`],
    [/^(.+?):\s*미측정\s*항목을\s*0으로\s*대체하지\s*않습니다\.?$/, (_, prefix) => `${translateKoToEn(prefix)}: Unmeasured items are never substituted with 0.`],
    [/^모델\s+([^\s·]+)$/, (_, m) => `Model ${m}`],
    [/^입력\s*([0-9,]+)\s*\/\s*출력\s*([0-9,]+)\s*토큰$/, (_, i, o) => `In ${i} / Out ${o} tokens`],
    [/^Last\s*(\d+)s\s*SSE\s*0\s*\(연결\s*핑\s*정상\)$/, (_, s) => `Last ${s}s SSE 0 (ping Healthy)`],
    [/^Latest:\s*(.+)$/, (_, r) => `Latest: ${translateKoToEn(r)}`],
    [/^Workflow\s+(.+)$/, (_, r) => `Workflow ${translateKoToEn(r)}`],
    [/^누적\s*([0-9,]+)$/, (_, n) => `${n} total`],
    [/^(.+?)\s+작업\s*이력\s*보기$/, (_, a) => `View ${a} activity history`],
    [/^신호:\s*(.+)$/, (_, s) => `Signals: ${s}`],
    [/^수신\s*대상:\s*(.+)$/, (_, r) => `Recipient: ${translateKoToEn(r)}`],
    [/^(.+?)\s*\(Signed-in account\)$/, (_, a) => `${translateKoToEn(a)} (Signed-in account)`],
    [/^보고\s*연결:\s*(.+)$/, (_, r) => `Reporting link: ${r}`],
    [/^Selected cell:\s*(월|화|수|목|금|토|일)\s+(\S+):\s*(.+)$/, (_, d, h, rest) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `Selected cell: ${m[d] || d} ${h}: ${translateKoToEn(rest)}`;
    }],
    [/^(월|화|수|목|금|토|일)\s+(\d{1,2}\/\d{1,2})$/, (_, d, md) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${md}`;
    }],
    [/^(월|화|수|목|금|토|일)\s+(\d{2}h\+?|\+\d+h):\s*(.+)$/, (_, d, h, rest) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${h}: ${translateKoToEn(rest)}`;
    }],
    [/^▼\s*([0-9,]+)건\s*→\s*([0-9,]+)$/, (_, a, b) => `▼ ${a} → ${b}`],
    [/^(\d+)개\s*운영\s*분기$/, (_, n) => `${n} operating branches`],
    [/^안전장치\s*(\d+)\s*\/\s*(\d+)\s*항목\s*확인$/, (_, a, b) => `${a} / ${b} safeguards verified`],
    [/^활성\s*규칙\s*([0-9,]+)개$/, (_, n) => `${n} active rules`],
    [/^정책\s*([0-9,]+)개$/, (_, n) => `${n} policies`],
    [/^([0-9,]+)\s*정책$/, (_, n) => `${n} policies`],
    [/^대화\s*전달\s*([0-9,]+)건$/, (_, n) => `${n} chat deliveries`],
    [/^전달\s*#([0-9,]+)$/, (_, n) => `Delivery #${n}`],
    [/^([0-9,]+)건\s*롤백$/, (_, n) => `${n} rollbacks`],
    [/^표본\s*([0-9,]+)건\s*로드$/, (_, n) => `${n} samples loaded`],
    [/^표본\s*전체\s*([0-9,]+)$/, (_, n) => `Sample total ${n}`],
    [/^전체\s*([0-9,]+)개\s*통합$/, (_, n) => `All ${n} unified`],
    [/^전체\s*([0-9,]+)개\s*리소스$/, (_, n) => `All ${n} resources`],
    [/^표시\s*([0-9,]+)개\s*·\s*(\d+)-Hop\s*누적\s*([0-9,]+)개$/, (_, a, h, b) => `Showing ${a} · ${h}-Hop cumulative ${b}`],
    [/^표시\s*([0-9,]+)\s*\/\s*실측\s*전체\s*([0-9,]+)개\s*리소스$/, (_, a, b) => `Showing ${a} / ${b} live resources`],
    [/^표시\s*([0-9,]+)\s*\/\s*([0-9,]+)개\s*승격\s*후보$/, (_, a, b) => `Showing ${a} / ${b} promotion candidates`],
    [/^표시\s*([0-9,]+)\s*\/\s*Sample\s*([0-9,]+)건$/, (_, a, b) => `Showing ${a} / ${b} samples`],
    [/^↓\s*연결\s*관계:\s*(.+)$/, (_, r) => `↓ Relationship: ${translateKoToEn(r)}`],
    [/^실측\s*연결\s*경로\s*확인\s*\(([^)]+)\)$/, (_, h) => `Verified live path (${h})`],
    [/^SSE\s*확인\s*([0-9:]+)\s*\(방금\s*전\s*확인\)$/, (_, t) => `SSE checked ${t} (just now)`],
    [/^([0-9:]+)\s*\((\d+)(초|분|시간|일)\s*전\)$/, (_, t, n, u) => `${t} (${n}${u === "초" ? "s" : u === "분" ? "m" : u === "시간" ? "h" : "d"} ago)`],
    [/^분석\s*실행\s*이력\s*\((\d+)\)$/, (_, n) => `Analysis Runs (${n})`],
    [/^최적화\s*케이스\s*\((\d+)\)$/, (_, n) => `Optimization Cases (${n})`],
    [/^PostgreSQL\s+([^\s]+)\s+실측$/, (_, t) => `PostgreSQL ${t} live`],
    [/^PostgreSQL\s*실측\s*스코프$/, () => "PostgreSQL live scope"],
    [/^PostgreSQL\s*실측\s*커넥터\s*상태$/, () => "PostgreSQL live connector status"],
    [/^PostgreSQL\s*카탈로그\s*실측$/, () => "PostgreSQL catalog live"],
    [/^Azure\s*Resource\s*Graph\s*스냅샷\s*#(\d+)$/, (_, n) => `Azure Resource Graph snapshot #${n}`],
    [/^감지된\s*주의\s*항목\s*([0-9,]+)건$/, (_, n) => `${n} detected advisory items`],
    [/^모니터링\s*점검\s*완료율\s*([0-9.]+%)$/, (_, p) => `Monitoring check completion ${p}`],
    [/^자동\s*삭제\s*방지\s*보관\s*([0-9.]+%)$/, (_, p) => `Soft-delete retention ${p}`],
    [/^운영\s*이력\s*무결성\s*([0-9.]+%)$/, (_, p) => `Audit ledger integrity ${p}`],
    [/^전체\s*([0-9,]+)건\s*중\s*차지\s*비중$/, (_, n) => `Share of ${n} total`],
    [/^전체\s*([0-9,]+)건\s*중\s*관측\s*·\s*감시\s*비중입니다\.?$/, (_, n) => `Observe/shadow share out of ${n} total records.`],
    [/^PostgreSQL\s*운영\s*이력\s*실측\s*집계\s*\(전체\s*누적\s*([0-9,]+)건\)\.\s*클릭하면\s*전체\s*보기로\s*전환합니다\.?$/, (_, n) => `Live PostgreSQL audit ledger count (${n} total). Click to switch to full view.`],
    [/^포커스:\s*(.+)$/, (_, r) => `Focus: ${translateKoToEn(r)}`],
    [/^선택된\s*영역:\s*(.+?):\s*하단\s*세부\s*지표\s*및\s*비교표\s*행이\s*강조되었습니다\.?$/, (_, r) => `Selected vertical: ${translateKoToEn(r)} — detailed metrics and comparison row highlighted below.`],
    [/^관측\s*이벤트\s*([0-9,]+)건$/, (_, n) => `${n} observed events`],
    [/^구간\s*전체\s*([0-9,]+)건\s*\(자동\s*(\d+)\s*·\s*SRE\s*(\d+)\s*·\s*위험관문\s*(\d+)\s*·\s*승인\s*(\d+)\)$/, (_, t, a, b, c, d) => `Bucket total ${t} (Auto ${a} · SRE ${b} · Risk Gate ${c} · Approval ${d})`],
    [/^Azure\s*리소스\s*중\s*([0-9.]+%)\s*차지$/, (_, p) => `${p} of Azure resources`],
    [/^클릭\s*시\s*리소스\s*맵\s*필터$/, () => "Click to filter resource map"],
    [/^복원력\s*([0-9,]+)건$/, (_, n) => `Resilience ${n}`],
    [/^변경\s*([0-9,]+)건$/, (_, n) => `Change ${n}`],
    [/^비용\s*([0-9,]+)건$/, (_, n) => `Cost ${n}`],
    [/^미귀속\s*([0-9,]+)건$/, (_, n) => `Unattributed ${n}`],
    [/^T1\s*경량\s*([0-9,]+)토큰\s*\((\d+)회\)$/, (_, tok, n) => `T1 light ${tok} tokens (${n} calls)`],
    [/^T2\s*심층\s*([0-9,]+)토큰\s*\((\d+)회\)$/, (_, tok, n) => `T2 deep ${tok} tokens (${n} calls)`],
    [/^추정\s*비용\s*(.+)$/, (_, c) => `Est. cost ${c}`],
    [/^AI\s*호출\s*([0-9,]+)건$/, (_, n) => `${n} AI calls`],
    [/^AI\s*호출\s*현황$/, () => "AI call status"],
    [/^Copy\s+(.+)\s+code$/, (_, inner) => `Copy ${translateKoToEn(inner)} code`],
    [/^Open\s+2\.\s*AI\s*모델\s*라우팅\s*·\s*예산\s*설정$/, () => "2. Open AI model routing & budget settings"],
    [/^(\d+)d\s*실측\s*집계$/, (_, d) => `${d}d live aggregate`],
    [/^1\.\s*상태\s*미수집\s*([0-9,]+)개\s*리소스만\s*필터링해\s*원인\s*확인$/, (_, n) => `1. Filter ${n} uncollected-state resources to inspect root cause`],
    [/^전체\s*장애\s*([0-9,]+)건\s*중\s*진행\s*([0-9,]+)건,\s*규칙\s*위반\s*([0-9,]+)건이\s*기록되었습니다\.?$/, (_, a, b, c) => `${b} active out of ${a} total incidents, with ${c} rule violations recorded.`],
    [/^(\d+)일\s*주요\s*위반·승인\s*요청\s*상위\s*항목$/, (_, d) => `Top ${d}d violations & approval requests`],
    [/^(\d+)일\s*규칙별\s*탐지\s*vs\s*위반·승인\s*요청$/, (_, d) => `${d}d detections vs violations & approvals by rule`],
    [/^([A-Za-z]+)\s+([0-9,]+)\s*\/\s*전체\s*([0-9,]+)건\s*\(([^)]+)\)$/, (_, k, a, b, inner) => `${k} ${a} / ${b} total (${translateKoToEn(inner)})`],
    [/^(.+?)\s+평가\s*([0-9,]+)건\s*중\s*위반·승인\s*([0-9,]+)건$/, (_, k, a, b) => `${b} violations/approvals out of ${a} ${translateKoToEn(k)} evaluations`],
    [/^◀\s*마지막\s*기록\s*구간\s*보기\s*\(([^)]+)\)$/, (_, meta) => `◀ Jump to latest recorded window (${translateKoToEn(meta)})`],
    [/^Lens:\s*(.+)$/, (_, l) => `Lens: ${translateKoToEn(l)}`],
    [/^-\s*(.+?)\s*\(기존\s*기준\s*유지\)$/, (_, name) => `- ${translateKoToEn(name)} (keep current baseline)`],
    [/^\+\s*(.+?)\s*→\s*(.+?)\s*\(모의\s*실행\s*검토\s*초안\)$/, (_, name, val) => `+ ${translateKoToEn(name)} → ${translateKoToEn(val)} (Shadow review draft)`],
    [/^규칙\s*준수\s*([0-9,]+)건$/, (_, n) => `${n} compliant`],
    [/^비용\s*([0-9,]+)$/, (_, n) => `Cost ${n}`],
    [/^(월|화|수|목|금|토|일)\s+(오늘|어제)\s+(\d{1,2}\/\d{1,2})$/, (_, d, rel, md) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${rel === "오늘" ? "Today" : "Yesterday"} ${md}`;
    }],
    [/^(월|화|수|목|금|토|일)\s+(\d{1,2}\/\d{1,2})\s+(\d{2})시\s*에이전트\s*활동$/, (_, d, md, h) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${md} ${h}:00 Agent Activity`;
    }],
    [/^(월|화|수|목|금|토|일)\s+(\d{1,2}\/\d{1,2})\s+(\d{2})시\s*구간\s*\(KST\):\s*실측\s*([0-9,]+)건\s*\(([^)]+)\)$/, (_, d, md, h, n, note) => {
      const m = { 월: "Mon", 화: "Tue", 수: "Wed", 목: "Thu", 금: "Fri", 토: "Sat", 일: "Sun" };
      return `${m[d] || d} ${md} ${h}:00 window (KST): ${n} live events (${translateKoToEn(note)})`;
    }],
    [/^해당\s*(\d+)시간\s*구간에\s*기록된\s*에이전트\s*이벤트\s*없음$/, (_, h) => `no agent events recorded in this ${h}h window`],
    [/^전담\s*영역:\s*(.+)$/, (_, r) => `Owns: ${translateKoToEn(r)}`],
    [/^실DB\s*전체\s*([0-9,]+)인스턴스$/, (_, n) => `Live DB ${n} instances`],
    [/^(.+?)\s+대상에서\s+'([^']+)'\s+규칙과\s+관련해\s+(.+?)\s+작업이\s+정책\s+심의\s+엔진에\s+의해\s+기록되었습니다\.\s*\(([^)]+)\)$/, (_, t, rule, act, meta) => `Policy review engine recorded ${translateKoToEn(act)} for rule '${rule}' on ${t} (${translateKoToEn(meta)}).`],
    [/^운영\s*활동\s*기록$/, () => "operations activity"],
    [/^심각도\s*(긴급|높음|보통|낮음)$/, (_, lv) => `Severity ${translateKoToEn(lv)}`],
    [/^시간별\s*상태\s*·\s*감사\s*타임라인\s*\(최신\s*관측:\s*([^)]+)\)$/, (_, ts) => `Hourly Status & Audit Timeline (Latest: ${translateKoToEn(ts)})`],
    [/^(.+?)\s+기준\s*1~3홉\s*실측$/, (_, scope) => `Live 1–3 hop scope from ${scope}`],
    [/^리소스\s*그룹\s*'([^']+)'\s*변경\s*시\s*1~3홉\s*파급\s*영향\s*분석\s*대상입니다\.?$/, (_, rg) => `1–3 hop blast-radius analysis target when modifying resource group '${rg}'.`],
    [/^관찰\s*기간\s*미달\s*\(([0-9.]+)\/(\d+)일\),\s*검토\s*표본\s*부족\s*\((\d+)\/(\d+)건\)$/, (_, a, b, c, d) => `Observation period unmet (${a}/${b}d), insufficient review samples (${c}/${d})`],
    [/^Safely held in observe-only mode due to unmet criteria \((.+)\)\.?$/, (_, inner) => {
      const fixed = inner
        .replace(/관찰\s*기간\s*미달\s*\(([0-9.]+)\/(\d+)일\)/g, "observation period unmet ($1/$2d)")
        .replace(/검토\s*표본\s*부족\s*\((\d+)\/(\d+)건\)/g, "insufficient review samples ($1/$2)")
        .replace(/운영자\s*검토\s*판정\s*없음/g, "no operator review verdict");
      return `Safely held in observe-only mode due to unmet criteria (${fixed}).`;
    }],
    [/^Before modifying (.+?), all 7 safeguards \([^)]+\) and Approval Queue verification are required\.?$/, (_, target) => `Before modifying ${target}, all 7 safeguards (stop condition, tested rollback, blast radius, dry-run, lock, idempotency key, two-phase audit) and Approval Queue verification are required.`],
    [/^Handling ([0-9.]+%) of total Pantheon activity \(([^)]+)\)\.\s*(.+)$/, (_, pct, cnt, rest) => `Handling ${pct} of total Pantheon activity (${cnt}). ${translateKoToEn(rest)}`],
    [/^Live coverage for (.+?): (.+?) latest (\d{1,2})월 (\d{1,2})일 ([0-9:]+)\s*·\s*(.+)$/, (_, head, mid, mo, day, t, tail) => {
      const ms = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
      return `Live coverage for ${head}: ${mid} latest ${ms[Number(mo)] || mo} ${day} ${t} · ${translateKoToEn(tail)}`;
    }],
    [/^DB\s*응답\s*(\d+)ms$/, (_, n) => `DB latency ${n}ms`],
    [/^보존 정책\s*(\d+)건$/, (_, n) => `${n} retention policies`],
    [/^AI 모델 호출\s*([0-9,]+)건$/, (_, n) => `${n} AI model calls`],
    [/^LLM 호출\s*([0-9,]+)건$/, (_, n) => `${n} LLM calls`],
    [/^감사 기록\s*([0-9,]+)건$/, (_, n) => `${n} audit records`],
    [/^메모\s*([0-9,]+)건$/, (_, n) => `${n} memories`],
    [/^보존\s*([0-9,]+)건$/, (_, n) => `${n} policies`],
    [/^브리핑\s*([0-9,]+)건$/, (_, n) => `${n} briefings`],
    [/^수집기\s*([0-9,]+)건$/, (_, n) => `${n} collectors`],
    [/^미수집\s*([0-9,]+)건$/, (_, n) => `${n} uncollected`],
    [/^정책 항목\s*([0-9,]+)건$/, (_, n) => `${n} policy items`],
    [/^연결\s*([0-9,]+)건$/, (_, n) => `${n} linked`],
    [/^대기\s*([0-9,]+)건$/, (_, n) => `${n} pending`],
    [/^충분\s*(\d+)\s*·\s*단일\s*(\d+)\s*·\s*미배정\s*(\d+)$/, (_, a, b, c) => `Covered ${a} · Single ${b} · Unassigned ${c}`],
    [/^저장된 메모:\s*(.+)$/, (_, s) => `Saved memories: ${translateKoToEn(s)}`],
    [/^표시 언어가\s*(.+?)(?:으로|로)\s*브라우저에 저장되었습니다\.?$/, (_, l) => `Display language saved to this browser as ${l}.`],
    [/^표시 언어가\s*(.+?)(?:으로|로)\s*선택되었습니다\.?$/, (_, l) => `Display language set to ${l}.`],
    [/^화면 테마가\s*(다크|라이트)\s*모드로 즉시 적용되었습니다\.?$/, (_, m) => `Theme switched to ${m === "다크" ? "Dark" : "Light"} mode.`],
    [/^테마가\s*(다크|라이트)\s*모드로 즉시 적용되었습니다\.?$/, (_, m) => `Theme switched to ${m === "다크" ? "Dark" : "Light"} mode.`],
    [/^모션 축소가\s*(활성화|해제)되어 이 브라우저에 즉시 적용되었습니다\.?$/, (_, m) => `Reduced motion ${m === "활성화" ? "enabled" : "disabled"} for this browser.`],
    [/^저장되지 않은\s*(.*?)\s*변경\s*(\d+)건이 있습니다\.?$/, (_, area, n) => `${n} unsaved ${area ? translateKoToEn(area) + " " : ""}change(s).`],
    [/^제목:\s*(.+)$/, (_, s) => `Subject: ${translateKoToEn(s)}`],
    [/^근거:\s*(.+)$/, (_, s) => `Evidence: ${translateKoToEn(s)}`],
    [/^원인:\s*(.+)$/, (_, s) => `Cause: ${translateKoToEn(s)}`],
    [/^대상:\s*(.+)$/, (_, s) => `Target: ${translateKoToEn(s)}`],
    [/^출처:\s*(.+)$/, (_, s) => `Source: ${translateKoToEn(s)}`],
    [/^실측 연결됨$/, () => "Live connected"],
    [/^PostgreSQL 실측$/, () => "PostgreSQL live"],
    [/^실시간 연결됨\s*\(([^)]+)\)$/, (_, meta) => `Live connected (${translateKoToEn(meta)})`],
    [/^실시간 연결됨$/, () => "Live connected"],
    [/^실측\s*\(([^)]+)\)$/, (_, meta) => `Measured (${translateKoToEn(meta)})`],
    [/^미측정\s*\(([^)]+)\)$/, (_, meta) => `Not measured (${translateKoToEn(meta)})`],
    [/^Live\s*·\s*미측정\s*\(([^)]+)\)$/, (_, meta) => `Live · Not measured (${translateKoToEn(meta)})`],
    [/^Azure\s*리소스\s*([0-9,]+)개$/, (_, n) => `${n} Azure resources`],
    [/^Azure\s*리소스\s*미측정$/, () => "Azure resources not measured"],
    [/^HTTP\s*(\d{3})\s*·\s*실측\s*데이터\s*미측정$/, (_, code) => `HTTP ${code} · Live data not measured`],
    [/^인증\s*필요\s*\(HTTP\s*(\d{3})\)$/, (_, code) => `Auth required (HTTP ${code})`],
    [/^실측\s*원장\(([^)]+)\):\s*(.+)$/, (_, win, rest) => `Live ledger (${win}): ${translateKoToEn(rest)}`],
    [/^실측\s*주요\s*관측\s*항목\s*및\s*감사\s*드릴다운\s*\(([^)]+)\)$/, (_, st) => `Key Live Observations & Audit Drill-Down (${translateKoToEn(st)})`],
    [/^\+(\d+)(?:건|개)\s*더\s*보기\s*\(남은\s*([0-9,]+)(?:건|개)\)$/, (_, a, b) => `Show +${a} more (${b} remaining)`],
    [/^(.+?)\s+갱신$/, (_, age) => `Updated ${translateKoToEn(age)}`],
    // Chat engine & shared dynamic patterns
    [/^참고\s*출처\s*([0-9,]+)건$/, (_, n) => `${n} reference${n === "1" ? "" : "s"}`],
    [/^([0-9,]+)단계\s*기록됨$/, (_, n) => `${n} step${n === "1" ? "" : "s"} recorded`],
    [/^([0-9,]+)단계\s*기록됨\s*·\s*실패\s*([0-9,]+)$/, (_, n, f) => `${n} steps recorded · ${f} failed`],
    [/^응답\s*연결\s*오류\s*·\s*기록된\s*단계\s*([0-9,]+)개$/, (_, n) => `Connection error · ${n} steps recorded`],
    [/^중단됨\s*·\s*기록된\s*단계\s*([0-9,]+)개$/, (_, n) => `Stopped · ${n} steps recorded`],
    [/^([0-9,]+)단계\s*중\s*([0-9,]+)단계\s*완료$/, (_, tot, done) => `${done} of ${tot} steps completed`],
    [/^([0-9,]+)단계\s*완료\s*·\s*전체\s*단계\s*수\s*알\s*수\s*없음$/, (_, done) => `${done} steps completed · total unknown`],
    [/^조회\s*([0-9,]+)건$/, (_, n) => `${n} quer${n === "1" ? "y" : "ies"}`],
    [/^인용\s*출처\s*([0-9,]+)건$/, (_, n) => `${n} cited source${n === "1" ? "" : "s"}`],
    [/^인용\s*([0-9,]+)건$/, (_, n) => `${n} citation${n === "1" ? "" : "s"}`],
    [/^인용\s*([0-9,]+)$/, (_, n) => `Citation ${n}`],
    [/^출처\s*([0-9,]+)$/, (_, n) => `Source ${n}`],
    [/^주장\s*([0-9,]+)$/, (_, n) => `Claim ${n}`],
    [/^검사\s*([0-9,]+)\/([0-9,]+)$/, (_, d, t) => `Checks ${d}/${t}`],
    [/^([0-9,]+)행$/, (_, n) => `${n} row${n === "1" ? "" : "s"}`],
    [/^([0-9,]+)자$/, (_, n) => `${n} chars`],
    [/^추정\s*입력\s*~([0-9,]+)$/, (_, n) => `Est. input ~${n}`],
    [/^입력\s*([0-9,]+)\s*·\s*출력\s*([0-9,]+)$/, (_, i, o) => `In ${i} · Out ${o}`],
    [/^의도:\s*(.+)$/, (_, v) => `Intent: ${translateKoToEn(v)}`],
    [/^티어:\s*(.+)$/, (_, v) => `Tier: ${translateKoToEn(v)}`],
    [/^모드:\s*(.+)$/, (_, v) => `Mode: ${translateKoToEn(v)}`],
    [/^키워드:\s*(.+)$/, (_, v) => `Keywords: ${v}`],
    [/^참고\s*출처\s*([0-9,]+)\s*보기$/, (_, n) => `View reference ${n}`],
    [/^추정\s*~([0-9,]+)\s*토큰$/, (_, n) => `Est. ~${n} tokens`],
    [/^이전\s*대화\s*([0-9,]+)턴$/, (_, n) => `${n} prior turn${n === "1" ? "" : "s"}`],
    [/^(.+?)\s*코드\s*복사$/, (_, lbl) => `Copy ${lbl} code`],
    [/^이\s*출처를\s*인용한\s*답변\s*문장\s*\(([0-9,]+)\)$/, (_, n) => `Answer sentences citing this source (${n})`],
    [/^기록된\s*소요의\s*([0-9.]+)%$/, (_, p) => `${p}% of recorded duration`],
    [/^기록된\s*소요의\s*([0-9.]+)%\s*·\s*기록\s*순서\s*기준\s*배치\(시작\s*시각\s*미측정\)$/, (_, p) => `${p}% of recorded duration · ordered by trace sequence (start time not measured)`],
    [/^([0-9,]+)개\s*표준\s*리소스\s*유형\s*·\s*([0-9,]+)개\s*구독$/, (_, a, b) => `${a} standard resource types · ${b} subscriptions`],
    [/^기술\s*상세\s*\((\d+)개\s*항목\)$/, (_, n) => `Technical details (${n} items)`],
    [/^(.+?)에\s*갱신되었습니다$/, (_, age) => `Updated ${translateKoToEn(age)}`],
    [/^새\s*기록\s*\+([0-9,]+)건$/, (_, n) => `New records +${n}`],
    [/^승인\s*대기\s*([0-9,—-]+)건$/, (_, n) => `${n} pending approval`],
    [/^관측\s*리소스\s*([0-9,—-]+)개$/, (_, n) => `${n} observed resources`],
    [/^최근\s*관측:\s*(.+)$/, (_, target) => `Latest observation: ${translateKoToEn(target)}`],
    [/^원장\s*#([0-9,]+)$/, (_, n) => `Ledger #${n}`],
    [/^DB\s*응답\s*(.+)$/, (_, lat) => `DB latency ${lat}`],
    [/^실시간\s*새\s*이벤트\s*감지:\s*(.+)$/, (_, rest) => `New live event: ${translateKoToEn(rest)}`],
    [/^(.+?)\s+대상\s*7대\s*안전장치\s*사전\s*검증\s*및\s*IaC\s*Fix\s*PR\s*초안을\s*생성하고\s*있습니다\s*\(실제\s*리소스\s*미변경\)…$/, (_, t) => `Running 7-safeguard dry-run and drafting IaC Fix PR for ${t} (no live resource changes)…`],
    [/^([가-힣][가-힣\s/·-]{0,24})\s*\(([A-Za-z][A-Za-z0-9\s./+-]{1,36})\)$/, (_, _ko, en) => en],
  ];

  // Domain-registered dictionaries and regex rules (loaded safely regardless of script order).
  const DOMAIN_CATALOG_MAP = new Map();
  const DOMAIN_RULES = [];

  // Cache for translated strings (bounded to avoid unbounded memory growth).
  const TRANSLATION_CACHE = new Map();
  const MAX_CACHE_ENTRIES = 12000;

  function cacheSet(k, v) {
    if (TRANSLATION_CACHE.size >= MAX_CACHE_ENTRIES) {
      TRANSLATION_CACHE.clear();
    }
    TRANSLATION_CACHE.set(k, v);
    return v;
  }

  function lookupExact(norm) {
    if (DOMAIN_CATALOG_MAP.has(norm)) {
      return DOMAIN_CATALOG_MAP.get(norm);
    }
    const ext = window.__FDAI_I18N_CATALOG__;
    if (ext && Object.prototype.hasOwnProperty.call(ext, norm)) {
      return ext[norm];
    }
    return EXACT_MAP.get(norm);
  }

  function preserveEdgeSpace(orig, translated) {
    const lead = (orig.match(/^\s*/) || [""])[0];
    const trail = (orig.match(/\s*$/) || [""])[0];
    return `${lead}${translated}${trail}`;
  }

  function translateSegment(seg) {
    const norm = seg.replace(/\s+/g, " ").trim();
    if (!norm || !KO_RE.test(norm)) return seg;
    if (TRANSLATION_CACHE.has(norm)) {
      return preserveEdgeSpace(seg, TRANSLATION_CACHE.get(norm));
    }

    const exact = lookupExact(norm);
    if (exact !== undefined) {
      return preserveEdgeSpace(seg, cacheSet(norm, exact));
    }

    for (let i = 0; i < DOMAIN_RULES.length; i += 1) {
      const [re, fn] = DOMAIN_RULES[i];
      const m = norm.match(re);
      if (m) {
        let res = fn(...m);
        if (res && res !== norm) {
          if (KO_RE.test(res)) {
            const refined = translateSegment(res);
            if (refined && refined !== res) res = refined;
          }
          return preserveEdgeSpace(seg, cacheSet(norm, res));
        }
      }
    }

    for (let i = 0; i < PATTERN_RULES.length; i += 1) {
      const [re, fn] = PATTERN_RULES[i];
      const m = norm.match(re);
      if (m) {
        const res = fn(...m);
        if (res && res !== norm) {
          return preserveEdgeSpace(seg, cacheSet(norm, res));
        }
      }
    }

    // Prioritize exact-label "A: B" before middle-dot splitting so labels containing " · " stay intact.
    const exactColonIdx = norm.indexOf(": ");
    if (exactColonIdx > 0 && !norm.includes("://")) {
      const lhs = norm.slice(0, exactColonIdx).trim();
      const rhs = norm.slice(exactColonIdx + 2).trim();
      if (lhs && rhs && lookupExact(lhs) !== undefined) {
        const lhsTr = lookupExact(lhs);
        const rhsTr = translateSegment(rhs).trim();
        return preserveEdgeSpace(seg, cacheSet(norm, `${lhsTr}: ${rhsTr}`));
      }
    }

    // Strip stray leading/trailing middle-dot separators when translating fragments
    if (norm.startsWith("· ")) {
      const rest = norm.slice(2).trim();
      const restTr = translateSegment(rest).trim();
      if (restTr !== rest) {
        return preserveEdgeSpace(seg, cacheSet(norm, `· ${restTr}`));
      }
    }
    if (norm.endsWith(" ·")) {
      const base = norm.slice(0, -2).trim();
      const baseTr = translateSegment(base).trim();
      if (baseTr !== base) {
        return preserveEdgeSpace(seg, cacheSet(norm, `${baseTr} ·`));
      }
    }

    // Split compound middle-dot or arrow badges/subtitles: "A · B · C" or "A →"
    if (norm.endsWith("→")) {
      const base = norm.slice(0, -1).trim();
      const baseTr = translateSegment(base).trim();
      if (baseTr !== base && !KO_RE.test(baseTr)) {
        return preserveEdgeSpace(seg, cacheSet(norm, `${baseTr} →`));
      }
    }
    if (norm.includes(" | ")) {
      const parts = norm.split(" | ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" | ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" → ")) {
      const parts = norm.split(" → ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" → ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" ↔ ")) {
      const parts = norm.split(" ↔ ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" ↔ ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" — ")) {
      const parts = norm.split(" — ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" — ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" · ")) {
      const parts = norm.split(" · ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" · ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    if (norm.includes(" / ")) {
      const parts = norm.split(" / ");
      const mapped = parts.map((p) => translateSegment(p).trim()).filter(Boolean);
      const joined = mapped.join(" / ");
      if (joined !== norm) {
        return preserveEdgeSpace(seg, cacheSet(norm, joined));
      }
    }
    // Split label: value pairs such as "사람 확인 필요: 미측정" (avoid URLs)
    const colonIdx = norm.indexOf(": ");
    if (colonIdx > 0 && !norm.includes("://")) {
      const lhs = norm.slice(0, colonIdx).trim();
      const rhs = norm.slice(colonIdx + 2).trim();
      if (lhs && rhs) {
        const lhsTr = translateSegment(lhs).trim();
        const rhsTr = translateSegment(rhs).trim();
        if (lhsTr !== lhs || rhsTr !== rhs) {
          const combined = `${lhsTr}: ${rhsTr}`;
          return preserveEdgeSpace(seg, cacheSet(norm, combined));
        }
      }
    }
    // Translate "Prefix (Inner)" when both segments resolve cleanly without leftover Korean.
    const parenMatch = norm.match(/^(.+?)\s*\(([^()]+)\)$/);
    if (parenMatch) {
      const head = parenMatch[1].trim();
      const inner = parenMatch[2].trim();
      const headTr = translateSegment(head).trim();
      const innerTr = translateSegment(inner).trim();
      if ((headTr !== head || innerTr !== inner) && !KO_RE.test(headTr) && !KO_RE.test(innerTr)) {
        return preserveEdgeSpace(seg, cacheSet(norm, `${headTr} (${innerTr})`));
      }
    }

    // Never perform partial-word substitution that creates broken mixed Korean-English text.
    return seg;
  }

  function translateKoToEn(raw) {
    const s = String(raw ?? "");
    if (!s || !KO_RE.test(s)) return s;
    const norm = s.replace(/\s+/g, " ").trim();
    const exact = lookupExact(norm);
    if (exact !== undefined) {
      return preserveEdgeSpace(s, exact);
    }
    return translateSegment(s);
  }

  function readStoredLang() {
    try {
      const parsed = JSON.parse(localStorage.getItem(BROWSER_PREFS_KEY) || "{}");
      if (parsed && (parsed.lang === "en" || parsed.lang === "ko")) {
        return parsed.lang;
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-console-i18n", _e); }
    const docLang = String(document.documentElement.lang || "ko").trim().toLowerCase();
    return docLang === "en" || docLang.startsWith("en-") ? "en" : "ko";
  }

  const origTextMap = new WeakMap();
  const origAttrMap = new WeakMap();
  let origDocTitle = "";
  let currentLang = readStoredLang();
  let isApplying = false;
  let observer = null;
  let pendingRoots = new Set();
  let flushScheduled = false;

  const SKIP_TAGS = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEXTAREA", "PRE"]);

  function shouldSkipTextNode(node) {
    const parent = node.parentElement;
    if (!parent) return true;
    if (SKIP_TAGS.has(parent.tagName)) return true;
    if (parent.closest("[data-i18n-skip], pre, .cs-code-pre, .ed-hl, .sl-url-code")) {
      return true;
    }
    // Skip inline <code> unless it holds Korean operator prose (e.g., drawer-tech-row values).
    if (parent.tagName === "CODE" && !KO_RE.test(node.nodeValue || "") && !origTextMap.has(node)) {
      return true;
    }
    // Preserve language selector option names ("한국어" / "English") as endonyms.
    if (parent.tagName === "OPTION" && parent.parentElement?.id === "slLocaleSelect") {
      return true;
    }
    if (parent.hasAttribute("data-so-locale") || parent.hasAttribute("data-so-live-lang")) {
      return true;
    }
    return false;
  }

  function applyTextNode(node, lang) {
    if (shouldSkipTextNode(node)) return;
    const parent = node.parentElement;
    const explicitEn = parent && parent.childElementCount === 0 ? parent.getAttribute("data-i18n-en") : null;
    const explicitKo = parent && parent.childElementCount === 0 ? parent.getAttribute("data-i18n-ko") : null;
    const cur = node.nodeValue || "";
    if (!cur.trim()) return;

    if (lang === "en") {
      if (explicitEn) {
        if (!origTextMap.has(node)) {
          origTextMap.set(node, explicitKo || cur);
        }
        const next = preserveEdgeSpace(cur, explicitEn);
        if (cur !== next) node.nodeValue = next;
        return;
      }
      if (KO_RE.test(cur)) {
        origTextMap.set(node, cur);
        const next = translateKoToEn(cur);
        if (next !== cur) node.nodeValue = next;
      } else if (origTextMap.has(node)) {
        const orig = origTextMap.get(node);
        const expected = translateKoToEn(orig);
        if (cur !== expected && !KO_RE.test(cur)) {
          // External JS replaced text with non-Korean string; keep it.
          origTextMap.delete(node);
        }
      }
    } else {
      if (explicitKo) {
        if (!origTextMap.has(node)) {
          origTextMap.set(node, explicitKo);
        }
        const next = preserveEdgeSpace(cur, explicitKo);
        if (cur !== next) node.nodeValue = next;
        return;
      }
      if (origTextMap.has(node)) {
        const orig = origTextMap.get(node);
        if (cur !== orig) node.nodeValue = orig;
      }
    }
  }

  function applyElementAttrs(el, lang) {
    if (!(el instanceof Element)) return;
    if (el.hasAttribute("data-i18n-skip")) return;
    let map = origAttrMap.get(el);
    for (let i = 0; i < TRANSLATABLE_ATTRS.length; i += 1) {
      const attr = TRANSLATABLE_ATTRS[i];
      if (!el.hasAttribute(attr)) continue;
      const cur = el.getAttribute(attr) || "";
      if (!cur.trim()) continue;
      if (lang === "en") {
        if (KO_RE.test(cur)) {
          if (!map) {
            map = new Map();
            origAttrMap.set(el, map);
          }
          map.set(attr, cur);
          const next = translateKoToEn(cur);
          if (next !== cur) el.setAttribute(attr, next);
        }
      } else if (map && map.has(attr)) {
        const orig = map.get(attr);
        if (cur !== orig) el.setAttribute(attr, orig);
      }
    }
  }

  function applyDocumentTitle(lang) {
    const cur = document.title || "";
    if (lang === "en") {
      if (KO_RE.test(cur)) {
        origDocTitle = cur;
        document.title = translateKoToEn(cur);
      } else if (origDocTitle) {
        const next = translateKoToEn(origDocTitle);
        if (cur !== next && !cur.startsWith("FDAI Operations Console")) {
          origDocTitle = "";
        }
      }
    } else if (origDocTitle && cur !== origDocTitle) {
      document.title = origDocTitle;
    }
  }

  function walkAndApply(root, lang) {
    if (!root) return;
    if (root.nodeType === Node.TEXT_NODE) {
      applyTextNode(root, lang);
      return;
    }
    if (root instanceof Element) {
      applyElementAttrs(root, lang);
    }
    const base = root === document ? document.body : root;
    if (!base) return;
    const walker = document.createTreeWalker(
      base,
      NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
      null
    );
    let cur = walker.currentNode;
    while (cur) {
      if (cur.nodeType === Node.TEXT_NODE) {
        applyTextNode(cur, lang);
      } else if (cur.nodeType === Node.ELEMENT_NODE) {
        applyElementAttrs(cur, lang);
      }
      cur = walker.nextNode();
    }
  }

  function flushPendingMutations() {
    flushScheduled = false;
    if (currentLang !== "en" || pendingRoots.size === 0) {
      pendingRoots.clear();
      return;
    }
    const roots = Array.from(pendingRoots);
    pendingRoots.clear();
    isApplying = true;
    try {
      applyDocumentTitle("en");
      roots.forEach((r) => {
        if (r === document || document.contains(r)) {
          walkAndApply(r, "en");
        }
      });
    } finally {
      if (observer) observer.takeRecords();
      isApplying = false;
    }
  }

  function scheduleMutationFlush(node) {
    if (!node) return;
    pendingRoots.add(node);
    if (!flushScheduled) {
      flushScheduled = true;
      window.requestAnimationFrame(flushPendingMutations);
    }
  }

  function ensureObserver(lang) {
    if (lang !== "en") {
      if (observer) {
        observer.disconnect();
      }
      pendingRoots.clear();
      return;
    }
    if (!document.body) return;
    if (!observer) {
      observer = new MutationObserver((records) => {
        if (isApplying || currentLang !== "en") return;
        for (let i = 0; i < records.length; i += 1) {
          const rec = records[i];
          if (rec.type === "characterData") {
            scheduleMutationFlush(rec.target);
          } else if (rec.type === "attributes") {
            scheduleMutationFlush(rec.target);
          } else if (rec.type === "childList" && rec.addedNodes.length > 0) {
            rec.addedNodes.forEach((n) => scheduleMutationFlush(n));
          }
        }
      });
    }
    observer.observe(document.body, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
      attributeFilter: TRANSLATABLE_ATTRS,
    });
  }

  // Intercept HTML5 Canvas 2D text drawing so chart/timeline/forecast labels also switch ko <-> en.
  (function installCanvasI18nHooks() {
    if (typeof CanvasRenderingContext2D === "undefined") return;
    const proto = CanvasRenderingContext2D.prototype;
    if (proto.__fdaiI18nHooked) return;
    proto.__fdaiI18nHooked = true;
    const origFillText = proto.fillText;
    const origStrokeText = proto.strokeText;
    const origMeasureText = proto.measureText;
    proto.fillText = function fdaiI18nFillText(text, x, y, maxWidth) {
      const out = currentLang === "en" && typeof text === "string" && KO_RE.test(text)
        ? translateKoToEn(text)
        : text;
      return maxWidth === undefined
        ? origFillText.call(this, out, x, y)
        : origFillText.call(this, out, x, y, maxWidth);
    };
    proto.strokeText = function fdaiI18nStrokeText(text, x, y, maxWidth) {
      const out = currentLang === "en" && typeof text === "string" && KO_RE.test(text)
        ? translateKoToEn(text)
        : text;
      return maxWidth === undefined
        ? origStrokeText.call(this, out, x, y)
        : origStrokeText.call(this, out, x, y, maxWidth);
    };
    proto.measureText = function fdaiI18nMeasureText(text) {
      const out = currentLang === "en" && typeof text === "string" && KO_RE.test(text)
        ? translateKoToEn(text)
        : text;
      return origMeasureText.call(this, out);
    };
  })();

  let enCatalogLoadPromise = null;
  function ensureEnglishCatalogLoaded() {
    if (window.__FDAI_I18N_CATALOG__ && typeof window.__FDAI_I18N_CATALOG__ === "object") {
      return Promise.resolve(true);
    }
    if (enCatalogLoadPromise) return enCatalogLoadPromise;
    enCatalogLoadPromise = new Promise((resolve) => {
      const ver = window.__FDAI_V4_BOOTSTRAP__?.assetVersions?.i18nCatalog;
      const s = document.createElement("script");
      s.src = ver ? `/assets/fdai-console-i18n-catalog.js?v=${encodeURIComponent(ver)}` : "/assets/fdai-console-i18n-catalog.js";
      s.async = true;
      s.onload = () => {
        TRANSLATION_CACHE.clear();
        if (currentLang === "en" && document.body) {
          applyLocale("en", document);
        }
        resolve(true);
      };
      s.onerror = () => {
        enCatalogLoadPromise = null;
        resolve(false);
      };
      (document.head || document.documentElement).appendChild(s);
    });
    return enCatalogLoadPromise;
  }

  function applyLocale(lang, root) {
    const resolved = lang === "en" || lang === "ko" ? lang : readStoredLang();
    const prevLang = currentLang;
    currentLang = resolved;
    document.documentElement.lang = resolved;
    document.documentElement.setAttribute("data-locale", resolved);
    if (resolved === "en" && !window.__FDAI_I18N_CATALOG__) {
      ensureEnglishCatalogLoaded();
    }

    if (!document.body) return resolved;

    isApplying = true;
    try {
      applyDocumentTitle(resolved);
      walkAndApply(root || document, resolved);
    } finally {
      if (observer) observer.takeRecords();
      isApplying = false;
    }
    ensureObserver(resolved);

    if (prevLang !== resolved) {
      window.dispatchEvent(
        new CustomEvent("fdai:locale-change", { detail: { lang: resolved } })
      );
      // Trigger canvas charts (dashboard telemetry, heatmaps, timelines) to repaint in the new locale.
      window.requestAnimationFrame(() => {
        try { window.dispatchEvent(new Event("resize")); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-console-i18n", _e); }
      });
    }
    return resolved;
  }

  function setLang(lang) {
    const resolved = lang === "en" ? "en" : "ko";
    if (window.fdaiV4Prefs && typeof window.fdaiV4Prefs.set === "function") {
      window.fdaiV4Prefs.set({ lang: resolved });
    } else {
      try {
        const cur = JSON.parse(localStorage.getItem(BROWSER_PREFS_KEY) || "{}");
        cur.lang = resolved;
        localStorage.setItem(BROWSER_PREFS_KEY, JSON.stringify(cur));
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-console-i18n", _e); }
    }
    return applyLocale(resolved, document);
  }

  function t(koText, enOverride) {
    if (currentLang !== "en") return String(koText ?? "");
    if (typeof enOverride === "string" && enOverride.length > 0) return enOverride;
    return translateKoToEn(koText);
  }

  function registerCatalog(entries) {
    if (!entries || typeof entries !== "object") return 0;
    let added = 0;
    Object.keys(entries).forEach((k) => {
      const v = entries[k];
      if (typeof v !== "string") return;
      const norm = String(k).replace(/\s+/g, " ").trim();
      if (!norm) return;
      DOMAIN_CATALOG_MAP.set(norm, v);
      added += 1;
    });
    if (added > 0) {
      TRANSLATION_CACHE.clear();
      if (currentLang === "en" && document.body) {
        scheduleMutationFlush(document);
      }
    }
    return added;
  }

  function registerRules(rules) {
    if (!Array.isArray(rules) || rules.length === 0) return 0;
    let added = 0;
    rules.forEach((entry) => {
      if (Array.isArray(entry) && entry[0] instanceof RegExp && typeof entry[1] === "function") {
        DOMAIN_RULES.push(entry);
        added += 1;
      }
    });
    if (added > 0) {
      TRANSLATION_CACHE.clear();
      if (currentLang === "en" && document.body) {
        scheduleMutationFlush(document);
      }
    }
    return added;
  }

  function drainQueuedDomainI18n() {
    if (Array.isArray(window.__FDAI_I18N_DOMAIN_CATALOGS__)) {
      const queued = window.__FDAI_I18N_DOMAIN_CATALOGS__.splice(0);
      queued.forEach((dict) => registerCatalog(dict));
    }
    if (Array.isArray(window.__FDAI_I18N_DOMAIN_RULES__)) {
      const queued = window.__FDAI_I18N_DOMAIN_RULES__.splice(0);
      queued.forEach((rules) => registerRules(rules));
    }
  }

  window.fdaiV4I18n = {
    getLang: () => currentLang,
    isEn: () => currentLang === "en",
    setLang,
    apply: applyLocale,
    t,
    translate: translateKoToEn,
    registerCatalog,
    registerRules,
  };

  drainQueuedDomainI18n();

  window.addEventListener("fdai:browser-prefs-change", (ev) => {
    const nextLang = ev?.detail?.lang;
    if (nextLang === "en" || nextLang === "ko") {
      applyLocale(nextLang, document);
    }
  });

  window.addEventListener("storage", (ev) => {
    if (ev.key === BROWSER_PREFS_KEY) {
      applyLocale(readStoredLang(), document);
    }
  });

  // Re-sweep dynamically revealed/swapped Sample/Tab/Drawer subtrees in English mode.
  let i18nClickSweepTimer = 0;
  document.addEventListener("click", (ev) => {
    if (currentLang !== "en") return;
    const t = ev.target && ev.target.closest
      ? ev.target.closest('[data-data-mode], [role="tab"], .subtab-btn, .tab-btn, .seg-btn, [data-rules-tab], [data-cost-tab], [data-onto-tab], [data-drawer-title]')
      : null;
    if (!t) return;
    if (i18nClickSweepTimer) window.clearTimeout(i18nClickSweepTimer);
    i18nClickSweepTimer = window.setTimeout(() => {
      i18nClickSweepTimer = 0;
      if (currentLang === "en") {
        const activePanel = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
        applyLocale("en", activePanel || document.body);
      }
    }, 120);
  }, true);

  function bootI18n() {
    const lang = readStoredLang();
    applyLocale(lang, document);
    // Second pass after deferred shell/domain scripts finish mounting topbar, rail, panels, and canvases.
    if (lang === "en") {
      window.setTimeout(() => {
        applyLocale("en", document);
        try { window.dispatchEvent(new Event("resize")); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-console-i18n", _e); }
      }, 80);
      window.setTimeout(() => {
        applyLocale("en", document);
        try { window.dispatchEvent(new Event("resize")); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-console-i18n", _e); }
      }, 320);
    }
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", bootI18n);
  } else {
    bootI18n();
  }
})();
