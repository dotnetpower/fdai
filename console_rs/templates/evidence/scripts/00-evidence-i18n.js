/* FDAI Console v4 — Evidence & Audit Domain i18n Catalog & Rules (ko <-> en)
 * Covers all 6 panels: audit, trace, rca, browser-evidence, conversation-search, reports
 * plus Rust API responses, Sample datasets, PDF/Markdown exports, drawers, and toasts.
 */
(function () {
  "use strict";

  var KO_RE = /[\uAC00-\uD7A3]/;
  var _depth = 0;

  function subTr(text) {
    var s = String(text == null ? "" : text);
    if (!s || !KO_RE.test(s) || _depth > 3) return s;
    var api = window.fdaiV4I18n;
    if (!api || typeof api.translate !== "function") return s;
    _depth += 1;
    try {
      return api.translate(s);
    } finally {
      _depth -= 1;
    }
  }

  var CATALOG = {
    /* ===== evidence.html shell / header / hub / principle bar ===== */
    "FDAI 운영 콘솔 · 감사 · 이력": "FDAI Operations Console · Evidence & Audit",
    "감사 · 이력 실시간 동기화 상태": "Evidence & Audit Live Sync Status",
    "실시간 운영 운영 이력과의 연결 및 무결성 상태를 표시합니다. 클릭하면 현재 패널을 즉시 재조회합니다.":
      "Shows live connection and integrity status of the operational ledger. Click to refresh the current panel immediately.",
    "실시간 운영 이력과의 연결 및 무결성 상태를 표시합니다. 클릭하면 현재 패널을 즉시 재조회합니다.":
      "Shows live connection and integrity status of the operational ledger. Click to refresh the current panel immediately.",
    "AI 채팅으로 현재 화면 질문": "Ask AI Chat About Current View",
    "현재 선택된 감사·추적·보고서 컨텍스트를 채팅 입력창에 자동으로 채웁니다. (읽기 전용 · 상태 변경 없음)":
      "Pre-fills the AI chat input with the currently selected audit, trace, or report context. (Read-only · No state changes)",
    "누가·언제·어떤 리소스에 무엇을 수행하고 검증했는지 추적 · 실행 추적 · 원인 분석(RCA) · 웹 수집 기록 · 대화 이력 · 운영 보고서":
      "Track who did what, when, and on which resource with independent verification · Execution Trace · Root Cause Analysis (RCA) · Browser Evidence · Conversation History · Operational Reports",
    "연동 확인 중": "Checking sync",
    "구독: 전체 연결 범위 (불러오는 중...)": "Subscription: All Connected Scopes (Loading...)",
    "측정 기준: 수집되지 않은 값은 0으로 표시하지 않음 · 정책 위반 허용치 = 0 · 추가 전용 무결성 원장 기반":
      "Measurement Standard: Uncollected values are never shown as 0 · Policy violation tolerance = 0 · Append-only integrity ledger",
    "도메인: 감사 · 이력 (6개 화면)": "Domain: Evidence & Audit (6 views)",
    "감사 · 이력 메뉴 허브": "Evidence & Audit Menu Hub",
    "trace 하위 탭": "Trace sub-tabs",
    "하위 메뉴 3개": "3 sub-views",

    /* ===== audit.html ===== */
    "누가·언제·어떤 리소스에 무엇을 승인·실행·검증했는지 한눈에 추적하는 이벤트 스트림 (암호학적 지문은 감사관용 접이식 제공)":
      "Event stream tracking who approved, executed, and verified changes on which resources (cryptographic fingerprints available in the auditor disclosure).",
    "감사 로그 핵심 요약 및 빠른 필터": "Audit log summary and quick filters",
    "관측·승인·실행·검증을 거친 전체 운영 감사 이력입니다.":
      "Complete operational audit history across observation, approval, execution, and verification.",
    "담당자 승인 · 정책 차단": "Steward Approval · Policy Blocks",
    "승인자와 실행자를 분리해 기록하고 고위험 정책 위반을 차단합니다.":
      "Records approver and executor separately and blocks high-risk policy violations.",
    "실행 완료 · 롤백 복구": "Executions · Rollback Recovery",
    "실행 후 독립 관측으로 효과를 검증하며 이상 시 안전 복구합니다.":
      "Verifies execution effects via independent observation and safely rolls back on regression.",
    "원장 무결성 자동 검증": "Automated Ledger Integrity Verification",
    "수정·삭제가 불가능한 변경 불가 운영 이력으로 위변조 여부를 자동 검증합니다.":
      "Automatically verifies tamper-resistance across the immutable append-only operational ledger.",
    "실시간 운영 운영 이력과 무결성 검증 상태를 다시 조회합니다. (읽기 전용 · 상태 변경 없음)":
      "Re-queries the live operational ledger and integrity verification status. (Read-only · No state changes)",
    "적용된 검색어·기간·권한·주체·중요도 필터를 모두 해제하고 기본 목록을 표시합니다. (원장 미변경)":
      "Clears all active search, time window, authority, actor, and severity filters. (Ledger unchanged)",
    "감사 증적 파일 내보내기": "Export Audit Evidence File",
    "현재 필터 조건의 감사 기록을 SHA-256 해시와 함께 CSV 또는 JSON 파일로 로컬 저장합니다. (읽기 전용)":
      "Saves the currently filtered audit records locally as CSV or JSON with SHA-256 hashes. (Read-only)",
    "감사 로그 내보내기 옵션": "Audit log export options",
    "이전 감사 기록 추가 조회": "Load Older Audit Records",
    "변경 불가 운영 이력에서 이전 시퀀스 25건을 이어서 불러옵니다. (읽기 전용)":
      "Loads the previous 25 sequence entries from the immutable operational ledger. (Read-only)",
    "감사 기록 상세 패널": "Audit record detail panel",
    "현재 감사 기록 고유 링크 복사": "Copy permanent link to current audit record",
    "감사 기록 고유 URL 복사": "Copy Audit Record Permalink",
    "선택한 감사 시퀀스로 바로 열리는 딥링크를 클립보드에 복사합니다. (원장 미변경)":
      "Copies a deep link directly to the selected audit sequence. (Ledger unchanged)",
    "상세 패널 닫기": "Close Detail Panel",
    "감사 상세 패널을 닫고 목록 보기로 돌아갑니다.": "Closes the audit detail panel and returns to the list view.",
    "실행 추적(Trace) 화면 이동": "Open Execution Trace",
    "이 감사 기록의 상관 ID로 단계별 실행 흐름을 조회합니다. (읽기 전용)":
      "Inspects the step-by-step execution flow for this audit record's correlation ID. (Read-only)",
    "원인 분석(RCA) 화면 이동": "Open Root Cause Analysis (RCA)",
    "이 사건과 연결된 인과 그래프 및 근거 바인더를 조회합니다. (읽기 전용)":
      "Inspects the causal graph and evidence binder linked to this incident. (Read-only)",
    "승인 대기함 이동": "Open Approval Queue",
    "연관된 담당자 승인 요청 상세 화면으로 이동합니다.": "Opens the linked steward approval request details.",
    "장애 대응 화면 이동": "Open Incident Response",
    "연관된 장애 대응 워크벤치로 이동합니다.": "Opens the linked incident response workbench.",
    "영향 리소스 관계도 이동": "Open Affected Resource Topology",
    "대상 리소스의 온톨로지 의존 관계를 조회합니다. (읽기 전용)":
      "Views ontology dependency relationships for the target resource. (Read-only)",
    "AI에게 감사 원인 질문": "Ask AI About Audit Cause",
    "선택된 감사 기록의 요약과 대상 정보를 AI 채팅 입력창에 자동으로 채웁니다. (상태 변경 없음)":
      "Pre-fills the AI chat input with the selected audit summary and target details. (No state changes)",
    "SHA-256 지문 복사": "Copy SHA-256 Fingerprint",
    "선택한 감사 레코드의 SHA-256 해시를 클립보드에 복사합니다. (원장 미변경)":
      "Copies the SHA-256 hash of the selected audit record to the clipboard. (Ledger unchanged)",
    "이전 체인 기록으로 이동": "Jump to Previous Chain Record",
    "해시 체인으로 연결된 직전 원장 시퀀스를 조회해 상세 패널에서 검증합니다. (읽기 전용)":
      "Loads the immediately preceding ledger sequence linked by hash chain for verification. (Read-only)",
    "단건 감사 JSON 저장": "Save Single Audit JSON",
    "선택한 1건의 원본 원장 레코드와 해시 정보를 JSON 파일로 로컬 저장합니다. (읽기 전용)":
      "Saves the selected raw ledger record and hash metadata locally as a JSON file. (Read-only)",
    "실시간 운영 이력 불러오는 중...": "Loading live operational ledger...",
    "승인 · 정책 차단 실측 조회 중...": "Querying live approvals & policy blocks...",
    "실행 · 롤백 실측 조회 중...": "Querying live executions & rollbacks...",
    "변경 불가 운영 이력 · 무결성 확인 중": "Immutable operational ledger · Checking integrity",
    "실시간 운영 이력 연결 확인 중...": "Checking live operational ledger connection...",
    "초기 25건 표시 · 로컬 시각(KST)": "Showing initial 25 · Local time (KST)",
    "유형 비율 집계 중...": "Aggregating category breakdown...",
    "CSV 표 내보내기": "Export CSV Table",
    "감사 증적 JSON 번들": "Audit Evidence JSON Bundle",
    "운영 이력 불러오는 중...": "Loading operational ledger...",
    "실시간 PostgreSQL 운영 이력 연결됨": "Live PostgreSQL operational ledger connected",
    "이전 기록 25건 더 보기": "Load 25 Older Records",
    "선택된 감사 기록 없음": "No audit record selected",
    "행을 클릭해 상세 근거와 변경 내역을 확인하세요.": "Click a row to inspect evidence and change details.",
    "1. 이벤트 요약 · 핵심 정보": "1. Event Summary · Key Facts",
    "행을 선택하면 무엇이 왜 발생했는지 평문 요약이 표시됩니다.":
      "Select a row to view a plain-language summary of what happened and why.",
    "2. 안전 기록 여정 (의도 → 실행 → 독립 관측 → 종결)":
      "2. Safety Record Journey (Intent → Execution → Independent Verification → Closure)",
    "3. 변경 전 · 후 비교": "3. Before & After Comparison",
    "4. 같은 사건 연관 기록 타임라인": "4. Correlated Incident Timeline",
    "5. 후속 조사 · 교차 화면 이동": "5. Follow-up Investigation · Cross-View Navigation",
    "단계별 실행 흐름 보기 →": "View Execution Trace →",
    "원인 분석 보기 →": "View Root Cause Analysis →",
    "승인 대기함 보기 →": "View Approval Queue →",
    "관련 장애 대응 보기 →": "View Linked Incident →",
    "영향 리소스 관계도 →": "Affected Resource Topology →",
    "AI에게 원인 물어보기": "Ask AI About Cause",
    "기술 상세 · 위변조 방지 지문 (원장 식별자·해시·JSON)":
      "Technical Details · Tamper-Evident Fingerprint (Ledger ID · Hash · JSON)",
    "무결성 체인 검증": "Integrity Chain Verification",
    "민감정보 마스킹 완료": "Sensitive Data Masked",
    "선택된 기록 없음": "No record selected",
    "이전 기록 지문 (previous_hash)": "Previous Record Fingerprint (previous_hash)",
    "이전 기록 이동": "Jump to Previous",
    "기술 식별자 (액션 코드 · 멱등키 · 롤백 참조)":
      "Technical Identifiers (Action Code · Idempotency Key · Rollback Ref)",
    "원본 JSON 원장 레코드 (재생 가능)": "Raw JSON Ledger Record (Replayable)",
    "단건 JSON 저장": "Save Single JSON",

    /* ===== trace.html ===== */
    "하나의 운영 사건이 감지·관측·정책 평가·승인·실행·독립 검증·운영 이력까지 거친 단계별 흐름을 시간순으로 확인합니다":
      "Chronologically trace a single operational event across detection, observation, policy evaluation, approval, execution, independent verification, and ledger sealing.",
    "실제 운영 데이터 조회": "Live operational data query",
    "데이터 불러오는 중": "Loading data",
    "하나의 장애나 요청에서 발생한 관측·정책 평가·승인·실행·검증 기록을 공통 사건 추적 번호로 묶어 보여줍니다.":
      "Groups observation, policy evaluation, approval, execution, and verification records from one incident or request by correlation ID.",
    "실행 추적 · 선택 사건 소요 시간": "Execution Trace · Selected Trace Duration",
    "실시간 워터폴 측정": "Live waterfall measurement",
    "각 담당 에이전트가 처리한 시작 경과와 구간별 소요 시간을 기록합니다.":
      "Records start offsets and span durations handled by each responsible agent.",
    "실행 추적 · 기록 무결성 및 권한 경계": "Execution Trace · Record Integrity & Authority Boundary",
    "감지 → 정책 → 승인 → 실행 → 독립 검증 → 이력":
      "Detect → Policy → Approve → Execute → Verify → Ledger",
    "조회 전용 (재실행·변조 불가)": "Read-only (cannot replay or alter)",
    "모든 단계가 어떤 관측·규칙·승인을 거쳐 기록되었는지 끝까지 추적하며 콘솔에서 직접 재실행할 수 없습니다.":
      "Traces every step through observations, rules, and approvals end-to-end; direct re-execution from the console is disabled.",
    "분산 실행 워터폴 및 단계별 판단 흐름 워크벤치":
      "Distributed execution waterfall and step-by-step decision lineage workbench",
    "사건 추적 ID 직접 조회": "Lookup by Correlation ID",
    "입력한 correlation_id의 워크플로 및 운영 이력 단계를 실시간 조회합니다. (읽기 전용)":
      "Queries live workflow and ledger spans for the entered correlation_id. (Read-only)",
    "최근 실행 추적 목록으로 복귀": "Return to recent execution traces",
    "최근 실행 추적 목록 복귀": "Return to Recent Traces",
    "직접 조회를 해제하고 최근 실행 추적 사건 목록으로 돌아갑니다.":
      "Clears the direct lookup and returns to the recent trace list.",
    "실행 추적 링크 · ID 복사": "Copy Execution Trace Link / ID",
    "현재 선택된 실행 추적의 고유 URL 또는 correlation_id를 클립보드에 복사합니다.":
      "Copies the permalink URL or correlation_id of the currently selected trace.",
    "실행 추적 복사 옵션": "Execution trace copy options",
    "FDAI 6단계 안전 실행 수명주기": "FDAI 6-Stage Safe Execution Lifecycle",
    "기록 무결성 · 연결": "Record Integrity · Link",
    "추적 사건 불러오는 중...": "Loading traced events...",
    "최근 목록": "Recent List",
    "추적 고유 링크 복사": "Copy Trace Permalink",
    "사건 추적 ID 복사": "Copy Correlation ID",
    "실행 추적 불러오는 중...": "Loading execution trace...",
    "각 단계를 선택하면 상세 요약과 단계별 판단 흐름이 함께 강조됩니다.":
      "Select any span to highlight its detailed summary and decision lineage.",
    "◆ 워크플로 · 정책 평가": "◆ Workflow · Policy Evaluation",
    "● 안전 실행 · 독립 검증": "● Safe Execution · Independent Verification",
    "시각 기준: 한국 표준시(KST) · 조회 전용": "Time basis: KST · Read-only",
    "FDAI 단계별 판단 흐름 (감지 → 정책·위험 → 승인 경계 → 실행·검증 → 이력)":
      "FDAI Step-by-Step Decision Lineage (Detect → Policy/Risk → Approval → Execute/Verify → Ledger)",
    "관련 화면 바로가기": "Related Views",
    "경과": "Elapsed",

    /* ===== rca.html ===== */
    "원인 분석 · 분석 사건 현황": "RCA · Analyzed Incidents",
    "PostgreSQL 실측 조회": "Live PostgreSQL query",
    "근거가 부족한 가설은 추측해 확정하지 않고 명시적으로 보류합니다.":
      "Hypotheses lacking sufficient evidence are explicitly held rather than guessed.",
    "원인 분석 · 근거 충족률": "RCA · Evidence Coverage Rate",
    "헌법 제3조 상관≠인과 준수": "Constitution Art. 3: Correlation ≠ Causation",
    "상관·인과 분리": "Correlation/Causation Split",
    "100% 적용": "100% Applied",
    "동시에 발생한 관련 없는 이벤트는 별도 영역으로 분리해 원인으로 오인하지 않습니다.":
      "Concurrent unrelated events are separated into an excluded section so they are never mistaken for root causes.",
    "원인 분석 · 평균 분석 시간": "RCA · Avg. Analysis Time",
    "토폴로지·시계열 상관 탐색": "Topology & time-series correlation",
    "배포 이력, 지표 급변 시점, 리소스 의존 관계를 결합해 인과 사슬을 도출합니다.":
      "Combines deployment history, metric inflection points, and resource dependencies to derive causal chains.",
    "원인 분석 고유 링크 복사": "Copy RCA Permalink",
    "현재 선택된 RCA 사건과 노드로 바로 열리는 URL을 복사합니다. (읽기 전용)":
      "Copies a URL linking directly to the selected RCA case and node. (Read-only)",
    "원인 제외 이벤트 표시 전환": "Toggle Excluded Events",
    "동시 발생했으나 인과 경로가 없어 배제된 이벤트 영역을 접거나 펼칩니다.":
      "Expands or collapses concurrent events excluded for lacking a causal path.",
    "각 단계를 누르면 검증된 인과 근거가 아래에 표시됩니다.":
      "Click any node to inspect its verified causal evidence below.",
    "원인 분석 사건 불러오는 중...": "Loading RCA cases...",
    "1. 근거 인용": "1. Evidence Citations",
    "1. 실측 근거 인용": "1. Live Evidence Citations",
    "2. 권장 다음 행동": "2. Recommended Next Actions",
    "2. 안전 대응 · 승인 연계": "2. Safe Response & Approval Links",
    "3. 근거 부족 보류 가설": "3. Held Hypotheses (Insufficient Evidence)",
    "직접 연결된 선행 상태 전이 미확인": "No directly linked preceding state transition",
    "직접 인과 토폴로지 경로 미확정": "Direct causal topology path unconfirmed",
    "사건 correlation_id와 직접 연결된 상태 전이·배포 변경 이력 미수집 (0 대체 금지)":
      "No state transition or deployment change directly linked to correlation_id (never substitute 0)",
    "사건 추적 번호 및 의존 경로 불일치로 원인에서 배제":
      "Excluded because correlation ID and dependency path do not match",
    "단계별 실행 흐름 보기": "View Execution Trace",
    "감지 → 정책 → 승인 → 실행 → 검증 워터폴": "Detect → Policy → Approve → Execute → Verify waterfall",
    "Detection → Policy → Approval → Executed → 검증 워터폴": "Detect → Policy → Approve → Execute → Verify waterfall",
    "대상 리소스의 상태 전이 수집 파이프라인 및 의존성 스냅샷 최신화 확인":
      "Verify state-transition ingestion pipeline and latest dependency snapshot for target resource",
    "OPA Rego 결정론 규칙 평가로 검증됨 (감시 전용)": "Verified by OPA Rego deterministic rule evaluation (Shadow-only)",
    "정책 위반 규칙 매칭 대상 (감시 전용 · 자동 변경 없음)": "Matched policy-violation rule target (Shadow-only · No auto-change)",
    "연관 실행 흐름 보기": "View Correlated Execution Flow",
    "감사 봉인 · 감시 전용": "Ledger Sealed · Shadow",
    "감사 봉인 · Observe only": "Ledger Sealed · Shadow",
    "다중 가설 비교 (채택 · Decision deferred (Insufficient data) · 반증 기각)":
      "Competing Hypotheses (Adopted · Held · Refuted)",
    "3. 근거 부족 보류 가설 · 추가 관측": "3. Held Hypotheses & Additional Checks",
    "3. 판단 보류 (정보 부족) 가설 · 추가 관측": "3. Held Hypotheses & Additional Checks",
    "원인 분석 사건 목록 · 인과 사슬 · 3구역 근거 바인더": "RCA Case Queue · Causal Chain · 3-Zone Evidence Binder",
    "원인 분석 사건 및 가설 목록": "RCA cases and hypotheses queue",
    "분석 사건 · 가설 목록": "Cases & Hypotheses",
    "사건 ID, 리소스, 규칙 검색...": "Search case ID, resource, rule...",
    "원인 분석 사건 검색": "Search RCA cases",
    "원인 분석 상태 필터": "RCA status filter",
    "정책 가설": "Policy Hypothesis",
    "인시던트": "Incident",
    "조건과 일치하는 사건·가설이 없습니다.": "No matching cases or hypotheses.",
    "필터 조건에 맞는 사건이 없습니다": "No Cases Match Filters",
    "검색어 또는 상태 필터를 초기화해 전체 원인 분석 사건을 확인하세요.": "Reset search or status filters to view all RCA cases.",
    "조건과 일치하는 원인 분석 사건이 없습니다": "No Matching RCA Cases",
    "현재 검색어 또는 상태 필터 조건과 일치하는 사건·가설이 없습니다.": "No cases or hypotheses match the active search or status filter.",
    "정책 규칙 유형 매칭 · 개별 영향 인스턴스 수 미측정": "Matched policy rule type · Individual affected instance count unmeasured",
    "인시던트·가설 원장": "Incident & Hypothesis Ledger",
    "RCA Postmortem Markdown 내보내기": "Export RCA Postmortem Markdown",
    "선택한 원인 분석 사건의 인과 사슬·4대 검증 게이트·타임라인·다중 가설 비교·근거 인용을 Markdown 포스트모템 초안으로 로컬 저장합니다. (읽기 전용)":
      "Saves a Markdown postmortem draft containing the causal chain, 4 verification gates, timeline, hypothesis comparison, and citations. (Read-only)",
    "인과 검증 4대 게이트": "4 Causal Verification Gates",
    "시간 선행성 (Δt)": "Temporal Precedence (Δt)",
    "온톨로지 의존 경로": "Ontology Dependency Path",
    "독립 관측 근거": "Independent Evidence",
    "비인과 이벤트 배제": "Non-Causal Exclusion",
    "충족": "Met",
    "미충족": "Unmet",
    "T0 기준 사건 타임라인 · 직전 변경 대조": "T0 Incident Timeline & Recent Changes",
    "시간 선행성(Δt) 검증": "Temporal precedence (Δt) check",
    "다중 가설 비교 (채택 · 근거 부족 보류 · 반증 기각)": "Competing Hypotheses (Adopted · Held · Refuted)",
    "Pearl 인과 검증 기준": "Pearl Causal Verification Standard",
    "다중 가설 비교 표": "Competing hypotheses comparison table",
    "판정": "Verdict",
    "가설": "Hypothesis",
    "지지 근거": "Supporting Evidence",
    "결여 데이터 · 반증 사유": "Missing Data / Refutation Reason",
    "반증 기각 (비인과)": "Refuted (Non-Causal)",
    "정책 근거 확인": "Policy Evidence Confirmed",
    "영향 범위 (Blast Radius) · 온톨로지 의존성": "Blast Radius · Ontology Dependencies",
    "실측 스냅샷 기준 · 미확정 시 추측 금지": "Live snapshot basis · Never guess if unconfirmed",
    "핵심 대상 리소스": "Primary Target Resource",
    "직접 영향 범위": "Direct Impact Scope",
    "온톨로지 대조 모수": "Ontology Snapshot Scope",
    "미측정 (인과 경로 미확정)": "Not Measured (Causal path unconfirmed)",
    "스냅샷 미연동": "Snapshot not linked",
    "직접 인과 경로 미확정으로 영향 반경 추측 보류 (미측정)": "Blast radius held without guessing (causal path unconfirmed)",
    "전파 경로 (미확인)": "Propagation (Unconfirmed)",
    "직접 상태 전이 없음": "No Direct State Transition",
    "연관 전이 0건 · 추측 금지": "0 correlated transitions · No guessing",
    "직접 상태 전이": "Direct State Transition",
    "정책 위반 평가": "Policy Violation Eval",
    "정책 위반 가설": "Policy Violation Hypothesis",
    "정책 가설 기록": "Policy Hypothesis Recorded",
    "결정론 규칙 평가": "Deterministic Rule Eval",
    "OPA Rego 기준 대조": "OPA Rego Standard Check",
    "규칙 일치": "Rule Matched",
    "해결됨 (원인 미확정)": "Resolved (Cause Unconfirmed)",
    "AI 채팅으로 추가 원인 조사 질의": "Ask AI Chat for Follow-up Investigation",
    "운영 규칙 카탈로그 확인": "Open Rules Catalog",
    "AI 채팅으로 교정 방안 질의": "Ask AI Chat for Remediation Plan",
    "내보낼 원인 분석 사건이 없습니다.": "No RCA case to export.",
    "연결된 시간축 이벤트가 기록되지 않았습니다.": "No correlated timeline events recorded.",
    "비교할 후보 가설이 기록되지 않았습니다.": "No competing hypotheses recorded.",
    "영향 범위 정보 미측정 (0 대체 금지)": "Blast radius not measured (never substitute 0)",
    "T0 (감지)": "T0 (Detected)",
    "연관 전이": "Correlated Transition",
    "핵심 결론: 관측 이력과 직접 근거가 확인되었습니다.": "Key Conclusion: Observation history and direct evidence confirmed.",
    "근거 부족 보류 상태에서는 자동 조치나 롤백을 제안하지 않습니다. 아래 추가 관측 항목을 먼저 확인하세요.":
      "No autonomous action or rollback is proposed while held for insufficient evidence. Review the additional checks below first.",
    "정책 위반 원인 가설이 불변 원장에 기록되었습니다. 교정 조치는 담당자 승인 요청을 통해 실행됩니다.":
      "Policy violation hypothesis sealed in the immutable ledger. Remediation requires steward approval.",
    "규칙 기반 위반 원인은 확인되었으며, 관련 없는 동시 상태 전이는 원인에서 분리했습니다.":
      "Rule-based violation cause confirmed; unrelated concurrent state transitions are isolated as excluded.",

    /* ===== browser-evidence.html ===== */
    "격리 브라우저 수집 보관소": "Isolated Browser Evidence Vault",
    "민감정보 마스킹": "Sensitive Data Masking",
    "수집 시 자동 적용": "Auto-applied on capture",
    "외부 웹 페이지에서 수집한 정보는 원문을 직접 실행하지 않고 민감정보 마스킹 후 3종 검증 지문으로 보관합니다.":
      "External web content is never executed raw; it is masked for sensitive data and stored with 3 verification fingerprints.",
    "웹 수집 기록 · 프롬프트 인젝션 탐지": "Browser Evidence · Prompt Injection Detection",
    "신뢰 경계 보호": "Trust Boundary Protection",
    "외부 웹 문서에 숨겨진 프롬프트 인젝션 패턴을 탐지해 자동 격리하고 경고로 표시합니다.":
      "Detects hidden prompt injection patterns in external web documents, quarantines them, and raises alerts.",
    "법적 보류 보관 정책": "Legal Hold Retention Policy",
    "법적 보류가 지정된 증적은 보관 기간이 만료되어도 자동 삭제되지 않습니다.":
      "Evidence placed under legal hold is never auto-purged even after retention expiry.",
    "웹 수집 필터 초기화": "Reset Browser Evidence Filters",
    "검색어·보관 상태·보안 탐지 필터를 모두 해제합니다. (원장 미변경)":
      "Clears search, retention status, and security detection filters. (Ledger unchanged)",
    "웹 수집 기록 고유 링크 복사": "Copy Browser Evidence Permalink",
    "선택한 격리 브라우저 아티팩트로 바로 이동하는 딥링크를 복사합니다.":
      "Copies a deep link directly to the selected isolated browser artifact.",
    "아티팩트 SHA-256 지문 복사": "Copy Artifact SHA-256 Fingerprint",
    "원문을 노출하지 않고 검증 지문 해시만 클립보드에 복사합니다.":
      "Copies only the verification fingerprint hash without exposing raw content.",
    "연계 감사 기록으로 이동": "Open Linked Audit Record",
    "이 웹 수집 아티팩트와 연결된 운영 이력 화면으로 이동합니다. (읽기 전용)":
      "Navigates to the operational ledger record linked to this browser artifact. (Read-only)",
    "AI에게 수집 기록 질문": "Ask AI About Captured Artifact",
    "선택한 아티팩트의 보안 검증 상태와 정책 요약을 채팅 입력창에 자동으로 채웁니다.":
      "Pre-fills the AI chat input with the selected artifact's security verification and policy summary.",
    "보류된 스냅샷 사유 요약": "Withheld snapshots reason summary",
    "웹 수집 기록 불러오는 중...": "Loading browser evidence...",
    "프롬프트 인젝션 패턴 탐지 · 격리 처리됨": "Prompt Injection Pattern Detected · Quarantined",
    "원문 비노출 보호 프리뷰 프레임 (격리 샌드박스)": "Raw-Content-Free Protected Preview (Isolated Sandbox)",
    "원시 HTML·스크립트 실행 차단": "Raw HTML & Script Execution Blocked",
    "출발 → 최종 호스트 리다이렉트 추적": "Origin → Final Host Redirect Trace",
    "리다이렉트 판정": "Redirect Policy Verdict",
    "정제 · 마스킹 검증": "Sanitization & Masking Check",
    "보관 상태": "Retention Status",
    "검증 지문 3종 (화면 구조 · 가시 텍스트 · 스크린샷)":
      "3 Verification Fingerprints (DOM · Visible Text · Screenshot)",
    "교차 조사 · 후속 연계": "Cross-Investigation · Follow-up Links",
    "관련 감사 기록 보기 →": "View Related Audit Records →",
    "AI에게 수집 기록 질문하기": "Ask AI About This Capture",
    "기술 상세 · 아티팩트 지문 및 감사 연계": "Technical Details · Artifact Hash & Audit Custody",
    "수집 런타임 · 감사 연계": "Capture Runtime · Audit Custody",
    "보류된 스냅샷 (미측정)": "Withheld Snapshots (Not Measured)",
    "실측 조회 중...": "Querying live data...",
    "검증 실패 원문 자동 제외": "Failed-verification raw content auto-excluded",

    /* ===== conversation-search.html ===== */
    "대화 검색 조건 초기화": "Reset Conversation Search Filters",
    "입력한 검색어·일치 방식·역할 필터를 초기화하고 전체 대화 목록을 표시합니다.":
      "Resets search terms, match mode, and role filters to show all conversations.",
    "대화 이력 고유 링크 복사": "Copy Conversation Permalink",
    "선택한 대화 이력으로 바로 이동하는 딥링크를 복사합니다. (읽기 전용)":
      "Copies a deep link directly to the selected conversation record. (Read-only)",
    "앞뒤 문맥 대화 펼치기/접기": "Expand/Collapse Surrounding Context",
    "선택된 대화의 이전·이후 턴 문맥을 함께 확인합니다. (읽기 전용)":
      "Shows preceding and following conversation turns for context. (Read-only)",
    "이전 문맥 대화": "Previous context turns",
    "이후 문맥 대화": "Following context turns",
    "대화 이력 불러오는 중...": "Loading conversation history...",
    "앞뒤 문맥 펼치기": "Expand Context",
    "앞뒤 문맥 접기": "Collapse Context",
    "대화 요약 정보": "Conversation Summary",
    "전달 채널": "Delivery Channel",
    "민감정보 보호": "Sensitive Data Protection",
    "비밀값 자동 마스킹": "Secrets Auto-Masked",
    "전달 상태": "Delivery Status",
    "기술 상세 (세션 ID · 근거 식별자)": "Technical Details (Session ID · Evidence Refs)",
    "세션 ID": "Session ID",
    "인용된 근거 식별자": "Cited Evidence Identifiers",
    "참조 근거 · 실행 기록": "Referenced Evidence · Execution Records",
    "알림 전달 상태": "Notification Delivery Status",

    /* ===== reports.html ===== */
    "기간·구독별 운영 보고서 목록, 실시간 문서 미리보기 및 PDF·파일 내보내기":
      "Operational reports by time window and subscription, live document preview, and PDF/file export.",
    "보고서 검색어 초기화": "Clear Report Search",
    "보고서 라이브러리 검색어 및 필터를 지우고 전체 목록을 표시합니다.":
      "Clears report library search and filters to display all reports.",
    "집중 읽기 모드 전환": "Toggle Focus Reading Mode",
    "좌측 보고서 목록을 접어 보고서 본문과 차트를 넓게 표시합니다.":
      "Collapses the left report list to widen the report body and charts.",
    "문서 위변조 확인 코드(SHA-256)를 계산한 뒤 브라우저 인쇄 대화상자를 열어 텍스트 검색 가능한 PDF로 저장합니다. (읽기 전용)":
      "Computes the SHA-256 integrity code and opens the browser print dialog to save a searchable PDF. (Read-only)",
    "운영 보고서 PDF 즉시 다운로드": "Quick Download Operational Report PDF",
    "요약 운영 보고서 PDF 다운로드": "Download Executive Summary PDF",
    "요약 PDF 다운로드": "Summary PDF",
    "Executive Summary: 핵심 요약 · 4대 영역 · 시각화 차트 · 무결성 확인 코드 · 오늘 날짜 파일명":
      "Executive Summary: Key Highlights · 4 Pillars · Visual Charts · Integrity Code · Today's Date Filename",
    "상세 운영 보고서 PDF 다운로드": "Download Detailed Operational Report PDF",
    "상세 PDF 다운로드": "Detailed PDF",
    "상세 운영 보고서: 문제 리소스 전체 · 모니터링 자산 분포 · 관측 커버리지 · 15-에이전트 활동 · FDAI 거버넌스 원칙 증명 포함":
      "Detailed Report: All Problem Resources · Monitored Asset Distribution · Observability Coverage · 15-Agent Activity · FDAI Governance Principles",
    "상세 PDF 생성 중...": "Generating Detailed PDF...",
    "요약 운영 보고서": "Executive Summary Report",
    "상세 운영 보고서": "Detailed Operational Report",
    "FDAI EXECUTIVE SUMMARY  ·  운영 현황 요약 보고서": "FDAI EXECUTIVE SUMMARY · Operational Status Brief",
    "FDAI DETAILED OPERATIONAL REPORT  ·  상세 운영 · 거버넌스 보고서": "FDAI DETAILED OPERATIONAL REPORT · Operations & Governance",
    "문제 리소스 상세 · 모니터링 자산 · 판테온 활동 · FDAI 원칙 증명":
      "Problem Resources · Monitored Assets · Pantheon Activity · FDAI Principles",
    "장애·코드 보안·승인 대기·이상 탐지 전체, Azure 자산 분포, 관측 커버리지 및 보관 정책":
      "All incidents, code security, pending approvals, anomalies, Azure assets, coverage & retention policies",
    "식별된 문제 리소스 및 위험 항목 상세": "Problem Resources & Risk Details",
    "실측 운영 원장 · 상태 저장소 기반": "Live Ledger & State Store",
    "상세 원천 미수집": "Detailed Source Uncollected",
    "장애, 코드 보안 취약점, 담당자 승인 대기(HIL) 및 활성 이상 탐지 항목을 원천 그대로 분류합니다.":
      "Classifies incidents, code security findings, pending steward approvals (HIL), and active detections directly from live sources.",
    "상세 실측 데이터 미수집 (0 대체 금지 · DB/백엔드 연결 상태 확인 필요)":
      "Detailed live data uncollected (never substitute 0 · verify DB/backend connectivity).",
    "1) 진행 중 · 최근 운영 장애": "1) Active & Recent Incidents",
    "2) 코드 보안 · 취약점 식별 리소스": "2) Code Security & Vulnerability Resources",
    "3) 담당자 승인 대기 (HIL) 전체 목록": "3) All Pending Steward Approvals (HIL)",
    "4) 활성 이상 탐지 항목": "4) Active Anomaly Detections",
    "식별된 운영 장애 없음 (실측 확인)": "No incidents identified (live verified)",
    "식별된 코드 보안 취약점 없음 (실측 확인)": "No code security findings identified (live verified)",
    "현재 승인 대기 항목 없음 (실측 확인)": "No pending approvals (live verified)",
    "식별된 활성 이상 탐지 항목 없음 (실측 확인)": "No active anomaly detections (live verified)",
    "모니터링 대상 Azure 자산 및 관측 범위": "Monitored Azure Assets & Observation Scope",
    "자산 상세 미수집": "Asset Details Uncollected",
    "온톨로지 인벤토리 스냅샷 기준 리소스 유형별 비중, 리소스 그룹 분포 및 최근 관측 자산 목록입니다.":
      "Resource type breakdown, resource group distribution, and recently observed assets from the ontology inventory snapshot.",
    "1) 리소스 유형별 자산 분포 (상위 15개)": "1) Asset Distribution by Resource Type (Top 15)",
    "2) 리소스 그룹별 분포 (상위 12개)": "2) Distribution by Resource Group (Top 12)",
    "3) 최근 관측 모니터링 리소스 목록 (상위 24개)": "3) Recently Observed Monitored Resources (Top 24)",
    "관측 커버리지 · 15-에이전트 판테온 활동": "Observability Coverage & 15-Agent Pantheon Activity",
    "상태 전이 수집 완전성과 FDAI 15-에이전트 판테온의 기간 내 감사 원장 처리 분포를 기록합니다.":
      "Records state-transition collection completeness and 15-Agent Pantheon audit ledger activity.",
    "1) 상태 전이 관측 커버리지 (유형별)": "1) State Transition Coverage by Type",
    "2) 15-에이전트 판테온 기간별 처리 활동": "2) 15-Agent Pantheon Activity in Window",
    "FDAI 운영 사상 · 7대 안전장치 · 데이터 보관 정책 증명": "FDAI Principles · 7 Safeguards & Data Retention Proof",
    "헌법 핵심 원칙 기반 실측 검증": "Verified Against Constitutional Principles",
    "FDAI 헌법 핵심 원칙별 실측 근거와 플랫폼 전체에 적용된 변경 불가 데이터 보관 정책을 증명합니다.":
      "Attests live compliance with FDAI constitutional principles and immutable data retention policies.",
    "1) FDAI 헌법 핵심 원칙별 실측 준수 현황": "1) FDAI Constitutional Principles Live Compliance",
    "2) 데이터 보관 정책 (operational_retention_policy)": "2) Data Retention Policies (operational_retention_policy)",
    "의도·온톨로지 기반 관측": "Intent & Ontology-Grounded Observation",
    "결정론 우선 (T0/T1) · 비혼합": "Deterministic-First (T0/T1) · Non-Mixed",
    "안전 자율성 · 7대 안전장치 · 승인/실행 분리": "Safe Autonomy · 7 Safeguards · Approver/Executor Split",
    "독립 효과 검증 · 변경 불가 감사 체인": "Independent Verification · Immutable Audit Chain",
    "미측정 0 대체 금지 · 읽기 전용 경계": "Never Substitute 0 · Read-Only Boundary",
    "장애 번호": "Incident ID",
    "저장소 · 대상": "Repo · Target",
    "규칙 · 분류": "Rule · Category",
    "취약점 요약": "Vulnerability Summary",
    "경로": "Path",
    "정책 기준": "Policy Standard",
    "제안 조치": "Proposed Action",
    "만료 시각": "Expires At",
    "규칙 · 식별자": "Rule · Identifier",
    "탐지 요약": "Detection Summary",
    "리소스 유형": "Resource Type",
    "원본 유형 키": "Raw Type Key",
    "자산 수 · 비중": "Count · Share",
    "모니터링 자산 수": "Monitored Assets",
    "리소스명": "Resource Name",
    "위치 · 상태": "Location · State",
    "상태 전이 유형": "Transition Type",
    "완료 / 전체": "Complete / Total",
    "완전성 (%)": "Completeness (%)",
    "담당 역할": "Role",
    "처리 건수": "Processed",
    "주요 실행 모드": "Primary Mode",
    "원칙": "Principle",
    "FDAI 운영 사상": "FDAI Principle",
    "실측 근거 요약": "Live Evidence Summary",
    "정책 ID": "Policy ID",
    "데이터군": "Fact Family",
    "목적": "Purpose",
    "보관 등급": "Archive Class",
    "삭제 방식": "Deletion Method",
    "역할 할당 (RBAC)": "Role Assignment (RBAC)",
    "서브넷": "Subnet",
    "관리 ID": "Managed Identity",
    "공용 IP": "Public IP",
    "프라이빗 DNS 영역 링크": "Private DNS Zone Link",
    "프라이빗 DNS 영역 그룹": "Private DNS Zone Group",
    "프라이빗 DNS 영역": "Private DNS Zone",
    "Log Analytics 작업 영역": "Log Analytics Workspace",
    "NAT 게이트웨이": "NAT Gateway",
    "Azure 구독": "Azure Subscription",
    "네트워크 워처": "Network Watcher",
    "취약한 의존성 패키지": "Vulnerable Dependency Package",
    "보안 설정 오류": "Security Misconfiguration",
    "민감 정보 노출": "Exposed Secret",
    "보안 취약점 항목": "Security Vulnerability Finding",
    "표지·핵심 요약·차트·무결성 확인 코드가 포함된 운영 보고서 PDF를 로컬에 즉시 저장합니다. (기존 기록 미변경)":
      "Downloads an operational report PDF with cover, summary, charts, and integrity code locally. (No records modified)",
    "보고서 추가 내보내기": "Additional Report Exports",
    "JSON·Markdown 파일 저장 또는 문서 확인 코드(SHA-256)·고유 링크를 복사합니다. (읽기 전용)":
      "Export as JSON/Markdown or copy the SHA-256 verification code or permalink. (Read-only)",
    "보고서 내보내기 옵션": "Report export options",
    "운영 이력에서 자세히 보기": "Inspect in Operational Ledger",
    "보고서 집계 출처인 변경 불가 운영 이력 화면으로 이동합니다. (읽기 전용)":
      "Navigates to the immutable operational ledger that sources this report. (Read-only)",
    "보고서에 포함된 담당자 승인 대기 요청 목록으로 이동합니다.":
      "Navigates to the pending steward approval requests included in this report.",
    "장애 대응 현황 이동": "Open Incident Status",
    "진행 중 및 최근 장애 대응 화면으로 이동합니다.": "Opens active and recent incident response views.",
    "자산 관계도 이동": "Open Asset Topology",
    "연결된 클라우드 자산과 의존성 관계도를 조회합니다. (읽기 전용)":
      "Inspects connected cloud assets and dependency topology. (Read-only)",
    "AI에게 보고서 핵심 질문": "Ask AI About Report Highlights",
    "선택한 운영 보고서의 기간·범위·핵심 리스크 질문을 AI 채팅 입력창에 자동으로 채웁니다.":
      "Pre-fills the AI chat input with key risk questions for the selected report window and scope.",
    "보고서 라이브러리": "Report Library",
    "FDAI 클라우드 운영 현황 보고서": "FDAI Cloud Operations Status Report",
    "범위: 전체 연결 범위 (불러오는 중...)": "Scope: All Connected Scopes (Loading...)",
    "목록 접기": "Hide List",
    "목록 펼치기": "Show List",
    "JSON 파일 내보내기": "Export JSON File",
    "Markdown 내보내기": "Export Markdown",
    "문서 확인 코드(SHA-256) 복사": "Copy Integrity Code (SHA-256)",
    "보고서 고유 링크 복사": "Copy Report Permalink",
    "핵심 분석 요약": "Key Analysis Summary",
    "실제 수집 데이터 기준": "Based on live collected data",
    "4대 운영 영역 현황": "4 Operational Pillars Status",
    "안정성 · 변경 안전 · 보안 · 자산": "Resilience · Change Safety · Security · Assets",
    "시각화 분석": "Visual Analytics",
    "통제 비중 · 자산 분포 · 리스크 · 점검 완료율": "Control Mix · Asset Distribution · Risks · Coverage",
    "우선순위 순": "By priority",
    "핵심 수집 지표": "Key Collected Metrics",
    "컬럼 클릭 정렬 지원": "Click columns to sort",
    "미수집 값은 0으로 표시하지 않음": "Uncollected values are never shown as 0",
    "0개 출처": "0 sources",
    "계산 중...": "Computing...",
    "데이터 출처 구분": "Data Source Classification",
    "상태 변경 권한": "State Mutation Authority",
    "없음 (읽기 전용 조회만 표시)": "None (Read-only view)",

    /* ===== Rust API (repos/evidence.rs & domains/evidence.rs) ===== */
    "FDAI 운영 플랫폼": "FDAI Operations Platform",
    "플랫폼 시스템": "Platform System",
    "가상 머신 환경 태그 필수 정책": "VM Required Environment Tag Policy",
    "가상 머신 필수 environment 태그 기준": "VM Required Environment Tag Standard",
    "필수 태그 자동 추가": "Auto-add Required Tags",
    "AKS 클러스터": "AKS Cluster",
    "컨테이너 레지스트리": "Container Registry",
    "승인 요청 기한 만료·차단": "Approval Request Expired & Blocked",
    "관측 캠페인 상태 전이": "Observation Campaign State Transition",
    "통합 위험 게이트 평가": "Unified Risk Gate Evaluation",
    "원인 분석 가설 도출": "RCA Hypothesis Derived",
    "근거 부족으로 조치 보류": "Action Held (Insufficient Evidence)",
    "정책 준수 확인 완료": "Policy Compliance Verified",
    "과거 유사 사례 비교 평가": "Historical Case Similarity Evaluation",
    "T0 OPA 정책 규칙 평가": "T0 OPA Policy Rule Evaluation",
    "T0 정책 평가": "T0 Policy Eval",
    "정책·이상 항목 탐지": "Policy / Anomaly Finding Detected",
    "인벤토리 동기화": "Inventory Sync",
    "정기 관측 캠페인": "Scheduled Observation Campaign",
    "전체 정책 규칙 (OPA Rego)": "All Policy Rules (OPA Rego)",
    "AKS 비공개 클러스터 구성 기준": "AKS Private Cluster Standard",
    "스토리지 프라이빗 엔드포인트 필수 기준": "Storage Private Endpoint Required Standard",
    "리소스 태그 정책 기준": "Resource Tag Policy Standard",
    "필수 environment 태그 기준": "Required Environment Tag Standard",
    "디스크 스냅샷 정책 기준": "Disk Snapshot Policy Standard",
    "가용성 영역 이중화 기준": "Availability Zone Redundancy Standard",
    "DDoS 보호 정책 기준": "DDoS Protection Policy Standard",
    "공용 접근 차단 기준": "Public Access Block Standard",
    "운영자 (Console)": "Operator (Console)",
    "워크플로 실행 시작": "Workflow Execution Started",
    "워크플로 실행 완료": "Workflow Execution Completed",
    "워크플로 실행 실패": "Workflow Execution Failed",
    "승인 또는 후속 응답 대기": "Awaiting Approval or Follow-up",
    "실행 단계 시작": "Execution Step Started",
    "실행 단계 완료": "Execution Step Completed",
    "자동 롤백 복구 완료": "Auto-Rollback Recovery Completed",
    "운영 이상(인시던트) 감지": "Operational Incident Detected",
    "운영 상태 관측 기록": "Operational State Observation Recorded",
    "안전 롤백 복구": "Safe Rollback Recovery",
    "안전 조치 실행": "Safe Action Execution",
    "담당자 인수인계 관측": "Steward Handover Observation",
    "워크플로 실행 단계 기록": "Workflow Execution Step Recorded",
    "원인 분석 기록": "RCA Record",
    "운영 감사 이벤트 기록": "Operational Audit Event Recorded",
    "PostgreSQL 직접 쿼리 도구 접속 금지 기준": "PostgreSQL Direct Query Tool Prohibition Standard",
    "AKS 아웃바운드 커넥터 비공개 클러스터 관측기": "AKS Outbound Connector Private Cluster Observer",
    "가상 머신 관리 ID 할당 기준": "VM Managed Identity Assignment Standard",
    "관리 ID 자동 할당": "Auto-assign Managed Identity",
    "인스턴스 확장": "Scale Instance",
    "유사 과거 사례 없음": "No similar historical cases",
    "일치하는 자동화 규칙 없음": "No matching automation rules",
    "구성 기준선 이탈 정책 위반이 감지되었습니다.": "Configuration baseline drift policy violation detected.",
    "구성 기준선 이탈(Config Drift) 정책 위반이 감지되었습니다.":
      "Configuration baseline drift (Config Drift) policy violation detected.",
    "정책 차단": "Policy Blocked",
    "판단 보류": "Judgment Held",
    "운영 정책 이벤트": "Operational Policy Event",
    "조치 실행": "Execute Action",
    "평가 완료": "Evaluated",
    "안전 롤백": "Safe Rollback",
    "조치 기록": "Action Recorded",
    "일치 규칙 없음": "No matching rules",
    "원장 기록 완료": "Ledger Sealed",
    "대상 미지정": "Target Unspecified",
    "대상 리소스 미지정": "Target Resource Unspecified",
    "표준 거버넌스": "Standard Governance",
    "운영 실행 흐름": "Operational Execution Flow",
    "운영 배포 승인": "Production Deployment Approval",
    "정책 · 위험 평가": "Policy & Risk Evaluation",
    "담당자 승인 확인": "Steward Approval Check",
    "T2 AI 검토": "T2 AI Review",
    "T1 유사사례": "T1 Precedent",
    "워크플로 제어": "Workflow Control",
    "관측·기록": "Observe & Record",
    "요청": "Requested",
    "봉인 완료": "Sealed",
    "무결성 경고": "Integrity Warning",
    "기록됨": "Recorded",
    "1. 감지·관측": "1. Detect & Observe",
    "감지·관측": "Detect & Observe",
    "2. 정책·위험 평가": "2. Policy & Risk Eval",
    "정책·위험 평가": "Policy & Risk Eval",
    "미수행": "Not Run",
    "3. 담당자 승인": "3. Steward Approval",
    "담당자 승인": "Steward Approval",
    "승인 차단": "Approval Blocked",
    "승인 완료": "Approved",
    "미요청": "Not Requested",
    "4. 안전 실행": "4. Safe Execution",
    "안전 실행": "Safe Execution",
    "실행 기록됨": "Execution Recorded",
    "미실행": "Not Executed",
    "5. 독립 효과 검증": "5. Independent Verification",
    "독립 효과 검증": "Independent Verification",
    "검증 대기": "Awaiting Verification",
    "6. 운영 이력 봉인": "6. Ledger Sealing",
    "운영 이력 봉인": "Ledger Sealing",
    "운영 이벤트": "Operational Event",
    "운영 기록": "Operational Record",
    "기록 완료": "Recorded",
    "읽기 전용 · 감시": "Read-only · Shadow",
    "승인 경계 적용": "Approval Boundary Applied",
    "진행됨": "Progressed",
    "승인 단계": "Approval Stage",
    "구성 기준선 편차(Drift) 감지 및 정합성 확인": "Configuration Drift Detected & Consistency Check",
    "데이터베이스 커넥션 풀 포화 감지": "Database Connection Pool Saturation Detected",
    "CPU 사용률 임계치 초과 감지": "CPU Utilization Threshold Exceeded",
    "메모리 사용률 급증 및 압박 감지": "Memory Utilization Surge & Pressure Detected",
    "응답 지연 및 시간 초과 급증 감지": "Latency & Timeout Surge Detected",
    "대응 중": "Responding",
    "완화됨": "Mitigated",
    "근거 보류": "Evidence Held",
    "조사 중": "Investigating",
    "웹 콘솔": "Web Console",
    "전달 대기": "Delivery Pending",
    "전달 실패": "Delivery Failed",
    "미측정 (무결성 검사 미수행)": "Not Measured (Integrity check not run)",
    "운영 거버넌스 정책": "Operations Governance Policy",
    "권장 조치 실행": "Execute Recommended Action",
    "운영 이상 대응 진행 중": "Operational incident response in progress",
    "서비스 회복탄력성 (전체 범위 기준)": "Service Resilience (All scopes)",
    "즉시 검토": "Immediate Review",
    "애플리케이션 보안 및 배포 안전성": "Application Security & Deployment Safety",
    "자동 삭제 방지 보관": "Auto-Delete Protection Retention",
    "운영 이력 무결성": "Operational Ledger Integrity",
    "명시적 승인 필요": "Explicit approval required",
    "자동 점검 감지": "Auto-check detected",
    "중기 · 비용 관리 연동": "Mid-term · Cost Management Integration",
    "구독별 비용 내보내기 저장소를 연결해 비용 관리 지표를 활성화하세요.":
      "Connect subscription cost export storage to enable cost governance metrics.",
    "구독별 실지출·유휴 절감 가시성 확보": "Gain visibility into actual spend and idle savings per subscription",
    "단기 · 즉시 보완": "Short-term · Immediate Action",
    "핵심 운영 리소스 그룹부터 상태 변경 수집 파이프라인의 완전성 검증을 우선 완료하세요.":
      "Prioritize verifying state-transition ingestion completeness starting with critical resource groups.",
    "핵심 워크로드 상태 변경 탐지 완결성 확보": "Ensure complete state-transition detection for critical workloads",
    "중기 · 정책 활성화": "Mid-term · Policy Activation",
    "외부 웹 자료 수집 정책 활성화 시 3종 확인 지문(화면 구조·텍스트·스크린샷)을 함께 기록하세요.":
      "When enabling external web capture policies, record all 3 verification fingerprints (DOM, text, screenshot).",
    "외부 웹 자료 위변조 검증 및 악성 입력 차단": "Verify external web content integrity and block malicious inputs",
    "코드 보안 스캔 데이터 미수집": "Code security scan data uncollected",
    "안정 운영": "Stable Operations",
    "연결된 클라우드 자산": "Connected Cloud Assets",
    "스캔 데이터 미수집": "Scan data uncollected",
    "코드 보안 스캔 결과": "Code Security Scan Results",
    "격리 브라우저 수집 자료": "Isolated Browser Captures",
    "외부 클라우드 과금 원천": "External Cloud Billing Source",
    "미연동": "Not Connected",
    "무결성 미수집": "Integrity uncollected",
    "변경 불가 운영 이력 위변조 점검": "Immutable Ledger Tamper Check",
    "연결된 자산 범위 현황": "Connected Asset Scope Status",
    "자산 현황 관리": "Asset Inventory Management",
    "장애 현황 및 원인 분석": "Incident Status & Root Cause Analysis",
    "원인 분석 · 상태 모니터링": "RCA & State Monitoring",
    "웹 수집 · 알림 전달 기록": "Browser Evidence & Notification Delivery",
    "정책·보안 점검 · 알림·소통 관리": "Policy/Security Checks · Notification Delivery",
    "데이터 보관 정책": "Data Retention Policy",
    "데이터 보관 정책 (읽기 전용 · 전체 설치 범위)": "Data Retention Policy (Read-only · Installation-wide)",
    "보관 정책은 플랫폼 전체 범위에 일괄 적용됩니다.": "Retention policies apply uniformly across the platform.",
    "외부 과금·청구서 대조 데이터는 아직 연동 전이므로 비용 정합성 지표는 0으로 표시하지 않고 미수집으로 유지합니다.":
      "External billing/invoice reconciliation data is not yet connected, so cost reconciliation metrics remain uncollected instead of 0.",
    "등록된 보관 정책": "Registered Retention Policies",
    "보관 정책 목록 실제 기준 (전체 범위)": "Live retention policy catalog (All scopes)",
    "자동 삭제 방지 정책": "Auto-Delete Protection Policies",
    "미구성 시 기본 안전 보관": "Default safe retention when unconfigured",
    "외부 청구서 대조": "External Invoice Reconciliation",
    "외부 과금 데이터 미연동": "External billing data not connected",
    "외부 청구서 내보내기": "External Invoice Export",
    "연동 전": "Not Connected",
    "선택 범위 자산": "Assets in Selected Scope",
    "식별된 구독 · 리소스 그룹": "Identified Subscriptions & Resource Groups",
    "연동 운영 이력 기록": "Linked Operational Ledger Records",
    "연결 구독 범위": "Connected Subscription Scopes",

    /* ===== JS 01~08 UI, Toasts, Empty States, Drawers, PDF, Markdown ===== */
    "Sample 체험 모드로 전환했습니다.": "Switched to Sample preview mode.",
    "표시할 데이터가 없습니다": "No data to display",
    "전체 기간": "All Time",
    "실시간": "Live",
    "공유할 선택 항목이 없습니다.": "No selected item to share.",
    "클립보드 권한이 제한되어 자동 복사에 실패했습니다. 항목을 선택해 직접 복사해 주세요.":
      "Clipboard permission restricted. Please select and copy manually.",
    "이 환경에서는 자동 복사가 지원되지 않습니다. 지문 영역을 직접 선택해 복사해 주세요.":
      "Auto-copy is not supported in this environment. Please select and copy the fingerprint manually.",
    "브라우저 제한": "Browser restriction",
    "Odin · 자율 통제": "Odin · Autonomous Control",
    "Var · 위험 평가": "Var · Risk Evaluation",
    "Heimdall · 장애 탐지": "Heimdall · Incident Detection",
    "Mimir · 원인 분석": "Mimir · Root Cause Analysis",
    "Forseti · 보안 정책": "Forseti · Security Policy",
    "Bragi · 알림 전달": "Bragi · Notification Delivery",
    "Thor · 안전 실행": "Thor · Safe Execution",
    "Vidar · 효과 검증": "Vidar · Effect Verification",
    "운영 이력 (Saga)": "Audit Ledger (Saga)",
    "정책 심의 엔진 (Forseti)": "Policy Engine (Forseti)",
    "관측 수집기 (Heimdall)": "Observer (Heimdall)",
    "이벤트 수집기 (Huginn)": "Event Collector (Huginn)",
    "원인 분석 엔진 (Mimir)": "RCA Engine (Mimir)",
    "승인 워크플로 (Var)": "Approval Workflow (Var)",
    "격리 실행기 (Thor)": "Isolated Executor (Thor)",
    "독립 효과 검증 (Vidar)": "Effect Verification (Vidar)",
    "제어 루프 엔진 (Odin)": "Control Loop (Odin)",
    "알림 · 내레이터 (Bragi)": "Narrator & Alerts (Bragi)",
    "온톨로지 · 메모리 (Muninn)": "Ontology & Memory (Muninn)",
    "학습 엔진 (Norns)": "Learning Engine (Norns)",
    "비용 거버넌스 (Njord)": "Cost Governance (Njord)",
    "용량 · 예측 (Freyr)": "Capacity & Forecast (Freyr)",
    "카오스 검증 (Loki)": "Chaos Verification (Loki)",
    "감사 기록 주체": "Audit Recorder",

    /* PDF / Report / Scorecard */
    "감시 전용 비중": "Shadow-Only Share",
    "관측 연결 자산": "Observed Connected Assets",
    "탐지 완료 확인": "Detection Verified",
    "핵심 실측치": "Key Live Metric",
    "실측": "Live",
    "원장 기준": "Ledger Basis",
    "미계산": "Uncomputed",
    "실제 운영 기준 · LIVE": "Live Operations · LIVE",
    "시연용 예시 · SAMPLE": "Demo Preview · SAMPLE",
    "변경 불가 운영 이력과 실시간 연결 자산 데이터를 기반으로 집계된 읽기 전용 운영 분석 보고서입니다.":
      "Read-only operational analysis report aggregated from the immutable ledger and live connected asset telemetry.",
    "KEY TAKEAWAY  ·  핵심 판단 요약": "KEY TAKEAWAY · Executive Summary",
    "SAMPLE EDITION · 본 문서는 시연용 표본 데이터이며 실제 운영 원장을 입증하지 않습니다.":
      "SAMPLE EDITION · This document uses demo sample data and does not attest the live operational ledger.",
    "IN THIS REPORT  ·  보고서 구성 안내": "IN THIS REPORT · Report Structure",
    "핵심 분석 요약 · 4대 운영 영역 · 자동화 통제 모드":
      "Key Analysis Summary · 4 Operational Pillars · Automation Control Mode",
    "규칙 기반 실제 수집 데이터 요약, 영역별 현황 및 최근 기간 통제 비중":
      "Rule-based live telemetry summary, pillar posture, and recent control mode breakdown",
    "우선 조치 · 승인 대기 및 시각화 분석": "Priority Actions · Pending Approvals & Visual Analytics",
    "심각도 우선순위 기반 검토 요청 표, 리소스 그룹 자산 분포(상위 6개) 및 리스크 현황":
      "Severity-prioritized review queue, top 6 resource group asset distribution, and risk overview",
    "영역별 상세 점검 · 미수집 항목 및 문서 위변조 확인 정보":
      "Pillar Check Breakdown · Uncollected Items & Document Integrity Verification",
    "영역별 점검 결과 분해, 미수집 항목 보완 안내 및 SHA-256 문서 위변조 확인 코드":
      "Detailed check results by pillar, uncollected item remediation guide, and SHA-256 verification code",
    "분석 기간": "Analysis Window",
    "기준 시각": "Reference Time",
    "기록 정상 여부": "Integrity Status",
    "실측 원장과 온톨로지 투영에서 도출된 핵심 운영 사실 3가지를 요약합니다.":
      "Summarizes 3 key operational facts derived from the live ledger and ontology projections.",
    "결정론적 실측 사실 기반 · 종합 점수 합성 없음":
      "Based on deterministic live facts · No synthetic composite score",
    "실측 비율 지표만 막대 표기 · 미측정 항목 0 대체 금지":
      "Bars shown only for measured ratios · Unmeasured items never substituted with 0",
    "핵심 실측 지표": "Key Live Metrics",
    "미수집 항목 0 대체 금지": "Never substitute 0 for uncollected items",
    "단위: 건 · 최근 기간 내 변경 불가 운영 이력의 실행 모드별 분포":
      "Unit: records · Execution mode distribution in the immutable ledger for the selected window",
    "진행 중 장애 및 고위험 승인 대기 항목을 우선순위 순으로 정렬했습니다.":
      "Active incidents and high-risk pending approvals sorted by priority.",
    "심각도 우선 정렬 · 승인 대기와 검토 권고 분리":
      "Sorted by severity · Pending approvals separated from review advisories",
    "핵심 사유 및 영향": "Key Reason & Impact",
    "담당 · 시점": "Owner · Timing",
    "기한 미지정": "No deadline",
    "담당 미지정": "Unassigned",
    "기한 초과": "Overdue",
    "* 승인 원칙: 침묵은 승인이 아니며, 모든 승인 대기 항목은 운영 승인자의 명시적 승인 또는 반려가 필요합니다.":
      "* Approval Principle: Unanswered requests are never auto-approved; every pending item requires explicit steward approval or rejection.",
    "* 승인 원칙: 미응답 항목은 자동 승인되지 않으며, 모든 승인 대기 항목은 담당자의 직접 승인 또는 반려가 필요합니다.":
      "* Approval Principle: Unanswered requests are never auto-approved; every pending item requires explicit steward approval or rejection.",
    "실측된 주요 운영·보안 리스크 항목이 집계되었습니다.":
      "Measured operational and security risk items have been aggregated.",
    "리소스 그룹별 자산 집중도와 주요 운영·보안 리스크 분포를 비교합니다.":
      "Compares asset concentration by resource group with operational and security risk distribution.",
    "단위: 개 · 온톨로지 실측 인벤토리": "Unit: assets · Live ontology inventory",
    "주요 운영 · 보안 리스크 현황": "Key Operational & Security Risks",
    "단위: 건 · 실시간 운영·보안 집계": "Unit: items · Live operational & security aggregation",
    "KEY TAKEAWAY · 핵심 해석": "KEY TAKEAWAY · Key Insight",
    "리소스 그룹별 자산 분포": "Asset Distribution by Resource Group",
    "단계별 검증 · 항목 분해 표": "Step-by-Step Verification · Item Breakdown",
    "검증 항목": "Verification Item",
    "실측 결과 요약": "Live Result Summary",
    "검증 상태": "Verification Status",
    "확인 필요": "Needs Review",
    "정상 검증": "Verified",
    "표시할 검증 항목이 없습니다.": "No verification items to display.",
    "수집되지 않은 값은 0으로 표시하지 않음 · 단기/중기 보완 계획":
      "Uncollected values are never shown as 0 · Short/Mid-term remediation plan",
    "중기 · 차기 스프린트": "Mid-term · Next Sprint",
    "데이터 수집 출처 및 문서 위변조 확인 정보": "Data Sources & Document Integrity Verification",
    "읽기 전용 조회 · 변경 불가 운영 이력": "Read-only query · Immutable operational ledger",
    "문서 위변조 확인 코드 (SHA-256 · 내보내기 시점 기준)":
      "Document Integrity Code (SHA-256 · At Export Time)",
    "권한 경계: 변경 권한 없음 (읽기 전용 · 공식 전자서명이 아닌 문서 변경 확인용 코드)":
      "Authority Boundary: No mutation rights (Read-only · Tamper-detection checksum, not a legal e-signature)",

    /* Audit JS 03 & 04 */
    "표시할 감사 기록이 없습니다.": "No audit records to display.",
    "승인 · 권한 주체": "Approver · Authority",
    "발생 시각": "Occurred At",
    "수집된 감사 기록이 없습니다.": "No collected audit records.",
    "연관 기록이 없습니다.": "No correlated records.",
    "원본 JSONB 원장 레코드": "Raw JSONB Ledger Record",
    "이전 기록 없음": "No previous record",
    "발동 규칙": "Triggered Rule",
    "규칙 미매칭": "No Rule Matched",
    "제안 · 수행 조치": "Proposed / Executed Action",
    "심각도 · 실행 방식": "Severity · Execution Mode",
    "발생 시각 (로컬)": "Occurred At (Local)",
    "① 의도 기록": "① Intent Recorded",
    "계획·잠금": "Plan & Lock",
    "② 실행": "② Execute",
    "안전 전달": "Safe Dispatch",
    "③ 독립 관측": "③ Independent Verification",
    "효과 확인": "Effect Check",
    "④ 종결": "④ Closure",
    "원장 봉인": "Ledger Sealed",
    "현재 단계": "Current Stage",
    "변경 전 (실행 전 상태)": "Before (Pre-Execution State)",
    "변경 후 (실행·판정 결과)": "After (Execution / Verdict)",
    "변경 전 · 후 Diff 비교": "Before & After Diff Comparison",
    "원장 시퀀스 번호": "Ledger Sequence #",
    "사건 추적 번호": "Correlation ID",
    "원본 대상 참조": "Raw Target Reference",
    "발동 규칙 ID": "Triggered Rule ID",
    "원본 조치 키": "Raw Action Key",
    "승인 요청 ID": "Approval Request ID",
    "기록 시각 (UTC 원본)": "Recorded At (Raw UTC)",
    "무결성 주의 · 펼쳐서 확인": "Integrity Alert · Expand to inspect",
    "이전 연결 기록으로 이동": "Jump to Previous Linked Record",
    "이전 체인 기록 조회": "Query Previous Chain Record",
    "수집된 감사 기록 0건": "0 collected audit records",
    "미측정: 비율을 0으로 대체하지 않음": "Not measured: ratios are never substituted with 0",
    "관측 · 감시": "Observe · Shadow",
    "실행 · 복구": "Execute · Rollback",
    "PostgreSQL 운영 이력 불러오는 중...": "Loading PostgreSQL operational ledger...",
    "실시간 운영 이력을 불러오는 중입니다...": "Loading live operational ledger...",
    "감사 기록 불러오는 중...": "Loading audit records...",
    "PostgreSQL 운영 이력에서 실측 데이터를 조회하고 있습니다.":
      "Querying live records from the PostgreSQL operational ledger.",
    "실시간 원천에 연결되지 않았습니다.": "Not connected to live data source.",
    "실시간 운영 이력에 연결할 수 없습니다": "Unable to connect to live operational ledger",
    "운영 이력 미측정": "Operational ledger not measured",
    "현재 조건과 일치하는 감사 기록이 없습니다.": "No audit records match the current filters.",
    "무결성 점검 필요": "Integrity check required",
    "현재 운영 원장에 수집된 감사 기록이 없습니다 (0건 · 실측).":
      "No audit records collected in the live ledger (0 records · live).",
    "선택한 검색어·필터 조건과 일치하는 감사 기록이 없습니다.":
      "No audit records match the selected search or filters.",
    "수집된 감사 기록 없음 (0건)": "No Collected Audit Records (0)",
    "조건에 맞는 감사 기록이 없습니다": "No Matching Audit Records",
    "필터 결과 없음": "No filter results",
    "표시할 감사 기록 없음": "No audit records to display",
    "외부 감사관용 위변조 방지 지문 검증 영역을 열었습니다.":
      "Opened the tamper-evident fingerprint verification disclosure for auditors.",
    "초기화됨 ✓": "Reset ✓",
    "감사 로그 필터를 모두 초기화했습니다.": "Reset all audit log filters.",
    "갱신됨 ✓": "Refreshed ✓",
    "운영 이력과 무결성 상태를 최신화했습니다.": "Refreshed operational ledger and integrity status.",
    "불러오는 중...": "Loading...",
    "복사할 감사 기록이 없습니다.": "No audit record to copy.",
    "SHA-256 위변조 방지 지문을 복사했습니다.": "Copied SHA-256 tamper-evident fingerprint.",
    "내보낼 감사 기록이 없습니다.": "No audit record to export.",
    "감사 증적 단건 JSON을 내보냈습니다.": "Exported single audit evidence JSON.",
    "저장됨 ✓": "Saved ✓",
    "이동됨 ✓": "Navigated ✓",
    "이전 기록 조회 중...": "Loading previous record...",

    /* Trace & RCA JS 04 */
    "표시할 실행 단계가 없습니다.": "No execution spans to display.",
    "수집 항목 없음": "No collected items",
    "조회된 실행 추적 기록이 없습니다.": "No execution trace records found.",
    "선택된 실행 단계가 없습니다.": "No execution span selected.",
    "워크플로와 운영 이력에서 단계별 실행 흐름을 조회하고 있습니다.":
      "Querying step-by-step execution flows from workflows and the operational ledger.",
    "실행 추적 미측정": "Execution trace not measured",
    "경고": "Warning",
    "승인 기록": "Approval Recorded",
    "연동됨": "Linked",
    "현재 연동됨": "Currently Linked",
    "계통 단계": "Lineage Stage",
    "클릭하면 상단 실행 단계와 양방향 강조됩니다":
      "Click to bidirectionally highlight the corresponding execution span above",
    "원본 이벤트 키": "Raw Event Key",
    "원본 기록 출처": "Raw Record Source",
    "원본 단계 ID": "Raw Step ID",
    "연결 운영 이력 번호": "Linked Ledger Sequence #",
    "기록 시각 (로컬)": "Recorded At (Local)",
    "선택 Span Payload (JSON)": "Selected Span Payload (JSON)",
    "운영 이력에서 상세 확인": "Inspect in Operational Ledger",
    "이 사건의 원인 분석 보기": "View Root Cause Analysis",
    "영향 리소스 관계도 보기": "View Affected Resource Topology",
    "AI에게 이 단계 근거 물어보기": "Ask AI About This Span",
    "실행 추적 데이터를 갱신했습니다.": "Refreshed execution trace data.",
    "선택한 사건의 실행 추적 워터폴과 데이터 계통을 갱신했습니다.":
      "Refreshed the execution waterfall and decision lineage for the selected event.",
    "조회할 사건 추적 ID를 입력해 주세요. (예: corr-8a91f)":
      "Enter a correlation ID to look up (e.g., corr-8a91f).",
    "형식 오류: 영문·숫자와 - _ . : 만 입력할 수 있습니다 (.. 불가).":
      "Invalid format: only alphanumeric characters and - _ . : are allowed (no '..').",
    "조회 요청 ✓": "Query Sent ✓",
    "실행 추적 기록을 조회했습니다.": "Queried execution trace records.",
    "선택한 실행 추적 워터폴을 열었습니다.": "Opened the selected execution trace waterfall.",
    "Sample 모드에서 해당 사건 추적 번호를 찾을 수 없습니다.":
      "Correlation ID not found in Sample mode.",
    "최근 실행 추적 목록으로 복귀했습니다.": "Returned to the recent execution trace list.",
    "형식 오류: 영문·숫자와 - _ . : 만 입력할 수 있습니다.":
      "Invalid format: only alphanumeric characters and - _ . : are allowed.",
    "복사할 사건 추적 번호가 없습니다.": "No correlation ID to copy.",
    "사건 추적 번호를 복사했습니다.": "Copied correlation ID.",
    "수집된 원인 분석 사건 없음": "No Collected RCA Cases",
    "표시할 원인 분석 사건이 없습니다.": "No RCA cases to display.",
    "수집된 원인 분석 사건이 없습니다.": "No collected RCA cases.",
    "선택된 인과 노드가 없습니다.": "No causal node selected.",
    "원인 제외 이벤트 (0)": "Excluded Events (0)",
    "근거 인용 항목이 없습니다.": "No evidence citations.",
    "실측 사건이 기록되면 읽기 전용 근거와 후속 연계가 표시됩니다.":
      "Read-only evidence and follow-up links will appear once live incidents are recorded.",
    "근거 부족 보류 원칙": "Insufficient-Evidence Hold Principle",
    "수집된 사건이 없거나 근거가 부족할 때 원인을 추측하지 않습니다.":
      "Never guesses a root cause when no incidents are collected or evidence is insufficient.",
    "원인 분석 불러오는 중...": "Loading root cause analysis...",
    "실시간 장애 원장 및 상태 전이 기록에서 분석 데이터를 조회하고 있습니다.":
      "Querying analysis data from the live incident ledger and state transition records.",
    "원인 분석 미측정": "RCA not measured",
    "수집된 원인 분석(RCA) 사건 없음": "No Collected RCA Cases",
    "현재 인시던트 운영 원장에 기록된 원인 분석 사건이 없습니다.":
      "No RCA cases are currently recorded in the incident ledger.",
    "선행 노드": "Upstream Node",
    "후행 노드": "Downstream Node",
    "부족": "Insufficient",
    "원천 지표가 수집되지 않아 인과 전파 확정이 보류된 구간입니다.":
      "Causal propagation held because source metrics were not collected.",
    "시간 선행성과 온톨로지 의존 경로가 함께 검증된 인과 전파 엣지입니다.":
      "Causal propagation edge verified by both temporal precedence and ontology dependency.",
    "클릭해 다음 단계 근거 보기 · 상관관계 ≠ 인과관계":
      "Click to view next-stage evidence · Correlation ≠ Causation",
    "보류": "Held",
    "동시 발생한 원인 제외 이벤트가 기록되지 않았습니다.":
      "No concurrent excluded events recorded.",
    "동시 발생했으나 인과 경로 없음 · 클릭하여 상세 확인":
      "Concurrent but no causal path · Click for details",
    "기술 상세 (제외 근거 스니펫 · JSON)": "Technical Details (Exclusion Evidence · JSON)",
    "RCA 원인 제외 근거 스니펫 (JSON)": "RCA Exclusion Evidence Snippet (JSON)",
    "관련 없는 이벤트 (원인 제외)": "Unrelated Events (Excluded)",
    "사건 ID": "Case ID",
    "노드 식별자": "Node ID",
    "RCA 근거 스니펫 (JSON)": "RCA Evidence Snippet (JSON)",
    "해당 원인 분석 사건의 연관 운영 이력을 필터링했습니다.":
      "Filtered operational ledger records linked to this RCA case.",
    "원인 분석": "Root Cause Analysis",

    /* Browser Evidence & Conversation Search JS 05 */
    "웹 수집 기록 필터를 초기화했습니다.": "Reset browser evidence filters.",
    "격리 브라우저 수집 보관소에서 실측 아티팩트를 조회하고 있습니다.":
      "Querying live artifacts from the isolated browser evidence vault.",
    "실시간 웹 수집 기록을 불러오는 중입니다...": "Loading live browser evidence...",
    "웹 수집 기록 미측정": "Browser evidence not measured",
    "조건에 맞는 웹 수집 기록 없음": "No Matching Browser Evidence",
    "필터를 초기화하거나 다른 검색 조건을 입력해 아티팩트를 선택하세요.":
      "Reset filters or enter different search criteria to select an artifact.",
    "일치 항목 없음": "No matches",
    "조건에 맞는 웹 수집 기록이 없습니다.": "No browser evidence matches the current filters.",
    "수집 기록": "Captured Evidence",
    "원문 비노출": "Raw Content Hidden",
    "3종 검증 지문 상태": "3 Verification Fingerprints Status",
    "스크린샷": "Screenshot",
    "텍스트": "Text",
    "화면 구조": "DOM Structure",
    "신뢰할 수 없는 외부 웹 콘텐츠에서 지시문 탈취 시도가 감지되어 원문 실행을 차단했으며 자동 조치 권한을 부여하지 않습니다.":
      "Instruction-hijacking attempt detected in untrusted external web content; raw execution blocked and no autonomous authority granted.",
    "화면 구조 지문": "DOM Structure Fingerprint",
    "가시 텍스트 지문": "Visible Text Fingerprint",
    "스크린샷 이미지 지문": "Screenshot Image Fingerprint",
    "아티팩트 검증 지문 메타 (원문 비노출 · JSON)":
      "Artifact Verification Fingerprint Metadata (Raw Hidden · JSON)",
    "현재 저장된 웹 수집 아티팩트가 없습니다.": "No browser evidence artifacts stored.",
    "웹 수집 아티팩트 지문을 복사했습니다.": "Copied browser artifact fingerprint.",
    "대화 코드 스니펫": "Conversation Code Snippet",
    "선택된 대화 없음": "No conversation selected",
    "표시할 대화 이력이 없습니다.": "No conversation history to display.",
    "앞뒤 문맥 (0턴)": "Context (0 turns)",
    "표시할 대화 스레드가 없습니다.": "No conversation thread to display.",
    "참조 근거 없음": "No referenced evidence",
    "연결된 실행 기록 없음": "No linked execution records",
    "연결된 장애 카드 없음": "No linked incident card",
    "대화 전달 이력 불러오는 중...": "Loading conversation delivery history...",
    "실시간 대화 이력을 불러오는 중입니다...": "Loading live conversation history...",
    "알림 전송 이력 원장에서 실측 데이터를 조회하고 있습니다.":
      "Querying live data from the notification delivery ledger.",
    "실시간 대화 원천 미연결": "Live conversation source disconnected",
    "대화 이력 미측정": "Conversation history not measured",
    "실시간 대화 이력 원천에 연결할 수 없습니다": "Unable to connect to live conversation source",
    "수집된 대화 전달 기록이 없습니다 (0건 · 실측).":
      "No conversation delivery records collected (0 · live).",
    "검색어 또는 역할 필터와 일치하는 대화 이력이 없습니다.":
      "No conversations match the search query or role filter.",
    "일치하는 대화 없음": "No matching conversations",
    "일치 없음": "No match",
    "수집된 대화 전달 기록 없음 (0건)": "No Collected Conversation Records (0)",
    "조건과 일치하는 대화 이력이 없습니다": "No Matching Conversations",
    "검색 결과 없음": "No search results",
    "이전 문맥 턴": "Previous Context Turns",
    "이후 문맥 턴": "Following Context Turns",
    "연관 실행 추적 열기": "Open Linked Execution Trace",
    "관련 운영 이력 보기": "View Related Audit Records",
    "관련 장애 카드": "Linked Incident Card",
    "장애 대응 화면 열기": "Open Incident Response",
    "대화 검색 조건을 초기화했습니다.": "Reset conversation search filters.",
    "대화 이력": "Conversation History",

    /* Reports JS 06 */
    "수집된 분포 항목이 없어 빈 트랙으로 표시합니다.":
      "No distribution items collected; displaying empty track.",
    "수집된 분포 항목이 없습니다 (0건).": "No distribution items collected (0).",
    "클릭하여 해당 리소스 그룹으로 보고서 범위 필터링":
      "Click to filter report scope by this resource group",
    "클릭하여 하단 세부 점검 항목 강조": "Click to highlight detailed check items below",
    "모든 수집 항목이 0건 또는 미수집 상태입니다.": "All collected items are 0 or uncollected.",
    "전체 합계": "Total",
    "선택된 보고서 없음": "No report selected",
    "표시할 운영 보고서가 없습니다.": "No operational reports to display.",
    "실측 상태": "Live Status",
    "수집된 운영 보고서 데이터가 없습니다.": "No operational report data collected.",
    "실측 원장 및 온톨로지 투영을 집계하고 있습니다.":
      "Aggregating live ledger and ontology projections.",
    "보고서 라이브러리 (미측정)": "Report Library (Not Measured)",
    "실시간 운영 보고서 미연결": "Live operational reports disconnected",
    "운영 보고서 미측정": "Operational reports not measured",
    "수집된 운영 보고서가 없습니다 (0건 · 실측).":
      "No operational reports collected (0 · live).",
    "검색어·필터 조건과 일치하는 보고서가 없습니다.":
      "No reports match the search or filter criteria.",
    "생성된 운영 보고서 없음 (0건)": "No Generated Reports (0)",
    "일치하는 보고서가 없습니다": "No Matching Reports",
    "표시할 운영 보고서 없음": "No operational reports to display",
    "실제 운영 데이터 기준": "Live operational data basis",
    "시연용 예시 데이터": "Demo sample data",
    "영역 지표": "Pillar Metric",
    "수집되지 않은 항목은 0%로 대체하지 않고 미측정 트랙으로 표기합니다.":
      "Uncollected items are shown as unmeasured tracks rather than 0%.",
    "지정 필요": "Needs assignment",
    "실제 운영 이력": "Live operational ledger",
    "단위: 건 · 미수집 0 표시 금지": "Unit: records · Never display 0 for uncollected",
    "점검 완료율 · 보관 · 무결성 현황": "Check Coverage · Retention · Integrity",
    "실측 비율": "Measured Ratio",
    "SHA-256 계산 중...": "Computing SHA-256...",
    "보고서 검색어를 초기화했습니다.": "Cleared report search query.",
    "복사할 보고서가 없습니다.": "No report to copy.",
    "콘텐츠 무결성 해시(SHA-256)를 복사했습니다.": "Copied content integrity hash (SHA-256).",
    "내보낼 보고서가 없습니다.": "No report to export.",
    "## 핵심 분석 요약": "## Key Analysis Summary",
    "## 의사결정 · 검토 요청": "## Decisions & Review Requests",
    "| 구분 | 사항 | 사유 및 영향 | 담당 · 기한 |": "| Category | Item | Reason & Impact | Owner · Deadline |",
    "## 핵심 지표": "## Key Metrics",
    "## 검증 항목 분해": "## Verification Breakdown",
    "| 항목 | 담당 | 결과 | 기준 시각 |": "| Item | Owner | Result | As Of |",
    "## 데이터 출처 연결 상태": "## Data Source Connectivity",
    "인쇄할 보고서가 없습니다.": "No report to print.",
    "인쇄 준비 중...": "Preparing print...",
    "인쇄 대화상자에서 'PDF로 저장'을 선택하면 텍스트 검색 가능한 벡터 PDF가 저장됩니다.":
      "Choose 'Save as PDF' in the print dialog to save a text-searchable vector PDF.",
    "인쇄 · 벡터 PDF": "Print · Vector PDF",
    "다운로드할 보고서가 없습니다.": "No report to download.",
    "PDF 생성 중...": "Generating PDF...",
    "다시 시도해 주세요.": "Please try again.",
    "구독: 전체 Azure 구독 (3 · Sample)": "Subscription: All Azure Subscriptions (3 · Sample)",
    "기간: 최근 7일 (2026-W48)": "Window: Last 7 Days (2026-W48)",
    "기간: 최근 30일 (2026-11)": "Window: Last 30 Days (2026-11)",
    "기간: 최근 90일 (Q4)": "Window: Last 90 Days (Q4)",
    "김운영 (승인자)": "Kim Ops (Approver)",
    "Var (위험 평가)": "Var (Risk Eval)",
    "Thor (안전 실행)": "Thor (Safe Execution)",
    "Forseti (정책 · 규칙)": "Forseti (Policy & Rules)",
    "Heimdall (실시간 관측)": "Heimdall (Live Observe)",
    "Odin (오케스트레이션)": "Odin (Orchestration)",
    "감사 무결성 경고": "Audit Integrity Warning",
    "위변조 방지 연결 결손 또는 변조 경고가 탐지되었습니다. 즉시 운영 이력을 확인하세요.":
      "Hash-chain gap or tampering alert detected. Inspect the operational ledger immediately.",
    "무결성 검증됨": "Integrity Verified",
    "실측 대기 · 미측정": "Awaiting Live · Not Measured",
    "범위: 전체 연결 범위 (실측 로딩 중)": "Scope: All Connected Scopes (Loading live...)",
    "구독: 전체 연결 범위 (실측 로딩 중)": "Subscription: All Connected Scopes (Loading live...)",
    "PostgreSQL 운영 이력에서 실측 기록을 조회합니다.":
      "Queries live records from the PostgreSQL operational ledger.",
    "승인자·실행자 분리 기록 및 정책 차단 실측 건수를 표시합니다.":
      "Displays live counts of approver/executor separation and policy blocks.",
    "실측 원장에 기록된 실행 및 롤백 건수를 표시합니다.":
      "Displays live execution and rollback counts recorded in the ledger.",
    "변경 불가 운영 이력 무결성 확인 중": "Checking immutable operational ledger integrity",
    "변경 불가 운영 이력의 위변조 방지 연결을 검증합니다.":
      "Verifies the tamper-evident hash chain of the immutable operational ledger.",

    /* JS 07 Not-Measured & Live Hydration */
    "백엔드 또는 DB 응답을 확인할 수 없습니다.": "Unable to reach backend or database.",
    "실시간 운영 이력에 연결할 수 없어 미측정으로 표시합니다. (0 대체 금지)":
      "Cannot connect to the live operational ledger; marked as not measured (never 0).",
    "담당자 승인 · 정책 차단 (미측정)": "Steward Approval · Policy Blocks (Not Measured)",
    "실행 완료 · 롤백 복구 (미측정)": "Executions · Rollbacks (Not Measured)",
    "원장 무결성 확인 불가": "Ledger integrity unverifiable",
    "미측정 (실시간 추적 원천 연결 불가)": "Not Measured (Live trace source unreachable)",
    "미측정 (실시간 RCA 원천 연결 불가)": "Not Measured (Live RCA source unreachable)",
    "백엔드 응답 불가: 미측정 항목은 0으로 대체하지 않습니다.":
      "Backend unreachable: unmeasured items are never substituted with 0.",
    "표본 12건 로드 · 클릭하여 전체 보기": "12 sample records loaded · Click to view all",
    "실행 전 의도 기록과 실행 후 독립 검증을 거친 모든 운영·승인·관측 이력을 표시합니다. 클릭하면 전체 보기로 전환합니다.":
      "Displays all operational, approval, and observation history with pre-intent and independent verification. Click to show all.",
    "승인자·실행자 분리 100% 준수": "100% approver/executor separation",
    "승인자 식별자와 실행자 식별자를 100% 분리 기록하며 고위험 정책 위반은 자동 차단합니다.":
      "Separates approver and executor identities 100% and automatically blocks high-risk policy violations.",
    "독립 효과 검증 · 복구 12/12 완료": "Independent verification · 12/12 rollbacks completed",
    "실행 후 독립 관측으로 실제 효과를 확인했으며 회귀 감지 시 12/12건 안전 복구했습니다.":
      "Verified post-execution effects independently and safely rolled back 12/12 regressions.",
    "검증됨 · 위변조 0건": "Verified · 0 tampers",
    "변경 불가 운영 이력 · 민감정보 자동 마스킹": "Immutable operational ledger · Auto-masked",
    "최근 24시간 · Saga 원장 기준 (Sample)": "Last 24h · Saga Ledger (Sample)",
    "입력 → 규칙 → 온톨로지 → 판정 → 감사 (Sample)": "Input → Rule → Ontology → Verdict → Audit (Sample)",
    "최근 7일 · Mimir 인과 그래프 (Sample)": "Last 7 Days · Mimir Causal Graph (Sample)",
    "헌법 제3조 상관≠인과 준수 (Sample)": "Constitution Art. 3: Correlation ≠ Causation (Sample)",
    "Legal Hold 보관 정책 (Sample)": "Legal Hold Retention Policy (Sample)",
    "승인자 분리 검증": "Approver Separation Verified",
    "안전 롤백 경로 연결": "Safe Rollback Path Linked",
    "전체 누적": "All-Time Cumulative",
    "담당자 승인 · 정책 차단 (실측)": "Steward Approval · Policy Blocks (Live)",
    "PostgreSQL 운영 이력에서 집계된 담당자 승인 요청 및 위험 정책 평가 기록입니다.":
      "Live steward approval requests and risk policy evaluations from PostgreSQL.",
    "실측 실행 · 독립 효과 검증 연동": "Live execution · Independent verification linked",
    "실행 완료 · 롤백 복구 (실측)": "Executions · Rollbacks (Live)",
    "현재 선택 범위에서 기록된 상태 변경 실행이 0건입니다.":
      "0 state-mutating executions recorded in the current scope.",
    "운영 원장에 기록된 실행 및 복구 건수입니다.":
      "Execution and recovery counts recorded in the operational ledger.",
    "무결성 검사 미수행 (0으로 대체하지 않음)": "Integrity check not run (never substitute 0)",
    "원장 무결성 자동 검증 (실측)": "Automated Ledger Integrity Verification (Live)",
    "변경 불가 운영 이력의 위변조 방지 연결 검증 결과입니다.":
      "Tamper-evident hash-chain verification result for the immutable operational ledger.",
    "운영 이력 API 응답 없음": "Operational ledger API unreachable",
    "실측 조회 완료": "Live Query Completed",
    "워크플로 실행 기록": "Workflow Execution Record",
    "운영 이력 기록": "Operational Ledger Record",
    "즉시 기록": "Instant Record",
    "일치하는 실행 추적 기록을 찾을 수 없습니다": "No Matching Execution Trace Found",
    "추적 기록 없음": "No trace records",
    "단일 기록 (< 1초)": "Single record (< 1s)",
    "완료 (< 1초)": "Completed (< 1s)",
    "정상 검증됨 (누락 0건)": "Verified (0 gaps)",
    "무결성 확인 필요": "Integrity check required",
    "1단계 감지·관측": "Stage 1: Detect & Observe",
    "사건 감지 및 상태 관측 (Heimdall · Odin)": "Event detection & state observation (Heimdall · Odin)",
    "2단계 정책·위험 평가": "Stage 2: Policy & Risk Evaluation",
    "규칙 기반 정책 및 위험도 판정 (Forseti · Mimir)": "Rule-based policy & risk verdict (Forseti · Mimir)",
    "이 사건에는 별도 정책 위반 판정 단계가 기록되지 않았습니다.":
      "No separate policy violation step was recorded for this event.",
    "3단계 담당자 승인 경계": "Stage 3: Steward Approval Boundary",
    "명시적 승인 확인 (Var · 침묵≠권한)": "Explicit approval check (Var · No execution without approval)",
    "명시적 승인 확인 (Var · 미응답 시 실행 없음)": "Explicit approval check (Var · No execution without approval)",
    "감시 전용 또는 상태 변경이 없어 승인 요청이 발생하지 않았습니다.":
      "No approval request was triggered (shadow-only or no state mutation).",
    "4~5단계 실행·독립 검증": "Stages 4–5: Execute & Verify",
    "안전 실행 및 독립 효과 검증 (Thor · Vidar)": "Safe execution & independent effect verification (Thor · Vidar)",
    "실제 리소스 변경 실행 없음 (조회·감시 전용 안전 경계 유지)":
      "No resource mutation executed (read-only / shadow safety boundary preserved).",
    "6단계 운영 이력 봉인": "Stage 6: Ledger Sealing",
    "실시간 실행 추적 집계": "Live Execution Trace Summary",
    "실시간 원인 분석 집계": "Live RCA Summary",
    "실측 집계 (헌법 제3조 상관≠인과)": "Live Aggregation (Constitution Art. 3: Correlation ≠ Causation)",
    "실측 집계 (분석 소요 시간 미계측)": "Live Aggregation (Analysis duration unmeasured)",
    "수집된 원인 분석 사건 없음 (0건)": "No Collected RCA Cases (0)",
    "운영 이상이 감지되었습니다.": "Operational anomaly detected.",
    "핵심 결론: 관측 이력과 상태 전이 근거가 확인되었습니다.":
      "Key Conclusion: Observation history and state-transition evidence confirmed.",
    "핵심 결론: 직접 인과 근거가 부족해 원인을 단정하지 않고 보류했습니다.":
      "Key Conclusion: Held due to insufficient direct causal evidence.",
    "상태 전이 확인 중": "Checking state transitions",
    "연관 전이 대기": "Awaiting correlated transitions",
    "현재 사건과 직접 연결된 상태 전이가 아직 기록되지 않았습니다.":
      "No state transitions directly linked to this incident have been recorded yet.",
    "근거 검증": "Evidence Verification",
    "전이 관측": "Transition Observed",
    "1. 관련 감사 기록 필터링해 보기": "1. Filter Related Audit Records",
    "2. 단계별 실행 흐름 보기": "2. View Execution Trace",
    "3. 최근 원인 분석 가설 기록 보기": "3. View Recent RCA Hypotheses",
    "3. 영향 리소스 관계도 보기": "3. View Affected Resource Topology",
    "실측 관측 기반 읽기 전용 원인 분석입니다. 상태 변경은 반드시 담당자 승인 요청 흐름을 거칩니다.":
      "Read-only RCA based on live observations. Any state change requires explicit steward approval.",
    "관련 감사 기록 필터링해 보기": "Filter Related Audit Records",
    "추가 가설 보류 · 상관관계 ≠ 인과관계": "Additional Hypotheses Held · Correlation ≠ Causation",
    "근거 부족 보류 · 자동 확정 차단": "Held (Insufficient Evidence) · Auto-Confirmation Blocked",
    "근거 확인": "Evidence Confirmed",
    "격리 브라우저 수집 보관소 (실측)": "Isolated Browser Evidence Vault (Live)",
    "신뢰 경계 보호 (실측)": "Trust Boundary Protection (Live)",
    "100% (원문 차단)": "100% (Raw Blocked)",
    "— (수집 아티팩트 없음)": "— (No artifacts collected)",
    "정제 파이프라인 (실측)": "Sanitization Pipeline (Live)",
    "법적 보류 보관 정책 (실측)": "Legal Hold Retention Policy (Live)",
    "보류 스냅샷 집계 원천이 수집되지 않았습니다 (예제값 또는 0으로 대체하지 않음).":
      "Withheld snapshot aggregation source is uncollected (never substituted with sample or 0).",
    "리다이렉트 없음": "No Redirects",
    "리다이렉트 기록됨": "Redirects Recorded",
    "격리 브라우저 메타데이터 및 3종 검증 지문만 안전하게 보관 중입니다. 원시 HTML 및 스크립트는 노출하지 않습니다.":
      "Only isolated browser metadata and 3 verification fingerprints are stored. Raw HTML and scripts are never exposed.",
    "실시간 DB": "Live DB",
    "운영 보고서 (실시간)": "Operational Reports (Live)",
    "실제 운영 데이터 수집 완료": "Live operational data collected",
    "실제 운영 데이터 (읽기 전용 · 전체 연결 범위)": "Live operational data (Read-only · All connected scopes)",
    "보고서 위변조 확인 정보 (JSON)": "Report Integrity Verification Metadata (JSON)",
    "안내 배너 닫기": "Dismiss notice banner",

    /* JS 08 Deep links, Live Bridge, Chat Context */
    "전체 목록 보기": "View All Records",
    "기본 목록 보기": "View Default List",
    "Sample 표본 모드": "Sample Preview Mode",
    "시뮬레이션 표본 데이터를 표시 중입니다. Live 원장 무결성을 대체하지 않습니다.":
      "Displaying simulated sample data. Does not replace Live ledger integrity.",
    "백엔드 응답을 확인할 수 없어 미측정 상태로 유지합니다. (0 대체 금지)":
      "Backend unreachable; kept as not measured (never substitute 0).",
    "백엔드 API 응답 없음": "Backend API unreachable",
    "실시간 운영 운영 이력과 정상 연결되어 있으며 원장 무결성이 유지되고 있습니다.":
      "Connected to the live operational ledger with integrity verified.",
    "실시간 운영 이력과 정상 연결되어 있으며 원장 무결성이 유지되고 있습니다.":
      "Connected to the live operational ledger with integrity verified.",
    "운영자 서비스 오프라인 또는 미인증": "Operator service offline or unauthenticated",
    "실시간 원장 감시 중": "Monitoring live ledger",
    "현재 Sample 체험 모드입니다. Live 모드에서 실시간 동기화를 재조회할 수 있습니다.":
      "Currently in Sample preview mode. Switch to Live mode to refresh real-time sync.",
    "현재 화면의 실시간 원장 데이터를 다시 조회했습니다.":
      "Re-queried live ledger data for the current view.",
    "현재 운영 이력의 최근 운영 이벤트와 무결성 상태를 요약해 줘.":
      "Summarize recent operational events and integrity status in the current ledger.",
    "현재 실행 추적 사건의 단계별 흐름과 병목 구간을 설명해 줘.":
      "Explain the step-by-step flow and bottlenecks of the current execution trace.",
    "현재 원인 분석(RCA) 사건의 검증된 원인과 보류 가설 차이를 설명해 줘.":
      "Explain the difference between verified causes and held hypotheses in the current RCA case.",
    "격리 브라우저 웹 수집 보관소의 현재 보안 경계 및 3종 지문 검증 상태를 요약해 줘.":
      "Summarize the security boundaries and 3-fingerprint verification status of the isolated browser evidence vault.",
    "최근 운영자-에이전트 대화 전달 이력 요약과 주요 근거를 알려 줘.":
      "Summarize recent operator-agent conversation delivery history and key evidence.",
    "감사 · 이력 화면의 현재 주요 운영 이벤트와 주의가 필요한 항목을 요약해 줘.":
      "Summarize key operational events and items needing attention in Evidence & Audit.",
    "채팅 연결됨 ✓": "Sent to Chat ✓",
    "현재 선택 항목 컨텍스트를 AI 채팅 입력창에 채웠습니다.":
      "Pre-filled the AI chat input with the currently selected item context.",

    /* ===== Sample Dataset Entries (for complete EN experience in Sample mode too) ===== */
    "김운영": "Kim Ops",
    "김운영 · 운영 승인자": "Kim Ops · Approver",
    "김운영 (Owner · Entra verified)": "Kim Ops (Owner · Entra verified)",
    "A3 · 고위험": "A3 · High Risk",
    "A4 · 파괴적(차단)": "A4 · Destructive (Blocked)",
    "A2 · 보안 주의": "A2 · Security Caution",
    "A2 · 자동 복구": "A2 · Auto Recovery",
    "A3 · 보안 거버넌스": "A3 · Security Governance",
    "A1 · 저위험": "A1 · Low Risk",
    "A0 · 무변경 평가": "A0 · No-Change Eval",
    "A2 · 컴플라이언스": "A2 · Compliance",
    "Forseti · 정책·규칙": "Forseti · Policy & Rules",
    "Heimdall · 실시간 관측": "Heimdall · Live Observe",
    "Odin · 오케스트레이션": "Odin · Orchestration",
    "자동 거부 (A4 불가역 차단)": "Auto-Denied (A4 Irreversible Block)",
    "해당 없음 (실행 전 차단)": "N/A (Blocked pre-execution)",
    "알림 전용 (자동 변경 없음)": "Alert-Only (No auto-change)",
    "보안 알림 전송": "Security Alert Sent",
    "사전 승인 롤백 안전장치": "Pre-Approved Rollback Safeguard",
    "롤백 완료": "Rollback Completed",
    "관측 완료": "Observation Completed",
    "해당 없음 (조회 전용 관측)": "N/A (Read-only observation)",
    "정책 차단 · 승인 필요": "Policy Blocked · Approval Required",
    "효과 검증 완료": "Effect Verified",
    "실행 완료": "Execution Completed",
    "모의 평가 완료": "Shadow Eval Completed",
    "해당 없음 (감시 전용 · 무변경)": "N/A (Shadow-only · No change)",
    "해당 없음 (보존 연장)": "N/A (Retention extension)",
    "비용 알림 전송": "Cost Alert Sent",
    "prod-aks-02 노드풀 증설(3→5) · 승인자 최종 승인 완료":
      "prod-aks-02 Node Pool Scale-Out (3→5) · Final Steward Approval",
    "승인번호 HIL-8841 · 승인자(김운영)와 실행자(Thor) 분리 확인":
      "Approval HIL-8841 · Approver (Kim Ops) separated from Executor (Thor)",
    "prod-aks-02 프로덕션 클러스터 삭제 요청 · A4 정책 자동 차단":
      "prod-aks-02 Production Cluster Delete Request · Auto-Blocked by A4 Policy",
    "파괴적 작업(A4) 상시 차단 규칙 발동 · 변경 없음":
      "Destructive action (A4) permanent deny rule triggered · No change",
    "nsg-prod-edge 인바운드 TCP 22 임시 허용 규칙 감지 · 보안 알림 전송":
      "nsg-prod-edge Inbound TCP 22 Temp Allow Detected · Security Alert Sent",
    "MCSB-NS-01 기준선 위반 감지 · 담당 채널(Slack) 핵심 알림 전송":
      "MCSB-NS-01 baseline violation detected · Priority alert sent to Slack",
    "checkout-api 지연 회귀 감지 → 이전 안정 배포(rev-4802) 자동 롤백 완료":
      "checkout-api Latency Regression → Auto-Rollback to rev-4802 Completed",
    "중단 조건(P95 > 450ms) 도달 · 42초 만에 정상 복구 확인":
      "Stop condition (P95 > 450ms) reached · Recovery verified in 42s",
    "prod-aks-02 노드풀 증설(3→5) · 담당자 승인 요청 생성":
      "prod-aks-02 Node Pool Scale-Out (3→5) · Steward Approval Requested",
    "CPU P95 94.2% 급증 · 고위험(A3) 판정으로 HIL-8841 등록":
      "CPU P95 spiked to 94.2% · Registered HIL-8841 as High-Risk (A3)",
    "prod-aks-02 CPU 94.2% · PostgreSQL 연결 98% 동시 포화 관측":
      "prod-aks-02 CPU 94.2% & PostgreSQL Connections 98% Saturation Observed",
    "Azure Monitor 실측 스냅샷 수집 (신선도 12초)":
      "Azure Monitor live snapshot collected (12s freshness)",
    "kv-prod-kr 만료된 방화벽 예외 자동 회수 보류 · 보안 승인 요청":
      "kv-prod-kr Expired Firewall Exception Auto-Revoke Held · Security Approval Requested",
    "만료 CIDR 1건 감지 · 보안 정책상 승인자 검토(HIL-8839) 요구":
      "1 expired CIDR detected · Security policy requires steward review (HIL-8839)",
    "kr-central-redis 만료 캐시 정리 후 메모리 89.4% → 61.2% 회복 확인":
      "kr-central-redis Memory Recovered 89.4% → 61.2% After Expired Cache Cleanup",
    "Vidar 독립 관측 통과 · 감사 기록 최종 종결":
      "Vidar independent observation passed · Audit record closed",
    "kr-central-redis 만료 캐시 안전 정리 실행 (7대 안전장치 충족)":
      "kr-central-redis Safe Expired Cache Cleanup Executed (7 Safeguards Met)",
    "대상 잠금·멱등키 검증 완료 후 저위험(A1) 자동 실행":
      "Low-risk (A1) auto-execution after target lock & idempotency verification",
    "pg-orders-kr 커넥션 풀 자동 조정 규칙 · 감시 전용 모의 평가 완료":
      "pg-orders-kr Connection Pool Auto-Tune Rule · Shadow-Only Evaluation Completed",
    "실제 인프라 변경 없이 제안 정확도만 검증 기록":
      "Recorded proposal accuracy without modifying live infrastructure",
    "st-audit-archive-kr 불변 보존 잠금(WORM) 연장 · 승인자 확인":
      "st-audit-archive-kr Immutable Retention Lock (WORM) Extended · Approved",
    "컴플라이언스 365일 보존 정책 연장 승인 (HIL-8812)":
      "Compliance 365-day retention extension approved (HIL-8812)",
    "aks-ml-batch 유휴 GPU 노드 4대 비용 급증(+34%) 감지 · 비용 알림":
      "aks-ml-batch 4 Idle GPU Nodes Cost Spike (+34%) Detected · Cost Alert",
    "일일 예산 기준 초과 포착 · 자동 중지 없이 담당자 확인 요청":
      "Daily budget threshold exceeded · Requested steward review without auto-stop",
    "미계산 (WebCrypto 제한)": "Uncomputed (WebCrypto restricted)",
    "미계산 (보안 컨텍스트 필요)": "Uncomputed (Secure context required)",

    /* Drawer fact keys & common short tokens */
    "전체 추적 구간": "Total Spans",
    "상관 ID 연결률": "Correlation Link Rate",
    "누락 링크": "Missing Links",
    "현재 선택 추적": "Selected Trace",
    "총 소요 시간": "Total Duration",
    "목표 기준": "Target SLO",
    "계통 단절": "Lineage Breaks",
    "출처 신선도": "Source Freshness",
    "결정론적 처리": "Deterministic Handling",
    "완료된 분석": "Completed Analyses",
    "근거 확정": "Evidence Confirmed",
    "평균 분석 시간": "Avg. Analysis Time",
    "목표": "Target",
    "주 분석 에이전트": "Lead Analysis Agents",
    "허용됨": "Allowed",
    "검증 지문 3종": "3 Verification Fingerprints",
    "원문 노출": "Raw Content Exposure",
    "차단(안전 경계)": "Blocked (Safety Boundary)",
    "인젝션 차단": "Injections Blocked",
    "자동 권한 부여": "Auto-Grant Authority",
    "불가": "Disallowed",
    "조치 상태": "Action Status",
    "격리 완료": "Quarantined",
    "마스킹 적용률": "Masking Coverage",
    "제거 항목": "Redacted Items",
    "인증 토큰 · 구독 키 · 세션 쿠키": "Auth tokens · Subscription keys · Session cookies",
    "자동 삭제 중지": "Auto-Delete Suspended",
    "의미": "Meaning",
    "만료일이 지나도 감사 보존": "Preserved for audit past expiry",
    "해제 권한": "Release Authority",
    "감사 책임자 승인 필요": "Requires audit owner approval",
    "식별된 추적 사건": "Identified Traces",
    "조회 원천": "Query Source",
    "실시간 운영 DB": "Live Operational DB",
    "무결성 상태": "Integrity Status",
    "조회 완료 (0건)": "Query Completed (0)",
    "현재 선택 단계": "Selected Span",
    "워크플로·운영 이력": "Workflow & Ledger",
    "단계 수": "Span Count",
    "권한 상태": "Authority State",
    "조회 전용": "Read-only",
    "전체 사건": "Total Cases",
    "원천 투영": "Source Projection",
    "인시던트 투영 저장소": "Incident Projection Store",
    "관측 상태 전이": "Observed State Transitions",
    "미측정 신뢰도": "Unmeasured Confidence",
    "상태 전이 기록": "State Transition Records",
    "미측정 (계측값 없음)": "Not Measured (No telemetry)",
    "최근 원인 분석 가설": "Recent RCA Hypotheses",
    "운영 이력 가설 기록": "Ledger Hypothesis Records",
    "웹 수집 보관소": "Browser Evidence Vault",
    "원문 차단 정책": "Raw Content Block Policy",
    "활성": "Active",
    "측정 대상": "Measured Scope",
    "스크린샷 · 텍스트 · DOM 구조": "Screenshot · Text · DOM Structure",
    "5.0초 이내": "Under 5.0s",
    "12초 이내": "Under 12s",
    "60초 이내": "Under 60s",
    "T0/T1 우선": "T0/T1 First",
    "미측정 (not-measured)": "Not Measured (not-measured)",
    "사유": "Reason",
    "개": "items",
    "건": "records",

    /* Pinpoint Tooltip & Sample phrases */
    "장애 리스크 현황": "Incident Risk Overview",
    "단위: records": "Unit: records",
    "미수집 0 표시 금지": "Never display 0 for uncollected",
    "승인 분기": "Approval Gate",
    "3. 온톨로지 해석": "3. Ontology Resolution",
    "온톨로지 해석": "Ontology Resolution",
    "RCA-2026-441 · 배포 Rev#4810 이후 pg-orders-kr 커넥션 풀 해제 누락":
      "RCA-2026-441 · pg-orders-kr Connection Pool Leak After Deploy Rev#4810",
    "시간 선행성 · 온톨로지 의존성 · 지표 근거를 모두 충족한 경로만 실선 원인으로 표시합니다. 각 노드를 클릭해 상세 근거를 확인하세요.":
      "Only paths meeting temporal precedence, ontology dependency, and metric evidence are shown as solid causal links. Click any node for details.",
    "커넥션 해제 누락": "Connection Close Missing",
    "커넥션": "connection",
    "풀 급증 원인": "pool surge root cause",
    "web (운영 콘솔)": "web (Operations Console)",
    "teams (운영 채널)": "teams (Ops Channel)",
    "conv-9102 · pg-orders-kr 커넥션 풀 급증 원인": "conv-9102 · pg-orders-kr Connection Pool Surge Root Cause",
    "conv-9098 · kv-prod-kr 방화벽 예외 만료 조치": "conv-9098 · kv-prod-kr Expired Firewall Exception Action",
    "conv-9081 · kr-central-redis 메모리 회수 결과": "conv-9081 · kr-central-redis Memory Reclaim Result",
    "conv-9064 · 주간 비용 거버넌스 미수집 원천 확인": "conv-9064 · Weekly Cost Governance Uncollected Source Check",

    /* Sample report titles & labels */
    "주간 자율 운영 현황 보고서 (예시)": "Weekly Autonomous Operations Report (Sample)",
    "일부 미수집": "Partially Uncollected",
    "일부 항목 미수집 · 클라우드 청구서 데이터 연동 전":
      "Partially uncollected · Cloud billing data not yet connected",
    "시연용 예시 데이터 (미수집 1건 분리 표기)": "Demo sample data (1 uncollected item separated)",
    "시연용 예시 · 3개 가상 구독 범위 기준": "Demo sample · Across 3 simulated subscriptions",
    "복원력 검증": "Resilience Verification",
    "카오스 복원력 실험 결과 보고서": "Chaos Resilience Experiment Report",
    "전체 근거 준비됨 (실측)": "All Evidence Ready (Live)",
    "실측 근거 (Measured · 전용 테스트 범위)": "Measured Evidence (Dedicated test scope)",
    "인시던트 RCA-2026-441 감사 보고서": "Incident RCA-2026-441 Audit Report",
    "근거 확정 (신뢰도 0.91)": "Confirmed (Confidence 0.91)",
    "월간 감사 · 비용 거버넌스 보고서": "Monthly Audit & Cost Governance Report",
    "검토 대기": "Pending Review",
    "부분 근거 · 외부 과금 내보내기 대기": "Partial Evidence · Awaiting external billing export",
    "모니터링 전용": "Monitor Only",
    "승인 후 실행": "Execute After Approval",
    "자동 실행": "Auto Execute",
    "원인 분석 보류": "RCA Held",
    "정책 위반 · 우회": "Policy Violations / Bypasses",
    "결과 검증 통과율": "Verification Pass Rate",
    "규칙 기반 자동 처리": "Rule-Based Automation",
    "규칙 기반 자동 처리율": "Rule-Based Automation Rate",
    "클라우드 청구서 데이터 집계": "Cloud Billing Data Aggregation",
    "미수집 (연동 대기)": "Uncollected (Awaiting integration)",
    "클라우드 청구서 집계": "Cloud Billing Aggregation",
    "클라우드 청구서 연동": "Cloud Billing Integration",
    "클라우드 청구서 데이터": "Cloud Billing Data",
    "연결 대기": "Awaiting connection",
    "연결 대기 중": "Awaiting connection",
    "기록 위변조 검증": "Ledger Tamper Verification",
    "결과 검증 관측": "Effect Verification Observation",
    "비용 관리": "Cost Governance",
    "미기록": "Unrecorded",
    "장애 주입 · 감지": "Fault Injection & Detection",
    "자동 롤백 성공": "Auto-Rollback Success",
    "멀티 리전 페일오버": "Multi-Region Failover",
    "미실시": "Not Run",
    "미실시 (0 대체 금지)": "Not Run (Never substitute 0)",
    "인과 신뢰도": "Causal Confidence",
    "배제된 비인과 이벤트": "Excluded Non-Causal Events",
    "패킷 손실 원천 지표": "Packet Loss Source Metrics",
    "식별된 월 절감 후보": "Identified Monthly Savings Candidates",
    "식별된 분기 절감 후보": "Identified Quarterly Savings Candidates",
    "승인·실행 분리 준수": "Approver/Executor Separation",
    "승인·실행 분리 감사": "Approver/Executor Separation Audit",
    "실제 청구서 대조": "Actual Invoice Reconciliation",
    "유휴 리소스 절감 후보": "Idle Resource Savings Candidates",
    "Azure 실제 청구서 대조": "Azure Actual Invoice Reconciliation",
    "정산 대기": "Awaiting settlement",
    "근본 원인": "Root Cause",
    "전파 단계": "Propagation",
    "관측 장애": "Observed Impact",
    "보류 가설": "Held Hypothesis",
    "부분 근거": "Partial Evidence",
    "관측 증상": "Observed Symptom",
    "근거 완료": "Evidence Complete",
    "승인 연계": "Approval Linked",
    "정상 검증됨": "Verified Clean",
    "법적 보류 · 검증됨": "Legal Hold · Verified",
    "정책 허용 리다이렉트 (동일 루트 도메인)": "Policy-Allowed Redirect (Same root domain)",
    "정책 허용 리다이렉트 (HTTPS 유지)": "Policy-Allowed Redirect (HTTPS preserved)",
    "리다이렉트 없음 (직접 응답)": "No Redirect (Direct response)",
    "자동 삭제 중지 (법적 보류 활성)": "Auto-Delete Suspended (Legal Hold Active)",
    "만료 임박 (3일 후 자동 파기 예정)": "Expiring Soon (Auto-purge in 3 days)",
    /* ===== Report PDF (Executive + Detailed · Live & Sample) ===== */
    "FDAI DETAILED OPERATIONAL REPORT  ·  상세 운영 · 거버넌스 보고서": "FDAI DETAILED OPERATIONAL REPORT  ·  DETAILED OPERATIONAL & GOVERNANCE REPORT",
    "FDAI EXECUTIVE SUMMARY  ·  운영 현황 요약 보고서": "FDAI EXECUTIVE SUMMARY  ·  OPERATIONAL SUMMARY REPORT",
    "상세 운영 · 거버넌스 보고서": "DETAILED OPERATIONAL & GOVERNANCE REPORT",
    "운영 현황 요약 보고서": "OPERATIONAL SUMMARY REPORT",
    "KEY TAKEAWAY  ·  핵심 판단 요약": "KEY TAKEAWAY  ·  EXECUTIVE KEY VERDICT",
    "KEY TAKEAWAY · 핵심 해석": "KEY TAKEAWAY · KEY INTERPRETATION",
    "핵심 판단 요약": "EXECUTIVE KEY VERDICT",
    "IN THIS REPORT  ·  보고서 구성 안내": "IN THIS REPORT  ·  TABLE OF CONTENTS",
    "보고서 구성 안내": "TABLE OF CONTENTS",
    "구성 안내": "TABLE OF CONTENTS",
    "표지": "Cover",
    "요약": "Summary",
    "상세": "Detailed",
    "(요약)": "(Summary)",
    "(상세)": "(Detailed)",
    "(미지정)": "(Unassigned)",
    "(미측정)": "(Not measured)",
    "기준 미측정": "Not measured",
    "As of 미측정": "As of Not measured",
    "자산 · 통제": "Assets & Controls",
    "즉시 주목 리스크": "Immediate Risks",
    "관리": "Governance",
    "승인 경계 활성": "Approval Gate Active",
    "강제 적용": "Enforced",
    "준수 (실측)": "Compliant (Live)",
    "준수 (Sample)": "Compliant (Sample)",
    "내부 운영 검토용": "Internal Operations Review",
    "읽기 전용 · 내부 운영 검토용": "Read-only · Internal Operations Review",
    "Read-only · 내부 운영 검토용": "Read-only · Internal Operations Review",
    "운영 제어": "Operations Control",
    "승인 관리": "Approval Governance",
    "보안 점검": "Security Check",
    "소통": "Communications",
    "소통 관리": "Communications",
    "상태 모니터링": "State Monitoring",
    "운영 제어 / 승인 관리": "Operations Control / Approval Governance",
    "상태 모니터링 / Root Cause Analysis": "State Monitoring / Root Cause Analysis",
    "Policy / 보안 점검 / 승인 관리": "Policy / Security Check / Approval Governance",
    "Records Management / Alerts / 소통": "Records Management / Alerts / Communications",
    "취약한 의존성 패키지": "Vulnerable dependency package",
    "보안 설정 오류": "Security misconfiguration",
    "민감 정보 노출": "Sensitive data exposure",
    "장애 번호": "Incident ID",
    "저장소 · 대상": "Repository · Target",
    "규칙 · 분류": "Rule · Class",
    "취약점 요약": "Vulnerability Summary",
    "경로": "Path",
    "정책 기준": "Policy Rule",
    "제안 조치": "Proposed Action",
    "대상 리소스": "Target Resource",
    "만료 시각": "Expires At",
    "규칙 · 식별자": "Rule · Identifier",
    "탐지 요약": "Finding Summary",
    "리소스 유형": "Resource Type",
    "원본 유형 키": "Raw Type Key",
    "자산 수 · 비중": "Assets · Share",
    "리소스 그룹": "Resource Group",
    "모니터링 자산 수": "Monitored Assets",
    "리소스명": "Resource Name",
    "유형": "Type",
    "위치 · 상태": "Location · State",
    "에이전트": "Agent",
    "담당 역할": "Role",
    "처리 건수": "Records",
    "주요 실행 모드": "Primary Mode",
    "원칙": "Principle",
    "FDAI 운영 사상": "FDAI Operational Principle",
    "실측 상태": "Observed Status",
    "실측 근거 요약": "Measured Evidence Summary",
    "정책 ID": "Policy ID",
    "데이터군": "Fact Family",
    "목적": "Purpose",
    "보관 등급": "Archive Class",
    "삭제 방식": "Deletion Method",
    "상태 유형": "State Type",
    "전체 건수": "Total",
    "완료 건수": "Completed",
    "완전성": "Completeness",
    "식별된 문제 리소스 및 위험 항목 상세": "Identified Problem Resources & Risk Details",
    "모니터링 대상 Azure 자산 및 관측 범위": "Monitored Azure Assets & Observation Scope",
    "관측 커버리지 · 15-에이전트 판테온 활동": "Observability Coverage · 15-Agent Pantheon Activity",
    "FDAI 운영 사상 · 7대 안전장치 · 데이터 보관 정책 증명": "FDAI Principles · 7 Safeguards · Retention Policies",
    "헌법 핵심 원칙 기반 실측 검증": "Measured verification against core constitutional principles",
    "FDAI 헌법 핵심 원칙별 실측 근거와 플랫폼 전체에 적용된 변경 불가 데이터 보관 정책을 증명합니다.": "Evidence of adherence to FDAI core principles and immutable retention policies across the platform.",
    "온톨로지 인벤토리 스냅샷 기준 리소스 유형별 비중, 리소스 그룹 분포 및 최근 관측 자산 목록입니다.": "Resource type distribution, resource group breakdown, and recently observed assets from the ontology inventory snapshot.",
    "진행 중 장애, 보안 취약점, 승인 대기(HIL), 이상 탐지 항목의 개별 리소스 상세 목록입니다.": "Itemized problem resources across active incidents, code security findings, pending human approvals (HIL), and analyzer findings.",
    "운영 상태 전이 관측 완전성과 최근 기간 15-에이전트 판테온별 처리 활동 분포입니다.": "Operational state transition completeness and 15-agent Pantheon activity breakdown for the selected window.",
    "1) 진행 중 · 최근 운영 장애": "1) Active & Recent Operational Incidents",
    "2) 코드 보안 · 취약점 식별 리소스": "2) Code Security & Vulnerable Resources",
    "3) 담당자 승인 대기 (HIL) 전체 목록": "3) Pending Human Approvals (HIL)",
    "4) 활성 이상 탐지 항목": "4) Active Anomaly Findings",
    "1) 리소스 유형별 자산 분포 (상위 15개)": "1) Asset Distribution by Resource Type (Top 15)",
    "2) 리소스 그룹별 분포 (상위 12개)": "2) Asset Distribution by Resource Group (Top 12)",
    "3) 최근 관측 모니터링 리소스 목록 (상위 24개)": "3) Recently Observed Monitored Resources (Top 24)",
    "1) 상태 전이 관측 커버리지 (유형별)": "1) State Transition Coverage by Type",
    "2) 15-에이전트 판테온 기간별 처리 활동": "2) 15-Agent Pantheon Activity in Window",
    "1) FDAI 헌법 핵심 원칙별 실측 준수 현황": "1) FDAI Core Principle Measured Compliance",
    "2) 데이터 보관 정책 (operational_retention_policy)": "2) Data Retention Policies (operational_retention_policy)",
    "식별된 운영 장애 없음 (실측 확인)": "No operational incidents identified (measured)",
    "식별된 코드 보안 취약점 없음 (실측 확인)": "No code security findings identified (measured)",
    "현재 승인 대기 항목 없음 (실측 확인)": "No pending approval items (measured)",
    "식별된 활성 이상 탐지 항목 없음 (실측 확인)": "No active anomaly findings identified (measured)",
    "수집된 리소스 유형 없음 (실측 확인)": "No resource types collected (measured)",
    "수집된 리소스 그룹 없음 (실측 확인)": "No resource groups collected (measured)",
    "수집된 모니터링 리소스 없음 (실측 확인)": "No monitored resources collected (measured)",
    "수집된 상태 전이 커버리지 없음 (실측 확인)": "No state transition coverage collected (measured)",
    "해당 기간 기록된 에이전트 활동 없음 (실측 확인)": "No agent activity recorded in window (measured)",
    "원칙 준수 데이터 미수집": "Principle compliance data not measured",
    "등록된 데이터 보관 정책 없음 (실측 확인)": "No data retention policies registered (measured)",
    "자산 상세 미수집": "Asset details not measured",
    "의도·온톨로지 기반 관측": "Intent & Ontology-Grounded Observation",
    "결정론 우선 (T0/T1) · 비혼합": "Deterministic-First (T0/T1) · Non-Mixed",
    "안전 자율성 · 7대 안전장치 · 승인/실행 분리": "Safe Autonomy · 7 Safeguards · Approver/Executor Split",
    "독립 효과 검증 · 변경 불가 감사 체인": "Independent Effect Verification · Immutable Audit Chain",
    "미측정 0 대체 금지 · 읽기 전용 경계": "Zero-Substitution & Read-Only Boundary",
    "변경 불가 운영 이력 보존": "Immutable operational audit log retention",
    /* ===== Sample Report PDF Full Phrases ===== */
    "주간 자율 운영 현황 보고서 (예시)": "Weekly Autonomous Operations Report (Sample)",
    "시연용 예시 데이터 (미수집 1건 분리 표기)": "Sample Preview Data (1 uncollected item separated)",
    "시연용 예시 · 3개 가상 구독 범위 기준": "Sample Preview · Across 3 simulated subscriptions",
    "일부 항목 미수집 · 클라우드 청구서 데이터 연동 전": "Partially uncollected · Before cloud billing integration",
    "규칙 기반 자동 처리율 99.1%를 유지하며 42건의 조치에 대해 결과 검증을 100% 통과했습니다.": "Maintained 99.1% deterministic rule-based handling and passed 100% independent effect verification across 42 actions.",
    "담당자 승인 요청 1건(승인 요청 #8841 · 고위험 노드풀 증설)이 대기 중이며, 파괴적 변경 정책 위반·우회는 0건입니다.": "1 pending steward approval request (HIL #8841 · high-risk node pool scale-out), with 0 destructive policy violations or bypasses.",
    "외부 청구서 데이터는 아직 연동 전이므로 비용 절감 수치를 0원으로 표시하지 않고 미수집 항목으로 분리했습니다.": "External billing data is not yet connected; cost savings are separated as uncollected rather than substituted with 0.",
    "결과 검증 42 / 42 통과": "Effect verification 42 / 42 passed",
    "원인 분석 확인 13건 · 판단 보류 1건": "13 RCA verified · 1 abstained",
    "규칙 기반 처리 99.1% · 운영 이력 누락 0건": "99.1% rule-based · 0 ledger gaps",
    "승인 대기 1건 (고위험)": "1 Pending Approval (High Risk)",
    "prod-aks-02 노드풀 증설 승인 요청 #8841": "prod-aks-02 node pool scale-out approval request #8841",
    "청구서 데이터 미수집": "Billing Data Uncollected",
    "클라우드 청구서 연동 대기 (0 표시 금지)": "Awaiting cloud billing connection (never substitute 0)",
    "prod-aks-02 노드풀 증설(3→5) 최종 승인 (요청 #8841)": "Final approval for prod-aks-02 node pool scale-out (3→5) (Request #8841)",
    "고위험 변경 · 승인자와 실행자 분리 필수": "High-risk change · Approver and executor must remain separate",
    "고위험 변경": "High-risk change",
    "승인자와 실행자 분리 필수": "Approver and executor must remain separate",
    "prod-core-kr 주문 워크로드": "prod-core-kr order workload",
    "운영 승인자 (김운영)": "Operations Approver (Kim)",
    "외부 청구서 데이터 연동 일정 확정": "Confirm external billing data integration schedule",
    "비용 관리 지표 미수집 상태 해소": "Resolve uncollected cost governance metrics",
    "전체 3개 구독 비용 가시성": "Cost visibility across all 3 subscriptions",
    "비용 관리 지표 미수집 상태 해소 · 전체 3개 구독 비용 가시성": "Resolve uncollected cost governance metrics · Cost visibility across all 3 subscriptions",
    "비용 가시성": "Cost visibility",
    "담당자 미배정 (비용 담당)": "Unassigned (Cost Steward)",
    "차주 정기 점검 전": "Before next weekly review",
    "클라우드 청구서 데이터 집계": "Cloud Billing Data Aggregation",
    "미수집 (연동 대기)": "Uncollected (Awaiting integration)",
    "외부 청구서 데이터 미연동으로 0원으로 표시하지 않았습니다.": "Not shown as $0 because external billing data is not yet connected.",
    "Azure 비용 내보내기 저장소 연동을 완료하세요.": "Complete Azure Cost Export storage integration.",
    "Status: 외부 청구서 데이터 미연동으로 0원으로 표시하지 않았습니다.": "Status: Not shown as $0 because external billing data is not yet connected.",
    "Action: Azure 비용 내보내기 저장소 연동을 완료하세요.": "Action: Complete Azure Cost Export storage integration.",
    "86,641건 · 누락 0건": "86,641 records · 0 gaps",
    "86,641 · 누락 0건": "86,641 · 0 gaps",
    "42 / 42 통과": "42 / 42 passed",
    "42 / 42건 통과": "42 / 42 passed",
    "99.1% 규칙 처리": "99.1% rule-based",
    "누락 0건": "0 gaps",
    "checkout-api 503 급증 및 pg-orders-kr 커넥션 풀 포화": "checkout-api 503 surge and pg-orders-kr connection pool saturation",
    "kv-prod-kr 만료 방화벽 예외 잔존 경보": "kv-prod-kr expired firewall exception residual alert",
    "비동기 예외 경로 DB 커넥션 해제 누락": "Missing DB connection release on async exception path",
    "AKS 노드풀 탄력 확장 정책": "AKS Node Pool Elastic Scaling Policy",
    "노드풀 증설 (3→5)": "Node Pool Scale-Out (3→5)",
    "NSG 인바운드 SSH 제한 기준": "NSG Inbound SSH Restriction Baseline",
    "TCP 22 임시 허용 규칙 감지 (감시 전용)": "Detected temporary TCP 22 allow rule (Shadow-only)",
    "PostgreSQL 서버": "PostgreSQL Server",
    "AKS 클러스터": "AKS Cluster",
    "연결 자산 148개 · 온톨로지 관계 312건 · 커버리지 42/42건 (100%)": "148 connected assets · 312 ontology links · 42/42 coverage (100%)",
    "규칙 기반 자동 처리율 99.1% · 활성 에이전트 4개 계층 기록": "99.1% deterministic rule handling · 4 active agent tiers recorded",
    "독립 효과 검증 42/42 통과 · 감사 원장 누락 0건": "42/42 independent effect verifications passed · 0 audit ledger gaps",
    "외부 과금 원천 미수집 분리 표기 (0 대체 금지) · read_only=true": "External billing source separated as uncollected (no 0 substitution) · read_only=true",
    "사전 정의 규칙 기준": "Predefined rule baseline",
    "안전 기준 100% 유지": "100% safety baseline maintained",
    "0원으로 표시하지 않음": "Never substituted with 0",
    "최근 30일 누적 기준": "Rolling 30-day cumulative",
    "분기 누적 기준": "Quarterly cumulative",
    "연결 대기 중": "Awaiting connection",
    "연결 대기": "Awaiting connection",
    "미기록": "Not recorded",
    "자동 실행": "Autonomous",
    "운영 규칙 카탈로그 · 평가": "Operational Rules Catalog & Evaluation",
    "정책·규칙 심의 (Forseti)": "Policy & Rules (Forseti)",
    "운영 규칙 카탈로그": "Operational Rules Catalog",
    "운영 규칙 카탈로그 →": "Rules Catalog →",
    "운영 규칙 카탈로그 보기": "View Operational Rules Catalog",
    "선택한 대화의 연관 운영 이력을 필터링했습니다.": "Filtered operational ledger for the selected conversation.",
    "운영 규칙 카탈로그 미측정": "Operational rules catalog not measured",
    /* ===== C100-069..079 Evidence Domain Upgrades ===== */
    "해시 체인 확인 중": "Checking hash chain",
    "해시 체인 무결성 상태": "Hash Chain Integrity Status",
    "변경 불가 운영 원장의 SHA-256 해시 체인 연속성과 결손 여부를 표시합니다.":
      "Displays SHA-256 hash-chain continuity and gap status for the immutable operational ledger.",
    "해시 체인 미측정": "Hash chain not measured",
    "해시 체인 점검 필요": "Hash chain check required",
    "해시 체인 무결성 검증됨": "Hash chain verified",
    "적용된 검색어·기간·행위자·권한·결과 필터를 모두 해제하고 기본 목록을 표시합니다. (원장 미변경)":
      "Clears all active search, time window, actor, authority, and result filters. (Ledger unchanged)",
    "JSON 복사": "Copy JSON",
    "감사 레코드 JSON 복사": "Copy Audit Record JSON",
    "감사 레코드 JSON 원클릭 복사": "One-Click Copy Audit Record JSON",
    "선택한 감사 레코드의 원본 JSON과 SHA-256 해시 정보를 클립보드에 복사합니다. (원장 미변경)":
      "Copies the selected audit record raw JSON and SHA-256 hash details to the clipboard. (Ledger unchanged)",
    "선택한 1건의 원본 원장 레코드와 해시 정보를 클립보드에 복사합니다. (읽기 전용)":
      "Copies the selected raw ledger record and hash details to the clipboard. (Read-only)",
    "헌법 제3조 · 상관관계 ≠ 인과관계": "Constitution Art. 3 · Correlation ≠ Causation",
    "인과 사슬로 검증된 가설과 동시 발생 상관 신호를 명확히 구분해 표기합니다.":
      "Clearly separates verified causal hypotheses from co-occurring correlation signals.",
    "상관 ≠ 인과 검증": "Correlation ≠ Causation Check",
    "인과 가설 검증됨 · 상관≠인과": "Causal Hypothesis Verified · Corr ≠ Causation",
    "정책 가설 · 인과 검증 중": "Policy Hypothesis · Causal Verification Pending",
    "상관 신호 관측 · 인과 미확정(보류)": "Correlation Signal Only · Causation Unproven (Abstained)",
    "인과 가설 (채택)": "Causal Hypothesis (Adopted)",
    "상관 신호 (반증 기각)": "Correlation Signal (Refuted)",
    "상관·후보 가설 (보류)": "Correlation / Candidate Hypothesis (Abstained)",
    "상관 신호 · 원인 제외": "Correlation Signal · Excluded",
    "관련 장애 대응 화면 보기": "Open Related Incident Response",
    "연관 감사 로그 필터링 보기": "Filter Related Audit Logs",
    "연관 실행 추적(Trace) 열기": "Open Related Execution Trace",
    "수집 실패 · 미측정 사유": "Capture Failure / Not-Measured Reason",
    "수집 실패 · 보류 사유": "Capture Failure / Withheld Reason",
    "일부 항목 미수집 · 미측정 안내": "Partial Uncollected / Not-Measured Notice",
    "웹 수집 실행 실패": "Web capture execution failed",
    "수집 시각 미측정": "Capture timestamp not measured",
    "원본 채팅 세션 열기": "Open Source Chat Session",
    "선택한 대화 이력의 원본 채팅 세션(/chat/sessions/...)으로 이동합니다.":
      "Opens the original chat session (/chat/sessions/...) for the selected conversation record.",
    "세션 열기 →": "Open Session →",
    "원본 채팅 세션 바로 열기": "Open Source Chat Session",
    "요약 운영 보고서 PDF를 생성하고 있습니다. 완료될 때까지 잠시 기다려 주세요...":
      "Generating executive summary PDF report. Please wait until completion...",
    "상세 운영 보고서 PDF를 생성하고 있습니다. 완료될 때까지 잠시 기다려 주세요...":
      "Generating detailed operational PDF report. Please wait until completion...",
    "PDF 생성 요청이 완료되지 못했습니다. 잠시 후 다시 시도해 주세요.":
      "The PDF generation request did not complete. Please retry shortly.",
    "PDF 생성에 실패했습니다. 다시 시도해 주세요.":
      "Failed to generate PDF. Please retry.",
    /* ===== Wave 2 (W2-065..075) Evidence Domain Upgrades ===== */
    "표시 건수 선택": "Select page size",
    "표시: 25건": "Show: 25",
    "표시: 50건": "Show: 50",
    "표시: 100건": "Show: 100",
    "해시 체인 검증 요약 JSON 복사": "Copy Hash-Chain Summary JSON",
    "해시 체인 검증 요약 JSON을 클립보드에 복사했습니다.": "Copied hash-chain verification summary JSON to clipboard.",
    "스팬 목록 CSV 내보내기": "Export Spans CSV",
    "내보낼 실행 추적 스팬이 없습니다.": "No execution trace spans available to export.",
    "병목": "Bottleneck",
    "인과 근거 건수 요약": "Causal Evidence Count Summary",
    "현재 선택된 원인 분석 사건에 연결된 인과 단계 및 근거 인용 건수를 표시합니다.":
      "Shows the number of causal steps and evidence citations linked to the selected RCA case.",
    "근거 집계 중": "Counting evidence",
    "원인 분석 요약 마크다운 복사": "Copy RCA Summary Markdown",
    "선택한 원인 분석 사건의 인과 사슬·검증 게이트·근거 요약을 마크다운으로 클립보드에 복사합니다. (읽기 전용)":
      "Copies the selected RCA causal chain, verification gates, and evidence summary as Markdown. (Read-only)",
    "요약 MD 복사": "Copy Summary MD",
    "복사할 원인 분석 사건이 없습니다.": "No RCA case available to copy.",
    "원인 분석 요약 마크다운을 클립보드에 복사했습니다.": "Copied RCA summary Markdown to clipboard.",
    "신선도 미측정": "Freshness not measured",
    "수집 신선도: ": "Capture freshness: ",
    "방금 전": "Just now",
    "대화 검색 결과 CSV 내보내기": "Export Conversation Search CSV",
    "현재 검색·필터 조건에 일치하는 대화 이력 목록을 CSV 파일로 로컬 저장합니다. (읽기 전용)":
      "Saves the matching conversation search results locally as a CSV file. (Read-only)",
    "CSV 내보내기": "Export CSV",
    "내보낼 대화 검색 결과가 없습니다.": "No conversation search results to export.",
    "대화 검색어를 초기화했습니다.": "Cleared conversation search query.",
    "보고서 언어 선택": "Select report language",
    "언어: 한국어 (KO)": "Language: Korean (KO)",
    "언어: English (EN)": "Language: English (EN)",
    "보고서 메타데이터 JSON 복사": "Copy Report Metadata JSON",
    "보고서 메타데이터 JSON을 클립보드에 복사했습니다.": "Copied report metadata JSON to clipboard.",
    "보고서 언어를 English (EN)로 전환했습니다.": "Switched report language to English (EN).",
    "보고서 언어를 한국어 (KO)로 전환했습니다.": "Switched report language to Korean (KO).",
    /* ===== Wave 3 (W3-065..075) Evidence Domain Upgrades ===== */
    "보기 저장": "Save View",
    "현재 감사 로그 보기 저장": "Save Current Audit Log View",
    "현재 적용된 검색어·기간·주체·중요도·표시 건수 조합을 저장된 보기로 보관합니다.":
      "Saves the active search, window, actor, severity, and page-size filter combination as a saved view.",
    "테이블 컬럼 표시 설정": "Configure Table Columns",
    "감사 로그 테이블에서 표시하거나 숨길 열을 선택합니다.":
      "Choose which columns to show or hide in the audit log table.",
    "감사 테이블 컬럼 선택": "Select audit table columns",
    "감사 로그 테이블 컬럼 표시 옵션": "Audit log table column visibility options",
    "컬럼 ▾": "Columns ▾",
    "최소 1개 이상의 열은 표시되어야 합니다.": "At least one column must remain visible.",
    "MD 복사": "Copy MD",
    "감사 레코드 마크다운 요약 복사": "Copy Audit Record Markdown Summary",
    "선택한 감사 레코드의 핵심 요약과 무결성 정보를 마크다운으로 클립보드에 복사합니다. (원장 미변경)":
      "Copies the selected audit record summary and integrity details as Markdown. (Ledger unchanged)",
    "느린 단계만 필터링": "Filter Slow Steps Only",
    "단계 소요 시간이 500ms를 초과하는 병목 의심 단계만 필터링해 확인합니다.":
      "Shows only steps whose duration exceeds 500ms to highlight potential bottlenecks.",
    "느린 단계만 (>500ms)": "Slow Steps Only (>500ms)",
    "500ms를 초과한 느린 단계가 없습니다": "No slow steps exceeding 500ms",
    "느린 단계 0건": "0 slow steps",
    "현재 추적의 모든 단계가 500ms 이하이거나 개별 지연 시간이 미측정 상태입니다.":
      "All steps in this trace completed within 500ms or lack measured individual durations.",
    "전체 단계 보기": "Show All Steps",
    "500ms 초과 느린 단계만 표시합니다.": "Showing only steps slower than 500ms.",
    "전체 실행 단계를 표시합니다.": "Showing all execution steps.",
    "스팬 테이블 컬럼 선택": "Select Span Table Columns",
    "실행 단계 목록 표에서 표시하거나 숨길 열을 선택합니다.":
      "Choose which columns to show or hide in the execution span table.",
    "스팬 테이블 컬럼 표시 옵션": "Span table column visibility options",
    "원인 분석 보기 저장": "Save RCA View",
    "현재 선택된 RCA 필터·검색어·제외 이벤트 표시 설정을 저장된 보기로 보관합니다.":
      "Saves the active RCA filter, query, and excluded-event visibility settings as a saved view.",
    "대화 검색 조건 보기 저장": "Save Conversation Search View",
    "현재 대화 검색어·일치 방식·역할 필터 조건을 저장된 보기로 보관합니다.":
      "Saves the current conversation query, match mode, and role filters as a saved view.",
    "최근 생성: ": "Last generated: ",
    /* ===== Wave 4 (W4-065..075) Evidence Domain Upgrades ===== */
    "감사 원장 JSONL 내보내기": "Export Audit Ledger JSONL",
    "스팬 목록 JSONL 내보내기": "Export Spans JSONL",
    "Executive Brief MD": "Executive Brief MD",
    "RCA Executive Brief 마크다운 내보내기": "Export RCA Executive Brief Markdown",
    "선택한 원인 분석 사건의 임원 보고용 Executive Brief(상관≠인과 판정·핵심 인과·근거 요약)를 Markdown으로 저장합니다. (읽기 전용)":
      "Saves an executive brief Markdown report (Art. 3 correlation vs. causation verdict, causal chain, and evidence summary). (Read-only)",
    "RCA Executive Brief 마크다운을 내보냈습니다.": "Exported RCA Executive Brief Markdown.",
    "Executive Brief 마크다운을 내보냈습니다.": "Exported Executive Brief Markdown.",
    "JSONL 내보내기": "Export JSONL",
    "웹 수집 아티팩트 JSONL 내보내기": "Export Browser Artifacts JSONL",
    "현재 필터 조건의 웹 수집 아티팩트 메타데이터와 3종 지문 검증 결과를 JSONL 파일로 저장합니다. (원문 비노출)":
      "Saves filtered browser artifact metadata and 3-digest verification results as JSONL. (Raw HTML withheld)",
    "내보낼 웹 수집 아티팩트가 없습니다.": "No browser evidence artifacts available to export.",
    "대화 검색 결과 JSONL 내보내기": "Export Conversation Search JSONL",
    "현재 검색·필터 조건에 일치하는 대화 이력 목록을 JSONL 파일로 로컬 저장합니다. (읽기 전용)":
      "Saves matching conversation search results locally as a JSONL file. (Read-only)",
    "JSONL 파일을 내보냈습니다.": "Exported JSONL file.",
    "내보낼 데이터가 없습니다.": "No data available to export.",
    "운영 보고서 PDF 생성 완료": "Operational Report PDF Ready",
    "운영 보고서 PDF 생성 실패": "Operational Report PDF Failed",
    "인과 가설 검증됨 (헌법 제3조: 상관≠인과 충족)": "Causal Hypothesis Verified (Art. 3: Correlation ≠ Causation met)",
    /* ===== Wave 5 (W5-065..075) Evidence Domain Upgrades ===== */
    "인쇄": "Print",
    "감사 로그 인쇄": "Print Audit Log",
    "현재 필터링된 감사 로그 화면을 인쇄 또는 PDF로 출력합니다. (읽기 전용)":
      "Prints or saves the currently filtered audit log view as PDF. (Read-only)",
    "이 환경에서는 인쇄 기능을 호출할 수 없습니다.": "Printing is unavailable in this environment.",
    "집중 모드": "Focus Mode",
    "집중 모드 해제": "Exit Focus Mode",
    "실행 추적 집중 모드 전환": "Toggle Execution Trace Focus Mode",
    "사이드 탐색을 숨기고 실행 추적 워터폴을 풀폭으로 넓혀 확인합니다.":
      "Hides side navigation to expand the execution trace waterfall to full width.",
    "집중 모드를 활성화했습니다.": "Focus mode enabled.",
    "집중 모드를 해제했습니다.": "Focus mode disabled.",
    "메모장 추가": "Add to Scratchpad",
    "메모장에 스냅샷 추가": "Add Snapshot to Scratchpad",
    "메모장에 감사 스냅샷 추가": "Add Audit Snapshot to Scratchpad",
    "선택한 감사 레코드의 핵심 요약과 무결성 지문을 운영 메모장에 스냅샷으로 추가합니다.":
      "Appends the selected audit record summary and integrity fingerprint as a scratchpad snapshot.",
    "메모장에 RCA 스냅샷 추가": "Add RCA Snapshot to Scratchpad",
    "현재 선택된 원인 분석 요약과 인과 판정 근거를 운영 메모장에 스냅샷으로 추가합니다.":
      "Appends the selected RCA summary and causal verification evidence as a scratchpad snapshot.",
    "추가할 감사 기록이 없습니다.": "No audit record available to add.",
    "추가할 원인 분석 사건이 없습니다.": "No RCA case available to add.",
    "추가할 보고서가 없습니다.": "No report available to add.",
    "추가됨 ✓": "Added ✓",
    "아티팩트 크기": "Artifact Size",
    /* ===== Wave 6 (W6-065..075) Evidence Domain Upgrades ===== */
    "교대 핸드오버 (.md)": "Shift Handover (.md)",
    "교대 핸드오버 패키지 (.md)": "Shift Handover Package (.md)",
    "교대 핸드오버 패키지 마크다운 다운로드": "Download Shift Handover Package Markdown",
    "현재 운영 보고서·진행 장애·승인 대기·무결성 요약을 교대 인수인계용 Markdown 패키지로 즉시 저장합니다. (읽기 전용)":
      "Saves the current operational report, active incidents, pending approvals, and integrity summary as a shift handover Markdown package. (Read-only)",
    "교대 핸드오버 패키지(.md)를 다운로드했습니다.": "Downloaded shift handover package (.md).",
    "표시 시간대를 UTC 기준으로 전환했습니다.": "Switched display timezone to UTC.",
    "표시 시간대를 KST(한국 표준시) 기준으로 전환했습니다.": "Switched display timezone to KST (Asia/Seoul).",
    "시작 · 종료 시각": "Start / End Time",
    /* ===== Wave 7 (W7-065..075) Evidence Domain Upgrades ===== */
    "체크리스트": "Checklist",
    "체크리스트 추가": "Add to Checklist",
    "체크리스트 등록": "Register to Checklist",
    "감사 결손·주의 항목 체크리스트 추가": "Add Audit Gap/Caution to Checklist",
    "현재 원장 무결성 경고 또는 주의·차단 감사 항목을 운영 체크리스트에 등록합니다.":
      "Adds the current ledger integrity alert or caution/blocked audit item to the runbook checklist.",
    "감사 레코드 체크리스트 바로 추가": "Add Audit Record to Checklist",
    "운영 체크리스트로 바로 추가": "Add Directly to Runbook Checklist",
    "선택한 감사 레코드(#시퀀스·대상·지문)를 운영 체크리스트 후속 점검 항목으로 추가합니다.":
      "Adds the selected audit record (#seq, target, fingerprint) as a runbook follow-up checklist item.",
    "병목 체크리스트": "Bottleneck Checklist",
    "병목 스팬 조사 체크리스트 추가": "Add Bottleneck Span Investigation to Checklist",
    "현재 실행 추적의 최대 지연 병목 스팬(또는 선택 단계)을 운영 체크리스트 조사 항목으로 원클릭 등록합니다.":
      "Adds the peak-latency bottleneck span (or selected step) to the runbook checklist in one click.",
    "후속 체크리스트": "Follow-up Checklist",
    "원인 분석 후속 조치 체크리스트 추가": "Add RCA Follow-up to Checklist",
    "현재 원인 분석 사건의 후속 검증 및 조치 항목을 운영 체크리스트에 추가합니다.":
      "Adds follow-up verification and action items for the selected RCA case to the runbook checklist.",
    "웹 수집 실패·점검 항목 체크리스트 등록": "Register Browser Capture Issue to Checklist",
    "선택한 웹 수집 아티팩트의 수집 실패·지문 누락·인젝션 차단 점검 항목을 운영 체크리스트에 등록합니다.":
      "Registers capture failure, missing digests, or injection-block review items to the runbook checklist.",
    "추적 체크리스트": "Track Checklist",
    "중요 대화 추적 체크리스트 추가": "Add Important Conversation Tracking to Checklist",
    "선택한 대화 이력의 후속 추적 항목을 운영 체크리스트에 추가합니다.":
      "Adds a follow-up tracking item for the selected conversation to the runbook checklist.",
    "보고서 검토 체크리스트 추가": "Add Report Review to Checklist",
    "체크리스트에 추가할 감사 항목이 없습니다.": "No audit item available to add to checklist.",
    "체크리스트에 추가할 실행 추적 스팬이 없습니다.": "No trace span available to add to checklist.",
    "체크리스트에 추가할 원인 분석 사건이 없습니다.": "No RCA case available to add to checklist.",
    "체크리스트에 등록할 웹 수집 아티팩트가 없습니다.": "No browser artifact available to register to checklist.",
    "체크리스트에 추가할 대화 이력이 없습니다.": "No conversation record available to add to checklist.",
    "체크리스트에 추가할 보고서가 없습니다.": "No report available to add to checklist."
  };

  var EN_MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  function fmtKoMonthDay(mo, day, time) {
    var mIdx = Number(mo) - 1;
    var mName = EN_MONTHS[mIdx] || ("M" + mo);
    return mName + " " + Number(day) + (time ? (" " + time) : "");
  }

  /* Dynamic pattern rules: never hardcode individual counts/IDs/variables */
  var RULES = [
    /* Subscriptions & Scopes */
    [/^필터링된 감사 원장 (\d+)건\(해시 체인 검증 메타 포함\)을 JSONL로 내보냈습니다\.$/, function (_m, n) { return "Exported " + n + " filtered audit ledger entries (with hash-chain metadata) as JSONL."; }],
    [/^실행 추적 스팬 (\d+)건을 JSONL로 내보냈습니다\.$/, function (_m, n) { return "Exported " + n + " execution trace spans as JSONL."; }],
    [/^웹 수집 아티팩트 (\d+)건을 JSONL로 내보냈습니다\.$/, function (_m, n) { return "Exported " + n + " browser evidence artifacts as JSONL."; }],
    [/^대화 검색 결과 (\d+)건을 JSONL로 내보냈습니다\.$/, function (_m, n) { return "Exported " + n + " conversation search results as JSONL."; }],
    [/^운영 체크리스트에 추가했습니다: (.+)$/, function (_m, ttl) { return "Added to runbook checklist: " + subTr(ttl); }],
    [/^메모장에 스냅샷을 추가했습니다: (.+)$/, function (_m, ttl) { return "Added snapshot to scratchpad: " + subTr(ttl); }],
    [/^현재 필터 보기를 저장했습니다: (.+)$/, function (_m, lbl) { return "Saved current view: " + subTr(lbl); }],
    [/^감사 레코드\(#(\d+)\) 마크다운 요약을 클립보드에 복사했습니다\.$/, function (_m, seq) { return "Copied audit record (#" + seq + ") Markdown summary to clipboard."; }],
    [/^감사 로그 표시 건수를 (\d+)건으로 변경했습니다\.$/, function (_m, n) { return "Changed audit log page size to " + n + " items."; }],
    [/^이전 기록 (\d+)건 불러오는 중\.\.\.$/, function (_m, n) { return "Loading previous " + n + " records..."; }],
    [/^이전 기록 (\d+)건 더 보기$/, function (_m, n) { return "Load " + n + " older records"; }],
    [/^일부 운영 이력 조회에 실패했습니다 \((.+)\)\. 기존 표시 목록은 유지됩니다\.$/, function (_m, r) { return "Partial audit log fetch failed (" + subTr(r) + "). Existing rows are preserved."; }],
    [/^실행 추적 스팬 (\d+)건을 CSV로 내보냈습니다\.$/, function (_m, n) { return "Exported " + n + " execution trace spans as CSV."; }],
    [/^대화 검색 결과 (\d+)건을 CSV로 내보냈습니다\.$/, function (_m, n) { return "Exported " + n + " conversation search results as CSV."; }],
    [/^최대 지연 · (.+)$/, function (_m, ms) { return "Peak latency · " + ms; }],
    [/^인과 근거 (\d+)건 · (\d+)단계 \(제외 (\d+)건\)$/, function (_m, c, n, ex) { return c + " evidence · " + n + " steps (" + ex + " excluded)"; }],
    [/^필터 초기화 \((\d+)\)$/, function (_m, n) { return "Reset Filters (" + n + ")"; }],
    [/^(\d+)분 전$/, function (_m, n) { return n + "m ago"; }],
    [/^(\d+)시간 전$/, function (_m, n) { return n + "h ago"; }],
    [/^(\d+)일 전$/, function (_m, n) { return n + "d ago"; }],
    [/^감사 레코드\(#(\d+)\) JSON을 클립보드에 복사했습니다\.$/, function (_m, seq) { return "Copied audit record (#" + seq + ") JSON to clipboard."; }],
    [/^(.+) PDF 다운로드가 완료되었습니다 \((.+)\)\.$/, function (_m, kind, fn) { return subTr(kind) + " PDF download completed (" + fn + ")."; }],
    [/^PDF 생성에 실패했습니다 \((.+)\)\. 네트워크 및 메모리 상태를 확인한 뒤 다시 시도해 주세요\.$/, function (_m, msg) { return "PDF generation failed (" + subTr(msg) + "). Check network/memory status and retry."; }],
    [/^미수집 지문: (.+) \(0 또는 가상값으로 대체하지 않음\)$/, function (_m, cols) { return "Uncollected digests: " + subTr(cols) + " (never substituted with 0 or placeholder)"; }],
    [/^사유: (.+)$/, function (_m, r) { return "Reason: " + subTr(r); }],
    [/^구독 ([0-9a-fA-F]+)…([0-9a-fA-F]+)$/, function (_m, h, t) { return "Subscription " + h + "…" + t; }],
    [/^구독 (.+)$/, function (_m, rest) { return "Subscription " + subTr(rest); }],
    [/^전체 연결 범위 \((\d[\d,]*)개 리소스\)$/, function (_m, n) { return "All Connected Scopes (" + n + " resources)"; }],
    [/^(.+) \((\d[\d,]*) \/ 전체 (\d[\d,]*)개 리소스\)$/, function (_m, sc, a, b) { return subTr(sc) + " (" + a + " / " + b + " total resources)"; }],
    [/^(.+) \((\d[\d,]*)개 리소스\)$/, function (_m, sc, n) { return subTr(sc) + " (" + n + " resources)"; }],
    [/^리소스 그룹: (.+) \((\d[\d,]*)개\)$/, function (_m, rg, n) { return "Resource Group: " + rg + " (" + n + ")"; }],
    [/^선택 범위\((.+)\)는 리소스 분포에만 적용 · 운영 이벤트는 전체 범위 집계$/, function (_m, sc) {
      return "Selected scope (" + subTr(sc) + ") applies to resource distribution only · Operational events are aggregated across all scopes.";
    }],
    [/^선택 범위: (.+)$/, function (_m, sc) { return "Selected Scope: " + subTr(sc); }],
    [/^범위 필터를 '(.+)' 기준으로 동기화했습니다\.$/, function (_m, sc) { return "Synchronized scope filter to '" + subTr(sc) + "'."; }],
    [/^원인 분석 범위를 '(.+)' 기준으로 확인 중입니다\.$/, function (_m, sc) { return "Viewing RCA scope for '" + subTr(sc) + "'."; }],
    [/^보고서 범위를 '(.+)' 기준으로 전환했습니다\.$/, function (_m, sc) { return "Switched report scope to '" + subTr(sc) + "'."; }],

    /* Rust Audit & Policy Event Sentences */
    [/^(.+): (.+) 승인 요청$/, function (_m, subj, act) { return subTr(subj) + ": " + subTr(act) + " Approval Request"; }],
    [/^(.+): (.*)승인 기한 만료로 자동 차단$/, function (_m, subj, act) { return subTr(subj) + ": " + (act ? subTr(act.trim()) + " " : "") + "Auto-Blocked (Approval Expired)"; }],
    [/^(.+): (.*)승인 전달 불가로 자동 차단$/, function (_m, subj, act) { return subTr(subj) + ": " + (act ? subTr(act.trim()) + " " : "") + "Auto-Blocked (Approval Undeliverable)"; }],
    [/^(.+): 위험 평가 결과 (.+)$/, function (_m, subj, dec) { return subTr(subj) + ": Risk Evaluation — " + subTr(dec); }],
    [/^(.+): 원인 분석 가설 기록$/, function (_m, subj) { return subTr(subj) + ": RCA Hypothesis Recorded"; }],
    [/^(.+): (.+)으로 조치 보류$/, function (_m, subj, why) { return subTr(subj) + ": Action Held (" + subTr(why) + ")"; }],
    [/^(.+): 정책 준수 검증 완료$/, function (_m, subj) { return subTr(subj) + ": Policy Compliance Verified"; }],
    [/^(.+): T0 OPA 정책 규칙 평가$/, function (_m, subj) { return subTr(subj) + ": T0 OPA Policy Rule Evaluation"; }],
    [/^(.+): 운영 제어 루프 관측 완료$/, function (_m, subj) { return subTr(subj) + ": Control-Loop Observation Completed"; }],
    [/^(.+?)\s+대상\s+T0 OPA 결정론 정책 규칙을 평가했습니다\.\s*\((.+)\)$/, function (_m, target, why) {
      return "Evaluated T0 OPA deterministic policy rules for " + subTr(target) + ". (" + subTr(why) + ")";
    }],
    [/^(.+?)\s+대상\s+T0 OPA 결정론 정책 규칙을 평가했습니다\.\s*\((.+?)(?:…|\.{3})$/, function (_m, target, why) {
      return "Evaluated T0 OPA deterministic policy rules for " + subTr(target) + ". (" + subTr(why) + "…)";
    }],
    [/^(.+?)\s+대상\s+T0 OPA 결정론 정책 규칙을 평가했습니다\.$/, function (_m, target) {
      return "Evaluated T0 OPA deterministic policy rules for " + subTr(target) + ".";
    }],
    [/^(.+) T0 OPA 결정론 정책 규칙을 평가했습니다\.(?:\s*\((.+?)(?:\)|…|\.{3}))?$/, function (_m, pre, why) {
      return "Evaluated T0 OPA deterministic policy rules (" + subTr(pre) + ")." + (why ? (" (" + subTr(why) + ")") : "");
    }],
    [/^담당자 승인 대기 (\d[\d,]*)건\((?:침묵≠승인|승인 전 변경 미실행)\) · 승인 후 조치 (\d[\d,]*)건 · 자동 조치 (\d[\d,]*)건 · 실제 변경 실행 (\d[\d,]*)건$/, function (_m, a, b, c, d) {
      return a + " pending steward approval (no mutation before approval) · " + b + " approved actions · " + c + " auto actions · " + d + " executed mutations";
    }],
    [/^승인 대기 (\d[\d,]*)건 \(([^·]+) · (?:침묵≠승인|승인 전 변경 미실행)\) · 승인자\/실행자 100% 분리$/, function (_m, n, id) {
      return n + " pending approval (" + id.trim() + " · no mutation before approval) · 100% approver/executor separation";
    }],
    [/^직접 인과 경로 미확정으로 영향 반경 추측 보류 \(미측정\)$/, function () {
      return "Blast radius withheld without a confirmed direct causal path (unmeasured)";
    }],
    [/^(.+): 과거 사례 대조 결과 (.+)$/, function (_m, subj, why) { return subTr(subj) + ": Historical Comparison — " + subTr(why); }],
    [/^(.+) 대상 (.+) 실행 전 운영자 확인을 요청했습니다\.$/, function (_m, target, act) {
      return "Requested operator confirmation before executing " + subTr(act) + " on " + subTr(target) + ".";
    }],
    [/^대상 리소스 미지정 상태의 (.+) 실행 전 운영자 확인을 요청했습니다\.$/, function (_m, act) {
      return "Requested operator confirmation before executing " + subTr(act) + " (target resource unspecified).";
    }],
    [/^(.+) 승인 응답이 기한 내에 수신되지 않아 실행을 안전 차단했습니다\. (?:침묵은 권한을 부여하지 않습니다|미응답 시 자동 승인되지 않습니다)\.$/, function (_m, pre) {
      return "Safely blocked execution (" + subTr(pre) + ") because approval timed out. Unanswered requests are never auto-approved.";
    }],
    [/^(.+) 승인 요청을 전달할 수 없어 실행을 안전 차단했습니다\. (?:침묵은 권한을 부여하지 않습니다|담당자 승인 없이는 실행되지 않습니다)\.$/, function (_m, pre) {
      return "Safely blocked execution (" + subTr(pre) + ") because the approval request could not be delivered. No execution occurs without steward approval.";
    }],
    [/^(\d[\d,]*)건 · 승인 전 실행 없음$/, function (_m, n) {
      return n + " pending · No execution before approval";
    }],
    [/^(.+) 통합 위험 게이트가 검토해 '(.+)'로 판정했습니다\.$/, function (_m, pre, dec) {
      return "Unified Risk Gate reviewed (" + subTr(pre) + ") and decided '" + subTr(dec) + "'.";
    }],
    [/^안전 경계 내에서 (.+) '(.+)' 조치를 수행·기록했습니다\.$/, function (_m, target, act) {
      return "Executed and recorded '" + subTr(act) + "' on " + subTr(target) + " within safety boundaries.";
    }],
    [/^(.+)에서 (.+) 위반 사유를 식별했습니다\. (.+)$/, function (_m, target, subj, reason) {
      return "Identified " + subTr(subj) + " violation on " + subTr(target) + ". " + subTr(reason);
    }],
    [/^(.+) 관련 원인 가설을 도출했습니다\. (.+)$/, function (_m, subj, reason) {
      return "Derived root cause hypothesis for " + subTr(subj) + ". " + subTr(reason);
    }],
    [/^(.+) 기반 근본 원인 가설을 도출해 운영 이력에 기록했습니다\.$/, function (_m, pre) {
      return "Derived root cause hypothesis (" + subTr(pre) + ") and recorded it in the operational ledger.";
    }],
    [/^(.+) 규칙 기반 확인 정보가 충분하지 않아 자동 조치 없이 보류했습니다\.$/, function (_m, pre) {
      return "Held without autonomous action (" + subTr(pre) + ") due to insufficient rule-based evidence.";
    }],
    [/^(.+) 규칙 기반 정책 평가 결과 위반 항목이 없어 정상 상태로 기록했습니다\.$/, function (_m, pre) {
      return "Rule-based policy evaluation (" + subTr(pre) + ") found no violations; recorded as compliant.";
    }],
    [/^(.+) 과거 검증 사례와의 유사도를 비교 평가했으며 기준 미달 시 보류합니다\.$/, function (_m, pre) {
      return "Compared similarity against verified precedents (" + subTr(pre) + "); held if below threshold.";
    }],
    [/^(.+) 최신 운영 상태 스냅샷을 수집해 변경 불가 운영 이력에 기록했습니다\.$/, function (_m, pre) {
      return "Collected latest operational state snapshot (" + subTr(pre) + ") and sealed it in the immutable ledger.";
    }],
    [/^(.+) '(.+)' 이벤트가 무결성 체인에 봉인되었습니다\.$/, function (_m, pre, act) {
      return "Event '" + subTr(act) + "' (" + subTr(pre) + ") sealed into the integrity chain.";
    }],
    [/^(.+)에서 (.+) 대상 '(.+)' 작업을 기록했습니다\.$/, function (_m, actor, target, act) {
      return subTr(actor) + " recorded '" + subTr(act) + "' for " + subTr(target) + ".";
    }],
    [/^(.+)에서 (.+) 기준 '(.+)' 단계를 기록했습니다\.$/, function (_m, actor, stage, kind) {
      return subTr(actor) + " recorded '" + subTr(kind) + "' at stage " + subTr(stage) + ".";
    }],
    [/^(.+)에서 '(.+)' 작업을 기록했습니다\.$/, function (_m, actor, kind) {
      return subTr(actor) + " recorded '" + subTr(kind) + "'.";
    }],
    [/^(.+)에서 '(.+)' 단계를 처리했습니다\. \((.+)\)$/, function (_m, actor, step, meta) {
      return subTr(actor) + " processed step '" + subTr(step) + "'. (" + subTr(meta) + ")";
    }],
    [/^(.+) \((.+)\) 단계가 워크플로에 기록되었습니다\.$/, function (_m, kind, step) {
      return subTr(kind) + " (" + subTr(step) + ") recorded in workflow.";
    }],
    [/^(.+) 단계가 워크플로에 기록되었습니다\.$/, function (_m, kind) {
      return subTr(kind) + " step recorded in workflow.";
    }],
    [/^(.+) 대상$/, function (_m, t) { return "Target: " + subTr(t); }],
    [/^(.+) 조치$/, function (_m, a) { return subTr(a) + " Action"; }],

    /* Workflows, Traces, RCA Cases */
    [/^아키텍처 검토 흐름(.*)$/, function (_m, s) { return "Architecture Review Flow" + subTr(s); }],
    [/^배포 승인 실행 흐름(.*)$/, function (_m, s) { return "Deployment Approval Flow" + subTr(s); }],
    [/^안전 롤백 복구 흐름(.*)$/, function (_m, s) { return "Safe Rollback Recovery Flow" + subTr(s); }],
    [/^정기 관측 캠페인(.*)$/, function (_m, s) { return "Scheduled Observation Campaign" + subTr(s); }],
    [/^담당자 승인 요청 흐름(.*)$/, function (_m, s) { return "Steward Approval Request Flow" + subTr(s); }],
    [/^장애 원인 분석 흐름(.*)$/, function (_m, s) { return "Incident RCA Flow" + subTr(s); }],
    [/^운영 실행 흐름 · (.+)$/, function (_m, s) { return "Operational Execution Flow · " + subTr(s); }],
    [/^운영 실행 흐름 \((.+)\)$/, function (_m, s) { return "Operational Execution Flow (" + s + ")"; }],
    [/^(.+) · 워크플로 \((\d[\d,]*)단계\)$/, function (_m, t, n) { return subTr(t) + " · Workflow (" + n + " steps)"; }],
    [/^(.+) · (.+) \((\d[\d,]*)단계\)$/, function (_m, a, b, n) { return subTr(a) + " · " + subTr(b) + " (" + n + " steps)"; }],
    [/^(.+) \((\d[\d,]*)단계\)$/, function (_m, a, n) { return subTr(a) + " (" + n + " steps)"; }],
    [/^(.+) 컨테이너 재시작 비율 급증 감지$/, function (_m, r) { return r + " Container Restart Rate Surge Detected"; }],
    [/^(.+) 구성 기준선 편차\(Drift\) 확인$/, function (_m, r) { return r + " Configuration Drift Detected"; }],
    [/^(.+) 커넥션 풀 포화 감지$/, function (_m, r) { return r + " Connection Pool Saturation Detected"; }],
    [/^(.+) CPU 사용률 임계치 초과$/, function (_m, r) { return r + " CPU Utilization Threshold Exceeded"; }],
    [/^(.+) 메모리 압박 감지$/, function (_m, r) { return r + " Memory Pressure Detected"; }],
    [/^(.+) 응답 지연 · 시간 초과 감지$/, function (_m, r) { return r + " Latency & Timeout Detected"; }],
    [/^(.+) 운영 상태 이상 감지$/, function (_m, r) { return r + " Operational Anomaly Detected"; }],
    [/^(.+) 운영 이상 감지$/, function (_m, r) { return r + " Operational Anomaly Detected"; }],
    [/^(.+) 운영 이상 원인 분석$/, function (_m, r) { return r + " Operational Anomaly RCA"; }],
    [/^(.+) 운영 사건 분석$/, function (_m, id) { return id + " Operational Incident Analysis"; }],
    [/^(.+)에 대한 시간 선행성 및 토폴로지 근거를 대조 중입니다\.$/, function (_m, t) {
      return "Cross-checking temporal precedence and topology evidence for " + subTr(t) + ".";
    }],
    [/^심각도 (.+) · 담당자 승인 대기열에 (\d[\d,]*)건 대기 중$/, function (_m, sev, n) {
      return "Severity " + subTr(sev) + " · " + n + " pending in steward approval queue";
    }],
    [/^심각도 (.+) · (.+)$/, function (_m, sev, rest) { return "Severity " + subTr(sev) + " · " + subTr(rest); }],
    [/^심각도 (.+)$/, function (_m, sev) { return "Severity " + subTr(sev); }],
    [/^대상 리소스 (\d[\d,]*)개 \(전체 범위 기준\)$/, function (_m, n) { return n + " target resources (All scopes)"; }],
    [/^진행 중 장애 (.+) 원인 확정 및 대응 점검$/, function (_m, num) {
      return "Confirm root cause & review response for active incident " + num;
    }],
    [/^코드 보안 중요·높음 취약점 (\d[\d,]*)건 우선 개선 계획 승인$/, function (_m, n) {
      return "Approve remediation plan for " + n + " Critical/High code security findings";
    }],
    [/^최근 스캔 총 (\d[\d,]*)건 중 중요·높음 (\d[\d,]*)건 식별 \(전체 저장소 기준\)$/, function (_m, tot, ch) {
      return ch + " Critical/High identified out of " + tot + " recent findings (All repositories)";
    }],

    /* Report Narratives, Integrity & Metrics */
    [/^최근 (\d[\d,]*)건 부분 검사 · 결손 (\d[\d,]*)건$/, function (_m, a, b) {
      return "Checked last " + a + " · " + b + " gaps";
    }],
    [/^전체 (\d[\d,]*)건 검사 · 결손 (\d[\d,]*)건$/, function (_m, a, b) {
      return "Checked all " + a + " · " + b + " gaps";
    }],
    [/^자산 · 통제: 현재 (\d[\d,]*)개 연결 자산\(연결 관계 (\d[\d,]*)건\)을 모니터링 중이며, (.+) 운영 이력 (\d[\d,]*)건 중 감시 전용 비중은 (.+)입니다\. \((.+)\)$/,
      function (_m, assets, links, win, cnt, pct, integ) {
        return "Assets & Control: Monitoring " + assets + " connected assets (" + links + " links); " + pct + " shadow-only across " + cnt + " ledger records in " + subTr(win) + ". (" + subTr(integ) + ")";
      }],
    [/^즉시 주목 리스크: 진행 중 장애 (\d[\d,]*)건\(전체 (\d[\d,]*)건\), 담당자 승인 대기 (\d[\d,]*)건, 코드 보안 중요·높음 (\d[\d,]*)건\(전체 (\d[\d,]*)건\)이 식별되어 담당자 검토 및 승인이 필요합니다\.$/,
      function (_m, incO, incT, hil, csCH, csT) {
        return "Immediate Risks: " + incO + " active incidents (" + incT + " total), " + hil + " pending steward approvals, and " + csCH + " Critical/High code security findings (" + csT + " total) require review.";
      }],
    [/^아직 수집되지 않은 항목: 외부 과금·청구서 데이터는 연동 전이며, 모니터링 점검 완료는 (\d[\d,]*) \/ (\d[\d,]*)건, 웹 수집 자료는 (\d[\d,]*)건입니다\.$/,
      function (_m, a, b, c) {
        return "Uncollected Items: External billing data is not yet connected; monitoring check completion is " + a + " / " + b + ", browser captures: " + c + ".";
      }],
    [/^완료 (\d[\d,]*) \/ 전체 (\d[\d,]*)건$/, function (_m, a, b) { return "Completed " + a + " / " + b + " total"; }],
    [/^안전 보관 (\d[\d,]*) \/ 전체 (\d[\d,]*)건$/, function (_m, a, b) { return "Protected " + a + " / " + b + " total"; }],
    [/^누적 (\d[\d,]*)건 검증$/, function (_m, n) { return n + " cumulative verified"; }],
    [/^전체 (\d[\d,]*)건 중 (\d+(?:\.\d+)?)%$/, function (_m, n, p) { return p + "% of " + n + " total"; }],
    [/^전체 (\d[\d,]*)건 중 \(전체 저장소 기준\)$/, function (_m, n) { return "Of " + n + " total (All repositories)"; }],
    [/^전체 (\d[\d,]*)건 중 대응 진행 중 \(전체 범위\)$/, function (_m, n) { return "Active out of " + n + " total (All scopes)"; }],
    [/^전체 (\d[\d,]*)건 중$/, function (_m, n) { return "Of " + n + " total"; }],
    [/^보관 (\d[\d,]*)건 · 보류 미수집$/, function (_m, n) { return n + " stored · Withheld uncollected"; }],
    [/^진행 중 장애 (\d[\d,]*)건$/, function (_m, n) { return n + " Active Incidents"; }],
    [/^전체 장애 (\d[\d,]*)건 · 상태 변경 (\d[\d,]*)건 · 워크플로 (\d[\d,]*)건$/, function (_m, a, b, c) {
      return a + " total incidents · " + b + " transitions · " + c + " workflows";
    }],
    [/^승인 대기 (\d[\d,]*)건$/, function (_m, n) { return n + " Pending Approvals"; }],
    [/^(.+) 감시 전용 (.+) · 자동 변경 실행 (\d[\d,]*)건 · (.+)$/, function (_m, win, pct, act, integ) {
      return subTr(win) + " Shadow " + pct + " · " + act + " auto-executions · " + subTr(integ);
    }],
    [/^(.+) · 전체 범위$/, function (_m, win) { return subTr(win) + " · All Scopes"; }],
    [/^중요·높음 (\d[\d,]*)건$/, function (_m, n) { return n + " Critical/High"; }],
    [/^코드 보안 총 (\d[\d,]*)건 중 중요·높음 (\d[\d,]*)건 · 주의 항목 (\d[\d,]*)건$/, function (_m, a, b, c) {
      return b + " Critical/High of " + a + " code security findings · " + c + " cautions";
    }],
    [/^(\d[\d,]*)개 자산 모니터링$/, function (_m, n) { return n + " Assets Monitored"; }],
    [/^연결 관계 (\d[\d,]*)건 · 보관 정책 (\d[\d,]*)건\(자동 삭제 방지 (\d[\d,]*)건\) · 비용: 미수집$/, function (_m, a, b, c) {
      return a + " links · " + b + " retention policies (" + c + " protected) · Cost: Uncollected";
    }],
    [/^연결 관계 (\d[\d,]*)건 · (.+)$/, function (_m, n, sc) { return n + " links · " + subTr(sc); }],
    [/^(.+) 위험·승인 기록 (\d[\d,]*)건 \(전체 범위\)$/, function (_m, win, n) {
      return subTr(win) + " Risk & Approval records: " + n + " (All scopes)";
    }],
    [/^전체 (\d[\d,]*)건 · (.+)$/, function (_m, n, rest) { return n + " total · " + subTr(rest); }],
    [/^(.+) 감시 전용 (\d[\d,]*)건 · 승인 후 조치 (\d[\d,]*)건 · 자동 조치 (\d[\d,]*)건$/, function (_m, win, a, b, c) {
      return subTr(win) + " Shadow " + a + " · Enforce " + b + " · Auto " + c;
    }],
    [/^진행 중 (\d[\d,]*)건 \/ 전체 (\d[\d,]*)건 · 상태 변경 (\d[\d,]*)건$/, function (_m, a, b, c) {
      return "Active " + a + " / " + b + " total · " + c + " state transitions";
    }],
    [/^코드 보안 중요·높음 (\d[\d,]*)건 · 승인 대기 (\d[\d,]*)건 · 주의 항목 (\d[\d,]*)건$/, function (_m, a, b, c) {
      return "Code Security Critical/High " + a + " · Pending Approvals " + b + " · Cautions " + c;
    }],
    [/^보관 정책 (\d[\d,]*)건\(자동 삭제 방지 (\d[\d,]*)건\) · 알림 전달 (\d[\d,]*)건$/, function (_m, a, b, c) {
      return a + " retention policies (" + b + " protected) · " + c + " notifications";
    }],
    [/^수집 완료 · (.+) (\d[\d,]*)건 \/ 누적 (\d[\d,]*)건$/, function (_m, win, a, b) {
      return "Collected · " + subTr(win) + " " + a + " / " + b + " total";
    }],
    [/^수집 완료 · (\d[\d,]*) \/ 전체 (\d[\d,]*)개$/, function (_m, a, b) { return "Collected · " + a + " / " + b + " total"; }],
    [/^수집 완료 · (\d[\d,]*) \/ (\d[\d,]*)개$/, function (_m, a, b) { return "Collected · " + a + " / " + b; }],
    [/^수집 완료 · 대기 (\d[\d,]*)건 \(전체 범위\)$/, function (_m, n) { return "Collected · " + n + " pending (All scopes)"; }],
    [/^수집 완료 · 중요·높음 (\d[\d,]*) \/ (\d[\d,]*)건$/, function (_m, a, b) { return "Collected · Critical/High " + a + " / " + b; }],
    [/^수집 완료 · 보관 (\d[\d,]*)건$/, function (_m, n) { return "Collected · " + n + " stored"; }],
    [/^수집 완료 · (\d[\d,]*)건 \(전체 범위\)$/, function (_m, n) { return "Collected · " + n + " (All scopes)"; }],
    [/^수집 완료 · (.+) (\d[\d,]*)건 · (.+)$/, function (_m, win, n, rest) {
      return "Collected · " + subTr(win) + " " + n + " · " + subTr(rest);
    }],
    [/^수집 완료 · (\d[\d,]*)건$/, function (_m, n) { return "Collected · " + n; }],
    [/^수집 완료 · (\d[\d,]*)개$/, function (_m, n) { return "Collected · " + n; }],
    [/^(.+) 동안 (\d[\d,]*)건\(누적 (\d[\d,]*)건\)의 운영 기록이 변경 불가 이력에 저장되었으며, 위변조 점검 결과는 '(.+)'입니다\.$/,
      function (_m, win, a, b, integ) {
        return "During " + subTr(win) + ", " + a + " operational records (" + b + " cumulative) were sealed in the immutable ledger; integrity check: '" + subTr(integ) + "'.";
      }],
    [/^동일 기간 담당자 승인·위험 평가 기록은 (\d[\d,]*)건, 자동 변경 실행은 (\d[\d,]*)건\(감시 전용 비중 (.+)\)입니다\.$/,
      function (_m, a, b, pct) {
        return "In the same window, " + a + " approval/risk records and " + b + " autonomous executions were recorded (Shadow-only share: " + pct + ").";
      }],
    [/^누적 (\d[\d,]*)건 · (.+)$/, function (_m, n, rest) { return n + " cumulative · " + subTr(rest); }],
    [/^승인·위험 평가 \((.+)\)$/, function (_m, win) { return "Approvals & Risk Eval (" + subTr(win) + ")"; }],
    [/^현재 승인 대기 (\d[\d,]*)건 \(전체 범위\)$/, function (_m, n) { return n + " pending approvals (All scopes)"; }],
    [/^대상 범위: (.+) · 상태 변경 (\d[\d,]*)건$/, function (_m, sc, n) { return "Scope: " + subTr(sc) + " · " + n + " transitions"; }],
    [/^사건 (\d[\d,]*)건\(진행 중 (\d[\d,]*)건\) · 워크플로 (\d[\d,]*)건 · 상태 변경 (\d[\d,]*)건$/, function (_m, a, b, c, d) {
      return a + " incidents (" + b + " active) · " + c + " workflows · " + d + " transitions";
    }],
    [/^웹 수집 자료 (\d[\d,]*)건 · 알림 전달 (\d[\d,]*)건$/, function (_m, a, b) {
      return a + " browser captures · " + b + " notifications";
    }],
    [/^보관 정책 (\d[\d,]*)건 수집 완료$/, function (_m, n) { return n + " retention policies collected"; }],
    [/^총 (\d[\d,]*)건의 데이터 보관 정책 중 (\d[\d,]*)건이 자동 삭제 방지\(안전 보관\)로 구성되어 운영 기록 임의 삭제를 방지하고 있습니다\.$/,
      function (_m, a, b) {
        return b + " of " + a + " retention policies have auto-delete protection enabled to prevent unauthorized deletion of operational records.";
      }],
    [/^연결 범위 (\d[\d,]*)개 · (\d[\d,]*)개 자산 수집$/, function (_m, a, b) {
      return a + " connected scopes · " + b + " assets collected";
    }],
    [/^총 (\d[\d,]*)개 연결 자산\(연결 관계 (\d[\d,]*)건\)이 (\d[\d,]*)개 구독·리소스 그룹 범위에 분포해 있으며, 선택 범위\((.+)\)에는 (\d[\d,]*)개 자산이 포함됩니다\.$/,
      function (_m, a, b, c, sc, d) {
        return a + " connected assets (" + b + " links) span " + c + " scopes; selected scope (" + subTr(sc) + ") includes " + d + " assets.";
      }],
    [/^전체 (\d[\d,]*)개 중 · 연결 관계 (\d[\d,]*)건$/, function (_m, a, b) { return "Of " + a + " total · " + b + " links"; }],
    [/^보관 정책 (\d[\d,]*)건 적용 \(전체 범위\)$/, function (_m, n) { return n + " retention policies applied (All scopes)"; }],
    [/^(\d[\d,]*)개 자산$/, function (_m, n) { return n + " assets"; }],

    /* Dynamic UI Counts, Badges, Timelines, Drawers, Toasts */
    [/^초기 (\d[\d,]*)건 표시 · 로컬 시각\(KST\)$/, function (_m, n) { return "Showing initial " + n + " · Local time (KST)"; }],
    [/^이전 기록 (\d[\d,]*)건 더 보기$/, function (_m, n) { return "Load " + n + " Older Records"; }],
    [/^초기화 \((\d[\d,]*)건\)$/, function (_m, n) { return "Reset (" + n + ")"; }],
    [/^초기화 \((\d[\d,]*)\)$/, function (_m, n) { return "Reset (" + n + ")"; }],
    [/^원장 기록 #(\d+) → #(\d+) 무결성 경고 · 체인 결손 점검 필요$/, function (_m, a, b) { return "Ledger #" + a + " → #" + b + " Integrity Alert · Check hash-chain gap"; }],
    [/^원장 기록 #(\d+) → #(\d+) 체인 연결 일치 · 결손\(Gap\) 0건$/, function (_m, a, b) { return "Ledger #" + a + " → #" + b + " Chain Verified · 0 Gaps"; }],
    [/^원장 기록 #(\d+) \(최초 기록\) · 결손\(Gap\) 0건$/, function (_m, n) { return "Ledger #" + n + " (Genesis Record) · 0 Gaps"; }],
    [/^원장 기록 #(\d+) 무결성 경고 · 체인 결손 점검 필요$/, function (_m, n) { return "Ledger #" + n + " Integrity Alert · Check hash-chain gap"; }],
    [/^원장 기록 #(\d+) 체인 연결 일치 · 결손\(Gap\) 0건$/, function (_m, n) { return "Ledger #" + n + " Chain Verified · 0 Gaps"; }],
    [/^원본 JSONB 원장 레코드 \(#(\d+)\)$/, function (_m, n) { return "Raw JSONB Ledger Record (#" + n + ")"; }],
    [/^필터링된 감사 증적 번들\((\d[\d,]*)건 · SHA-256 포함\)을 JSON으로 내보냈습니다\.$/, function (_m, n) {
      return "Exported filtered audit bundle (" + n + " records with SHA-256) as JSON.";
    }],
    [/^필터링된 감사 로그 (\d[\d,]*)건\(SHA-256 증적 포함\)을 CSV로 내보냈습니다\.$/, function (_m, n) {
      return "Exported " + n + " filtered audit records (with SHA-256) as CSV.";
    }],
    [/^이전 연결 감사 기록\(#(\d+)\)으로 이동했습니다\.$/, function (_m, n) { return "Jumped to previous linked audit record (#" + n + ")."; }],
    [/^연결된 이전 시퀀스\(#(\d+)\)를 찾을 수 없습니다\.$/, function (_m, n) { return "Could not find linked previous sequence (#" + n + ")."; }],
    [/^이전 체인 감사 기록\(#(\d+)\)을 불러왔습니다\.$/, function (_m, n) { return "Loaded previous chain audit record (#" + n + ")."; }],
    [/^이전 감사 기록 (\d[\d,]*)건을 추가로 불러왔습니다\.$/, function (_m, n) { return "Loaded " + n + " older audit records."; }],
    [/^실시간 운영 이력 · 현재 (\d[\d,]*) \/ 전체 (\d[\d,]*)건 · (.+)$/, function (_m, a, b, rest) {
      return "Live Operational Ledger · " + a + " / " + b + " total · " + subTr(rest);
    }],
    [/^(.+) \/ 로드 (\d[\d,]*)건 · 행 클릭 시 상세 근거$/, function (_m, a, b) {
      return subTr(a) + " / " + b + " loaded · Click a row for details";
    }],
    [/^최근 사건: (.+)$/, function (_m, rest) { return "Latest Event: " + subTr(rest); }],
    [/^검증 (\d[\d,]*) \/ 전체 (\d[\d,]*)건 · (.+)$/, function (_m, a, b, rest) {
      return "Verified " + a + " / " + b + " total · " + subTr(rest);
    }],
    [/^(.+) 실 DB (\d[\d,]*)건 로드 · 클릭하여 전체 보기$/, function (_m, win, n) {
      return subTr(win) + " · " + n + " live DB records loaded · Click to view all";
    }],
    [/^전체 감사 기록 \((.+) 실측 원장\)$/, function (_m, win) { return "All Audit Records (" + subTr(win) + " Live Ledger)"; }],
    [/^PostgreSQL 운영 이력 실측 집계 \((\d[\d,]*)건\)\. 클릭하면 전체 보기로 전환합니다\.$/, function (_m, n) {
      return "Live PostgreSQL ledger count (" + n + "). Click to view all.";
    }],
    [/^경고 · 결손 (\d[\d,]*)건$/, function (_m, n) { return "Alert · " + n + " gaps"; }],
    [/^검증 시각 (.+) \(KST\) · 결손 (\d[\d,]*)건$/, function (_m, ts, n) { return "Verified at " + ts + " (KST) · " + n + " gaps"; }],
    [/^실시간 동기화 중 · 누적 감사 (\d[\d,]*)건 · 응답 (\d+)ms$/, function (_m, n, ms) {
      return "Live Sync · " + n + " cumulative audits · " + ms + "ms";
    }],
    [/^실시간 동기화 · 신규 감사 기록 \+(\d[\d,]*)건 자동 반영됨$/, function (_m, n) {
      return "Live Sync · +" + n + " new audit records auto-applied";
    }],
    [/^최근 기록: (.+)$/, function (_m, ts) { return "Latest Record: " + subTr(ts); }],
    [/^주체: (.+)$/, function (_m, a) { return "Actor: " + subTr(a); }],
    [/^대상 리소스: (.+) · 규칙: (.+)$/, function (_m, t, r) { return "Target: " + subTr(t) + " · Rule: " + subTr(r); }],
    [/^(.+) \(실측 원장 · 로컬 시각\)$/, function (_m, ts) { return ts + " (Live Ledger · Local Time)"; }],
    [/^2단계 안전 기록 여정의 (.+) 단계 상태입니다\.$/, function (_m, st) { return "Stage '" + subTr(st) + "' of the two-phase safety record journey."; }],

    /* Trace & RCA Dynamic */
    [/^(\d[\d,]*)개 단계$/, function (_m, n) { return n + " spans"; }],
    [/^(\d[\d,]*)개 사건 \((\d[\d,]*)(?:단계|\s*steps?)\)$/, function (_m, a, b) { return a + " events (" + b + " spans)"; }],
    [/^총 (\d[\d,]*)단계 · 소요 (.+) · 현재 단계 상태: (.+): 단계를 누르면 근거가 연동됩니다\.$/, function (_m, n, dur, st) {
      return "Total " + n + " spans · Duration " + subTr(dur) + " · Current stage: " + subTr(st) + " — click any span to sync evidence.";
    }],
    [/^(.+) · (?:실행 추적 워터폴|Execution Waterfall) \((\d[\d,]*)(?:개 단계|\s*spans?) · (.+)\)$/, function (_m, id, n, dur) {
      return subTr(id) + " · Execution Waterfall (" + n + " spans · " + subTr(dur) + ")";
    }],
    [/^실시간 연결 · (.+)$/, function (_m, rest) { return "Live Connected · " + subTr(rest); }],
    [/^기록 무결성: (.+)$/, function (_m, rest) { return "Record Integrity: " + subTr(rest); }],
    [/^관측·시작 기록 (\d[\d,]*)건 · 상관관계와 인과관계를 구분해 수집합니다\.$/, function (_m, n) {
      return n + " observation/start records · Separates correlation from causation.";
    }],
    [/^정책·위험 평가 기록 (\d[\d,]*)건이 규칙 기반\(T0\/T1\)으로 평가되었습니다\.$/, function (_m, n) {
      return n + " policy/risk evaluations processed deterministically (T0/T1).";
    }],
    [/^승인 절차 기록 (\d[\d,]*)건 · 승인자와 실행자 신원을 분리합니다\.$/, function (_m, n) {
      return n + " approval records · Approver and executor identities separated.";
    }],
    [/^실행 (\d[\d,]*)건 · 독립 검증 (\d[\d,]*)건 \(실행 성공과 효과 검증을 분리\)$/, function (_m, a, b) {
      return a + " executions · " + b + " independent verifications (separated from dispatch)";
    }],
    [/^(.+) 사건의 6단계 안전 수명주기 중 (.+) 상태입니다\.$/, function (_m, id, st) {
      return "Stage '" + subTr(st) + "' of the 6-stage safety lifecycle for " + id + ".";
    }],
    [/^(\d[\d,]*)건 \(확정 (\d[\d,]*) · 보류 (\d[\d,]*)\)$/, function (_m, a, b, c) {
      return a + " (" + b + " confirmed · " + c + " held)";
    }],
    [/^관련 없는 이벤트 보기 \((\d[\d,]*)\)$/, function (_m, n) { return "Show Unrelated Events (" + n + ")"; }],
    [/^관련 없는 이벤트 숨기기 \((\d[\d,]*)\)$/, function (_m, n) { return "Hide Unrelated Events (" + n + ")"; }],
    [/^인과 경로: (.+)$/, function (_m, rest) { return "Causal Path: " + subTr(rest); }],
    [/^선택 항목: (.+)$/, function (_m, rest) { return "Selected: " + subTr(rest); }],
    [/^근거 확인 · (.+)$/, function (_m, rest) { return "Confirmed · " + subTr(rest); }],
    [/^근거 부족 보류 · (.+)$/, function (_m, rest) { return "Held (Insufficient Evidence) · " + subTr(rest); }],
    [/^상태: (.+)$/, function (_m, rest) { return "Status: " + subTr(rest); }],
    [/^이력 (.+)$/, function (_m, rest) { return "History " + subTr(rest); }],
    [/^실측 근거 범위: 관측 상태 전이 (\d[\d,]*)건 대조 완료\. 직접 연결 근거가 없는 동시 전이는 원인으로 단정하지 않고 제외 영역으로 분리했습니다\.$/,
      function (_m, n) {
        return "Live evidence scope: cross-checked " + n + " state transitions. Concurrent transitions without a direct causal path are isolated as excluded.";
      }],
    [/^실측 근거 범위: 관측 상태 전이 (\d[\d,]*)건을 대조했으나 직접 인과 경로가 입증되지 않아 추측성 원인 확정을 보류했습니다\. \(확신도 미측정 · 0 대체 금지\)$/,
      function (_m, n) {
        return "Live evidence scope: cross-checked " + n + " state transitions but found no proven direct causal path; held without guessing (confidence unmeasured · never 0).";
      }],

    /* Browser Evidence & Conversation Dynamic */
    [/^보류된 스냅샷 \(Withheld (\d[\d,]*)건(?: · Sample)?\)$/, function (m, n) {
      return "Withheld Snapshots (Withheld " + n + (m.indexOf("Sample") !== -1 ? " · Sample" : "") + ")";
    }],
    [/^마스킹 (\d[\d,]*)건 · 원문 비노출$/, function (_m, n) { return n + " masked · Raw hidden"; }],
    [/^프롬프트 인젝션 패턴 (\d[\d,]*)건 탐지 · 격리 차단됨$/, function (_m, n) {
      return n + " Prompt Injection Patterns Detected · Quarantined";
    }],
    [/^인젝션 차단 \((\d[\d,]*)건\)$/, function (_m, n) { return "Injection Blocked (" + n + ")"; }],
    [/^정상 보관 \(만료 (.+)\)$/, function (_m, d) { return "Retained (Expires " + d + ")"; }],
    [/^출발: (.+)$/, function (_m, u) { return "Origin: " + u; }],
    [/^최종: (.+)$/, function (_m, u) { return "Final: " + u; }],
    [/^정책 (.+) · 수집 시각 (.+)$/, function (_m, p, t) { return "Policy " + p + " · Captured " + t; }],
    [/^셀렉터 (\d[\d,]*)개 · 마스킹 (\d[\d,]*)건 · 인젝션 탐지 (\d[\d,]*)건$/, function (_m, a, b, c) {
      return a + " selectors · " + b + " masked · " + c + " injections detected";
    }],
    [/^일치 대화 (\d[\d,]*)건 · PostgreSQL 전달 기록$/, function (_m, n) { return n + " matching conversations · PostgreSQL delivery log"; }],
    [/^일치 대화 (\d[\d,]*)건 · Sample 표본 \(색인 1,084턴\)$/, function (_m, n) { return n + " matching conversations · Sample (1,084 indexed turns)"; }],
    [/^앞뒤 문맥 펼치기 \((\d[\d,]*)턴\)$/, function (_m, n) { return "Expand Context (" + n + " turns)"; }],
    [/^전달 #(\d+)$/, function (_m, n) { return "Delivery #" + n; }],
    [/^채널 전달 상태: (.+) \(시도 (\d+)회\)$/, function (_m, st, n) { return "Channel Delivery: " + subTr(st) + " (" + n + " attempts)"; }],
    [/^채널: (.+)$/, function (_m, ch) { return "Channel: " + subTr(ch); }],
    [/^전달 ID: (.+)$/, function (_m, id) { return "Delivery ID: " + id; }],

    /* Reports, Charts, PDF Dynamic */
    [/^보고서 라이브러리 \((\d[\d,]*)종 · 실측\)$/, function (_m, n) { return "Report Library (" + n + " · Live)"; }],
    [/^보고서 라이브러리 \((\d[\d,]*)종 · Sample\)$/, function (_m, n) { return "Report Library (" + n + " · Sample)"; }],
    [/^(\d[\d,]*)개 출처$/, function (_m, n) { return n + " sources"; }],
    [/^보완 권고: (.+)$/, function (_m, rest) { return "Recommendation: " + subTr(rest); }],
    [/^기대 효과: (.+)$/, function (_m, rest) { return "Expected Impact: " + subTr(rest); }],
    [/^(.+) JSON 파일을 내보냈습니다\.$/, function (_m, n) { return "Exported " + n + " JSON file."; }],
    [/^(.+) Markdown 파일을 내보냈습니다\.$/, function (_m, n) { return "Exported " + n + " Markdown file."; }],
    [/^(.+) PDF 파일\((.+)\)을 다운로드했습니다\.$/, function (_m, t, f) { return "Downloaded " + subTr(t) + " PDF (" + f + ")."; }],
    [/^PDF 생성 중 오류가 발생했습니다: (.+)$/, function (_m, e) { return "PDF generation error: " + subTr(e); }],
    [/^파일 다운로드에 실패했습니다: (.+)$/, function (_m, e) { return "File download failed: " + subTr(e); }],
    [/^(.+)의 고유 URL을 복사했습니다\.$/, function (_m, l) { return "Copied permalink for " + subTr(l) + "."; }],
    [/^자동화 통제 모드 비중 \((.+)\)$/, function (_m, src) { return "Automation Control Mode Share (" + subTr(src) + ")"; }],
    [/^자율 운영 통제 모드 구성 \((.+)\)$/, function (_m, win) { return "Autonomous Control Mode Breakdown (" + subTr(win) + ")"; }],
    [/^총 (\d[\d,]*)건 실측$/, function (_m, n) { return n + " total live records"; }],
    [/^(\d[\d,]*)건 \((.+)\)$/, function (_m, n, p) { return n + " (" + p + ")"; }],
    [/^출처: FDAI 변경 불가 운영 이력 \(기준: (.+)\)$/, function (_m, t) { return "Source: FDAI Immutable Operational Ledger (As of: " + t + ")"; }],
    [/^출처: (.+)$/, function (_m, s) { return "Source: " + subTr(s); }],
    [/^기준 시각: (.+)$/, function (_m, t) { return "As of: " + t; }],
    [/^기준 시각 (.+)$/, function (_m, t) { return "As of " + t; }],
    [/^확인 시각: (.+)$/, function (_m, t) { return "Checked at: " + t; }],
    [/^데이터 출처 구분: (.+)$/, function (_m, s) { return "Data Source: " + subTr(s); }],
    [/^발행: (.+) · 내보내기: (.+) · 읽기 전용 · 내부 운영 검토용$/, function (_m, a, b) {
      return "Issued: " + a + " · Exported: " + b + " · Read-only · Internal Operations Review";
    }],
    [/^표지 · (.+)$/, function (_m, rest) { return "Cover · " + subTr(rest); }],
    [/^기간 (.+) 기준 (.+) 실제 운영 요약입니다\.$/, function (_m, w, s) {
      return "Live operational summary for " + subTr(s) + " over " + subTr(w) + ".";
    }],
    [/^상위 (\d+)개 그룹이 전체 (\d[\d,]*)개 자산 중 (\d[\d,]*)개\((\d+(?:\.\d+)?)%\) 차지(.*)$/, function (_m, a, b, c, p, tail) {
      return "Top " + a + " groups hold " + c + " (" + p + "%) of " + b + " total assets" + subTr(tail);
    }],
    [/^ · 기타 (\d[\d,]*)개$/, function (_m, n) { return " · Others " + n; }],
    [/^기한 초과 \(\+(\d+)일\)\n(.+)$/, function (_m, d, rest) { return "Overdue (+" + d + "d)\n" + subTr(rest); }],
    [/^발생 (.+)$/, function (_m, t) { return "Occurred " + t; }],
    [/^만료 (.+)$/, function (_m, t) { return "Expires " + t; }],
    [/^현황 (.+)$/, function (_m, rest) { return "Status: " + subTr(rest); }],
    [/^권고 (.+)$/, function (_m, rest) { return "Action: " + subTr(rest); }],
    [/^기대 효과 (.+)$/, function (_m, rest) { return "Impact: " + subTr(rest); }],

    [/^가장 높은 비중은 '(.+)'\((\d[\d,]*)건\)이며, 1~2건 소수 항목도 진행 중 장애 여부를 우선 확인해야 합니다\.$/, function (_m, k, n) {
      return "Highest share is '" + subTr(k) + "' (" + n + "), while 1–2 item minorities should still be checked for active incidents first.";
    }],
    [/^'(.+)' 관련 세부 근거 항목을 강조했습니다\.$/, function (_m, k) {
      return "Highlighted detailed check items related to '" + subTr(k) + "'.";
    }],
    [/^'(.+)' 실측 수치를 확인했습니다\.$/, function (_m, k) {
      return "Inspected live figure for '" + subTr(k) + "'.";
    }],
    [/^현재 사건 상태는 '(.+)'이며, 관측 이력과 일치합니다\.$/, function (_m, st) {
      return "Current incident status is '" + subTr(st) + "', consistent with observation history.";
    }],
    [/^현재 사건 상태는 '(.+)'이며, 직접 인과 경로가 미확정되어 원인을 단정하지 않고 보류했습니다\.$/, function (_m, st) {
      return "Current incident status is '" + subTr(st) + "'; held without guessing due to an unproven direct causal path.";
    }],
    [/^(.+)에 동시 관측된 상태 전이이나 이 사건과의 직접 인과 경로가 입증되지 않아 원인에서 분리했습니다\.$/, function (_m, ts) {
      return "State transition concurrently observed at " + subTr(ts) + ", excluded because no direct causal path to this incident was proven.";
    }],
    [/^State transition concurrently observed at (\d{1,2})월 (\d{1,2})일(?: (\d{2}:\d{2}:\d{2}))?, excluded because no direct causal path to this incident was proven\.$/, function (_m, mo, d, tm) {
      return "State transition concurrently observed at " + fmtKoMonthDay(mo, d, tm) + ", excluded because no direct causal path to this incident was proven.";
    }],
    [/^(\d{1,2})월 (\d{1,2})일(?: (\d{2}:\d{2}:\d{2}))?$/, function (_m, mo, d, tm) {
      return fmtKoMonthDay(mo, d, tm);
    }],
    [/^(.+) 상태가 ([^\s]+)에서 ([^.]+?)(?:으)?로 변경되었습니다\.\s*\(([^)]+)\)$/, function (_m, target, from, to, meta) {
      return target + " state transitioned from " + from + " to " + to + ". (" + subTr(meta) + ")";
    }],
    [/^(.+) state transitioned to ([^\s]+)에서 ([^.]+)\.\s*\(([^)]+)\)$/, function (_m, target, from, to, meta) {
      return target + " state transitioned from " + from + " to " + to + ". (" + subTr(meta) + ")";
    }],
    [/^(.+) 상태가 (.+)로 변경되었습니다\. \((.+)\)$/, function (_m, target, to, meta) {
      return target + " state transitioned to " + subTr(to) + ". (" + subTr(meta) + ")";
    }],
    [/^(.+) 구성 비중입니다\.$/, function (_m, label) {
      return subTr(label) + " share.";
    }],
    [/^([^\s]+)\s*·\s*분산 실행 워터폴 플레임그래프 \(총 ([0-9.]+)초 · (\d+)단계\)$/, function (_m, id, sec, n) {
      return id + " · Distributed Execution Waterfall (" + sec + "s · " + n + " spans)";
    }],
    [/^Total (\d+) spans · Duration ([0-9.]+s) · Current stage:\s*(.+?)\s*—\s*(.+)$/, function (_m, n, dur, st, tail) {
      return "Total " + n + " spans · Duration " + dur + " · Current stage: " + subTr(st) + " — " + subTr(tail);
    }],
    [/^신뢰도 ([0-9.]+)$/, function (_m, n) { return "Confidence " + n; }],
    [/^일치 대화 ([0-9,]+)건$/, function (_m, n) { return n + " matching conversations"; }],
    [/^Sample 표본 \(색인 ([0-9,]+)턴\)$/, function (_m, n) { return "Sample (" + n + " indexed turns)"; }],
    [/^시각 (.+) 관측$/, function (_m, ts) { return "Observed at " + subTr(ts); }],
    [/^사건 추적 번호 (.+) 기준 운영 이력 조회$/, function (_m, cid) { return "Query operational ledger for correlation ID " + cid; }],
    [/^사건 추적 번호\((.+)\) 기준 배포·설정 변경 감사 기록 확인$/, function (_m, cid) { return "Check deployment & config change audit records for correlation ID (" + cid + ")"; }],
    [/^사건 추적 번호 (.+)$/, function (_m, cid) { return "Correlation ID " + cid; }],
    [/^핵심 결론: OPA 정책 규칙 평가에서 도출된 원인 가설이 감사 원장\(#(\d+)\)에 봉인되었습니다\. \(반복 (\d[\d,]*)건 · 감시 전용\)$/, function (_m, n, r) {
      return "Key Conclusion: Policy violation hypothesis from OPA rule evaluation sealed in Ledger #" + n + " (" + r + " occurrences · Shadow-only).";
    }],
    [/^단일 정책 평가 기록\(#(\d+)\) · 선행 전이 Δt 미측정$/, function (_m, n) {
      return "Single policy evaluation record (#" + n + ") · Preceding transition Δt unmeasured";
    }],
    [/^(?:규칙|Rule) (.+) 유형 매칭 · 개별 인스턴스 경로 미측정$/, function (_m, r) {
      return "Matched rule type " + r + " · Per-instance topology path unmeasured";
    }],
    [/^audit_log #(\d+) \(rca\.hypothesis\) 불변 봉인 · 반복 (\d[\d,]*)건$/, function (_m, n, r) {
      return "Sealed in audit_log #" + n + " (rca.hypothesis) · " + r + " occurrences";
    }],
    [/^반복 (\d[\d,]*)건 · 감시 전용$/, function (_m, r) { return r + " occurrences · Shadow"; }],
    [/^정책 가설 · (\d[\d,]*)회$/, function (_m, r) { return "Policy Hypothesis · " + r + "x"; }],
    [/^핵심 결론: OPA 정책 규칙 평가에서 도출된 원인 가설이 감사 원장\(#(\d+)\)에 봉인되었습니다\. \(감시 전용\)$/, function (_m, n) {
      return "Key Conclusion: Policy violation hypothesis from OPA rule evaluation sealed in Ledger #" + n + " (Shadow-only).";
    }],
    [/^(.+)에 동시 관측된 상태 전이이나 이 정책 가설과의 직접 인과 경로가 없어 분리했습니다\.$/, function (_m, ts) {
      return "State transition concurrently observed at " + subTr(ts) + ", excluded because no direct causal path to this policy hypothesis exists.";
    }],
    [/^(.+) 위반 원인 가설 도출$/, function (_m, r) { return subTr(r) + " Violation Hypothesis Derived"; }],
    [/^(?:규칙|Rule) (.+) 대상 리소스 유형 매칭$/, function (_m, r) { return "Matched resource type for rule " + r; }],
    [/^규칙 ([^\s]+)$/, function (_m, r) { return "Rule " + r; }],
    [/^(.+) \(담당 관측: (.+)\)$/, function (_m, msg, act) { return subTr(msg) + " (Observed by: " + subTr(act) + ")"; }],
    [/^(.+) \((관측 수집기 \(Heimdall\)|정책 심의 엔진 \(Forseti\)|원인 분석 엔진 \(Mimir\)|운영 이력 \(Saga\)|제어 루프 엔진 \(Odin\))\)$/, function (_m, msg, act) {
      return subTr(msg) + " (" + subTr(act) + ")";
    }],
    [/^([A-Z]+-\d+) · (.+) \((보류|근거 확인|정책 가설)\)$/, function (_m, id, t, st) {
      return id + " · " + subTr(t) + " (" + subTr(st) + ")";
    }],
    [/^RCA Postmortem\((.+)\)을 내보냈습니다\.$/, function (_m, f) { return "Exported RCA Postmortem (" + f + ")."; }],
    [/^감사 #(\d+)$/, function (_m, n) { return "Audit #" + n; }],
    [/^감사 원장 #(\d+) 시점 정책 평가에서 도출$/, function (_m, n) { return "Derived from policy evaluation at Ledger #" + n; }],
    [/^규칙 (.+) 대상 리소스 유형 매칭$/, function (_m, r) { return "Matched resource type for rule " + r; }],
    [/^audit_log #(\d+) \(rca\.hypothesis\) 불변 봉인$/, function (_m, n) { return "Sealed in audit_log #" + n + " (rca.hypothesis)"; }],
    [/^무관한 동시 관측 전이 (\d[\d,]*)건 원인에서 분리$/, function (_m, n) { return "Excluded " + n + " unrelated concurrent transitions"; }],
    [/^무관한 동시 상태 전이 (\d[\d,]*)건 분리$/, function (_m, n) { return "Excluded " + n + " unrelated concurrent transitions"; }],
    [/^연관 전이 (\d[\d,]*)건 · 가설 (\d[\d,]*)건 대조$/, function (_m, a, b) { return "Cross-checked " + a + " transitions · " + b + " hypotheses"; }],
    [/^(\d[\d,]*)개 리소스$/, function (_m, n) { return n + " resources"; }],
    [/^(.+) 위반 원인 가설$/, function (_m, r) { return subTr(r) + " Violation Hypothesis"; }],
    [/^감사 기록 #(\d+) 상세 보기$/, function (_m, n) { return "Inspect Audit Record #" + n; }],
    /* Offline / Not-measured dynamic reason notices */
    [/^현재 백엔드 또는 데이터베이스 응답을 확인할 수 없어 값을 0으로 대체하지 않고 미측정 상태로 유지합니다\.\s*\(([^)]+)\)$/, function (_m, r) {
      return "Unable to reach the backend or database; kept as not measured without substituting 0. (" + subTr(r) + ")";
    }],
    [/^현재 실시간 실행 추적 원천에 연결할 수 없어 값을 표시하지 않습니다\s*\(([^)]+)\)\.?$/, function (_m, r) {
      return "Unable to connect to the live execution trace source; values are not displayed. (" + subTr(r) + ")";
    }],
    [/^현재 실시간 원인 분석 원천에 연결할 수 없어 값을 표시하지 않습니다\s*\(([^)]+)\)\.?$/, function (_m, r) {
      return "Unable to connect to the live RCA source; values are not displayed. (" + subTr(r) + ")";
    }],
    [/^(?:(?:미측정|Not measured):\s*)?실시간 웹 수집 원천에 연결되지 않았습니다\s*\(([^)]+)\)\.?$/, function (m, r) {
      var pref = /^(?:미측정|Not measured):/.test(m) ? "Not measured: " : "";
      return pref + "Not connected to the live browser evidence source. (" + subTr(r) + ")";
    }],
    [/^현재 실시간 웹 수집 보관소에 연결할 수 없어 값을 표시하지 않습니다\s*\(([^)]+)\)\.?$/, function (_m, r) {
      return "Unable to connect to the live browser evidence vault; values are not displayed. (" + subTr(r) + ")";
    }],
    [/^현재 실시간 원천에 연결되지 않아 값을 0으로 대체하지 않습니다\.\s*\(([^)]+)\)$/, function (_m, r) {
      return "Not connected to the live source; values are never substituted with 0. (" + subTr(r) + ")";
    }],
    [/^현재 백엔드 응답을 확인할 수 없습니다\.\s*\(([^)]+)\)$/, function (_m, r) {
      return "Unable to reach the backend. (" + subTr(r) + ")";
    }],

    /* Deep-link notices & Generic numeric suffixes */
    [/^요청한 감사 기록\(#(\d+)\)을 표시하기 위해 기존 필터 조건을 자동 완화했습니다\.$/, function (_m, n) {
      return "Automatically relaxed filters to display requested audit record (#" + n + ").";
    }],
    [/^요청한 웹 수집 아티팩트\((.+)\)를 표시하기 위해 현재 필터 조건을 자동 완화했습니다\.$/, function (_m, id) {
      return "Automatically relaxed filters to display requested browser artifact (" + id + ").";
    }],
    [/^요청한 대화 이력\((.+)\)을 표시하기 위해 현재 검색·필터 조건을 자동 완화했습니다\.$/, function (_m, id) {
      return "Automatically relaxed search/filters to display requested conversation (" + id + ").";
    }],
    [/^요청한 운영 보고서\((.+)\)를 표시하기 위해 현재 검색·필터 조건을 자동 완화했습니다\.$/, function (_m, id) {
      return "Automatically relaxed search/filters to display requested report (" + id + ").";
    }],
    [/^요청한 (.+)\((.+)\)을 현재 (.+)에서 찾을 수 없습니다\.$/, function (_m, kind, id, where) {
      return "Requested " + subTr(kind) + " (" + id + ") was not found in " + subTr(where) + ".";
    }],
    [/^요청한 (.+)\((.+)\)를 현재 (.+)에서 찾을 수 없습니다\.$/, function (_m, kind, id, where) {
      return "Requested " + subTr(kind) + " (" + id + ") was not found in " + subTr(where) + ".";
    }],
    [/^요청한 (.+)\((.+)\)을 Sample 표본 목록에서 찾을 수 없습니다\.$/, function (_m, kind, id) {
      return "Requested " + subTr(kind) + " (" + id + ") was not found in Sample data.";
    }],
    [/^미측정 · (.+)$/, function (_m, r) { return "Not Measured · " + subTr(r); }],
    [/^(\d[\d,]*)건 실행$/, function (_m, n) { return n + " executed"; }],
    [/^(\d[\d,]*)건 롤백$/, function (_m, n) { return n + " rollbacks"; }],
    [/^(\d[\d,]*)건$/, function (_m, n) { return n; }],
    [/^(\d[\d,]*)개$/, function (_m, n) { return n; }],
    [/^(\d[\d,]*)종$/, function (_m, n) { return n + " reports"; }],
    [/^(\+?)(\d+)시간 (\d+)분$/, function (_m, sgn, h, m) { return sgn + h + "h " + m + "m"; }],
    [/^(\+?)(\d+)시간$/, function (_m, sgn, h) { return sgn + h + "h"; }],
    [/^(\+?)(\d+)분 (\d+)초$/, function (_m, sgn, m, s) { return sgn + m + "m " + s + "s"; }],
    [/^(\+?)(\d+)분$/, function (_m, sgn, m) { return sgn + m + "m"; }],
    [/^(\+?)(\d+(?:\.\d+)?)초$/, function (_m, sgn, s) { return sgn + s + "s"; }],
    [/^< 1초$/, function () { return "< 1s"; }],

    /* Numbered steps, status-prefixed lifecycle items, and leading middot items */
    [/^([✓○●!•]\s*)(\d+)\.\s*(.+)$/, function (_m, sym, n, rest) { return sym + n + ". " + subTr(rest); }],
    [/^(\d+)\.\s*(.+)$/, function (_m, n, rest) { return n + ". " + subTr(rest); }],
    [/^·\s*(.+)$/, function (_m, rest) { return "· " + subTr(rest); }],

    /* Chat context prompt templates */
    [/^감사 기록 #(\d+) \((.+)\)의 발생 배경과 후속 확인 사항을 요약해 줘\.$/, function (_m, seq, meta) {
      return "Summarize the background and follow-up checks for audit record #" + seq + " (" + subTr(meta) + ").";
    }],
    [/^실행 추적 '(.+)'의 '(.+)' 단계\((.+)\)가 왜 이렇게 처리됐는지 판단 근거를 설명해 줘\.$/, function (_m, tr, sp, meta) {
      return "Explain the decision basis for span '" + subTr(sp) + "' (" + subTr(meta) + ") in execution trace '" + tr + "'.";
    }],
    [/^원인 분석 '(.+)'에서 '(.+)'\((.+)\)의 핵심 근거와 권장 대응 순서를 정리해 줘\.$/, function (_m, c, n, meta) {
      return "Summarize key evidence and recommended response steps for '" + subTr(n) + "' (" + subTr(meta) + ") in RCA case '" + c + "'.";
    }],
    [/^웹 수집 기록 '(.+)'\((.+)\)의 보안 검증 결과와 주의할 점을 알려 줘\.$/, function (_m, id, meta) {
      return "Explain the security verification results and caveats for browser evidence '" + id + "' (" + subTr(meta) + ").";
    }],
    [/^대화 기록 '(.+)'\((.+)\)과 연결된 운영 근거를 요약해 줘\.$/, function (_m, id, meta) {
      return "Summarize the operational evidence linked to conversation '" + id + "' (" + subTr(meta) + ").";
    }],
    [/^운영 보고서 '(.+)'\((.+)\)의 핵심 리스크와 우선 조치 3가지를 요약해 줘\.$/, function (_m, t, meta) {
      return "Summarize the key risks and top 3 priority actions in operational report '" + subTr(t) + "' (" + subTr(meta) + ").";
    }],
    /* ===== Report PDF Dynamic Parameterized Rules (Executive + Detailed · Live & Sample) ===== */
    [/^(.+) 벡터 PDF 파일\((.+)\)을 다운로드했습니다\.$/, function (_m, lbl, f) {
      return "Downloaded " + subTr(lbl) + " Vector PDF (" + f + ").";
    }],
    [/^(.+) PDF 파일\((.+)\)을 다운로드했습니다\.$/, function (_m, lbl, f) {
      return "Downloaded " + subTr(lbl) + " PDF (" + f + ").";
    }],
    [/^표지\s*·\s*(.+)$/, function (_m, t) { return "Cover · " + subTr(t); }],
    [/^실제 운영 데이터 \(읽기 전용 · (.+)\)$/, function (_m, sc) { return "Live operational data (Read-only · " + subTr(sc) + ")"; }],
    [/^활성 (\d[\d,]*) \/ 전체 (\d[\d,]*)개 \(필수 잠금 (\d[\d,]*)개\) · 평가 (\d[\d,]*)건 · 준수 (\d[\d,]*)건 · 보류 (\d[\d,]*)건$/, function (_m, a, b, c, d, e, f) {
      return "Active " + a + " / " + b + " rules (" + c + " mandatory locked) · " + d + " eval · " + e + " compliant · " + f + " abstained";
    }],
    [/^수집 완료 · 활성 (\d[\d,]*) \/ (\d[\d,]*)개$/, function (_m, a, b) {
      return "Collected · Active " + a + " / " + b + " rules";
    }],
    [/^실제 운영 기준\s*·\s*LIVE\s*·\s*(.+)$/, function (_m, id) { return "Live Operations · LIVE · " + id; }],
    [/^시연용 예시\s*·\s*SAMPLE\s*·\s*(.+)$/, function (_m, id) { return "Sample Preview · SAMPLE · " + id; }],
    [/^(.+?)\s*·\s*기준\s+(.+)$/, function (_m, w, ts) { return subTr(w) + " · As of " + subTr(ts); }],
    [/^(.+?)\s*·\s*예시$/, function (_m, w) { return subTr(w) + " · Sample"; }],
    [/^(\d[\d,]*)개 구독\s*·\s*(?:예시|Sample)$/, function (_m, n) { return n + " subscriptions · Sample"; }],
    [/^(\d[\d,]*)개 구독$/, function (_m, n) { return n + " subscriptions"; }],
    [/^기준 시각\s+(.+)$/, function (_m, ts) { return "As of " + subTr(ts); }],
    [/^진행 중 장애 (\d[\d,]*)건\(전체 (\d[\d,]*)건\), 담당자 승인 대기 (\d[\d,]*)건, 코드 보안 중요·높음 (\d[\d,]*)건\(전체 (\d[\d,]*)건\)이 식별되어 담당자 검토 및 승인이 필요합니다\.$/, function (_m, a, b, c, d, e) {
      return "Detected " + a + " active incident(s) (of " + b + " total), " + c + " pending human approvals, and " + d + " critical/high code security findings (of " + e + " total) requiring operator review and approval.";
    }],
    [/^(\d[\d,]*)개 연결 자산\(연결 관계 (\d[\d,]*)건\)을 모니터링 중이며, 최근 ([0-9]+[dhwmy]|[^\s]+) 운영 이력 (\d[\d,]*)건 중 감시 전용 비중은 ([0-9.]+%)입니다\.\s*\((.+)\)$/, function (_m, a, b, win, d, pct, tail) {
      return "Monitoring " + a + " connected assets (" + b + " ontology links); across " + d + " operational records in the last " + subTr(win) + ", shadow-only mode accounts for " + pct + ". (" + subTr(tail) + ")";
    }],
    [/^최근 (\d[\d,]*)건 부분 검사\s*·\s*결손 (\d[\d,]*)건$/, function (_m, a, b) {
      return "Partial check of last " + a + " · " + b + " gaps";
    }],
    [/^전체 (\d[\d,]*)건 검사\s*·\s*결손 (\d[\d,]*)건$/, function (_m, a, b) {
      return "Full check of " + a + " · " + b + " gaps";
    }],
    [/^외부 과금·청구서 데이터는 연동 전이며, 모니터링 점검 완료는 (\d[\d,]*) \/ (\d[\d,]*)건, 웹 수집 자료는 (\d[\d,]*)건입니다\.$/, function (_m, a, b, c) {
      return "External billing data is not yet connected; monitoring coverage is " + a + " / " + b + " completed, and browser evidence artifacts total " + c + ".";
    }],
    [/^(감시 전용|모니터링 전용|승인 후 실행|승인 후 조치|자동 조치|자동 실행)\s+([0-9.]+%)\s*\(([^)]+)\)$/, function (_m, mode, pct, cnt) {
      return subTr(mode) + " " + pct + " (" + subTr(cnt) + ")";
    }],
    [/^담당자 승인 대기열에 (\d[\d,]*)건 대기 중\s*·\s*(\d[\d,]*)\s*(?:target|대상.*)$/, function (_m, a, b) {
      return a + " pending in approval queue · " + b + " target" + (b === "1" ? "" : "s");
    }],
    [/^기한 초과 \(\+(\d[\d,]*)일\)$/, function (_m, n) { return "Overdue (+" + n + "d)"; }],
    [/^상위 (\d[\d,]*)개 그룹이 전체 (\d[\d,]*)개 자산 중 (\d[\d,]*)개\(([0-9.]+%)\) 차지(?:\s*·\s*기타 (\d[\d,]*)개)?$/, function (_m, g, t, s, p, o) {
      return "Top " + g + " groups hold " + s + " (" + p + ") of " + t + " total assets" + (o ? (" · Others " + o) : "");
    }],
    [/^(.+?)\s*·\s*기타 (\d[\d,]*)개$/, function (_m, head, n) { return subTr(head) + " · Others " + n; }],
    [/^(?:출처|Source):\s*FDAI 온톨로지 인벤토리 \((.+)\)$/, function (_m, ts) { return "Source: FDAI Ontology Inventory (" + subTr(ts) + ")"; }],
    [/^(?:출처|Source):\s*FDAI 보안·승인·장애 투영 \((.+)\)$/, function (_m, ts) { return "Source: FDAI Security, Approval & Incident Projections (" + subTr(ts) + ")"; }],
    [/^(?:출처|Source):\s*FDAI 변경 불가 운영 이력 \(기준:\s*(.+)\)$/, function (_m, ts) { return "Source: FDAI Immutable Operational Ledger (As of " + subTr(ts) + ")"; }],
    [/^가장 높은 비중은 '([^']+)' \((\d[\d,]*)건\)이며, 1~2건 소수 항목도 진행 중 장애 여부를 우선 확인해야 합니다\.$/, function (_m, lbl, n) {
      return "Largest category is '" + subTr(lbl) + "' (" + n + "); even 1–2 low-count items should be checked first for active incidents.";
    }],
    [/^(취약한 의존성 패키지|보안 설정 오류|민감 정보 노출)\s*\(([^·]+)\s*·\s*기한\s*(\d+)일\)$/, function (_m, cls, prio, d) {
      return subTr(cls) + " (" + prio.trim() + " · due in " + d + "d)";
    }],
    [/^선택 범위 (\d[\d,]*)개 \/ 전체 (\d[\d,]*)개$/, function (_m, a, b) { return "Scoped " + a + " / Total " + b; }],
    [/^활성 스냅샷 상태:\s*([^\s·]+)\s*·\s*자산 (\d[\d,]*)개\s*·\s*온톨로지 관계 (\d[\d,]*)건\s*·\s*수집 완료\s*(.+)$/, function (_m, st, a, b, ts) {
      return "Active snapshot: " + st + " · " + a + " assets · " + b + " ontology links · Completed " + subTr(ts);
    }],
    [/^(\d[\d,]*)개 유형$/, function (_m, n) { return n + " types"; }],
    [/^(\d[\d,]*)개 그룹$/, function (_m, n) { return n + " groups"; }],
    [/^(\d[\d,]*)개 주체 활성$/, function (_m, n) { return n + " active actors"; }],
    [/^(\d[\d,]*)개 원칙$/, function (_m, n) { return n + " principles"; }],
    [/^최근 (\d+)일 실측 기준$/, function (_m, n) { return "Last " + n + "d live measured"; }],
    [/^(\d[\d,]*) \/ (\d[\d,]*)건 완료$/, function (_m, a, b) { return a + " / " + b + " completed"; }],
    [/^(\d[\d,]*)개 \(([0-9.]+%)\)$/, function (_m, a, p) { return a + " (" + p + ")"; }],
    [/^(\d[\d,]*)건 \(([0-9.]+%)\)$/, function (_m, a, p) { return a + " (" + p + ")"; }],
    [/^(\d[\d,]*)건\s*·\s*누락 (\d[\d,]*)건$/, function (_m, a, b) { return a + " records · " + b + " gaps"; }],
    [/^(\d[\d,]*)\s*·\s*누락 (\d[\d,]*)건$/, function (_m, a, b) { return a + " · " + b + " gaps"; }],
    [/^연결 자산 (\d[\d,]*)개\(전체 (\d[\d,]*)개\) · 온톨로지 관계 (\d[\d,]*)건 · 상태 전이 커버리지 (\d[\d,]*) \/ (\d[\d,]*)건 \(([0-9.]+%)\)$/, function (_m, a, b, c, d, e, p) {
      return "Connected assets " + a + " (of " + b + " total) · " + c + " ontology links · State transition coverage " + d + " / " + e + " (" + p + ")";
    }],
    [/^최근 ([0-9]+[dhwmy]|[^\s]+) 운영 이력 (\d[\d,]*)건 중 감시 전용 ([0-9.]+%) · 활성 에이전트 (\d[\d,]*)개 계층 기록$/, function (_m, win, a, p, b) {
      return "Shadow-only " + p + " across " + a + " ledger records in last " + subTr(win) + " · " + b + " active agent tiers recorded";
    }],
    [/^누적 변경 불가 원장 (\d[\d,]*)건 · (.+) · 데이터 보관 정책 (\d[\d,]*)건 적용$/, function (_m, a, mid, b) {
      return "Cumulative immutable ledger " + a + " · " + subTr(mid) + " · " + b + " retention policies active";
    }],
    [/^미수집 원천\(외부 과금 등\)은 0으로 대체하지 않고 분리 표기 · 보고서 API 실행 권한 없음\(read_only=true\) · 활성 탐지 (\d[\d,]*)건$/, function (_m, a) {
      return "Uncollected sources (external billing, etc.) separated without 0 substitution · read_only=true · " + a + " active findings";
    }],
    [/^발행:\s*(.+?)\s*·\s*내보내기:\s*(.+?)\s*·\s*읽기 전용\s*·\s*내부 운영 검토용$/, function (_m, t, e) {
      return "Published: " + subTr(t) + "   ·   Exported: " + subTr(e) + "   ·   Read-only · Internal Operations Review";
    }],
    [/^(.+?)\s*\((상세|요약)\)\s*·\s*(?:읽기 전용|Read-only)\s*·\s*내부 운영 검토용$/, function (_m, t, v) {
      return subTr(t) + " (" + (v === "상세" ? "Detailed" : "Summary") + ")   ·   Read-only · Internal Operations Review";
    }],
    [/^(.+?)\s*·\s*Read-only\s*·\s*내부 운영 검토용$/, function (_m, t) {
      return subTr(t) + "   ·   Read-only · Internal Operations Review";
    }],
    [/^현황\s+(.+)$/, function (_m, r) { return "Status: " + subTr(r); }],
    [/^권고\s+(.+)$/, function (_m, r) { return "Action: " + subTr(r); }],
    [/^기대 효과\s+(.+)$/, function (_m, r) { return "Expected Outcome: " + subTr(r); }],
    [/^Status:\s*(.+)$/, function (_m, r) { return "Status: " + subTr(r); }],
    [/^Action:\s*(.+)$/, function (_m, r) { return "Action: " + subTr(r); }]
  ];

  if (window.fdaiV4I18n && typeof window.fdaiV4I18n.registerCatalog === "function") {
    window.fdaiV4I18n.registerCatalog(CATALOG);
  } else {
    (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(CATALOG);
  }

  if (window.fdaiV4I18n && typeof window.fdaiV4I18n.registerRules === "function") {
    window.fdaiV4I18n.registerRules(RULES);
  } else {
    (window.__FDAI_I18N_DOMAIN_RULES__ = window.__FDAI_I18N_DOMAIN_RULES__ || []).push(RULES);
  }
})();
