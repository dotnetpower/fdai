  (() => {
    "use strict";

    // Chat domain i18n catalog & dynamic interpolation rules (ko -> en).
    // Supports load-order-independent registration with fdai-console-i18n.js.
    const CHAT_I18N_CATALOG = {
      // Panel header & shell metadata
      "실측 운영 원장을 바탕으로 실시간 답변과 조회 과정을 투명하게 제공하는 AI 운영 어시스턴트입니다.":
        "AI operations assistant delivering real-time answers and transparent query provenance grounded in the live operational ledger.",
      "AI 운영 채팅": "AI Operations Chat",
      "AI 채팅 · 전체 관측 범위": "AI Chat · Full observation scope",

      // Left rail: session list & filters
      "대화 세션 목록": "Conversation sessions",
      "+ 새 대화": "+ New chat",
      "새 대화": "New chat",
      "세션 목록 닫기": "Close session list",
      "닫기 (Esc)": "Close (Esc)",
      "모바일 대화 세션 목록 오버레이를 닫습니다.": "Closes the mobile conversation session list overlay.",
      "세션 제목 · 키워드 검색 (⌘K)": "Search session titles & keywords (⌘K)",
      "세션 검색": "Search sessions",
      "세션 분류 필터": "Session category filter",
      "전체": "All",
      "내 대화": "My chats",
      "인시던트": "Incidents",
      "거버넌스": "Governance",
      "필터 적용 중": "Filter active",
      "대화를 삭제했습니다.": "Conversation deleted.",
      "실행 취소": "Undo",
      "대화 이력을 불러오는 중입니다...": "Loading conversation history...",
      "실측 원장 연결 확인 중": "Checking live ledger connection",
      "로컬 DB 실측 연결됨": "Local live DB connected",
      "로컬 대화 세션 저장소": "Local conversation session store",
      "세션 목록 조회 실패": "Failed to load session list",
      "대화 목록을 잠시 불러오지 못했습니다. 서버 연결을 확인한 뒤 다시 시도해 주세요.":
        "Could not load conversation history. Check server connectivity and retry.",
      "Sample 시뮬레이션 모드": "Sample simulation mode",
      "고정된 대화": "Pinned chats",
      "활성 인시던트 · 운영 참조": "Active incidents · Ops references",
      "참조 목록 접기": "Collapse references",
      "운영 대화": "Operations chat",
      "실측 기록": "Live record",
      "실측 대화": "Live chat",
      "실측 저장됨": "Saved to live store",
      "복원된 대화": "Restored chat",
      "상단 고정 해제": "Unpin from top",
      "상단에 고정": "Pin to top",
      "대화 이름 변경": "Rename chat",
      "대화 이름 변경 확인": "Rename conversation",
      "새 대화 제목": "New chat title",
      "대화 제목을 입력해 주세요": "Please enter a chat title",
      "대화 이름을 변경했습니다": "Renamed conversation",
      "대화 이름을 변경하지 못했습니다": "Could not rename conversation",
      "이름 변경 적용": "Save new title",
      "선택한 대화의 표시 제목만 변경합니다. 대화 이력은 그대로 유지됩니다.":
        "Updates only the display title for this conversation. Message history is preserved.",
      "대화 삭제 (5초 내 실행 취소 가능)": "Delete chat (undo within 5s)",
      "조건에 맞는 예시 시나리오가 없습니다.": "No sample scenarios match the current filter.",
      "선택한 분류 조건에 맞는 대화가 없습니다.": "No conversations match the selected category.",
      "아직 저장된 대화가 없습니다. 질문을 보내면 자동으로 기록됩니다.":
        "No saved conversations yet. Send a question to start recording automatically.",
      "검색 · 필터 초기화": "Reset search & filters",

      // Stage header & controls
      "세션 목록 접기/펼치기": "Toggle session list",
      "대화 이력 접기/펼치기": "Toggle chat history",
      "대화 이력": "Chat history",
      "좌측 대화 세션 목록을 접거나 펼칩니다.": "Expands or collapses the left conversation session list.",
      "새 대화 시작": "Start new chat",
      "현재 대화를 보관하고 새 운영 대화를 시작합니다.": "Keeps the current chat and starts a new operations conversation.",
      "새 운영 대화": "New operations chat",
      "Sample 시나리오": "Sample scenario",
      "예시 시나리오": "Sample scenario",
      "연결 확인 중": "Checking connection",
      "운영 AI 연결됨": "Operations AI connected",
      "실측 연결됨": "Live connected",
      "연결 대기 중": "Awaiting connection",
      "연결 확인 실패": "Connection check failed",
      "실시간 응답 생성 중": "Generating live response",
      "질문 의도와 조회 범위를 확인하는 중…": "Checking intent and query scope…",
      "온톨로지 · 인시던트 · 운영 이력 실측 조회 중…": "Querying live ontology, incidents, and audit ledger…",
      "실측 자료 정리 완료 · 운영 AI 서비스 분석 시작": "Live evidence prepared · Starting Operations AI analysis",
      "실측 자료 기반 Bragi 답변 작성 중…": "Drafting Bragi response from live evidence…",
      "실측 자료 조회 중": "Querying live ledger",
      "실측 확보 · 답변 작성 중": "Evidence ready · Writing reply",
      "답변 출력 중": "Streaming reply",
      "실측 운영 원장을 조회하는 중…": "Querying live operational ledger…",
      "실측 자료를 바탕으로 Bragi가 답변을 정리하고 있습니다…": "Bragi is drafting a grounded response from live evidence…",
      "✓ 의도 확인": "✓ Intent",
      "◌ 실측 원장 조회": "◌ Live ledger",
      "✓ 실측 원장 확보": "✓ Live ledger ready",
      "◌ Bragi 답변 작성": "◌ Drafting reply",
      "리소스": "Resources",
      "연결": "Links",
      "오프라인 · 연결 확인 필요": "Offline · Check connection",
      "현재 조회 범위 보기": "View current query scope",
      "현재 조회 범위 상세": "Current query scope details",
      "현재 조회 범위": "Current query scope",
      "조회 범위": "Query scope",
      "조회 범위 선택": "Select query scope",
      "질문할 때 어떤 리소스 범위를 기준으로 조회하는지 확인합니다.":
        "Check which resource scope is used when querying operational data.",
      "질문할 때 이 범위 안의 리소스 현황, 인시던트, 운영 규칙, 감사 기록을 조회합니다.":
        "Queries resource posture, incidents, operating rules, and audit records within this scope.",
      "전체 관측 범위로 재설정": "Reset to full observation scope",
      "조회 범위 재설정": "Reset query scope",
      "조회 범위만 전체로 돌립니다. 대화나 질문은 삭제하지 않습니다.":
        "Resets only the query scope to full coverage. Conversations and drafts are preserved.",
      "범위 목록을 불러오지 못했습니다. 전달된 조회 범위는 유지됩니다.":
        "Could not load the scope list. The active query scope is preserved.",
      "실측 모드": "Live mode",
      "예시 모드": "Sample mode",
      "실측 우선 (Live)": "Live first (Live)",
      "예시 표본 (Sample)": "Simulated sample (Sample)",
      "현재 대화 추적 영수증 JSON 다운로드": "Download current chat trace receipt JSON",
      "추적 영수증 다운로드 (JSON)": "Download trace receipt (JSON)",
      "추적 다운로드": "Download trace",
      "추적 영수증 다운로드": "Download trace receipt",
      "현재 대화의 실행된 IQL·SQL 쿼리, 추론 단계, 출처 영수증을 JSON 파일로 저장합니다.":
        "Saves executed IQL/SQL queries, reasoning steps, and source receipts for this chat as JSON.",
      "이 턴의 IQL·SQL 쿼리와 출처 영수증을 JSON으로 내려받습니다.":
        "Downloads executed IQL/SQL queries and source receipts for this turn as JSON.",
      "추적 JSON": "Trace JSON",
      "현재 대화 링크 복사": "Copy current chat link",
      "대화 링크 복사": "Copy chat link",
      "대화 링크 공유": "Share chat link",
      "현재 대화의 고유 주소(?item=...)를 클립보드에 복사합니다.":
        "Copies the deep link (?item=...) for this conversation to the clipboard.",
      "이 대화의 고유 주소 복사": "Copy deep link to this chat",
      "우측 참고 자료 인스펙터 접기/펼치기": "Toggle right evidence inspector",
      "자료 패널 접기/펼치기": "Toggle evidence panel",
      "자료 패널": "Evidence panel",
      "참고 출처, 연결 상태, 리소스 계통과 감사 기록을 접거나 펼칩니다.":
        "Expands or collapses citations, source readiness, resource lineage, and audit activity.",

      // Welcome hero, KPIs, starters
      "대화 스레드": "Conversation thread",
      "예시 모드 활성 · 운영 시나리오와 조회 과정 표본":
        "Sample mode active · Operational scenario & query trace preview",
      "빠른 시작": "Quick start",
      "무엇을 점검할까요?": "What would you like to inspect?",
      "실측 운영 원장을 바로 조회해 실시간으로 답변하고, 확인한 IQL 쿼리와 참고 자료를 투명하게 보여줍니다.":
        "Queries the live operational ledger in real time and transparently shows verified IQL queries and evidence.",
      "실시간 원장 요약": "Live ledger summary",
      "관측 리소스": "Observed resources",
      "온톨로지 원장에 실측 등록된 클라우드 리소스 수입니다. 누르면 분포와 연결 관계를 바로 조회합니다.":
        "Live cloud resources registered in the ontology ledger. Click to inspect distribution and relationships.",
      "진행 인시던트": "Active incidents",
      "현재 열려 있는 운영 인시던트 건수입니다. 누르면 심각도와 우선 대응 항목을 요약합니다.":
        "Currently open operational incidents. Click to summarize severity and priority response items.",
      "승인 대기": "Pending approvals",
      "운영자의 최종 승인을 기다리는 변경 요청 건수입니다. 누르면 7대 안전장치 상태를 확인합니다.":
        "Change requests awaiting operator approval. Click to inspect the 7 safeguards posture.",
      "감사 기록": "Audit records",
      "무결성 해시로 연결된 2단계 운영 이력 누적 건수입니다. 누르면 최근 규칙과 활동을 추적합니다.":
        "Hash-chained two-phase audit records. Click to trace recent rules and operational activity.",
      "확인 중": "Checking",
      "미측정": "Not measured",
      "추천 질의": "Suggested prompts",
      "지금 대응할 인시던트 · 리스크 보기": "Inspect active incidents & risks",
      "진행 중인 인시던트의 대상 리소스, 심각도, 최근 감사 기록을 한눈에 정리합니다.":
        "Summarizes target resources, severity, and recent audit records for active incidents.",
      "승인 대기 항목 · 안전장치 점검": "Pending approvals & safeguards check",
      "담당자 승인이 필요한 변경 요청과 롤백·잠금 등 7대 안전장치 상태를 확인합니다.":
        "Reviews change requests awaiting approval and all 7 safeguards including rollback and target locks.",
      "리소스 연결 관계 · 계통 살펴보기": "Explore resource topology & lineage",
      "실측 리소스 간 의존성 그래프와 연결 상태를 IQL 조회 결과와 함께 보여줍니다.":
        "Shows live resource dependency graphs and connectivity alongside executed IQL queries.",
      "최근 감사 기록 · 규칙 변화 요약": "Recent audit records & rule activity",
      "최근 기록된 감사 활동과 발동된 운영 규칙, 제안된 조치를 시간순으로 정리합니다.":
        "Organizes recent audit activity, triggered operating rules, and proposed actions chronologically.",
      "KST 기준": "KST basis",
      "AI 운영 대화 기록": "AI operations conversation log",

      // Composer, slash popover, queue, attachment
      "최신 답변으로 이동": "Jump to latest answer",
      "최신 답변으로 ↓": "Latest answer ↓",
      "빠른 명령어": "Quick commands",
      "빠른 명령어 열기": "Open quick commands",
      "/risks, /approvals, /ontology, /trace 빠른 명령어 목록을 엽니다.":
        "Opens the quick command list for /risks, /approvals, /ontology, and /trace.",
      "· 지금 대응할 인시던트와 핵심 리스크를 표로 요약합니다":
        "· Summarizes active incidents and top risks in a table",
      "· 담당자 승인이 필요한 항목과 7대 안전장치를 확인합니다":
        "· Reviews pending operator approvals and the 7 safeguards",
      "· 리소스 연결 관계와 영향 범위를 실측 조회합니다":
        "· Queries live resource relationships and blast radius",
      "· 최근 감사 기록과 발동된 운영 규칙을 시간순으로 추적합니다":
        "· Traces recent audit records and triggered rules chronologically",
      "· 사용 가능한 빠른 명령어와 조회 전용 안전 규칙을 안내합니다":
        "· Explains available quick commands and read-only safety boundaries",
      "위험 · 대응": "Risk · Response",
      "리소스 계통": "Lineage",
      "감사 추적": "Audit trace",
      "사용 안내": "Help",
      "↑↓ 이동 · Enter 실행 · Tab 완성": "↑↓ Move · Enter Run · Tab Complete",
      "Esc 닫기": "Esc Close",
      "선택한 조회 범위가 연결되었습니다.": "Selected query scope attached.",
      "외부 화면에서 전달된 질문이 입력창에 준비되었습니다.":
        "A prompt passed from another view is ready in the input box.",
      "범위 해제": "Clear scope",
      "조회 범위 해제": "Clear query scope",
      "다음 실행": "Run next",
      "전체 취소": "Cancel all",
      "첨부 파일 제거": "Remove attachment",
      "첨부 제거": "Remove attachment",
      "첨부된 참고 파일을 제거합니다.": "Removes the attached reference file.",
      "운영 현황, 인시던트, 리소스 관계, 감사 기록을 자연스럽게 물어보세요... (/ 입력 시 빠른 명령)":
        "Ask about live posture, incidents, resource lineage, or audit records... (type / for commands)",
      "질문 입력": "Enter question",
      "참고 파일 첨부": "Attach reference file",
      "파일 첨부": "Attach file",
      "질문에 함께 참고할 로컬 파일을 첨부합니다.": "Attaches a local file name as reference context for your question.",
      "답변 방식": "Response mode",
      "단일 요약 또는 다중 관점 토론 방식을 선택합니다.": "Choose single summary or multi-perspective discussion mode.",
      "단일 요약은 핵심만 빠르게 정리하고, 다중 관점 토론은 탐지·계통·정책 관점을 함께 비교합니다.":
        "Single summary delivers a concise brief; discussion compares detection, lineage, and policy views.",
      "단일 요약": "Single summary",
      "다중 관점 토론": "Multi-agent discussion",
      "분석 깊이": "Analysis depth",
      "자동(자료 우선)은 실측 원장을 먼저 확인하고 필요 시 심층 분석합니다.":
        "Auto (evidence first) checks the live ledger first and escalates to deep analysis only when needed.",
      "자동(자료 우선)은 실측 원장 조회를 우선하며, 빠른 요약과 심층 분석을 직접 고를 수 있습니다.":
        "Prioritizes live ledger lookups, with manual options for quick summary or deep analysis.",
      "자동 (자료 우선)": "Auto (Evidence first)",
      "빠른 요약": "Quick summary",
      "심층 분석": "Deep analysis",
      "응답 중 새 질문 처리": "New prompt while streaming",
      "현재 답변이 나오는 동안 새 질문을 어떻게 처리할지 고릅니다.":
        "Choose how new prompts are handled while a response is streaming.",
      "완료 후 이어 묻기는 현재 답변을 끝까지 본 뒤 다음 질문을 실행하고, 중단 후 바로 묻기는 즉시 새 질문으로 전환합니다.":
        "Queue after current waits until the current answer finishes; interrupt & ask switches immediately.",
      "완료 후 이어 묻기": "Queue after current",
      "중단 후 바로 묻기": "Interrupt & ask now",
      "답변 생성 중지": "Stop generating response",
      "생성 중지 (Esc)": "Stop generation (Esc)",
      "생성 중지": "Stop generation",
      "현재 스트리밍 중인 답변 생성을 즉시 중지합니다 (Esc).":
        "Immediately stops the currently streaming response (Esc).",
      "질문 전송": "Send question",
      "전송 (Enter)": "Send (Enter)",
      "입력한 질문을 전송합니다 (Enter · 줄바꿈 Shift+Enter).":
        "Sends your prompt (Enter · Shift+Enter for newline).",
      "Enter 전송 · / 명령 · ⌘⇧N 새 대화": "Enter Send · / Commands · ⌘⇧N New chat",

      // Right inspector tabs & cards
      "자료 패널 닫기": "Close evidence panel",
      "패널 접기/닫기 (Esc)": "Collapse/close panel (Esc)",
      "우측 실측 자료 패널을 접거나 닫습니다 (Esc).": "Collapses or closes the right evidence inspector panel (Esc).",
      "자료 패널 탭": "Evidence panel tabs",
      "연결 · 환경": "Sources · Context",
      "계통 · 감사": "Lineage · Audit",
      "현재 대화": "Current chat",
      "인쇄 · PDF": "Print · PDF",
      "대화 인쇄 · PDF 저장": "Print chat · Save as PDF",
      "현재 화면에 불러온 대화를 브라우저 인쇄 화면에서 인쇄하거나 PDF로 저장합니다. 서버 데이터는 변경하지 않습니다.":
        "Prints or saves the loaded conversation as PDF via the browser dialog. Does not modify server data.",
      "실행 과정 · 조회 단계": "Execution trace · Query steps",
      "대기 중": "Idle",
      "질문을 보내면 확인한 IQL·원장 조회 수, 걸린 시간, 처리 요약이 이곳에 실시간 표시됩니다.":
        "Send a question to see executed IQL/ledger lookups, elapsed time, and processing summary in real time.",
      "질문을 전송하면 실행된 온톨로지 IQL · 원장 조회 수, 단계별 소요 시간, 조합 프롬프트 요약이 이곳에 실시간 표시됩니다.":
        "Send a question to view executed ontology IQL/ledger lookups, step durations, and prompt grounding summary in real time.",
      "단계별 실행 흐름": "Step-by-step execution flow",
      "실행 상태 범례": "Execution status legend",
      "✓ 완료 · ◌ 대기 ·: 미측정": "✓ Done · ◌ Idle · — Not measured",
      "시각 KST": "Time KST",
      "참고 출처 · 관련 화면": "Citations · Related views",
      "아직 수집된 인용 출처가 없습니다.": "No citations collected yet.",
      "아직 수집된 참고 출처가 없습니다. 질문을 보내면 확인 자료가 번호순으로 표시됩니다.":
        "No citations yet. Send a question to list verified evidence in numbered order.",
      "이 답변은 별도 출처 인용 없이 조회 경계 안내로 생성되었습니다.":
        "This response was generated as a read-only boundary notice without separate citations.",
      "인용 없음": "No citations",
      "안전 경계 · 승인 안내": "Safety boundary · Approval notice",
      "조회 전용": "Read-only",
      "승인 검토": "Approval review",
      "승인 대기열에서 확인": "Review in approval queue",
      "승인 대기열로 이동 →": "Open approval queue →",
      "관련 운영 화면 바로 이동": "Quick links to operations views",
      "인시던트 대응 현황": "Incident response",
      "온톨로지 인스턴스 그래프": "Ontology instance graph",
      "운영 이력 이력": "Operations audit history",
      "데이터 소스 준비 상태": "Data source readiness",
      "실측 데이터 소스와 최근 관측 시각을 지금 다시 조회합니다.":
        "Refreshes live data source readiness and latest observation timestamp now.",
      "소스 연결 상태를 조회하는 중입니다...": "Checking data source connectivity...",
      "데이터 소스 상태가 아직 측정되지 않았습니다.": "Data source readiness has not been measured yet.",
      "데이터 소스 상태를 조회하지 못했습니다.": "Failed to query data source readiness.",
      "관측 요약": "Observation summary",
      "Live · 실측": "Live · Measured",
      "Live · 미측정": "Live · Not measured",
      "데이터 출처": "Data source",
      "최근 관측 시각 (KST)": "Latest observation (KST)",
      "실행 권한": "Execution authority",
      "조회 전용 · 실측 자료": "Read-only · Live evidence",
      "기술 메타 보기": "View technical metadata",
      "연결 정보 확인 중...": "Checking connection metadata...",
      "연결 정보 조회 대기": "Awaiting connection metadata",
      "연결 메타데이터": "Connection metadata",
      "Sample · Live 연결 메타데이터는 표시하지 않습니다":
        "Sample · Live connection metadata is hidden",
      "Sample 시뮬레이션 (실측 DB 격리됨)": "Sample simulation (isolated from live DB)",
      "Sample 격리": "Sample isolated",
      "Sample 시뮬레이션 모드 (실측 DB 격리됨) · Live로 전환하면 실측 데이터 소스가 표시됩니다.":
        "Sample simulation mode (isolated from live DB) · Switch to Live to inspect real data sources.",
      "운영 AI 서비스 (실측)": "Operations AI service (Live)",
      "로컬 실측 DB 직접 조회": "Direct local live DB query",
      "로컬 실측 원장": "Local live ledger",
      "미연결 · 오프라인 대기": "Disconnected · Offline standby",
      "계통 노드 미리보기": "Lineage node preview",
      "질문을 보내거나 리소스를 선택하면 연결된 계통 노드가 이곳에 표시됩니다.":
        "Send a question or select a resource to preview connected lineage nodes here.",
      "표시할 계통 노드가 아직 없습니다. 리소스 이름으로 질문해 보세요.":
        "No lineage nodes to display yet. Try asking about a specific resource name.",
      "최근 감사 활동": "Recent audit activity",
      "전체 보기 →": "View all →",
      "실측 감사 요약을 확인 중입니다...": "Checking live audit summary...",
      "최근 감사 활동이 없습니다.": "No recent audit activity.",
      "실측 운영 이력이 아직 연결되지 않았습니다.": "Live operations history is not connected yet.",

      // Detail drawer, inline recovery, table tools, turn enhancements
      "상세 보기": "Details",
      "상세 정보": "Details",
      "원본 화면에서 보기 →": "Open in source view →",
      "해당 화면으로 이동 →": "Open view →",
      "해당 도메인에서 열기 →": "Open in domain →",
      "온톨로지 화면에서 탐색 →": "Explore in Ontology →",
      "운영 이력에서 보기 →": "View in Audit History →",
      "기술 상세 보기": "View technical details",
      "기술 상세": "Technical details",
      "구문 강조기 미준비 · 원문 표시": "Syntax highlighter unavailable · Showing plain source",
      "표 복사": "Copy table",
      "표 마크다운 복사": "Copy table as Markdown",
      "표 내용을 마크다운 형식으로 클립보드에 복사합니다.": "Copies the table content to clipboard in Markdown format.",
      "CSV 다운로드": "Download CSV",
      "표 데이터를 CSV 파일로 다운로드합니다.": "Downloads the table data as a CSV file.",
      "읽기 전용 · Safe": "Read-only · Safe",
      "질문 의도 · 조회 범위 확인": "Intent & query scope check",
      "질문 목적과 대상 리소스 범위를 판별합니다.": "Identifies the question goal and target resource scope.",
      "온톨로지 IQL · 원장 조회": "Ontology IQL & ledger lookup",
      "온톨로지 IQL과 인시던트 · 운영 이력에서 자료를 수집합니다.":
        "Collects live evidence from ontology IQL, incidents, and audit history.",
      "운영 규칙 · 안전 경계 대조": "Operating rules & safety boundary check",
      "발동된 정책 규칙과 조회 전용 경계를 확인합니다.":
        "Verifies triggered policy rules and the read-only boundary.",
      "자료 정리 · 답변 생성": "Evidence synthesis & response",
      "확인된 출처 번호와 함께 답변을 실시간 스트리밍합니다.":
        "Streams the answer in real time with numbered citations.",
      "실측 자료 수집 및 답변 구성 단계입니다.": "Live evidence collection and answer assembly step.",
      "지연 미측정": "Latency not measured",
      "참고 자료": "Reference",
      "운영 자료": "Ops evidence",
      "규칙 · 정책": "Rules · Policy",
      "온톨로지": "Ontology",
      "출처 분류": "Source category",
      "이동 대상": "Target route",
      "실측 운영 원장에서 확인한 참고 자료입니다.": "Reference evidence verified in the live operational ledger.",
      "온톨로지 관계 그래프에서 관측된 리소스 노드입니다.": "Resource node observed in the ontology relationship graph.",
      "운영 이력에 기록된 운영 활동입니다.": "Operational activity recorded in the audit ledger.",
      "기록 시각 (KST)": "Recorded at (KST)",
      "대상 리소스": "Target resource",
      "활성 범위": "Active scope",
      "유형": "Type",
      "역할": "Role",
      "연결 리소스": "Connected resource",
      "상태": "Status",
      "정상": "Healthy",
      "정상 응답 중": "Responding normally",
      "미연결 · 대기": "Disconnected · Standby",
      "측정 방식": "Measurement",
      "실측 원장 조회": "Live ledger query",
      "채팅 자료 조회에 사용되는 운영 데이터 소스입니다.": "Operational data source used for chat evidence lookups.",

      // Toasts, confirmations, and error cards
      "저장할 추적 기록이 아직 없습니다": "No trace records available to export yet",
      "추적 영수증 JSON을 저장했습니다": "Saved trace receipt JSON",
      "표를 마크다운으로 복사했습니다": "Copied table as Markdown",
      "표를 복사하지 못했습니다": "Could not copy table",
      "표 데이터를 CSV로 저장했습니다": "Saved table data as CSV",
      "이 대화의 고유 주소를 클립보드에 복사합니다.": "Copies the deep link for this conversation to the clipboard.",
      "이 단계의 확인 가능한 기록이 아직 없습니다": "No inspectable record is available for this step yet",
      "브라우저 설정을 저장하지 못했습니다": "Could not save browser preferences",
      "대화 고정을 해제했습니다": "Unpinned conversation",
      "대화를 상단에 고정했습니다": "Pinned conversation to top",
      "대화 고정 변경을 저장하지 못했습니다": "Could not save pin state",
      "검색 · 필터를 초기화했습니다": "Reset search & filters",
      "대화는 삭제되었지만 목록을 갱신하지 못했습니다": "Chat deleted, but failed to refresh the list",
      "대화 삭제가 완료되었습니다": "Conversation deleted",
      "삭제하지 못했습니다. 대화를 목록에 복원했습니다": "Delete failed. Restored conversation to the list",
      "삭제를 예약했습니다. 5초 안에 실행 취소할 수 있습니다": "Scheduled for deletion. Undo within 5 seconds",
      "대화 삭제를 취소했습니다": "Cancelled conversation deletion",
      "대화 삭제 확인": "Confirm conversation deletion",
      "이 대화 삭제 예약": "Schedule deletion",
      "선택한 대화 상태가 변경되었습니다. 다시 확인해 주세요": "Conversation state changed. Please review again",
      "새 대화를 시작했습니다": "Started a new conversation",
      "새 대화 시작 확인": "Confirm starting a new chat",
      "저장된 대화는 보관합니다. 현재 답변을 중지하고 작성 중인 질문, 참고 파일명, 예약 질문을 초기화합니다.":
        "Saved chats are preserved. This stops the active response and clears the draft, attachment, and queue.",
      "작성 내용 초기화 후 새 대화": "Clear draft & start new chat",
      "작성 내용이나 대화 상태가 변경되었습니다. 다시 확인해 주세요": "Draft or chat state changed. Please confirm again",
      "실측 연결 상태를 새로고침했습니다": "Refreshed live source connectivity",
      "대화 고유 링크(?item=session:…)를 복사했습니다": "Copied conversation deep link (?item=session:…)",
      "링크를 복사하지 못했습니다. 주소창에서 직접 복사해 주세요": "Could not copy link. Copy directly from the address bar",
      "불러온 대화가 있어야 인쇄할 수 있습니다. 답변 생성 중에는 완료 후 다시 시도해 주세요":
        "Load a conversation before printing. Wait for active generation to finish.",
      "브라우저 인쇄 화면에서 인쇄 또는 PDF 저장을 선택해 주세요":
        "Choose Print or Save as PDF in the browser print dialog",
      "조회 범위를 전체 관측 범위로 재설정했습니다": "Reset query scope to full observation scope",
      "조회 범위 주소를 갱신하지 못했습니다": "Could not update the scope URL parameter",
      "응답 생성을 중지했습니다": "Stopped response generation",
      "첨부 파일을 제거했습니다": "Removed attachment",
      "현재 답변을 중단하고 새 질문으로 전환합니다": "Interrupting current answer and switching to new question",
      "예약 질문 취소 확인": "Confirm removing queued question",
      "이 예약 질문 취소": "Remove queued question",
      "이 예약만 취소": "Remove only this queued item",
      "예약 질문을 취소했습니다": "Removed queued question",
      "예약 상태가 이미 변경되었습니다": "Queue state has already changed",
      "현재 답변이 끝난 뒤 실행할 수 있습니다": "Available after the current response completes",
      "실행할 예약 질문이 없습니다": "No queued questions to run",
      "다음 예약 질문을 전송합니다": "Sending next queued question",
      "예약 질문 전체 취소 확인": "Confirm cancelling all queued questions",
      "예약 질문 전체 취소": "Cancel all queued questions",
      "예약 목록이 변경되었습니다. 다시 확인해 주세요": "Queue changed. Please review again",
      "예약된 질문을 모두 취소했습니다": "Cancelled all queued questions",
      "예약 대기열이 가득 찼습니다 (최대 8건)": "Question queue is full (up to 8 pending)",
      "응답 내용이 비어 있습니다": "Response body was empty",
      "요청을 완료하지 못했습니다": "Could not complete request",
      "대화 이력을 불러오지 못했습니다": "Failed to load conversation history",
      "필요하면 같은 질문을 다시 보내거나 새 질문을 입력할 수 있습니다.":
        "You can resend the same question or enter a new one.",
      "같은 질문 다시 보내기": "Resend question",
      "실시간 답변 스트림에 연결하지 못했습니다": "Could not connect to live response stream",
      "채팅 스트리밍 엔진이 로드되지 않았습니다.": "Chat streaming engine is not loaded.",

      // CHAT_BUTTON_HELP & annotateChatButton tooltips
      "저장된 대화는 보관합니다. 작성 중인 질문이나 예약이 있으면 초기화 전에 확인합니다.":
        "Preserves saved chats. Confirms before clearing any draft or queued prompts.",
      "목록의 검색어와 분류만 초기화합니다. 저장된 대화는 삭제하지 않습니다.":
        "Resets only list search and category filters. Saved chats are not deleted.",
      "목록의 검색어와 분류만 초기화합니다. 대화는 삭제하지 않습니다.":
        "Resets only list search and category filters. Conversations are not deleted.",
      "대화 삭제 실행 취소": "Undo chat deletion",
      "5초 유예 중인 삭제를 취소하고 대화를 목록에 복원합니다.":
        "Cancels the 5-second pending deletion and restores the chat to the list.",
      "다음 예약 질문 실행": "Run next queued question",
      "일시 중지된 예약에서 첫 질문 한 건을 지금 전송합니다.":
        "Sends the first paused queued question now.",
      "확인 후 아직 전송하지 않은 예약 질문만 제거합니다. 현재 답변은 중지하지 않습니다.":
        "After confirmation, removes unsent queued questions without stopping the current answer.",
      "조회 범위를 전체로 돌립니다. 대화와 작성 중인 질문은 유지합니다.":
        "Resets query scope to full coverage while keeping your chat and draft.",
      "대화 스레드의 맨 아래로 이동합니다.": "Scrolls to the bottom of the conversation thread.",
      "선택한 대화를 다시 열 수 있는 주소를 클립보드에 복사합니다.":
        "Copies a link that reopens the selected conversation.",
      "참고 파일명 연결": "Attach reference filename",
      "파일 이름을 질문의 참고 정보로 연결합니다. 파일 내용은 업로드하지 않습니다.":
        "Attaches only the file name as reference context; file contents are not uploaded.",
      "참고 파일명 제거": "Remove reference filename",
      "연결한 파일 이름만 제거합니다. 로컬 파일은 삭제하지 않습니다.":
        "Removes only the attached file name; your local file is untouched.",
      "상세 보기 닫기": "Close details",
      "변경을 확인하지 않고 상세 드로어를 닫습니다.": "Closes the detail drawer without confirming changes.",
      "연결 상태 새로고침": "Refresh connectivity",
      "현재 조회 범위의 데이터 연결 상태를 다시 조회합니다.": "Re-queries data source connectivity for the current scope.",
      "대화 열기": "Open chat",
      "선택한 대화의 이력과 관련 자료를 불러옵니다.": "Loads the selected conversation history and evidence.",
      "대화 고정 전환": "Toggle pin",
      "이 브라우저에서 대화를 목록 상단에 고정하거나 해제합니다.":
        "Pins or unpins this conversation at the top of the list in this browser.",
      "대화 삭제 검토": "Review chat deletion",
      "삭제 확인 화면을 엽니다. 확인 후에도 5초 동안 실행 취소할 수 있습니다.":
        "Opens deletion confirmation. You can still undo within 5 seconds after confirming.",
      "목록 다시 조회": "Retry list fetch",
      "실패한 대화 목록 조회를 다시 시도합니다.": "Retries fetching the conversation list.",
      "관련 기록 펼치기 · 접기": "Expand/collapse references",
      "관련 운영 기록의 표시 개수만 변경합니다.": "Changes only how many reference records are displayed.",
      "코드 원문 복사": "Copy source code",
      "답변 복사": "Copy answer",
      "클립보드가 지원되지 않습니다. 내용을 직접 선택해 복사해 주세요.":
        "Clipboard API is unavailable. Select and copy the text manually.",
      "선택한 내용을 클립보드에 복사합니다.": "Copies the selected content to the clipboard.",
      "실행 단계": "Execution step",
      "이 단계의 이동 가능한 상세 기록이 아직 없어 버튼을 사용할 수 없습니다.":
        "No inspectable step record is available yet.",
      "이 단계에 기록된 자료나 응답 위치로 이동합니다.":
        "Jumps to the recorded evidence or response section for this step.",
      "선택한 분류로 대화 목록을 조회합니다. 대화는 삭제하지 않습니다.":
        "Filters the conversation list by category without deleting any chats.",
      "선택한 자료 패널을 표시합니다. 질문을 전송하거나 리소스를 변경하지 않습니다.":
        "Shows the selected inspector tab without sending prompts or mutating resources.",
      "이 조회 명령의 질문을 즉시 전송합니다. 리소스 변경은 실행하지 않습니다.":
        "Sends this read-only command prompt immediately without mutating resources.",
      "표시된 예시 질문을 즉시 전송합니다. 리소스 변경은 실행하지 않습니다.":
        "Sends this starter prompt immediately without mutating resources.",
      "확인 후 이 예약 질문만 취소합니다. 현재 답변은 유지합니다.":
        "After confirmation, removes only this queued item while keeping the active answer.",
      "상세 자료": "Evidence detail",
      "선택한 자료의 출처와 기술 상세를 드로어에서 확인합니다.":
        "Inspects source provenance and technical details in the drawer.",
      "참조한 내용 펼치기 · 접기": "Toggle references",
      "이 답변에 기록된 조회와 인용 출처를 펼치거나 접습니다.":
        "Expands or collapses recorded lookups and citations for this answer.",
      "도움됨": "Helpful",
      "도움됨 표시": "Mark as helpful",
      "이 화면에서 긍정 피드백을 선택하거나 해제합니다. 서버에 영구 저장하지 않습니다.":
        "Toggles positive feedback in this view only; not persisted to the server.",
      "보완 필요": "Needs work",
      "보완 필요 표시": "Flag for improvement",
      "이 화면에서 보완 요청을 선택하거나 해제합니다. 서버에 영구 저장하지 않습니다.":
        "Toggles improvement feedback in this view only; not persisted to the server.",
      "다시 질문": "Ask again",
      "같은 질문 다시 전송": "Resend question",
      "이 답변의 원래 질문을 즉시 다시 전송합니다.": "Immediately resends the original prompt for this answer.",
      "기술 상세 ⌄": "Technical details ⌄",
      "기술 상세 펼치기 · 접기": "Toggle technical details",
      "이 답변의 요청·세션·출처 메타데이터를 펼치거나 접습니다.":
        "Expands or collapses request, session, and provenance metadata for this answer.",
      "실패한 요청을 다시 시도합니다.": "Retries the failed request.",
      "위에 설명된 변경만 확인하고 실행합니다. 닫기나 Esc는 변경을 취소합니다.":
        "Confirms and executes only the action described above. Close or Esc cancels.",
      "선택한 Sample 시나리오를 표시합니다. Live 요청은 전송하지 않습니다.":
        "Displays the selected Sample scenario without sending Live requests.",

      // Rust API (`domains/chat.rs`, `repos/chat.rs`) exact labels & notices
      "온톨로지 · 리소스 인벤토리": "Ontology · Resource Inventory",
      "운영 이력 (2단계 무결성 검증)": "Audit History (2-Phase Integrity Verified)",
      "감사 로그 (2단계 · SHA-256)": "Audit Log (2-Phase · SHA-256)",
      "인시던트 · 승인 연계 현황": "Incidents · Approval Linkage",
      "운영 규칙 (MCSB / WARA)": "Operating Rules (MCSB / WARA)",
      "지식 관리 · 운영 문서": "Knowledge Base · Runbooks",
      "focus-cost-export (비용 내보내기)": "focus-cost-export (Cost Export)",
      "operator-service 미연결 (0으로 대체하지 않음)": "operator-service disconnected (never substituted with 0)",
      "operator-service 미연결": "operator-service disconnected",
      "운영 서비스 미연결": "Operations service disconnected",
      "데이터 없음 (미수집 · 0 대체 금지)": "No data (uncollected · never substituted with 0)",
      "조회 전용 · 승인 안내": "Read-only · Approval notice",
      "AI 채팅은 조회 전용으로 동작하며, 변경 작업은 7대 안전장치 검증 후 승인 대기열에서만 실행할 수 있습니다.":
        "AI Chat operates in read-only mode. Mutations execute only through the Approval Queue after verifying all 7 safeguards.",
      "AI 채팅에서는 직접 변경하지 않으며, 7대 안전장치 확인 후 승인 대기열에서 승인해야 실행됩니다.":
        "AI Chat never mutates resources directly; changes execute only after Approval Queue review of all 7 safeguards.",
      "AI 채팅에서는 직접 변경을 실행하지 않으며, 7대 안전장치 확인 후 승인 대기열에서 승인해야 실행됩니다.":
        "AI Chat never mutates resources directly; changes execute only after Approval Queue review of all 7 safeguards.",
      "직접 변경이 차단되었습니다. 아래 버튼으로 승인 대기열(/operations/hil-queue)로 이동해 정식 승인 절차를 진행하세요.":
        "Direct mutation was blocked. Open the Approval Queue (/operations/hil-queue) below to follow the formal approval workflow.",
      "질문 의도 · 대화 맥락 확인": "Intent & conversation context check",
      "실시간 답변 출력": "Live response streaming",
      "리소스 현황 · 연결 관계 조회": "Resource posture & relationship query",
      "운영 규칙 · 인시던트 · 감사 기록 대조": "Operating rules, incidents & audit cross-check",
      "자료 정리 · 답변 설계": "Evidence synthesis & answer planning",
      "내용 확인 · 실시간 답변 출력": "Verification & live response streaming",
      "온톨로지 · 활성 스코프": "Ontology · Active scope",
      "중단 조건": "Stop condition",
      "롤백 검증": "Tested rollback",
      "영향 범위 제한": "Blast-radius limit",
      "드라이런 통과": "Dry-run passed",
      "논리 타깃 잠금": "Logical target lock",
      "멱등성 키": "Idempotency key",
      "2단계 감사": "Two-phase audit",
      "복사됨": "Copied",
      "복사 불가": "Copy unavailable",
      "응답 준비 중": "Preparing response",
      "원문 SQL (서버 실행문)": "Raw SQL (server-executed)",
      "읽기 전용 · SQL 기준 표현": "Read-only · SQL representation",
      "답변이 도움이 되었음": "Answer was helpful",
      "출처·정확도 보완 필요": "Needs better sources or accuracy",
      "긍정 피드백을 기록했습니다.": "Recorded helpful feedback.",
      "보완 요청 피드백을 기록했습니다.": "Recorded improvement feedback.",
      "피드백 선택을 해제했습니다.": "Cleared feedback selection.",
      "요청 ID": "Request ID",
      "세션 ID": "Session ID",
      "측정 상태": "Measurement state",
      "정책 경계": "Policy boundary",
      "응답 모델": "Model",
      "기록 시각": "Recorded at",
      "Odin (지식·오케스트레이션)": "Odin (Knowledge & Orchestration)",
      "Huginn (인벤토리 수집기)": "Huginn (Inventory Collector)",
      "Heimdall (관측 수집기)": "Heimdall (Telemetry Observer)",
      "Forseti (정책 심의 엔진)": "Forseti (Policy Engine)",
      "Var (위험·승인 심사기)": "Var (Risk & Approval Gate)",
      "Thor (격리 실행기)": "Thor (Isolated Executor)",
      "Vidar (실행 효과 검증기)": "Vidar (Effect Verifier)",
      "Bragi (운영 설명 어시스턴트)": "Bragi (Ops Explanation Assistant)",
      "Njord (비용 거버넌스 분석기)": "Njord (Cost Governance)",
      "Freyr (예측·용량 분석기)": "Freyr (Forecast & Capacity)",
      "Loki (카오스·복원력 검증기)": "Loki (Chaos & Resilience)",
      "Mimir (규칙 평가기)": "Mimir (Rule Evaluator)",
      "Muninn (온톨로지 저장소)": "Muninn (Ontology Store)",
      "Saga (운영 이력)": "Saga (Audit History)",
      "Norns (학습·지식 증류기)": "Norns (Learning & Distillation)",
      "Azure 수집·전달 어댑터": "Azure Delivery Adapter",
      "Kubernetes 수집·전달 어댑터": "Kubernetes Delivery Adapter",
      "PostgreSQL 원장 어댑터": "PostgreSQL Ledger Adapter",
      "LLM 추론 어댑터": "LLM Inference Adapter",
      "승인 전달 어댑터": "Approval Delivery Adapter",
      "FDAI 수집·전달 어댑터": "FDAI Delivery Adapter",
      "T0 OPA 정책 규칙 평가": "T0 OPA policy rule evaluation",
      "정책·이상 항목 탐지": "Policy & anomaly finding detected",
      "인벤토리 동기화": "Inventory sync",
      "정기 관측 캠페인": "Scheduled observation campaign",
      "AKS 비공개 클러스터 구성 기준": "AKS private cluster requirement",
      "스토리지 프라이빗 엔드포인트 필수 기준": "Storage private endpoint requirement",
      "프라이빗 엔드포인트 필수 기준": "Private endpoint requirement",
      "인시던트 운영 원장 복원": "Incident ledger hydration",
      "연관 감사 이력 대조": "Related audit history lookup",
      "대화 전달 원장 복원": "Delivery ledger hydration",
      "연관 운영 이력 타임라인": "Related operations audit timeline",
      "대화 고유 URL(/chat/sessions/…)을 복사했습니다": "Copied unique conversation URL (/chat/sessions/…)",
      "링크 복사": "Copy link",
      "링크 복사됨": "Link copied",
      "리포트 저장": "Save report",
      "리포트 저장됨": "Report saved",
      "리포트 저장 실패": "Failed to save report",
      "리포트 보기 →": "Open reports →",
      "쿼리 복사": "Copy query",
      "안전 버전 메모리": "Safe versioned memory",
    };

    const CHAT_I18N_RULES = [
      // Counters & units
      [/^(\d[\d,]*)건$/, (_, n) => `${n}`],
      [/^(\d[\d,]*)개$/, (_, n) => `${n}`],
      [/^(\d[\d,]*)턴$/, (_, n) => `${n} turns`],
      [/^(\d[\d,]*)턴 · 실측 저장$/, (_, n) => `${n} turns · Live saved`],
      [/^대화 (\d[\d,]*)턴 · (.+)$/, (_, n, rest) => `${n} turns · ${rest}`],
      [/^대화 (\d[\d,]*)턴$/, (_, n) => `${n} turns`],
      [/^(\d[\d,]*) \/ (\d[\d,]*) 정상$/, (_, ok, total) => `${ok} / ${total} healthy`],
      [/^(\d[\d,]*) \/ (\d[\d,]*)자$/, (_, cur, max) => `${cur} / ${max} chars`],
      [/^(\d[\d,]*)행 · 헤더 클릭 정렬$/, (_, n) => `${n} rows · Click header to sort`],
      [/^(\d+(?:\.\d+)?)초$/, (_, s) => `${s}s`],
      [/^(\d+)단계 · (.+)$/, (_, n, dur) => {
        const d = dur === "지연 미측정" ? "Latency not measured" : dur.replace(/^(\d+(?:\.\d+)?)초$/, "$1s");
        return `${n} steps · ${d}`;
      }],
      [/^단계 (\d+)$/, (_, n) => `Step ${n}`],
      [/^조회 코드 (\d+)건 보기$/, (_, n) => `View ${n} query snippet${n === "1" ? "" : "s"}`],
      [/^조회 쿼리 (\d+)건$/, (_, n) => `${n} queries`],
      [/^조회 (\d+)$/, (_, n) => `Query ${n}`],
      [/^더 보기 \(\+(\d+)건\)$/, (_, n) => `Show more (+${n})`],

      // Queue & delete countdown & notices
      [/^예약된 질문 (\d+)건$/, (_, n) => `${n} queued question${n === "1" ? "" : "s"}`],
      [/^응답 중지됨 · 예약된 질문 (\d+)건 보관 중$/, (_, n) => `Paused · ${n} queued question${n === "1" ? "" : "s"} kept`],
      [/^예약된 질문 (\d+)건 · 현재 답변 완료 후 순서대로 실행됩니다$/, (_, n) => `${n} queued · Will run in order after current answer`],
      [/^(\d+)번 예약 질문 취소$/, (_, n) => `Cancel queued question #${n}`],
      [/^예약 대기열에 추가했습니다 \((\d+)건\)$/, (_, n) => `Added to queue (${n} pending)`],
      [/^현재 응답을 중지했습니다 · 예약 (\d+)건 보관됨$/, (_, n) => `Stopped current response · ${n} queued kept`],
      [/^아직 전송하지 않은 예약 질문 (\d+)건을 제거합니다\. 현재 답변과 저장된 대화는 유지합니다\.$/, (_, n) =>
        `Removes ${n} unsent queued question${n === "1" ? "" : "s"}. Active answer and saved chats are preserved.`],
      [/^'(.+)' 삭제 예약 \((\d+)초 내 취소 가능\)$/, (_, title, sec) => `Deleting '${title}' (undo within ${sec}s)`],
      [/^'(.+)'의 저장된 이력을 삭제합니다\. 확인 후 5초 동안 실행 취소할 수 있습니다\.$/, (_, title) =>
        `Deletes saved history for '${title}'. You can undo within 5 seconds after confirming.`],
      [/^저장된 대화 (\d+)턴 · 위로 스크롤해 이전 질문을 확인하거나 하단 버튼으로 최신 답변으로 이동하세요\.$/, (_, n) =>
        `${n} saved turns · Scroll up for earlier questions or use the bottom button to jump to the latest answer.`],
      [/^질문은 최대 (\d[\d,]*)자까지 입력할 수 있습니다$/, (_, max) => `Questions can be up to ${max} characters.`],

      // Filter, scope, toast prefixes
      [/^연결된 조회 범위: (.+)$/, (_, label) => `Attached query scope: ${label}`],
      [/^AI 채팅 · (.+)$/, (_, label) => `AI Chat · ${label === "전체 관측 범위" ? "Full observation scope" : label}`],
      [/^대상: (.+)$/, (_, target) => `Target: ${target}`],
      [/^답변 방식: (.+)$/, (_, mode) => `Response mode: ${mode === "다중 관점 토론" ? "Multi-agent discussion" : "Single summary"}`],
      [/^분석 깊이: (.+)$/, (_, tier) => {
        const map = { "자동 (자료 우선)": "Auto (Evidence first)", "빠른 요약": "Quick summary", "심층 분석": "Deep analysis" };
        return `Analysis depth: ${map[tier] || tier}`;
      }],
      [/^파일 첨부됨: (.+)$/, (_, name) => `Attached file: ${name}`],
      [/^‘(.+)’ 조건에 맞는 예시 시나리오가 없습니다\.$/, (_, q) => `No sample scenarios match '${q}'.`],
      [/^‘(.+)’ 검색어와 선택한 분류에 맞는 대화가 없습니다\.$/, (_, q) => `No conversations match '${q}' in the selected category.`],
      [/^(.+) 분류$/, (_, lbl) => {
        const map = { "전체": "All", "내 대화": "My chats", "인시던트": "Incidents", "거버넌스": "Governance" };
        return `${map[lbl] || lbl} category`;
      }],
      [/^(.+) 고정 해제$/, (_, title) => `Unpin ${title}`],
      [/^(.+) 상단 고정$/, (_, title) => `Pin ${title} to top`],
      [/^(.+) 이름 변경$/, (_, title) => `Rename ${title}`],
      [/^(.+) 대화 삭제$/, (_, title) => `Delete chat ${title}`],
      [/^(.+) 준비 상태$/, (_, name) => `${name} readiness`],
      [/^고정 · (.+)$/, (_, rest) => `Pinned · ${rest}`],

      // Inspector evidence summary
      [/^실측 원장 조회 (\d+)건 \(IQL · 원장\)(?: · 입력 분량 약 (\d[\d,]*)토큰)?을 확인했습니다\. 답변 위 실행 기록 바를 펼치면 IQL 조회문과 단계별 처리 과정을 바로 볼 수 있습니다\.$/,
        (_, n, tok) => tok
          ? `Verified ${n} live ledger lookup${n === "1" ? "" : "s"} (IQL · Ledger) · ~${tok} input tokens. Expand the run record bar above the answer to inspect IQL queries and steps.`
          : `Verified ${n} live ledger lookup${n === "1" ? "" : "s"} (IQL · Ledger). Expand the run record bar above the answer to inspect IQL queries and steps.`],
      [/^실측 확인 단계 (\d+)건(?: · 입력 분량 약 (\d[\d,]*)토큰)?을 확인했습니다\. 답변 위 실행 기록 바를 펼치면 IQL 조회문과 단계별 처리 과정을 바로 볼 수 있습니다\.$/,
        (_, n, tok) => tok
          ? `Verified ${n} live check step${n === "1" ? "" : "s"} · ~${tok} input tokens. Expand the run record bar above the answer to inspect IQL queries and steps.`
          : `Verified ${n} live check step${n === "1" ? "" : "s"}. Expand the run record bar above the answer to inspect IQL queries and steps.`],

      // Error recovery details
      [/^일시적인 네트워크 지연 또는 서버 응답 오류\((.+)\)가 발생했습니다\.$/, (_, err) =>
        `A transient network delay or server error (${err === "연결 실패" ? "Connection failed" : err}) occurred.`],
      [/^백엔드 응답 지연 또는 네트워크 오류\((.+)\)가 발생했습니다\. 연결 상태를 확인한 뒤 다시 시도해 주세요\.$/, (_, err) =>
        `A backend delay or network error (${err === "연결 실패" ? "Connection failed" : err}) occurred. Check connectivity and retry.`],

      // Rust API (`repos/chat.rs`, `domains/chat.rs`) dynamic strings
      [/^로컬 DB 실측 · 전체 엔티티 (\d[\d,]*)건 \(Azure 리소스 (\d[\d,]*)건\) · 관계 (\d[\d,]*)건 · 연결률 (.+)$/,
        (_, total, azure, links, pct) => `Local live DB · ${total} entities (${azure} Azure resources) · ${links} links · ${pct === "미측정" ? "Not measured" : pct} connected`],
      [/^로컬 DB 실측 · 감사 기록 (\d[\d,]*)건 · 해시 체인 검증됨$/,
        (_, n) => `Local live DB · ${n} audit records · Hash chain verified`],
      [/^로컬 DB 실측 · 인시던트 (\d[\d,]*)건 \(진행 중 (\d[\d,]*)건\) · 승인 대기 (\d[\d,]*)건$/,
        (_, total, active, hil) => `Local live DB · ${total} incidents (${active} active) · ${hil} pending approvals`],
      [/^로컬 DB 실측 · 운영 규칙 (\d[\d,]*)건 · 정책 아티팩트 (\d[\d,]*)건 · 액션 유형 (\d[\d,]*)건$/,
        (_, rules, pol, act) => `Local live DB · ${rules} rules · ${pol} policy artifacts · ${act} action types`],
      [/^로컬 DB 실측 · 비용 내보내기 리소스 (\d[\d,]*)건$/,
        (_, n) => `Local live DB · ${n} cost export resources`],
      [/^승인 대기열 안내 \((.+)\)$/, (_, target) => `Approval Queue Notice (${target})`],
      [/^승인 검토 초안 \((.+)\)$/, (_, target) => `Approval Review Draft (${target})`],
      [/^참고 출처 (\d[\d,]*)건 연결 · (\d[\d,]*)개 구간 실시간 출력 완료$/,
        (_, cites, chunks) => `${cites} citations linked · Streamed in ${chunks} chunks`],
      [/^(.+) · 추정 입력 약 (\d[\d,]*) 토큰 · 이전 대화 (\d[\d,]*)건 반영$/,
        (_, route, tok, hist) => `${route} · ~${tok} est. input tokens · ${hist} prior turns`],
      [/^'(.+)' 질문 분류 · 조회 범위\((.+)\) · 조회 전용 경계 확인$/,
        (_, intent, scope) => `Intent '${intent}' · Scope (${scope}) · Read-only boundary verified`],
      [/^'(.+)' 대화 분류 · 이전 대화 (\d[\d,]*)건 반영 · 원장 조회 생략$/,
        (_, intent, hist) => `Intent '${intent}' · ${hist} prior turns · Ledger lookup skipped`],
      [/^(.+) · (\d[\d,]*)개 구간 출력 완료$/,
        (_, mode, chunks) => `${mode} · Streamed in ${chunks} chunks`],
      [/^(.+) 대화 알림 \((.+)\)$/, (_, ch, meta) => `${ch} chat notification (${meta})`],
      [/^(.+) · 운영 안내 \((.+)\)$/, (_, ch, ts) => `${ch} · Operations notice (${ts})`],
      [/^(.+) · 운영 상태 안내 전달 완료$/, (_, ch) => `${ch} · Operations posture notice delivered`],
      [/^대화 전달 · (.+)$/, (_, ch) => `Chat delivery · ${ch}`],
      [/^참고 출처 (\d+) 보기$/, (_, n) => `View citation ${n}`],
      [/^추정 ~(\d[\d,]*) 토큰$/, (_, n) => `Est. ~${n} tokens`],
      [/^이전 대화 (\d[\d,]*)턴$/, (_, n) => `${n} prior turns`],
      [/^실측 자료 확보 \(리소스 (\d[\d,]*)건 · 인시던트 (\d[\d,]*)건 · 감사 (\d[\d,]*)건\) · Bragi 답변 작성 중…$/,
        (_, res, inc, aud) => `Live evidence ready (${res} resources · ${inc} incidents · ${aud} audits) · Drafting Bragi response…`],
      [/^실측 자료 기반 Bragi 답변 작성 중… \((\d+(?:\.\d+)?)초\)$/,
        (_, s) => `Drafting Bragi response from live evidence… (${s}s)`],
      [/^✓ 실측 원장 \((\d+)ms\)$/, (_, ms) => `✓ Live ledger (${ms}ms)`],
      [/^우선 확인 인시던트: (.+)$/, (_, inc) => `Priority incident: ${inc}`],
      [/^(.+?)\s+대상에서\s+운영\s+상태\s+주기\s+측정\s+작업이\s+정책\s+심의\s+엔진에\s+의해\s+기록되었습니다\.\s*\(([^)]+)\)$/,
        (_, target, mode) => {
          const modeMap = {
            "섀도 모드": "Shadow mode",
            "실행 모드": "Enforce mode",
            "적용 모드": "Enforce mode",
            "권고 모드": "Advisory mode",
            "조회 전용": "Read-only",
            "미측정": "Not measured",
          };
          return `Periodic operational state measurement on ${target} was recorded by the policy evaluation engine (${modeMap[mode] || mode}).`;
        }],
    ];

    if (window.fdaiV4I18n && typeof window.fdaiV4I18n.registerCatalog === "function") {
      window.fdaiV4I18n.registerCatalog(CHAT_I18N_CATALOG);
    } else {
      window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || [];
      window.__FDAI_I18N_DOMAIN_CATALOGS__.push(CHAT_I18N_CATALOG);
    }

    if (window.fdaiV4I18n && typeof window.fdaiV4I18n.registerRules === "function") {
      window.fdaiV4I18n.registerRules(CHAT_I18N_RULES);
    } else {
      window.__FDAI_I18N_DOMAIN_RULES__ = window.__FDAI_I18N_DOMAIN_RULES__ || [];
      window.__FDAI_I18N_DOMAIN_RULES__.push(CHAT_I18N_RULES);
    }
  })();
