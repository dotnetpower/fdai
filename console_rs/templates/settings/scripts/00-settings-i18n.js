/* FDAI Console v4 - Settings Domain i18n Catalog & Rules (ko <-> en)
 *
 * Loaded via settings.html before 01-settings-ids.js.
 * Uses the load-order-independent queues provided by fdai-console-i18n.js.
 */
(function () {
  "use strict";

  function tr(text) {
    if (text == null) return "";
    const s = String(text);
    if (window.fdaiV4I18n && typeof window.fdaiV4I18n.translate === "function") {
      return window.fdaiV4I18n.translate(s);
    }
    return s;
  }

  const CATALOG = {
    // ===== settings.html (shell chrome, scope bar, unsaved prompt, boundary bars, memory modal) =====
    "전역 설정 오버레이 (Ctrl+,)": "Global Settings Overlay (Ctrl+,)",
    "어느 화면에서든 현재 페이지를 이탈하지 않고 5개 그룹·8개 설정 화면을 중앙 모달로 열 수 있습니다.":
      "Open all 5 groups and 8 settings views in a centered modal from any screen without leaving your current page.",
    "미측정 ≠ 0 원칙": "Not Measured ≠ 0 Principle",
    "실측 연결 상태를 표시하며 측정되지 않은 값을 0으로 대체하지 않습니다.":
      "Displays live connection status and never substitutes 0 for unmeasured values.",
    "개발 전용 실험실로 이동": "Go to Development Labs",
    "개발 전용 실험실 (7) →": "Developer Labs (7) →",
    "설정 닫기 (Esc)": "Close Settings (Esc)",
    "실측 연결 상태": "Live Connection Status",
    "미측정 항목은 0으로 대체하지 않습니다.": "Unmeasured items are never substituted with 0.",
    "설정 메뉴 필터...": "Filter settings...",
    "설정 카테고리 검색": "Search settings categories",
    "일치하는 설정 메뉴 없음": "No matching settings category",
    "표준 시간대 (IANA)": "Standard Timezone (IANA)",
    "싱가포르 (Asia/Singapore)": "Singapore (Asia/Singapore)",
    "중국 상하이 (Asia/Shanghai)": "China Shanghai (Asia/Shanghai)",
    "미국 중부 (America/Chicago)": "US Central (America/Chicago)",
    "독일 베를린 (Europe/Berlin)": "Germany Berlin (Europe/Berlin)",
    "프랑스 파리 (Europe/Paris)": "France Paris (Europe/Paris)",
    "호주 시드니 (Australia/Sydney)": "Australia Sydney (Australia/Sydney)",
    "AI 모델 배포 등록 · 선택 후보 추가": "Register AI Model Deployment · Add Selection Candidate",
    "승인된 공급자의 모델 배포를 카탈로그에 등록하면 상단 T1·T2 선택 목록에 즉시 추가됩니다. 인증은 관리 ID만 사용하며 비밀키는 입력받지 않습니다.":
      "Registering an approved provider's deployment adds it immediately to the T1/T2 selectors above. Uses Managed Identity only; no API keys are collected.",
    "관리 ID 전용 · 비밀키 미수집": "Managed Identity Only · No Secrets Collected",
    "공급자": "Provider",
    "AI 모델 공급자": "AI model provider",
    "OpenAI (Azure OpenAI)": "OpenAI (Azure OpenAI)",
    "Anthropic (교차 검증 권장)": "Anthropic (Recommended Cross-Verifier)",
    "Google (Gemini)": "Google (Gemini)",
    "xAI (Grok)": "xAI (Grok)",
    "AI 모델 패밀리": "AI model family",
    "직접 입력...": "Custom...",
    "직접 입력 모델명": "Custom model name",
    "예: claude-sonnet-4.6": "e.g., claude-sonnet-4.6",
    "배포 이름 (Deployment)": "Deployment Name",
    "예: claude-sonnet-4.5-verifier": "e.g., claude-sonnet-4.5-verifier",
    "모델 배포 이름": "Model deployment name",
    "모델 계층": "Model Tier",
    "AI 모델 계층": "AI model tier",
    "T1 경량 (요약 · 분류)": "T1 Lightweight (Summary · Classification)",
    "T2 심층 (추론 · 교차 검증)": "T2 Deep (Reasoning · Cross-Verification)",
    "담당 역할": "Capability Role",
    "AI 모델 담당 역할": "AI model capability role",
    "T2 독립 교차 검증": "T2 Independent Cross-Verification",
    "T2 심층 주 추론": "T2 Primary Deep Reasoning",
    "T1 대화 내레이터": "T1 Conversation Narrator",
    "T1 경량 분류 · 판정": "T1 Lightweight Classification · Judge",
    "T1 임베딩 (의미 검색)": "T1 Embedding (Semantic Search)",
    "T1 시각 · 아키텍처 분석": "T1 Vision · Architecture Analysis",
    "처리 등급 (SKU)": "SKU Tier",
    "처리 등급 SKU": "SKU tier",
    "분당 토큰 한도 (TPM)": "Tokens Per Minute (TPM)",
    "분당 토큰 한도": "Tokens per minute",
    "등록한 배포는 감사 기록과 함께 저장되며, 콘솔에서 직접 프로덕션 엔드포인트를 교체하지 않습니다.":
      "Registered deployments are saved with an audit record and never directly replace production endpoints from the console.",
    "모델 배포 등록": "Register Deployment",
    "등록 중...": "Registering...",
    "적용 · 관리": "Apply · Manage",
    "T1 적용": "Use as T1",
    "T2 주": "T2 Primary",
    "T2 검증": "T2 Verifier",
    "등록됨": "Registered",
    "AI 모델 배포 등록": "Register AI Model Deployment",
    "입력한 공급자·모델 배포를 카탈로그와 T1/T2 선택 후보에 추가합니다. 비밀키는 저장하지 않으며 프로덕션 엔드포인트를 직접 교체하지 않습니다.":
      "Adds the specified provider/model deployment to the catalog and T1/T2 selectors without storing secrets or replacing live endpoints.",
    "등록 모델 배포 삭제": "Delete Registered Deployment",
    "2단계 확인 후 사용자가 등록한 모델 배포만 카탈로그에서 삭제합니다. 시스템 관측 배포는 보호됩니다.":
      "Removes only user-registered deployments from the catalog after 2-step confirmation. System-observed deployments remain protected.",
    "올바른 모델 패밀리와 배포 이름(영문·숫자·._:-)을 입력하세요.":
      "Enter a valid model family and deployment name (alphanumeric, ., _, :, -).",
    "비밀키·토큰 문자열은 모델 배포 정보에 입력할 수 없습니다.":
      "Secret keys or tokens cannot be entered in model deployment fields.",
    "모델 배포 안전 규칙 검증 통과 (읽기 전용 보호 모드).":
      "Model deployment passed safety rule validation (read-only protection mode).",
    "모델 배포 검증 통과 (읽기 전용 모드)": "Model deployment validated (read-only mode)",
    "등록한 모델 배포를 삭제했습니다.": "Deleted registered model deployment.",
    "모델 배포 삭제 검증 통과 (읽기 전용 모드)": "Model deployment deletion validated (read-only mode)",
    "구독 전체 (subscription)": "Entire Subscription (subscription)",
    "직접 지정 (리소스 그룹명)...": "Custom (Resource Group Name)...",
    "직접 지정 범위": "Custom Scope",
    "직접 지정 권한 범위": "Custom permission scope",
    "직접 지정 요청 범위": "Custom request scope",
    "예: rg-prod-kr-core": "e.g., rg-prod-kr-core",
    "0 / 10자": "0 / 10 chars",
    "올바른 대상 범위(영문·숫자·._:/-)를 선택하거나 입력하세요.":
      "Select or enter a valid target scope (alphanumeric, ., _, :, /, -).",
    "올바른 요청 대상 범위(영문·숫자·._:/-)를 선택하거나 입력하세요.":
      "Select or enter a valid requested scope (alphanumeric, ., _, :, /, -).",
    "수집기 목록 펼치기": "Expand Collector List",
    "추가 정상 수집기 목록의 표시만 전환합니다. 저장된 설정은 변경하지 않습니다.":
      "Toggles visibility of additional healthy collectors without modifying saved settings.",
    "새 운영 참조 메모 등록": "Add Operational Reference Memory",
    "참조 전용 · PII/비밀키 차단": "Reference Only · PII & Secrets Blocked",
    "범위 유형": "Scope Type",
    "새 메모 범위 유형": "New memory scope type",
    "새 메모 대상 범위": "New memory target scope",
    "보존 기한": "Retention Period",
    "새 메모 보존 기한": "New memory retention period",
    "7일": "7 days",
    "14일": "14 days",
    "30일 (권장)": "30 days (Recommended)",
    "90일": "90 days",
    "메모 내용 (10~500자 · 비밀키/PII 입력 금지)": "Memory Content (10–500 chars · No Secrets/PII)",
    "예: 정기 배치 점검 창구 02:00~03:00 KST 동안 CPU 상승은 정상 패턴입니다.":
      "e.g., CPU spikes during scheduled batch maintenance 02:00–03:00 KST are expected.",
    "새 운영 메모 내용": "New operational memory content",
    "참조 컨텍스트 전용이며 실행·승인 권한을 부여하지 않습니다.":
      "Reference context only; grants no execution or approval authority.",
    "운영 메모 등록": "Save Memory",
    "운영 참조 메모 등록": "Register Operational Reference Memory",
    "선택한 범위에 참조 전용 운영 메모를 등록합니다. 실행·승인 권한은 부여하지 않으며 비밀키·개인정보는 차단됩니다.":
      "Registers a reference-only operational memory for the selected scope. Grants no execution/approval authority and blocks secrets/PII.",
    "운영 메모 내용은 최소 10자 이상 입력해야 합니다.": "Operational memory content must be at least 10 characters.",
    "비밀키·토큰·인증 정보는 운영 메모에 저장할 수 없습니다.": "Secrets, tokens, or credentials cannot be stored in operational memory.",
    "운영 참조 메모가 감사 기록과 함께 저장되었습니다 (실행 권한 없음).":
      "Operational reference memory saved with an audit record (no execution authority).",
    "운영 메모 안전 규칙 검증 통과 (읽기 전용 보호 모드).":
      "Operational memory passed safety rule validation (read-only protection mode).",
    "운영 참조 메모를 저장했습니다.": "Saved operational reference memory.",
    "운영 메모 검증 통과 (읽기 전용 모드)": "Operational memory validated (read-only mode)",
    "Sample 모드: 운영 메모를 화면에 반영했습니다 (서버 미저장).":
      "Sample Mode: Applied operational memory to view (not saved to server).",
    "Sample 모드: 운영 참조 메모를 등록했습니다.": "Sample Mode: Registered operational reference memory.",
    "안전 보존 유지": "Retain safely",
    "운영 이력 보기 →": "View Audit Log →",
    "심층 추론 주 모델(T2)과 독립 교차 검증 모델을 모두 선택한 뒤 검증을 실행하세요.":
      "Select both a T2 primary reasoning model and an independent cross-verifier model before validating.",
    "T1 경량 고속 풀 · 주기적 속도 측정 및 자동 선택": "T1 Lightweight Fast Pool · Periodic Latency Probing & Auto-Selection",
    "배포된 T1 경량 모델(nano · mini)의 응답속도(TTFT · p50/p95)를 주기적으로 측정해 가장 빠른 정상 모델을 채팅에 자동 선택합니다.":
      "Periodically measures TTFT & p50/p95 across deployed T1 lightweight models (nano & mini) and automatically selects the fastest healthy model for chat.",
    "자동 선택: 미측정": "Auto-pick: Unmeasured",
    "지금 전체 T1 속도 측정": "Measure All T1 Speeds Now",
    "주기적 T1 속도 측정 (옵트인)": "Periodic T1 Latency Probe (Opt-in)",
    "켜면 고정 합성 확인 요청(\"OK\")으로 최근 8회 TTFT · 총 지연을 측정합니다. 운영자 프롬프트나 대화 이력은 전송하지 않습니다.":
      "When enabled, runs fixed synthetic \"OK\" probes over a sliding window of 8 samples for TTFT & total latency. Never sends operator prompts or chat history.",
    "T1 속도 측정 주기": "T1 probe interval",
    "60초마다": "Every 60s",
    "3분마다": "Every 3 min",
    "5분마다 (기본)": "Every 5 min (Default)",
    "10분마다": "Every 10 min",
    "30분마다": "Every 30 min",
    "주기적 T1 속도 측정 활성화": "Enable periodic T1 latency probe",
    "T1 배포": "T1 Deployment",
    "계열 · 구분": "Family · Class",
    "총 지연 p50 / p95": "Total p50 / p95",
    "표본": "Samples",
    "상태 · 선택": "Status · Selection",
    "속도 측정 기록이 아직 없습니다. 상단의 '지금 전체 T1 속도 측정'을 눌러 실측하세요.":
      "No latency measurements yet. Click 'Measure All T1 Speeds Now' to run a live benchmark.",
    "Azure AI 모델 실시간 탐색 · 자동 배포 생성": "Live Azure AI Model Discovery & Governed Batch Provisioning",
    "로그인 사용자 권한 또는 FDAI 실행 권한으로 대상 리전의 배포 가능 모델과 할당량을 실시간 조회해 T1(nano·mini 전부) · T2(비-mini 고성능 + 파트너) 모델을 일괄 생성합니다.":
      "Discovers regional provisionable models & quota using signed-in user or FDAI execution identity, then batch-provisions T1 (all nano/mini) and T2 (non-mini frontier + partner) models.",
    "인증 확인 대기": "Auth Check Pending",
    "실시간 카탈로그 · 할당량 조회": "Discover Live Catalog & Quota",
    "실행 권한 주체": "Execution Identity",
    "Azure 모델 생성 실행 권한 주체": "Azure model provisioning execution identity",
    "로그인 사용자 권한 (az CLI / 위임 토큰)": "Signed-In User (az CLI / Delegated)",
    "FDAI 실행 권한 (Managed Identity)": "FDAI Execution Identity (Managed Identity)",
    "자동 선택 (MI 우선 · 로컬 CLI 폴백)": "Auto (MI first · local CLI fallback)",
    "대상 Azure AI / OpenAI 계정": "Target Azure AI / OpenAI Account",
    "대상 Azure AI 계정": "Target Azure AI account",
    "카탈로그 조회를 눌러 계정을 불러오세요": "Click Discover Live Catalog to load accounts",
    "파트너 모델 포함 (Foundry AIServices)": "Include Partner Models (Foundry AIServices)",
    "파트너 모델 포함": "Include partner models",
    "Anthropic · Mistral · Cohere · xAI 가능 시 함께 생성": "Include Anthropic, Mistral, Cohere & xAI when available",
    "T1 경량(nano · mini) 가능 모델 전부 계획": "Plan All Provisionable T1 (nano & mini)",
    "T2 고성능(비-mini + 파트너) 다중 계획": "Plan Multi T2 (Frontier + Partner)",
    "T1 + T2 전체 생성 계획": "Plan All T1 + T2",
    "카탈로그 조회 후 사전 검증 (Dry-Run) 계획으로 SKU · TPM · 할당량을 먼저 확인합니다.":
      "Discover the live catalog, then preview SKU, TPM & quota via a Dry-Run plan before provisioning.",
    "배포 생성 사전 검증 (Dry-Run) 계획": "Deployment Provisioning Dry-Run Plan",
    "계획 닫기": "Close Plan",
    "승인 후 Azure 배포 생성 실행": "Approve & Create Azure Deployments",
    "공급자 · 모델": "Publisher · Model",
    "계층": "Tier",
    "버전": "Version",
    "SKU · TPM": "SKU · TPM",
    "배포 생성 진행 상태": "Deployment Provisioning Progress",
    "작업 취소": "Cancel Job",
    "공급자 · 계층": "Publisher · Tier",
    "ARM 상태": "ARM State",
    "OK 프로브 검증": "OK Probe Verification",
    "결과": "Result",
    "리전 가용 모델 · 할당량 목록 (조회 전)": "Regional Available Models & Quota (Not Queried)",
    "클릭해 펼치기 · 단건 생성 가능": "Click to expand · Single-model plan supported",
    "계층 · 분류": "Tier · Class",
    "가용 할당량": "Available Quota",
    "작업": "Action",
    "상단의 '실시간 카탈로그 · 할당량 조회'를 눌러 리전 모델을 불러오세요.":
      "Click 'Discover Live Catalog & Quota' above to load regional models.",
    "미구성 (안전 보존)": "Unconfigured (Safe retain)",
    "안전 보류 (기본 보호)": "Safety hold (Default protection)",
    "변경 징후 관측": "Change hint observation",
    "확정 삭제 기록": "Confirmed tombstone",
    "삭제 후보 기록": "Tombstone candidate",
    "전체 리소스 관측": "Full resource observation",
    "부분 리소스 관측": "Partial resource observation",
    "리소스 관계 관측": "Relationship observation",
    "허용된 AI 모델 공급자(OpenAI, Anthropic, Google, xAI, Mistral, Azure-Foundry)를 선택하세요.":
      "Select an allowed AI model provider (OpenAI, Anthropic, Google, xAI, Mistral, Azure-Foundry).",
    "올바른 모델 패밀리 식별자를 입력하세요 (공백·제어문자·비밀키 금지).":
      "Enter a valid model family identifier (no spaces, control chars, or secrets).",
    "배포 이름은 영문·숫자·._:- 문자만 사용할 수 있습니다.":
      "Deployment name may only contain letters, digits, and ., _, :, -.",
    "모델 계층은 T1 또는 T2여야 합니다.": "Model tier must be T1 or T2.",
    "허용된 모델 역할(capability_role)을 선택하세요.": "Select an allowed capability role.",
    "허용된 SKU(GlobalStandard, Standard, ProvisionedManaged, DataZoneStandard)를 선택하세요.":
      "Select an allowed SKU (GlobalStandard, Standard, ProvisionedManaged, DataZoneStandard).",
    "분당 토큰 한도(TPM)는 1,000~10,000,000 범위여야 합니다.":
      "TPM capacity must be between 1,000 and 10,000,000.",
    "사용자가 등록한 모델 배포(custom-*)만 삭제할 수 있습니다.":
      "Only user-registered deployments (custom-*) can be deleted.",
    "모델 배포 삭제에는 2단계 확인(confirmed=true)이 필요합니다.":
      "Deleting a model deployment requires 2-step confirmation (confirmed=true).",
    "메모 범위는 subscription, resource-group, resource 중 하나여야 합니다.":
      "Memory scope must be one of subscription, resource-group, or resource.",
    "올바른 대상 범위를 선택하세요.": "Select a valid target scope.",
    "운영 메모 내용은 10~500자로 입력해야 합니다.": "Memory content must be 10–500 characters.",
    "보존 기한은 1~90일 사이여야 합니다.": "Retention period must be between 1 and 90 days.",
    "설정을 닫고 이전 화면으로 돌아갑니다. 미저장 변경이 있으면 먼저 확인합니다.":
      "Close Settings and return to the previous view. Unsaved changes will be confirmed first.",
    "저장되지 않은 설정 변경 사항이 있습니다. 변경을 취소하고 설정을 닫을까요?":
      "You have unsaved settings changes. Discard changes and close Settings?",
    "변경 취소 후 닫기": "Discard & close",
    "운영 설정 · 8개 카테고리 · Esc 키로 이전 화면 복귀":
      "Operational Settings · 8 categories · Press Esc to return to previous view",
    "개발 전용 격리 워크스페이스로 전환합니다. 미저장 설정이 있으면 먼저 확인합니다.":
      "Switch to the isolated development workspace. Unsaved settings will be confirmed first.",
    "모달 닫기": "Close modal",
    "상위 운영 API 미연결 상태입니다. 저장·검증 요청은 로컬 안전 규칙 검증만 수행하며 원격 반영 여부는 별도 표기됩니다.":
      "Upstream operator API is disconnected. Save and validation requests run local safety rule checks only; remote persistence is indicated separately.",
    "다시 연결 시도": "Retry connection",
    "운영 설정 (8)": "Operational Settings (8)",
    "좌측 카테고리 메뉴에서 8개 운영 설정 화면을 바로 전환할 수 있습니다.":
      "Switch directly between all 8 operational settings panels from the left category menu.",
    "저장되지 않은 설정 변경 사항이 있습니다. 변경을 취소하고 이동할까요?":
      "You have unsaved settings changes. Discard changes and leave?",
    "현재 화면 유지": "Stay on current view",
    "변경 취소 후 이동": "Discard & leave",
    "측정 기준: 수집되지 않은 값은 0으로 대체하지 않음 · 안전 정책 위반 허용치 0건":
      "Measurement standard: never substitute 0 for uncollected values · 0 safety policy violations allowed",
    "운영 설정 · 8개 카테고리 · 빠른 설정 오버레이 지원":
      "Operational Settings · 8 categories · Quick settings overlay supported",
    "저장된 운영 메모는 참조 컨텍스트만 제공하며 실행·승인 권한을 부여하지 않습니다. 삭제·만료 연장은 명시적 2단계 확인 후 처리됩니다.":
      "Stored operational memories provide reference context only and grant no execution or approval authority. Deletion and expiration extension require explicit 2-step confirmation.",
    "PII·비밀 차단": "PII & Secret Blocking",
    "100% 강제": "100% Enforced",
    "정책 불변식 확인": "Confirm policy invariants",
    "알림 이메일 · 일반텍스트": "Notification Email · Plain Text",
    "읽기 전용 정책 미리보기": "Read-Only Policy Preview",

    // ===== settings-general.html =====
    "브라우저 로컬 진단 전용": "Browser-Local Diagnostics Only",
    "호출 추적 기록 설정은 이 브라우저에만 저장되며 시크릿·토큰은 서버에서 원천 제외됩니다.":
      "Call trace settings are stored only in this browser; secrets and tokens are excluded at the server.",
    "계정 범위 자동 저장": "Account-Scope Auto-Save",
    "값을 변경하면 저장 버튼 없이 계정 설정 저장소에 자동으로 저장됩니다.":
      "Changes are automatically saved to the account preferences store without a separate save button.",
    "표준 시간대 형식 검증": "Standard Timezone Format Validation",
    "Asia/Seoul, UTC, America/New_York 등 국제 표준 시간대(IANA) 형식만 저장할 수 있습니다.":
      "Only standard IANA timezone identifiers (e.g., Asia/Seoul, UTC, America/New_York) can be saved.",
    "계정 기본값 복원": "Restore account defaults",
    "영향 범위: 계정 설정 입력값만 기본값으로 채웁니다. 서버에는 저장하지 않습니다.":
      "Impact scope: populates account setting inputs with defaults only. Nothing is saved to the server yet.",
    "기본값 적용 확인": "Confirm defaults",
    "계정 설정 저장 요청": "Request account settings save",

    // ===== settings-environment.html =====
    "수집기가 비활성이거나 권한이 누락된 항목은 0으로 꾸미지 않고 미수집으로 구분합니다.":
      "Items with inactive collectors or missing permissions are marked uncollected rather than disguised as 0.",
    "로컬 개발 환경": "Local Development Environment",
    "로컬 환경": "Local Environment",
    "환경 미측정": "Environment Not Measured",
    "PostgreSQL :5432 (영속 저장)": "PostgreSQL :5432 (Persistent Storage)",
    "PostgreSQL :5432 (임시 저장)": "PostgreSQL :5432 (Ephemeral Storage)",
    "현재 릴리스": "Current Release",
    "v1.5.1 (정식 배포)": "v1.5.1 (GA Release)",
    "런타임 스택": "Runtime Stack",
    "네이티브 Rust 엔진 (Python 미사용)": "Native Rust Engine (Zero Python)",
    "관리 주체": "Managed By",
    "라이프사이클 허브 (배포 셀 7f3a)": "Lifecycle Hub (Deployment Cell 7f3a)",
    "원격 DB 격리": "Remote DB Isolation",
    "로컬 5432 전용": "Local 5432 Only",
    "예정 업그레이드": "Scheduled Upgrade",
    "없음 (최신 유지)": "None (Up to date)",
    "최근 전환 이력": "Recent Transition History",
    "성공": "Succeeded",
    "10-03 · 정책 41 → 42": "10-03 · Policy 41 → 42",
    "롤백": "Rollback",
    "수집기 상태 및 차단 사유 (3종)": "Collector Status & Block Reasons (3)",
    "Azure 리소스 그래프 수집기": "Azure Resource Graph Collector",
    "구독 3개(prod-core-kr 외) 읽기 전용 인벤토리 · 최근 동기화 2분 전":
      "Read-only inventory across 3 subscriptions (prod-core-kr and others) · Last synced 2m ago",
    "인증 방식: 관리 ID · 프라이빗 엔드포인트 · 차단 사유 없음":
      "Auth: Managed Identity · Private Endpoint · No block reasons",
    "AKS 워크로드 관측 수집기": "AKS Workload Observation Collector",
    "prod-aks-01 / prod-aks-02 파드·노드풀 상태 관측 · 증거 유효 14분 남음":
      "Observing pod & node-pool state on prod-aks-01 / prod-aks-02 · Evidence valid for 14m",
    "인증 방식: 쿠버네티스 읽기 전용 권한 · 차단 사유 없음":
      "Auth: Kubernetes read-only role · No block reasons",
    "Azure FOCUS 비용 내보내기 수집기": "Azure FOCUS Cost Export Collector",
    "Azure FOCUS 일일 비용 내보내기 컨테이너 - 미수집 상태 (0원으로 대체하지 않음)":
      "Azure FOCUS daily cost export container - Uncollected (never substituted with 0)",
    "차단 · 누락 근거 사유 펼치기 (2건)": "Expand block & missing evidence reasons (2)",
    "근거 코드 확인": "View evidence codes",
    "• 스토리지 계정 FOCUS 내보내기 경로 미연결 (": "• Storage account FOCUS export path not connected (",
    "• 구독 범위 비용 읽기 권한 미확인 (": "• Subscription-scope cost read permission unverified (",
    "나머지 수집기 더 보기": "Show more collectors",
    "조건과 일치하는 수집기 · 점검 항목이 없습니다": "No collectors or probes match the current filters",
    "검색어 또는 상태 필터 조건을 초기화하면 전체 수집기 및 기동 점검 항목을 다시 확인할 수 있습니다.":
      "Reset the search query or status filter to view all collectors and startup probes again.",

    // ===== settings-models.html =====
    "T0 결정론적 규칙·정책": "T0 Deterministic Rules & Policies",
    "반복 운영 판단을 AI 호출 없이 규칙·정책 엔진으로 즉시 처리합니다.":
      "Handles repeatable operational decisions immediately via rules and policy engines without LLM calls.",
    "T1 경량 분류·요약": "T1 Lightweight Classification & Summary",
    "대화 요약·브리핑·경량 분류에 빠른 Azure OpenAI 배포를 사용합니다.":
      "Uses fast Azure OpenAI deployments for conversation summaries, briefings, and lightweight classification.",
    "T2 심층 추론 · 독립 교차 검증": "T2 Deep Reasoning · Independent Cross-Verification",
    "잔여 모호성만 심층 모델로 추론하고 반드시 다른 공급자 모델이 교차 검증합니다.":
      "Reasons only over residual ambiguity with deep models and requires cross-verification by a different provider.",
    "혼합 모델 교차 검증 규칙": "Mixed-Model Cross-Verification Rule",
    "주 추론 모델과 검증 모델의 공급자가 반드시 달라야 한쪽 모델의 착오를 막을 수 있습니다. 콘솔에서 이 규칙은 끌 수 없습니다.":
      "The primary reasoning model and verifier model must use different providers to prevent single-model blind spots. This rule cannot be disabled in the console.",
    "관리 ID 인증 · 비밀키 노출 없음": "Managed Identity Auth · No Secrets Exposed",
    "공급자 분리 충족: openai ≠ anthropic · 콘솔에서 직접 교체하지 않고 변경 요청 초안으로 반영됩니다.":
      "Provider separation satisfied: openai ≠ anthropic · Applied as a change request draft rather than direct console mutation.",
    "Azure OpenAI · o3-mini-verifier (동일 공급자)": "Azure OpenAI · o3-mini-verifier (Same Provider)",
    "승인된 Azure OpenAI · 교차 검증 모델 카탈로그 (4종)": "Approved Azure OpenAI & Cross-Verifier Model Catalog (4)",
    "글로벌 표준 · 분당 150K 토큰": "Global Standard · 150K tokens/min",
    "대화 내레이터 · 요약": "Conversation Narrator · Summary",
    "Azure OpenAI · 심층 주 모델": "Azure OpenAI · Primary Deep Model",
    "글로벌 표준 · 분당 120K 토큰": "Global Standard · 120K tokens/min",
    "근본 원인 분석": "Root Cause Analysis",
    "Anthropic · 교차 검증": "Anthropic · Cross-Verification",
    "예약 처리량 · 20 단위": "Provisioned Throughput · 20 units",
    "독립 교차 검증": "Independent Cross-Verification",
    "Azure OpenAI · 시각 분석": "Azure OpenAI · Vision Analysis",
    "아키텍처 이미지 분석": "Architecture Image Analysis",
    "저장되지 않은 모델 변경 1건이 있습니다.": "1 unsaved model configuration change.",

    // ===== settings-runtime.html =====
    "시범 관찰 시작 규칙": "Shadow-Mode Entry Rule",
    "신규 자동화 기능은 승격 심사를 통과하기 전까지 시범 관찰(Shadow) 모드로만 동작해 실제 변경을 막습니다.":
      "New automation capabilities start in Shadow mode until passing promotion review, preventing live mutations.",
    "침묵 자동 거부 · 미수집 분리": "Silence Auto-Deny · Uncollected Separation",
    "승인 요청이 만료되면 자동으로 거부 처리되며, 수집되지 않은 지표는 0으로 꾸미지 않고 미수집으로 표시합니다.":
      "Expired approval requests are automatically denied, and uncollected metrics are shown as uncollected rather than 0.",
    "헌법 불변식은 잠금 보호되며, 일반 한도는 자동 저장되고 고영향 정책 변경 시 인라인 위험 확인 후 저장됩니다.":
      "Constitutional invariants are locked; routine limits auto-save, and high-impact policy changes require inline risk confirmation.",
    "rev #42 · 정책 우회 0건": "rev #42 · 0 policy bypasses",
    "고영향 변경": "High-Impact Change",
    "운영 정책 변경 영향 확인 필요": "Operational Policy Impact Confirmation Required",
    "자율성 프로필 또는 승인 만료 시간 변경은 전체 운영 제어 루프에 영향을 미칩니다.":
      "Changing the autonomy profile or approval expiry affects the entire operational control loop.",
    "변경 영향 범위와 7대 안전장치(중단 조건·롤백·영향 제한·사전검증·잠금·멱등키·2단계 감사) 유지 조건을 확인했습니다.":
      "I confirm the impact scope and that all seven safeguards (stop condition, rollback, blast radius, dry-run, lock, idempotency key, two-phase audit) remain intact.",
    "정책 리비전 저장 요청": "Request policy revision save",

    // ===== settings-iam.html =====
    "승인자·실행자 분리 규칙": "Approver / Executor Separation Rule",
    "담당자 승인 계정의 권한과 격리 실행기의 권한은 영구 분리되어 단독 실행 위험을 차단합니다.":
      "Human approver identities and isolated executor identities are permanently separated to prevent unilateral execution.",
    "화면뿐 아니라 서버 검증에서도 본인 권한 요청 승인·반려를 즉시 차단합니다.":
      "Self-approval or self-rejection of one's own permission request is blocked both in the UI and at the server.",
    "조회자 허용": "Reader Allowed",
    "모든 읽기 전용 화면과 감사 이력을 열람할 수 있습니다.":
      "Can view all read-only views and audit trails.",
    "승인자 역할 필요": "Approver Role Required",
    "fdai-approvers 그룹 구성원만 승인할 수 있으며 본인 요청은 자가 승인할 수 없습니다.":
      "Only members of the fdai-approvers group can approve, and self-approval is prohibited.",
    "직접 변경 차단": "Direct Mutation Blocked",
    "모든 사람 계정은 인프라를 직접 변경하지 않으며 승인된 조치만 격리 실행기가 수행합니다.":
      "Human accounts never mutate infrastructure directly; only approved actions run via the isolated executor.",
    "Azure IAM 3단계 권한 계층": "Azure IAM 3-Tier Permission Hierarchy",
    "구독·리소스 그룹 읽기 전용 관측 권한(Huginn · Heimdall)만 부여합니다.":
      "Grants read-only observation permissions on subscriptions/resource groups (Huginn · Heimdall only).",
    "재시작·확장·백업 등 안전한 운영 조치만 대상 RG 한정으로 허용합니다(Thor 단독).":
      "Allows only safe operational actions (restart, scale, backup) scoped to target RGs (Thor only).",
    "3단계 · FDAI Contributor (개발 전용)": "Tier 3 · FDAI Contributor (Dev Only)",
    "전용 개발/테스트 RG에만 선택 허용되며 운영 환경 및 삭제·IAM 변경은 항상 차단됩니다.":
      "Optionally allowed only in dedicated dev/test RGs; production, deletion, and IAM changes are always blocked.",
    "기본 워크로드 권한 그룹": "Default Workload Permission Group",
    "Managed Identity 연결 방식": "Managed Identity Binding Mode",
    "관리 ID 연결 방식": "Managed Identity Binding Mode",
    "역할 정의 생성 범위": "Role Definition Creation Scope",
    "개발 게이트웨이 실행기 교체 역할": "Dev Gateway Executor Replacement Role",
    "대상 환경 검증 기준": "Target Environment Validation Baseline",
    "예: sre.lead@company.com": "e.g., sre.lead@company.com",
    "예: 박에스알이": "e.g., Alex Park",
    "담당자 표시 이름": "Steward display name",
    "담당자 연계 역할": "Steward linked role",
    "예: 프로덕션 온콜 교대 체계에 따라 주 담당자 배정":
      "e.g., Assign primary steward per production on-call rotation",
    "예: park.sre@company.com": "e.g., park.sre@company.com",
    "권한 요청자 식별자": "Requester identifier",
    "예: sre.oncall@company.com": "e.g., sre.oncall@company.com",
    "권한 부여 대상": "Target principal",
    "subscription 또는 리소스 그룹": "subscription or resource group",
    "요청 대상 범위": "Requested target scope",
    "예: 주말 온콜 교대 기간 동안 AKS 복구 조치 승인자 권한이 필요합니다.":
      "e.g., Need Approver role for AKS recovery actions during weekend on-call rotation.",
    "검토 사유 입력 (최소 20자 필수)...": "Enter review rationale (min 20 chars required)...",
    "req-iam-104 검토 사유": "Review rationale for req-iam-104",
    "자가 승인 금지 불변식": "No Self-Approval Invariant",
    "본인 권한 승격 요청은 승인자·실행자 분리 원칙에 따라 다른 Owner만 검토·승인할 수 있습니다.":
      "Self-escalation requests can only be reviewed and approved by another Owner under approver/executor separation.",
    "승인자 ≠ 실행자 · 자가 승인 차단": "Approver ≠ Executor · Self-Approval Blocked",
    "4명": "4",
    "0명": "0",
    "잠금 보호 권한 분리 규칙 (해제 불가)": "Locked Separation-of-Duties Rules (Non-Disableable)",
    "승인자 ≠ 실행자 주체 분리 강제": "Enforce Approver ≠ Executor Identity Separation",
    "담당자 승인 주체와 격리 실행기 신원은 항상 분리되어 단일 계정의 임의 실행을 막습니다.":
      "Human approver identities and isolated executor identities remain permanently separated to prevent unilateral execution.",
    "요청자 본인 자가 승인 원천 차단": "Block Requester Self-Approval at Source",
    "권한 요청을 올린 주체는 자신의 요청을 직접 승인하거나 반려할 수 없습니다.":
      "The requester who submitted a permission request cannot approve or reject their own request.",
    "소유자 · 운영자 · 조회자 권한 매트릭스": "Owner · Operator · Reader Permission Matrix",
    "권한 영역": "Permission Area",
    "조회자": "Reader",
    "운영자 (기여·승인)": "Operator (Contributor · Approver)",
    "소유자": "Owner",
    "비고": "Notes",
    "콘솔 조회 · 감사 근거 열람": "Console Read · Audit Evidence Inspection",
    "전체 읽기 전용 화면": "All read-only views",
    "변경 초안 · 변경 요청 생성": "Create Change Drafts & Requests",
    "자동 적용 불가": "No auto-apply",
    "운영 조치 승인 · 긴급 중단": "Approve Operational Actions · Kill Switch",
    "승인자 한정": "Approvers only",
    "본인 요청 자가 승인 금지": "No self-approval",
    "권한 요청 · 운영 정책 관리": "Permission Requests · Runtime Policy Management",
    "Entra ID 그룹 경계": "Entra ID group boundary",
    "직접 인프라 변경 실행": "Direct Infrastructure Mutation",
    "격리 실행기 전용": "Isolated executor only",
    "Azure 권한 그룹 (3단계 · 별도 특권 승격(PIM) 불필요)": "Azure Permission Groups (3 Tiers · No PIM Required)",
    "구독 단위 기본 생성 · Entra ID 무료/P1 호환 · 권한 변경·리소스 그룹 삭제·비밀값 유출 상시 차단":
      "Created at subscription scope by default · Entra ID Free/P1 compatible · IAM mutations, RG deletion, and secret exfiltration always blocked",
    "3개 역할 · 특권 승격 미필수 · 구독 기본": "3 roles · No PIM required · Subscription default",
    "2. Operator (안전 조치)": "2. Operator (Safe Actions)",
    "3. Contributor (개발 RG 한정)": "3. Contributor (Dev RG Only)",
    "권한 그룹": "Permission Group",
    "할 수 있는 작업": "Allowed Operations",
    "할당 에이전트": "Assigned Agents",
    "기본 범위": "Default Scope",
    "리소스·태그·상태 및 선택된 로그·메트릭·비용·Activity Log·AKS 읽기 전용":
      "Read-only resources, tags, status, and selected logs, metrics, cost, Activity Log, and AKS",
    "구독 / RG (기본)": "Subscription / RG (Default)",
    "태그·경고·진단·재시작·확장·NSG/TLS/백업·SKU 조정 (주요 삭제·IAM 차단)":
      "Tags, alerts, diagnostics, restart, scale, NSG/TLS/backup, SKU tuning (major deletion & IAM blocked)",
    "Thor 단독": "Thor only",
    "대상 RG 한정": "Target RG only",
    "단일 전용 개발/테스트 RG 한정 * (IAM·RG 삭제·시크릿 유출 차단)":
      "Single dedicated dev/test RG only * (IAM, RG deletion & secret exfiltration blocked)",
    "Thor (개발 전용)": "Thor (Dev Only)",
    "전용 개발 RG 한정": "Dedicated dev RG only",
    "나머지 12개 에이전트(Odin, Forseti, Var, Bragi, Saga, Mimir, Muninn, Norns, Njord, Freyr, Loki, 런타임 Vidar)는 대상 Azure IAM 권한이 필요하지 않습니다.":
      "The remaining 12 agents (Odin, Forseti, Var, Bragi, Saga, Mimir, Muninn, Norns, Njord, Freyr, Loki, and runtime Vidar) require no target Azure IAM permissions.",
    "사람 역할 · Entra 그룹 권장 매핑 보기 (5개 역할)": "View Human Role · Recommended Entra Group Mapping (5 Roles)",
    "레거시 aw-* 그룹 자동 호환": "Legacy aw-* groups auto-compatible",
    "사람 역할": "Human Role",
    "FDAI Entra 그룹": "FDAI Entra Group",
    "권장 Azure IAM (PIM 불필요)": "Recommended Azure IAM (No PIM)",
    "조회자 / 감사": "Reader / Auditor",
    "없음 (Console 사용) 또는 FDAI Reader": "None (Console access) or FDAI Reader",
    "운영 없음 (개발 RG FDAI Operator 선택)": "None in prod (optional FDAI Operator on dev RG)",
    "제안 전용": "Propose only",
    "승인자": "Approver",
    "없음 (또는 FDAI Reader)": "None (or FDAI Reader)",
    "승인 가능": "Can approve",
    "FDAI 앱 RG 한정 배포 역할 (상시 구독 Owner 없음)":
      "Deploy role scoped to FDAI app RG (no standing subscription Owner)",
    "승인·설정": "Approve & Configure",
    "별도 비상용 구독 Owner (하드웨어 키 보관)": "Dedicated emergency subscription Owner (hardware key protected)",
    "승인 불가": "Cannot approve",
    "기존 레거시": "Existing legacy",
    "그룹을 사용하는 테넌트도 Entra": "groups remain seamlessly compatible via Entra",
    "기준으로 중단 없이 호환됩니다.": "without service interruption.",
    "배포 권한 그룹 프로파일 초안": "Deployment Permission Group Profile Draft",
    "검증·저장 시 안전 규칙으로 사전 검사하며 Azure 권한을 직접 변경하지 않습니다.":
      "Pre-validated against safety rules on save; never mutates Azure permissions directly.",
    "초안 검사 후 저장": "Validate & Save Draft",
    "운영 기본값은 FDAI Reader 또는 FDAI Operator입니다.":
      "Production defaults are FDAI Reader or FDAI Operator.",
    "FDAI Reader (읽기 전용 · 기본 권장)": "FDAI Reader (Read-Only · Recommended Default)",
    "FDAI Operator (안전 운영 조치)": "FDAI Operator (Safe Operational Actions)",
    "FDAI Contributor (개발/테스트 전용 RG)": "FDAI Contributor (Dedicated Dev/Test RG)",
    "직접 연결을 쓰면 별도 Entra 보안 그룹을 만들지 않아도 됩니다.":
      "Direct binding avoids creating extra Entra security groups.",
    "직접 관리 ID 연결 (기본 · 그룹 불필요)": "Direct Managed Identity Binding (Default · No Group Needed)",
    "Entra 보안 그룹 (fdai-mi-* 선택)": "Entra Security Group (optional fdai-mi-*)",
    "첫 설치가 막히지 않도록 구독 단위를 기본으로 합니다.":
      "Defaults to subscription scope so initial installation is not blocked.",
    "구독 단위 (기본 권장)": "Subscription Scope (Recommended Default)",
    "관리 그룹 (다중 구독 선택)": "Management Group (Optional Multi-Subscription)",
    "기존 기본 기여자(Contributor) 역할 3개를 FDAI 역할로 대체합니다.":
      "Replaces the 3 built-in Contributor roles with scoped FDAI roles.",
    "FDAI Operator (권장)": "FDAI Operator (Recommended)",
    "FDAI Contributor (전용 테스트 RG)": "FDAI Contributor (Dedicated Test RG)",
    "운영 환경에서는 FDAI Contributor 선택이 자동 차단됩니다.":
      "Selecting FDAI Contributor in production is automatically blocked.",
    "고급 · Terraform 적용 코드 미리보기 (.tfvars)": "Advanced · Terraform Apply Preview (.tfvars)",
    "복사 후 PR/IaC 파이프라인에 반영": "Copy and apply via PR / IaC pipeline",
    "사용자 · 관측 주체 디렉터리 (4명)": "Users & Observed Principals Directory (4)",
    "범위 · 활동": "Scope · Activity",
    "15-에이전트 담당자 배정 (주 담당 · 예비 · 에스컬레이션)": "15-Agent Stewardship Assignment (Primary · Backup · Escalation)",
    "15개 공식 판테온 에이전트별로 책임자(주 담당), 예비 담당자, 에스컬레이션 경로를 지정합니다. 담당자 배정은 실행 권한이 아닌 책임·알림 라우팅을 정의합니다.":
      "Assign primary steward, backup steward, and escalation path for each of the 15 official pantheon agents. Stewardship defines accountability and alert routing, not execution authority.",
    "Forseti (정책 · 거버넌스)": "Forseti (Policy · Governance)",
    "Heimdall (보안 · 경계)": "Heimdall (Security · Boundary)",
    "Var (인간 승인 워크플로)": "Var (Human Approval Workflow)",
    "Vidar (복구 · 롤백)": "Vidar (Recovery · Rollback)",
    "Bragi (대화 · 브리핑)": "Bragi (Dialogue · Briefing)",
    "Mimir (근본 원인 분석)": "Mimir (Root Cause Analysis)",
    "Norns (예측 · 리스크)": "Norns (Forecast · Risk)",
    "Muninn (기억 · 사례)": "Muninn (Memory · Cases)",
    "Freyr (용량 · 스케일)": "Freyr (Capacity · Scale)",
    "Loki (카오스 · 사전 검증)": "Loki (Chaos · Pre-Validation)",
    "담당자 이메일 · ID": "Steward Email · ID",
    "연계 역할": "Linked Role",
    "배정 사유 (최소 10자 필수)": "Assignment Rationale (Min 10 chars)",
    "할당 사유 (최소 10자 필수 ·": "Assignment reason (min 10 chars ·",
    "배정 사유 (최소 10자 필수 ·": "Assignment rationale (min 10 chars ·",
    "0 / 10자": "0 / 10 chars",
    "주 담당과 예비 담당을 모두 지정하면 단일 장애 지점(Bus Factor 1)을 해소할 수 있습니다.":
      "Assigning both primary and backup stewards eliminates single points of failure (Bus Factor 1).",
    "담당자 배정 저장": "Save Steward Assignment",
    "15-판테온 담당자 배정 현황 (15종)": "15-Pantheon Stewardship Coverage (15)",
    "주 담당": "Primary",
    "예비 담당": "Backup",
    "에스컬레이션": "Escalation",
    "커버리지": "Coverage",
    "미배정": "Unassigned",
    "신규 권한 요청 제출": "Submit New Permission Request",
    "권한 부여 또는 승격이 필요하면 사유(20자 이상)와 함께 요청을 제출하세요. 요청자 본인은 자신의 요청을 승인·반려할 수 없습니다.":
      "Submit a request with a rationale (20+ chars) when requesting role grant or elevation. Requesters cannot approve or reject their own requests.",
    "요청자 이메일 · ID": "Requester Email · ID",
    "대상 사용자 · 그룹 (비우면 본인)": "Target User · Group (blank = self)",
    "요청 사유 (최소 20자 필수)": "Request Rationale (Min 20 chars)",
    "0 / 20자 이상": "0 / 20+ chars",
    "권한 요청 제출": "Submit Permission Request",
    "대기 권한 요청 인박스 (2건)": "Pending Permission Requests Inbox (2)",
    "대상: sre.oncall@org · 요청자: park.sre@org · 사유: 주말 온콜 교대 임시 승인자 배정":
      "Target: sre.oncall@org · Requester: park.sre@org · Reason: Temporary approver assignment for weekend on-call rotation",
    "검토 대기": "Pending Review",
    "반려": "Reject",
    "승인 제안": "Propose Approve",
    "대상: 현재 로그인 계정 · 본인 요청은 자가 승인 불변식에 따라 검토가 차단됩니다.":
      "Target: Current signed-in account · Self-requests are blocked from review by the no-self-approval invariant.",
    "자가 승인 차단": "Self-Approval Blocked",
    "다른 Owner 검토 필요": "Requires Another Owner's Review",

    // ===== settings-integrations.html =====
    "승인 전용 양방향 경계": "Approval-Only Bidirectional Boundary",
    "승인 응답 채널은 단방향 알림(웹훅·이메일)과 분리되어 있으며 서명 검증을 통과한 응답만 허용합니다.":
      "Approval response channels are isolated from one-way notifications (webhooks/email) and accept only signature-verified responses.",
    "예: oncall@company.com": "e.g., oncall@company.com",
    "직접 지정 수신 이메일": "Custom recipient email",
    "시크릿 콘솔 미노출": "Secrets Hidden from Console",
    "버전 #0": "Version #0",
    "로컬 문서 추출기": "Local Document Extractor",
    "양방향 연결 정상": "Bidirectional Link Healthy",
    "Teams 운영 알림 웹훅 (A2 경보 · A4 요약)": "Teams Ops Alert Webhook (A2 Alerts · A4 Summaries)",
    "Slack 장애 알림 웹훅 (A2 경보)": "Slack Incident Alert Webhook (A2 Alerts)",
    "Slack 빠른 연결 · 테넌트 자체 앱 (Manifest 1-Click + OAuth)":
      "Slack Quick Connect · Tenant-Owned App (Manifest 1-Click + OAuth)",
    "1단계 버튼으로 Incoming Webhook 전용 Slack 앱을 바로 생성하고, 테넌트 OAuth를 1회 연결하면 이후 소셜 로그인처럼 버튼 1회로 알림 채널을 추가할 수 있습니다.":
      "Create an incoming-webhook-only Slack app in one click, then configure tenant OAuth once to add alert channels like social sign-in.",
    "OAuth 준비 확인 중": "Checking OAuth readiness",
    "1-Click OAuth 준비 완료": "1-Click OAuth Ready",
    "부분 구성 · 잔여 항목 확인": "Partially configured · Check remaining items",
    "1단계 Manifest 생성 대기": "Ready for Step 1 Manifest creation",
    "테넌트 Slack App": "Tenant Slack App",
    "HTTPS 콜백": "HTTPS Callback",
    "클라이언트 시크릿 (환경변수)": "Client Secret (Env)",
    "요청 권한 경계": "Requested Scope Boundary",
    "incoming-webhook (A2/A4 전용)": "incoming-webhook (A2/A4 only)",
    "1. Slack 앱 1-Click 생성 (Manifest)": "1. Create Slack App in 1-Click (Manifest)",
    "2. Slack으로 연결 (OAuth)": "2. Connect with Slack (OAuth)",
    "Manifest YAML 복사": "Copy Manifest YAML",
    "테넌트 Slack OAuth 1회 연결 설정 (Client ID · HTTPS 콜백 · 시크릿은 환경변수 전용)":
      "One-time Tenant Slack OAuth Setup (Client ID · HTTPS Callback · Secret via Env Only)",
    "최초 1회 설정": "One-time setup",
    "OAuth 메타데이터 저장": "Save OAuth Metadata",
    "시크릿 환경변수 템플릿 복사": "Copy Secret Env Template",
    "단방향 웹훅 즉시 등록 · 안전성 점검 (로컬 HTTP 포함 · URL 마스킹)":
      "Direct One-Way Webhook Registration & Preflight (Works on Local HTTP · Masked URL)",
    "SSRF 차단 · 시크릿 미저장": "SSRF blocked · Secrets never stored",
    "공급자 자동 판별": "Auto-detect provider",
    "Slack 감지됨 (A2)": "Slack detected (A2)",
    "Teams 감지됨 (A2/A4)": "Teams detected (A2/A4)",
    "채널 등록 (마스킹)": "Register Channel (Masked)",
    "환경변수 1줄 복사": "Copy 1-Line Env Var",
    "연결 해제": "Disconnect",
    "등록 출처": "Registration Source",
    "바인딩 환경변수": "Binding Env Var",
    "에이전트·담당자 검색...": "Search agents or stewards...",
    "공급자·모델·계층 검색...": "Search providers, models, or tiers...",
    "모델·역할·공급자 검색...": "Search models, roles, or providers...",
    "권장 조치": "Recommended Action",
    "전체 표시": "Showing all",
    "승인 · 채팅 양방향 채널 · Microsoft Teams / Slack (A1 · A3)":
      "Bidirectional Approval & Chat Channel · Microsoft Teams / Slack (A1 · A3)",
    "Slack (승인·채팅)": "Slack (Approval & Chat)",
    "Slack 양방향 수신 방식 (A1 승인 · A3 채팅)": "Slack Bidirectional Inbound Mode (A1 Approval · A3 Chat)",
    "인바운드 수신 모드": "Inbound Receive Mode",
    "기본 승인·채팅 채널 ID (선택)": "Default Approval / Chat Channel ID (Optional)",
    "1-Click 양방향 앱 생성 · 경계 검증": "1-Click Bidirectional App Creation & Boundary Check",
    "1. Slack 양방향 앱 1-Click 생성 (A1·A3)": "1. Create Bidirectional Slack App in 1-Click (A1·A3)",
    "양방향 Manifest 복사": "Copy Bidirectional Manifest",
    "환경변수 템플릿 복사": "Copy Env Template",
    "Slack A1·A3 설정 저장": "Save Slack A1·A3 Settings",
    "Slack A1/A3 경계 점검": "Check Slack A1/A3 Boundary",
    "Slack 양방향 승인(A1) · 채팅(A3) 연결 가이드 (로컬 Socket Mode · 배포 HTTPS)":
      "Slack Bidirectional Approval (A1) & Chat (A3) Setup Guide (Local Socket Mode · Deployed HTTPS)",
    "4단계 안내": "4-step guide",
    "단방향 알림(A2/A4) vs 양방향 승인·채팅(A1/A3) 차이 및 30초 연결 가이드":
      "One-Way Alerts (A2/A4) vs Bidirectional Approval & Chat (A1/A3) & 30-Second Guide",
    "간단 안내": "Quick guide",
    "Slack 봇 연결 토큰": "Slack Bot Token",
    "요청 서명 검증키": "Request Signing Secret",
    "승인자 신원 매핑": "Approver Identity Mapping",
    "실시간 수신 토큰": "Realtime Socket Token",
    "단방향 알림 발송 전용": "One-way alert delivery only",
    "내부망 우회 차단 · 비밀값 미저장": "SSRF blocked · Secrets never stored",
    "앱 설정 파일 복사": "Copy App Config",
    "전송 실패 · 재시도": "Failed · Retrying",
    "Socket Mode 설정 열기 ↗": "Open Socket Mode Settings ↗",
    "App-Level Token 생성·복사 (Basic Information) ↗": "Create/Copy App-Level Token (Basic Information) ↗",
    "Bot Token 복사 (OAuth & Permissions) ↗": "Copy Bot Token (OAuth & Permissions) ↗",
    "성능 테스트": "Performance Test",
    "성능 테스트 닫기": "Close Benchmark",
    "문서 OCR 성능 테스트 · 좌우 비교 워크벤치": "Document OCR Performance Test · Side-by-Side Compare Workbench",
    "문서 OCR 성능 테스트 · 비교 스튜디오": "Document OCR Benchmark · Compare Studio",
    "원본 페이지와 추출 텍스트·표 구조·공급자 성능을 나란히 비교합니다. 임시 메모리에서만 처리되며 원문을 저장하지 않습니다.":
      "Compare source pages side-by-side with extracted text, table structures, and provider latency. Runs in transient memory without storing documents.",
    "빠른 샘플": "Quick Samples",
    "한글+영문 런북": "KO+EN Runbook",
    "SLO 지표 표": "SLO Table",
    "스캔 보고서": "Scanned Report",
    "측정 실행": "Run Test",
    "강제 OCR 경로": "Force OCR Path",
    "Markdown 복사": "Copy Markdown",
    "시각 표 모델 확인 중": "Checking Table Vision",
    "임시 메모리에서만 측정하며 문서 원문을 저장하거나 로그에 남기지 않습니다. Born-Digital 페이지는 네이티브 파서, 스캔/저신뢰도 페이지는 로컬 OCR로 자동 분기됩니다.":
      "Runs strictly in transient memory without persisting or logging document text. Born-digital pages parse natively; scanned or low-confidence pages fall back to local OCR.",
    "테스트 대기": "Ready",
    "내장 샘플 1클릭 측정:": "Built-in 1-Click Samples:",
    "한글+영문 런북 (PDF)": "KO+EN Runbook (PDF)",
    "SLO 지표 표 (PDF)": "SLO Table Report (PDF)",
    "스캔 보고서 (PNG)": "Scanned Report (PNG)",
    "파일 선택": "Select File",
    "선택 파일 측정 실행": "Run Selected File",
    "비교 모드": "Compare Mode",
    "인식 언어": "OCR Languages",
    "래스터 DPI": "Raster DPI",
    "강제 OCR 경로 비교": "Force OCR Path",
    "시각 표 모델 (Table Transformer)": "Visual Table Model (Table Transformer)",
    "총 소요 시간": "Total Latency",
    "처리 페이지 · 경로": "Pages · Route",
    "추출 줄 · 문자": "Lines · Characters",
    "표 · 검토 항목": "Tables · Review Flags",
    "원본 페이지 & 영역 오버레이": "Source Page & Region Overlay",
    "영역 표시": "Show Boxes",
    "추출 텍스트": "Extracted Text",
    "감지된 표": "Detected Tables",
    "공급자 비교": "Provider Compare",
    "검토 필요": "Needs Review",
    "Socket Mode 설정 열기": "Open Socket Mode Settings",
    "App-Level Token 생성·복사 (Basic Information)": "Create/Copy App-Level Token (Basic Information)",
    "Bot Token 복사 (OAuth & Permissions)": "Copy Bot Token (OAuth & Permissions)",
    "전송 지연 원인 AI 질의": "Ask AI About Delivery Latency",
    "IAM 설정": "IAM Settings",
    "환경 보기": "View Environment",
    "배포 관리": "Deployment Management",
    "토큰 직접 붙여넣기 · 즉시 적용 (환경변수 파일 편집 불필요)":
      "Paste Token Directly · Apply Immediately (No Env File Editing Required)",
    "저장 즉시 화면에서 삭제": "Cleared from UI on Save",
    "토큰 저장 · 즉시 적용": "Save & Apply Token",
    "Bot Token (xoxb-...) · Signing Secret도 화면에서 직접 붙여넣기 (선택)":
      "Also Paste Bot Token (xoxb-...) & Signing Secret Directly (Optional)",
    "환경변수 파일 열기 불가 시": "When env file is inaccessible",
    "Slack App ID (선택 · 직통 링크 연결)": "Slack App ID (Optional · Direct Links)",
    "방식 · 앱 ID · 채널 저장": "Save Mode · App ID · Channel",
    "적용 완료": "Applied",
    "토큰 교체": "Replace Token",
    "입력 접기": "Hide Input",
    "최근 웹훅 테스트: HTTP 200 OK · 04:35:00": "Last webhook test: HTTP 200 OK · 04:35:00",
    "[FDAI] prod-aks-02 CPU 포화 사전 경고 (+5분 예측)": "[FDAI] prod-aks-02 CPU Saturation Early Warning (+5m Forecast)",
    "근거: prom-01 지표 · 온톨로지 2-Hop 영향 리소스 3건 · 정책 위반 0건":
      "Evidence: prom-01 metrics · 3 ontology 2-hop impacted resources · 0 policy violations",
    "한국어+영어 인식 준비 완료 · Pure-Rust + Tesseract":
      "Korean + English OCR Ready · Pure-Rust + Tesseract",
    "리소스 상태: 미생성 · 전환 시 보호 계획 승인이 필요합니다.":
      "Resource state: Not provisioned · Switching requires protected plan approval.",

    // ===== settings-diagnostics.html =====
    "조회 전용 실시간 진단: 핵심 6개 서비스 상태 표 및 주요 인프라 4종 연결 진단":
      "Read-only live diagnostics: 6 core services status table and 4 core infrastructure connectivity probes",
    "인증·권한·설정·운영 데이터 조회를 담당하는 서비스입니다.":
      "Handles authentication, authorization, settings, and operational data queries.",
    "런북 및 정책 문서 업로드·검증 파이프라인 엔드포인트입니다.":
      "Endpoint for runbook and policy document upload and validation pipelines.",
    "비동기 문서 추출·인덱싱 작업을 처리하는 백그라운드 워커입니다.":
      "Background worker processing asynchronous document extraction and indexing jobs.",
    "승인된 조치만 7대 안전장치와 함께 실행하는 별도 신원 서비스입니다.":
      "Isolated-identity service executing only approved actions under all seven safeguards.",
    "15개 운영 에이전트 조정, 온톨로지 및 정책 평가를 수행합니다.":
      "Orchestrates the 15 operational agents, ontology, and policy evaluation.",
    "거버넌스 지식 베이스와 근거 출처 검색을 제공합니다.":
      "Provides governance knowledge base and evidence provenance search.",
    "PostgreSQL 상태 저장소": "PostgreSQL State Store",
    "로컬 영속 상태·운영 이력·온톨로지 스냅샷 저장소 연결 상태입니다.":
      "Connection status for local persistent state, audit history, and ontology snapshots.",
    "에이전트 간 비동기 이벤트 전달 버스의 컨슈머 지연과 파티션 상태입니다.":
      "Consumer lag and partition health of the asynchronous inter-agent event bus.",
    "온톨로지 캐시": "Ontology Cache",
    "리소스 관계 그래프 조회를 가속하는 스냅샷 캐시 상태입니다.":
      "Snapshot cache health accelerating resource relationship graph queries.",
    "인증 · 키 보관소": "Auth · Key Vault",
    "관리 ID 인증과 서명 키 만료 상태를 점검합니다. 콘솔에 시크릿 값은 노출되지 않습니다.":
      "Checks Managed Identity auth and signing key expiry. No secret values are exposed in the console.",
    "선택적 런타임 프로파일 (미수집)": "Optional Runtime Profile (Uncollected)",
    "명시적인 힙/CPU 진단 요청 전에는 상시 수집하지 않으며 0으로 표시하지 않습니다.":
      "Not collected continuously without an explicit heap/CPU diagnostic request, and never shown as 0.",
    "6 / 6 정상": "6 / 6 Healthy",
    "로컬 6개 서비스 미기동 · 인프라 실측 우선 표시": "6 local services stopped · Showing live infrastructure probes first",
    "547 MB · 활성 풀 12/50 · 영속 저장": "547 MB · Active pool 12/50 · Persistent",
    "컨슈머 지연 0건 · 파티션 정상": "0 consumer lag · Partitions healthy",
    "적중률 98.6% · 최신 스냅샷 동기화": "98.6% hit rate · Latest snapshot synced",
    "관리 ID 인증 · 만료 임박 0건": "Managed Identity Auth · 0 expiring soon",

    // ===== settings-memory.html =====
    "권한 비부여 원칙": "No-Authority-Grant Principle",
    "저장된 운영 메모는 참조 컨텍스트일 뿐이며 실행·승인·정책 우회 권한을 절대 부여하지 않습니다.":
      "Stored operational memories are reference context only and never grant execution, approval, or policy-bypass authority.",
    "만료 임박 운영 메모": "Expiring Operational Memory",
    "만료 3일 이하 메모는 자동 만료 대상입니다. 필요 시 +14일 연장 버튼으로 기한을 연장할 수 있습니다.":
      "Memories expiring within 3 days are queued for auto-expiration. Use +14d Extend if retention is still needed.",
    "prod-core-kr · 정기 배치 점검 창구 02:00~03:00 (KST)":
      "prod-core-kr · Scheduled batch maintenance window 02:00–03:00 (KST)",
    "범위: 구독 (": "Scope: Subscription (",
    "rg-prod-kr-core · 결제 DB 백업 스냅샷 시간대 CPU 스파이크 정상 패턴":
      "rg-prod-kr-core · Normal CPU spike pattern during payment DB backup snapshot window",
    "범위: 리소스 그룹 (": "Scope: Resource Group (",
    "aks-prod-02 · GPU 노드풀 예약 라벨(dedicated=inference) 유지 필요":
      "aks-prod-02 · Keep reserved label (dedicated=inference) on GPU node pool",
    "범위: 리소스 (": "Scope: Resource (",
    "kv-prod-kr · 외부 감사 점검용 임시 읽기 예외 11-30 만료 예정":
      "kv-prod-kr · Temporary read exception for external audit expiring 11-30",
    "범위 필터나 검색어를 초기화하면 전체 활성 운영 메모와 관측 범위를 다시 확인할 수 있습니다.":
      "Reset the scope filter or search query to view all active operational memories and observed scopes again.",
    "조회 대기": "Awaiting query",
    "실측 모드에서 데이터 보존 정책을 불러옵니다.": "Data retention policies load in Live mode.",
    "압축 이력 · 3건": "Compaction History · 3",
    ": 14건 → 4건 압축 (출처 14건 연결 유지)": ": Compacted 14 → 4 (all 14 provenance links preserved)",
    ": 9건 → 3건 압축 (만료 메모 2건 자동 정리)": ": Compacted 9 → 3 (2 expired memories auto-pruned)",
    ": 6건 → 2건 압축 (중복 라벨 메모 통합)": ": Compacted 6 → 2 (duplicate-label memories merged)",

    // ===== JS 01..05 Action Help, Buttons, Statuses, Labels, Tooltips, Errors =====
    "서버 저장 요청": "Request Server Save",
    "현재 패널의 설정을 서버에 제출합니다. 영속 저장 여부는 응답으로 확인하며 읽기 전용 검증은 저장 완료가 아닙니다.":
      "Submits the current panel's settings to the server. Persistence is confirmed by the response; read-only validation is not a completed save.",
    "입력 변경 취소": "Discard Input Changes",
    "현재 패널의 저장하지 않은 입력값을 마지막으로 불러온 값으로 되돌립니다. 서버 설정은 변경하지 않습니다.":
      "Reverts unsaved inputs in the current panel to their last loaded values without modifying server settings.",
    "브라우저 로컬 설정": "Browser-Local Setting",
    "이 브라우저의 표시 환경만 저장합니다. 계정 설정이나 서버 정책은 변경하지 않습니다.":
      "Saves display preferences in this browser only. Account settings and server policies are unchanged.",
    "계정 설정 기본값 입력": "Fill Account Setting Defaults",
    "2단계 확인 후 계정 설정 입력값을 기본값으로 채웁니다. 별도의 서버 저장 요청 전에는 반영되지 않습니다.":
      "Fills account setting inputs with defaults after 2-step confirmation. Not persisted until saved to the server.",
    "읽기 전용 초안 복사": "Copy Read-Only Draft",
    "클립보드에 초안만 복사합니다. 설정 저장, Terraform 실행 또는 Azure 권한 변경은 하지 않습니다.":
      "Copies the draft to the clipboard only. Does not save settings, run Terraform, or mutate Azure permissions.",
    "마스킹된 진단 요약 복사": "Copy Redacted Diagnostic Summary",
    "시크릿과 DSN을 제외한 진단 요약을 클립보드에 복사합니다. 시스템 상태는 변경하지 않습니다.":
      "Copies a diagnostic summary excluding secrets and DSNs to the clipboard without changing system state.",
    "선택한 모델 조합의 서버 안전 규칙을 검사합니다. 모델 호출이나 배포 변경은 하지 않습니다.":
      "Checks server safety rules for the selected model pair without invoking models or changing deployments.",
    "Azure IAM 초안 저장 요청": "Request Azure IAM Draft Save",
    "권한 그룹 초안을 검사하고 허용된 경우 감사 기록과 함께 저장합니다. Azure 권한은 직접 변경하지 않습니다.":
      "Validates the permission group draft and saves it with an audit record when allowed. Never mutates Azure permissions directly.",
    "IAM 기록 저장 요청": "Request IAM Record Save",
    "입력한 대상과 범위에 대한 역할, 담당자 또는 권한 요청 기록을 서버에 제출합니다. 서버 권한 검증은 그대로 적용됩니다.":
      "Submits the role, steward, or permission request record to the server. Server authorization checks still apply.",
    "권한 요청 검토 결정": "Permission Request Review Decision",
    "선택한 권한 요청만 승인 제안하거나 반려합니다. 확인 후 서버에 제출하며 공급자 권한 반영은 별도로 검증해야 합니다.":
      "Proposes approval or rejection for the selected permission request only. Provider-side reflection must be verified separately.",
    "선택한 메모 삭제 요청": "Request Selected Memory Deletion",
    "2단계 확인 후 선택한 운영 메모의 삭제 요청을 제출합니다. 다른 메모와 원본 운영 근거는 대상이 아닙니다.":
      "Submits a deletion request for the selected operational memory after 2-step confirmation. Other memories and source evidence are untouched.",
    "선택한 메모 기한 연장 요청": "Request Selected Memory Extension",
    "선택한 운영 메모의 보존 기한을 14일 연장하도록 요청합니다. 실제 기한은 다시 불러온 기록으로 확인합니다.":
      "Requests a 14-day retention extension for the selected operational memory. Verify the updated expiry after reload.",
    "화면 필터 초기화": "Reset View Filters",
    "검색어와 범위 필터만 초기화합니다. 저장된 데이터는 삭제하거나 변경하지 않습니다.":
      "Resets search and scope filters only. Stored data is neither deleted nor modified.",
    "연결 안전 경계 검사": "Check Connection Safety Boundary",
    "입력한 연결의 안전 경계를 검사합니다. 원격 전송 미측정과 경계 검증 결과를 구분하며 연결 성공을 추정하지 않습니다.":
      "Checks the safety boundary of the entered connection. Distinguishes boundary validation from unmeasured remote delivery without assuming connectivity.",
    "승인 연결 계획 질문": "Ask Approval Link Plan",
    "채팅에 보호 계획 작성 요청을 넣습니다. 승인 채널을 활성화하거나 서버에 계획을 저장하지 않습니다.":
      "Sends a protected plan drafting prompt to chat without enabling approval channels or saving a plan.",
    "정책 JSON 입력 정렬": "Format Policy JSON Input",
    "입력한 JSON의 형식을 정렬합니다. 정책 리비전은 저장하지 않습니다.":
      "Formats the entered JSON text without saving a policy revision.",
    "저장 전 설정 입력": "Pre-Save Setting Input",
    "현재 패널의 입력값만 바꿉니다. 별도의 저장 요청과 서버 검증 전에는 계정 또는 운영 정책에 반영하지 않습니다.":
      "Updates only the current panel's input value. Not applied to account or runtime policy until saved and validated.",
    "현재 패널 다시 조회": "Refresh Current Panel",
    "현재 패널의 측정 기록을 다시 불러옵니다. 운영 리소스나 설정은 변경하지 않습니다.":
      "Reloads measured records for the current panel without modifying operational resources or settings.",
    "마스킹된 연동 주소 표시": "Toggle Masked Integration URL",
    "서버가 제공한 표시용 주소를 잠시 보여 주거나 숨깁니다. 시크릿을 조회하거나 연결 설정을 저장하지 않습니다.":
      "Temporarily reveals or hides the server-provided display URL without fetching secrets or saving settings.",
    "알림 미리보기 표시 형식": "Notification Preview Format",
    "현재 화면의 알림 미리보기를 HTML 또는 텍스트로 전환합니다. 이메일을 발송하지 않습니다.":
      "Switches the notification preview between HTML and plain text without sending any email.",
    "화면 탐색": "View Navigation",
    "설정 패널, 하위 탭 또는 조회 목록의 표시만 바꿉니다. 저장된 설정은 변경하지 않습니다.":
      "Changes only the visible settings panel, subtab, or list without modifying saved settings.",
    "보존 정책 안내 확인": "Review Retention Policy Guide",
    "운영 메모 보존·삭제 안전 규칙을 읽고 확인합니다. 메모나 보존 기한은 변경하지 않습니다.":
      "Reviews operational memory retention and deletion safety rules without modifying memories or expiry.",
    "요청 없이 닫기": "Close Without Request",
    "열린 확인 또는 안내를 닫습니다. 서버에 변경 요청을 보내지 않습니다.":
      "Closes the open confirmation or dialog without sending any server request.",
    "입력 변경 취소 후 이동": "Discard Changes & Navigate",
    "현재 패널에서 저장하지 않은 입력값을 되돌린 뒤 선택한 패널로 이동합니다. 서버 설정은 변경하지 않습니다.":
      "Reverts unsaved inputs in the current panel and navigates to the selected panel without modifying server settings.",
    "연결 경계 검사": "Check Boundary",
    "기한 연장 요청 (+14일)": "Request Extend (+14d)",
    "IAM 초안 저장 요청": "Request IAM Draft Save",
    "계정 기본값 채우기": "Fill Account Defaults",
    "설정 변경 영향 확인": "Confirm settings change impact",
    "현재 설정": "Current settings",
    "영향 확인 후 요청": "Confirm impact & submit",
    "입력 상태가 바뀌었습니다. 값을 확인한 뒤 다시 요청하세요.":
      "Input values changed. Review the values and submit again.",
    "요청을 완료하지 못했습니다. 입력값은 유지됩니다. 연결 상태를 확인한 뒤 다시 시도하세요.":
      "Request could not be completed. Your inputs are preserved. Check connectivity and try again.",
    "현재 패널에서 딥링크 항목을 찾을 수 없거나 모호합니다.":
      "Deep-link item is unavailable or ambiguous in this panel.",
    "딥링크 항목을 불러오지 못했습니다.": "Unable to load the deep-link item.",

    // ===== Probe, Collector, Model, Service, Storage, Retention descriptions =====
    "긴급 중단(Kill Switch) 상태를 즉시 읽을 수 있는지 확인합니다.":
      "Checks whether the Kill Switch state can be read immediately.",
    "독립 교차 검증 모델 호출 경로의 응답성을 확인합니다.":
      "Checks responsiveness of the independent cross-verification model path.",
    "의미 검색용 임베딩 모델 응답을 점검합니다.":
      "Checks responsiveness of the semantic search embedding model.",
    "안전 통제 정책(Rego) 컴파일 및 평가를 검증합니다.":
      "Verifies compilation and evaluation of Rego safety control policies.",
    "영속 상태 저장소 읽기·연결 상태를 점검합니다.":
      "Checks read and connection health of the persistent state store.",
    "과거 장애 및 운영 사례 학습 이력을 수집합니다.":
      "Collects historical incident and operational case-learning records.",
    "Azure 구독 리소스 인벤토리를 읽기 전용으로 수집합니다.":
      "Collects Azure subscription resource inventory in read-only mode.",
    "AKS 파드·노드풀 상태를 읽기 전용으로 관측합니다.":
      "Observes AKS pod and node-pool state in read-only mode.",
    "Azure FOCUS 일일 비용 내보내기 데이터를 수집합니다.":
      "Collects Azure FOCUS daily cost export data.",
    "사례 이력 저장소 미구성": "Case history store not configured",
    "비용 내보내기 컨테이너 미연결": "Cost export container not connected",
    "구독 비용 읽기 권한 미확인": "Subscription cost read permission unverified",
    "미구성": "Not configured",
    "문서·리소스 의미 검색용 벡터 임베딩을 생성합니다.":
      "Generates vector embeddings for semantic search over documents and resources.",
    "반복 운영 이벤트 분류 및 초기 품질 판정을 수행합니다.":
      "Performs repeatable operational event classification and initial quality gating.",
    "복합 장애 원인 분석(RCA) 및 잔여 모호성 추론을 담당합니다.":
      "Handles complex root cause analysis (RCA) and residual ambiguity reasoning.",
    "주 모델과 다른 공급자로 T2 추론 결과를 교차 검증합니다.":
      "Cross-verifies T2 reasoning outputs using a different provider from the primary model.",
    "운영자 대화 요약과 일일 브리핑 초안을 생성합니다.":
      "Generates operator conversation summaries and daily briefing drafts.",
    "인증·권한·설정 및 운영 데이터 조회를 담당하는 핵심 API 서비스입니다.":
      "Core API service handling authentication, authorization, settings, and operational data queries.",
    "런북 및 정책 문서 업로드·검증 파이프라인을 담당합니다.":
      "Handles runbook and policy document upload and validation pipelines.",
    "비동기 OCR 및 지식 인덱싱 작업을 처리하는 백그라운드 워커입니다.":
      "Background worker processing asynchronous OCR and knowledge indexing jobs.",
    "승인된 조치만 7대 안전장치와 함께 실행하는 별도 신원 실행 서비스입니다.":
      "Isolated-identity execution service running only approved actions under all seven safeguards.",
    "15-판테온 에이전트 조정, 온톨로지 및 정책 평가를 수행합니다.":
      "Orchestrates the 15-pantheon agents, ontology, and policy evaluation.",
    "실행 환경 준비 상태를 검증하는 점검 항목입니다.":
      "Startup readiness probe validating the runtime environment.",
    "없음": "None",
    "모델 기능": "Model Capability",
    "승인된 AI 모델 카탈로그에 바인딩된 운영 기능입니다.":
      "Operational capability bound to the approved AI model catalog.",
    "관측 범위": "Observed Scope",
    "연결된 Azure 구독": "Connected Azure Subscriptions",
    "서비스": "Service",
    "FDAI 핵심 런타임 서비스입니다.": "Core FDAI runtime service.",
    "구독": "Subscription",
    "소프트 삭제": "Soft delete",
    "영구 삭제": "Hard delete",
    "암호화 폐기": "Cryptographic erasure",
    "핫 스토리지 전용": "Hot storage only",
    "웜 아카이브": "Warm archive",
    "콜드 아카이브": "Cold archive",
    "운영 이력 기록": "Audit trail record",
    "운영 참조 메모": "Operational reference memory",
    "장애 대응 근거": "Incident response evidence",

    // ===== Cross-domain links & Inspector / Drawer labels =====
    "온보딩 · 커넥터 설정 →": "Onboarding · Connector Settings →",
    "AI 비용 · 토큰 사용량 →": "AI Cost · Token Usage →",
    "외부 저장소 · GitHub 연동 →": "External Repos · GitHub Integration →",
    "온톨로지 · 범위 탐색기 →": "Ontology · Scope Explorer →",
    "운영 이력 기록 보기 →": "View Audit History →",
    "운영 이력 이력 보기 →": "View Audit History →",
    "신뢰 라우팅 정책 보기 →": "View Trust Routing Policy →",
    "신뢰 라우팅 보기 →": "View Trust Routing →",
    "실시간 관제 화면 보기 →": "View Live Telemetry →",
    "전체 현황 대시보드 →": "Overview Dashboard →",
    "실행 환경 · 수집기 보기 →": "View Environment & Collectors →",
    "시스템 상태 진단 보기 →": "View System Diagnostics →",
    "AI 모델 비용 현황 보기 →": "View AI Model Cost Overview →",
    "인수인계 · 담당자 현황 →": "Handover & Stewardship Status →",
    "온톨로지 상세 보기 →": "View Ontology Details →",
    "실측 모드": "Live Mode",
    "선택한 설정 항목의 영향과 안전 기준을 질문할 수 있습니다.":
      "Ask about the operational impact and safety criteria of the selected setting.",
    "일반 설정 항목": "General Setting Item",
    "브라우저 또는 계정별 일반 환경 설정 항목입니다.":
      "Browser-local or account-scoped general preference item.",
    "브라우저 범위": "Browser scope",
    "계정 범위": "Account scope",
    "적용됨": "Applied",
    "현재 설정 값": "Current Value",
    "동기화 상태": "Sync State",
    "저장 범위 코드": "Storage Scope Code",
    "설정 API": "Settings API",
    "사람 역할 매핑": "Human Role Mapping",
    "권한 정의": "Permission Definition",
    "권장 Azure IAM": "Recommended Azure IAM",
    "검증 API": "Validation API",
    "운영 정책 항목": "Runtime Policy Item",
    "운영 제어 루프의 실행 안전 한도를 정의합니다.":
      "Defines execution safety limits for the operational control loop.",
    "정책 항목": "Policy Item",
    "현재 적용 값": "Active Value",
    "적용 경계": "Enforcement Boundary",
    "헌법 불변식 (해제 불가)": "Constitutional Invariant (Non-Disableable)",
    "고영향/실행 한도 정책": "High-Impact / Execution Limit Policy",
    "정책 리비전": "Policy Revision",
    "정책 API": "Policy API",
    "항상 강제 (seven_safeguards_required)": "Always enforced (seven_safeguards_required)",
    "외부 연동 항목": "External Integration Item",
    "전송 경계와 시크릿 비노출 원칙을 준수하는 외부 연동 구성입니다.":
      "External integration adhering to transport boundaries and no-secret-exposure principles.",
    "전송 경계": "Transport Boundary",
    "경계 상태": "Boundary Status",
    "시크릿 콘솔 노출": "Console Secret Exposure",
    "원천 차단 (0건)": "Blocked at source (0)",
    "엔드포인트 API": "Endpoint API",
    "마스킹된 URL": "Masked URL",
    "선택한 설정 항목의 요약 정보입니다.": "Summary of the selected settings item.",
    "확인됨": "Verified",
    "설정 영역": "Settings Area",
    "고유 딥링크": "Deep Link",
    "설정 항목": "Setting Item",
    "최신 운영 이력 시퀀스": "Latest Audit Sequence",
    "온톨로지 계통 워터마크": "Ontology Lineage Watermark",
    "최신 관측 이벤트": "Latest Observed Event",
    "읽기 전용 보호 모드 안내": "Read-Only Protection Mode Notice",
    "현재 콘솔은 안전한 검증 전용으로 실행 중이어서 DB 영속 저장이 잠겨 있습니다. 로컬 개발 환경에서 저장이 필요하면 FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1로 기동하세요.":
      "The console is running in safe validation-only mode with DB persistence locked. For local development saves, restart with FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1.",
    "✕ 오류": "✕ Error",
    "이 브라우저에서는 클립보드를 사용할 수 없습니다. 복사할 내용을 직접 선택하세요.":
      "Clipboard is unavailable in this browser. Select and copy the content manually.",
    "복사하지 못했습니다. 클립보드 권한을 확인한 뒤 다시 시도하세요.":
      "Copy failed. Check clipboard permissions and try again.",
    "입력 오류 또는 읽기 전용 제한을 확인한 뒤 저장할 수 있습니다.":
      "Resolve input validation errors or read-only restrictions before saving.",
    "저장할 변경 사항이 없습니다.": "No changes to save.",

    // ===== Validation, Save, Auto-save, Reset, Webhook, Diagnostics, Memory, IAM dynamic strings =====
    "유효한 국제 표준 시간대(예: Asia/Seoul, UTC, America/New_York)를 입력해야 저장할 수 있습니다.":
      "Enter a valid IANA timezone (e.g., Asia/Seoul, UTC, America/New_York) before saving.",
    "시간대 확인 필요": "Check timezone",
    "일일 브리핑 시각은 0~23 사이 정수를 입력해야 저장할 수 있습니다.":
      "Daily briefing hour must be an integer between 0 and 23.",
    "경고: 주 추론 모델과 독립 검증 모델은 서로 다른 공급자를 선택해야 저장할 수 있습니다.":
      "Warning: Primary reasoning and independent verifier models must use different providers.",
    "직접 지정 이메일 입력 대기": "Awaiting custom email input",
    "현재 자율성 프로필과 승인 만료 시간도 함께 저장합니다. 고영향 설정이 포함되면 명시적인 확인이 필요합니다.":
      "The current autonomy profile and approval expiry will be saved together. High-impact changes require explicit confirmation.",
    "JSON 형식을 확인해 주세요. 중괄호 { }로 감싼 객체여야 저장할 수 있습니다.":
      "Check the JSON format. It must be a JSON object wrapped in { }.",
    "정책 JSON 크기는 4096바이트를 초과할 수 없습니다.":
      "Policy JSON cannot exceed 4096 bytes.",
    "정책 JSON 중첩 깊이는 최대 4단계까지 허용됩니다.":
      "Policy JSON nesting depth cannot exceed 4 levels.",
    "정책 JSON 배열 항목은 최대 32개까지 허용됩니다.":
      "Policy JSON arrays cannot exceed 32 items.",
    "정책 JSON 키 개수는 최대 32개까지 허용됩니다.":
      "Policy JSON cannot exceed 32 keys.",
    "허용되지 않는 예약 키(__proto__/constructor/prototype)가 포함되어 있습니다.":
      "Contains prohibited reserved keys (__proto__, constructor, or prototype).",
    "정책 JSON 키에 제어 문자가 포함되어 있습니다.":
      "Policy JSON key contains control characters.",
    "정책 JSON 문자열 값이 너무 길거나 제어 문자가 포함되어 있습니다.":
      "Policy JSON string value is too long or contains control characters.",
    "자가 승인 금지 불변식: 본인 요청은 승인하거나 반려할 수 없습니다.":
      "No-self-approval invariant: you cannot approve or reject your own request.",
    "조사 턴 예산은 10~300 사이 정수여야 저장할 수 있습니다.":
      "Investigation turn budget must be an integer between 10 and 300.",
    "배치 동시 실행 상한은 1~4 사이 정수여야 저장할 수 있습니다.":
      "Batch concurrency limit must be an integer between 1 and 4.",
    "올바른 이메일 주소 형식(예: oncall@company.com)을 입력하세요.":
      "Enter a valid email address (e.g., oncall@company.com).",
    "해제": "disabled",
    "계정 설정을 기본값으로 복원하고 자동 저장합니다.":
      "Restoring account settings to defaults and auto-saving.",
    "정책 JSON을 보기 좋게 정렬했습니다.": "Policy JSON formatted.",
    "JSON 구문 오류가 있어 정렬할 수 없습니다.": "Cannot format due to a JSON syntax error.",
    "연결 오류": "Connection error",
    "입력값 또는 서버 연결을 확인하세요.": "Check your inputs or server connection.",
    "읽기 전용 보호 모드": "Read-Only Protection Mode",
    "서버 반영 완료": "Saved to server",
    "자동 저장 완료": "Auto-saved",
    "검증 통과 (읽기 전용 보호 모드)": "Validation passed (read-only protection mode)",
    "입력값 또는 공급자 분리를 확인하세요.": "Check inputs or provider separation.",
    "안전 규칙 검증 통과 (읽기 전용 보호 · PR 초안 전용)":
      "Safety rules passed (read-only protection · PR draft only)",
    "정책 JSON 형식을 확인하세요. 저장 요청을 보내지 않았습니다.":
      "Check policy JSON format. No save request was sent.",
    "고영향 변경 확인이 필요합니다.": "High-impact change confirmation is required.",
    "정책 리비전 반영 완료": "Policy revision saved",
    "불변식·위험확인 검증 통과 (읽기 전용 보호)":
      "Invariants & risk check passed (read-only protection)",
    "검증 통과 (시크릿 미노출 · 읽기 전용 보호)":
      "Validation passed (no secrets exposed · read-only protection)",
    "확인 중...": "Checking...",
    "실측 근거 동기화 완료": "Live evidence synchronized",
    "미수집 경계 확인 · 0 대체 없음": "Uncollected boundary verified · No 0 substitution",
    "서로 다른 공급자를 선택해야 합니다.": "Select two different providers.",
    "T2 혼합 모델 정책 PR 초안을 클립보드에 복사했습니다.":
      "Copied T2 mixed-model policy PR draft to clipboard.",
    "권한 결정 검증만 통과했습니다. 읽기 전용 모드에서는 결정 기록을 저장하지 않습니다.":
      "Permission decision validation passed only. Decisions are not persisted in read-only mode.",
    "승인 제안 기록 (공급자 반영 별도 확인)": "Approval proposal recorded (verify provider reflection separately)",
    "반려 결정 기록": "Rejection decision recorded",
    "승인 제안이 기록": "approval proposal recorded",
    "반려 처리": "rejected",
    "HTTPS 공용 주소가 아니거나 내부망 우회(SSRF) 차단 규칙에 위배됩니다.":
      "Must be a public HTTPS URL and comply with SSRF protection rules.",
    "원격 경계 검증 완료": "Remote boundary check passed",
    "SSRF·마스킹 경계 통과 (원격 전송 미측정)": "SSRF & masking boundary passed (remote delivery not measured)",
    "채팅을 사용할 수 없습니다. 승인 연결 상태는 변경하지 않았습니다.":
      "Chat is unavailable. Approval link state was not modified.",
    "현재 설정의 Teams A1 양방향 승인 연결을 위한 보호 계획 초안을 작성해 주세요. 승인과 실행을 분리하고, 서명 검증과 영향 범위를 명시하세요. 설정 변경은 실행하지 마세요.":
      "Draft a protected plan for the Teams A1 bidirectional approval link in current settings. Separate approval from execution, specify signature verification and impact scope, and do not execute any settings changes.",
    "SSRF·권한 경계 확인 완료 (원격 전송 미측정)":
      "SSRF & permission boundary verified (remote delivery not measured)",
    "웹훅 주소 안전성(내부망 우회 차단·마스킹) 사전 점검을 통과했습니다.":
      "Webhook URL passed safety preflight (SSRF blocking & masking).",
    "미연결 (로컬 서비스 6종 미기동)": "Disconnected (6 local services stopped)",
    "미측정 상태": "Not measured",
    "진단 응답을 아직 수신하지 못했습니다. 미측정 값을 0ms 또는 정상으로 대체하지 않습니다.":
      "No diagnostic response received yet. Unmeasured values are never substituted with 0ms or Healthy.",
    "온톨로지 · 카탈로그 런타임": "Ontology · Catalog Runtime",
    "인증 · 감사 무결성 체인": "Auth · Audit Integrity Chain",
    "미수집 (수집기 미연결)": "Uncollected (collector disconnected)",
    "진단 API 미연결 (미수집)": "Diagnostics API disconnected (uncollected)",
    "네트워크 단절": "Network disconnected",
    "! 저하": "! Degraded",
    "미수집 상태": "Uncollected",
    "로컬 대상 포트가 비활성 상태입니다. 미도달 서비스를 0ms 또는 정상으로 위장하지 않습니다.":
      "Local target port is inactive. Unreachable services are never disguised as 0ms or Healthy.",
    "정상 응답": "Healthy response",
    "응답 주의": "Elevated latency",
    "현재 대상 포트에 연결되지 않아 미측정 상태로 표시됩니다.":
      "Currently unreachable on the target port and shown as not measured.",
    "서비스 상태": "Service Status",
    "저하": "Degraded",

    // ===== Settings Provision, Onboarding & Delivery History =====
    "배포 · 초기 설정": "Deployment · Onboarding",
    "배포 관리 · 초기 설정": "Deployment Management · Onboarding",
    "배포 관리": "Deployment Management",
    "관제 범위": "Monitoring Scope",
    "기본 환경": "Core Environment",
    "AI 운영": "AI Operations",
    "접근 및 연동": "Access & Integrations",
    "진단 및 메모": "Diagnostics & Notes",
    "관제 범위 설정 →": "Monitoring Scope Settings →",
    "배포 · 초기 설정 보기 →": "View Deployment & Onboarding →",
    "FDAI가 관측할 구독·리소스 그룹 범위 설정과 초기 설정 준비 상태 점검":
      "Configure subscriptions and resource groups observed by FDAI and inspect onboarding readiness",
    "FDAI가 관측할 구독과 리소스 그룹을 지정하고 초기 설정 준비 상태를 점검합니다.":
      "Choose subscriptions and resource groups observed by FDAI and inspect onboarding readiness.",
    "초기 설정 체크리스트": "Onboarding Checklist",
    "3대 배포 경로(Hub · 소스 빌드 · 오프라인), 7단계 배포 재생 현황 및 비공개 클러스터 연결 진단":
      "Three deployment paths (Hub, source build, offline), 7-stage replay progress, and private cluster diagnostics",
    "Hub 서명 이미지 · 소스 빌드(--source) · 서명 오프라인 패키지 배포 재생 근거와 비공개 클러스터 연결 상태를 확인합니다.":
      "Inspect replay evidence for Hub signed images, source builds (--source), signed offline bundles, and private cluster status.",
    "3대 배포 경로(Hub · 소스 빌드 · 오프라인), 7단계 배포 재생 현황, 비공개 클러스터 연결 및 초기 설정 체크리스트":
      "Three deployment paths (Hub, source build, offline), 7-stage replay progress, private cluster setup, and onboarding checklist",
    "Hub 서명 이미지 · 소스 빌드(--source) · 서명 오프라인 패키지 배포 재생 근거와 초기 설정 준비 상태를 확인합니다.":
      "Inspect replay evidence for Hub signed images, source builds (--source), signed offline bundles, and onboarding readiness.",
    "배포 근거 스트림": "Provisioning Evidence Stream",
    "실행 ID": "Run ID",
    "전체 진행률": "Overall Progress",
    "실행 경계": "Execution Boundary",
    "조회 전용 · 재생 근거": "Read-Only · Replay Evidence",
    "1. Hub 서명 이미지 (기본)": "1. Hub Signed Image (Default)",
    "hub.msfdai.com 공개키 서명 + 다이제스트 고정 이미지 배포":
      "hub.msfdai.com public-key signed + digest-pinned image deployment",
    "서명 다이제스트 검증됨": "Signed Digest Verified",
    "2. 로컬 소스 빌드 (--source)": "2. Local Source Build (--source)",
    "Hub 독립적 1줄 소스 배포 (기본 30일 Trial · 키 선택 시 전체 권한)":
      "Hub-independent one-line source deploy (30-day Trial default; full entitlement with key)",
    "명시적 --source 전용": "Explicit --source Only",
    "3. 서명 오프라인 패키지": "3. Signed Offline Package",
    "폐쇄망 환경용 서명 번들 반입 및 무결성 체크섬 검증":
      "Air-gapped signed bundle import and checksum verification",
    "폐쇄망 지원": "Air-Gap Ready",
    "Hub 서명 이미지 · 7단계 배포 재생 현황": "Hub Signed Image · 7-Stage Replay Progress",
    "다이제스트 검증 후 실패 시 임의로 소스 빌드로 우회하지 않습니다.":
      "Never silently falls back to source builds after digest verification failure.",
    "단계 진행": "Stages",
    "준비 상태": "Readiness",
    "생성 리소스": "Resources",
    "비공개 클러스터 연결 설정": "Private Cluster Connection Setup",
    "외부에서 직접 접속할 수 없는 클러스터의 수집 방식을 선택하고 관리자 승인 요청을 보냅니다.":
      "Choose an observation channel for private clusters and submit an administrator approval request.",
    "새로고침": "Refresh",
    "배포 요약 · 최근 완료 프로브": "Deployment Summary · Recent Completed Probes",
    // Static attributes and link text of settings-provision.html that had no catalog entry.
    "배포 요약 및 최근 완료 프로브": "Deployment summary and recent completed probes",
    "배포 · 초기 설정 하위 보기": "Deployment and onboarding sub-views",
    "실행 ID 복사": "Copy run ID",
    "실행 환경 · 수집기 보기": "View Environment & Collectors",
    "공개키 서명 + 다이제스트 고정": "Public-key signature + pinned digest",
    "실패 시 임의 소스 빌드 우회 금지": "No silent source-build fallback on failure",
    "Hub 독립 1줄 배포": "Hub-independent one-line deployment",
    "기본 30일 Trial · 키 선택 시 전체 권한": "30-day Trial by default · full entitlement when the key selects it",
    "폐쇄망 서명 번들": "Signed air-gap bundle",
    "반입 체크섬 검증 후 배포": "Deploy after import checksum verification",
    "초기 설정 단계별 체크리스트": "Onboarding Step-by-Step Checklist",
    "각 항목의 준비 완료 여부를 점검할 수 있습니다. 미구성 항목은 해당 설정 화면으로 바로 이동합니다.":
      "Inspect readiness for each item. Unconfigured items link directly to the corresponding settings screen.",
    "준비 상태 요약 · 누락 권한": "Readiness Summary · Missing Permissions",
    "완료율": "Completion Rate",
    "확인된 리소스": "Verified Resources",
    "누락 리소스": "Missing Resources",
    "누락 RBAC 역할": "Missing RBAC Roles",
    "IAM 접근 권한 요청 열기": "Open IAM Access Requests",
    "배포 관리에서 리소스 확인": "Inspect Resources in Deployment",
    "초기 설정 점검 AI 질문": "Ask AI About Onboarding Check",
    "외부 채널 연동 설정": "External Channel Settings",
    "알림 전송 이력 · 브레이커": "Notification Delivery History · Breakers",
    "채널별 전송 성공률 · 재시도 · 전송 실패 보관함(DLQ)":
      "Channel Delivery Success Rate · Retries · Dead-Letter Queue (DLQ)",
    "채널 버튼을 클릭하면 하단 전송 이력 테이블이 해당 채널로 필터링됩니다.":
      "Click a channel filter to narrow the delivery history table below.",
    "전체 채널": "All Channels",
    "전송 ID": "Delivery ID",
    "채널": "Channel",
    "연계 항목": "Linked Item",
    "상태 · 재시도": "Status · Retries",
    "지연": "Latency",
    "시각": "Time",
    "채널 서킷 브레이커 · 지연 지표": "Channel Circuit Breakers · Latency Metrics",
    "조회 전용: 채널 전송 상태와 중복 방지 기록만 확인합니다.":
      "Read-only: inspect channel delivery status and deduplication records.",
    "이력 새로고침": "Refresh History",
    "전송 지연 원인 AI 질의 →": "Ask AI About Delivery Latency →",
    "운영 설정 · 9개 카테고리 · Esc 키로 이전 화면 복귀":
      "Operations Settings · 9 categories · Press Esc to return",
    "운영 설정 · 10개 카테고리 · Esc 키로 이전 화면 복귀":
      "Operations Settings · 10 categories · Press Esc to return",
    "배포 · 초기 설정 체크리스트 →": "Deployment · Onboarding Checklist →",
    "사용자 · 권한 설정 →": "Users & Permissions Settings →",

    // ===== C100-102..112 Upgrade Additions =====
    "설정 메뉴 필터... (Esc 초기화)": "Filter settings... (Esc to clear)",
    "CSV 내보내기": "Export CSV",
    "수집기 목록 CSV 내보내기": "Export collector list as CSV",
    "차단 사유 복사": "Copy Block Reason",
    "수집기 차단 사유를 클립보드에 복사했습니다.": "Copied collector block reason to clipboard.",
    "T0 규칙 우선": "T0 Deterministic First",
    "T1 자동 선택": "T1 Auto-Pick",
    "T2 공급자 분리": "T2 Provider Separation",
    "열 제목을 클릭하면 T1 속도 측정 결과를 정렬할 수 있습니다.":
      "Click column headers to sort T1 latency results.",
    "자율성 프로필 변경 · 위험도 및 안전 경계 확인":
      "Autonomy Profile Change · Risk & Safety Boundary Check",
    "고영향 변경 확인 필요": "High-Impact Confirmation Required",
    "프로필을 변경해도 7대 안전장치, 승인자≠실행자 분리, 침묵 자동 거부 불변식은 해제되지 않습니다.":
      "Changing profiles never disables the seven safeguards, approver≠executor separation, or silence-as-denial.",
    "7대 안전장치(중단 조건·롤백·영향 한도·사전검증·잠금·멱등키·2단계 감사) 유지 확인":
      "Confirm all seven safeguards remain enforced (stop condition, rollback, blast radius, dry-run, lock, idempotency, two-phase audit)",
    "승인자 신원과 실행자 신원 분리 및 비승인(A4) 자동 거부 경계 확인":
      "Confirm approver≠executor identity separation and automatic A4 denial boundary",
    "변경 사항이 운영 감사 이력에 영구 기록됨을 확인":
      "Confirm this change is permanently recorded in the operational audit trail",
    "자가 승인 차단 사유": "Self-Approval Block Reason",
    "승인자 ≠ 실행자 헌법 불변식에 따라 요청자 본인의 권한 승격·역할 부여 요청은 UI와 서버 양측에서 모두 차단됩니다. 반드시 다른 Owner 계정으로 검토·승인해야 합니다.":
      "Under the approver ≠ executor constitutional invariant, self-approval of privilege elevation or role grants is blocked in both UI and server. Another Owner account must review and approve.",
    "DLQ (실패·재시도)": "DLQ (Failed · Retrying)",
    "6대 핵심 서비스 및 4종 인프라 헬스 프로브를 일괄 재측정할 수 있습니다.":
      "Run a batch health re-probe across all 6 core services and 4 infrastructure targets.",
    "6대 핵심 서비스 및 4종 인프라 헬스 프로브 일괄 재측정 중...":
      "Re-probing all 6 core services and 4 infrastructure targets...",
    "만료: 전체": "Expiry: All",
    "7일 이내 만료": "Expiring within 7 days",
    "8일 이상 남음": "8+ days remaining",
    "메모 만료 필터": "Memory expiry filter",
    "검색어와 범위·만료 필터를 초기화했습니다. 저장된 메모는 변경하지 않았습니다.":
      "Cleared search, scope, and expiry filters. Saved memories were not modified.",

    // ===== Wave 2 (W2-098..108) Upgrade Additions =====
    "설정 JSON 복사": "Copy Settings JSON",
    "현재 표시 환경설정 JSON 복사": "Copy current display settings as JSON",
    "현재 표시 환경설정 JSON을 클립보드에 복사했습니다.": "Copied current display settings JSON to clipboard.",
    "초기화": "Reset",
    "수집기 필터 초기화": "Reset collector filters",
    "수집기 필터를 초기화했습니다.": "Reset collector filters.",
    "요약 JSON 복사": "Copy Summary JSON",
    "배포 단계 요약 JSON 복사": "Copy deployment stage summary as JSON",
    "배포 단계 요약 JSON을 클립보드에 복사했습니다.": "Copied deployment stage summary JSON to clipboard.",
    "미완료만 보기": "Incomplete Only",
    "미완료 초기 설정 항목이 없습니다": "No incomplete onboarding items",
    "모든 초기 설정 항목이 완료 상태로 표시되어 있습니다.": "All onboarding checklist items are marked complete.",
    "T1 결과 CSV": "T1 Results CSV",
    "T1 속도 측정 결과 CSV 내보내기": "Export T1 latency results as CSV",
    "변경 전/후 Diff:": "Before / After Diff:",
    "권한 그룹 비교 표 CSV 내보내기": "Export permission group comparison table as CSV",
    "Azure 권한 그룹 비교 표를 CSV로 내보냈습니다.": "Exported Azure permission group comparison table to CSV.",
    "JSON 복사": "Copy JSON",
    "알림 전송 이력 JSON 복사": "Copy notification delivery history as JSON",
    "진단 리포트 JSON 복사": "Copy Diagnostics Report JSON",
    "6대 서비스 진단 리포트 JSON 복사": "Copy 6-service diagnostics report as JSON",

    // ===== Wave 3 (W3-098..108) Upgrade Additions =====
    "라이트, 다크 또는 시스템 화면 테마를 즉시 전환합니다.":
      "Switch immediately between Light, Dark, or System display themes.",
    "시스템": "System",
    "보기 밀도": "View Density",
    "카드와 테이블의 행 간격을 기본 또는 조밀 모드로 전환합니다.":
      "Switch card and table row spacing between Comfortable and Compact modes.",
    "보기 밀도 선택": "Select view density",
    "기본": "Comfortable",
    "조밀": "Compact",
    "컬럼 선택": "Columns",
    "마크다운 요약 복사": "Copy Markdown Summary",
    "초기 설정 체크리스트 마크다운 요약 복사": "Copy onboarding checklist Markdown summary",
    "초기 설정 체크리스트 마크다운 요약을 복사했습니다.": "Copied onboarding checklist Markdown summary.",
    "정책 요약 복사": "Copy Policy Summary",
    "운영 정책 마크다운 요약 복사": "Copy runtime policy Markdown summary",
    "운영 정책 마크다운 요약을 복사했습니다.": "Copied runtime policy Markdown summary.",
    "권한 그룹 검색...": "Search permission groups...",
    "Azure 권한 그룹 검색": "Search Azure permission groups",
    "전송 ID·항목 검색...": "Search delivery ID or item...",
    "알림 전송 이력 검색": "Search notification delivery history",
    "보기 저장": "Save View",
    "현재 알림 전송 이력 보기 저장": "Save current delivery history view",

    // ===== Wave 4 (W4-098..108) Upgrade Additions =====
    "폰트 스케일": "Font Scale",
    "콘솔 전체 본문과 표의 글꼴 크기를 즉시 확대·복원합니다.":
      "Immediately scale body and table font sizes across the console.",
    "폰트 스케일 선택": "Select font scale",
    "자동 새로고침 주기": "Auto-Refresh Interval",
    "실시간 조회 패널의 자동 갱신 주기를 조정하거나 일시정지합니다.":
      "Adjust or pause the auto-refresh interval for live read-only panels.",
    "자동 새로고침 주기 선택": "Select auto-refresh interval",
    "일시정지": "Pause",
    "JSONL 내보내기": "Export JSONL",
    "수집기 상태 목록 JSONL 내보내기": "Export collector status list as JSONL",
    "배포·초기설정 체크리스트 JSONL 내보내기": "Export deployment and onboarding checklist as JSONL",
    "T1 결과 JSONL": "T1 Results JSONL",
    "T1 속도 측정 결과 JSONL 내보내기": "Export T1 latency results as JSONL",
    "권한 그룹 비교 목록 JSONL 내보내기": "Export permission group comparison list as JSONL",
    "알림 전송 이력 JSONL 내보내기": "Export notification delivery history as JSONL",
    "진단 JSONL": "Diagnostics JSONL",
    "6대 서비스 진단 결과 JSONL 내보내기": "Export 6-service diagnostics results as JSONL",
    "메모 JSONL": "Memory JSONL",
    "운영 메모 목록 JSONL 내보내기": "Export operational memory list as JSONL",

    // ===== Wave 5 (W5-098..108) Upgrade Additions =====
    "워크스페이스 환경설정 백업 · 가져오기": "Workspace Settings Backup · Import",
    "현재 브라우저 표시 환경설정 프로파일을 JSON 파일로 백업하거나 복원합니다.":
      "Back up or restore your current browser display settings profile as a JSON file.",
    "환경설정 백업 (.json)": "Backup Settings (.json)",
    "환경설정 가져오기": "Import Settings",
    "워크스페이스 환경설정 백업 (.json)": "Back up workspace settings (.json)",
    "워크스페이스 환경설정 가져오기": "Import workspace settings",
    "환경설정 JSON 파일 선택": "Choose settings JSON file",
    "메모장에 스냅샷 추가": "Add Snapshot to Scratchpad",
    "실행 환경 스냅샷을 메모장에 추가": "Add environment snapshot to scratchpad",
    "인쇄": "Print",
    "배포 및 초기 설정 현황 인쇄": "Print deployment and onboarding status",
    "운영 정책 요약을 메모장에 추가": "Add runtime policy summary to scratchpad",
    "사용자 및 권한 요약 인쇄": "Print users and permissions summary",
    "알림 전송 이력 스냅샷을 메모장에 추가": "Add delivery history snapshot to scratchpad",
    "진단 리포트를 메모장에 추가": "Add diagnostics report to scratchpad",
    "운영 메모 요약을 메모장에 추가": "Add operational memory summary to scratchpad",

    // ===== Wave 6 (W6-098..108) Upgrade Additions =====
    "고대비 모드": "High Contrast Mode",
    "경계선과 텍스트 대비를 높여 가독성을 강화합니다.":
      "Increase border and text contrast for improved legibility.",
    "고대비 모드 선택": "Select contrast mode",
    "표준": "Standard",
    "고대비": "High Contrast",
    "고대비 모드를 활성화했습니다.": "Enabled High Contrast mode.",
    "표준 대비 모드로 전환했습니다.": "Switched to Standard contrast mode.",
    "표시 시간대": "Display Timezone",
    "점검·배포·전송·감사 시각을 KST 또는 UTC 기준으로 즉시 전환합니다.":
      "Immediately switch probe, deployment, delivery, and audit timestamps between KST and UTC.",
    "표시 시간대 선택": "Select display timezone",

    // ===== Wave 7 (W7-098..108) Upgrade Additions =====
    "브라우저 스토리지 진단 · 임시 캐시 정리": "Browser Storage Diagnostics · Clear Temp Cache",
    "로컬 스토리지 사용량과 임시 캐시 상태를 점검합니다.":
      "Inspect local storage usage and clean temporary cache entries.",
    "스토리지 진단": "Run Storage Doctor",
    "브라우저 스토리지 진단 실행": "Run browser storage diagnostics",
    "임시 캐시 정리": "Clear Temp Cache",
    "브라우저 임시 캐시 정리": "Clear browser temporary cache",
    "복구 체크리스트 추가": "Add Recovery to Checklist",
    "미수집 수집기 복구 항목 체크리스트 추가": "Add unmeasured collector recovery to checklist",
    "미완료 체크리스트 일괄 전송": "Send Incomplete to Checklist",
    "미완료 초기 설정 항목을 운영 체크리스트로 일괄 전송": "Batch send incomplete onboarding items to runbook checklist",
    "지연 점검 체크리스트 추가": "Add Latency Check to Checklist",
    "지연 초과 모델 점검 항목 체크리스트 추가": "Add slow model inspection to checklist",
    "정책 검토 체크리스트 추가": "Add Policy Review to Checklist",
    "안전 정책 검토 항목 체크리스트 추가": "Add safety policy review to checklist",
    "누락 RBAC 체크리스트 추가": "Add Missing RBAC to Checklist",
    "누락 RBAC 권한 요청 항목 체크리스트 추가": "Add missing RBAC permission request to checklist",
    "DLQ 복구 체크리스트 추가": "Add DLQ Recovery to Checklist",
    "DLQ 실패 건 복구 항목 체크리스트 추가": "Add DLQ failed item recovery to checklist",
    "비정상 서비스 체크리스트 추가": "Add Unhealthy Service Check",
    "비정상 서비스 점검 항목 체크리스트 추가": "Add unhealthy service inspection to checklist",
    "응답 시간": "Latency",
    "가동 시간": "Uptime",
    "원본 서비스 식별자": "Raw Service ID",
    "대상 포트": "Target Port",
    "헬스체크 경로": "Healthcheck Path",
    "HTTP 상태 코드": "HTTP Status Code",
    "미도달": "Unreachable",
    "측정 상태 코드": "Probe Status Code",
    "실측 연결 확인됨": "Live connection verified",
    "미수집 상태이며 0으로 대체하지 않습니다.": "Uncollected and never substituted with 0.",
    "실측 확인됨": "Live verified",
    "미수집 (연결되지 않음)": "Uncollected (disconnected)",
    "인프라 컴포넌트 키": "Infrastructure Component Key",
    "시스템 상태 진단 · 핵심 인프라": "System Diagnostics · Core Infrastructure",
    "핵심 인프라 연결 및 기동 점검 상태를 표시합니다.":
      "Shows core infrastructure connectivity and startup probe status.",
    "연결 상태": "Connection Status",
    "진단 요약": "Diagnostic Summary",
    "최근 프로브 시각": "Last Probe Time",
    "구성요소": "Component",
    "구성요소 · 포트": "Component · Port",
    "연결 · 응답 상태": "Connectivity · Response",
    "세부 진단 · 지표": "Detailed Diagnostics · Metrics",
    "저장소 · 연결 풀": "Storage · Connection Pool",
    "조치 안내": "Recommended Action",
    "전송 채널": "Delivery Channel",
    "연계 항목": "Linked Item",
    "전송 상태 · 재시도": "Delivery Status · Retries",
    "응답 지연 · 시각": "Latency · Timestamp",
    "정상 연결됨": "Connected (Healthy)",
    "응답 주의 (저하)": "Attention (Degraded)",
    "기동 점검 대기 (미수집 · 0 대체 금지)": "Awaiting startup probe (uncollected · never 0)",
    "정상 응답 중 · 별도 복구 조치 불필요 (조회 전용 진단)": "Healthy response · no recovery action required (read-only)",
    "정상 동작 중 · 별도 복구 조치 불필요 (조회 전용 진단)": "Operating normally · no recovery action required (read-only)",
    "참조 전용 (실행·승인 권한 미부여)": "Reference only (grants no execution/approval authority)",
    "측정됨": "Measured",
    "진단 중...": "Probing...",
    "마스킹된 지원 진단 요약을 클립보드에 복사했습니다 (시크릿·DSN 제외).":
      "Copied redacted support diagnostic summary to clipboard (secrets & DSN excluded).",
    "검색어와 범위 필터를 초기화했습니다. 저장된 메모는 변경하지 않았습니다.":
      "Reset search and scope filters. Stored memories were not modified.",
    "운영 메모 식별자가 없습니다. 요청을 보내지 않았습니다.":
      "Missing operational memory ID. No request was sent.",
    "메모 연장 검증만 통과했습니다. 보존 기한은 변경하지 않았습니다.":
      "Memory extension validation passed only. Retention expiry was not modified.",
    "메모 연장 요청을 기록했습니다. 실제 기한은 다시 불러온 메모에서 확인하세요.":
      "Recorded memory extension request. Verify the updated expiry after reloading.",
    "식별자 없음": "No ID",
    "운영 메모 식별자가 없습니다. 삭제 요청을 보내지 않았습니다.":
      "Missing operational memory ID. No deletion request was sent.",
    "메모 삭제 검증만 통과했습니다. 저장된 메모는 삭제하지 않았습니다.":
      "Memory deletion validation passed only. Stored memory was not deleted.",
    "선택한 메모의 삭제 요청을 기록했습니다. 실제 삭제 여부는 다시 불러온 기록으로 확인하세요.":
      "Recorded deletion request for the selected memory. Verify deletion after reloading.",
    "운영 메모 보존·삭제 불변식(실행 권한 없음 · 2단계 확인 필수)을 확인했습니다.":
      "Confirmed operational memory retention & deletion invariants (no execution authority · 2-step confirmation required).",
    "데이터 소스 미연결": "Data source disconnected",
    "미측정 · 데이터 없음": "Not measured · No data",
    "수집기 · 준비 프로브 상태 (미측정)": "Collectors & Readiness Probes (Not measured)",
    "수집된 수집기 · 프로브 데이터 없음": "No collected collector or probe data",
    "모델 카탈로그 미연결": "Model catalog disconnected",
    "정책 저장소 미연결": "Policy store disconnected",
    "IAM 데이터 미연결": "IAM data disconnected",
    "로컬 세션 (미인증)": "Local session (unauthenticated)",
    "사용자 · 관측 주체 디렉터리 (미수집)": "Users & Observed Principals Directory (Uncollected)",
    "권한 요청 · 결정 이력 (미수집)": "Permission Requests & Decision History (Uncollected)",
    "수집된 권한 요청 없음": "No collected permission requests",
    "연동 상태 미연결": "Integrations disconnected",
    "최근 웹훅 테스트: 미측정 (실측 기록 없음)": "Last webhook test: Not measured (no live record)",
    "미측정 (문서 OCR 상태 미연결)": "Not measured (document OCR status disconnected)",
    "미측정 (Azure Document Intelligence 상태 미연결)": "Not measured (Azure Document Intelligence disconnected)",
    "메모 저장소 미연결": "Memory store disconnected",
    "PostgreSQL 활성 운영 메모 (미측정)": "PostgreSQL Active Operational Memories (Not measured)",
    "수집된 운영 메모 없음": "No collected operational memories",
    "압축 이력 · 미측정": "Compaction History · Not measured",
    "실시간 프로브 조회 중": "Querying live probes",
    "서버 미연결": "Server disconnected",
    "계정 선호 저장됨": "Account preferences saved",
    "저장 행 0건 · 기본값": "0 saved rows · Defaults",
    "수집된 프로브 없음": "No collected probes",
    "점검 결과": "Probe Result",
    "최근 관측 시각": "Last Observed",
    "차단 · 누락 사유": "Block / Missing Reason",
    "원본 프로브 키": "Raw Probe Key",
    "원본 상태 코드": "Raw Status Code",
    "원본 실패 분류": "Raw Failure Category",
    "원본 관측 ISO": "Raw Observed ISO",
    "수집된 기동 점검 기록 없음": "No startup probe records collected",
    "수집된 기동 점검 기록이 0건입니다.": "0 startup probe records collected.",
    "확인 필요": "Needs check",
    "정상 통과": "Passed",
    "점검 실패": "Check failed",
    "최근 기동 점검 기록 없음": "No recent startup probe records",
    "최근 카탈로그 로드 점검 기록 없음": "No recent catalog load check records",
    "최근 인증 토큰 점검 기록 없음": "No recent auth token check records",
    "수집된 내레이터 후보 없음": "No narrator candidates collected",
    "저장된 초안 · 독립 검증기 미할당": "Saved draft · Independent verifier unassigned",
    "미구성 (T2 주 추론 모델 후보 없음)": "Not configured (no T2 primary reasoning candidates)",
    "아직 기록된 호출 이력이 없습니다.": "No invocation history recorded yet.",
    "공급자 · 계층": "Provider · Tier",
    "실측 호출 · 비용": "Live Calls · Cost",
    "선택 방식": "Selection Mode",
    "고정 바인딩": "Pinned binding",
    "자동": "Auto",
    "최근 사용 시각": "Last Used",
    "원본 기능 키": "Raw Capability Key",
    "모델 패밀리": "Model Family",
    "모델 버전": "Model Version",
    "호출 정책": "Invocation Policy",
    "프롬프트/완료 토큰": "Prompt / Completion Tokens",
    "PostgreSQL에 수집된 모델 카탈로그 배포가 없습니다.": "No model catalog deployments collected in PostgreSQL.",
    "리비전 미측정": "Revision not measured",
    "로컬 관리자 (읽기 전용 보호)": "Local Admin (Read-Only Protected)",
    "로컬 관리자 (저장 가능)": "Local Admin (Writable)",
    "할당자 · 갱신": "Assigned By · Updated",
    "관리자": "Admin",
    "주체 식별자": "Principal ID",
    "저장 키": "Storage Key",
    "운영 이력 관측됨": "Observed in Audit Log",
    "권한 역할": "Permission Role",
    "관측 감사 이벤트": "Observed Audit Events",
    "최근 활동 시각": "Last Active",
    "권한 분리 불변식": "Separation-of-Duties Invariant",
    "승인자 ≠ 실행자 (강제)": "Approver ≠ Executor (Enforced)",
    "원본 주체 식별자": "Raw Principal ID",
    "원본 역할 코드": "Raw Role Code",
    "최근 관측 ISO": "Last Observed ISO",
    "등록된 사용자 또는 감사 관측 주체가 없습니다. 상단 폼에서 첫 사용자를 배정하세요.":
      "No registered users or audit-observed principals found. Assign the first user using the form above.",
    "✓ 충분": "✓ Covered",
    "! 단일 담당": "! Single steward",
    "- 미배정": "- Unassigned",
    "사용자 · 권한 (IAM) · 15-판테온 스튜어드십": "Users & Permissions (IAM) · 15-Pantheon Stewardship",
    "커버리지 상태": "Coverage Status",
    "에이전트 키": "Agent Key",
    "배정 API": "Assignment API",
    "수집된 대기 권한 요청 및 결정 이력 없음": "No pending permission requests or decision history collected",
    "PostgreSQL 실측 기준 대기 권한 요청 0건입니다. 상단 폼에서 새 권한 요청을 제출할 수 있으며, 자가 승인 차단·승인자 ≠ 실행자 규칙이 항상 적용됩니다.":
      "0 pending permission requests in live PostgreSQL. Submit a new request above; self-approval blocking and approver ≠ executor rules always apply.",
    "본인 요청은 자가 승인 금지 규칙에 따라 다른 소유자만 검토할 수 있습니다.":
      "Self-requests can only be reviewed by another Owner under the no-self-approval rule.",
    "사용자 · 권한 (IAM) · 대기 요청": "Users & Permissions (IAM) · Pending Request",
    "권한 부여 검토 요청입니다.": "Permission grant review request.",
    "요청자": "Requester",
    "요청 식별자": "Request ID",
    "원본 요청자 키": "Raw Requester Key",
    "권한 승인 제안 기록": "Approval Proposal Recorded",
    "권한 요청 반려 기록": "Permission Request Rejected",
    "승인 제안됨": "Approval Proposed",
    "사용자 · 권한 (IAM) · 실측 결정 이력": "Users & Permissions (IAM) · Live Decision History",
    "운영 이력에 기록된 권한 결정 이력입니다.": "Permission decision recorded in the audit log.",
    "검토자": "Reviewer",
    "결정 결과": "Decision",
    "원본 기록 ISO": "Raw Recorded ISO",
    "미연결 · 콜백 미측정": "Disconnected · Callback not measured",
    "외부 연동 · A2/A4 단방향 알림 웹훅": "External Integrations · A2/A4 One-Way Alert Webhook",
    "단방향 알림 경계": "One-Way Alert Boundary",
    "단방향 운영 경보 및 요약 알림만 발송하는 웹훅 채널입니다. A1 승인 권한을 부여하지 않으며 비밀 URL은 항상 마스킹됩니다.":
      "One-way webhook channel for operational alerts and summaries only. Grants no A1 approval authority and secret URLs are always masked.",
    "신뢰 경계": "Trust Boundary",
    "A2/A4 단방향 알림 전용": "A2/A4 one-way alerts only",
    "시크릿 보호": "Secret Protection",
    "URL 마스킹 · 콘솔 미노출": "URL masked · Hidden from console",
    "웹훅 식별자": "Webhook ID",
    "경계 코드": "Boundary Code",
    "마스킹 URL": "Masked URL",
    "수집된 온톨로지 리소스가 없어 알림 미리보기를 생성하지 않았습니다 (미측정).":
      "No ontology resources collected; notification preview was not generated (not measured).",
    "수집된 관측 리소스 없음 (미측정 · 예제 미리보기를 표시하지 않습니다)":
      "No observed resources collected (not measured · sample preview hidden)",
    "미설치": "Not installed",
    "한국어+영어 지원": "Korean + English supported",
    "한국어 비활성": "Korean inactive",
    "언어 상태 미측정": "Language status not measured",
    "미측정 (Rust OCR 상태 미수집)": "Not measured (Rust OCR status uncollected)",
    "미생성": "Not provisioned",
    "예": "Yes",
    "아니오": "No",
    "미측정 (Azure Document Intelligence 상태 미수집)":
      "Not measured (Azure Document Intelligence status uncollected)",
    "등록된 보존 정책이 없습니다.": "No retention policies registered.",
    "보존 목적": "Retention Purpose",
    "원본 정책 식별자": "Raw Policy ID",
    "원본 패밀리 키": "Raw Family Key",
    "원본 아카이브 코드": "Raw Archive Code",
    "원본 삭제 코드": "Raw Deletion Code",
    "핫/웜 보존(초)": "Hot / Warm Retention (sec)",
    "활성 운영 메모 (실측 0건)": "Active Operational Memories (0 live)",
    "운영 메모": "Operational Memory",
    "만료 기한": "Expiration",
    "생성 시각": "Created At",
    "없음 (참조 전용)": "None (Reference Only)",
    "메모 식별자": "Memory ID",
    "원본 범위 키": "Raw Scope Key",
    "출처 테이블": "Source Table",
    "저장된 운영 메모 · 운영 보존 정책": "Stored Operational Memories · Retention Policy",
    "저장된 운영 메모 · 온톨로지 참조 범위": "Stored Operational Memories · Ontology Reference Scope",
    "저장된 메모": "Stored Memories",
    "최근 갱신 시각": "Last Updated",
    "온톨로지 리소스 ID": "Ontology Resource ID",
    "객체 유형": "Object Type",
    "리비전": "Revision",
    "기록됨": "Recorded",
    "설정 API 또는 PostgreSQL 연결이 일시 중단되어 안전한 읽기 전용 모드로 동작 중입니다.":
      "Settings API or PostgreSQL connection is temporarily unavailable; operating in safe read-only mode.",
    "상위 서비스 및 PostgreSQL 미연결 상태입니다. 측정되지 않은 값을 0으로 대체하지 않습니다.":
      "Upstream service and PostgreSQL are disconnected. Unmeasured values are never substituted with 0.",
    "PIM 필요": "PIM required",
    "PIM 미필수": "No PIM required",
    "관리 그룹": "Management Group",
    "구독 기본": "Subscription default",
    "사용자 이메일 또는 Entra 그룹 ID를 입력하세요.": "Enter a user email or Entra group ID.",
    "할당 사유는 최소 10자 이상 입력해야 합니다.": "Assignment rationale must be at least 10 characters.",
    "안전 규칙 검증 통과 (읽기 전용 보호 모드: DB 저장을 원하면 FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1로 기동하세요).":
      "Safety rules passed (read-only protection mode: restart with FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1 to enable DB saves).",
    "담당자 이메일 또는 계정 ID를 입력하세요.": "Enter a steward email or account ID.",
    "배정 사유는 최소 10자 이상 입력해야 합니다.": "Assignment rationale must be at least 10 characters.",
    "안전 규칙 검증 통과 (읽기 전용 보호 모드: DB 영속 저장 비활성).":
      "Safety rules passed (read-only protection mode: DB persistence disabled).",
    "요청자 이메일 또는 계정 ID를 입력하세요.": "Enter a requester email or account ID.",
    "요청 사유는 최소 20자 이상 입력해야 합니다.": "Request rationale must be at least 20 characters.",
    "제출 중...": "Submitting...",
    "권한 요청 안전 규칙 검증 통과 (읽기 전용 보호 모드)":
      "Permission request safety rules passed (read-only protection mode)",
    "검사·저장 중...": "Validating & saving...",
    "검증 · 초안 저장됨": "Validated · Draft saved",
    "검증 통과 · 초안 전용": "Validated · Draft only",
    "권한 그룹 초안이 감사 이력과 함께 저장되었습니다 (Azure 직접 변경 없음).":
      "Permission group draft saved with an audit record (no direct Azure mutation).",
    "안전 규칙 검증 통과 (읽기 전용 모드: Azure 직접 변경 없음).":
      "Safety rules passed (read-only mode: no direct Azure mutation).",
    "Azure 권한 그룹 초안을 저장했습니다.": "Saved Azure permission group draft.",
    "안전 규칙 검사를 통과했습니다 (읽기 전용 초안).": "Passed safety rule validation (read-only draft).",
    "규칙 위반 차단": "Blocked by policy",
    "검토 사유는 최소 20자 이상 입력해야 합니다.": "Review rationale must be at least 20 characters.",
    "Sample · 초안 검증됨": "Sample · Draft validated",
    "Sample 모드: 안전 규칙 검사를 통과했습니다 (화면 표시 전용 · 서버 미저장).":
      "Sample Mode: Passed safety rule validation (display only · not saved to server).",
    "Sample 모드: Azure 권한 그룹 초안 검증을 통과했습니다.":
      "Sample Mode: Azure permission group draft passed validation.",
    "Sample 모드: T2 교차 검증 차단 (동일 공급자 금지)":
      "Sample Mode: T2 cross-verification blocked (same provider prohibited)",
    "Sample 모드: Teams A1 승인 콜백 경계 점검 완료 (실제 전송 없음)":
      "Sample Mode: Teams A1 approval callback boundary check completed (no live send)",
    "Sample 모드: 웹훅 주소 안전성 사전 점검을 통과했습니다.":
      "Sample Mode: Webhook URL passed safety preflight.",
    "선택한 권한 그룹 조합이 안전 규칙에 위배됩니다.":
      "The selected permission group combination violates safety rules.",

    // ===== Rust API Validation Errors (src/domains/settings.rs & src/repos/settings.rs) =====
    "사용자 또는 그룹 식별자(이메일·오브젝트 ID)를 올바르게 입력하세요.":
      "Enter a valid user or group identifier (email or object ID).",
    "비상 계정(Break-Glass) 역할은 콘솔에서 할당할 수 없습니다.":
      "Break-Glass roles cannot be assigned from the console.",
    "역할은 Reader, Contributor, Approver, Owner 중 하나여야 합니다.":
      "Role must be one of Reader, Contributor, Approver, or Owner.",
    "주체 유형은 'user' 또는 'group'이어야 합니다.":
      "Principal type must be 'user' or 'group'.",
    "표시 이름에 제어 문자가 포함되거나 길이를 초과했습니다.":
      "Display name contains control characters or exceeds the length limit.",
    "대상 범위 값이 올바르지 않습니다.": "Target scope value is invalid.",
    "역할 할당 사유는 최소 10자 이상 입력해야 합니다.":
      "Role assignment rationale must be at least 10 characters.",
    "역할 할당 사유는 500자를 초과할 수 없습니다.":
      "Role assignment rationale cannot exceed 500 characters.",
    "본인 계정에 소유자(Owner) 역할을 직접 부여할 수 없습니다. 권한 요청을 제출해 다른 소유자의 승인을 받으세요.":
      "You cannot grant the Owner role to your own account directly. Submit a permission request for another Owner to approve.",
    "요청자 식별자(이메일 또는 계정 ID)를 입력하세요.":
      "Enter a requester identifier (email or account ID).",
    "대상 주체 식별자가 올바르지 않습니다.": "Target principal identifier is invalid.",
    "비상 계정(Break-Glass) 역할은 콘솔 권한 요청 대상이 아닙니다.":
      "Break-Glass roles are not eligible for console permission requests.",
    "요청 역할은 Reader, Contributor, Approver, Owner 중 하나여야 합니다.":
      "Requested role must be one of Reader, Contributor, Approver, or Owner.",
    "권한 요청 사유는 최소 20자 이상 구체적으로 작성해야 합니다.":
      "Permission request rationale must be at least 20 characters and specific.",
    "권한 요청 사유는 500자를 초과할 수 없습니다.":
      "Permission request rationale cannot exceed 500 characters.",
    "15개 공식 판테온 에이전트 중 하나를 선택해야 합니다.":
      "Select one of the 15 official pantheon agents.",
    "담당 직무는 primary(주 담당), backup(예비), escalation(에스컬레이션) 중 하나여야 합니다.":
      "Stewardship duty must be one of primary, backup, or escalation.",
    "담당자 식별자(이메일 또는 계정 ID)를 입력하세요.":
      "Enter a steward identifier (email or account ID).",
    "담당자 표시 이름이 올바르지 않습니다.": "Steward display name is invalid.",
    "담당자 배정 사유는 최소 10자 이상 입력해야 합니다.":
      "Steward assignment rationale must be at least 10 characters.",
    "외부 연동 · 협업 채널 및 알림 설정": "Integrations · Collaboration Channels & Notifications",
    "기본 협업 채널 · Teams / Slack": "Primary Collaboration Channel · Teams / Slack",
    "기본 협업 채널 · Slack / Teams": "Primary Collaboration Channel · Teams / Slack",
    "Teams 설정 진행 중": "Teams Setup in Progress",
    "Teams 채널 연결됨": "Teams Channel Connected",
    "Teams 양방향 연결됨": "Teams Bidirectional Connected",
    "Teams 미구성": "Teams Not Configured",
    "실시간 게이트웨이": "Live Gateway",
    "대상 Slack 채널": "Target Slack Channel",
    "✓ 실시간 연결됨 (Socket Mode)": "✓ Connected Live (Socket Mode)",
    "미기동 (operator-service 오프라인)": "Offline (operator-service stopped)",
    "연결 대기 (Socket Mode 미연결)": "Waiting (Socket Mode disconnected)",
    "설정 완료 (핸드오프·HTTP)": "Configured (Handoff · HTTP)",
    "미측정 (게이트웨이 미확인)": "Not Measured (Gateway unchecked)",
    "Slack 실시간 연결됨": "Slack Connected Live",
    "설정 완료 · operator-service 미기동": "Configured · operator-service Offline",
    "Socket Mode 연결 대기": "Waiting for Socket Mode",
    "operator-service 미기동": "operator-service Offline",
    "Socket Mode 대기": "Socket Mode Waiting",
    "실시간 연결됨": "Connected Live",
    "추가 알림 전용 채널 · 외부 웹훅 (선택)": "Additional Notification-Only Channels · External Webhooks (Optional)",
    "알림 전용 · 승인 권한 없음": "Notification Only · No Approval Authority",
    "추가 알림 전용 웹훅 없음": "No Additional Notification Webhooks",
    "연결 상태 점검": "Check Connection",
    "Slack 채널 열기": "Open Slack Channel",
    "알림 전송 이력 보기": "View Delivery History",
    "Slack (기본 협업 · A1/A3/A2)": "Slack (Primary · A1/A3/A2)",
    "추가 알림 웹훅 (선택)": "Additional Webhooks (Optional)",
    "기본 봇 통합": "Merged in Primary Bot",
    "미기동": "Offline",
    "연결 대기": "Waiting",
    "설정 진행 중": "Setup in Progress",
    "권한·앱 점검 필요": "Check App & Scopes",
    "권한·앱 점검": "Check Scopes",
    "채널 연결 · 봇 자동 초대": "Connect Channel & Auto-Join Bot",
    "목록 새로고침": "Refresh List",
    "내 계정 자동 매핑": "Auto-Map My Account",
    "테스트 메시지 보내기": "Send Test Message",
    "Slack 앱 만들기 열기": "Open Slack App Creator",
    "토큰 저장 · 자동 연결": "Save Tokens & Auto-Connect",
    "승인 · 본인 확인 필수": "Approval · Identity Verified",
    "채팅 · @봇·스레드·DM": "Chat · @bot · Threads · DM",
    "운영 경보 · 요약 알림 포함": "Operational Alerts & Digests Included",
    "채널 변경": "Change Channel",
    "연결 설정 · 토큰 교체": "Manage Setup & Tokens",
    "요약 보기로 돌아가기": "Back to Summary",
    "앱 만들기 · 설치": "Create & Install App",
    "토큰 2개 입력": "Paste 2 Tokens",
    "채널 선택 · 확인": "Pick Channel & Test",
    "연결 채널": "Connected Channel",
    "Slack 점검 필요": "Slack Needs Attention",
  };

  const RULES = [
    // Relative time & dates
    [/^(\d+)초 전$/, (_m, n) => `${n}s ago`],
    [/^(\d+)분 전$/, (_m, n) => `${n}m ago`],
    [/^(\d+)시간 전$/, (_m, n) => `${n}h ago`],
    [/^(\d+)월 (\d+)일 (\d{2}:\d{2}:\d{2})$/, (_m, mo, d, t) => `${String(mo).padStart(2, "0")}-${String(d).padStart(2, "0")} ${t}`],
    [/^(.+?) KST · 방금 확인$/, (_m, ts) => `${ts} KST · Verified just now`],
    [/^(\d+)개$/, (_m, n) => `${n}`],
    [/^(\d+)명$/, (_m, n) => `${n}`],
    [/^(\d+)건$/, (_m, n) => `${n}`],
    [/^(\d+)건 변경$/, (_m, n) => `${n} unsaved`],
    [/^(\d+)건 활성$/, (_m, n) => `${n} active`],
    [/^(\d+) \/ 10자$/, (_m, n) => `${n} / 10 chars`],
    [/^리소스 그룹 · (.+)$/, (_m, rg) => `Resource Group · ${rg}`],
    [/^(.+?) \(등록됨\)$/, (_m, name) => `${name} (Registered)`],
    [/^(.+?) \(승인 카탈로그\)$/, (_m, name) => `${name} (Approved Catalog)`],
    [/^T1 대화 내레이터 모델에 '(.+?)'을\(를\) 선택했습니다\.$/, (_m, d) => `Selected '${d}' as T1 conversation narrator model.`],
    [/^T2 주 추론 모델에 '(.+?)'을\(를\) 선택했습니다\.$/, (_m, s) => `Selected '${s}' as T2 primary reasoning model.`],
    [/^T2 독립 교차 검증 모델에 '(.+?)'을\(를\) 선택했습니다\.$/, (_m, s) => `Selected '${s}' as T2 independent cross-verifier model.`],
    [/^Sample 모드:\s*(.+?) · (.+?) \((.+?)\) 배포를 화면 목록에 추가했습니다\.$/, (_m, p, f, d) => `Sample Mode: Added ${p} · ${f} (${d}) deployment to view.`],
    [/^Sample 모드:\s*(.+?) · (.+?) 모델 배포를 등록했습니다\.$/, (_m, p, f) => `Sample Mode: Registered ${p} · ${f} model deployment.`],
    [/^Sample 모드:\s*(.+?) 모델 배포를 화면에서 제거했습니다\.$/, (_m, id) => `Sample Mode: Removed model deployment ${id} from view.`],
    [/^(.+?) · (.+?) \((.+?)\) 배포가 감사 기록과 함께 등록되었습니다\.$/, (_m, p, f, d) => `Registered ${p} · ${f} (${d}) deployment with an audit record.`],
    [/^(.+?) · (.+?) 모델 배포를 등록했습니다\.$/, (_m, p, f) => `Registered ${p} · ${f} model deployment.`],
    [/^모델 배포 등록이 거부되었습니다 \((.+)\)\.$/, (_m, st) => `Model deployment registration denied (${st}).`],
    [/^모델 배포 삭제 실패 \((.+)\)$/, (_m, st) => `Model deployment deletion failed (${st})`],
    [/^운영 메모 등록이 거부되었습니다 \((.+)\)\.$/, (_m, st) => `Operational memory registration denied (${st}).`],
    [/^(\d+) \/ 20자 이상$/, (_m, n) => `${n} / 20+ chars`],
    [/^리비전 (\S+)$/, (_m, rev) => `Revision ${rev}`],
    [/^리소스 그룹 (.+)$/, (_m, rg) => `Resource Group ${rg}`],
    [/^구독 · (.+)$/, (_m, id) => `Subscription · ${id}`],
    [/^(.+?) 정책$/, (_m, fam) => `${tr(fam)} Policy`],

    // Inline confirmation & scope banners
    [/^영향 범위:\s*(.+?)\s*·\s*(.+)$/, (_m, scope, body) => `Impact scope: ${tr(scope)} · ${tr(body)}`],
    [/^영향 범위:\s*운영 메모 (.+?)만 삭제 요청합니다\. 원본 운영 근거는 보존합니다\.$/, (_m, id) => `Impact scope: Request deletion of operational memory ${tr(id)} only. Source evidence is preserved.`],
    [/^(.+?)\s*\(입력한 값은 그대로 유지됩니다\.\)$/, (_m, msg) => `${tr(msg)} (Your inputs are preserved.)`],

    // Panel chrome & chat context
    [/^설정 \/ (.+?) · (.+)$/, (_m, p, sel) => `Settings / ${tr(p)} · ${tr(sel)}`],
    [/^설정 \/ (.+)$/, (_m, p) => `Settings / ${tr(p)}`],
    [/^(.+?) 컨텍스트 요약:\s*(.+)\s+\(([^()]+)\)$/, (_m, title, sum, meta) => `${tr(title)} context summary: ${tr(sum)} (${tr(meta)})`],
    [/^선택 항목:\s*(.+?)\s*\((.+)\)$/, (_m, sel, meta) => `Selected: ${tr(sel)} (${tr(meta)})`],
    [/^활성 설정:\s*(.+?)\s*·\s*최근 갱신 (.+)$/, (_m, title, ts) => `Active settings: ${tr(title)} · Last updated ${ts}`],
    [/^(.+?) 탭 활성 · 실측 데이터 최신화 \((.+)\)$/, (_m, title, ts) => `${tr(title)} tab active · Live data refreshed (${ts})`],
    [/^현재 설정 화면\((.+?)\)의 '(.+?)'\((.+?)\)가 운영에 미치는 영향과 권장 설정 값을 알려 줘\.$/,
      (_m, panel, item, badge) => `Explain the operational impact and recommended values for '${tr(item)}' (${tr(badge)}) in the ${tr(panel)} settings view.`],

    // Drawer descriptions & titles
    [/^일반 설정 · (.+?) · (.+)$/, (_m, scope, mode) => `General Settings · ${tr(scope)} · ${tr(mode)}`],
    [/^사용자 · 권한 \(IAM\) · (.+)$/, (_m, sub) => `Users & Permissions (IAM) · ${tr(sub)}`],
    [/^운영 정책 · (.+)$/, (_m, mode) => `Runtime Policy · ${tr(mode)}`],
    [/^외부 연동 · (.+)$/, (_m, mode) => `External Integrations · ${tr(mode)}`],
    [/^설정 상세 · (.+)$/, (_m, mode) => `Settings Details · ${tr(mode)}`],
    [/^(.+?)은\(는\) '(.+?)' 범위만 허용하며 IAM 변경·리소스 그룹 삭제·시크릿 유출을 차단합니다\.$/,
      (_m, grp, ops) => `${tr(grp)} permits only '${tr(ops)}' and blocks IAM mutations, resource group deletion, and secret exfiltration.`],
    [/^(.+?)은\(는\) Entra 그룹 '(.+?)'에 매핑되며 권장 Azure 권한은 '(.+?)'입니다\.$/,
      (_m, role, grp, iam) => `${tr(role)} maps to Entra group '${grp}' with recommended Azure IAM '${tr(iam)}'.`],

    // General / Preferences / Theme / Motion
    [/^유효한 표준 시간대입니다 \((.+)\)\.$/, (_m, tz) => `Valid IANA timezone (${tz}).`],
    [/^예상 실행:\s*매일 (\d{2}):00 \((.+)\)$/, (_m, hh, tz) => `Next run: Daily at ${hh}:00 (${tr(tz)})`],
    [/^모션 축소가 (활성화|해제)되어 이 브라우저에 즉시 적용되었습니다\.$/, (_m, st) => `Reduced motion ${st === "활성화" ? "enabled" : "disabled"} and applied to this browser immediately.`],
    [/^테마가 (다크|라이트) 모드로 전환되었습니다\.$/, (_m, mode) => `Theme switched to ${mode === "다크" ? "Dark" : "Light"} mode.`],
    [/^저장되지 않은 변경 (\d+)건이 있습니다\.$/, (_m, n) => `${n} unsaved change${Number(n) === 1 ? "" : "s"}.`],
    [/^✓ 저장됨 · (.+?) \((.+)\)$/, (_m, ts, v) => `✓ Saved · ${ts} (${v})`],
    [/^✓ 저장됨 · (.+)$/, (_m, ts) => `✓ Saved · ${ts}`],
    [/^(.+?) 변경 사항을 원래 값으로 되돌렸습니다\.$/, (_m, lbl) => `Reverted ${tr(lbl)} changes to original values.`],
    [/^(.+?) 저장 경로가 등록되어 있지 않습니다\. 요청을 보내지 않았습니다\.$/, (_m, lbl) => `No save endpoint registered for ${tr(lbl)}. No request was sent.`],

    // Save failure / success toasts
    [/^일반 설정 저장 실패 \((.+?)\):\s*(.+)$/, (_m, st, msg) => `General settings save failed (${tr(st)}): ${tr(msg)}`],
    [/^AI 모델 설정 저장 차단 \((.+?)\):\s*(.+)$/, (_m, st, msg) => `AI model settings save blocked (${tr(st)}): ${tr(msg)}`],
    [/^운영 정책 저장 거부 \((.+?)\):\s*(.+)$/, (_m, st, msg) => `Runtime policy save denied (${tr(st)}): ${tr(msg)}`],
    [/^외부 연동 설정 저장 실패 \((.+?)\):\s*(.+)$/, (_m, st, msg) => `External integrations save failed (${tr(st)}): ${tr(msg)}`],
    [/^저장 차단:\s*(.+)$/, (_m, msg) => `Save blocked: ${tr(msg)}`],

    // Models
    [/^공급자 분리 충족:\s*(.+?) != (.+?) · 콘솔에서 직접 활성화되지 않으며 PR 초안으로 반영됩니다\.$/,
      (_m, p, s) => `Provider separation satisfied: ${p} != ${s} · Not activated directly in console; applied as a PR draft.`],
    [/^검증 차단 \((.+?)\):\s*(.+)$/, (_m, st, msg) => `Validation blocked (${st}): ${tr(msg)}`],
    [/^T2 교차 검증 차단 \((.+?)\):\s*동일 공급자 금지$/, (_m, st) => `T2 cross-verification blocked (${st}): same provider prohibited`],
    [/^서버 검증 통과:\s*(.+?) \/ (.+?) · PR 초안 전용 \(실행 권한 없음\)$/,
      (_m, p, s) => `Server validation passed: ${p} / ${s} · PR draft only (no execution authority)`],
    [/^T2 공급자 분리 검증 통과 \((.+?) ≠ (.+?)\) · (.+)$/, (_m, p, s, ts) => `T2 provider separation passed (${p} ≠ ${s}) · ${ts}`],
    [/^PostgreSQL 실측 · 리전 (.+?) · LLM 호출 (\d+)건$/, (_m, reg, cnt) => `Live PostgreSQL · Region ${reg} · ${cnt} LLM calls`],
    [/^(.+?) \(저장된 초안 · 배포 상태 미확인\)$/, (_m, name) => `${name} (Saved draft · Deployment unverified)`],
    [/^(.+?) \(저장된 초안 · 활성화 아님\)$/, (_m, name) => `${name} (Saved draft · Not active)`],
    [/^승인된 모델 카탈로그 \((\d+)종\) · 실 LLM 호출 (\d+)건 \(\$(.+)\)$/,
      (_m, caps, calls, cost) => `Approved Model Catalog (${caps}) · ${calls} live LLM calls ($${cost})`],
    [/^승인된 모델 카탈로그 \(수집된 배포 0종 · 실 LLM 호출 (\d+)건\)$/,
      (_m, calls) => `Approved Model Catalog (0 collected deployments · ${calls} live LLM calls)`],
    [/^(\d+)회 · \$(.+)$/, (_m, calls, cost) => `${calls} calls · $${cost}`],
    [/^AI 모델 카탈로그 · (.+?) · (.+)$/, (_m, pub, tier) => `AI Model Catalog · ${tr(pub)} · ${tr(tier)}`],
    [/^(.+?) 최근 누적 (\d+)회 호출되었으며 총 비용은 \$(.+?)입니다\.$/,
      (_m, head, calls, cost) => `${tr(head)} ${calls} cumulative calls recorded with total cost $${cost}.`],
    [/^최근 누적 (\d+)회 호출되었으며 총 비용은 \$(.+?)입니다\.$/,
      (_m, calls, cost) => `${calls} cumulative calls recorded with total cost $${cost}.`],

    // Runtime
    [/^자율성 프로필:\s*(.+?) → (.+)$/, (_m, a, b) => `Autonomy profile: ${tr(a)} → ${tr(b)}`],
    [/^승인 만료 시간:\s*(\d+)분 → (\d+)분$/, (_m, a, b) => `Approval expiry: ${a}m → ${b}m`],
    [/^변경 요약:\s*(.+)$/, (_m, body) => `Change summary: ${tr(body)}`],
    [/^실측 연결됨 · (.+?) · 정책 항목 (\d+)건 · 보존 (\d+)건$/,
      (_m, rev, entries, ret) => `Live connected · ${tr(rev)} · ${entries} policy entries · ${ret} retention policies`],

    // Integrations & Email & Webhooks & OCR
    [/^(.+?) \(직접 지정\)$/, (_m, v) => `${v} (Custom)`],
    [/^(.+?) \(로그인 계정\)$/, (_m, v) => `${v} (Signed-in account)`],
    [/^수신 대상:\s*(.+)$/, (_m, r) => `Recipient: ${tr(r)}`],
    [/^최근 웹훅 테스트 차단 \((.+?)\):\s*(.+?) · (.+?) · (.+)$/, (_m, st, ch, err, ts) => `Last webhook test blocked (${st}): ${ch} · ${tr(err)} · ${ts}`],
    [/^(.+?) 차단됨 \((.+?)\):\s*(.+)$/, (_m, ch, st, err) => `${ch} blocked (${st}): ${tr(err)}`],
    [/^최근 웹훅 테스트:\s*(.+?) → (.+?) · (.+?) \(단방향 알림 경계\)$/, (_m, ch, st, ts) => `Last webhook test: ${ch} → ${tr(st)} · ${ts} (one-way alert boundary)`],
    [/^Sample 모드:\s*(.+?) 경계 점검 완료 \(실제 전송 없음\)$/,
      (_m, ch) => `Sample Mode: ${ch} boundary check completed (no live send)`],
    [/^(.+?) 점검 완료 \((.+)\)$/, (_m, ch, st) => `${ch} check completed (${tr(st)})`],
    [/^Teams A1 승인 경계 점검 실패 \((.+)\)$/, (_m, st) => `Teams A1 approval boundary check failed (${tr(st)})`],
    [/^Teams A1 승인 콜백 경계 점검 완료 \((.+)\)$/, (_m, d) => `Teams A1 approval callback boundary check completed (${tr(d)})`],
    [/^웹훅 사전 점검 차단 \((.+?)\):\s*(.+?) · (.+)$/, (_m, st, err, ts) => `Webhook preflight blocked (${st}): ${tr(err)} · ${ts}`],
    [/^웹훅 사전 점검 차단 \((.+?)\):\s*(.+)$/, (_m, st, err) => `Webhook preflight blocked (${st}): ${tr(err)}`],
    [/^웹훅 사전 점검 통과(.*?) · (.+?) \(SSRF·마스킹 경계 통과 · 실제 전송 없음\)$/,
      (_m, mask, ts) => `Webhook preflight passed${mask} · ${ts} (SSRF & masking boundary passed · No live send)`],
    [/^실측 연결됨 · MCP 카탈로그 (.+?) · 시크릿 미노출$/, (_m, rev) => `Live connected · MCP Catalog ${tr(rev)} · No secrets exposed`],
    [/^(.+?) \(서버 (\d+)개\)$/, (_m, rev, cnt) => `${tr(rev)} (${cnt} servers)`],
    [/^연결 (\d+)건 · 대기 (\d+)건$/, (_m, linked, pend) => `${linked} linked · ${pend} pending`],
    [/^최근 웹훅 점검 기록:\s*(.+?) · (.+?) \(SSRF·마스킹 검증\)$/, (_m, head, ts) => `Last webhook check: ${head} · ${tr(ts)} (SSRF & masking verified)`],
    [/^\[FDAI\] (.+?) 관측 알림 미리보기 \((.+)\)$/, (_m, name, env) => `[FDAI] ${name} Observation Alert Preview (${tr(env)})`],
    [/^관측 리소스 (\d+)건 · 감사 기록 (\d+)건 · MCP 카탈로그 리비전 (.+)$/,
      (_m, onto, audit, rev) => `${onto} observed resources · ${audit} audit records · MCP catalog revision ${rev}`],
    [/^근거:\s*(.+)$/, (_m, ev) => `Evidence: ${tr(ev)}`],
    [/^관측 범위:\s*(.+)$/, (_m, sc) => `Observed scope: ${tr(sc)}`],
    [/^Rust OCR 실측:\s*(.+?) · (.+?) · 외부 전송 없음$/, (_m, ready, rest) => `Live Rust OCR: ${tr(ready)} · ${tr(rest)} · No external transfer`],
    [/^PostgreSQL 실측 리소스 상태:\s*(.+?) · 사용 가능 여부:\s*(예|아니오)$/,
      (_m, st, avail) => `Live PostgreSQL resource state: ${tr(st)} · Available: ${avail === "예" ? "Yes" : "No"}`],

    // Environment & Collectors & Probes
    [/^정상 수집기 접기 \((\d+)건만 표시\)$/, (_m, n) => `Collapse healthy collectors (show ${n} only)`],
    [/^나머지 정상 수집기 (\d+)건 더 보기$/, (_m, n) => `Show ${n} more healthy collectors`],
    [/^Sample 모드 수집기 점검 시각 갱신 · (.+)$/, (_m, ts) => `Sample mode collector check timestamp refreshed · ${ts}`],
    [/^수집기 상태 재확인 완료 · (.+?) \((.+)\)$/, (_m, ts, st) => `Collector status re-checked · ${ts} (${tr(st)})`],
    [/^실측 연결됨 · (.+?) · (.+?) · 브리핑 (\d+)건$/, (_m, env, stored, cnt) => `Live connected · ${tr(env)} · ${tr(stored)} · ${cnt} briefings`],
    [/^미수집 (\d+)건$/, (_m, n) => `${n} uncollected`],
    [/^수집기 · 준비 점검 상태 \((\d+)건 · 실측\)$/, (_m, n) => `Collectors & Readiness Probes (${n} · Live)`],
    [/^상태:\s*전체 \((\d+)건\)$/, (_m, n) => `Status: All (${n})`],
    [/^정상 \((\d+)건\)$/, (_m, n) => `Healthy (${n})`],
    [/^미수집 \((\d+)건\)$/, (_m, n) => `Uncollected (${n})`],
    [/^(.+?) 최근 응답 (.+)\.$/, (_m, desc, lat) => `${tr(desc)} Last latency ${lat}.`],
    [/^(.+?) 누락 사유:\s*(.+)$/, (_m, desc, reason) => `${tr(desc)} Missing reason: ${tr(reason)}`],
    [/^(.+?) · 응답 (.+?) · 관측 (.+)$/, (_m, st, lat, obs) => `${tr(st)} · Latency ${lat} · Observed ${tr(obs)}`],
    [/^수집되지 않음 · 0으로 대체하지 않음 · 사유:\s*(.+)$/, (_m, r) => `Uncollected · Never substituted with 0 · Reason: ${tr(r)}`],
    [/^누락 사유:\s*(.+?) · 클릭하여 원인 · 조치 확인$/, (_m, r) => `Missing reason: ${tr(r)} · Click for cause & action`],
    [/^실행 환경 · 수집기 점검 \((.+)\)$/, (_m, env) => `Runtime Environment · Collector Probe (${tr(env)})`],
    [/^(.+?) 최근 점검에서 (.+?) 응답으로 정상 통과했습니다\.$/, (_m, desc, lat) => `${tr(desc)} Passed the latest check with ${lat} latency.`],
    [/^최근 점검에서 (.+?) 응답으로 정상 통과했습니다\.$/, (_m, lat) => `Passed the latest check with ${lat} latency.`],
    [/^(.+?) 현재 미수집 상태이며 사유는 '(.+?)'입니다\. 수집되지 않은 값을 0으로 대체하지 않습니다\.$/,
      (_m, desc, r) => `${tr(desc)} Currently uncollected (reason: '${tr(r)}'). Uncollected values are never substituted with 0.`],
    [/^현재 미수집 상태이며 사유는 '(.+?)'입니다\. 수집되지 않은 값을 0으로 대체하지 않습니다\.$/,
      (_m, r) => `Currently uncollected (reason: '${tr(r)}'). Uncollected values are never substituted with 0.`],
    [/^(.+?) · (\d+|-)개$/, (_m, sz, cnt) => `${sz} · ${cnt} active`],

    // Diagnostics & Live Pulse / Boundary
    [/^Sample 모드 진단 타임스탬프 갱신 · (.+)$/, (_m, ts) => `Sample mode diagnostic timestamp refreshed · ${ts}`],
    [/^실시간 진단 API에 연결할 수 없습니다 \((.+?)\)\. 기존 화면은 안전한 읽기 전용 상태로 유지됩니다\.$/,
      (_m, st) => `Cannot connect to live diagnostics API (${tr(st)}). The current view remains in safe read-only state.`],
    [/^진단 프로브 미연결 · (.+)$/, (_m, ts) => `Diagnostic probe disconnected · ${ts}`],
    [/^(\d+) \/ (\d+) 정상 \(실측 (\d+)개\)$/, (_m, h, t, m) => `${h} / ${t} Healthy (${m} measured)`],
    [/^미측정 \((\d+)개 서비스 미연결\)$/, (_m, t) => `Not measured (${t} services disconnected)`],
    [/^시스템 상태 진단 · 포트 :(.+)$/, (_m, port) => `System Diagnostics · Port :${port}`],
    [/^(.+?) 최근 헬스체크에서 (.+?) ms로 응답했습니다\.$/, (_m, desc, ms) => `${tr(desc)} Responded in ${ms} ms on the latest healthcheck.`],
    [/^최근 헬스체크에서 (.+?) ms로 응답했습니다\.$/, (_m, ms) => `Responded in ${ms} ms on the latest healthcheck.`],
    [/^실시간 연결됨 · DB 응답 (.+?) · (.+?) · 연결 (\d+\/\d+)$/,
      (_m, lat, sz, conn) => `Live connected · DB latency ${lat} · ${sz} · Connections ${conn}`],
    [/^실시간 연결됨 · DB 응답 (.+?) · 감사 기록 (.+?)건$/,
      (_m, head, cnt) => `Live connected · DB latency ${tr(head)} · ${cnt} audit records`],
    [/^실시간 연결됨 · DB 응답 (.+?) · (.+)$/, (_m, lat, rest) => `Live connected · DB latency ${lat} · ${tr(rest)}`],
    [/^실시간 연결됨 · DB 응답 (.+)$/, (_m, lat) => `Live connected · DB latency ${lat}`],
    [/^부분 실측:\s*핵심 인프라 (\d+)\/(\d+) 연결 · 로컬 서비스 0\/6 미기동 \(인프라 우선 표시\)$/,
      (_m, m, t) => `Partially measured: ${m}/${t} core infrastructure connected · 0/6 local services running (showing infrastructure first)`],
    [/^핵심 6개 서비스 및 주요 인프라 4종 실시간 진단 완료 · (.+) KST$/,
      (_m, ts) => `Live diagnostics completed for 6 core services and 4 infrastructure components · ${ts} KST`],
    [/^DB 응답 (\d+)ms$/, (_m, ms) => `DB latency ${ms}ms`],
    [/^실시간 연결됨 \((.+)\)$/, (_m, meta) => `Live connected (${tr(meta)})`],
    [/^(.+?) · 보존 정책 (\d+)건 · AI 모델 호출 (\d+)건 · 감사 기록 (\d+)건$/,
      (_m, pref, ret, llm, aud) => `${tr(pref)} · ${ret} retention policies · ${llm} AI model calls · ${aud} audit records`],
    [/^왕복 점검 (.+?) · 응답 (.+)$/, (_m, st, ms) => `Round-trip check ${tr(st)} · Latency ${ms}`],
    [/^카탈로그 로드 (.+?) · 보존 정책 (\d+)건$/, (_m, st, cnt) => `Catalog load ${tr(st)} · ${cnt} retention policies`],
    [/^인증 토큰 (.+?) · 감사 체인 (.+?) · AI 호출 (\d+)건$/, (_m, tok, aud, llm) => `Auth token ${tr(tok)} · Audit chain ${tr(aud)} · ${llm} AI calls`],

    // Live Unmeasured Baseline messages
    [/^Live · 미측정 \((.+)\)$/, (_m, r) => `Live · Not measured (${tr(r)})`],
    [/^Live · 미수집 \((.+)\)$/, (_m, r) => `Live · Uncollected (${tr(r)})`],
    [/^(.+?):\s*수집되지 않은 값은 0 또는 예제 데이터로 대체하지 않습니다\.$/, (_m, msg) => `${tr(msg)}: Uncollected values are never substituted with 0 or sample data.`],
    [/^미측정:\s*(.+?) · 예제 모델 구성을 표시하지 않습니다\.$/, (_m, msg) => `Not measured: ${tr(msg)} · Sample model configuration is hidden.`],
    [/^수집된 모델 카탈로그 데이터가 없습니다 \((.+)\)\.$/, (_m, msg) => `No model catalog data collected (${tr(msg)}).`],
    [/^미측정 · (.+?) \(예제 정책 JSON을 표시하지 않습니다\)$/, (_m, msg) => `Not measured · ${tr(msg)} (sample policy JSON hidden)`],
    [/^수집된 사용자 및 관측 주체가 없습니다 \((.+)\)\.$/, (_m, msg) => `No users or observed principals collected (${tr(msg)}).`],
    [/^수집된 에이전트 담당자 배정 정보가 없습니다 \((.+)\)\.$/, (_m, msg) => `No agent stewardship assignments collected (${tr(msg)}).`],
    [/^(.+?):\s*자가 승인 차단 및 승인자 ≠ 실행자 규칙은 항상 활성입니다\.$/, (_m, msg) => `${tr(msg)}: Self-approval blocking and approver ≠ executor rules remain active.`],
    [/^(.+?):\s*예제 웹훅 URL을 표시하지 않습니다\.$/, (_m, msg) => `${tr(msg)}: Sample webhook URLs are hidden.`],
    [/^미측정:\s*(.+?) · 수집된 관측 데이터가 없어 알림 미리보기를 표시하지 않습니다\.$/, (_m, msg) => `Not measured: ${tr(msg)} · Notification preview hidden without observed data.`],
    [/^상태:\s*미측정 \((.+)\)$/, (_m, msg) => `Status: Not measured (${tr(msg)})`],
    [/^(.+?):\s*예제 메모를 표시하지 않습니다\.$/, (_m, msg) => `${tr(msg)}: Sample memories are hidden.`],
    [/^수집된 보존 정책 데이터가 없습니다 \((.+)\)\.$/, (_m, msg) => `No retention policy data collected (${tr(msg)}).`],
    [/^데이터 소스 미연결로 압축 이력을 조회하지 못했습니다 \((.+)\)\.$/, (_m, msg) => `Could not query compaction history because the data source is disconnected (${tr(msg)}).`],

    // IAM dynamic strings
    [/^검색어\("(.+?)"\)와 역할 조건에 일치하는 관측 주체가 없습니다\.$/, (_m, q) => `No observed principals match query "${q}" and the selected role.`],
    [/^선택한 역할\((.+?)\)에 해당하는 관측 주체가 없습니다\.$/, (_m, r) => `No observed principals match the selected role (${tr(r)}).`],
    [/^권한 결정 차단 \((.+?)\):\s*(.+)$/, (_m, st, msg) => `Permission decision blocked (${st}): ${tr(msg)}`],
    [/^(.+?) (승인 제안이 기록|반려 처리)되었습니다\.$/, (_m, id, act) => `${id} ${act === "승인 제안이 기록" ? "approval proposal recorded" : "rejected"}.`],
    [/^실측 연결됨 · 감사 기록 (\d+)건 · 자가 승인 차단$/, (_m, cnt) => `Live connected · ${cnt} audit records · Self-approval blocked`],
    [/^등록 (\d+) · 관측 (\d+)$/, (_m, r, o) => `${r} registered · ${o} observed`],
    [/^대기 (\d+)건$/, (_m, n) => `${n} pending`],
    [/^사용자 · 관측 주체 디렉터리 \(등록 (\d+)명 · 관측 (\d+)개 · 인간 접근 (.+)\)$/,
      (_m, r, o, h) => `Users & Observed Principals Directory (${r} registered · ${o} observed · Human access ${tr(h)})`],
    [/^범위:\s*(.+)$/, (_m, sc) => `Scope: ${tr(sc)}`],
    [/^(.+?) 주체에 (.+?)\((.+?)\) 역할이 할당되어 있습니다\. 사유:\s*(.+)$/,
      (_m, disp, rKo, rCode, just) => `${disp} is assigned the ${tr(rKo)} (${rCode}) role. Rationale: ${just}`],
    [/^감사 (\d+)건$/, (_m, n) => `${n} audit events`],
    [/^(.+?) 주체는 운영 이력에서 총 (\d+)건의 운영 이벤트로 관측되었습니다\. 승인자 신원과 격리 실행기 신원은 항상 분리되어 자가 승인이 차단됩니다\.$/,
      (_m, actor, cnt) => `${tr(actor)} was observed in ${cnt} operational audit events. Approver and isolated executor identities are permanently separated, blocking self-approval.`],
    [/^(.+?) 에이전트 담당자 배정$/, (_m, ag) => `${ag} Agent Stewardship Assignment`],
    [/^(.+?) 에이전트의 주 담당·예비 담당·에스컬레이션 경로입니다\. 담당자 배정은 책임·알림 라우팅이며 인프라 실행 권한을 부여하지 않습니다\.$/,
      (_m, ag) => `Primary, backup, and escalation paths for ${ag}. Stewardship defines accountability and alert routing without granting infrastructure execution authority.`],
    [/^충분 (\d+) · 단일 (\d+) · 미배정 (\d+)$/, (_m, c, s, u) => `${c} covered · ${s} single · ${u} unassigned`],
    [/^모드:\s*(.+?) · 리비전 #(.+?) · 케이스 (\d+)건$/, (_m, m, rev, cnt) => `Mode: ${m} · Revision #${rev} · ${cnt} cases`],
    [/^권한 요청 · 실측 결정 이력 \(대기 (\d+)건 · 기록 (\d+)건\)$/, (_m, p, d) => `Permission Requests & Live Decisions (${p} pending · ${d} recorded)`],
    [/^대기 (\d+)건 · 결정 (\d+)건$/, (_m, p, d) => `${p} pending · ${d} decisions`],
    [/^(.+?) \((.+?)\) 권한 요청 · (.+)$/, (_m, rKo, rCode, id) => `${tr(rKo)} (${rCode}) Permission Request · ${id}`],
    [/^(.+?) 권한 요청$/, (_m, rKo) => `${tr(rKo)} Permission Request`],
    [/^대상:\s*(.+?) · 요청자:\s*(.+?) · 범위:\s*(.+?) · 사유:\s*(.+)$/,
      (_m, tgt, req, sc, rsn) => `Target: ${tr(tgt)} · Requester: ${tr(req)} · Scope: ${tr(sc)} · Reason: ${rsn}`],
    [/^(.+?) 검토 사유$/, (_m, id) => `Review rationale for ${id}`],
    [/^검토자:\s*(.+?) · 시각:\s*(.+?) · 사유:\s*(.+)$/, (_m, rev, ts, rsn) => `Reviewer: ${tr(rev)} · Time: ${tr(ts)} · Reason: ${rsn}`],
    [/^(\d+)개 역할 · (.+?) · (.+)$/, (_m, n, pim, sc) => `${n} roles · ${tr(pim)} · ${tr(sc)}`],
    [/^Sample 모드:\s*(.+?) 변경 사항을 화면에만 반영했습니다\.$/, (_m, lbl) => `Sample Mode: Applied ${tr(lbl)} changes to view only.`],
    [/^Sample 모드 검증 통과:\s*(.+?) \/ (.+?) · PR 초안 전용 \(실행 권한 없음\)$/,
      (_m, p, s) => `Sample Mode validation passed: ${p} / ${s} · PR draft only (no execution authority)`],
    [/^Sample 모드:\s*T2 공급자 분리 검증 통과 \((.+?) ≠ (.+?)\)$/,
      (_m, p, s) => `Sample Mode: T2 provider separation passed (${p} ≠ ${s})`],
    [/^Sample 모드:\s*(.+?) (승인 제안이 기록|반려 처리)되었습니다\.$/,
      (_m, id, act) => `Sample Mode: ${id} ${act === "승인 제안이 기록" ? "approval proposal recorded" : "rejected"}.`],
    [/^Sample 모드:\s*(.+?) 보존 기한을 14일 연장했습니다 \(화면 표시 전용\)\.$/,
      (_m, id) => `Sample Mode: Extended retention of ${id} by 14 days (display only).`],
    [/^Sample 모드:\s*(.+?) 운영 메모를 화면에서 제거했습니다\.$/,
      (_m, id) => `Sample Mode: Removed operational memory ${id} from view.`],
    [/^Sample 모드:\s*(.+?)에 (.+?) 역할을 반영했습니다\.$/, (_m, name, role) => `Sample Mode: Assigned ${tr(role)} role to ${name}.`],
    [/^Sample 모드:\s*(.+?) → (.+?) 할당 완료$/, (_m, name, role) => `Sample Mode: Assigned ${name} → ${tr(role)}`],
    [/^역할 할당이 거부되었습니다 \((.+)\)\.$/, (_m, st) => `Role assignment denied (${st}).`],
    [/^(.+?)에 (.+?)\((.+?)\) 역할이 감사 기록과 함께 저장되었습니다\.$/,
      (_m, name, rKo, rCode) => `Saved ${tr(rKo)} (${rCode}) role for ${name} with an audit record.`],
    [/^(.+?) 역할 할당을 저장했습니다\.$/, (_m, name) => `Saved role assignment for ${name}.`],
    [/^Sample 모드:\s*(.+?) \((.+?)\) 담당자를 (.+?)로 반영했습니다\.$/,
      (_m, ag, duty, who) => `Sample Mode: Assigned ${who} as ${duty} steward for ${ag}.`],
    [/^Sample 모드:\s*(.+?) 담당자 배정 완료$/, (_m, ag) => `Sample Mode: Steward assigned for ${ag}`],
    [/^담당자 배정이 거부되었습니다 \((.+)\)\.$/, (_m, st) => `Steward assignment denied (${st}).`],
    [/^(.+?) 에이전트의 (.+?) 담당자가 (.+?)로 저장되었습니다\.$/,
      (_m, ag, duty, who) => `Saved ${who} as ${duty} steward for ${ag}.`],
    [/^(.+?) 담당자 배정을 저장했습니다\.$/, (_m, ag) => `Saved steward assignment for ${ag}.`],
    [/^Sample 모드:\s*(.+?) 대상 (.+?) 권한 요청을 등록했습니다\.$/,
      (_m, tgt, role) => `Sample Mode: Submitted ${tr(role)} permission request for ${tgt}.`],
    [/^권한 요청 제출 실패 \((.+)\)$/, (_m, st) => `Permission request submission failed (${st})`],
    [/^권한 요청\((.*?)\)을 제출했습니다\. 다른 소유자의 승인이 필요합니다\.$/,
      (_m, id) => `Submitted permission request (${id}). Approval from another Owner is required.`],

    // Memory & Retention dynamic strings
    [/^표시:\s*(\d+) \/ (\d+)건$/, (_m, v, t) => `Showing: ${v} / ${t}`],
    [/^저장된 메모:\s*0건 · 참조 범위 (\d+) \/ (\d+)건$/, (_m, v, t) => `Stored memories: 0 · Reference scopes ${v} / ${t}`],
    [/^운영 메모 연장 실패 \((.+)\)$/, (_m, st) => `Operational memory extension failed (${st})`],
    [/^운영 메모 삭제 실패 \((.+)\)$/, (_m, st) => `Operational memory deletion failed (${st})`],
    [/^실측 연결됨 · 보존 정책 (\d+)건$/, (_m, n) => `Live connected · ${n} retention policies`],
    [/^실측 연결됨 · 메모 (\d+)건 · 보존 (\d+)건$/, (_m, m, p) => `Live connected · ${m} memories · ${p} retention policies`],
    [/^'(.+?)' 데이터 패밀리는 '(.+?)' 목적으로 관리되며, 만료 시 '(.+?)' 방식으로 정리됩니다\.$/,
      (_m, fam, purp, del) => `Data family '${tr(fam)}' is retained for '${tr(purp)}' and disposed via '${tr(del)}' upon expiration.`],
    [/^활성 운영 메모 \((\d+)건 · PII·비밀 저장 차단 100%\)$/, (_m, n) => `Active Operational Memories (${n} · 100% PII & Secret Blocking)`],
    [/^활성 운영 메모 \(실측 0건\) · 온톨로지 관측 범위 \((\d+)건 중 최근 (\d+)건\)$/,
      (_m, tot, shown) => `Active Operational Memories (0 live) · Observed Ontology Scopes (latest ${shown} of ${tot})`],
    [/^만료 (\d+)일 남음$/, (_m, d) => `Expires in ${d}d`],
    [/^저장된 운영 메모 · (.+?) 범위$/, (_m, sc) => `Stored Operational Memory · ${tr(sc)} Scope`],
    [/^(.+?)\s*\(참조 컨텍스트 전용이며 실행·승인 권한을 부여하지 않습니다\.\)$/,
      (_m, body) => `${body} (Reference context only; grants no execution or approval authority.)`],
    [/^온톨로지 관측 참조 범위 \(총 (\d+)건 중 최근 (\d+)건\)$/,
      (_m, tot, shown) => `Observed Ontology Reference Scopes (latest ${shown} of ${tot})`],
    [/^온톨로지 관측 리소스 · 최근 갱신 (.+)$/, (_m, ts) => `Observed Ontology Resource · Updated ${tr(ts)}`],
    [/^'(.+?)' 범위에는 현재 저장된 운영 메모가 없습니다\. 온톨로지 화면에서 리소스 관계와 계통을 확인할 수 있습니다\.$/,
      (_m, name) => `No operational memories are currently stored for '${tr(name)}'. View resource relationships and lineage in the Ontology view.`],
    [/^압축 이력 · 실측 (\d+)건$/, (_m, n) => `Compaction History · ${n} live`],
    [/^실측 압축 이력 0건 · 보존 정책 (\d+)건 활성 \(원본 근거 출처 보존\)$/,
      (_m, n) => `0 live compaction records · ${n} retention policies active (source provenance preserved)`],
    [/^:\s*(.+?)\s*\((.+)\)$/, (_m, cat, st) => `: ${tr(cat)} (${tr(st)})`],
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
