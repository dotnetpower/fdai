/* FDAI Console v4 — Agents Domain i18n Catalog & Rules (ko <-> en)
 * Covers all 6 panels (agents, pantheon, handover, agent-activity, skills, capabilities),
 * static HTML/SVG/attributes, dynamic JS strings/interpolations, and Rust API labels.
 * DOM-safe text/attribute mutations only; relies on window.fdaiV4I18n.registerCatalog / registerRules.
 */
(function () {
  "use strict";

  const KO_RE = /[\uAC00-\uD7A3]/;
  function tr(s) {
    const raw = String(s == null ? "" : s);
    if (!raw || !KO_RE.test(raw)) return raw;
    if (window.fdaiV4I18n && typeof window.fdaiV4I18n.translate === "function") {
      return window.fdaiV4I18n.translate(raw);
    }
    return raw;
  }

  const AGENTS_CATALOG = {
    // Page title, domain header, hub & principle bar
    "FDAI 운영 콘솔 · 에이전트": "FDAI Operations Console · Agents",
    "15개 에이전트 현황 · 역할 및 담당자 인수인계 · 작업 이력 · 도구 및 지원 기능":
      "15-agent live status · Roles & stewardship handover · Activity traces · Tools & capabilities",
    "운영 원칙: 미수집 지표는 0으로 대체하지 않음 · 정책 위반 허용치 0 · 승인자(Var)와 실행자(Thor) 권한 분리":
      "Operating principles: Never substitute 0 for unmeasured metrics · Zero policy violation tolerance · Approver (Var) ≠ Executor (Thor)",
    "에이전트 운영 · 6개 메뉴": "Agent Operations · 6 Panels",

    // Panel 1: Agents (constellation, roster, table, cards, live pulse)
    "15개 에이전트 목록 표": "15-agent roster table",
    "15개 판테온 실시간 상태 확인 중 · 노드를 클릭해 역할과 최근 작업을 확인하세요.":
      "Checking 15-agent Pantheon live status · Click a node to inspect role and recent work.",
    "15개 판테온 실시간 활동 요약": "15-agent Pantheon live activity summary",
    "실선: 보고 연결 · 흐르는 선: 실측 활성 경로 · 점선 테두리: 미관측 또는 상태 미확인 (0 대체 금지)":
      "Solid: reporting line · Flowing: live active path · Dashed border: unobserved or unconfirmed (never substitute 0)",
    "노드 클릭 시 상세 드로어 열기": "Click a node to open the detail drawer",
    "실시간 동기화 확인 중": "Checking live sync",
    "실시간 판테온 동기화": "Live Pantheon sync",
    "클릭 시 실시간 스트림 연결/일시정지 · 호버 시 최근 3건 브리핑":
      "Click to connect/pause live stream · Hover for last 3 briefings",
    "클릭 시 연결 전환": "Click to toggle stream",
    "최근 실측 사건": "Recent Live Event",
    "활동량": "Activity",
    "작업": "Actions",
    "실시간 연결 중 · 클릭 해제": "Live stream active · Click to pause",
    "실시간 스트림 연결됨": "Live stream connected",
    "일시정지됨 · 클릭하여 재개": "Paused · Click to resume",
    "재연결 중단 · 클릭하여 복구": "Reconnect stopped · Click to recover",
    "스트림 중단 · 클릭하여 재연결": "Stream disconnected · Click to reconnect",
    "연결 대기 · 클릭 재연결": "Waiting to connect · Click to reconnect",
    "SSE 재연결 중단 · 클릭하여 복구": "SSE reconnect stopped · Click to recover",
    "실시간 판테온 동기화 대기 · 미측정 (DB/상위 미연결: 0 대체 금지)":
      "Live Pantheon sync pending · Not measured (DB/upstream disconnected: never substitute 0)",
    "실시간 판테온 활동 수신 대기 중입니다.": "Waiting for live Pantheon activity.",
    "에이전트 실시간 스트림을 일시정지했습니다.": "Paused the agent live stream.",
    "에이전트 실시간 스트림에 다시 연결합니다.": "Reconnecting to the agent live stream.",
    "운영 DB 연결이 일시적으로 응답하지 않습니다. 15개 에이전트 정적 역할 정의는 계속 탐색할 수 있습니다.":
      "Operations DB is temporarily unreachable. You can still browse the 15 static agent role definitions.",
    "실측 데이터 확인 중 (수집된 데이터 없음)": "Checking live data (no collected data)",
    "실측 데이터 확인 중...": "Checking live data...",
    "실측 동기화됨": "Live synced",
    "실측": "Live",
    "실측 확인 중...": "Checking live data...",
    "실측 대기 (0건)": "Awaiting live data (0 events)",
    "실측 대기 · 담당자 현황 수집 전": "Awaiting live data · Stewardship not yet collected",
    "상위 미연결 · 0 대체 금지": "Upstream disconnected · Never substitute 0",
    "DB/상위 미연결 · 0 대체 금지": "DB/upstream disconnected · Never substitute 0",
    "DB/상위 미연결": "DB/upstream disconnected",
    "PostgreSQL 미연결": "PostgreSQL disconnected",
    "상태 미확인": "Unconfirmed",
    "활동량 미측정": "Activity not measured",
    "표본 기준": "Sample baseline",
    "표본": "Sample",
    "표본 측정 · 활동 0건": "Sample measured · 0 events",
    "측정됨 · 기록 0건": "Measured · 0 records",
    "활동 0건 · 대기": "0 events · Idle",
    "활동 없음 · 대기": "No activity · Idle",
    "최근 7일 활동 0건 · 대기": "0 events in last 7d · Idle",
    "최근 관측된 활동이 없어 대기 중입니다.": "Idle with no recently observed activity.",
    "최근 기록된 활동이 없어 대기 중입니다.": "Idle with no recently recorded activity.",
    "최근 실측 사건을 불러오는 중...": "Loading recent live events...",
    "운영 이력 활동량이 아직 수집되지 않아 0%로 대체하지 않습니다.":
      "Audit activity volume is not yet collected; never substituted with 0%.",
    "현재 대기 또는 미확인 상태입니다: 작업 이력에서 과거 기록을 보거나 담당자·인수인계에서 백업 체계를 점검하세요.":
      "Currently idle or unconfirmed: check past records in Activity or verify backup coverage in Handover.",
    "현재 대기 또는 미확인 상태입니다: 작업 이력에서 과거 기록을 보거나 담당자·인수인계에서 백업 체계를 점검하세요. ":
      "Currently idle or unconfirmed: check past records in Activity or verify backup coverage in Handover. ",
    "조건에 일치하는 에이전트가 없습니다.": "No agents match the current filter.",
    "검색어 또는 필터를 초기화해 15개 에이전트 전체를 확인하세요.":
      "Reset search or filters to view all 15 agents.",
    "검색 초기화": "Reset search",
    "활동 이력 →": "Activity →",
    "활동 이력": "Activity",
    "작업 중": "Working",
    "감시 중": "Watching",
    "원천 수집": "Source Ingestion",
    "이상 감지": "Anomaly Detection",
    "정책 판정": "Policy Judgment",
    "승인 중재": "Approval Mediation",
    "격리 실행": "Isolated Execution",
    "복구 검증": "Recovery Verification",
    "대화 서술": "Dialogue Narration",
    "운영 이력": "Audit Ledger",
    "규칙 관리": "Rule Management",
    "기억 저장": "Memory Store",
    "회고 학습": "Retrospective Learning",
    "비용 자문": "Cost Advisory",
    "용량 예측": "Capacity Forecast",
    "카오스 검증": "Chaos Validation",
    "총괄 조정": "Orchestration",
    "활동 비중 및 실행 모드": "Activity share & execution mode",
    "협력 핸드오프 및 담당자": "Collaboration handoffs & stewards",
    "담당 영역": "Owned scope",
    "보고 상위": "Reports to",
    "최상위 루트 (없음)": "Top-level root (none)",
    "역할 구조": "Role hierarchy",
    "역할 정의": "Role definition",
    "소유 리소스 유형": "Owned resource types",
    "구독 토픽": "Subscribed topics",
    "발행 토픽": "Published topics",
    "연결 인시던트": "Linked incident",
    "에이전트 식별자": "Agent ID",
    "최신 원본 액션 키": "Latest raw action key",
    "원장 집계 내역": "Ledger count breakdown",
    "바로 이동 · 공유": "Navigate · Share",
    "권장 다음 행동 · 공유": "Recommended actions · Share",
    "연계 메뉴 · 공유": "Related menus · Share",
    "연계 추적 · 공유": "Related traces · Share",
    "근거 질문하기": "Ask for evidence",
    "질문": "Ask",
    "고유 링크": "Deep link",
    "ID 복사": "Copy ID",
    "갱신됨 ✓": "Refreshed ✓",
    "저장됨 ✓": "Saved ✓",
    "내보냄 ✓": "Exported ✓",
    "내보내기": "Export",
    "재조회 중...": "Refreshing...",
    "· 방금 감지": "· Just detected",
    "없음": "None",
    "어제": "Yesterday",
    "시각 미측정": "Time not measured",
    "단일 시점": "Single point in time",
    "미기록": "Not recorded",
    "상대 경과": "Relative age",
    "발생 시각": "Timestamp",
    "수행 작업": "Action",
    "대상": "Target",
    "대상 · 사건 요약": "Target · Event Summary",
    "작업 묶음": "Trajectory",
    "작업 묶음 필터": "Trajectory filter",
    "작업 묶음: 미측정": "Trajectories: Not measured",
    "작업 이력": "Activity",
    "사유": "Reason",
    "발동 규칙": "Triggered rule",
    "받은 입력": "Received input",
    "만든 출력": "Produced output",
    "감사 해시": "Audit hash",
    "감사 해시 복사": "Copy audit hash",
    "검증 해시": "Verification hash",
    "검증 해시 복사": "Copy verification hash",
    "원장 시퀀스": "Ledger sequence",
    "상관 작업 ID": "Correlation ID",
    "이벤트 토픽 / 액션 키": "Event topic / action key",
    "이벤트 페이로드": "Event payload",
    "원본 규칙 ID": "Raw rule ID",
    "원본 대상 참조": "Raw target reference",
    "원본 분류": "Raw category",
    "원본 조치 키": "Raw action key",
    "기본 모드": "Default mode",
    "기본 모드 키": "Default mode key",
    "도구 원본 ID": "Raw tool ID",
    "도구 검증 해시": "Tool digest (SHA-256)",
    "필수 도구 키": "Required tool keys",
    "누락 도구": "Missing tools",
    "누락/조건 키": "Missing/condition keys",
    "게시자 · 버전": "Publisher · Version",
    "권한 승격": "Promotion",
    "허용 에이전트": "Allowed agents",
    "참여 에이전트": "Participating agents",
    "기능 ID": "Capability ID",
    "기능 원본 ID": "Raw capability ID",
    "승격 계약 상태": "Promotion contract status",
    "입력 형식 명세": "Input schema",
    "스킬 스키마": "Skill schema",
    "지원 기능 스키마": "Capability schema",
    "실제 심각도": "Severity",
    "탐지 · 기록 건수": "Detected / recorded count",
    "일괄 스캔 소요 시간": "Batch scan duration",
    "운영 이력(Audit)에서 열기": "Open in Audit Ledger",
    "분산 추적(Trace)에서 열기": "Open in Distributed Traces",
    "승인 요청 대기열에서 보기": "View in Approval Queue",
    "자동화 승격 심사 보기": "View Promotion Reviews",
    "워크플로 편집기에서 보기": "View in Workflow Editor",
    "담당자 · 인수인계에서 관리": "Manage in Handover",
    "작업 단계 고유 링크": "Step deep link",
    "작업 흐름 고유 링크": "Trajectory deep link",
    "도구(스킬) 고유 링크": "Skill deep link",
    "지원 기능 고유 링크": "Capability deep link",
    "12건만 요약 보기": "Show top 12 summary",
    "활동량 높은 순 정렬": "Sorted by highest activity",
    "표시할 항목이 없습니다.": "No items to display.",
    "표시할 상세 사건 기록이 없습니다.": "No detailed event records to display.",
    "현재 에이전트 현황을 요약해 줘.": "Summarize the current agent status.",
    "채팅에 질문 초안을 엽니다. 내용을 확인한 뒤 직접 전송하세요.":
      "Opens a draft question in chat. Review it before sending.",
    "표시된 코드만 클립보드에 복사합니다. 코드를 실행하거나 설정을 적용하지 않습니다.":
      "Copies the displayed code to clipboard only. Does not execute code or apply changes.",
    "표시된 텍스트나 고유 링크만 클립보드에 복사합니다. 설정을 적용하지 않습니다.":
      "Copies the displayed text or deep link to clipboard only. Does not apply changes.",
    "현재 표시 조건에 해당하는 데이터를 파일로 내려받습니다. 운영 리소스는 변경하지 않습니다.":
      "Downloads data matching the current filter as a file. Does not modify operational resources.",
    "화면 표시 조건만 변경합니다. 운영 리소스에는 영향을 주지 않습니다.":
      "Changes view filters only. Does not affect operational resources.",
    "화면의 표시 상태만 변경합니다. 운영 리소스를 실행하거나 승인하지 않으며 실행 권한도 변경하지 않습니다.":
      "Changes display state only. Does not execute, approve, or alter execution authority.",
    "응답 시간이 초과되었습니다. 잠시 후 다시 시도해 주세요.":
      "Request timed out. Please try again shortly.",

    // Panel 2: Pantheon & Agent static metadata
    "15개 전문 에이전트 협업": "15 specialized agents collaborating",
    "3개 운영 분기": "3 operational branches",
    "관측 · 판정 · 전문": "Observe · Judge · Domain",
    "승인 · 실행 · 복구 · 대화": "Approve · Execute · Verify · Narrate",
    "Odin 직속 스태프 (규칙 · 기억 · 감사 · 학습)": "Odin Direct Staff (Rules · Memory · Audit · Learning)",
    "Odin (직속 스태프)": "Odin (Direct Staff)",
    "Odin 직속 스태프": "Odin Direct Staff",
    "핵심 운영 파이프라인": "Core Operations Pipeline",
    "도메인 전문": "Domain Specialists",
    "고정된 역할 정의를 지키며 중앙 이벤트 통로로만 협력합니다.":
      "Follows fixed role definitions and collaborates exclusively via the central event bus.",
    "2단계 운영 이력 (Auditor)": "Two-Phase Auditor",
    "3개 분기 14개 에이전트 목표 조율 및 이벤트 버스 중재 감시":
      "Coordinates goals across 14 agents in 3 branches and mediates event-bus arbitration",
    "조정 전담 · 직접 실행 권한 없음 (조회 전용)": "Arbitration only · No direct execution authority (read-only)",
    "실행(Thor)·승인(Var)과 분리된 최상위 중재자": "Top-level arbiter separated from execution (Thor) and approval (Var)",
    "수집 전담 · 리소스 변경 불가": "Collection only · Cannot mutate resources",
    "클라우드 I/O는 어댑터에 격리, 판정·실행 불가": "Cloud I/O isolated in adapters; cannot judge or execute",
    "관측 · 감지 전담 · 실행 권한 없음": "Observation & detection only · No execution authority",
    "신호 상관 탐지만 수행하며 판정(Forseti)으로 이벤트 인계":
      "Correlates signals only and hands off events to Forseti for judgment",
    "판정 전담 (auto / hil / deny) · 직접 실행 불가": "Judgment only (auto / hil / deny) · Cannot execute directly",
    "판정만 발행하며 승인(Var)·실행(Thor)과 권한 분리":
      "Issues verdicts only; separated from approval (Var) and execution (Thor)",
    "승인 중재 전담 · 침묵 시 자동 거부": "Approval mediation only · Silence equals denial",
    "승인자(Var) ≠ 실행자(Thor) 엄격 분리 (헌법 제7조)":
      "Strict separation of Approver (Var) ≠ Executor (Thor) (Constitution Art. 7)",
    "유일 실행 전담 · 자체 판정 및 자가 승인 금지":
      "Sole isolated executor · No self-judgment or self-approval",
    "Var의 유효 승인 및 사전 검증 통과 없이 실행 불가":
      "Cannot execute without valid Var approval and preflight verification",
    "독립 효과 검증 · 롤백 전담 (핵심 안전 의존성)":
      "Independent effect verification & rollback (hard safety dependency)",
    "API 성공 응답을 완료로 보지 않고 독립 관측으로 검증":
      "Never treats API success as completion; verifies via independent observation",
    "대화 번역·서술 전담 · 실행기 직접 호출 금지":
      "Dialogue translation & narration only · Never invokes executor directly",
    "언어 응답은 절대 실행 권한을 부여하지 않음": "Natural language responses never grant execution authority",
    "추가 전용 감사 기록 전담 (핵심 안전 의존성)":
      "Append-only audit recording (hard safety dependency)",
    "기록 수정·삭제 불가, 모든 종료 상태의 불변 감사 보장":
      "Immutable records; guarantees tamper-evident audit for every terminal state",
    "규칙 카탈로그 관리 전담 · 정책 우회 불가": "Rule catalog management only · Cannot bypass policy",
    "규칙 근거만 제공하며 직접 상태 변경 수행 불가":
      "Supplies rule evidence only; cannot mutate state directly",
    "기억 · 스냅샷 저장 전담 · 실행 권한 없음": "Memory & snapshot storage only · No execution authority",
    "Forseti와 Bragi에 시점 근거 스냅샷만 제공":
      "Provides point-in-time evidence snapshots to Forseti and Bragi only",
    "오프패스 학습 · 제안 전담 · 직접 규칙 활성화 불가":
      "Off-path learning & proposals only · Cannot activate rules directly",
    "규칙 후보만 Mimir에 제안, 운영 적용은 심사 게이트 필수":
      "Proposes rule candidates to Mimir only; promotion gate required for production",
    "비용 자문 전담 · 직접 리소스 삭제/축소 불가":
      "Cost advisory only · Cannot delete or downsize resources directly",
    "Forseti에 비용 이상 자문만 발행, 실행 권한 없음":
      "Issues cost-anomaly advisories to Forseti only; no execution authority",
    "용량 예측 자문 전담 · 직접 스케일링 실행 불가":
      "Capacity forecasting only · Cannot execute scaling directly",
    "예측 근거를 Forseti에 전달, 실행 권한 없음":
      "Delivers forecast evidence to Forseti; no execution authority",
    "격리 카오스 검증 전담 · 전용 테스트 범위 외 실행 금지":
      "Isolated chaos validation only · Prohibited outside dedicated test scope",
    "운영 구독 직접 주입 차단 · 상태 미확인 시 0으로 표시하지 않음":
      "Blocks production fault injection · Never displays 0 when unconfirmed",
    // Split segments of 15 Pantheon agent authority & separation tooltips
    "조정 전담": "Arbitration only",
    "직접 실행 권한 없음 (조회 전용)": "No direct execution authority (read-only)",
    "수집 전담": "Collection only",
    "리소스 변경 불가": "Cannot mutate resources",
    "감지 전담": "Detection only",
    "판정 전담 (auto / hil / deny)": "Judgment only (auto / hil / deny)",
    "직접 실행 불가": "Cannot execute directly",
    "승인 중재 전담": "Approval mediation only",
    "침묵 시 자동 거부": "Silence equals denial",
    "유일 실행 전담": "Sole isolated executor",
    "자체 판정 및 자가 승인 금지": "No self-judgment or self-approval",
    "롤백 전담 (핵심 안전 의존성)": "Rollback specialist (hard safety dependency)",
    "대화 번역·서술 전담": "Dialogue translation & narration only",
    "실행기 직접 호출 금지": "Never invokes executor directly",
    "규칙 카탈로그 관리 전담": "Rule catalog management only",
    "정책 우회 불가": "Cannot bypass policy",
    "스냅샷 저장 전담": "Snapshot storage only",
    "오프패스 학습": "Off-path learning",
    "제안 전담": "Proposals only",
    "직접 규칙 활성화 불가": "Cannot activate rules directly",
    "비용 자문 전담": "Cost advisory only",
    "직접 리소스 삭제/축소 불가": "Cannot delete or downsize resources directly",
    "용량 예측 자문 전담": "Capacity forecasting only",
    "직접 스케일링 실행 불가": "Cannot execute scaling directly",
    "격리 카오스 검증 전담": "Isolated chaos validation only",
    "전용 테스트 범위 외 실행 금지": "Prohibited outside dedicated test scope",
    "운영 구독 직접 주입 차단": "Blocks production fault injection",
    "상태 미확인 시 0으로 표시하지 않음": "Never displays 0 when unconfirmed",
    "미사용 (결정론 조정)": "Unused (deterministic arbitration)",
    "미사용 (결정론 수집)": "Unused (deterministic collection)",
    "미사용 (결정론 감지)": "Unused (deterministic detection)",
    "Hot-Path 검증 추론(T2 잔여 모호성 한정)": "Hot-Path verifier reasoning (T2 residual ambiguity only)",
    "미사용 (결정론 승인 게이트)": "Unused (deterministic approval gate)",
    "미사용 (결정론 실행)": "Unused (deterministic execution)",
    "미사용 (결정론 검증)": "Unused (deterministic verification)",
    "Hot-Path 서술 렌더링": "Hot-Path narrative rendering",
    "미사용 (결정론 해시 체인)": "Unused (deterministic hash chain)",
    "미사용 (결정론 카탈로그)": "Unused (deterministic catalog)",
    "미사용 (인덱스 저장소)": "Unused (index store)",
    "Off-Path 회고 분석": "Off-Path retrospective analysis",
    "미사용 (결정론 FinOps)": "Unused (deterministic FinOps)",
    "미사용 (통계 예측 모델)": "Unused (statistical forecast model)",
    "미사용 (결정론 시나리오)": "Unused (deterministic scenario)",

    // Panel 3: Handover
    "담당자 현황 확인 중": "Checking stewardship status",
    "임시 변경 0건": "0 draft changes",
    "이 브라우저에 임시 저장되며 실제 실행 권한을 변경하지 않습니다.":
      "Saved locally in this browser only; does not alter execution authority.",
    "변경안 복사": "Copy draft",
    "전체 되돌리기": "Revert all",
    "정말 되돌리기? (다시 클릭)": "Confirm revert? (Click again)",
    "담당자 변경안 미리보기": "Stewardship draft preview",
    "담당자 인라인 수정 미리보기": "Inline stewardship edit preview",
    "책임 연결 전용 · 변경 사항은 직접 적용되지 않고 거버넌스 변경 제안 미리보기로 기록됩니다.":
      "Accountability mapping only · Changes are not applied directly and are recorded as governance proposal previews.",
    "예: 김관측 (SRE-A)": "e.g., Alex Kim (SRE-A)",
    "예: SRE 온콜 B팀": "e.g., SRE On-Call Team B",
    "에스컬레이션 기준": "Escalation policy",
    "에스컬레이션": "Escalation",
    "30분 내 백업 전환": "Failover to backup within 30m",
    "즉시 동시 알림": "Immediate simultaneous alert",
    "미리보기 저장": "Save preview",
    "이 브라우저의 미리보기만 저장합니다. 서버의 담당자 매핑이나 실행 권한은 변경하지 않습니다.":
      "Saves a preview in this browser only. Does not modify server stewardship or execution authority.",
    "실측 프로젝션 확인 중": "Checking live projection",
    "마지막 기록: 미측정": "Last saved: Not measured",
    "교대 확인을 이 브라우저에만 저장합니다. 담당자 권한이나 서버 운영 이력은 변경하지 않습니다.":
      "Saves shift handover check in this browser only. Does not change steward authority or server logs.",
    "Loki 자율 운영 예외 (카오스 검증)": "Loki Autonomous Exception (Chaos Validation)",
    "카오스 실험 제안은 항상 명시적 담당자 승인을 거치며 상시 도메인 백업 미지정 경고에서 제외됩니다.":
      "Chaos proposals always require explicit human approval and are excluded from always-on backup warnings.",
    "Loki 자율 예외 규칙: 카오스 검증 제안은 항상 담당자 승인을 거쳐야 하며 상시 도메인 소유자를 강제하지 않습니다. 변경 사항은 미리보기로만 기록되며 실행 권한을 부여하지 않습니다.":
      "Loki autonomous exception: chaos proposals always require human approval and do not enforce an always-on domain owner. Edits are preview-only and grant no execution authority.",
    "자율 예외 (승인 필요)": "Autonomous exception (approval required)",
    "자율 상류 예외 대상(상시 백업 강제 제외)": "Autonomous upstream exception (excluded from backup requirement)",
    "카오스 자율 예외 · HIL 필수": "Chaos autonomous exception · HIL required",
    "백업 담당자 미지정: 1명 부재 시 대응 공백 위험":
      "Backup steward unassigned: single-person outage creates response gap",
    "단독 담당 위험(1인 집중): 최소 2인 담당 체계 권장":
      "Single-point risk (bus factor 1): at least 2 stewards recommended",
    "버전 1 순서 기준으로 주·백업 책임이 자동 유도되었습니다":
      "Primary and backup duties were auto-derived from v1 ordering",
    "· 백업 담당자가 아직 지정되지 않았습니다.": "· Backup steward is not assigned yet.",
    "보고된 단독 담당 위험 또는 커버리지 경고가 없습니다.":
      "No single-point risks or coverage warnings reported.",
    "수집된 인수인계 프로젝션 데이터가 없습니다 (미측정).":
      "No handover projection data collected (not measured).",
    "수집된 담당자 매핑 데이터가 없습니다 (미측정)":
      "No stewardship mapping data collected (not measured).",
    "담당자 매핑 원장이 아직 집계되지 않았습니다.": "Stewardship ledger has not been aggregated yet.",
    "담당자 매핑의 실측 데이터가 없어 내보낼 수 없습니다.":
      "Cannot export because live stewardship data is not available.",
    "조건에 일치하는 담당자 매핑이 없습니다.": "No stewardship mappings match the filter.",
    "현재 필터에 해당하는 담당자 매핑이 없습니다.": "No stewardship mappings match the current filter.",
    "담당자 변경안": "Stewardship draft",
    "담당자 변경안을 이 브라우저에서 미리 봅니다. 서버 설정이나 실행 권한은 변경하지 않습니다.":
      "Preview stewardship draft in this browser. Does not change server config or execution authority.",
    "복사할 담당자 변경안이 없습니다.": "No stewardship draft changes to copy.",
    "브라우저의 임시 수정 내역을 원래 상태로 되돌렸습니다. 서버 설정은 변경하지 않았습니다.":
      "Reverted local draft edits in this browser. Server configuration was not modified.",
    "로컬 수정 미리보기": "Local edit preview",
    "주 / 백업 담당자": "Primary / Backup Steward",
    "주 담당자 이름은 필수 입력 항목입니다.": "Primary steward name is required.",
    "주 담당자와 백업 담당자는 서로 다른 사람이어야 합니다.":
      "Primary and backup stewards must be different people.",
    "백업 완비": "Backup ready",
    "편집 닫기": "Close editor",
    "검토 진행 중": "Review in progress",
    "점검 항목": "Checklist item",
    "브라우저 저장 실패 · 현재 화면에만 유지": "Browser save failed · Kept in current view only",
    "브라우저 저장에 실패했습니다. 현재 화면의 내용은 유지되지만 새로고침하면 사라질 수 있습니다.":
      "Failed to persist to browser storage. Current edits remain on screen but may be lost on reload.",
    "1. 운영 이력 해시 무결성 확인": "1. Verify audit ledger hash integrity",
    "2. 독립 효과 검증 완료 여부 확인": "2. Confirm independent effect verification",
    "3. HIL-8841 담당자 승인 만료 전 인계": "3. Hand over HIL-8841 before approval expiry",
    "4. kv-prod-kr 임시 예외 만료 검토": "4. Review kv-prod-kr temporary exception expiry",
    "5. 단독 담당 위험(Bus-Factor) 백업 보완": "5. Mitigate single-point (Bus-Factor) backup gaps",
    "백업 2인 이상 확보 상태 확인": "Confirm at least 2 stewards (primary + backup)",
    "Loki 자율 예외 규칙(카오스 HIL 필수) 확인": "Confirm Loki autonomous exception (chaos HIL required)",
    "Loki 에이전트 백업 담당자 Draft PR 제안 등록 확인": "Confirm Loki backup steward draft PR proposal",
    "보안 운영팀 백업 담당자 확인 및 정책 회수 여부 점검": "Verify SecOps backup steward and policy revocation",
    "prod-aks-02 CPU 추세(+5m)와 구독 수집 지연 3건은 SRE B팀 교대 후 20분 이내 재점검 요청.":
      "Please recheck prod-aks-02 CPU trend (+5m) and 3 ingestion lags within 20m of SRE Team B shift handover.",

    // Sample steward names & teams
    "박총괄 (플랫폼 리드)": "J. Park (Platform Lead)",
    "이수집 (인프라 운영)": "S. Lee (Infra Ops)",
    "김관측 (SRE A팀)": "H. Kim (SRE Team A)",
    "최판단 (보안 운영팀)": "M. Choi (SecOps)",
    "한승인 (승인 위원회)": "Y. Han (Approval Board)",
    "정실행 (플랫폼 운영팀)": "D. Jung (Platform Ops)",
    "강복구 (플랫폼 운영팀)": "K. Kang (Platform Ops)",
    "윤서술 (운영 경험팀)": "E. Yoon (Ops Experience)",
    "장감사 (보안 감사팀)": "W. Jang (Security Audit)",
    "문규칙 (거버넌스팀)": "J. Moon (Governance)",
    "안기억 (데이터 플랫폼팀)": "S. Ahn (Data Platform)",
    "배학습 (SRE 개선팀)": "T. Bae (SRE Improvement)",
    "오비용 (FinOps 팀)": "H. Oh (FinOps)",
    "신예측 (SRE 용량팀)": "R. Shin (SRE Capacity)",
    "서복원 (복원력 엔지니어)": "B. Seo (Resilience Eng)",
    "SRE 온콜 A팀": "SRE On-Call Team A",
    "SRE 온콜 B팀": "SRE On-Call Team B",
    "SRE 리드": "SRE Lead",
    "플랫폼 아키텍트": "Platform Architect",
    "플랫폼 운영팀": "Platform Ops Team",
    "보안 운영팀": "Security Ops Team",
    "보안 감사팀": "Security Audit Team",
    "거버넌스팀": "Governance Team",
    "컴플라이언스 리드": "Compliance Lead",
    "클라우드 재무 리드": "Cloud FinOps Lead",

    // Continuous Surveillance Telemetry Strip (ARM Fast / ARG Deep)
    "Huginn 연속 감시": "Huginn Continuous Watch",
    "ARM 고속": "ARM Fast",
    "ARG 심층": "ARG Deep",
    "ARM 고속 확인": "ARM Fast Check",
    "ARG 심층 조회": "ARG Deep Scan",
    "ARM 고속 스캔": "ARM Fast Scan",
    "ARG 심층 스캔": "ARG Deep Scan",
    "Azure ARM 고속 상태 확인": "Azure ARM Fast Status Check",
    "Azure Resource Graph 심층 조회": "Azure Resource Graph Deep Scan",
    "실시간 스캔 로그 →": "Live Scan Log →",
    "최근 감시 스캔 추이": "Recent surveillance scan trend",
    "실시간 ARM 및 ARG 연속 감시 현황": "Live ARM & ARG continuous watch status",
    "최근 스캔 펼치기": "Expand recent scans",
    "감시 스캔 포함 (ARM/ARG)": "Include Watch Scans (ARM/ARG)",
    "변화 없음 (0건)": "No changes (0)",
    "변경 없음 (0건)": "No changes (0)",
    "변화 0 · 정상": "0 changes · Healthy",
    "변화 0": "0 changes",
    "연속 감시": "Continuous Watch",

    // Autonomous Pantheon Deliberations (View 4)
    "에이전트 토론": "Agent Deliberations",
    "자율 판테온 에이전트 토론": "Autonomous Pantheon Deliberations",
    "자율 판테온 에이전트 토론 및 멘션 이력": "Autonomous Pantheon Deliberations & @Mention Thread",
    "기존 감시·운영 경로를 방해하지 않는 오프패스 읽기 전용 토론입니다. 오전·주간·월간·상황(알림 미응답) 주기로 15개 에이전트가 근거 기반으로 협업하며, 필요 시 Odin 중재 하에 다른 에이전트를 @멘션해 사실 정보를 조회합니다.":
      "Off-path read-only deliberations that never disrupt active watch or ops paths. The 15 agents collaborate on Morning, Weekly, Monthly, and Situational (unanswered alert) cadences, using Odin-mediated @mentions for grounded fact queries.",
    "토큰 예산 확인 중": "Checking Token Budget",
    "주기 · 예산 설정": "Schedule & Budget",
    "지금 1회 토론 실행": "Run 1 Deliberation Now",
    "토론 유형": "Cadence",
    "오전 토론 (일간 브리핑)": "Morning Standup (Daily Brief)",
    "주간 토론 (심층 분석)": "Weekly Review (Deep Analysis)",
    "월간 토론 (전략·문서 증류)": "Monthly Strategy (Audit & Distillation)",
    "상황 대응 토론 (미응답 알림 분석)": "Situational (Unanswered Alert Analysis)",
    "주제 영역": "Topic Category",
    "자동 선택 (가장 시급한 근거 기반)": "Auto-select (Highest-priority evidence)",
    "보안 · 취약점 · 해킹 차단": "Security · Vulnerabilities · Hardening",
    "안정성 · 신뢰성 · 장애 예방": "Resilience · Reliability · Prevention",
    "비용 · FinOps · 스케일 검토": "Cost · FinOps · Scaling Review",
    "문서 증류 · 런북 개선": "Knowledge Distillation · Runbooks",
    "문서 증류 · 런북 정리": "Knowledge Distillation · Runbooks",
    "FDAI 기능 · 규칙 개선": "FDAI Features · Rule Improvements",
    "선택 메모 (운영 초점)": "Optional Focus Note",
    "예: PostgreSQL 스케일인 비용 및 고가용성 검토": "e.g., PostgreSQL scale-in cost and HA tradeoff",
    "읽기 전용 분석만 수행하며 Azure 리소스를 변경하지 않습니다.":
      "Performs read-only analysis only and never mutates Azure resources.",
    "확인 · 토론 시작": "Confirm · Start Deliberation",
    "1. 운영 주기 및 상황 트리거": "1. Operating Cadences & Situational Trigger",
    "자율 토론 활성화": "Enable Autonomous Deliberations",
    "오전 토론": "Morning Standup",
    "매일 브리핑": "Daily brief",
    "주간 토론": "Weekly Review",
    "월요일": "Monday",
    "화요일": "Tuesday",
    "수요일": "Wednesday",
    "목요일": "Thursday",
    "금요일": "Friday",
    "토요일": "Saturday",
    "일요일": "Sunday",
    "월간 토론": "Monthly Strategy",
    "매월": "Day",
    "일": "of month",
    "상황 대응 토론": "Situational Deliberation",
    "알림 미응답": "Unanswered alert",
    "분 경과 시": "min elapsed",
    "쿨다운": "Cooldown",
    "분": "min",
    "원칙: 알림 미응답(무응답)은 어떠한 실행 권한도 부여하지 않습니다. 상황 대응 토론은 원인·영향·복구 초안을 준비해 운영자 응답 즉시 판단할 수 있게 돕는 읽기 전용 활동입니다.":
      "Invariant: Unanswered alerts (silence) never grant execution authority. Situational deliberations prepare read-only root-cause, impact, and recovery drafts for human review.",
    "2. 허용 주제 영역 및 실행 범위": "2. Enabled Topic Categories & Scope",
    "Odin 중재 @멘션 사실 조회 허용": "Allow Odin-Mediated @Mention Fact Queries",
    "실제 LLM 토론 사용 (예산 내)": "Use Live LLM (Within Token Budget)",
    "운영자 집중 관심 주제 메모 (선택 · 비밀값 입력 금지)": "Operator Focus Note (Optional · No Secrets)",
    "예: 프로덕션 PostgreSQL HA 및 외부 노출 NSG 규칙 우선 점검":
      "e.g., Prioritize production PostgreSQL HA and exposed NSG rules",
    "일간 사용량": "Daily Usage",
    "월간 사용량": "Monthly Usage",
    "3. 실측 기반 토큰 예산 프리셋 (최소 · 권장 · 최대 · 직접 입력)":
      "3. Empirically Calibrated Token Budget Presets (Min · Rec · Max · Custom)",
    "4대 토론 주기 실측 결과를 기반으로 부족하지 않으면서 비용을 통제하는 예산을 제시합니다.":
      "Presets calibrated from actual 4-cadence runs to prevent starvation while capping spend.",
    "현재 모델로 1회 실측 재산정": "Calibrate Presets on Current Model",
    "최소 (Minimum)": "Minimum",
    "오전·주간·월간 1회씩 필수 운영": "Essential Morning · Weekly · Monthly baseline",
    "권장 (Recommended)": "Recommended",
    "정기 3주기 + 상황 대응 월 6회 포함": "3 regular cadences + 6 situational alerts/month",
    "최대 (Maximum)": "Maximum",
    "심층 토론 + 다중 @멘션 여유 한도": "Deep reviews + multi-@mention headroom",
    "직접 입력 (Custom)": "Custom",
    "사용자 지정": "Manual",
    "일간·월간·비상 예비율 수동 제어": "Custom daily/monthly limits & emergency reserve",
    "일간 한도 (토큰)": "Daily Limit (tokens)",
    "월간 한도 (토큰)": "Monthly Limit (tokens)",
    "상황 대응 비상 예비율 (%)": "Emergency Reserve (%)",
    "설정 저장": "Save Policy",
    "토론 이력": "Deliberation History",
    "오전": "Morning",
    "주간": "Weekly",
    "월간": "Monthly",
    "상황": "Situational",
    "토론 세션을 선택하거나 1회 토론을 실행하세요": "Select a deliberation session or run one now",
    "좌측 목록에서 토론을 선택하면 Bragi 요약, 참여 에이전트 대화 이력, @멘션 근거 조회 체인을 확인할 수 있습니다.":
      "Pick a session on the left to inspect the Bragi summary, agent thread, and @mention evidence chain.",
    "Bragi 토론 요약": "Bragi Executive Summary",
    "읽기 전용 · 자동 실행 0건": "Read-Only · 0 Auto-Executions",
    "발굴된 핵심 리스크": "Key Risks Identified",
    "연결된 핵심 근거 · 리스크": "Linked Evidence & Risks",
    "실행 가능한 권고 (승인 필요)": "Actionable Recommendations (Approval Required)",
    "산출물 초안 · 권고 (승인 필요)": "Draft Artifacts & Recommendations (Approval Required)",
    "참여 에이전트 대화 이력 및 @멘션 체인": "Participant Thread & @Mention Chain",
    "오프패스 읽기 전용 그룹 토론 · 오전·주간·월간·상황 주기 · Odin 중재 @멘션":
      "Off-path read-only group chat · Morning/Weekly/Monthly/Situational · Odin-mediated @mentions",
    "좌측 목록에서 토론을 선택하면 참여 에이전트 대화방, @멘션 교차 확인, Bragi 요약을 확인할 수 있습니다.":
      "Select a deliberation on the left to open the agent group chat, @mention cross-checks, and Bragi summary.",
    "Bragi 핵심 요약": "Bragi Key Summary",
    "Bragi 토론 요약 펼치기 또는 접기": "Expand or collapse Bragi summary",
    "근거·초안 펼치기 ▾": "Evidence & Drafts ▾",
    "참여 에이전트 그룹 토론 대화방": "Pantheon Agent Group Deliberation Chat",
    "모든 발언은 관측 근거 기반이며 승인 전 리소스를 변경하지 않습니다.":
      "All messages are grounded in observed telemetry and never mutate resources without approval.",
    "맨 위로 ↑": "Top ↑",
    "최종 요약 ↓": "Final Summary ↓",
    "↑ 처음": "↑ Top",
    "↓ Bragi 결론": "↓ Bragi Conclusion",
    "이 토론 이어 질문": "Ask Follow-Up in Chat",
    "실측 포함": "Include Calibration",
    "예산 실측(캘리브레이션) 드라이런 기록 함께 보기": "Include budget calibration dry-run records",
    "제목·에이전트 검색...": "Search title or agent...",
    "토론 제목 및 에이전트 검색": "Search deliberation title or agent",
    "요약·근거 패널": "Summary & Evidence",
    "요약 · 참고 자료": "Summary & Data",
    "전체 프롬프트": "Full Prompts",
    "전체 프롬프트 →": "Full Prompts →",
    "전체 프롬프트 복사": "Copy All Prompts",
    "⬆ 상위 모델로 심화 재토론": "⬆ Escalate to Frontier Model",
    "토론에 직접 참여하거나 @Njord · @Muninn · @Vidar 등으로 특정 에이전트에게 리서치 질문하세요...":
      "Join the roundtable or @Njord / @Muninn / @Vidar to ask a live researched question...",
    "운영자 실시간 토론 참여 및 @멘션 질문": "Operator Live Roundtable Intervention & @Mention",
    "운영자 토론 참여 메시지": "Operator roundtable message",
    "토론 참여 · 전송": "Send to Roundtable",
    "자율 리서치 그룹챗 v3": "Autonomous Research v3",
    "인과 · RAG · HOT v4": "Causal · RAG · HOT v4",
    "HOT 메타인지 · 인과 검증 영수증": "HOT Metacognition & Causal Receipt",
    "운영자 · Var 중재": "Operator · Var Mediated",
    "현재 토론 주제를 상위 모델(Frontier/혼합 교차 검증)로 심화 재토론합니다":
      "Re-run this topic with Frontier & Mixed-Model cross-verification",
    "토론 실효성 · 누적 성과 (ROI)": "Deliberation Effectiveness & ROI",
    "4. 상위 모델 자동 승격 · 혼합 모델 교차 검증": "4. Model Escalation & Mixed-Model Cross-Critique",
    "자동 승격 활성화": "Enable Auto-Escalation",
    "비평 턴 이종 모델 교차 검증 (Mixed-Model Critic)": "Mixed-Model Critic on peer review turns",
    "이견 발생 시 Round 4 Odin 상위 모델 중재": "Round 4 Odin escalated arbitration on conflict",
    "상위 모델 최대 예산 비중 (%)": "Max Escalated Budget Share (%)",
    "Bragi 요약 · 참고 자료": "Bragi Summary & Reference Data",
    "Bragi 요약 및 참고 자료 인스펙터": "Bragi Summary & Reference Data Inspector",
    "사용 모델 · 토큰 사용량": "Model & Token Usage",
    "참고한 실제 점검 항목": "Referenced Observed Items",
    "주기 · 예산": "Schedule & Budget",
    "1회 실행": "Run Once",
    "Bragi 요약 · 산출물": "Bragi Summary & Drafts",
    "Bragi 요약 및 산출물 인스펙터": "Bragi Summary & Artifacts Inspector",
    "요약 패널 접기": "Collapse summary panel",
    "핵심 요약": "Executive Summary",
    "세션 실측 지표": "Session Metrics",
    "토론 주기 · 토큰 예산 설정": "Deliberation Schedule & Token Budget",
    "오프패스 읽기 전용 토론 주기, 허용 주제, 실측 기반 토큰 한도를 관리합니다.":
      "Configure cadences, allowed categories, and empirically calibrated token caps.",
    "토론 설정 드로어 전환": "Switch deliberation drawer view",
    "지금 1회 실행": "Run Once Now",
    "토론 설정 드로어 닫기": "Close deliberation drawer",
    "선택 메모 (운영 초점 · 비밀값 입력 금지)": "Optional Focus Note (No Secrets)",
    "판테온 에이전트들이 토론을 진행하고 있습니다...": "Pantheon agents are deliberating...",
    "라운드 빠른 이동": "Jump to round",
    "참여 에이전트 발언 강조 필터": "Filter & highlight speaker turns",
    "4대 주기 실측 토큰 측정표": "4-Cadence Empirical Token Benchmark Table",
    "주기": "Cadence",
    "주제": "Category",
    "합계 토큰": "Total Tokens",
    "@멘션": "@Mentions",
    "소요 시간": "Duration",
    "추정 비용": "Est. Cost",
    "PANTHEON_SPECS 공식 38종 단일 소유 불변식": "Official PANTHEON_SPECS 38 sole-owned types invariant",

    // Panel 4: Agent Activity (trajectories, live log, heatmap)
    "에이전트 활동 3초 요약": "3-Second Activity Summary",
    "3초 활동 요약": "3-Second Summary",
    "빠른 보기 필터": "Quick view filters",
    "확인 필요(높음)": "Needs Attention (High)",
    "규칙 점검": "Rule Checks",
    "자산 수집": "Asset Discovery",
    "규칙 평가": "Rule Evaluation",
    "자산 동기화": "Asset Sync",
    "인벤토리 관측": "Inventory Watch",
    "승인·조치": "Approval & Action",
    "설정 감사": "Settings Audit",
    "운영 활동": "Operations",
    "관찰 전용": "Shadow",
    "처리 방식": "Method",
    "처리 방식 · 모드": "Method · Mode",
    "자동 규칙 (T0 · AI 미사용)": "Auto Rule (T0 · No AI)",
    "유사도 규칙 (T1)": "Similarity Rule (T1)",
    "검증 추론 (T2)": "Verified Reasoning (T2)",
    "시간순 실행 기록 · 내부 추론 원문은 저장하지 않습니다.":
      "Chronological run log · Internal reasoning text is not stored.",
    "실측 운영 이력을 확인하는 중입니다. 관찰 전용 모드는 실제 리소스를 자동 변경하지 않습니다.":
      "Checking live operational history. Shadow mode never auto-modifies real resources.",
    "실측 활동 원장 연결을 확인하는 중입니다. 수집 전에는 예제 값이나 0으로 대체하지 않습니다.":
      "Checking live activity ledger connection. Uncollected data is never replaced with sample values or 0.",
    "실시간 스트림": "Live Stream",
    "최신 에이전트 활동 원장 수동 새로고침": "Manually refresh latest agent activity ledger",
    "시간대 필터 해제 ×": "Clear time-slot filter ×",
    "규칙 필터 해제 ×": "Clear rule filter ×",
    "보존된 운영 이력에서 에이전트 작업 흐름을 구성하는 중입니다...":
      "Building agent trajectories from retained operational history...",
    "동일 유형 실행 이력은 자동 통합되어 표시됩니다.":
      "Runs of the same type are automatically grouped.",
    "6단계 수명주기 진행 상태": "6-stage lifecycle progress",
    "실측 활동 이력 확인 중...": "Checking live activity history...",
    "좌측 목록에서 작업 묶음을 선택하면 에이전트 협업 경로, 4대 지표, 흐름 맵 및 단계별 입력·출력·판정 근거를 확인할 수 있습니다.":
      "Select a trajectory on the left to inspect agent collaboration path, key metrics, trajectory map, and step-by-step evidence.",
    "실시간 에이전트 활동 로그": "Live agent activity log",
    "운영 레인별 필터와 실시간 스트림 일시정지를 지원합니다. 행을 클릭해 스윔레인과 상세 근거를 확인하세요.":
      "Filter by operational lane and pause live streaming. Click a row to inspect its swimlane and evidence.",
    "전체 레인": "All Lanes",
    "수집·감지": "Ingest & Detect",
    "판정·승인": "Judge & Approve",
    "실행·감사": "Execute & Audit",
    "실시간 작업 로그 CSV 내보내기": "Export live activity log as CSV",
    "실시간 이벤트 버스 로그 표": "Live event bus log table",
    "에이전트 활동 밀도 히트맵": "Agent activity density heatmap",
    "활성 시간대 셀을 클릭하면 해당 구간의 작업 이력으로 필터링됩니다. 점선 셀은 미수집 구간이며 0건으로 대체하지 않습니다.":
      "Click an active time slot to filter activity for that window. Dashed cells are uncollected and never replaced with 0.",
    "활성 시간대 셀을 클릭하면 해당 구간의 작업 이력을 확인·필터링할 수 있습니다.":
      "Click an active time slot to inspect and filter activity for that window.",
    "● 낮음~보통": "● Low–Medium",
    "▲ 높음": "▲ High",
    "★ 승인 집중": "★ Approval-heavy",
    "· 0건(측정됨)": "· 0 (Measured)",
    "◌ 미수집(미측정)": "◌ Uncollected (N/M)",
    "0건 (측정됨)": "0 (Measured)",
    "0건 (표본)": "0 (Sample)",
    "미수집 (0건 대체 금지)": "Uncollected (never substitute 0)",
    "미수집 · 예정 구간": "Uncollected · Scheduled window",
    "히트맵 미측정": "Heatmap not measured",
    "1. 수집": "1. Ingest",
    "2. 근거": "2. Evidence",
    "3. 판단": "3. Judge",
    "4. 승인": "4. Approve",
    "5. 실행": "5. Execute",
    "6. 감사": "6. Audit",
    "스윔레인 타임라인": "Swimlane timeline",
    "스윔레인에서 단계를 선택하면 처리 요약과 기술 상세를 표시합니다.":
      "Select a step in the swimlane to view its summary and technical details.",
    "규칙 또는 작업 행을 클릭하면 아래 타임라인에서 해당 항목만 필터링됩니다.":
      "Click a rule or action row to filter the timeline below.",
    "클릭하여 해당 시간대 스윔레인·로그 필터": "Click to filter swimlane & logs for this time slot",
    "시간대 필터를 해제했습니다.": "Cleared the time-slot filter.",
    "실시간 로그 스크롤을 일시정지했습니다.": "Paused live log scrolling.",
    "실시간 로그 스트림을 재개했습니다.": "Resumed live log stream.",
    "실측 원장 연결을 확인하지 못했습니다 (예제 데이터 미표시).":
      "Could not verify live ledger connection (sample data not shown).",
    "실측 작업 로그가 수집되지 않아 내보낼 수 없습니다.":
      "Cannot export because live activity logs have not been collected.",
    "수집된 실측 활동 데이터가 없습니다 (미측정)": "No live activity data collected (not measured).",
    "수집된 에이전트 작업 이력 데이터가 없습니다 (미측정).":
      "No agent activity history collected (not measured).",
    "수집된 이벤트 로그 데이터가 없습니다 (미측정).":
      "No event log data collected (not measured).",
    "일치하는 작업 흐름 없음": "No matching trajectories",
    "일치하는 실시간 이벤트 로그가 없습니다.": "No matching live event logs.",
    "조건에 일치하는 작업 흐름이 없습니다.": "No trajectories match the current filter.",
    "현재 필터에 해당하는 작업 로그가 없습니다.": "No activity logs match the current filter.",
    "현재 필터에 해당하는 작업 단계가 없어 상세 정보를 열 수 없습니다.":
      "No steps match the current filter to open details.",
    "필터를 초기화하거나 상단 새로고침 버튼으로 최신 활동 원장을 다시 확인하세요.":
      "Reset filters or click Refresh above to check the latest activity ledger.",
    "필터를 변경하거나 초기화해 보세요.": "Try changing or resetting your filters.",
    "단일 에이전트 배치": "Single-agent batch",
    "이벤트 ": "Event ",
    "이력": "History",

    // Hour & weekday labels
    "00시": "00:00", "02시": "02:00", "04시": "04:00", "06시": "06:00",
    "08시": "08:00", "10시": "10:00", "12시": "12:00", "14시": "14:00",
    "16시": "16:00", "18시": "18:00", "20시": "20:00", "22시": "22:00",

    // Panel 5: Skills
    "도구 카탈로그 확인 중": "Checking tool catalog",
    "Live · 도구 카탈로그 확인 중... · 권한 승격: 해당 없음":
      "Live · Checking tool catalog... · Promotion: N/A",
    "권한 승격: 해당 없음 · Sample 표본 6건": "Promotion: N/A · 6 Sample items",
    "비인가 호출 0건 · SHA-256 검증 (Sample)": "0 unauthorized calls · SHA-256 verified (Sample)",
    "수집된 도구(스킬) 카탈로그 데이터가 없습니다 (미측정).":
      "No skill catalog data collected (not measured).",
    "수집된 에이전트 도구 카탈로그가 없습니다 (미측정)":
      "No agent tool catalog collected (not measured).",
    "등록된 에이전트 도구가 없습니다.": "No registered agent tools.",
    "조건에 일치하는 도구가 없습니다.": "No tools match the current filter.",
    "필터를 초기화하면 전체 등록 도구 목록을 다시 볼 수 있습니다.":
      "Reset filters to view all registered tools.",
    "표시할 도구(스킬)를 선택해 주세요.": "Select a tool (skill) to inspect.",
    "허용 에이전트 필터를 해제했습니다.": "Cleared allowed-agent filter.",
    "적격": "Eligible",
    "진단 필요": "Needs Diagnosis",
    "워크플로": "Workflow",
    "실행 작업": "Action Type",
    "운영 워크플로": "Operations Workflow",

    // Panel 6: Capabilities
    "Live · 지원 기능 카탈로그 확인 중... · 실행 권한 부여: 0건":
      "Live · Checking capability catalog... · Execution grants: 0",
    "선언 6건 · 변경 수반 3건 · 실행 권한 부여: 0건 (Sample)":
      "6 declared · 3 mutating · Execution grants: 0 (Sample)",
    "5단계 준비 · 권한 점검": "5-Stage Readiness & Authority Check",
    "1. 목록 등록": "1. Declared",
    "2. 실제 동작": "2. Runtime",
    "3. 연결 상태": "3. Binding",
    "4. 권한 요건": "4. Role",
    "5. 실행 권한": "5. Execution",
    "등록": "Declared",
    "동작": "Runtime",
    "권한": "Role",
    "목록 등록됨": "Declared in catalog",
    "선언됨": "Declared",
    "기본 연결": "Default binding",
    "이벤트 버스 바인딩됨": "Event-bus bound",
    "관측 연결됨": "Observation connected",
    "관측 연결됨 (99.2%)": "Observation connected (99.2%)",
    "미연결 (커넥터 설정 대기)": "Disconnected (awaiting connector setup)",
    "권한 부여 없음": "No authority granted",
    "권한 부여 없음 (조회 전용)": "No authority granted (read-only)",
    "권한 부여 없음 (승인 필수)": "No authority granted (approval required)",
    "권한 부여 없음 (Owner 승인 필요)": "No authority granted (Owner approval required)",
    "실행 권한 없음": "No execution authority",
    "미실행 (조회 전용)": "Not executed (read-only)",
    "불필요 (관측 전용)": "Not required (observe-only)",
    "해당 없음 (진단 전용)": "N/A (diagnostics only)",
    "Enforce 적용됨 (읽기 전용 관측)": "Enforce active (read-only observation)",
    "Enforce 적용됨 (읽기 전용)": "Enforce active (read-only)",
    "Shadow → 심사 대기 (Enforce 미승격)": "Shadow → Pending review (not promoted to Enforce)",
    "Shadow 모의 검증 중": "Shadow simulation active",
    "Shadow 자문 전용 (삭제 미승격)": "Shadow advisory only (deletion not promoted)",
    "지원 기능": "Capability",
    "등록된 지원 기능이 없습니다.": "No registered capabilities.",
    "등록된 지원 기능입니다.": "Registered capability.",
    "등록된 지원 기능입니다. 세부 계약 명세는 기술 상세에서 확인하세요.":
      "Registered capability. Check technical details for contract specifications.",
    "등록된 에이전트 지원 기능입니다. 세부 계약 명세는 기술 상세에서 확인하세요.":
      "Registered agent capability. Check technical details for contract specifications.",
    "수집된 지원 기능 카탈로그 데이터가 없습니다 (미측정)":
      "No capability catalog data collected (not measured).",
    "수집된 지원 기능 카탈로그 데이터가 없습니다 (미측정).":
      "No capability catalog data collected (not measured).",
    "조건에 일치하는 지원 기능이 없습니다.": "No capabilities match the current filter.",
    "필터를 초기화하면 전체 등록 지원 기능을 다시 볼 수 있습니다.":
      "Reset filters to view all registered capabilities.",
    "표시할 지원 기능을 선택해 주세요.": "Select a capability to inspect.",

    // Sample mode banners & messages
    "Sample 모드 (스트림 비활성)": "Sample Mode (stream inactive)",
    "Sample 모드 · 실시간 동기화 일시정지 (표본 데이터 표시)":
      "Sample Mode · Live sync paused (showing sample data)",
    "Sample 모드 · 표본 데이터": "Sample Mode · Sample data",
    "Sample 모드: 시간대 셀을 클릭하면 표본 구간의 활성 에이전트와 처리 건수를 확인할 수 있습니다.":
      "Sample Mode: Click a time slot to inspect sample active agents and event counts.",
    "Sample 모드에서는 실시간 스트림이 일시정지됩니다.": "Live stream is paused in Sample Mode.",
    "Sample 모드에서는 표본 데이터를 표시 중입니다.": "Displaying sample data in Sample Mode.",
    "Sample 모드에서는 표본 이력을 표시 중입니다.": "Displaying sample history in Sample Mode.",
    "Sample 표본": "Sample data",
    "Sample 표본 (주요 활성: Huginn, Heimdall, Forseti, Saga)":
      "Sample data (primary active: Huginn, Heimdall, Forseti, Saga)",
    "Sample 표본 시나리오 4건 표시 중": "Showing 4 sample scenarios",
    "Sample 표본 이력에 이 에이전트 단계가 없습니다.":
      "This agent has no steps in the sample history.",
    "Sample 84 슬롯": "Sample 84 slots",
    "Live · 미측정: 수집된 활동 히트맵 데이터가 없습니다 (예제 히트맵 미표시 · 0건 대체 금지).":
      "Live · Not measured: No activity heatmap data collected (sample heatmap hidden · never substitute 0).",
    "Live 전환 시 실시간 운영 원장 동기화가 자동 재개됩니다":
      "Live ledger sync resumes automatically when switching back to Live mode",

    // Stage / status / mode / actor / action / category / object type dictionaries
    "기록 완료": "Recorded",
    "관찰 기록": "Shadow recorded",
    "관찰 전용 모드 (실제 변경 미실행)": "Shadow mode (no actual mutation)",
    "권고 전용": "Advisory only",
    "실행 유보": "Abstained",
    "자동 허용": "Auto-allowed",
    "정책 차단": "Policy denied",
    "관측 완료": "Observed",
    "판정 완료": "Evaluated",
    "판단 유보": "Abstained",
    "미해결 탐지": "Open finding",
    "규칙 유사도 평가": "Rule similarity evaluation",
    "신뢰 경로 판정": "Trust-path routing",
    "결정론 규칙": "Deterministic rule",
    "검증 추론": "Verifier reasoning",
    "보안·거버넌스 정책에 의해 차단됨": "Blocked by security/governance policy",
    "고위험 또는 변경 수반 작업으로 담당자 승인 필요":
      "Human approval required for high-risk or mutating action",
    "차단 정책 위반 없음 (준수 확인)": "No blocking policy violations (compliant)",
    "해당 리소스·신호 유형에 일치하는 운영 규칙 없음":
      "No matching operational rule for this resource/signal type",
    "외부 승인 알림 채널 미구성 (콘솔 대기열 유지)":
      "External approval notification channel unconfigured (held in console queue)",
    "특정 리소스 미지정": "No specific resource specified",
    "운영 대상": "Operational target",

    // Action & actor dictionaries (H.action / H.actor / STEP_SHORT_KO)
    "제어 루프 규칙·위험 평가": "Control-loop rule & risk evaluation",
    "증거 보수 판단 (실행 유보)": "Conservative evidence judgment (abstain)",
    "결정론 규칙 일치 확인": "Deterministic rule match",
    "잔여 모호성 검증 추론": "Residual ambiguity verifier reasoning",
    "통합 위험 게이트 판정": "Unified risk-gate evaluation",
    "인수인계 준비 상태 관측": "Handover readiness observed",
    "규칙 카탈로그 원천 관측": "Rule catalog source observed",
    "판단 근거 증적 보존 완료": "Decision evidence retained",
    "판단 근거 증적 보존": "Decision evidence retention",
    "운영 이력 해시 봉인": "Audit ledger hash sealed",
    "운영 이력 봉인": "Audit ledger sealed",
    "운영 이력 기록": "Audit record",
    "온톨로지 대화 근거 갱신": "Ontology dialogue evidence refreshed",
    "배포 환경 관측 갱신": "Deployment observation refreshed",
    "원인 분석 가설 수립": "RCA hypothesis formed",
    "원인 가설 수립": "RCA hypothesis",
    "승인 알림 전달 대기": "Approval notification pending",
    "승인 알림 대기": "Approval alert pending",
    "원천 이벤트 정규화": "Raw event normalized",
    "원천 이벤트 관측 수집": "Raw event observation",
    "운영 이상 징후 감지": "Operational anomaly detected",
    "운영 이상 정상화 확인": "Operational anomaly resolved",
    "용량 포화 사전 예측": "Capacity saturation forecast",
    "용량 포화 예측": "Capacity saturation forecast",
    "정책·위험 판정 발행": "Policy & risk verdict issued",
    "담당자 승인 요청 등록": "Human approval requested",
    "보안·운영 규칙 근거 대조": "Security & ops rule grounding",
    "독립 효과 검증 통과": "Independent effect verified",
    "인벤토리 스냅샷 색인": "Inventory snapshot indexed",
    "도메인 전문 자문 발행": "Domain advisory published",
    "운영자 요약 브리핑 생성": "Operator briefing generated",
    "AKS 관측기 배포 계획 구성": "AKS observer deployment plan configured",
    "관측기 배포 계획": "Observer deployment plan",
    "소유자 즉시 승인": "Owner immediate approval",
    "AKS 관측기 배포 번들 실행": "AKS observer deployment bundle executed",
    "관측기 배포 실행": "Observer deployment run",
    "컨테이너 이미지 서명·다이제스트 검증": "Container image signature & digest verified",
    "이미지 서명 검증": "Image signature check",
    "AKS 관측기 배포 작업 진행": "AKS observer deployment job progress",
    "배포 작업 진행": "Deployment job progress",
    "콘솔 운영 설정 변경 기록": "Console general settings updated",
    "콘솔 설정 변경 감사": "Console settings audit",
    "외부 연동 설정 변경 기록": "Integration settings updated",
    "알림 채널 설정 변경 기록": "Notification settings updated",
    "보안·권한 설정 변경 기록": "Security & permission settings updated",
    "AI 모델 설정 변경 기록": "AI model settings updated",
    "Azure 리소스 인벤토리 관측": "Azure resource inventory observed",
    "Azure 인벤토리 관측": "Azure inventory observed",
    "삭제 리소스 툼스톤 기록": "Deleted resource tombstone recorded",
    "삭제 리소스 반영": "Deleted resource recorded",
    "온톨로지 리소스 그래프 반영": "Ontology resource graph projected",
    "온톨로지 그래프 반영": "Ontology graph projected",
    "T0 OPA 정책 규칙 평가": "T0 OPA policy evaluation",
    "T0 OPA 규칙 평가": "T0 OPA rule evaluation",
    "Azure Monitor 메트릭 관측": "Azure Monitor metrics observed",
    "Monitor 메트릭 관측": "Monitor metrics observed",
    "Log Analytics 로그 질의": "Log Analytics query",
    "Log Analytics 질의": "Log Analytics query",
    "Log Analytics 로그 조회": "Log Analytics log query",
    "규칙 카탈로그 정기 평가": "Scheduled rule catalog evaluation",
    "규칙 카탈로그 평가": "Rule catalog evaluation",
    "규칙 카탈로그 관측·평가": "Rule catalog observation & evaluation",
    "메트릭 관측 캠페인 완료": "Metrics observation campaign completed",
    "메트릭 관측 캠페인": "Metrics observation campaign",
    "로그 관측 캠페인 완료": "Logs observation campaign completed",
    "로그 관측 캠페인": "Logs observation campaign",
    "규칙 전수 평가 캠페인 완료": "Full rule evaluation campaign completed",
    "규칙 전수 평가 캠페인": "Rule evaluation campaign",
    "활동 로그 수집 캠페인 완료": "Activity log collection campaign completed",
    "활동 로그 수집 캠페인": "Activity log campaign",
    "인벤토리 관측 캠페인 완료": "Inventory observation campaign completed",
    "인벤토리 관측 캠페인": "Inventory observation campaign",
    "게스트 로그 관측 캠페인 완료": "Guest logs observation campaign completed",
    "게스트 로그 관측 캠페인": "Guest logs observation campaign",
    "비용 관측 캠페인 완료": "Cost observation campaign completed",
    "비용 관측 캠페인": "Cost observation campaign",
    "복구 검증 관측 캠페인 완료": "Recovery verification campaign completed",
    "복구 검증 관측 캠페인": "Recovery verification campaign",
    "관측 캠페인 원천 상태 전환": "Observation campaign source transition",
    "관측 캠페인 상태 전환": "Observation campaign transition",
    "연속 관측 캠페인 완료": "Continuous observation campaign completed",
    "인벤토리 관측 캠페인 수집기 (Huginn)": "Inventory Observation Campaign Collector (Huginn)",
    "활동 로그 캠페인 수집기 (Huginn)": "Activity Log Campaign Collector (Huginn)",
    "규칙 평가 캠페인 엔진 (Forseti)": "Rule Evaluation Campaign Engine (Forseti)",
    "메트릭 관측 캠페인 수집기 (Heimdall)": "Metrics Observation Campaign Collector (Heimdall)",
    "로그 관측 캠페인 수집기 (Heimdall)": "Logs Observation Campaign Collector (Heimdall)",
    "게스트 로그 캠페인 수집기 (Heimdall)": "Guest Logs Campaign Collector (Heimdall)",
    "비용 관측 캠페인 자문기 (Njord)": "Cost Observation Campaign Advisor (Njord)",
    "복구 검증 캠페인 관측기 (Vidar)": "Recovery Verification Campaign Observer (Vidar)",
    "T0 규칙 위반 탐지": "T0 rule violation detected",
    "온톨로지 규칙 탐지 기록": "Ontology rule finding recorded",
    "온톨로지 규칙 탐지": "Ontology rule finding",
    "시스템 기동 준비 상태 점검": "System startup readiness check",
    "운영 제어 루프 판단": "Control-loop decision",
    "운영 이벤트 처리": "Operational event processed",
    "인수인계 관측기 (Odin)": "Handover Readiness Observer (Odin)",
    "런타임 기동 관리자 (Odin)": "Runtime Startup Manager (Odin)",
    "정책·제어 루프 엔진 (Forseti)": "Policy & Control-Loop Engine (Forseti)",
    "정책·위험 판정 엔진 (Forseti)": "Policy & Risk Verdict Engine (Forseti)",
    "T0 OPA 규칙 판정기 (Forseti)": "T0 OPA Rule Evaluator (Forseti)",
    "이력 회고 엔진 (Norns)": "Retrospective RCA Engine (Norns)",
    "승인 워크플로 중재 (Var)": "Approval Workflow Mediator (Var)",
    "승인 부하 제어 (Var)": "Approval Load Controller (Var)",
    "연속 관측 수집기 (Heimdall)": "Continuous Observation Collector (Heimdall)",
    "Azure 로그·메트릭 관측기 (Heimdall/Huginn)": "Azure Log & Metrics Observer (Heimdall/Huginn)",
    "규칙 평가 엔진 (Mimir)": "Rule Evaluation Engine (Mimir)",
    "Azure 인벤토리 관측기 (Huginn)": "Azure Inventory Observer (Huginn)",
    "인벤토리 변경 수집기 (Huginn)": "Inventory Delta Collector (Huginn)",
    "온톨로지 그래프 프로젝터 (Muninn)": "Ontology Graph Projector (Muninn)",
    "AKS 관측기 실행기 (Thor/Vidar)": "AKS Observer Executor (Thor/Vidar)",
    "콘솔 운영자 요청·승인 (Var/Odin)": "Console Operator Request/Approval (Var/Odin)",
    "콘솔 감사 기록기 (Saga)": "Console Audit Recorder (Saga)",
    "시스템 조정기 (Odin)": "System Coordinator (Odin)",

    // Categories, object types, rules
    "복구·조치": "Remediation",
    "대응 계획": "Response Plan",
    "원인 분석": "Investigation",
    "보고·감사": "Reporting & Audit",
    "지식·온톨로지": "Knowledge & Ontology",
    "일정 자동화": "Scheduled Automation",
    "운영 조치": "Operations",
    "보조 도구": "Utility Tool",
    "핵심 제어": "Core Control",
    "조정 결정": "Arbitration Decision",
    "운영 이벤트": "Operational Event",
    "변경 기록": "Change Record",
    "구성 편차": "Configuration Drift",
    "예측 결과 검증": "Forecast Outcome",
    "근거 검색 검증": "Retrieval Validation",
    "증거 충돌 기록": "Evidence Conflict",
    "복구 효과 관측": "Recovery Effect Observation",
    "보안 이벤트": "Security Event",
    "조정 요청": "Arbitration Request",
    "변경 영향 계보": "Prospective Lineage",
    "격리 실행 이력": "Action Run",
    "운영자 대화": "Conversation",
    "대화 턴": "Conversation Turn",
    "운영자 선호 설정": "Operator Preference",
    "감사 봉인": "Audit Seal",
    "규칙 생성 요청": "Rule Proposal",
    "규칙 생성 결과": "Rule Evaluation Result",
    "인벤토리 상태 스냅샷": "Inventory Snapshot",
    "운영 문맥 색인": "Context Index",
    "반복 장애 패턴": "Recurring Incident Pattern",
    "규칙 개선 후보": "Rule Candidate",
    "비용 이상 탐지": "Cost Anomaly",
    "복원력 검증 실험": "Chaos Experiment",
    "복원력 지표": "Resilience Metric",
    "리포트 요약": "Report Summary",
    "운영 추적 이슈": "Tracking Issue",
    "AKS 프라이빗 클러스터 기준": "AKS private cluster baseline",
    "스토리지 프라이빗 엔드포인트 필수": "Storage private endpoint required",
    "스토리지 소유자(owner) 태그 필수": "Storage owner tag required",
    "스토리지 비용센터 태그 필수": "Storage cost_center tag required",
    "가상 머신 환경(environment) 태그 필수": "VM environment tag required",
    "가상 머신 관리 ID 할당 필수": "VM Managed Identity required",
    "Key Vault 영구 삭제 보호 활성화": "Key Vault purge protection required",
    "PostgreSQL 고가용성 구성 필수": "PostgreSQL high availability required",
    "리소스 그룹 비용센터 태그 필수": "Resource group cost_center tag required",
    "리소스 그룹 환경 태그 필수": "Resource group environment tag required",
    "리소스 그룹 소유자 태그 필수": "Resource group owner tag required",
    "AKS API 서버가 공용 인터넷에 노출됨": "AKS API server exposed to public internet",
    "프라이빗 엔드포인트가 구성되지 않음": "Private endpoint not configured",
    "영구 삭제 보호(Purge Protection)가 비활성화됨": "Purge Protection disabled",
    "영역 중복 고가용성(Zone-Redundant HA) 미구성": "Zone-Redundant HA not configured",
    "고가용성(HA) 구성이 비활성화됨": "High Availability (HA) disabled",
    "관리 ID(Managed Identity)가 할당되지 않음": "Managed Identity not assigned",
    "필수 소유자(owner) 태그 누락": "Missing required owner tag",
    "필수 비용센터(cost_center) 태그 누락": "Missing required cost_center tag",
    "필수 환경(environment) 태그 누락": "Missing required environment tag",
    "필수 태그 누락": "Missing required tag",

    // Workflows, ActionTypes & Capabilities catalogs (KO -> EN)
    "경보 자동 대응 절차": "Automated Alert Response",
    "경보 수신→조사→완화 제안→담당자 승인→알림까지 일관 대응합니다.":
      "End-to-end alert workflow: ingest → investigate → propose mitigation → human approval → notify.",
    "보안 지표 후속 조치": "Security Posture Follow-up",
    "보안 지표 미달 항목에 대한 추적 이슈를 자동으로 기록합니다.":
      "Automatically creates tracking issues for unmet security posture findings.",
    "AKS 노드풀 확장 제안": "Propose AKS Nodepool Scale-Up",
    "포화 예측된 AKS 노드풀의 안전한 증설 계획을 생성하고 담당자 승인 후 격리 실행 경로로 전달합니다.":
      "Generates a safe scale-up plan for saturated AKS nodepools and routes it through approval to isolated execution.",
    "Key Vault 만료 예외 회수 제안": "Revoke Expired Key Vault Exception",
    "유효 기간이 지난 Key Vault 방화벽 임시 IP 예외를 식별해 회수 승인 요청을 생성합니다.":
      "Identifies expired temporary Key Vault firewall IP exceptions and requests revocation approval.",
    "유휴 디스크 비용 절감 자문": "Idle Disk Cost Advisory",
    "장기 미연결 디스크를 식별해 절감 추정액과 스냅샷 보존 후 정리 제안을 작성합니다.":
      "Identifies long-unattached disks, estimates monthly savings, and drafts a snapshot-backed cleanup proposal.",
    "Redis 지연 이상 감지 및 독립 검증": "Redis Latency Detection & Verification",
    "Redis 응답 지연 급증을 탐지하고 회복 여부를 독립 관측 채널로 검증합니다.":
      "Detects Redis latency spikes and verifies recovery via an independent observation channel.",
    "서비스 재시작": "Restart Service",
    "AKS 파드·App Service·Container App 리비전을 안전하게 재시작합니다.":
      "Safely restarts AKS pods, App Service, or Container App revisions.",
    "인스턴스 · 복제본 확장": "Scale Up Instances / Replicas",
    "부하 대응을 위해 컴퓨트 인스턴스 수를 늘립니다(비용 증가 검토).":
      "Increases compute instance count for load spikes (cost review required).",
    "인스턴스 · 복제본 축소": "Scale Down Instances / Replicas",
    "실시간 상태 점검을 확인한 뒤 컴퓨트 인스턴스 수를 줄입니다.":
      "Reduces compute instances after verifying live health checks.",
    "부하 분산 트래픽 차단(드레인)": "Drain Load-Balancer Traffic",
    "백엔드 서버로의 신규 트래픽을 안전하게 차단하고 복구 가능하게 유지합니다.":
      "Safely drains new traffic from backend servers while keeping rollback ready.",
    "가상머신 시작": "Start Virtual Machine",
    "승인된 일정에 맞춰 Azure 가상머신을 안전하게 시작합니다.":
      "Safely starts Azure VMs according to an approved schedule.",
    "가상머신 할당 해제(중지)": "Deallocate (Stop) Virtual Machine",
    "개발 운영 게이트웨이를 통해 Azure 가상머신을 안전하게 중지합니다.":
      "Safely stops Azure VMs via the dev-ops gateway.",
    "개발 운영 게이트웨이를 통해 중지된 Azure 가상머신을 기동합니다.":
      "Starts stopped Azure VMs via the dev-ops gateway.",
    "주 리소스 장애 전환": "Failover Primary Resource",
    "복제된 SQL·Cosmos DB·스토리지의 주 인스턴스를 보조로 전환합니다.":
      "Fails over replicated SQL, Cosmos DB, or Storage primary to secondary.",
    "쿠버네티스 배포 롤백": "Rollback Kubernetes Deployment",
    "검증된 다이제스트 이미지 버전으로 Kubernetes 배포를 복구합니다.":
      "Rolls back a Kubernetes deployment to a verified digest image version.",
    "캐시 데이터 초기화": "Flush Cache Data",
    "Redis 또는 CDN 캐시를 비웁니다(되돌릴 수 없는 데이터 평면 작업).":
      "Flushes Redis or CDN cache (irreversible data-plane operation).",
    "공용 네트워크 접근 차단": "Disable Public Network Access",
    "스토리지·DB 등의 인증 없는 공용 인터넷 접근을 비활성화합니다.":
      "Disables unauthenticated public internet access on Storage, DBs, etc.",
    "최소 TLS 보안 수준 상향": "Enforce Minimum TLS Version",
    "리소스의 최소 TLS 버전과 HTTPS 전용 설정을 보안 기준 이상으로 높입니다.":
      "Raises minimum TLS version and HTTPS-only enforcement to security baseline.",
    "광범위 네트워크 접근 제한": "Restrict Broad Network Access",
    "인터넷 전체에 열린 SSH/RDP 등 과도한 인바운드 NSG 규칙을 축소합니다.":
      "Restricts overly permissive inbound NSG rules such as internet-exposed SSH/RDP.",
    "네트워크 보안 규칙 등록·수정": "Create / Update NSG Rule",
    "지정 범위의 Azure NSG 규칙을 검토 후 생성하거나 갱신합니다.":
      "Creates or updates a scoped Azure NSG rule after review.",
    "네트워크 보안 규칙 삭제": "Delete NSG Rule",
    "지정된 범위의 Azure NSG 규칙 1건을 검토 후 삭제합니다.":
      "Deletes one scoped Azure NSG rule after review.",
    "쿠버네티스 네트워크 정책 적용": "Apply Kubernetes NetworkPolicy",
    "관측성을 유지하면서 네임스페이스 단위 Kubernetes 네트워크 정책을 적용합니다.":
      "Applies namespace-level Kubernetes NetworkPolicy while preserving observability.",
    "관리 ID 연결": "Assign Managed Identity",
    "컴퓨트 리소스에 시스템 또는 사용자 지정 관리 ID를 안전하게 연결합니다.":
      "Safely assigns system- or user-assigned Managed Identity to compute resources.",
    "최소 권한으로 역할 축소": "Reduce Role to Least Privilege",
    "과도하게 부여된 워크로드 ID 권한을 필요한 최소 권한으로 좁힙니다.":
      "Narrows overly broad workload identity permissions to least privilege.",
    "RBAC 기반 접근 제어 전환": "Migrate to RBAC Access Control",
    "키 보관소·AKS·스토리지를 레거시 키 방식에서 RBAC 권한으로 전환합니다.":
      "Migrates Key Vault, AKS, and Storage from legacy keys to RBAC.",
    "비밀 값 · 인증서 주기 교체": "Rotate Secrets & Certificates",
    "키 보관소의 비밀 값과 인증서를 연관 리소스 영향 점검 후 교체합니다.":
      "Rotates Key Vault secrets and certificates after checking dependent resource impact.",
    "TLS 인증서 교체": "Rotate TLS Certificate",
    "Application Gateway·Front Door·사용자 도메인 인증서를 교체합니다.":
      "Rotates Application Gateway, Front Door, or custom-domain TLS certificates.",
    "저장·전송 데이터 암호화 활성화": "Enable Data Encryption",
    "스토리지·데이터 리소스의 저장 및 전송 구간 암호화를 활성화합니다.":
      "Enables encryption at rest and in transit for storage and data resources.",
    "DB 투명 데이터 암호화 활성화": "Enable DB Transparent Data Encryption",
    "SQL 또는 PostgreSQL 데이터베이스의 투명 데이터 암호화를 켭니다.":
      "Enables Transparent Data Encryption (TDE) on SQL or PostgreSQL databases.",
    "키 보관소 영구 삭제 보호 활성화": "Enable Key Vault Purge Protection",
    "Key Vault에 되돌릴 수 없는 영구 삭제 보호를 켭니다(비가역 검토 필요).":
      "Enables irreversible Purge Protection on Key Vault (irreversible review required).",
    "백업 · 삭제 보호 활성화": "Enable Backup & Delete Protection",
    "데이터 리소스에 백업·시점 복구·일시 삭제·버전 관리를 활성화합니다.":
      "Enables backup, PITR, soft delete, and versioning on data resources.",
    "가용 영역 중복 활성화": "Enable Zone Redundancy",
    "DB·캐시·VMSS·AKS 노드 풀에 다중 가용 영역 복원력을 적용합니다.":
      "Enables multi-zone redundancy on DB, cache, VMSS, and AKS nodepools.",
    "진단 로그 · 메트릭 수집 연결": "Enable Diagnostic Logs & Metrics",
    "대상 리소스의 로그와 메트릭을 중앙 모니터링으로 전송하도록 설정합니다.":
      "Configures target resources to emit diagnostic logs and metrics centrally.",
    "로그 · 백업 보관 기간 조정": "Adjust Log & Backup Retention",
    "로그 작업 영역 및 삭제 보호 보관 기간을 정책 기준에 맞게 조정합니다.":
      "Adjusts Log Analytics and retention periods to meet policy baselines.",
    "리소스 필수 태그 부착": "Apply Required Resource Tags",
    "누락된 소유자·비용 부서·환경 태그를 대상 리소스에 추가합니다.":
      "Adds missing owner, cost-center, and environment tags to target resources.",
    "구독 필수 태그 추가": "Apply Required Subscription Tags",
    "선택한 Azure 구독에 검토된 필수 관리 태그를 부착합니다.":
      "Applies reviewed governance tags to the selected Azure subscription.",
    "Azure Policy 연계 보완": "Azure Policy Remediation",
    "Azure Policy 기본 제공 규칙에 대응하는 표준 보안 보완 절차입니다.":
      "Standard security remediation aligned with built-in Azure Policy rules.",
    "리소스 용량 적정화": "Rightsize Compute Capacity",
    "실제 사용량에 맞춰 컴퓨트 수량이나 SKU를 조정해 비용을 절감합니다.":
      "Rightsizes compute count or SKU to actual usage to reduce cost.",
    "미사용 고아 리소스 정리": "Clean Up Orphaned Resources",
    "미연결 디스크·미할당 공용 IP 등 입증된 유휴 리소스를 안전하게 삭제합니다.":
      "Safely deletes verified idle resources such as unattached disks and unused public IPs.",
    "장애 대응 후속 과제 등록": "Create Incident Follow-up Issue",
    "원인 분석 권고안을 추적 가능한 장애 대응 후속 이슈로 등록합니다.":
      "Logs RCA recommendations as trackable follow-up issues.",
    "보안 개선 후속 이슈 등록": "Create Security Follow-up Issue",
    "미달된 보안 지표에 대한 추적 이슈와 보완 과제를 등록합니다.":
      "Logs tracking issues for unmet security posture findings.",
    "수정 코드 PR 생성": "Open Remediation PR",
    "감지된 운영 결함을 해결하는 Pull Request를 자동으로 제안합니다.":
      "Automatically proposes a Pull Request fixing detected operational defects.",
    "환경 배포 릴리스 PR 요청": "Request Environment Release PR",
    "환경별 배포 릴리스 변경 요청을 승인 절차에 따라 생성합니다.":
      "Creates an environment release PR through the approval workflow.",
    "배포 사전 점검 정책 보완": "Remediate Deployment Preflight Policy",
    "배포 사전 점검에서 차단된 Terraform 계획을 정책 기준에 맞게 보완합니다.":
      "Updates Terraform plans blocked by deployment preflight to comply with policy.",
    "경보 임계치 조정": "Adjust Alert Threshold",
    "지원되는 경보 규칙의 임계치·평가 조건 변경안을 제안합니다.":
      "Proposes threshold and evaluation changes for supported alert rules.",
    "경보 수신 대상 변경": "Update Alert Recipients",
    "기존 경보 규칙의 알림 전달 대상과 채널 변경을 제안합니다.":
      "Proposes recipient and notification channel updates for existing alerts.",
    "경보 알림 시간대 설정": "Configure Alert Quiet Hours",
    "기존 경보 처리 규칙에 제한된 알림 허용·억제 시간대를 제안합니다.":
      "Proposes bounded allow/suppress windows on existing alert processing rules.",
    "경보 설정 원복 제안": "Propose Alert Config Rollback",
    "이전 승인 계획에서 바뀐 경보 설정만 조건부로 되돌리도록 제안합니다.":
      "Conditionally proposes reverting only alert settings changed in a prior approved plan.",
    "작업 모드 운영자 승격": "Promote Action Mode",
    "책임자가 서명한 승인으로 작업 실행 모드를 단계적으로 승격합니다.":
      "Stepwise promotion of action execution mode via signed owner approval.",
    "작업 유형 운영 승격": "Promote Action Type",
    "검증된 승격 증적을 바탕으로 작업 유형의 실행 모드를 전환합니다.":
      "Transitions action-type execution mode based on verified promotion evidence.",
    "검증 조회 바인딩 승격": "Promote Verified Read Binding",
    "독립 검증을 통과한 타입별 조회 연결을 운영에 승격합니다.":
      "Promotes typed read bindings that passed independent verification.",
    "영향 예측 모델 승격": "Promote Impact Forecast Model",
    "소유자 승인을 거친 그래프 영향 모델을 운영에 반영합니다.":
      "Promotes an owner-approved graph impact model to operations.",
    "운영자 역할 권한 부여": "Grant Operator Role",
    "소유자 승인을 거쳐 지정된 운영 역할 그룹에 사용자를 추가합니다.":
      "Adds a user to a designated operator role group with owner approval.",
    "운영자 역할 권한 회수": "Revoke Operator Role",
    "지정된 운영 역할 그룹에서 사용자 권한 제거를 요청합니다.":
      "Requests removal of a user from a designated operator role group.",
    "위험 허용 상한 임시 조정": "Adjust Risk Tolerance Cap",
    "지정된 대상의 위험 게이트 상한을 운영자 승인으로 조정합니다.":
      "Adjusts risk-gate ceiling for a scoped target with operator approval.",
    "규칙 예외 한시 허용": "Grant Temporary Rule Exemption",
    "특정 리소스 그룹에 기한이 정해진 규칙 예외를 검토 후 부여합니다.":
      "Grants a time-bounded rule exemption to a resource group after review.",
    "만료 예외 규칙 재적용": "Reapply Expired Rule Exemption",
    "한시 예외 기간이 끝난 규칙 할당을 원래대로 복구 적용합니다.":
      "Restores original rule enforcement after a temporary exemption expires.",
    "운영 규칙 적용 종료": "Retire Operational Rule",
    "검토된 변경 절차를 거쳐 더 이상 쓰지 않는 규칙을 비활성화합니다.":
      "Deactivates an obsolete operational rule through reviewed change control.",
    "검증 추론 모델 경로 전환": "Switch Verifier Model Route",
    "추론 기본 경로를 사전 검증된 보조 모델 경로로 안전하게 전환합니다.":
      "Safely switches default reasoning route to a pre-verified fallback model.",
    "복원력 카오스 실험 실행": "Run Resilience Chaos Experiment",
    "통제된 장애 주입 환경에서 등록된 카오스 시나리오를 실행합니다.":
      "Runs a registered chaos scenario in a controlled fault-injection environment.",
    "외부 장애 티켓 생성": "Create External Incident Ticket",
    "연동된 외부 장애 관리 도구에 티켓을 생성하고 기록을 연결합니다.":
      "Creates and links a ticket in an integrated external incident tool.",
    "외부 장애 티켓 상태 갱신": "Update External Incident Ticket",
    "PagerDuty·ServiceNow 티켓의 인지·해결·메모를 연동 갱신합니다.":
      "Syncs ack, resolution, and notes to PagerDuty or ServiceNow tickets.",
    "표준 운영 온톨로지 스냅샷 조회": "Read Canonical Ontology Snapshot",
    "구독 내 리소스 관계와 신선도 메타데이터를 표준 운영 온톨로지 형식으로 조회합니다.":
      "Reads subscription resource relationships and freshness metadata in canonical ontology format.",
    "WAF 진단 로그 정책 점검": "WAF Diagnostic Log Policy Check",
    "WAF 차단 규칙과 진단 로그 정합성을 분석합니다. 현재 진단 로그 커넥터가 연결되지 않았습니다.":
      "Analyzes WAF block rules and diagnostic logs. Diagnostic log connector is not connected yet.",
    "리소스 심층 진단 실행": "Run Deep Resource Diagnostics",
    "리소스 분석기와 검증된 Python·Shell 진단 스크립트로 원인을 점검합니다.":
      "Diagnoses root causes using resource analyzers and verified Python/Shell scripts.",
    "범위 제한 Kusto 조회 생성": "Generate Scoped Kusto Query",
    "신뢰된 KQL 템플릿과 명시적 범위 제한으로 메트릭을 조회합니다.":
      "Queries metrics using trusted KQL templates and explicit scope limits.",
    "단일 작업 영역 범위에서 검증된 KQL 쿼리로 로그를 조회합니다.":
      "Queries logs in a single workspace using verified KQL.",
    "분산 요청 추적 조회": "Query Distributed Traces",
    "요청과 의존성 호출 구간을 타입화된 원인 분석 스팬으로 투영합니다.":
      "Projects request and dependency spans into typed RCA traces.",
    "Azure 활동 변경 이력 조회": "Query Azure Activity Changes",
    "관리 작업 변경과 배포 기록을 조회하고 장애 시점과 대조합니다.":
      "Queries control-plane changes and deployments against incident timelines.",
    "애플리케이션 의존성 지도 구성": "Build Application Dependency Map",
    "리소스 간 연결 관계와 장애 전파 경로를 토폴로지로 투영합니다.":
      "Projects resource links and fault propagation paths into a topology map.",
    "SLO 오류 예산 측정": "Measure SLO Error Budget",
    "다중 시간창 소진율을 계산하고 임계 초과 시 경보를 발행합니다.":
      "Computes multi-window burn rates and alerts on threshold breaches.",
    "DORA 배포 성과 지표 측정": "Measure DORA Metrics",
    "배포 빈도·리드 타임·변경 실패율·복구 시간을 자동 산출합니다.":
      "Computes deployment frequency, lead time, change failure rate, and MTTR.",
    "검증된 Azure 읽기 명령 실행": "Run Verified Azure Read CLI",
    "신뢰된 구독 범위에서 등록된 읽기 전용 Azure CLI 명령만 실행합니다.":
      "Runs only registered read-only Azure CLI commands within trusted scopes.",
    "Azure DevOps 변경 이력 조회": "Query Azure DevOps Changes",
    "정규화된 Azure DevOps 배포·변경 근거를 읽어 원인 분석에 반영합니다.":
      "Reads normalized Azure DevOps deployment and change evidence for RCA.",
    "교차 원천 증거 상관 분석": "Correlate Cross-Source Evidence",
    "인벤토리·텔레메트리·변경 이력·감사·지식 문서를 교차 연결합니다.":
      "Correlates inventory, telemetry, change history, audit, and knowledge docs.",
    "역할이 고정된 15개 에이전트와 검증된 도구가 이벤트 통로로 협업합니다.":
      "15 fixed-role agents and verified tools collaborate via the event bus.",
    "전담 에이전트 자동 배정": "Auto-Route to Dedicated Agent",
    "대상 객체 유형에 따라 책임이 고정된 전담 에이전트로 작업을 배정합니다.":
      "Routes tasks to the dedicated agent owning the target object type.",
    "범위 제한 하위 탐색 위임": "Delegate Scoped Sub-Exploration",
    "축소된 읽기 전용 권한으로 1단계 심층 탐색 작업을 위임합니다.":
      "Delegates single-hop deep exploration with reduced read-only scope.",
    "독립 진단 병렬 실행": "Run Concurrent Isolated Diagnostics",
    "제한된 동시성으로 여러 진단 분석기와 격리 워커를 병렬 실행합니다.":
      "Runs multiple diagnostic analyzers and isolated workers concurrently with bounded concurrency.",
    "검증된 Python 작업 실행": "Run Verified Python Task",
    "다중 파일 아티팩트를 사전 검증한 뒤 격리 환경에서 실행 계획합니다.":
      "Preflights multi-file artifacts and plans isolated execution.",
    "검증된 Shell 작업 실행": "Run Verified Shell Task",
    "Shell 스크립트를 검증하고 등록된 격리 샌드박스에서만 실행합니다.":
      "Validates Shell scripts and executes only in registered sandboxes.",
    "관리 VM Python 진단 실행": "Run Managed VM Python Diagnostics",
    "검증된 Python 진단 아티팩트를 관리 대상 Linux VM에서 안전하게 실행합니다.":
      "Safely runs verified Python diagnostics on managed Linux VMs.",
    "장기 심층 조사 이어서 수행": "Resume Deep Investigation",
    "취소·완료 관리가 가능한 백그라운드 조사 상태를 지속 보존합니다.":
      "Maintains persistent cancellable background investigation state.",
    "거버넌스 HTTP 도구 호출": "Governed HTTP Tool Call",
    "서버가 통제하는 등록된 MCP·웹훅·도구 어댑터를 안전하게 호출합니다.":
      "Safely invokes server-governed registered MCP, webhook, and tool adapters.",
    "운영 제어 플레인 자가 진단": "Control-Plane Self-Diagnostics",
    "FDAI 자체 운영 이상을 진단하고 수정 방안을 제안합니다.":
      "Diagnoses FDAI control-plane anomalies and proposes remediations.",
    "리소스 심층 조사 실행": "Run Deep Resource Investigation",
    "대상 리소스의 읽기 전용 심층 조사를 수행하고 타임라인을 저장합니다.":
      "Runs read-only deep investigation on a target resource and saves its timeline.",
    "교차 리소스 원인 분석": "Cross-Resource RCA",
    "요청 즉시 연관 리소스를 조사해 원인 분석과 우선순위 권고안을 도출합니다.":
      "Investigates related resources on demand to derive RCA and prioritized recommendations.",
    "원인 분석 종합 보고서 작성": "Generate Comprehensive RCA Report",
    "타임라인·상관 분석·우선순위 권고안을 제한 시간 내에 보고서로 정리합니다.":
      "Compiles timeline, correlation, and prioritized recommendations within a time budget.",
    "장애 대응 계획 작성": "Author Incident Response Plan",
    "우선순위·영향 범위·롤백 조건을 포함한 운영 계획을 작성합니다.":
      "Creates an operational plan with priority, blast radius, and rollback criteria.",
    "장애 대응 계획 조건 필터링": "Filter Response Plan Conditions",
    "이벤트 트리거·담당자 연결·활성 워크플로 조건을 정밀 매칭합니다.":
      "Matches event triggers, steward bindings, and active workflow conditions.",
    "과거 유사 장애 패턴 재활용": "Reuse Similar Incident Patterns",
    "해결된 유사 장애 사례를 검색해 현재 상황에 맞게 재검증합니다.":
      "Retrieves resolved similar incidents and revalidates them for current context.",
    "부하 포화 예측 신호에 따라 선제적 용량 확장을 제안합니다.":
      "Proposes proactive capacity expansion from saturation forecast signals.",
    "위험도 기반 담당자 승인 강제": "Enforce Risk-Based Human Approval",
    "결정론 정책·위험도·권한·승인 게이트를 통과해야만 변경을 허용합니다.":
      "Permits mutations only after passing deterministic policy, risk, RBAC, and approval gates.",
    "검토 · 자율 실행 모드 판정": "Determine Autonomy Execution Mode",
    "승격 상태·정책·위험도·증거·권한에 따라 자율 수준을 결정합니다.":
      "Determines autonomy level from promotion status, policy, risk, evidence, and authority.",
    "거버넌스 Azure 변경 적용": "Apply Governed Azure Mutation",
    "사전 검증·잠금·롤백·승인이 포함된 등록 작업으로만 Azure를 변경합니다.":
      "Mutates Azure only via registered actions with dry-run, lock, rollback, and approval.",
    "거버넌스 쿠버네티스 작업": "Governed Kubernetes Operations",
    "등록된 kubectl 진단과 승격된 안전 조치만 제한적으로 수행합니다.":
      "Runs only registered kubectl diagnostics and promoted safe actions.",
    "실시간 헬스 점검과 위험 평가를 거쳐 안전하게 축소합니다.":
      "Safely scales down after live health checks and risk assessment.",
    "영향 범위를 먼저 계산한 뒤 승인된 서비스만 재시작합니다.":
      "Computes blast radius first and restarts only approved services.",
    "복제된 리소스의 장애 전환 절차와 복구 시간을 검증합니다.":
      "Validates failover procedures and recovery time for replicated resources.",
    "거버넌스 자동화 워크플로 작성": "Author Governed Workflow",
    "버전 관리되는 워크플로 정의를 검증하고 표준 경로로 실행합니다.":
      "Validates versioned workflow definitions and runs them on the standard path.",
    "경보 임계치·평가 조건 변경을 사전 검토하고 안전하게 제안합니다.":
      "Preflights and safely proposes alert threshold and evaluation changes.",
    "경보 알림 억제·허용 시간대 변경을 검토 후 적용합니다.":
      "Reviews and applies alert allow/suppress time-window changes.",
    "경보가 전달되는 담당자·채널 라우팅 규칙을 검토합니다.":
      "Reviews alert recipient and channel routing rules.",
    "격리된 테스트 환경에서 이상 감지·대응 흐름을 검증합니다.":
      "Validates detection and response flows in an isolated test environment.",
    "불변 운영 감사 증적 기록": "Record Immutable Audit Evidence",
    "모든 종료 판단과 결과를 해시 사슬 변경 불가 운영 이력에 기록합니다.":
      "Records every terminal decision and outcome in a hash-chained immutable ledger.",
    "운영 보고서 PDF 생성": "Generate Operations PDF Report",
    "복원력 요약·비용 보고서·변경 감사 자료를 PDF 문서로 출력합니다.":
      "Exports resilience summaries, cost reports, and change audits as PDF.",
    "차트 · 대시보드 시각화 생성": "Generate Charts & Visualizations",
    "시계열·히트맵·흐름·신뢰도 지표를 선언형 차트로 렌더링합니다.":
      "Renders time-series, heatmap, flow, and confidence metrics declaratively.",
    "인쇄용 PDF 보고서 생성": "Generate Print-Ready PDF Report",
    "운영·감사 보고서를 인쇄 품질의 PDF 문서로 생성합니다.":
      "Produces print-quality PDF operations and audit reports.",
    "변경 요약 보고서 발행": "Publish Change Summary Report",
    "지정 기간 동안 리소스 그룹에서 발생한 변경 내역을 요약 발행합니다.":
      "Publishes a summary of resource-group changes over a specified window.",
    "검증 근거 링크 생성": "Generate Evidence Deep Links",
    "임의 코드 실행 없이 안전한 출처·증거 참조 링크를 제공합니다.":
      "Provides safe provenance and evidence links without arbitrary code execution.",
    "이메일 보고서 발송": "Send Email Report",
    "정기 운영 보고서와 이해관계자 브리핑을 이메일로 발송합니다.":
      "Emails scheduled operations reports and stakeholder briefings.",
    "Microsoft Teams 상황 공유": "Share Update in Microsoft Teams",
    "서명된 상황 요약 카드와 스레드 답글로 운영 팀에 공유합니다.":
      "Shares signed status summary cards and thread replies with ops teams.",
    "GitHub 운영 읽기 · PR 연동": "GitHub Ops Read & PR Integration",
    "배포 변경을 읽고 거버넌스 절차에 따라 이슈·PR·워크플로를 연동합니다.":
      "Reads deployment changes and integrates issues, PRs, and workflows under governance.",
    "승인 절차를 거쳐 대상 환경의 배포 릴리스 PR을 생성합니다.":
      "Creates target-environment release PRs through the approval flow.",
    "온콜 당직자 자동 조회": "Lookup On-Call Responder",
    "교대 일정에 맞는 에스컬레이션 담당자와 안전한 폴백 대상을 확인합니다.":
      "Looks up current on-call escalation responders and safe fallback targets.",
    "영구 운영 지식 그래프 구축": "Build Persistent Knowledge Graph",
    "리소스 객체와 연결 관계를 PostgreSQL 지식 그래프로 지속 관리합니다.":
      "Maintains resource objects and relationships in the PostgreSQL knowledge graph.",
    "운영 런북 · 절차서 검색": "Search Runbooks & SOPs",
    "런북, 아키텍처 가이드, 운영 절차서를 색인해 근거와 함께 검색합니다.":
      "Indexes and searches runbooks, architecture guides, and SOPs with citations.",
    "장애 대응 가이드 검색": "Search Incident Guides",
    "승인된 위키와 운영 문서를 지식 파이프라인으로 수집해 검색합니다.":
      "Ingests and searches approved wikis and operations docs.",
    "동일 리소스 근거 우선 검색": "Prioritize Same-Resource Evidence",
    "현재 보고 있는 리소스의 기억·패턴·과거 장애를 최우선으로 찾습니다.":
      "Prioritizes memories, patterns, and past incidents for the currently inspected resource.",
    "확인된 운영 사실 기억 저장": "Store Confirmed Operational Facts",
    "출처와 만료 기한을 포함해 담당자가 확인한 운영 사실을 저장합니다.":
      "Stores human-confirmed operational facts with provenance and expiry.",
    "완료 작업 사후 학습 제안": "Post-Run Learning Proposals",
    "사용자 동의 절차를 거쳐 완료된 작업에서 개선 제안을 도출합니다.":
      "Derives improvement proposals from completed runs with user consent.",
    "운영 문서 · 코드 저장소 등록": "Register Docs & Code Repositories",
    "런북 문서와 코드 저장소를 연결해 분석 근거로 활용합니다.":
      "Connects runbooks and code repositories as analysis evidence.",
    "MCP 외부 도구 연동": "MCP External Tool Integration",
    "카탈로그와 정책 통제 아래 외부 MCP 도구를 탐색·연결합니다.":
      "Discovers and connects external MCP tools under catalog and policy governance.",
    "IAM 역할 · 접근 권한 확인": "Inspect IAM Roles & Access",
    "리소스 구성과 의존성 경계의 아키텍처 위험을 점검합니다.":
      "Inspects architecture risks across resource configs and dependency boundaries.",
    "정기 모니터링 작업 예약": "Schedule Recurring Monitoring",
    "제어 루프로 주기적 점검을 재진입시키는 예약 작업을 생성합니다.":
      "Creates scheduled jobs that re-enter the control loop for periodic checks.",
    "예약 GPU Python 진단 작업": "Scheduled GPU Python Diagnostics",
    "검증된 Python 분석 스크립트를 격리 환경에서 예약 실행합니다.":
      "Runs verified Python analysis scripts on a schedule in isolation.",
    "정기 오류 분류 점검": "Scheduled Error Triage",
    "주기적으로 최근 오류 로그와 이상 징후를 모아 분류합니다.":
      "Periodically gathers and triages recent error logs and anomalies.",
    "예약 실행 이력 점검": "Inspect Scheduled Run History",
    "중복 방지 실행 기록과 제한된 최근 수행 이력을 투명하게 제공합니다.":
      "Provides transparent deduplicated run history and bounded recent executions.",
    "예약 작업 수명주기 관리": "Manage Scheduled Job Lifecycle",
    "예약 작업 생성·일시정지·재개·수정·즉시 실행·취소를 통합 관리합니다.":
      "Manages creation, pause, resume, edit, run-now, and cancellation of scheduled jobs.",
    "유사 장애로 사전 시험한 게이트 기반 대응 계획을 작성합니다.":
      "Creates gated response plans pre-tested against similar incidents.",

    // Sample skills & trajectory stories
    "Azure AKS 클러스터·노드풀 CPU/메모리 시계열 메트릭을 읽기 전용으로 조회합니다.":
      "Reads Azure AKS cluster and nodepool CPU/memory time-series metrics (read-only).",
    "구독 내 리소스 온톨로지 스냅샷과 수집 신선도를 조회하여 근거를 제공합니다.":
      "Queries subscription ontology snapshots and ingestion freshness for grounding.",
    "AKS 노드풀 확장 제안 페이로드와 사전 검증(Dry-Run) 계획 초안을 생성합니다. 직접 실행하지 않습니다.":
      "Generates an AKS nodepool scale-up proposal and dry-run plan draft. Does not execute directly.",
    "미연결 디스크와 저사용 SKU 비용 이상을 분석하고 월간 절감 추정치를 산출합니다.":
      "Analyzes unattached disks and underutilized SKUs to estimate monthly savings.",
    "WAF 정책 차단 로그와 임시 예외 만료 현황을 진단합니다. 필수 커넥터 도구 연결이 필요합니다.":
      "Diagnoses WAF block logs and temporary exception expirations. Requires connector tool binding.",
    "격리된 개발 테스트 범위 전용 장애 주입 프로브입니다. 운영 환경에서는 비활성 잠금됩니다.":
      "Fault-injection probe for isolated dev test scope only. Locked disabled in production.",
    "prod-core-kr 구독 AKS·PostgreSQL 메트릭 및 활동 로그 정규화 수집":
      "Normalizing AKS & PostgreSQL metrics and activity logs for prod-core-kr",
    "prod-aks-02 CPU 급증 및 pg-orders-kr 연결 풀 92% 이상 신호 상관 분석":
      "Correlating prod-aks-02 CPU spike and pg-orders-kr 92% connection pool saturation",
    "INC-2026-441 고위험(A3) 판정 및 kv-prod-kr 예외 만료 규칙 대조":
      "Evaluating INC-2026-441 high-risk (A3) and matching kv-prod-kr exception expiry rule",
    "HIL-8841 (pg-orders-kr 연결 풀 증설) 담당자 승인 확인 대기 중재":
      "Mediating human approval for HIL-8841 (pg-orders-kr connection pool scale-up)",
    "HIL-8841 승인 대기 · 7대 안전장치(드라이런·잠금·롤백) 충족 전 잠금 유지":
      "Awaiting HIL-8841 approval · Locked until all 7 safeguards pass",
    "kr-central-redis 지연 회복 독립 관측 완료 · 롤백 기준선 상시 감시":
      "Independent verification of kr-central-redis latency recovery complete · Watching rollback baseline",
    "운영자 한국어/영어 질의 의도 구조화 및 근거 기반 답변 서술":
      "Structuring operator KO/EN query intent and composing evidence-grounded answers",
    "SHA-256 해시 사슬 원장 #86641 무결성 봉인 및 추가 전용 감사 기록":
      "Sealing SHA-256 hash-chain ledger #86641 and append-only audit recording",
    "규칙 카탈로그·Rego 정책 버전 정합성 감시 및 Forseti 근거 제공":
      "Monitoring rule catalog & Rego policy integrity and supplying evidence to Forseti",
    "온톨로지 상태 스냅샷 99.2% 신선도 유지 및 과거 인시던트 컨텍스트 공급":
      "Maintaining 99.2% ontology snapshot freshness and supplying past incident context",
    "운영 이력 기반 야간 회고 배치 대기 · Mimir 규칙 개선 후보 초안 생성":
      "Queued for nightly retrospective batch · Drafting Mimir rule improvement candidates",
    "미사용 디스크·유휴 SKU 탐지 및 월간 $4,820 절감 근거 자문":
      "Detecting unused disks & idle SKUs with $4,820/mo savings advisory",
    "prod-aks-02 CPU +5분 포화 예측(EWMA + 14일 주기) 자문 발행 중":
      "Publishing prod-aks-02 CPU +5m saturation forecast (EWMA + 14d cycle)",
    "데이터 없음 (미수집): 전용 테스트 범위 외부에서는 대기·비활성 유지":
      "No data (uncollected): stays idle/disabled outside dedicated test scope",
    "prod-aks-02 CPU 포화 사전 대응": "Proactive prod-aks-02 CPU Saturation Response",
    "kv-prod-kr 임시 IP 예외 만료 검토": "Review Expired kv-prod-kr Temporary IP Exception",
    "kr-central-redis 지연 회복 독립 검증": "Independent Verification of kr-central-redis Latency Recovery",
    "월간 유휴 디스크 비용 이상 자문": "Monthly Idle Disk Cost Anomaly Advisory",
    "노드풀 CPU 92.4% 급증 메트릭 이벤트 정규화 후 버스 발행":
      "Normalized 92.4% nodepool CPU spike metric and published to event bus",
    "단기 스파이크 및 pg-orders-kr 연결 풀 포화 상관 이상 탐지":
      "Detected correlated anomaly: short CPU spike and pg-orders-kr pool saturation",
    "EWMA + 14일 주기 모델 기준 +5분 내 노드풀 98% 포화 예측 자문":
      "Forecasted 98% nodepool saturation within +5m (EWMA + 14d cycle)",
    "영향 반경 1개 초과로 자동 실행 차단, 담당자 승인 판정 발행":
      "Blocked auto-execution (blast radius > 1); issued human approval verdict",
    "승인자≠실행자 검증 후 HIL-8841 등록 (15분 무응답 시 자동 거부)":
      "Registered HIL-8841 after Approver≠Executor check (auto-deny after 15m silence)",
    "상관 작업 중간 상태 해시 사슬 원장 기록 완료":
      "Recorded intermediate correlation state in hash-chained audit ledger",
    "임시 허용 IP 2건 만료 시점 경과 감지": "Detected 2 expired temporary allowed IPs",
    "Key Vault 네트워크 격리 기준 규칙(sec-kv-04) 근거 연결":
      "Grounded with Key Vault network isolation rule (sec-kv-04)",
    "만료 예외 제거를 위한 담당자 승인 판정(A3) 발행":
      "Issued A3 human approval verdict to remove expired exceptions",
    "보안 운영팀 승인 카드 생성 및 Bragi 알림 연동":
      "Created SecOps approval card and linked Bragi notification",
    "p99 응답 지연 142ms → 4.2ms 정상 범위 복귀 관측":
      "Observed p99 latency recover from 142ms → 4.2ms",
    "별도 관측 채널에서 3연속 정상 헬스 체크 검증 완료":
      "Verified 3 consecutive healthy checks via independent observation channel",
    "회복 검증 증적 원장 해시 사슬 최종 봉인":
      "Sealed final recovery verification evidence in hash-chain ledger",
    "Saga 변경 불가 운영 이력 #86641 연속성 검증 완료":
      "Verified continuity of Saga immutable audit ledger #86641",
    "미연결 관리 디스크 14개 인벤토리 스냅샷 색인 완료":
      "Indexed inventory snapshot of 14 unattached managed disks",
    "유휴 디스크 및 과할당 SKU 월간 $4,820 절감 근거 자문 발행":
      "Published $4,820/mo savings advisory for idle disks and over-provisioned SKUs",
    "운영자용 비용 절감 근거 브리핑 생성": "Generated cost-savings evidence briefing for operators",
    "운영자 설정 변경에 대한 Saga 감사 원장 기록":
      "Saga audit ledger record for operator settings change",
    "정규화 완료": "Normalized",
    "정책 대조 완료": "Policy matched",
    "회수 승인 요청": "Revocation approval requested",
    "지연 정상화": "Latency normalized",
    "스냅샷 갱신": "Snapshot refreshed",
    "자문 관측 중": "Advisory observed",
    "담당자 에스컬레이션": "Escalated to steward",
    "용량 자동화 승격 권고": "Capacity automation promotion advisory",
    "복구 대기": "Awaiting recovery",
    "응답 사후 검토": "Post-response review",
    "정책 활성화 요청": "Policy activation request",
    "규칙 준수 확인": "Rule compliant",
    "+5분 포화 예측": "+5m saturation forecast",
    "$4,820 절감 자문": "$4,820 savings advisory",
    "HIL-8841 대기": "HIL-8841 pending",
    "HIL-8839 대기": "HIL-8839 pending",
    "원장 #86639 봉인": "Ledger #86639 sealed",
    "원장 #86641 봉인": "Ledger #86641 sealed",
    "Thor · 잠금": "Thor · Locked",
    "Var · HIL-8841 대기": "Var · HIL-8841 pending",
    "Var · HIL-8839 대기": "Var · HIL-8839 pending",
    "Saga · 중간 봉인": "Saga · Mid-seal",
    "Saga · #86639 봉인": "Saga · #86639 sealed",
    "Saga · 기록": "Saga · Recorded",
    "Forseti · 회수 권고": "Forseti · Revocation advised",
    "Forseti · 자문 채택": "Forseti · Advisory adopted",
    "Heimdall · 회복 감지": "Heimdall · Recovery detected",
    "Vidar · 독립 검증": "Vidar · Independent check",
    "Vidar 기준 kr-central-redis 자동 회복 관측 확인":
      "Confirmed kr-central-redis auto-recovery via Vidar observation",
    "Odin · 종결 조정": "Odin · Closure coordinated",
    "Muninn · 스냅샷": "Muninn · Snapshot",
    "Njord · 비용 분석": "Njord · Cost analysis",
    "사용자 검토 대기": "Awaiting user review",
    "pg-orders-kr 연결 풀 증설 승인 요청 (만료 12분 전)":
      "Approval request for pg-orders-kr pool expansion (expires in 12m)",

    // Additional UI labels, drawers, tooltips, toasts
    "권고 · 수행 조치": "Recommended / Executed Actions",
    "담당자 · 단독 담당 위험 점검": "Stewards · Single-Point Risk Check",
    "담당자: 미측정 · 클릭하여 계약 확인": "Steward: Not measured · Click to inspect contract",
    "대상 미지정": "Unspecified target",
    "보안 정책": "Security Policy",
    "수행 · 제안 조치": "Executed / Proposed Actions",
    "승인 요청 대기열 보기": "View Approval Queue",
    "실선: 보고 연결 · 주황 점선: 활성 인시던트(INC-2026-441) 협력 · 점선 테두리: 상태 미확인 (Sample)":
      "Solid: reporting line · Amber dashed: active incident (INC-2026-441) collaboration · Dashed border: unconfirmed (Sample)",
    "실행 · 복구": "Execution & Recovery",
    "에이전트 메시지": "Agent Message",
    "에이전트끼리 직접 호출하지 않고 검증된 중앙 이벤트 통로로만 협력합니다.":
      "Agents never invoke each other directly; they collaborate only via the verified central event bus.",
    "역할 · 3개 분기 협력 구조 보기": "View Roles & 3-Branch Collaboration",
    "예외 만료 감지": "Exception expiry detected",
    "예제 장애 대응 중 중앙 이벤트 통로로 작업을 넘기는 경로입니다.":
      "Event-bus handoff path during the sample incident response.",
    "예제 장애 협업": "Sample incident collaboration",
    "온톨로지 담당 영역 보기": "View Ontology Owned Scope",
    "운영 이력 증적 보기": "View Audit Ledger Evidence",
    "위험 평가": "Risk Evaluation",
    "이 브라우저에서는 클립보드에 접근할 수 없습니다. 코드를 선택해 직접 복사하세요.":
      "Clipboard access is unavailable in this browser. Select and copy the code manually.",
    "인계 준비 완료": "Ready for handover",
    "자동 복구·롤백": "Auto Recovery & Rollback",
    "자세히 보기": "View details",
    "작업 이력 보기 →": "View Activity →",
    "중앙 이벤트 통로": "Central Event Bus",
    "직속 스태프": "Direct Staff",
    "채팅 입력창을 열 수 없습니다. 콘솔의 채팅 연결 상태를 확인하세요.":
      "Cannot open chat input. Check the console chat connection status.",
    "채팅에 질문 초안을 열었습니다. 내용을 확인한 뒤 전송하세요.":
      "Opened a draft question in chat. Review and send it.",
    "효과 · 서명 검증": "Effect & Signature Verification",
    "역할군: 전체": "Role Group: All",
    "관측": "Observe",
    "추론": "Reason",
    "안전": "Safety",
    "실행": "Execute",
    "감사": "Audit",
    "권한 경계 · 담당 ActionType 요약": "Authority Boundary & ActionType Summary",
    "실행 권한 (격리 실행)": "Execution (Isolated)",
    "승인 게이트 (HIL 중재)": "Approval Gate (HIL)",
    "승인 · 정책 게이트": "Policy & Approval Gate",
    "읽기 전용 (관측 · 추론 · 감사)": "Read-Only (Observe · Reason · Audit)",
    "등록된 전용 ActionType 없음 (읽기·조정 전용)": "No dedicated ActionTypes (read/coordination only)",
    "미배정": "Unassigned",
    "만료 임박": "Expiring Soon",
    "상태: 전체": "Status: All",
    "완료 · 정상": "Completed · OK",
    "승인 대기 · 검토": "Pending Approval · Review",
    "주의 · 차단": "Attention · Blocked",
    "복사": "Copy",
    "추적 열기 →": "Open Trace →",
    "위험등급 (A0~A4)": "Risk Tier (A0–A4)",
    "위험등급": "Risk Tier",
    "A0 읽기": "A0 Read",
    "A1 저위험": "A1 Low",
    "A2 제안": "A2 Propose",
    "A3 고위험": "A3 High",
    "A4 차단": "A4 Denied",
    "승급 상태": "Promotion State",
    "승격 게이트 →": "Promotion Gates →",
    "전문 펼치기": "Expand full message",
    "접기": "Collapse",
    "전체 펼치기": "Expand All",
    "전체 접기": "Collapse All",
    "활성": "Active",
    "스펙 JSON 복사": "Copy Spec JSON",
    "역할 매트릭스 CSV": "Role Matrix CSV",
    "미배정 담당자만": "Unassigned Stewards Only",
    "에스컬레이션 요약 복사": "Copy Escalation Summary",
    "스키마 · 권한 JSON 복사": "Copy Schema & Permissions JSON",
    "다시 시도": "Retry",
    "추적 ID": "Trace ID",
    "보기 저장": "Save View",
    "저장됨 ✓": "Saved ✓",
    "미완료만 보기": "Incomplete Only",
    "마크다운 요약 복사": "Copy Markdown Summary",
    "기능 요약 마크다운 복사": "Copy Capability Markdown",
    "미완료 체크리스트 항목이 없습니다 (모두 완료).": "No incomplete checklist items (all done).",
    "편대 JSONL": "Fleet JSONL",
    "편대 브리핑": "Fleet Briefing",
    "책임 매트릭스 JSONL": "Responsibility Matrix JSONL",
    "JSONL 내보내기": "Export JSONL",
    "도구 JSONL": "Skills JSONL",
    "기능 JSONL": "Capabilities JSONL",
    "위험등급 집계 중": "Aggregating risk tiers",
    "위험등급 미측정": "Risk tiers not measured",
    "메모장에 스냅샷 추가": "Add Snapshot to Scratchpad",
    "스냅샷 추가 ✓": "Snapshot Added ✓",
    "집중 모드": "Focus Mode",
    "인쇄": "Print",
    "교대 핸드오버 패키지 (.md)": "Shift Handover Package (.md)",
    "다운로드 ✓": "Downloaded ✓",
    "새 토론 발언으로 이동": "Jump to new deliberation message",
    "체크리스트 추가": "Add to Checklist",
    "체크리스트 추가 ✓": "Added to Checklist ✓",
    "책임 점검 체크리스트 추가": "Add Stewardship Check",
    "미배정 일괄 체크리스트 추가": "Add Unassigned to Checklist",
    "고위험 점검 체크리스트 추가": "Add Risk Review Check",
    "승급 검토 체크리스트 추가": "Add Promotion Review Check",
    "후속 조치 체크리스트 추가": "Add Follow-up Check",
  };

  const DAY_EN = { "월": "Mon", "화": "Tue", "수": "Wed", "목": "Thu", "금": "Fri", "토": "Sat", "일": "Sun" };
  const MONTH_EN = ["", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  function fmtEnMonthDay(m, d) {
    const mon = MONTH_EN[Number(m)] || `M${m}`;
    return `${mon} ${Number(d)}`;
  }

  function translateOwnsList(raw) {
    let s = String(raw || "").trim();
    let suffix = "";
    const moreMatch = s.match(/^(.*?)\s+외\s+(\d+)(?:종|개)$/);
    if (moreMatch) {
      s = moreMatch[1].trim();
      suffix = ` +${moreMatch[2]} more`;
    }
    const items = s
      .split(/\s*,\s*/)
      .filter(Boolean)
      .map((part) => tr(part));
    return items.join(", ") + suffix;
  }

  const AGENTS_RULES = [
    // Rust API (src/repos/agents.rs & src/domains/agents.rs)
    [/^최근 7일 활동 (\d[\d,]*)건$/, (_, n) => `${n} events in last 7d`],
    [/^Azure 인벤토리 고속 동기화 완료 \(([^,]+), 관측 (\d[\d,]*)건 \/ 누적 (\d[\d,]*)건\)$/,
      (_, lane, obs, tot) => `Azure inventory fast sync completed (${tr(lane)}, observed ${obs} / total ${tot})`],
    [/^OPA 규칙 전수 평가 완료 \(리소스 (\d[\d,]*)건 스캔 · 탐지 (\d[\d,]*)건\)$/,
      (_, scanned, open) => `Full OPA rule evaluation completed (${scanned} resources scanned · ${open} findings)`],
    [/^Azure Monitor 메트릭 관측 완료 \(대상 (\d[\d,]*)\/(\d[\d,]*)건 응답\)$/,
      (_, ok, probed) => `Azure Monitor metrics observed (${ok}/${probed} targets responded)`],
    [/^Azure 활동 로그 수집 완료 \((\d[\d,]*)건\)$/,
      (_, evs) => `Azure activity logs collected (${evs} events)`],
    [/^인벤토리 관측 캠페인 동기화 완료 \((\d[\d,]*)건\)$/,
      (_, obs) => `Inventory observation campaign synced (${obs} resources)`],
    [/^(.+) 관측 캠페인 완료 \(상태: ([^,]+), 커버리지: ([^)]+)\)$/,
      (_, dom, st, cov) => `${tr(dom)} observation campaign completed (status: ${tr(st)}, coverage: ${tr(cov)})`],
    [/^관측 캠페인 \(([^)]+)\)$/, (_, dom) => `Observation campaign (${tr(dom)})`],

    // Counts, pills, headers, badges
    [/^(\d[\d,]*) \/ (\d[\d,]*) 표시$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^(\d[\d,]*) \/ (\d[\d,]*)건 표시$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^(\d[\d,]*) \/ (\d[\d,]*)개 표시$/, (_, a, b) => `Showing ${a} / ${b}`],
    [/^(\d[\d,]*) \/ (\d[\d,]*)개 표시 \(전체 (\d[\d,]*)개\)$/, (_, a, b, c) => `Showing ${a} / ${b} (${c} total)`],
    [/^(\d[\d,]*) \/ (\d[\d,]*)건 표시 \(전체 (\d[\d,]*)건\)$/, (_, a, b, c) => `Showing ${a} / ${b} (${c} total)`],
    [/^판테온 \((\d[\d,]*)\)$/, (_, n) => `Pantheon (${n})`],
    [/^임시 변경 (\d[\d,]*)건$/, (_, n) => `${n} draft change${n === "1" ? "" : "s"}`],
    [/^수정 미리보기 (\d[\d,]*)건$/, (_, n) => `${n} draft edit${n === "1" ? "" : "s"}`],
    [/^(\d[\d,]*) \/ (\d[\d,]*) 완료$/, (_, a, b) => `${a} / ${b} done`],
    [/^리비전 #(\d+)$/, (_, n) => `Revision #${n}`],
    [/^버전 (\d+)$/, (_, n) => `Version ${n}`],
    [/^로컬 확인 (.+)$/, (_, r) => `Local check ${r}`],
    [/^마지막 기록: (.+) \((.+)\)$/, (_, t, r) => `Last saved: ${tr(t)} (${tr(r)})`],
    [/^마지막 기록: (.+)$/, (_, t) => `Last saved: ${tr(t)}`],
    [/^작업 묶음: 전체 \((\d[\d,]*)\)$/, (_, n) => `Trajectories: All (${n})`],
    [/^카테고리: 전체 \((\d[\d,]*)\)$/, (_, n) => `Category: All (${n})`],
    [/^에이전트: 전체 \(15명\)$/, () => "Agent: All (15)"],
    [/^활성 에이전트 · 작업 중 \/ 감시 중 \((\d+)\)$/, (_, n) => `Active Agents · Working / Watching (${n})`],
    [/^대기 · 미확인 에이전트 \((\d+)\)$/, (_, n) => `Idle / Unconfirmed Agents (${n})`],
    [/^펼치기 \((\d+)\)$/, (_, n) => `Expand (${n})`],
    [/^필터 (\d+)개 해제 ×$/, (_, n) => `Clear ${n} filter${n === "1" ? "" : "s"} ×`],
    [/^(.+) 필터 해제 ×$/, (_, lbl) => `Clear ${tr(lbl)} filter ×`],
    [/^더 보기 \(\+(\d+)개 묶음 · 남은 (\d+)개\)$/, (_, step, rem) => `Show more (+${step} groups · ${rem} left)`],
    [/^더 보기 \(\+(\d+)건 · 남은 (\d+)건\)$/, (_, step, rem) => `Show more (+${step} · ${rem} left)`],
    [/^나머지 (\d+)건 펼치기$/, (_, n) => `Expand remaining ${n}`],
    [/^외 (\d+)건$/, (_, n) => `+${n} more`],
    [/^\s*외 (\d+)종$/, (_, n) => ` +${n} more`],
    [/^\s*외 (\d+)개$/, (_, n) => ` +${n} more`],
    [/^기술 상세 \((\d+)개 항목\)$/, (_, n) => `Technical Details (${n} items)`],
    [/^기록된 원장 필드 \((\d+)개 항목\)$/, (_, n) => `Recorded Ledger Fields (${n} items)`],
    [/^단일 소유 리소스 유형 \((\d+) \/ 38종\)$/, (_, n) => `Sole-Owned Resource Types (${n} / 38)`],
    [/^담당 리소스 유형 \((\d+)\)$/, (_, n) => `Owned Resource Types (${n})`],
    [/^전담 영역 (\d+)종$/, (_, n) => `${n} owned types`],
    [/^허용 에이전트 \((\d+) · 클릭 시 필터\)$/, (_, n) => `Allowed Agents (${n} · click to filter)`],
    [/^허용 에이전트 \((\d+)명\): (.+)$/, (_, n, list) => `Allowed Agents (${n}): ${list}`],
    [/^허용: (.+) · 권한 승격: 해당 없음$/, (_, list) => `Allowed: ${list} · Promotion: N/A`],
    [/^참여 에이전트 \((\d+) · 클릭 시 이동\)$/, (_, n) => `Participating Agents (${n} · click to open)`],
    [/^참여 에이전트 (\d+)명$/, (_, n) => `${n} participating agent${n === "1" ? "" : "s"}`],
    [/^참여 에이전트 (.+) · (\d+)개 관측 원천 동기화$/,
      (_, ags, n) => `Agents ${ags} · ${n} observation source${n === "1" ? "" : "s"} synced`],
    [/^최근 실측 사건 \(Top (\d+)\)$/, (_, n) => `Recent Live Events (Top ${n})`],
    [/^동일 유형 실행 이력 \((\d+)건\)$/, (_, n) => `Same-type runs (${n})`],
    [/^(\d+)건 통합$/, (_, n) => `${n} grouped`],
    [/^(\d+)개 묶음 · (\d+)건$/, (_, g, c) => `${g} groups · ${c} runs`],
    [/^\s*\(유형별 (\d+)개 묶음\)$/, (_, n) => ` (${n} grouped by type)`],
    [/^\s*· 단독 관측 (\d+)건 포함$/, (_, n) => ` · incl. ${n} standalone`],
    [/^\s*· 리소스 (\d+)개$/, (_, n) => ` · ${n} resources`],
    [/^\s*· DB 응답 (\d+)ms$/, (_, n) => ` · DB ${n}ms`],
    [/^\s*· 새 기록 \+([\d,]+)건$/, (_, n) => ` · +${n} new`],
    [/^\s*· 부분 관측\((\d+)\/(\d+)명 확인\)$/, (_, a, b) => ` · partial (${a}/${b} observed)`],
    [/^\s*\[구독 범위: ([^\]]+)\]$/, (_, s) => ` [Subscription: ${s}]`],
    [/^\[구독: ([^\]]+)\] (.+)$/, (_, v, rest) => `[Sub: ${v}] ${tr(rest)}`],

    // Live / SSE / Sync status lines
    [/^Live · 미측정 \((.+)\)$/, (_, d) => `Live · Not measured (${tr(d)})`],
    [/^Live · (.+) · 권한 승격: 해당 없음$/, (_, d) => `Live · ${tr(d)} · Promotion: N/A`],
    [/^Live · (.+) · 실행 권한 부여: 0건$/, (_, d) => `Live · ${tr(d)} · Execution grants: 0`],
    [/^Live · (.+)$/, (_, d) => `Live · ${tr(d)}`],
    [/^미측정 \((.+)\)$/, (_, r) => `Not measured (${tr(r)})`],
    [/^실측 연결됨 \(누적 ([\d,]+)건\)$/, (_, n) => `Live connected (${n} total)`],
    [/^실측 연결 · 워크플로 (\d+) · 실행 작업 (\d+)$/, (_, w, a) => `Live connected · ${w} workflows · ${a} action types`],
    [/^실측 연결됨 · 선언 (\d+)건 · 변경 수반 (\d+)건 · 실행 권한 부여: 0건$/,
      (_, c, m) => `Live connected · ${c} declared · ${m} mutating · Execution grants: 0`],
    [/^실측 ([\d,]+)건$/, (_, n) => `${n} live records`],
    [/^최근 활성 에이전트 없음\(전체 대기([^)]*)\) · 노드를 클릭해 역할과 최근 기록을 확인하세요\.$/,
      (_, partial) => `No recently active agents (all idle${tr(partial)}) · Click a node to inspect role and recent history.`],
    [/^(.+) · 누적 ([\d,]+)건 \((.+)\)$/, (_, h, n, m) => `${tr(h)} · ${n} total (${tr(m)})`],
    [/^누적 관측 ([\d,]+)건 · (.+) · (.+)$/, (_, n, act, mode) => `${n} observed · ${tr(act)} · ${tr(mode)}`],
    [/^누적 관측 ([\d,]+)건$/, (_, n) => `${n} observed total`],
    [/^직접 ([\d,]+)건 · 귀속 ([\d,]+)건$/, (_, d, a) => `${d} direct · ${a} attributed`],
    [/^최근 관측 ([\d,]+)건 · (.+)$/, (_, n, lbl) => `${n} recent · ${tr(lbl)}`],
    [/^최근 관측: (.+)$/, (_, s) => `Last observed: ${tr(s)}`],
    [/^최근\s+(\d{4})년\s+(\d{1,2})월\s+(\d{1,2})일(?:\s+([0-9:]+))?$/,
      (_, y, m, d, t) => `Last ${fmtEnMonthDay(m, d)}, ${y}${t ? ` ${t}` : ""}`],
    [/^최근\s+(\d{1,2})월\s+(\d{1,2})일\s+([0-9:]+)$/,
      (_, m, d, t) => `Last ${fmtEnMonthDay(m, d)} ${t}`],
    [/^최근\s+(\d{1,2})월\s+(\d{1,2})일$/, (_, m, d) => `Last ${fmtEnMonthDay(m, d)}`],
    [/^최근 (.+) · (.+)$/, (_, rel, clk) => `Last ${tr(rel)} · ${tr(clk)}`],
    [/^최근 ([0-9:.-]+)$/, (_, clk) => `Last ${clk}`],
    [/^(\d{4})년\s+(\d{1,2})월\s+(\d{1,2})일(?:\s+([0-9:]+))?(.*)$/,
      (_, y, m, d, t, rest) => `${fmtEnMonthDay(m, d)}, ${y}${t ? ` ${t}` : ""}${rest ? tr(rest) : ""}`],
    [/^(\d{1,2})월\s+(\d{1,2})일(?:\s+([0-9:]+))?(.*)$/,
      (_, m, d, t, rest) => `${fmtEnMonthDay(m, d)}${t ? ` ${t}` : ""}${rest ? tr(rest) : ""}`],
    [/^SSE 재연결 시도 중 \((\d+)\/3\)$/, (_, n) => `SSE reconnecting (${n}/3)`],
    [/^재연결 시도 중 \((\d+)\/3\)$/, (_, n) => `Reconnecting (${n}/3)`],
    [/^지연 \((.+)\)$/, (_, a) => `Delayed (${tr(a)})`],
    [/^실시간 감시 중 · (.+)$/, (_, rest) => `Live watching · ${tr(rest)}`],
    [/^실시간 동기화 중 · (.+)$/, (_, rest) => `Live syncing · ${tr(rest)}`],
    [/^최근 스캔 (\d+)회$/, (_, n) => `${n} recent scans`],
    [/^연속 감시 #([\d,]+)$/, (_, n) => `Continuous Watch #${n}`],
    [/^변경 \+?(\d+)건 \(([^)]+)\)$/, (_, n, d) => `${n} change${n === "1" ? "" : "s"} (${d})`],
    [/^변경 \+?(\d+)건$/, (_, n) => `${n} change${n === "1" ? "" : "s"}`],
    [/^리소스 ([\d,]+)건 스캔 · (.+)$/, (_, n, rest) => `${n} resources scanned · ${tr(rest)}`],
    [/^구독 (\d+)개 · 리소스 ([\d,]+)건 관측 · (.+)$/, (_, s, r, rest) => `${s} sub${s === "1" ? "" : "s"} · ${r} resources observed · ${tr(rest)}`],
    [/^(.+) · ([\d,]+)건 · (변화 0|변경 \+\d+건)(?: · (.+))?$/,
      (_, age, cnt, delta, dur) => `${tr(age)} · ${cnt} res · ${tr(delta)}${dur ? ` · ${dur}` : ""}`],
    [/^(ARG 심층|ARM 고속) #([^\s]+) · ([0-9:]+) · 관측 ([\d,]+)건 · (변화 0|변경 \d+건)(.*)$/,
      (_, lane, seq, clk, cnt, delta, dur) => `${tr(lane)} #${seq} · ${clk} · ${cnt} observed · ${tr(delta)}${dur}`],
    [/^(.+) · 동기화 (.+) \(([^)]+)\)(.*)$/,
      (_, tot, age, clk, lat) => `${tr(tot)} · Synced ${tr(age)} (${clk})${tr(lat)}`],
    [/^보기: (.+) · 동기화 (.+)$/, (_, v, ts) => `View: ${tr(v)} · Synced ${ts}`],
    [/^(.+) 보기를 표시합니다\.$/, (_, v) => `Switched to ${tr(v)} view.`],
    [/^백엔드 API 응답 오류\(([^)]+)\)로 실측을 불러오지 못했습니다\.$/,
      (_, code) => `Failed to load live data due to backend API error (${code}).`],

    // Lead summaries & Pantheon invariant bar
    [/^\(작업 (\d+) · 감시 (\d+)\) · 최다 활동\s*$/, (_, w, wa) => `(Working ${w} · Watching ${wa}) · Most active `],
    [/^\(작업 (\d+) · 감시 (\d+)\)(.*) · 노드를 클릭해 상세 확인$/,
      (_, w, wa, partial) => `(Working ${w} · Watching ${wa})${tr(partial)} · Click a node for details`],
    [/^최근 활성 에이전트 없음\(전체 대기([^)]*)\) · 노드를 클릭해 역할과 최근 기록을 확인하세요\.$/,
      (_, partial) => `No recently active agents (all idle${tr(partial)}) · Click a node to inspect role and recent history.`],
    [/^승인\(Var\) ≠ 실행\(Thor\) · 38종 전담 · 24h 활성 (\d+)명(?: · 최신 (.+))?$/,
      (_, w, rel) => `Approver (Var) ≠ Executor (Thor) · 38 types · ${w} active (24h)${rel ? ` · Latest ${tr(rel)}` : ""}`],
    [/^검색 일치: (.+) \((\d+)명\)$/, (_, names, n) => `Matched: ${names} (${n})`],
    [/^"([^"]+)"와 일치하는 담당 영역·에이전트가 없습니다\.?\s*$/,
      (_, q) => `No owned resource types or agents match "${q}". `],

    // Agent cards, roster, drawers, tooltips
    [/^([A-Za-z]+) \(([^)]+)\) 담당자 인라인 수정 미리보기$/,
      (_, name, role) => `${name} (${tr(role)}) inline stewardship edit preview`],
    [/^([A-Za-z]+) · ([^(]+) \(주: ([^)]+)\)$/,
      (_, name, role, prim) => `${name} · ${tr(role.trim())} (Primary: ${tr(prim)})`],
    [/^([A-Za-z]+) · (.+) 상세 보기$/, (_, name, role) => `View ${name} · ${tr(role)} details`],
    [/^([A-Za-z]+) · (.+) \(([^)]+)\)$/, (_, name, role, st) => `${name} · ${tr(role)} (${tr(st)})`],
    [/^([A-Za-z]+) \(([^)]+)\) 단계로 이동$/, (_, name, role) => `Jump to ${name} (${tr(role)}) step`],
    [/^([A-Za-z]+) \(([^)]+)\)$/, (_, name, role) => `${name} (${tr(role)})`],
    [/^([A-Za-z]+) 고유 링크$/, (_, name) => `${name} deep link`],
    [/^([A-Za-z]+) 역할 구조 링크$/, (_, name) => `${name} hierarchy link`],
    [/^([A-Za-z]+) 작업 이력 보기 →$/, (_, name) => `View ${name} activity →`],
    [/^([A-Za-z]+) 작업 이력 보기$/, (_, name) => `View ${name} activity`],
    [/^([A-Za-z]+) 에이전트 현황 보기$/, (_, name) => `View ${name} status`],
    [/^([A-Za-z]+) 활동 비중$/, (_, name) => `${name} activity share`],
    [/^([A-Za-z]+) 허용 도구만 표시합니다\.$/, (_, name) => `Showing tools allowed for ${name}.`],
    [/^([A-Za-z]+) 담당자 변경안을 이 브라우저에 저장했습니다\. 서버 설정과 실행 권한은 변경하지 않았습니다\.$/,
      (_, name) => `Saved ${name} stewardship draft in this browser. Server config and execution authority were not changed.`],
    [/^([A-Za-z]+) 담당자 편집 폼을 닫았습니다\.$/, (_, name) => `Closed ${name} stewardship editor.`],
    [/^([A-Za-z]+) 담당자 편집 폼을 열었습니다 \(권한 변경 없음\)\.$/,
      (_, name) => `Opened ${name} stewardship editor (no authority changes).`],
    [/^([A-Za-z]+) 책임 연결 전용 · 담당자 변경은 실행 권한을 부여하지 않으며 거버넌스 변경 제안 미리보기로 기록됩니다\.$/,
      (_, name) => `${name} accountability mapping only · Steward edits grant no execution authority and are recorded as governance proposal previews.`],
    [/^([A-Za-z]+) 교대 확인을 이 브라우저에 저장했습니다\. 서버 운영 이력과 실행 권한은 변경하지 않았습니다\.$/,
      (_, name) => `Saved ${name} handover check in this browser. Server logs and execution authority were not changed.`],
    [/^([A-Za-z]+) 담당 체계 보완 권장 \((\d+)건\)$/,
      (_, name, n) => `${name} stewardship coverage advisory (${n})`],
    [/^([A-Za-z]+) 담당자 현황 확인 대기$/, (_, name) => `${name} stewardship status pending`],
    [/^([A-Za-z]+) 커버리지 양호$/, (_, name) => `${name} coverage healthy`],
    [/^([A-Za-z]+) · 프로젝션 미측정$/, (_, name) => `${name} · Projection not measured`],
    [/^([A-Za-z]+) · (.+) · (인계 준비 완료|검토 진행 중)$/,
      (_, name, rev, st) => `${name} · ${tr(rev)} · ${st === "인계 준비 완료" ? "Ready for handover" : "Review in progress"}`],
    [/^1\. ([A-Za-z]+) 담당자 매핑 확인$/, (_, name) => `1. Verify ${name} steward mapping`],
    [/^전체 판테온 활동 대비 ([A-Za-z]+) 처리 비중 \((.+)\)$/,
      (_, name, val) => `${name} share of total Pantheon activity (${tr(val)})`],
    [/^전체 판테온 활동의 ([0-9.]+)% \(([0-9,]+) \/ ([0-9,]+)건\)를 처리 중입니다\.\s*(.*)$/,
      (_, pct, ev, tot, rest) =>
        `Handling ${pct}% of total Pantheon activity (${ev} / ${tot} events).${rest ? ` ${tr(rest)}` : ""}`],
    [/^보고 상위: (.+)$/, (_, r) => `Reports to: ${tr(r)}`],
    [/^주 담당: (.+) · 백업: (.+)$/, (_, p, b) => `Primary: ${tr(p)} · Backup: ${tr(b)}`],
    [/^([A-Za-z]+) 관할 · 전담 (\d+)종$/, (_, mgr, n) => `${mgr} Jurisdiction · ${n} owned types`],
    [/^([0-9,]+)건 · 최근 (.+) · (\d{1,2})월 (\d{1,2})일 ([0-9:]+)$/,
      (_, cnt, rel, m, d, t) => `${cnt} · Last ${tr(rel)} · ${fmtEnMonthDay(m, d)} ${t}`],
    [/^전담:\s*(.+)$/, (_, owns) => `Owns: ${translateOwnsList(owns)}`],
    [/^(.+) · 전담 (\d+)종$/, (_, br, n) => `${tr(br)} · ${n} owned types`],
    [/^(.+) · 전담: (.+)$/, (_, w, owns) => `${tr(w)} · Owns: ${translateOwnsList(owns)}`],
    [/^Owns:\s*(.+)$/, (_, owns) => `Owns: ${translateOwnsList(owns)}`],
    [/^Target:\s*(.+?)\s+외\s+(\d+)개$/, (_, t, n) => `Target: ${tr(t)} +${n} more`],
    [/^(.+?)\s+\(상위:\s*(.+)\)$/, (_, body, parent) => `${tr(body)} (Reports to: ${tr(parent)})`],
    [/^(.+) · 원본 유형: (.+)$/, (_, ko, raw) => `${tr(ko)} · Raw type: ${raw}`],
    [/^(.+) · 권한 분리\(실행 권한 미부여\) 유지$/, (_, sla) => `${tr(sla)} · Authority separation preserved (no execution grant)`],
    [/^커버리지 경고 (\d+)건 확인 · 백업 지정 필요$/, (_, n) => `${n} coverage warning${n === "1" ? "" : "s"} · Assign backup steward`],

    // Handover filter & CSV toast
    [/^전체 (\d+)개 판테온 에이전트 담당자 매핑을 표시합니다\.$/,
      (_, n) => `Showing stewardship mappings for all ${n} Pantheon agents.`],
    [/^단독 담당 위험 필터: (\d+) \/ (\d+)명 \(Loki 자율 예외 제외\)$/,
      (_, a, b) => `Single-point risk filter: ${a} / ${b} (excluding Loki autonomous exception)`],
    [/^단독 담당 위험\(Bus-Factor\) (\d+)개 에이전트만 표시합니다 \(Loki 자율 예외 제외\)\.$/,
      (_, n) => `Showing ${n} single-point risk (Bus-Factor) agents (excluding Loki autonomous exception).`],
    [/^백업 완비\(2인 이상\): (\d+) \/ (\d+)명$/, (_, a, b) => `Backup complete (2+): ${a} / ${b}`],
    [/^변경 제안 대기: (\d+) \/ (\d+)명$/, (_, a, b) => `Pending proposals: ${a} / ${b}`],
    [/^표시 (\d+) \/ (\d+)명 · 단독 위험 (\d+)명 · Loki 자율 예외 1명$/,
      (_, a, b, r) => `Showing ${a} / ${b} · ${r} single-point risk · 1 Loki autonomous exception`],
    [/^담당자 매핑 (\d[\d,]*)건을 CSV로 내보냈습니다\.$/, (_, n) => `Exported ${n} stewardship mappings to CSV.`],
    [/^에이전트 작업 로그 (\d[\d,]*)건을 CSV로 내보냈습니다\.$/, (_, n) => `Exported ${n} agent activity logs to CSV.`],
    [/^브라우저에 저장됨 · ([0-9:]+) \((\d+)자\)$/, (_, clk, n) => `Saved in browser · ${clk} (${n} chars)`],
    [/^(\d+)분 내 2차 호출$/, (_, n) => `Secondary escalation within ${n}m`],

    // Activity panel: trajectories, batches, phases, steps, heatmap
    [/^(\d+)단계 · (.+) · (.+) \((.+)\)$/,
      (_, idx, ag, res, act) => `Step ${idx} · ${ag} · ${tr(res)} (${tr(act)})`],
    [/^(\d+)단계 · (.+) · (.+)$/, (_, idx, ag, res) => `Step ${idx} · ${ag} · ${tr(res)}`],
    [/^(\d+)단계 · (.+)$/, (_, n, dur) => `${n} step${n === "1" ? "" : "s"} · ${tr(dur)}`],
    [/^→ ([A-Za-z]+)에서 ([A-Za-z]+)로 인계 · 다음 단계: (.+)$/,
      (_, a, b, next) => `→ Handed off from ${a} to ${b} · Next: ${tr(next)}`],
    [/^([A-Za-z]+)에서 '([^']+)' 작업을 처리했습니다\.$/,
      (_, ag, act) => `${ag} processed '${tr(act)}'.`],
    [/^(.+)에서 (.+) 대상으로 '([^']+)' 작업을 처리했습니다\.(?:\s*현재 실행 모드는 (.+)입니다\.)?$/,
      (_, actor, target, act, mode) =>
        `${tr(actor)} processed '${tr(act)}' on ${tr(target)}.${mode ? ` Current mode: ${tr(mode)}.` : ""}`],
    [/^(.+)가 (.+)에서 '([^']+)' 규칙을 평가해 '([^']+)' 조치를 제안했습니다\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, tgt, rule, rem, mode, reason) =>
        `${tr(ag)} evaluated rule '${tr(rule)}' on ${tr(tgt)} and proposed '${tr(rem)}'.${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] (.+) 대상으로 '([^']+)' 규칙을 점검했습니다\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, tgt, rule, mode, reason) =>
        `${tr(ag)} checked rule '${tr(rule)}' on ${tr(tgt)}.${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] (.+) 대상으로 '([^']+)' 조치를 준비했습니다\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, tgt, rem, mode, reason) =>
        `${tr(ag)} prepared '${tr(rem)}' on ${tr(tgt)}.${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] (.+) 대상으로 '([^']+)' 작업을 처리했습니다\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, tgt, act, mode, reason) =>
        `${tr(ag)} processed '${tr(act)}' on ${tr(tgt)}.${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] '([^']+)' 규칙을 평가했습니다 \(특정 리소스 미지정\)\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, rule, mode, reason) =>
        `${tr(ag)} evaluated rule '${tr(rule)}' (no specific resource).${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+?)[이가] '([^']+)' 작업을 처리했습니다 \(특정 리소스 미지정\)\.(?:\s*현재 모드는 (.+?)입니다\.)?(?:\s*\((.+)\))?$/,
      (_, ag, act, mode, reason) =>
        `${tr(ag)} processed '${tr(act)}' (no specific resource).${mode ? ` Current mode: ${tr(mode)}.` : ""}${reason ? ` (${tr(reason)})` : ""}`],
    [/^(.+) 협업 경로 · (\d+)단계 감사 기록$/,
      (_, path, n) => `${path} collaboration path · ${n}-step audit trail`],
    [/^출처: 운영 이력 (\d+)건 · 경로 (.+)$/, (_, n, p) => `Source: ${n} audit records · Path ${p}`],
    [/^일괄 평가 · 수집 요약 \((\d+)개 유형 · (\d+)건\)$/, (_, g, t) => `Batch Evaluation & Collection Summary (${g} types · ${t} events)`],
    [/^유형 (\d+)종 · 리소스 (\d+)개$/, (_, g, r) => `${g} types · ${r} resources`],
    [/^총 (\d[\d,]*)건 기록$/, (_, n) => `${n} total records`],
    [/^영향 리소스 (\d+)개 · 심각도 높은 순 정렬$/, (_, n) => `${n} affected resources · Sorted by severity`],
    [/^대상 리소스 (\d+)개 · 작업 유형 (\d+)종$/, (_, r, g) => `${r} target resources · ${g} action types`],
    [/^심각도 분포: (.+) · 영향 리소스 (\d+)개 · 규칙 행을 클릭해 해당 리소스만 필터링하세요\.$/,
      (_, sev, n) => `Severity: ${tr(sev)} · ${n} affected resources · Click a rule row to filter.`],
    [/^영향 리소스 (\d+)개 · 규칙 행을 클릭해 해당 리소스만 필터링하세요\.$/,
      (_, n) => `${n} affected resources · Click a rule row to filter.`],
    [/^심각도: (.+) · 대상 리소스 (\d+)개$/, (_, sev, n) => `Severity: ${tr(sev)} · ${n} target resources`],
    [/^대상 리소스 (\d+)개$/, (_, n) => `${n} target resources`],
    [/^T0 정책 일괄 평가 · (\d+)개 규칙 \/ (\d+)건 탐지$/,
      (_, g, c) => `T0 Policy Batch Evaluation · ${g} rules / ${c} findings`],
    [/^Muninn 온톨로지 일괄 갱신 · 대상 리소스 (\d+)개$/,
      (_, n) => `Muninn Ontology Batch Refresh · ${n} target resources`],
    [/^온톨로지 리소스 그래프 반영 · (\d+)건$/, (_, n) => `Ontology Resource Graph Projection · ${n} records`],
    [/^Azure 관측·수집 일괄 배치 · (\d+)종 \/ (\d+)건$/,
      (_, g, c) => `Azure Observation & Collection Batch · ${g} types / ${c} events`],
    [/^콘솔 설정 변경 감사 이력 · (\d+)건$/, (_, n) => `Console Settings Audit History · ${n} records`],
    [/^관측 캠페인 일괄 완료 \((.+)\)$/, (_, d) => `Observation Campaigns Completed (${tr(d)})`],
    [/^(.+) 일괄 작업 · (\d+)종 \/ (\d+)건$/, (_, ag, g, c) => `${tr(ag)} Batch Work · ${g} types / ${c} events`],
    [/^(.+) \(동일 탐지 ×(\d+)\)$/, (_, s, n) => `${tr(s)} (same finding ×${n})`],
    [/^(.+) \((\d+)단계\)$/, (_, h, n) => `${tr(h)} (${n} steps)`],
    [/^(.+) · 클릭하여 아래 단계 근거 펼치기$/, (_, act) => `${tr(act)} · Click to expand step evidence below`],
    [/^규칙: (.+)$/, (_, r) => `Rule: ${tr(r)}`],
    [/^대상: (.+)$/, (_, t) => `Target: ${tr(t)}`],
    [/^모드: (.+)$/, (_, m) => `Mode: ${tr(m)}`],
    [/^작업 묶음 · (.+)$/, (_, w) => `Trajectory · ${tr(w)}`],
    [/^단일 기록 · (.+)$/, (_, w) => `Single record · ${tr(w)}`],
    [/^동일 시각 기록 \(([^)]+)\)$/, (_, tz) => `Same timestamp (${tz})`],
    [/^([0-9:]+) · 단일 시점$/, (_, clk) => `${clk} · Single point`],
    [/^· 처리 (.+)$/, (_, d) => `· Duration ${tr(d)}`],
    [/^([A-Z0-9]+) 판단$/, (_, tier) => `${tier} evaluation`],
    [/^현재 확인이 필요한 항목이 포함된 작업 (\d+)건이 있으며, 관찰 전용 모드라 실제 리소스는 자동 변경되지 않습니다\.$/,
      (_, n) => `${n} task${n === "1" ? "" : "s"} need attention; Shadow mode is active so real resources are never auto-modified.`],
    [/^현재 확인이 필요한 항목이 포함된 작업 (\d+)건이 있습니다\. 우측에서 단계별 근거를 확인하세요\.$/,
      (_, n) => `${n} task${n === "1" ? "" : "s"} need attention. Inspect step-by-step evidence on the right.`],
    [/^현재 고위험 항목 없이 안정적으로 (\d+)건의 작업이 기록되었으며, 관찰 전용 모드라 실제 리소스는 자동 변경되지 않습니다\.$/,
      (_, n) => `${n} task${n === "1" ? "" : "s"} recorded smoothly with no high-risk items; Shadow mode never auto-modifies real resources.`],
    [/^현재 Sample 표본 시나리오 (\d+)건을 표시 중입니다\. 상단 칩으로 확인이 필요한 작업만 빠르게 추려 볼 수 있습니다\.$/,
      (_, n) => `Showing ${n} Sample scenarios. Use the quick chips to focus on tasks needing attention.`],
    [/^긴급 (\d+)건$/, (_, n) => `${n} critical`],
    [/^높음 (\d+)건$/, (_, n) => `${n} high`],
    [/^높음 위험 (\d+)건 · 승인 대기$/, (_, n) => `${n} high-risk · Approval pending`],
    [/^높음 위험 (\d+)건 포함$/, (_, n) => `Includes ${n} high-risk`],
    [/^높음 (\d+)건 · (.+)$/, (_, n, st) => `${n} high · ${tr(st)}`],
    [/^검토 필요 \((\d+)\)$/, (_, n) => `Needs review (${n})`],
    [/^(\d+)건 관측$/, (_, n) => `${n} observed`],
    [/^(\d+)건 색인$/, (_, n) => `${n} indexed`],
    [/^(\d+)건 판정$/, (_, n) => `${n} judged`],
    [/^(\d+)건 적용$/, (_, n) => `${n} executed`],
    [/^(\d+)건 봉인$/, (_, n) => `${n} sealed`],
    [/^로그 (\d[\d,]*)건$/, (_, n) => `${n} log entries`],
    [/^긴급 (\d+)$/, (_, n) => `Critical ${n}`],
    [/^높음 (\d+)$/, (_, n) => `High ${n}`],
    [/^보통 (\d+)$/, (_, n) => `Medium ${n}`],
    [/^낮음 (\d+)$/, (_, n) => `Low ${n}`],
    [/^필수 태그\(([^)]+)\) 누락$/, (_, tag) => `Missing required tag (${tag})`],
    [/^(.*)선택 조건에 일치하는 작업 이력이 없습니다\.$/, (_, pre) => `${tr(pre)}No activity history matches the current filter.`],
    [/^(.*)수집된 활동 이력 없음 \(대기\)$/, (_, pre) => `${tr(pre)}No collected activity history (idle)`],
    [/^(.*)활동 원장 미측정$/, (_, pre) => `${tr(pre)}Activity ledger not measured`],

    // Heatmap & Weekday rules
    [/^([월화수목금토일])요일$/, (_, d) => DAY_EN[d] || d],
    [/^([월화수목금토일]) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 에이전트 활동$/,
      (_, d, s) => `${DAY_EN[d] || d} ${tr(s)} agent activity`],
    [/^([월화수목금토일]) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 작업으로 필터링했습니다\.$/,
      (_, d, s) => `Filtered activity to ${DAY_EN[d] || d} ${tr(s)} window.`],
    [/^([월화수목금토일]) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(([^)]+)\): 실측 0건 \(해당 2시간 구간에 기록된 에이전트 이벤트 없음\)$/,
      (_, d, s, tz) => `${DAY_EN[d] || d} ${tr(s)} (${tz}): 0 measured events (no agent events recorded in this 2h window)`],
    [/^([월화수목금토일]) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(([^)]+)\): 운영 이력 실측 (.+) · 클릭 시 해당 시간대 작업·로그 필터$/,
      (_, d, s, tz, cnt) => `${DAY_EN[d] || d} ${tr(s)} (${tz}): ${tr(cnt)} measured · Click to filter activity & logs`],
    [/^([월화수목금토일]) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(([^)]+)\): 활동 원장 미측정 \(수집된 데이터 없음 · 0건 대체 금지\)$/,
      (_, d, s, tz) => `${DAY_EN[d] || d} ${tr(s)} (${tz}): Activity ledger not measured (no data · never substitute 0)`],
    [/^([월화수목금토일]) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(Sample\): 데이터 없음 \(미수집 · 예정 구간\)$/,
      (_, d, s) => `${DAY_EN[d] || d} ${tr(s)} (Sample): No data (uncollected · scheduled window)`],
    [/^([월화수목금토일]) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(Sample\): 표본 0건 \(활동 없음\)$/,
      (_, d, s) => `${DAY_EN[d] || d} ${tr(s)} (Sample): 0 sample events (no activity)`],
    [/^([월화수목금토일]) ([0-9]{2}:[0-9]{2}|[0-9]{2}시) 구간 \(Sample\): 이벤트 (.+) 처리 · 주요 활성 에이전트: (.+)$/,
      (_, d, s, cnt, ags) => `${DAY_EN[d] || d} ${tr(s)} (Sample): ${tr(cnt)} processed · Primary active: ${ags}`],
    [/^운영 이력 실측 \(([^)]+)\): 활성 시간대 (\d+) \/ 84 슬롯 · 총 ([\d,]+)건: 셀을 클릭해 시간대 상세를 확인하세요\.$/,
      (_, tz, slots, sum) => `Live Audit (${tz}): ${slots} / 84 active slots · ${sum} total events: click a cell to inspect.`],
    [/^운영 이력 실측 완료 \(([^)]+)\) · 활동 0건$/, (_, tz) => `Live Audit (${tz}) · 0 events`],
    [/^운영 이력 실측 집계 \(([^)]+)\)$/, (_, tz) => `Live Audit Aggregation (${tz})`],
    [/^(\d+) \/ 84 활성 슬롯$/, (_, n) => `${n} / 84 active slots`],

    // Skills & Capabilities dynamic rules
    [/^(.+) · 5단계 준비 점검$/, (_, name) => `${tr(name)} · 5-Stage Readiness Check`],
    [/^(.+) · 기본 모드: (.+) \(클릭하여 상세 보기\)$/,
      (_, cat, mode) => `${tr(cat)} · Default mode: ${tr(mode)} (click for details)`],
    [/^(.+) 영역의 등록된 운영 실행 작업입니다\. 세부 기술 명세는 기술 상세에서 확인하세요\.$/,
      (_, cat) => `Registered operational action in ${tr(cat)}. See Technical Details for specifications.`],
    [/^자동화 워크플로 · (.+)$/, (_, name) => `Automated Workflow · ${name}`],
    [/^등록된 자동화 워크플로입니다 \((.+) · 별도 승인 없이 자동 실행되지 않음\)\.$/,
      (_, mode) => `Registered automated workflow (${tr(mode)} · never auto-executes without approval).`],
    [/^(.+) \((.+) · 실행 권한 분리\)$/, (_, desc, mode) => `${tr(desc)} (${tr(mode)} · execution authority separated)`],
    [/^등록: (.+)$/, (_, l) => `Declared: ${tr(l)}`],
    [/^동작: (.+)$/, (_, l) => `Runtime: ${tr(l)}`],
    [/^연결: (.+)$/, (_, l) => `Binding: ${tr(l)}`],
    [/^권한: (.+)$/, (_, l) => `Role: ${tr(l)}`],
    [/^실행: (.+)$/, (_, l) => `Execution: ${tr(l)}`],
    [/^(\d+)건 확인 필요$/, (_, n) => `${n} missing`],
    [/^(.+) 필요$/, (_, role) => `${tr(role)} required`],
    [/^(.+) 현재 모드는 (.+)입니다\.$/, (_, s, m) => `${tr(s)} Current mode: ${tr(m)}.`],
    [/^(.+) 코드 복사$/, (_, title) => `Copy ${tr(title)} code`],

    // Chat prompts
    [/^([A-Za-z]+)\(([^)]+)\) 에이전트 현황을 분석해 줘\.(\s*\[[^\]]+\])? 현재 상태: ([^(]+)\(([^)]+)\), 최근 사건: "([^"]*)", 전담 영역: ([^,]+), 권한 경계: ([^.]+)\. 다음 확인 사항과 안전 절차를 알려 줘\.$/,
      (_, name, role, scope, st, ev, work, owns, auth) =>
        `Analyze ${name} (${tr(role)}) agent status.${scope ? tr(scope) : ""} Current status: ${tr(st)} (${tr(ev)}), recent event: "${tr(work)}", owned scope: ${tr(owns)}, authority boundary: ${tr(auth)}. What are the next checks and safety procedures?`],
    [/^([A-Za-z]+) 에이전트의 '([^']+)'\(([^)]+)\) 판단 근거와 다음 안전 절차를 설명해 줘\.$/,
      (_, ag, act, tgt) => `Explain ${ag}'s reasoning for '${tr(act)}' (${tr(tgt)}) and the next safety procedures.`],
    [/^작업 흐름 '([^']+)'\(([^,]+), (\d+)단계, 상태: ([^)]+)\)의 판단 근거와 다음 안전 절차를 설명해 줘\.$/,
      (_, title, ags, steps, st) => `Explain the reasoning and next safety procedures for trajectory '${tr(title)}' (${ags}, ${steps} steps, status: ${tr(st)}).`],

    // Generic units, relative time, duration, dates
    [/^오늘 (.+)$/, (_, md) => `Today ${md}`],
    [/^어제 (.+)$/, (_, md) => `Yesterday ${md}`],
    [/^(\d+)분 (\d+)초$/, (_, m, s) => `${m}m ${s}s`],
    [/^(\d+)분$/, (_, m) => `${m}m`],
    [/^([0-9.]+)초$/, (_, s) => `${s}s`],
    [/^(\d+)초 전$/, (_, s) => `${s}s ago`],
    [/^(\d+)분 전$/, (_, m) => `${m}m ago`],
    [/^(\d+)시간 전$/, (_, h) => `${h}h ago`],
    [/^(\d+)일 전$/, (_, d) => `${d}d ago`],
    [/^([\d,]+)건 \((.+)\)$/, (_, n, rest) => `${n} (${tr(rest)})`],
    [/^([\d,]+)건 · (.+)$/, (_, n, rest) => `${n} · ${tr(rest)}`],
    [/^(.+) · ([\d,]+)건$/, (_, lbl, n) => `${tr(lbl)} · ${n}`],
    [/^(.+) · (\d+)단계$/, (_, lbl, n) => `${tr(lbl)} · ${n} steps`],
    [/^(.+) (\d[\d,]*)건$/, (_, lbl, n) => `${tr(lbl)} ${n}`],
    [/^([\d,]+)건$/, (_, n) => `${n}`],
    [/^(\d+)명$/, (_, n) => `${n}`],
    [/^(\d+)종$/, (_, n) => `${n}`],
    [/^(\d+)개$/, (_, n) => `${n}`],
    [/^(\d+)회$/, (_, n) => `${n}`],
    [/^(\d+)단계$/, (_, n) => `${n} steps`],
    [/^·\s+(.+)$/, (full, body) => {
      if (!KO_RE.test(body)) return full;
      const tb = tr(body);
      return tb === body ? full : `· ${tb}`;
    }],
    [/^(.+?)\s+—\s+(.+)$/, (full, left, right) => {
      if (!KO_RE.test(left) && !KO_RE.test(right)) return full;
      const tl = tr(left);
      const trr = tr(right);
      if (tl === left && trr === right) return full;
      return `${tl} — ${trr}`;
    }],
    [/^(.+?)\s*\((관찰 전용|자동 적용|사전 검증|권고 전용|미측정|표본|실측)\)$/, (full, head, mode) => {
      const th = tr(head);
      const tm = tr(mode);
      if (th === head && tm === mode) return full;
      return `${th} (${tm})`;
    }],
    [/^(.+): (.+)$/, (full, k, v) => {
      if (!KO_RE.test(k) && !KO_RE.test(v)) return full;
      const tk = tr(k);
      const tv = tr(v);
      if (tk === k && tv === v) return full;
      return `${tk}: ${tv}`;
    }],
    [/^(.+ · .+)$/, (full) => {
      if (!KO_RE.test(full)) return full;
      const parts = full.split(" · ");
      if (parts.length < 2) return full;
      let changed = false;
      const mapped = parts.map((p) => {
        if (!KO_RE.test(p)) return p;
        const tp = tr(p);
        if (tp !== p) changed = true;
        return tp;
      });
      return changed ? mapped.join(" · ") : full;
    }],
  ];

  if (window.fdaiV4I18n && typeof window.fdaiV4I18n.registerCatalog === "function") {
    window.fdaiV4I18n.registerCatalog(AGENTS_CATALOG);
    window.fdaiV4I18n.registerRules(AGENTS_RULES);
  } else {
    (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(AGENTS_CATALOG);
    (window.__FDAI_I18N_DOMAIN_RULES__ = window.__FDAI_I18N_DOMAIN_RULES__ || []).push(AGENTS_RULES);
  }
})();
