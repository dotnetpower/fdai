// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Labs Component Catalog Showcase - All 8 Domains (14 Unified Right Drawers, DOM API only) */
(function () {
  "use strict";

  function el(tag, cls, text) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = String(text);
    return node;
  }

  function fmtNum(v) {
    const n = Number(v || 0);
    return Number.isFinite(n) ? n.toLocaleString() : "0";
  }

  function makeBadge(tone, text) {
    const b = el("span", `cs-badge ${tone || "tone-neutral"}`);
    const dot = el("span", "cs-dot");
    b.append(dot, document.createTextNode(text));
    return b;
  }

  const RES_TYPE_KO = {
    "network.private-endpoint": "프라이빗 엔드포인트",
    "private-endpoint": "프라이빗 엔드포인트",
    "network.private-dns-zone": "프라이빗 DNS 영역",
    "network.private-dns-zone-group": "프라이빗 DNS 영역 그룹",
    "private-dns-zone-group": "프라이빗 DNS 영역 그룹",
    "privatednszonegroup": "프라이빗 DNS 영역 그룹",
    "privatednszonegroups": "프라이빗 DNS 영역 그룹",
    "database.postgresql": "PostgreSQL 서버",
    "postgresql": "PostgreSQL 서버",
    "postgresql-server": "PostgreSQL 서버",
    "flexibleservers": "PostgreSQL 서버",
    "compute.vm": "가상 머신",
    "virtual-machine": "가상 머신",
  };

  function humanizeType(raw) {
    const s = String(raw || "").trim();
    if (!s) return "Azure 리소스";
    const norm = s.toLowerCase().replace(/\s+/g, "-");
    if (RES_TYPE_KO[norm]) return RES_TYPE_KO[norm];
    if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.resourceType === "function") {
      const h = String(window.fdaiV1Humanize.resourceType(s) || "").trim();
      const hNorm = h.toLowerCase().replace(/\s+/g, "-");
      if (RES_TYPE_KO[hNorm]) return RES_TYPE_KO[hNorm];
      if (h) return h;
    }
    return s;
  }

  function parseParentChild(rawId, fallbackName) {
    const cleanName = String(fallbackName || "").trim();
    const idStr = String(rawId || "");
    const segs = idStr.split("/").filter(Boolean);
    const provIdx = segs.findIndex((s) => s.toLowerCase() === "providers");
    if (provIdx >= 0 && segs.length >= provIdx + 6) {
      const parentName = segs[provIdx + 3];
      const childName = segs[segs.length - 1];
      if (parentName && childName && parentName.toLowerCase() !== childName.toLowerCase()) {
        return { parent: parentName, name: cleanName || childName };
      }
    }
    return { parent: "", name: cleanName || (segs.length ? segs[segs.length - 1] : "리소스") };
  }

  let liveDashSnapshot = null;
  let activeVariant = "resources";

  const DOMAIN_DRAWERS = {
    "resource-6axis": {
      eyebrow: "리소스 6축 인스펙터",
      screenRef: "/overview/resources",
      dataSource: "6축 상태 모델 (공통 키트)",
      pinnable: true,
      primitives: ["핀 고정 헤더", "6축 상태 매트릭스", "속성 KV", "연계 리소스 목록", "바로가기"],
      title: "aks-fdai-dev-wus3",
      badgeTone: "tone-live",
      badgeText: "정상 운영",
      metaText: "Kubernetes 클러스터 · rg-fdai-dev-wus3",
      chatPrompt: "aks-fdai-dev-wus3 클러스터의 6축 상태와 연계된 주요 의존 리소스를 요약해줘.",
      axes: [
        { label: "리소스 상태", value: "정상 · Kubernetes", dot: "var(--sig-live)" },
        { label: "운영 상태", value: "실행 중 (Running)", dot: "var(--sig-live)" },
        { label: "프로비저닝", value: "완료 (Succeeded)", dot: "var(--sig-live)" },
        { label: "서빙 · 트래픽", value: "정상 응답", dot: "var(--sig-live)" },
        { label: "가용성", value: "99.95% (24h)", dot: "var(--sig-live)" },
        { label: "최신 관측", value: "방금 전 · Heimdall", dot: "var(--cs-text-soft)" },
      ],
      stats: [
        ["리소스 그룹", "rg-fdai-dev-wus3"],
        ["리전", "westus3"],
        ["노드 풀", "2개 (시스템 1 · 워크로드 1)"],
        ["준수 규칙", "19 / 20 통과"],
      ],
      sections: [
        {
          id: "cdSecRelRes",
          title: "직접 연계 리소스",
          count: "3개",
          moreHref: "/governance/ontology",
          moreLabel: "온톨로지 열기",
          items: [
            { icon: "/azure-icons/postgresql.svg", title: "psql-fdai-dev-wus3-37a3f0", sub: "PostgreSQL 서버 · 데이터 계층", href: "/overview/resources" },
            { icon: "/azure-icons/key-vault.svg", title: "kv-fdai-dev-wus3", sub: "Key Vault · 비밀 관리", href: "/overview/resources" },
            { icon: "/azure-icons/virtual-network.svg", title: "vnet-fdai-dev-wus3", sub: "가상 네트워크 · 서브넷 연결", href: "/overview/resources" },
          ],
        },
      ],
      quickAction: { label: "영향 범위 시뮬레이션 열기", href: "/governance/blast-radius" },
    },
    "incident": {
      eyebrow: "장애 상세",
      screenRef: "/operations/incidents",
      dataSource: "장애 대응 · RCA 타임라인",
      pinnable: true,
      primitives: ["핀 고정 헤더", "3열 KPI", "세로 대응 타임라인", "빠른 복사·체크리스트", "영향 리소스", "바로가기"],
      utils: [
        { label: "요약 데이터 복사", log: "장애 #001 요약 JSON 클립보드 복사" },
        { label: "체크리스트 추가", log: "장애 #001 대응 항목 체크리스트 등록" },
      ],
      title: "복원력 높음 장애 #001",
      badgeTone: "tone-sec",
      badgeText: "진행 중 · 높음",
      metaText: "복원력 영역 · 자동 감시 유지",
      chatPrompt: "복원력 높음 장애 #001의 현재 진행 단계와 추정 원인을 정리해줘.",
      kpis: [
        { label: "심각도", value: "높음", dot: "var(--sig-sec)", alert: true, href: "/operations/incidents" },
        { label: "영향 리소스", value: "3개", dot: "var(--sig-sre)", targetId: "cdSecIncAff" },
        { label: "자동 격리", value: "대기", dot: "var(--sig-human)", href: "/operations/hil-queue" },
      ],
      timeline: [
        { title: "이상 징후 감지 (Heimdall)", sub: "프라이빗 엔드포인트 연결 실패 감지", time: "21:18", tone: "sec" },
        { title: "영향 범위 산출 (Mimir)", sub: "하위 DNS 영역 그룹 2개 연관 확인", time: "21:19", tone: "sre" },
        { title: "복구 초안 승인 대기 (Var)", sub: "담당자 승인 전까지 상태 변경 보류", time: "21:20", tone: "human" },
      ],
      sections: [
        {
          id: "cdSecIncAff",
          title: "영향 대상 리소스",
          dot: "var(--sig-sec)",
          count: "2건",
          moreHref: "/overview/resources?status=failed",
          moreLabel: "전체 보기",
          items: [
            { icon: "/azure-icons/private-endpoint.svg", title: "pe-events-example", sub: "프라이빗 엔드포인트 · rg-vm-example", href: "/overview/resources?status=failed" },
            { icon: "/azure-icons/dns-zones.svg", parent: "pe-events-example", title: "zg-servicebus", sub: "프라이빗 DNS 영역 그룹 · rg-vm-example", href: "/overview/resources?status=failed" },
          ],
        },
      ],
      quickAction: { label: "원인 분석(RCA) 화면 열기", href: "/evidence/rca" },
    },
    "hil-approval": {
      eyebrow: "승인 심사",
      screenRef: "/operations/hil-queue",
      dataSource: "7대 안전장치 · 승인/반려 2단 푸터",
      pinnable: true,
      primitives: ["핀 고정 헤더", "속성 KV", "빠른 복사", "7대 안전장치 체크리스트", "변경 Diff 하이라이트", "승인/반려 2단 푸터"],
      utils: [
        { label: "요청 번호 복사", log: "승인 요청 번호(hil-2026-018) 복사" },
        { label: "대상 리소스 복사", log: "대상 리소스 ID(nsg-fdai-dev-wus3) 복사" },
        { label: "AI 채팅으로 영향 검토", log: "승인 요청 영향 분석 채팅 컨텍스트 전달" },
      ],
      title: "NSG 인바운드 포트 제한 적용",
      badgeTone: "tone-human",
      badgeText: "승인 대기 · 높음",
      metaText: "요청자 Var · 실행 예정 Thor (역할 분리)",
      chatPrompt: "NSG 인바운드 포트 제한 승인 요청의 7대 안전장치 검증 결과를 설명해줘.",
      stats: [
        ["대상 리소스", "nsg-fdai-dev-wus3"],
        ["실행 주체", "격리 실행기 (Thor)"],
        ["영향 범위", "단일 서브넷 (반경 제한 통과)"],
        ["만료 시각", "오늘 23:30 KST"],
      ],
      guards: [
        { label: "중단 조건 (Stop Condition)", status: "pass", meta: "오류율 > 1% 시 즉시 중단" },
        { label: "검증된 롤백 경로", status: "pass", meta: "이전 규칙 스냅샷 확보" },
        { label: "영향 범위 상한", status: "pass", meta: "1개 서브넷 (상한 이하)" },
        { label: "사전 시뮬레이션 (Dry-Run)", status: "pass", meta: "정상 통과" },
        { label: "논리 대상 잠금", status: "pass", meta: "잠금 획득 가능" },
        { label: "안정 멱등 키", status: "pass", meta: "중복 실행 차단" },
        { label: "2단계 감사 기록", status: "pass", meta: "Saga 운영 이력 연결됨" },
      ],
      codeBlock: {
        title: "변경 Diff 미리보기 (nsg-prod.bicep)",
        lang: "diff",
        code: "--- a/infra/network/nsg-prod.bicep\n+++ b/infra/network/nsg-prod.bicep\n@@ -14,3 +14,4 @@\n-  access: 'Allow'\n-  sourceAddressPrefix: '*'\n+  access: 'Deny'\n+  sourceAddressPrefix: 'Internet'\n+  priority: 120",
      },
      footerMode: "approval",
      quickAction: { label: "변경 영향 시뮬레이션 확인", href: "/governance/blast-radius" },
    },
    "code-security": {
      eyebrow: "보안 · 기준선 상세",
      screenRef: "/operations/code-security",
      dataSource: "노출 · 연계 위험 · 기준 설정",
      primitives: ["3열 KPI", "영향 대상 목록", "코드 · 근거 프리뷰", "바로가기"],
      title: "스토리지 공개 액세스 차단 기준선",
      badgeTone: "tone-sre",
      badgeText: "이탈 3건",
      metaText: "보안 기준선 · MCSB DP-2",
      chatPrompt: "스토리지 공개 액세스 차단 기준선 이탈 3건의 우선 조치 방법을 알려줘.",
      kpis: [
        { label: "이탈 리소스", value: "3개", dot: "var(--sig-sec)", alert: true, targetId: "cdSecSecList" },
        { label: "준수 리소스", value: "28개", dot: "var(--sig-live)", href: "/operations/configuration-baselines" },
        { label: "적용 단계", value: "관찰", dot: "var(--cs-text-soft)", href: "/governance/promotion-gates" },
      ],
      sections: [
        {
          id: "cdSecSecList",
          title: "기준선 이탈 대상",
          dot: "var(--sig-sec)",
          count: "3건",
          moreHref: "/operations/configuration-baselines",
          moreLabel: "전체 보기",
          items: [
            { icon: "/azure-icons/storage-account.svg", title: "stfdaibenchsec01", sub: "스토리지 계정 · rg-fdai-cg17-sec", href: "/operations/configuration-baselines" },
            { icon: "/azure-icons/storage-account.svg", title: "stfdaidevwus3", sub: "스토리지 계정 · rg-fdai-dev-wus3", href: "/operations/configuration-baselines" },
          ],
          overflowLabel: "외 1건 더 보기",
          overflowHref: "/operations/configuration-baselines",
        },
      ],
      codeBlock: {
        title: "탐지 근거 (JSON)",
        lang: "json",
        code: "{\n  \"allowBlobPublicAccess\": true,\n  \"minimumTlsVersion\": \"TLS1_2\",\n  \"baseline\": \"storage.public-access.disabled\"\n}",
      },
      quickAction: { label: "기준 설정 화면 열기", href: "/operations/configuration-baselines" },
    },
    "policy-rule": {
      eyebrow: "운영 규칙 상세",
      screenRef: "/governance/rules",
      dataSource: "규칙 카탈로그 · Rego 정책",
      pinnable: true,
      primitives: ["핀 고정 헤더", "인라인 활성화 토글", "속성 KV", "Rego 코드 프리뷰", "연관 규칙 칩"],
      toggles: [
        { title: "규칙 사용", sub: "클릭 한 번으로 켜고 끕니다. 누가 바꿨는지 기록됩니다.", checked: true, locked: false },
        { title: "자동 알림 에스컬레이션", sub: "신규 위반 감지 시 협업 채널(Slack/Teams)로 즉시 요약 전달", checked: true, locked: false },
      ],
      title: "관리 ID 구독 범위 특권 역할 할당 제한",
      badgeTone: "tone-live",
      badgeText: "필수 · 켜짐",
      metaText: "보안 분류 · 긴급 · MCSB",
      chatPrompt: "관리 ID 구독 범위 특권 역할 할당 제한 규칙의 평가 조건과 예외 절차를 알려줘.",
      stats: [
        ["규칙 분류", "보안 · 권한 관리"],
        ["심각도", "긴급 (필수)"],
        ["평가 방식", "규칙 기반 즉시 평가 (T0)"],
        ["적용 프레임워크", "MCSB · CAF"],
      ],
      chips: {
        title: "관련 표준 · 태그",
        items: ["MCSB PA-7", "최소 권한 원칙", "구독 범위", "자동 탐지"],
      },
      codeBlock: {
        title: "policy/iam_privileged_role.rego",
        lang: "rego",
        code: "# METADATA\n# title: 구독 범위 특권 역할 할당 제한 (MCSB PA-7)\npackage fdai.iam.privileged_role\nimport rego.v1\n\ndefault allow := false\n\ndeny contains msg if {\n  input.scope_level == \"subscription\"\n  input.role_name in {\"Owner\", \"User Access Administrator\"}\n  msg := \"구독 범위 특권 역할 할당 제한\"\n}",
      },
      quickAction: { label: "운영 규칙 카탈로그 열기", href: "/governance/rules" },
    },
    "ontology-blast": {
      eyebrow: "온톨로지 · 영향 범위",
      screenRef: "/governance/blast-radius",
      dataSource: "온톨로지 그래프 · 1/2/3-Hop",
      pinnable: true,
      primitives: ["핀 고정 헤더", "3열 KPI (Hop)", "의존 관계 칩", "핵심 영향 목록", "바로가기"],
      title: "vnet-fdai-dev-wus3",
      badgeTone: "tone-sre",
      badgeText: "영향 범위 중",
      metaText: "가상 네트워크 · 하위 연결 14개",
      chatPrompt: "vnet-fdai-dev-wus3 변경 시 1-Hop과 2-Hop에서 영향을 받는 핵심 리소스를 요약해줘.",
      kpis: [
        { label: "1-Hop 직접", value: "6개", dot: "var(--sig-sec)", alert: true, targetId: "cdSecBlastList" },
        { label: "2-Hop 간접", value: "8개", dot: "var(--sig-sre)", href: "/governance/blast-radius" },
        { label: "3-Hop 확장", value: "0개", dot: "var(--cs-text-soft)", zero: true, href: "/governance/blast-radius" },
      ],
      chips: {
        title: "연결 관계 유형",
        items: ["서브넷 소속 (4)", "프라이빗 엔드포인트 (3)", "NSG 연결 (2)", "라우팅 대상 (2)"],
      },
      sections: [
        {
          id: "cdSecBlastList",
          title: "1-Hop 핵심 영향 리소스",
          dot: "var(--sig-sec)",
          count: "6개",
          moreHref: "/governance/blast-radius",
          moreLabel: "영향 그래프",
          items: [
            { icon: "/azure-icons/kubernetes-services.svg", title: "aks-fdai-dev-wus3", sub: "Kubernetes 클러스터 · 서비스 중단 위험", href: "/governance/blast-radius" },
            { icon: "/azure-icons/postgresql.svg", title: "psql-fdai-dev-wus3-37a3f0", sub: "PostgreSQL 서버 · 프라이빗 링크", href: "/governance/blast-radius" },
          ],
          overflowLabel: "외 4개 더 보기",
          overflowHref: "/governance/blast-radius",
        },
      ],
      quickAction: { label: "온톨로지 탐색기에서 열기", href: "/governance/ontology" },
    },
    "agent-delib": {
      eyebrow: "에이전트 · 작업 상세",
      screenRef: "/agents/pantheon",
      dataSource: "15개 고정 에이전트 · 작업 이력",
      primitives: ["속성 KV", "전담 기능 칩", "실행 타임라인", "바로가기"],
      title: "Forseti · 정책 위험 판정",
      badgeTone: "tone-live",
      badgeText: "정상 가동",
      metaText: "판정 관할 (6개 에이전트) · 조회/판정 전담",
      chatPrompt: "Forseti 에이전트의 권한 경계와 최근 정책 위험 판정 활동을 요약해줘.",
      stats: [
        ["소속 분기", "Forseti 판정 관할"],
        ["권한 경계", "위험 판정 전용 · 직접 변경 불가"],
        ["협력 방식", "이벤트 통로 기반 비동기 발행"],
        ["담당 운영자", "플랫폼 보안 담당 (Steward)"],
      ],
      chips: {
        title: "전담 지원 기능",
        items: ["통합 위험 관문", "정책 준수 판정", "변경 승인 등급 분류"],
      },
      timeline: [
        { title: "정책 번들 평가 완료", sub: "활성 규칙 52종 · 위반 0건", time: "방금 전", tone: "live" },
        { title: "변경 요청 위험도 산정", sub: "NSG 규칙 변경 → 높음 등급 분류", time: "12분 전", tone: "sre" },
      ],
      quickAction: { label: "에이전트 작업 이력 보기", href: "/agents/agent-activity" },
    },
    "audit-trace": {
      eyebrow: "감사 · 실행 추적",
      screenRef: "/evidence/audit",
      dataSource: "해시 체인 감사 · 분산 추적",
      primitives: ["4대 감사 근거 KV", "지문 복사 · 체인 이동", "스팬 타임라인", "해시 근거 프리뷰"],
      title: "정책 번들 제어 루프 관측 완료",
      badgeTone: "tone-live",
      badgeText: "해시 검증 통과",
      metaText: "audit:99770 · 정책·보안 점검 (Forseti)",
      chatPrompt: "audit:99770 감사 기록의 제어 루프 단계별 소요 시간과 무결성 검증 결과를 설명해줘.",
      stats: [
        ["누가 · 결과", "정책 심의 엔진 (Forseti) · 준수"],
        ["대상 리소스", "전체 정책 번들 (52개 활성 규칙)"],
        ["발동 규칙", "policy.bundle.integrity.check (T0)"],
        ["수행 · 제안 조치", "관측·상태 기록 완료 (변경 0건)"],
        ["총 소요 시간", "14ms · 연속 해시 검증 통과"],
      ],
      utils: [
        { label: "지문(SHA-256) 복사", log: "감사 레코드 SHA-256 지문 복사 완료" },
        { label: "이전 연결 기록으로 이동", log: "해시 체인 직전 기록(audit:99769) 이동" },
        { label: "체크리스트 추가", log: "감사 기록 검토 항목 체크리스트 추가" },
      ],
      timeline: [
        { title: "원천 이벤트 수신 (Huginn)", sub: "policy_bundle.observed", time: "2ms", tone: "live" },
        { title: "규칙 기반 평가 (T0)", sub: "52개 규칙 · 정책 위반 0건", time: "9ms", tone: "live" },
        { title: "2단계 운영 이력 기록 (Saga)", sub: "SHA-256 해시 체인 연결 완료", time: "3ms", tone: "live" },
      ],
      codeBlock: {
        title: "감사 무결성 요약",
        lang: "json",
        code: "{\n  \"event_id\": \"audit:99770\",\n  \"tier\": \"T0\",\n  \"policy_escape\": 0,\n  \"chain_verified\": true\n}",
      },
      quickAction: { label: "실행 추적(Trace) 화면 열기", href: "/evidence/trace" },
    },
    "chat-context": {
      eyebrow: "채팅 컨텍스트",
      screenRef: "/chat",
      dataSource: "Command Deck 우측 사이드바",
      primitives: ["3열 구독 KPI", "세션 복사 · PDF", "메모리 자동 저장 토글", "활성 운영 메모리"],
      utils: [
        { label: "세션 ID 복사", log: "현재 대화 세션 ID 복사 완료" },
        { label: "인쇄 · PDF", log: "대화 요약 PDF 인쇄 미리보기 호출" },
      ],
      toggles: [
        { title: "운영 메모리 자동 참조", sub: "저장된 스코프·운영 메모를 대화 답변 근거에 자동 반영", checked: true, locked: false },
      ],
      title: "현재 대화 운영 컨텍스트",
      badgeTone: "tone-live",
      badgeText: "실시간 동기화됨",
      metaText: "구독 2개 · 활성 메모리 3건",
      chatPrompt: "현재 대화 컨텍스트에 연결된 구독 범위와 활성 운영 메모리를 정리해줘.",
      kpis: [
        { label: "연결 구독", value: "2개", dot: "var(--sig-live)", href: "/settings/scope" },
        { label: "관측 리소스", value: "636", dot: "var(--cs-text-soft)", href: "/overview/resources" },
        { label: "운영 메모리", value: "3건", dot: "var(--sig-human)", targetId: "cdSecChatMem" },
      ],
      sections: [
        {
          id: "cdSecChatMem",
          title: "활성 운영 메모리",
          dot: "var(--sig-human)",
          count: "3건",
          moreHref: "/settings/memory",
          moreLabel: "메모 관리",
          items: [
            { icon: "/azure-icons/monitor.svg", title: "개발 구독 야간 VM 자동 종료 기준", sub: "범위: rg-fdai-bench-eus2 · 활성화됨", href: "/settings/memory" },
            { icon: "/azure-icons/monitor.svg", title: "프로덕션 변경 승인자 2인 확인 원칙", sub: "범위: 전체 구독 · 활성화됨", href: "/settings/memory" },
          ],
        },
      ],
      quickAction: { label: "전체 화면 AI 채팅 열기", href: "/chat" },
    },
    "channel-job": {
      eyebrow: "외부 연동 · 작업 모니터",
      screenRef: "/settings/integrations",
      dataSource: "Slack/Teams 상태 · 공용 JobDrawer",
      primitives: ["진행률 바", "즉시 연결 점검", "채널 속성 KV", "실행 단계 로그", "바로가기"],
      utils: [
        { label: "지금 연결 점검", log: "Slack Socket Mode & Bot 스코프 실시간 점검 → 정상 (420ms)" },
        { label: "알림 전송 이력 보기", log: "협업 채널 알림 발송 이력(/evidence/audit) 이동" },
      ],
      title: "Slack 양방향 연동 · 인벤토리 동기화",
      badgeTone: "tone-live",
      badgeText: "정상 연결",
      metaText: "#fdai-channel · Socket Mode 활성",
      chatPrompt: "현재 Slack 연동 상태와 최근 백그라운드 동기화 작업 결과를 확인해줘.",
      progress: { label: "전체 구독 리소스 동기화 진행률", pct: 100, detail: "636 / 636 완료" },
      stats: [
        ["연결 채널", "#fdai-channel (양방향)"],
        ["연결 방식", "Socket Mode (로컬 자동 재연결)"],
        ["최근 응답 지연", "420ms"],
        ["승인 카드 전달", "정상 활성화"],
      ],
      timeline: [
        { title: "구독 2개 인벤토리 수집 완료", sub: "Azure Resource Graph 동기화", time: "방금 전", tone: "live" },
        { title: "Slack 테스트 메시지 전달 확인", sub: "#fdai-channel · 응답 정상", time: "3분 전", tone: "live" },
      ],
      quickAction: { label: "외부 연동 설정 열기", href: "/settings/integrations" },
    },
    "incident-detail": {
      eyebrow: "실측 상세",
      screenRef: "/overview/dashboard?item=incident:INC-1001",
      dataSource: "단건 인시던트 요약 · 2열 메타 · 다중 바로가기 · 접이식 참조 ID",
      primitives: ["요약 콜아웃", "2열 핵심 메타 그리드", "다중 바로가기 (주 1+보조 2)", "접이식 추적 참조 ID"],
      title: "복원력 높음 장애 #001 (INC-1001)",
      badgeTone: "tone-sre",
      badgeText: "장애 · 높음",
      metaText: "운영 장애 · 복원력 · 기록 1건 · 11월 4일 08:39:57",
      chatPrompt: "복원력 높음 장애 #001 (INC-1001)의 영향 리소스(compute/vm/gpu-validation)와 전후 추적 판단을 분석해줘.",
      callout: "복원력 영역에서 '높음' 수준 장애가 '진행 중' 상태로 추적 중입니다 (기록 1건).",
      metaGrid: {
        title: "인시던트 핵심 정보",
        code: "INC-1001",
        items: [
          ["영역 · 심각도", "복원력 · 높음"],
          ["진행 상태", "진행 중"],
          ["감지 시각", "11월 4일 08:39:57"],
          ["기록 건수", "1건"],
          ["영향 리소스", "compute/vm/gpu-validation-01", true],
        ],
      },
      quickActions: [
        { label: "인시던트 상세 열기", href: "/operations/incidents?item=INC-1001", primary: true },
        { label: "gpu-validation 6축 상태 확인", href: "/overview/resources?q=gpu-validation" },
        { label: "실행 추적(Trace)에서 전후 판단 보기", href: "/evidence/trace?item=INC-1001" },
      ],
      disclosure: {
        title: "추적 참조 ID",
        hint: "펼쳐서 확인",
        rows: [
          ["사건 식별자", "INC-1001"],
          ["상관 추적 ID", "trc-20261104-res-8841a"],
          ["대상 리소스 경로", "/subscriptions/.../resourceGroups/rg-fdai-dev-wus3/providers/Microsoft.Compute/virtualMachines/gpu-validation-01"],
        ],
        codeBlock: {
          title: "사건 원천 메타 (JSON)",
          lang: "json",
          code: "{\n  \"incident_id\": \"INC-1001\",\n  \"domain\": \"resilience\",\n  \"severity\": \"high\",\n  \"status\": \"open\",\n  \"evidence_count\": 1\n}",
        },
      },
    },
    "advisor-wide": {
      eyebrow: "권장 사항 분석 · 일괄 조치 (와이드)",
      screenRef: "/overview/cost-governance · /overview/operating-outcomes",
      dataSource: "Advisor 4-상태 거버넌스 · Norns 피드백 · Njord/Odin 중재",
      wide: true,
      primitives: ["와이드 폭 (680~860px)", "멀티 배지 헤더", "경계 배지", "2열 분석 + Norns 피드백", "4-상태 거버넌스 탭", "체크박스 일괄 조치 테이블"],
      headBadges: [
        { tone: "tone-sec", text: "높음" },
        { tone: "tone-neutral", text: "비용 · 약정" },
        { tone: "tone-neutral", text: "담당: Njord · 위험 A3" },
        { tone: "tone-live", text: "+21.1%p" },
      ],
      title: "상시 가동 VM 대상 Reserved Instance(RI) 약정 구매 검토",
      badgeTone: "tone-live",
      badgeText: "추정 연 $77,280 절감",
      metaText: "WAF CO:05 / FinOps · 무중단 적용",
      chatPrompt: "상시 가동 VM 대상 Reserved Instance(RI) 약정 구매 권장 사항의 P1Y vs P3Y 비용 절감과 대상 VM 목록을 정리해줘.",
      wideAdvisor: {
        boundaryLabel: "읽기 전용 경계 · 즉시 리소스 변경 없음",
        topActions: [
          { label: "규칙 화면에서 보기", log: "권장 사항 규칙(/governance/rules) 이동" },
          { label: "Bragi에게 질문", log: "권장 사항 맥락을 Bragi AI 채팅으로 전달" },
          { label: "알림 규칙 만들기", log: "권장 사항 기반 알림 규칙 초안 열기" },
        ],
        summaryTitle: "문제 요약 · 잠재 이점",
        docLabel: "공식 문서",
        summaryBody: "지속 가동 중인 VM 및 AKS 노드풀 컴퓨트 사용량에 1년(P1Y) 또는 3년(P3Y) 예약 인스턴스를 적용하면 종량제 대비 32%~58% 절감할 수 있습니다.",
        benefitText: "동일 워크로드 성능 유지 상태에서 계약 단가(Contractual) 기반 대규모 고정비 절감",
        guideText: "선택한 약정 기간(P1Y/P3Y) 및 Lookback(7/30/60일) 분석 결과를 검토해 예약 구매를 승인하세요.",
        costBadge: "추정 연 $77,280",
        costNote: "약정 기간 내 안정적 사용량 유지 시 최대 절감 (중도 해지·교환 정책 확인 필요)",
        odinBadge: "Odin",
        odinHeadline: "인프라 변경 없음 (결제 할인 모델 전환): 가용성/성능 영향 0",
        odinDetail: "무중단 순수 재무 최적화; 30일 이상 안정 가동 워크로드 기준 P1Y/P3Y 비교 후 재무 승인",
        actionType: "권장 조치: 수정 PR 생성 (승인 필요)",
        tabs: [
          { id: "active", label: "활성", count: 46 },
          { id: "done", label: "완료·준수", count: 16 },
          { id: "snoozed", label: "연기됨", count: 0 },
          { id: "exempt", label: "예외 처리", count: 0 },
        ],
        rows: [
          { name: "cg-scus-10", sub: "compute.vm · env:unspecified", status: "active", statusLabel: "활성", rg: "rg-fdai-cg17-scus (southcentralus)", neighbors: "29개" },
          { name: "cg-scus-09", sub: "compute.vm · env:unspecified", status: "active", statusLabel: "활성", rg: "rg-fdai-cg17-scus (southcentralus)", neighbors: "29개" },
          { name: "cg-scus-08", sub: "compute.vm · env:unspecified", status: "active", statusLabel: "활성", rg: "rg-fdai-cg17-scus (southcentralus)", neighbors: "29개" },
          { name: "cg-scus-02", sub: "compute.vm · env:unspecified", status: "active", statusLabel: "활성", rg: "rg-fdai-cg17-scus (southcentralus)", neighbors: "32개" },
          { name: "cg-scus-06", sub: "compute.vm · env:unspecified", status: "active", statusLabel: "활성", rg: "rg-fdai-cg17-scus (southcentralus)", neighbors: "33개" },
          { name: "prod-aks-node-01", sub: "compute.vmss · env:prod", status: "done", statusLabel: "완료·준수", rg: "rg-fdai-prod-eus2 (eastus2)", neighbors: "18개" },
        ],
      },
    },
    "workflow-step": {
      eyebrow: "워크플로 단계 편집기",
      screenRef: "/governance/workflow-builder",
      dataSource: "자동화 단계 편집 · 7대 안전장치 사전 검증",
      pinnable: true,
      primitives: ["핀 고정 헤더", "인라인 단계 편집 폼", "7대 안전장치 체크", "단계 YAML 하이라이트", "바로가기"],
      title: "3단계 · NSG 격리 규칙 사전 시뮬레이션",
      badgeTone: "tone-human",
      badgeText: "승인 게이트 연결",
      metaText: "실행 유형: NSG 사전 시뮬레이션 · 실행기 Thor",
      chatPrompt: "워크플로 3단계 NSG 격리 규칙 사전 시뮬레이션의 입력 파라미터와 롤백 경로를 검증해줘.",
      formFields: [
        { label: "단계 이름", kind: "input", value: "NSG 인바운드 차단 Dry-Run", full: true },
        { label: "실행 제한 시간", kind: "select", value: "60초 (권장)", options: ["30초", "60초 (권장)", "120초"] },
        { label: "실패 시 동작", kind: "select", value: "즉시 중단 · 롤백", options: ["즉시 중단 · 롤백", "담당자 에스컬레이션", "관찰 기록만 유지"] },
      ],
      guards: [
        { label: "논리 대상 잠금 확인", status: "pass", meta: "nsg-fdai-dev-wus3" },
        { label: "사전 시뮬레이션 (Dry-Run)", status: "pass", meta: "변경 영향 1 서브넷" },
        { label: "검증된 롤백 스냅샷", status: "pass", meta: "60초 복구 보장" },
      ],
      codeBlock: {
        title: "workflow/step_03_nsg_dryrun.yaml",
        lang: "yaml",
        code: "step: nsg-isolation-dry-run\naction_type: network.nsg.dry_run\nexecutor: thor\napproval_required: true\nrollback:\n  strategy: snapshot_restore\n  timeout_sec: 60",
      },
      quickActions: [
        { label: "자동화 편집기에서 열기", href: "/governance/workflow-builder", primary: true },
        { label: "영향 범위 시뮬레이션", href: "/governance/blast-radius" },
      ],
    },
    "delib-tabs": {
      eyebrow: "에이전트 토론 설정 (4탭)",
      screenRef: "/agents/agent-activity",
      dataSource: "주기 · 1회 실행 · 산출물 초안 · 전체 프롬프트",
      primitives: ["상단 4탭 전환기", "인라인 예산·주기 폼", "초안 타임라인", "프롬프트 구문 하이라이트"],
      title: "토론 주기 · 토큰 예산 설정",
      badgeTone: "tone-live",
      badgeText: "오프패스 읽기 전용",
      metaText: "실측 기반 토큰 한도 · 리소스 변경 없음",
      chatPrompt: "현재 에이전트 토론 주기와 토큰 예산 정책의 효율성을 분석해줘.",
      drawerTabs: [
        {
          id: "policy",
          label: "주기 · 예산",
          formFields: [
            { label: "자동 토론 주기", kind: "select", value: "매 6시간", options: ["수동 실행만", "매 6시간", "매일 09:00 KST"] },
            { label: "회당 토큰 상한", kind: "input", value: "12,000 tokens" },
            { label: "허용 주제 범위", kind: "input", value: "복원력 · 보안 기준선 · 비용 최적화 (읽기 전용)", full: true },
          ],
          stats: [
            ["이번 주 사용 토큰", "38,420 / 200,000 (19.2%)"],
            ["프롬프트 캐시 적중률", "84.6% (정적 프리픽스 재사용)"],
          ],
        },
        {
          id: "run",
          label: "1회 실행",
          callout: "운영 환경을 변경하지 않는 읽기 전용 토론 1회를 즉시 실행해 개선 초안을 생성합니다.",
          utils: [
            { label: "지금 1회 토론 실행", log: "읽기 전용 1회 토론 실행 요청 (Mimir + Forseti + Njord)" },
            { label: "최근 실행 로그 보기", log: "최근 토론 실행 이력 조회" },
          ],
        },
        {
          id: "drafts",
          label: "산출물 초안",
          timeline: [
            { title: "야간 유휴 VM 예약 전환 제안 초안", sub: "Njord · 추정 연 $77,280 절감", time: "2시간 전", tone: "live" },
            { title: "프라이빗 DNS 연결 지연 추정 원인", sub: "Mimir · 1-Hop 종속 6건 분석", time: "6시간 전", tone: "sre" },
          ],
        },
        {
          id: "prompts",
          label: "전체 프롬프트",
          codeBlock: {
            title: "deliberation_system_prompt.md",
            lang: "prompt",
            code: "# SYSTEM: FDAI Off-Path Read-Only Deliberation\nROLE: Multi-agent SRE/FinOps/Security reviewers\nCONSTRAINTS:\n- Never mutate live Azure resources\n- Cite measured PostgreSQL/Ontology evidence only\n- Output bounded JSON + Korean summary",
          },
        },
      ],
      quickAction: { label: "에이전트 활동 화면 열기", href: "/agents/agent-activity" },
    },
    "rca-binder": {
      eyebrow: "원인 분석 근거 바인더",
      screenRef: "/evidence/rca · /governance/documents",
      dataSource: "3구역 근거 바인더 · 가설 신뢰도 · 반증 점검",
      pinnable: true,
      primitives: ["핀 고정 헤더", "진행률(신뢰도)", "3구역 근거 타임라인", "접이식 JSON 근거", "다중 바로가기"],
      title: "프라이빗 엔드포인트 DNS 해석 지연 원인 분석",
      badgeTone: "tone-sre",
      badgeText: "유력 가설 · 신뢰도 88%",
      metaText: "RCA-2026-041 · 근거 4건 · 반증 검증 통과",
      chatPrompt: "RCA-2026-041 프라이빗 엔드포인트 DNS 해석 지연 추정 원인과 반증 점검 결과를 설명해줘.",
      progress: { label: "1순위 추정 원인 신뢰도 (상관 ≠ 인과 검증)", pct: 88, detail: "근거 4건 일치 · 반증 0건" },
      stats: [
        ["① 유력 원인", "zg-servicebus 프라이빗 DNS 영역 그룹 동기화 실패"],
        ["② 시간축 선후", "배포 2분 후 DNS 타임아웃 급증 (선행성 확인)"],
        ["③ 반증 체크", "동일 VNet 타 서브넷 정상 → 상위 방화벽 원인 배제"],
      ],
      disclosure: {
        title: "원천 근거 스냅샷 (JSON)",
        hint: "펼쳐서 확인",
        codeBlock: {
          title: "rca_evidence_bundle.json",
          lang: "json",
          code: "{\n  \"case_id\": \"RCA-2026-041\",\n  \"hypothesis_rank\": 1,\n  \"confidence\": 0.88,\n  \"falsification_passed\": true,\n  \"root_resource\": \"pe-events-example/zg-servicebus\"\n}",
        },
      },
      quickActions: [
        { label: "원인 분석(RCA) 전체 보기", href: "/evidence/rca", primary: true },
        { label: "온톨로지 영향 관계 보기", href: "/governance/ontology" },
      ],
    },
    "ai-chat-sidebar": {
      eyebrow: "AI 운영 채팅 (Ctrl+J)",
      screenRef: "전 8개 도메인 글로벌 우측 채팅 사이드바",
      dataSource: "사용자 중립 배경 · 에이전트 투명 · 경로 이동 버튼",
      primitives: ["포커스 컨텍스트 칩", "사용자 중립 버블", "에이전트 투명 응답", "콘솔 이동 버튼", "하단 채팅 컴포저"],
      title: "FDAI 운영 어시스턴트",
      badgeTone: "tone-live",
      badgeText: "현재 화면 문맥 연결됨",
      metaText: "포커스: 관측 중인 Azure 리소스 (640개)",
      chatPrompt: "현재 실패 상태인 리소스 7건의 원인과 우선 조치 순서를 알려줘.",
      chips: {
        title: "연결된 화면 문맥",
        items: ["전체 현황 · 대시보드", "Azure 리소스 640개", "실패 7건"],
      },
      chatThread: [
        {
          role: "user",
          text: "현재 실패 상태인 리소스 7건 중 먼저 확인해야 할 항목 알려줘.",
        },
        {
          role: "agent",
          agent: "Bragi · 실측 온톨로지 근거",
          text: "실측 인벤토리 기준 프로비저닝 실패 7건 중 프라이빗 엔드포인트 2건(pe-postgres-example, pe-events-example / zg-servicebus)이 하위 서비스 연결에 직접 영향을 줍니다.",
          routes: [
            { label: "실패 리소스 7건 점검", href: "/overview/resources?status=failed" },
            { label: "온톨로지 영향 탐색", href: "/governance/ontology" },
          ],
        },
      ],
      footerMode: "chat",
    },
  };

  function buildSpecFromLive(variantKey, d) {
    if (DOMAIN_DRAWERS[variantKey]) {
      const base = DOMAIN_DRAWERS[variantKey];
      const ds = String(base.dataSource || "");
      const taggedDs = ds.includes("표본") ? ds : `${ds} (컴포넌트 표본 시안)`;
      if (variantKey === "ai-chat-sidebar" && d) {
        const azCnt = fmtNum(d.azure_resources || 0);
        const failCnt = fmtNum(d.failed_resources || 0);
        return {
          ...base,
          dataSource: taggedDs,
          metaText: `포커스: 관측 중인 Azure 리소스 (${azCnt}개)`,
          chips: { title: "연결된 화면 문맥", items: ["전체 현황 · 대시보드", `Azure 리소스 ${azCnt}개`, `실패 ${failCnt}건`] },
        };
      }
      return { ...base, dataSource: taggedDs };
    }
    if (!d) return FALLBACK_SPECIMENS[variantKey] || FALLBACK_SPECIMENS.resources;
    const sig = d.signals || {};
    const posture = d.posture || {};
    const scopes = Array.isArray(d.scope_options) ? d.scope_options : [];

    if (variantKey === "resources") {
      const cov = typeof d.coverage_pct === "number" ? d.coverage_pct : 100;
      const azTot = Number(d.azure_resources || 0);
      const obsTot = Number(d.observed_resources || 0);
      const failedCnt = Number(d.failed_resources || 0);
      const stoppedCnt = Number(d.stopped_resources || 0);
      const unobsCnt = Number(d.unobserved_resources || 0);
      const healthyCnt = Math.max(0, azTot - failedCnt - stoppedCnt - unobsCnt);
      const failedSamples = Array.isArray(d.failed_resource_samples) ? d.failed_resource_samples : [];
      const stoppedSamples = Array.isArray(d.stopped_resource_samples) ? d.stopped_resource_samples : [];
      const azDen = Math.max(1, azTot);

      const sections = [];
      if (failedCnt > 0 || failedSamples.length > 0) {
        const totalFail = failedCnt || failedSamples.length;
        const shownFail = failedSamples.slice(0, 6);
        sections.push({
          id: "cdSecFailed",
          title: "프로비저닝 실패",
          dot: "var(--sig-sec)",
          count: `${fmtNum(totalFail)}건`,
          moreHref: "/overview/resources?status=failed",
          moreLabel: "전체 보기",
          items: shownFail.map((fr) => {
            const p = parseParentChild(fr.id, fr.name);
            return {
              icon: window.fdaiResolveAzureIcon(fr.resource_type, fr.name, fr.id),
              parent: p.parent,
              title: p.name,
              sub: [humanizeType(fr.resource_type), fr.resource_group || ""].filter(Boolean).join(" · "),
              href: "/overview/resources?status=failed",
            };
          }),
          overflowLabel: totalFail > shownFail.length ? `외 ${fmtNum(totalFail - shownFail.length)}건 더 보기` : "",
          overflowHref: "/overview/resources?status=failed",
        });
      }
      if (stoppedCnt > 0 || stoppedSamples.length > 0) {
        const totalStop = stoppedCnt || stoppedSamples.length;
        const shownStop = stoppedSamples.slice(0, 5);
        sections.push({
          id: "cdSecStopped",
          title: "중지된 리소스",
          dot: "var(--cs-text-soft)",
          count: `${fmtNum(totalStop)}건`,
          moreHref: "/overview/resources?status=stopped",
          moreLabel: "전체 보기",
          items: shownStop.map((sr) => {
            const p = parseParentChild(sr.resource_id || sr.id, sr.name);
            return {
              icon: window.fdaiResolveAzureIcon(sr.resource_type, sr.name, sr.resource_id || sr.id),
              parent: p.parent,
              title: p.name,
              sub: [humanizeType(sr.resource_type), sr.resource_group || ""].filter(Boolean).join(" · "),
              href: "/overview/resources?status=stopped",
            };
          }),
          overflowLabel: totalStop > shownStop.length ? `외 ${fmtNum(totalStop - shownStop.length)}건 더 보기` : "",
          overflowHref: "/overview/resources?status=stopped",
        });
      }
      if (scopes.length) {
        sections.push({
          id: "cdSecTopRgs",
          title: "주요 리소스 그룹",
          count: `상위 ${Math.min(3, scopes.length)}개`,
          moreHref: "/overview/resources",
          moreLabel: "리소스 맵",
          items: scopes.slice(0, 3).map((sc) => {
            const pct = (Number(sc.count || 0) / azDen) * 100;
            return {
              icon: "/azure-icons/resource-groups.svg",
              title: sc.id,
              sub: `전체의 ${pct.toFixed(1)}%`,
              rightLabel: `${fmtNum(sc.count)}개`,
              sharePct: pct,
              href: `/overview/resources?rg=${encodeURIComponent(sc.id)}`,
            };
          }),
        });
      }
      return {
        eyebrow: "실측 상세",
        screenRef: "/overview/dashboard?item=kpi:resources",
        dataSource: "/api/v1/overview/dashboard (Live 실시간)",
        primitives: ["3열 KPI (통일 호버)", "상태 비중 바", "0-Nesting 목록", "비율 바", "바로가기"],
        title: "관측 중인 Azure 리소스 현황",
        badgeTone: "tone-live",
        badgeText: `수집률 ${cov.toFixed(1)}%`,
        metaText: `Azure 리소스 ${fmtNum(azTot)}개 · 온톨로지 객체 ${fmtNum(obsTot)}개`,
        chatPrompt: window.FdaiParts.tx(`수집률 ${cov.toFixed(1)}% · Azure 리소스 ${fmtNum(azTot)}개 · 정상 ${fmtNum(healthyCnt)}개 · 실패 ${fmtNum(failedCnt)}건 · 중지 ${fmtNum(stoppedCnt)}건의 우선 점검 대상을 요약해줘.`, `Collected ${cov.toFixed(1)}%, Azure resources ${fmtNum(azTot)}, healthy ${fmtNum(healthyCnt)}, failed ${fmtNum(failedCnt)}, stopped ${fmtNum(stoppedCnt)}. What should I check first?`),
        kpis: [
          { label: "정상 가동", value: fmtNum(healthyCnt), dot: "var(--sig-live)", href: "/overview/resources" },
          { label: "실패", value: fmtNum(failedCnt), dot: "var(--sig-sec)", alert: failedCnt > 0, zero: failedCnt === 0, targetId: "cdSecFailed" },
          { label: "중지", value: fmtNum(stoppedCnt), dot: "var(--cs-text-soft)", zero: stoppedCnt === 0, targetId: "cdSecStopped" },
        ],
        bar: [
          { pct: (healthyCnt / azDen) * 100, color: "var(--sig-live)" },
          { pct: (failedCnt / azDen) * 100, color: "var(--sig-sec)" },
          { pct: (stoppedCnt / azDen) * 100, color: "var(--cs-text-soft)" },
        ],
        sections,
        quickAction: failedCnt > 0
          ? { label: `실패 리소스 ${fmtNum(failedCnt)}건 보기`, href: "/overview/resources?status=failed" }
          : { label: "리소스 전체 보기", href: "/overview/resources" },
      };
    }

    if (variantKey === "risks") {
      const obsInc = Array.isArray(d.recent_observations)
        ? d.recent_observations.filter((o) => o && o.deep_link_panel === "incidents" && String(o.raw_status || "").toLowerCase() !== "resolved")
        : [];
      const openInc = Array.isArray(d.open_incidents) && d.open_incidents.length ? d.open_incidents : obsInc;
      const activeIncCnt = Math.max(openInc.length, Number(sig.active_incidents || 0));
      const baseViol = Number(sig.baseline_violated || 0);
      const codeSec = Number(sig.code_security_issues || 0);
      const topBase = (d.top_baseline_findings && Array.isArray(d.top_baseline_findings.items))
        ? d.top_baseline_findings.items
        : (Array.isArray(d.top_baseline_violations) ? d.top_baseline_violations : []);
      const baseSev = d.baseline_severity_breakdown || {};
      const highCnt = Number(baseSev.high ?? topBase.filter((b) => String(b.severity || "").toLowerCase() === "high").length);
      const medCnt = Number(baseSev.medium ?? topBase.filter((b) => String(b.severity || "").toLowerCase() === "medium").length);
      const sections = [];
      if (openInc.length) {
        sections.push({
          id: "cdSecInc",
          title: "진행 중인 장애",
          dot: "var(--sig-sec)",
          count: `${fmtNum(activeIncCnt)}건`,
          moreHref: "/operations/incidents",
          moreLabel: "전체 보기",
          items: openInc.slice(0, 4).map((inc) => ({
            icon: inc.icon || "/azure-icons/monitor.svg",
            title: inc.title || inc.label || inc.id || "진행 중인 장애",
            sub: [inc.severity || inc.tone || "높음", inc.status || inc.raw_status || "진행 중"].filter(Boolean).join(" · "),
            href: inc.deep_link_item ? `/operations/incidents?item=${encodeURIComponent(inc.deep_link_item)}` : "/operations/incidents",
          })),
        });
      }
      if (topBase.length) {
        sections.push({
          id: "cdSecRules",
          title: "주요 규칙 위반",
          dot: "var(--sig-sre)",
          count: `높음 ${fmtNum(highCnt)} · 보통 ${fmtNum(medCnt)}`,
          moreHref: "/governance/rules",
          moreLabel: "전체 보기",
          items: topBase.slice(0, 5).map((b) => ({
            icon: "/azure-icons/monitor.svg",
            title: b.rule_title || b.rule_id || "기준선 규칙 위반",
            sub: b.summary || `${b.severity || "보통"} · ${fmtNum(b.count || b.affected_count || 1)}건`,
            href: b.rule_id ? `/governance/rules?item=${encodeURIComponent(b.rule_id)}` : "/governance/rules",
          })),
        });
      }
      return {
        eyebrow: "실측 상세",
        screenRef: "/overview/dashboard?item=kpi:risks",
        dataSource: "/api/v1/overview/dashboard (Live 실시간)",
        primitives: ["3열 KPI", "정직한 상태 행", "추가 감지 요약", "0-Nesting 목록", "바로가기"],
        title: "감지된 운영 · 보안 리스크 현황",
        badgeTone: "tone-sre",
        badgeText: `기준선 위반 ${fmtNum(baseViol)}건`,
        metaText: `진행 장애 ${fmtNum(activeIncCnt)}건 · 코드 보안 ${fmtNum(codeSec)}건`,
        chatPrompt: window.FdaiParts.tx(`진행 장애 ${fmtNum(activeIncCnt)}건, 기준선 규칙 위반 ${fmtNum(baseViol)}건, 코드 보안 ${fmtNum(codeSec)}건의 우선 조치 항목을 정리해줘.`, `Open incidents ${fmtNum(activeIncCnt)}, baseline violations ${fmtNum(baseViol)}, code security findings ${fmtNum(codeSec)}. What should I fix first?`),
        kpis: [
          { label: "진행 장애", value: `${fmtNum(activeIncCnt)}건`, dot: "var(--sig-sec)", alert: activeIncCnt > 0, zero: activeIncCnt === 0, href: "/operations/incidents" },
          { label: "규칙 위반", value: `${fmtNum(baseViol)}건`, dot: "var(--sig-sre)", zero: baseViol === 0, href: "/governance/rules" },
          { label: "코드 보안", value: `${fmtNum(codeSec)}건`, dot: "var(--cs-text-soft)", zero: codeSec === 0, href: "/operations/code-security" },
        ],
        stateNotice: activeIncCnt === 0 ? { tone: "ok", text: "현재 진행 중인 운영 장애가 없습니다." } : null,
        stats: [
          ["기준선 규칙 위반", `${fmtNum(baseViol)}건 (운영 규칙 화면에서 상세 확인)`],
          ["코드 보안 점검", `${fmtNum(codeSec)}건 (보안 · 노출 위험 화면 연계)`],
        ],
        sections,
        quickAction: { label: "장애 대응 화면 열기", href: "/operations/incidents" },
      };
    }

    if (variantKey === "human") {
      const hilPending = Number(sig.hil_pending || 0);
      const hilReq = Number(sig.hil_requested_total || 0);
      const autoN = Number(
        (d.routing && d.routing.by_action_kind && d.routing.by_action_kind["control_loop.compliant"])
        || (d.routing && d.routing.by_outcome && d.routing.by_outcome.auto)
        || 0
      );
      return {
        eyebrow: "실측 상세",
        screenRef: "/overview/dashboard?item=kpi:human",
        dataSource: "/api/v1/overview/dashboard (Live 실시간)",
        primitives: ["3열 KPI", "0-Nesting 목록", "바로가기"],
        title: "담당자 확인 · 승인 대기 현황",
        badgeTone: "tone-human",
        badgeText: `승인 대기 ${fmtNum(hilPending)}건`,
        metaText: `누적 요청 ${fmtNum(hilReq)}건 · 자동 준수 ${fmtNum(autoN)}건`,
        chatPrompt: window.FdaiParts.tx(`현재 승인 대기 ${fmtNum(hilPending)}건 중 우선 확인해야 할 항목을 정리해줘.`, `Which of the ${fmtNum(hilPending)} approval requests that are waiting should I look at first?`),
        kpis: [
          { label: "승인 대기", value: `${fmtNum(hilPending)}건`, dot: "var(--sig-human)", zero: hilPending === 0, href: "/operations/hil-queue" },
          { label: "누적 요청", value: `${fmtNum(hilReq)}건`, dot: "var(--cs-text-soft)", zero: hilReq === 0, href: "/operations/hil-queue" },
          { label: "자동 준수", value: `${fmtNum(autoN)}건`, dot: "var(--sig-live)", zero: autoN === 0, href: "/overview/control-assurance" },
        ],
        sections: FALLBACK_SPECIMENS.human.sections.map((s) => ({ ...s, count: `${fmtNum(hilPending)}건` })),
        quickAction: { label: "승인 대기열 열기", href: "/operations/hil-queue" },
      };
    }

    const shPct = typeof posture.shadow_share === "number" ? posture.shadow_share * 100 : 100;
    const enPct = typeof posture.enforce_share === "number" ? posture.enforce_share * 100 : 0;
    const activeRules = Number(d.active_rules_count || 0);
    const byTier = (d.routing && d.routing.by_tier) || {};
    const t0Cnt = Number(byTier.T0 ?? byTier.t0 ?? 0);
    const t1Cnt = Number(byTier.T1 ?? byTier.t1 ?? 0);
    const t2Cnt = Number(byTier.T2 ?? byTier.t2 ?? 0);
    return {
      eyebrow: "실측 상세",
      screenRef: "/overview/dashboard?item=kpi:governance",
      dataSource: "/api/v1/overview/dashboard (Live 실시간)",
      primitives: ["3열 KPI", "자율성 · AI 티어 KV", "0-Nesting 목록", "바로가기"],
      title: "운영 거버넌스 · 안전 통제 현황",
      badgeTone: "tone-live",
      badgeText: `정책 위반 ${fmtNum(posture.policy_escape_count || 0)}건`,
      metaText: `관찰 ${shPct.toFixed(0)}% · 실행 ${enPct.toFixed(0)}% · 활성 규칙 ${fmtNum(activeRules)}개`,
      chatPrompt: window.FdaiParts.tx(`관찰 ${shPct.toFixed(0)}%, 실행 ${enPct.toFixed(0)}%, 활성 규칙 ${fmtNum(activeRules)}개 기준의 안전 통제 현황을 요약해줘.`, `Summarize the safety controls: ${shPct.toFixed(0)}% observe, ${enPct.toFixed(0)}% act, ${fmtNum(activeRules)} active rules.`),
      kpis: [
        { label: "관찰 모드", value: `${shPct.toFixed(0)}%`, dot: "var(--sig-live)", href: "/governance/promotion-gates" },
        { label: "실행 모드", value: `${enPct.toFixed(0)}%`, dot: "var(--sig-sre)", zero: enPct === 0, href: "/governance/promotion-gates" },
        { label: "활성 규칙", value: `${fmtNum(activeRules)}개`, dot: "var(--cs-text-soft)", href: "/governance/rules" },
      ],
      stats: [
        ["자율성 모드", `관찰 ${shPct.toFixed(0)}% · 실행 ${enPct.toFixed(0)}% (위반 ${fmtNum(posture.policy_escape_count || 0)}건)`],
        ["AI 호출 티어", `T0 ${fmtNum(t0Cnt)} · T1 ${fmtNum(t1Cnt)} · T2 ${fmtNum(t2Cnt)}`],
      ],
      sections: FALLBACK_SPECIMENS.governance.sections,
      quickAction: { label: "안전 통제 화면 열기", href: "/overview/control-assurance" },
    };
  }

  const FALLBACK_SPECIMENS = {
    resources: {
      eyebrow: "실측 상세",
      screenRef: "/overview/dashboard?item=kpi:resources",
      dataSource: "오프라인 표본",
      primitives: ["3열 KPI (통일 호버)", "상태 비중 바", "0-Nesting 목록", "비율 바", "바로가기"],
      title: "관측 중인 Azure 리소스 현황",
      badgeTone: "tone-live",
      badgeText: "수집률 100.0%",
      metaText: "Azure 리소스 735개 · 온톨로지 객체 4,208개",
      chatPrompt: "관측 중인 Azure 리소스 현황의 실패 원인과 우선 점검 대상을 요약해줘.",
      kpis: [
        { label: "정상 가동", value: "724", dot: "var(--sig-live)", href: "/overview/resources" },
        { label: "실패", value: "7", dot: "var(--sig-sec)", alert: true, targetId: "cdSecFailed" },
        { label: "중지", value: "4", dot: "var(--cs-text-soft)", targetId: "cdSecStopped" },
      ],
      bar: [
        { pct: 98.5, color: "var(--sig-live)" },
        { pct: 0.95, color: "var(--sig-sec)" },
        { pct: 0.55, color: "var(--cs-text-soft)" },
      ],
      sections: [
        {
          id: "cdSecFailed",
          title: "프로비저닝 실패",
          dot: "var(--sig-sec)",
          count: "7건",
          moreHref: "/overview/resources?status=failed",
          moreLabel: "전체 보기",
          items: [
            { icon: "/azure-icons/private-endpoint.svg", title: "pe-postgres-example", sub: "프라이빗 엔드포인트 · rg-private-access-example", href: "/overview/resources?status=failed" },
            { icon: "/azure-icons/dns-zones.svg", parent: "pe-events-example", title: "zg-servicebus", sub: "프라이빗 DNS 영역 그룹 · rg-vm-example", href: "/overview/resources?status=failed" },
          ],
          overflowLabel: "외 5건 더 보기",
          overflowHref: "/overview/resources?status=failed",
        },
        {
          id: "cdSecTopRgs",
          title: "주요 리소스 그룹",
          count: "상위 3개",
          moreHref: "/overview/resources",
          moreLabel: "리소스 맵",
          items: [
            { icon: "/azure-icons/resource-groups.svg", title: "rg-fdai-cg17-sec", sub: "전체의 8.8%", rightLabel: "65개", sharePct: 8.8, href: "/overview/resources?sub=rg-fdai-cg17-sec" },
          ],
        },
      ],
      quickAction: { label: "실패 리소스 7건 보기", href: "/overview/resources?status=failed" },
    },
    risks: {
      eyebrow: "실측 상세",
      screenRef: "/overview/dashboard?item=kpi:risks",
      dataSource: "오프라인 표본",
      primitives: ["3열 KPI", "0-Nesting 목록", "바로가기"],
      title: "감지된 운영 · 보안 리스크 현황",
      badgeTone: "tone-sre",
      badgeText: "기준선 위반 259건",
      metaText: "진행 장애 1건 · 코드 보안 200건",
      chatPrompt: "현재 감지된 운영·보안 리스크를 요약해줘.",
      kpis: [
        { label: "진행 장애", value: "1건", dot: "var(--sig-sec)", alert: true, href: "/operations/incidents" },
        { label: "규칙 위반", value: "259건", dot: "var(--sig-sre)", href: "/governance/rules" },
        { label: "코드 보안", value: "200건", dot: "var(--cs-text-soft)", href: "/operations/code-security" },
      ],
      sections: [],
      quickAction: { label: "장애 대응 화면 열기", href: "/operations/incidents" },
    },
    human: {
      eyebrow: "실측 상세",
      screenRef: "/overview/dashboard?item=kpi:human",
      dataSource: "오프라인 표본",
      primitives: ["3열 KPI", "0-Nesting 목록", "바로가기"],
      title: "담당자 확인 · 승인 대기 현황",
      badgeTone: "tone-human",
      badgeText: "승인 대기 18건",
      metaText: "누적 요청 20건 · 자동 준수 22건",
      chatPrompt: "현재 승인 대기 항목을 정리해줘.",
      kpis: [
        { label: "승인 대기", value: "18건", dot: "var(--sig-human)", href: "/operations/hil-queue" },
        { label: "누적 요청", value: "20건", dot: "var(--cs-text-soft)", href: "/operations/hil-queue" },
        { label: "자동 준수", value: "22건", dot: "var(--sig-live)", href: "/overview/control-assurance" },
      ],
      sections: [
        {
          id: "cdSecHil",
          title: "승인 대기 항목",
          dot: "var(--sig-human)",
          count: "18건",
          moreHref: "/operations/hil-queue",
          moreLabel: "대기열 열기",
          items: [
            { icon: "/azure-icons/virtual-machine.svg", title: "승인 대기열에서 실시간 요청 검토", sub: "담당자 명시적 승인 없이는 상태 변경이 실행되지 않습니다.", href: "/operations/hil-queue" },
          ],
        },
      ],
      quickAction: { label: "승인 대기열 열기", href: "/operations/hil-queue" },
    },
    governance: {
      eyebrow: "실측 상세",
      screenRef: "/overview/dashboard?item=kpi:governance",
      dataSource: "오프라인 표본",
      primitives: ["3열 KPI", "0-Nesting 목록", "바로가기"],
      title: "운영 거버넌스 · 안전 통제 현황",
      badgeTone: "tone-live",
      badgeText: "정책 위반 0건",
      metaText: "관찰 100% · 실행 0% · 활성 규칙 52개",
      chatPrompt: "현재 안전 가드 통제 현황을 요약해줘.",
      kpis: [
        { label: "관찰 모드", value: "100%", dot: "var(--sig-live)", href: "/governance/promotion-gates" },
        { label: "실행 모드", value: "0%", dot: "var(--sig-sre)", zero: true, href: "/governance/promotion-gates" },
        { label: "활성 규칙", value: "52개", dot: "var(--cs-text-soft)", href: "/governance/rules" },
      ],
      sections: [
        {
          id: "cdSecGuard",
          title: "주의 · 미측정 통제",
          dot: "var(--sig-sre)",
          count: "실측 확인",
          moreHref: "/overview/control-assurance",
          moreLabel: "전체 보기",
          items: [
            { icon: "/azure-icons/monitor.svg", title: "안전 통제 · 가드 전체 평가 확인", sub: "실제 운영 이력 기준 6대 규칙 기반 안전 가드 상태를 확인합니다.", href: "/overview/control-assurance" },
          ],
        },
      ],
      quickAction: { label: "안전 통제 화면 열기", href: "/overview/control-assurance" },
    },
  };

  function appendLog(msg) {
    const log = document.getElementById("cdEventLog");
    if (!log) return;
    const now = new Date();
    const hh = String(now.getHours()).padStart(2, "0");
    const mm = String(now.getMinutes()).padStart(2, "0");
    const ss = String(now.getSeconds()).padStart(2, "0");
    const entry = el("div", "cd-event-entry");
    entry.append(el("span", "", msg), el("span", "cd-event-time", `${hh}:${mm}:${ss}`));
    log.prepend(entry);
    while (log.children.length > 12) log.lastElementChild?.remove();
  }

  function updateMeasuredWidth() {
    const spec = document.getElementById("cdDrawerSpecimen");
    if (!spec) return;
    const w = Math.round(spec.getBoundingClientRect().width);
    const autoW = Math.round(Math.max(420, Math.min(520, window.innerWidth * 0.35)));
    const autoEl = document.getElementById("cdAutoWidthPx");
    if (autoEl) autoEl.textContent = `${window.innerWidth}px → ${autoW}px`;
    const s = document.getElementById("cdSpecMeasuredW");
    if (s) s.textContent = w > 0 ? `${w}px (뷰포트 ${window.innerWidth}px)` : `${autoW}px`;
  }

  function renderFooter(spec) {
    const foot = document.getElementById("cdSpecFoot");
    if (!foot) return;
    foot.classList.toggle("is-approval", spec.footerMode === "approval");
    if (spec.footerMode === "chat") {
      foot.classList.remove("is-approval");
      const form = el("form", "ov-dr-chat-composer");
      const inp = el("input", "ov-dr-input");
      inp.type = "text";
      inp.placeholder = "현재 화면 기준으로 운영 질문을 입력하세요...";
      inp.setAttribute("aria-label", "AI 운영 채팅 입력");
      const sendBtn = el("button", "cs-btn cs-btn-accent", "전송");
      sendBtn.type = "submit";
      form.addEventListener("submit", (ev) => {
        ev.preventDefault();
        const q = String(inp.value || "").trim();
        if (!q) return;
        const stream = document.querySelector("#cdDrawerSpecimen .ov-dr-chat-stream");
        if (stream) {
          stream.appendChild(el("div", "ov-dr-chat-user", q));
          const rep = el("div", "ov-dr-chat-agent");
          rep.append(
            el("div", "ov-dr-chat-agent-meta", "Bragi · 컴포넌트 시뮬레이션 응답"),
            el("div", "", `"${q}" 질의가 현재 화면 문맥과 함께 전달되었습니다. (실제 환경에서는 온톨로지 · 실DB 조회로 응답합니다.)`)
          );
          stream.appendChild(rep);
          stream.scrollIntoView({ behavior: "smooth", block: "end" });
        }
        inp.value = "";
        appendLog(`채팅 사이드바 전송: ${q}`);
      });
      form.append(inp, sendBtn);
      foot.replaceChildren(form);
    } else if (spec.footerMode === "approval") {
      const rejectBtn = el("button", "cs-btn cs-btn-danger-soft", "반려");
      rejectBtn.type = "button";
      rejectBtn.addEventListener("click", () => appendLog("승인 심사 [반려] 클릭됨 (사유 입력 모달 연동)"));
      const rightGrp = el("div", "ov-dr-foot-group");
      const approveBtn = el("button", "cs-btn cs-btn-accent", "승인 확정");
      approveBtn.type = "button";
      approveBtn.addEventListener("click", () => appendLog("승인 심사 [승인 확정] 클릭됨 (2단계 감사 기록)"));
      const closeBtn = el("button", "cs-btn", "닫기");
      closeBtn.type = "button";
      closeBtn.addEventListener("click", () => appendLog("하단 [닫기] 버튼 클릭됨"));
      rightGrp.append(approveBtn, closeBtn);
      foot.replaceChildren(rejectBtn, rightGrp);
    } else {
      const askBtn = el("button", "cs-btn cs-btn-accent", "이 항목 채팅으로 질문");
      askBtn.type = "button";
      askBtn.id = "cdAskChatBtn";
      askBtn.setAttribute("data-action-surface", "chat");
      askBtn.addEventListener("click", () => {
        appendLog(`채팅 질문 전달: "${(spec.chatPrompt || spec.title).slice(0, 34)}…"`);
        if (typeof window.fdaiAskChatWithContext === "function") {
          window.fdaiAskChatWithContext({ prompt: spec.chatPrompt || spec.title, title: spec.title, itemId: activeVariant, panelId: "dashboard" });
        }
      });
      const dismissBtn = el("button", "cs-btn", "닫기");
      dismissBtn.type = "button";
      dismissBtn.id = "cdDismissBtn";
      dismissBtn.setAttribute("data-action-surface", "none");
      dismissBtn.addEventListener("click", () => appendLog("하단 [닫기] 버튼 클릭됨"));
      foot.replaceChildren(askBtn, dismissBtn);
    }
  }

  function renderDrawerSpecimen(variantKey) {
    const spec = buildSpecFromLive(variantKey, liveDashSnapshot);
    activeVariant = variantKey;

    document.querySelectorAll("[data-cd-variant]").forEach((btn) => {
      const on = btn.getAttribute("data-cd-variant") === variantKey;
      btn.classList.toggle("is-active", on);
      btn.setAttribute("aria-selected", String(on));
    });

    const spPanel = document.getElementById("cdDrawerSpecimen");
    if (spPanel) spPanel.classList.toggle("is-wide", Boolean(spec.wide));
    const stageLayout = spPanel ? spPanel.closest(".cd-stage-layout") : null;
    if (stageLayout) stageLayout.classList.toggle("is-wide-specimen", Boolean(spec.wide));

    const eb = document.getElementById("cdSpecEyebrow");
    if (eb) eb.textContent = spec.eyebrow || "실측 상세";
    const pinBtn = document.getElementById("cdPinBtn");
    if (pinBtn) pinBtn.hidden = !spec.pinnable;
    const titleEl = document.getElementById("cdSpecTitle");
    if (titleEl) titleEl.textContent = spec.title;
    const metaEl = document.getElementById("cdSpecMeta");
    if (metaEl) {
      if (Array.isArray(spec.headBadges) && spec.headBadges.length) {
        const badgeNodes = spec.headBadges.map((b) => makeBadge(b.tone, b.text));
        metaEl.replaceChildren(...badgeNodes, el("span", "", spec.metaText || ""));
      } else {
        metaEl.replaceChildren(makeBadge(spec.badgeTone, spec.badgeText), el("span", "", spec.metaText));
      }
    }
    const refEl = document.getElementById("cdSpecScreenRef");
    if (refEl) refEl.textContent = spec.screenRef || "/overview/dashboard";
    const srcEl = document.getElementById("cdSpecDataSource");
    if (srcEl) srcEl.textContent = spec.dataSource || "/api/v1/overview/dashboard";
    const tagsHost = document.getElementById("cdSpecPrimTags");
    if (tagsHost) {
      tagsHost.replaceChildren(...(spec.primitives || []).map((t) => el("span", "cd-prim-tag", t)));
    }

    const factsHost = document.getElementById("cdSpecFacts");
    if (!factsHost) return;
    const rich = el("div", "ov-dr-rich");
    rich.id = "cdSpecRich";

    function buildHighlightedCodeHost(cbSpec) {
      const host = el("div", "ov-dr-code-host");
      const hl = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (hl && typeof hl.createBlock === "function") {
        const block = hl.createBlock(cbSpec.code, cbSpec.lang || "", {
          title: cbSpec.title,
          compact: true,
          wrap: true,
          copyable: true,
          lineNumbers: true,
          maxHeight: "240px",
        });
        const copyBtn = block.querySelector(".cs-code-copy");
        if (copyBtn) {
          copyBtn.addEventListener("click", () => appendLog(`코드 복사: ${cbSpec.title}`));
        }
        host.appendChild(block);
      } else {
        const box = el("div", "ov-dr-code-block");
        const head = el("div", "ov-dr-code-head");
        head.appendChild(el("span", "", cbSpec.title));
        box.append(head, el("pre", "ov-dr-code-pre", cbSpec.code));
        host.appendChild(box);
      }
      return host;
    }

    function buildFormFieldsGrid(fields) {
      const fg = el("div", "ov-dr-form-grid");
      fields.forEach((f) => {
        const wrap = el("label", `ov-dr-field${f.full ? " is-full" : ""}`);
        wrap.appendChild(el("span", "ov-dr-field-label", f.label));
        if (f.kind === "select") {
          const sel = el("select", "ov-dr-select");
          (f.options || []).forEach((opt) => {
            const o = document.createElement("option");
            o.value = opt;
            o.textContent = opt;
            if (opt === f.value) o.selected = true;
            sel.appendChild(o);
          });
          sel.addEventListener("change", () => appendLog(`설정 변경: ${f.label} → ${sel.value}`));
          wrap.appendChild(sel);
        } else {
          const inp = el("input", "ov-dr-input");
          inp.type = "text";
          inp.value = f.value || "";
          inp.addEventListener("change", () => appendLog(`값 수정: ${f.label} → ${inp.value}`));
          wrap.appendChild(inp);
        }
        fg.appendChild(wrap);
      });
      return fg;
    }

    // 0a. Optional Summary Callout Banner
    if (spec.callout) {
      const cSec = el("section", "ov-dr-section");
      cSec.appendChild(el("p", "ov-dr-callout", spec.callout));
      rich.appendChild(cSec);
    }

    // 0b. Optional 2-Column Core Meta Grid (e.g. Incident single-item detail)
    if (spec.metaGrid && Array.isArray(spec.metaGrid.items)) {
      const mSec = el("section", "ov-dr-section");
      const mHead = el("div", "ov-dr-sec-head");
      mHead.appendChild(el("span", "ov-dr-sec-title", spec.metaGrid.title || "핵심 정보"));
      if (spec.metaGrid.code) mHead.appendChild(el("span", "ov-dr-sec-code", spec.metaGrid.code));
      mSec.appendChild(mHead);
      const grid = el("div", "ov-dr-meta-grid");
      spec.metaGrid.items.forEach(([k, v, forceFull]) => {
        const isFull = forceFull === true || String(v || "").length >= 24;
        const item = el("div", `ov-dr-meta-item${isFull ? " is-full" : ""}`);
        const valEl = el("span", "ov-dr-meta-v", v);
        valEl.title = v;
        item.append(el("span", "ov-dr-meta-k", k), valEl);
        grid.appendChild(item);
      });
      mSec.appendChild(grid);
      rich.appendChild(mSec);
    }

    // 0c. Optional Top Multi-Tab Drawer (e.g. Delib 4-tab settings drawer)
    if (Array.isArray(spec.drawerTabs) && spec.drawerTabs.length) {
      const tabSec = el("section", "ov-dr-section");
      const tabBar = el("div", "ov-dr-tabs");
      tabBar.setAttribute("role", "tablist");
      const tabBody = el("div", "ov-dr-rich");
      tabBody.style.marginTop = "12px";

      const renderSubTab = (tabObj) => {
        tabBar.querySelectorAll(".ov-dr-tab").forEach((b) => {
          const on = b.getAttribute("data-subtab") === tabObj.id;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        const frag = document.createDocumentFragment();
        if (tabObj.callout) frag.appendChild(el("p", "ov-dr-callout", tabObj.callout));
        if (Array.isArray(tabObj.formFields)) frag.appendChild(buildFormFieldsGrid(tabObj.formFields));
        if (Array.isArray(tabObj.utils)) {
          const uRow = el("div", "ov-dr-util-row");
          tabObj.utils.forEach((u) => {
            const b = el("button", "ov-dr-util-btn", u.label);
            b.type = "button";
            b.addEventListener("click", () => appendLog(u.log || u.label));
            uRow.appendChild(b);
          });
          frag.appendChild(uRow);
        }
        if (Array.isArray(tabObj.stats)) {
          const kv = el("div", "ov-dr-kv");
          tabObj.stats.forEach(([k, v]) => {
            const r = el("div", "ov-dr-kv-row");
            r.append(el("span", "ov-dr-kv-k", k), el("span", "ov-dr-kv-v", v));
            kv.appendChild(r);
          });
          frag.appendChild(kv);
        }
        if (Array.isArray(tabObj.timeline)) {
          const tl = el("div", "ov-dr-timeline");
          tabObj.timeline.forEach((ev) => {
            const row = el("div", "ov-dr-tl-item");
            row.append(
              el("span", `ov-dr-tl-dot is-${ev.tone || "live"}`),
              el("div", "ov-dr-tl-body"),
              el("span", "ov-dr-tl-time", ev.time || "")
            );
            row.children[1].append(el("span", "ov-dr-tl-title", ev.title), el("span", "ov-dr-tl-sub", ev.sub || ""));
            tl.appendChild(row);
          });
          frag.appendChild(tl);
        }
        if (tabObj.codeBlock) frag.appendChild(buildHighlightedCodeHost(tabObj.codeBlock));
        tabBody.replaceChildren(frag);
      };

      spec.drawerTabs.forEach((t, idx) => {
        const b = el("button", `ov-dr-tab${idx === 0 ? " is-active" : ""}`, t.label);
        b.type = "button";
        b.setAttribute("role", "tab");
        b.setAttribute("data-subtab", t.id);
        b.setAttribute("aria-selected", String(idx === 0));
        b.addEventListener("click", () => {
          renderSubTab(t);
          appendLog(`드로어 내부 탭 전환: ${t.label}`);
        });
        tabBar.appendChild(b);
      });
      renderSubTab(spec.drawerTabs[0]);
      tabSec.append(tabBar, tabBody);
      rich.appendChild(tabSec);
    }

    // 0d. Optional Wide Advisor Recommendation + 4-State Governance Bulk Workbench
    if (spec.wideAdvisor) {
      const wa = spec.wideAdvisor;
      const actSec = el("section", "ov-dr-section");
      const uRow = el("div", "ov-dr-util-row");
      (wa.topActions || []).forEach((a) => {
        const b = el("button", "ov-dr-util-btn", a.label);
        b.type = "button";
        b.addEventListener("click", () => appendLog(a.log || a.label));
        uRow.appendChild(b);
      });
      if (wa.boundaryLabel) uRow.appendChild(el("span", "ov-dr-boundary-tag", wa.boundaryLabel));
      actSec.appendChild(uRow);
      rich.appendChild(actSec);

      // 2-column analysis cards (Summary + Norns feedback | Cost + Odin tradeoff)
      const gridSec = el("section", "ov-dr-section");
      const wGrid = el("div", "ov-dr-wide-grid");
      const leftPanel = el("div", "ov-dr-wide-panel");
      const lHead = el("div", "ov-dr-wide-panel-head");
      const docBtn = el("button", "ov-dr-util-btn", `${wa.docLabel || "공식 문서"} ↗`);
      docBtn.type = "button";
      docBtn.addEventListener("click", () => appendLog("공식 문서 새 탭 열기"));
      lHead.append(el("span", "ov-dr-wide-panel-title", wa.summaryTitle), docBtn);
      const pBody = el("p", "", wa.summaryBody);
      pBody.style.margin = "0";
      const pBen = el("p", "", `잠재 이점: ${wa.benefitText}`);
      pBen.style.margin = "0";
      const pGuide = el("p", "", `조치 가이드: ${wa.guideText}`);
      pGuide.style.margin = "0";
      const fbRow = el("div", "ov-dr-feedback-row");
      fbRow.appendChild(el("span", "", "Norns 피드백:"));
      ["유용함", "오탐 · 개선 필요"].forEach((lbl) => {
        const fb = el("button", "ov-dr-feedback-btn", lbl);
        fb.type = "button";
        fb.addEventListener("click", () => {
          fbRow.querySelectorAll(".ov-dr-feedback-btn").forEach((x) => x.classList.remove("is-active"));
          fb.classList.add("is-active");
          appendLog(`Norns 피드백 선택: ${lbl}`);
        });
        fbRow.appendChild(fb);
      });
      leftPanel.append(lHead, pBody, pBen, pGuide, fbRow);

      const rightCol = el("div", "ov-dr-wide-col");
      const costPanel = el("div", "ov-dr-wide-panel");
      const cHead = el("div", "ov-dr-wide-panel-head");
      cHead.append(el("span", "ov-dr-wide-panel-title", "비용 파급 · 절감 (Njord)"), makeBadge("tone-live", wa.costBadge));
      const cNote = el("p", "", `· ${wa.costNote}`);
      cNote.style.margin = "0";
      costPanel.append(cHead, cNote);

      const odinPanel = el("div", "ov-dr-wide-panel");
      const oHead = el("div", "ov-dr-wide-panel-head");
      oHead.append(el("span", "ov-dr-wide-panel-title", "트레이드오프 & Odin 중재"), makeBadge("tone-neutral", wa.odinBadge || "Odin"));
      const oSub = el("p", "", wa.odinHeadline);
      oSub.style.margin = "0";
      oSub.style.color = "var(--cs-text-soft)";
      const oDet = el("p", "", wa.odinDetail);
      oDet.style.margin = "0";
      oDet.style.fontWeight = "600";
      odinPanel.append(oHead, oSub, oDet);
      rightCol.append(costPanel, odinPanel);
      wGrid.append(leftPanel, rightCol);
      gridSec.appendChild(wGrid);
      rich.appendChild(gridSec);

      // 4-State Governance Tabs + Bulk Action Bar + Selectable Resource Table
      const govSec = el("section", "ov-dr-section");
      const govHead = el("div", "ov-dr-sec-head");
      govHead.append(
        el("span", "ov-dr-sec-title", "영향 리소스 (4-상태 거버넌스 · 행 클릭 시 실측 근거 + 이웃 링크)"),
        el("span", "ov-dr-sec-code", wa.actionType || "")
      );
      govSec.appendChild(govHead);

      const stateTabs = el("div", "ov-dr-tabs");
      stateTabs.setAttribute("role", "tablist");
      let activeTabId = (wa.tabs && wa.tabs[0] && wa.tabs[0].id) || "active";
      const selectedSet = new Set();

      const bulkBar = el("div", "ov-dr-bulk-bar");
      const selCntEl = el("span", "ov-dr-bulk-cnt", "선택 0개");
      const winSel = el("select", "ov-dr-select");
      ["다음 변경 창(ChangeWindow) 승인", "즉시 사전 검증만 수행", "주말 유지보수 창 예약"].forEach((wOpt) => {
        const o = document.createElement("option");
        o.value = wOpt;
        o.textContent = wOpt;
        winSel.appendChild(o);
      });
      bulkBar.append(selCntEl, winSel);
      ["사전 검증 · Fix PR 초안", "완료 표시", "14일 연기", "예외 처리"].forEach((actLbl) => {
        const ab = el("button", "ov-dr-util-btn", actLbl);
        ab.type = "button";
        ab.addEventListener("click", () => appendLog(`일괄 조치 [${actLbl}] (선택 ${selectedSet.size}건 · ${winSel.value})`));
        bulkBar.appendChild(ab);
      });

      const tblWrap = el("div", "ov-dr-table-wrap");
      const tbl = el("table", "ov-dr-table");
      const thead = document.createElement("thead");
      const hTr = document.createElement("tr");
      const thAll = document.createElement("th");
      const allChk = document.createElement("input");
      allChk.type = "checkbox";
      allChk.setAttribute("aria-label", "표시된 리소스 전체 선택");
      thAll.appendChild(allChk);
      hTr.appendChild(thAll);
      ["리소스", "상태", "RG · 리전", "이웃 링크", "조치"].forEach((hText) => {
        const th = document.createElement("th");
        th.textContent = hText;
        hTr.appendChild(th);
      });
      thead.appendChild(hTr);
      const tbody = document.createElement("tbody");
      tbl.append(thead, tbody);
      tblWrap.appendChild(tbl);

      const syncBulkCount = () => {
        selCntEl.textContent = `선택 ${selectedSet.size}개`;
      };

      const renderRows = () => {
        tbody.replaceChildren();
        const filtered = (wa.rows || []).filter((r) => r.status === activeTabId);
        allChk.checked = filtered.length > 0 && filtered.every((r) => selectedSet.has(r.name));
        if (!filtered.length) {
          const tr = document.createElement("tr");
          const td = document.createElement("td");
          td.colSpan = 6;
          td.style.textAlign = "center";
          td.style.color = "var(--cs-text-soft)";
          td.textContent = "해당 상태에 속한 리소스가 없습니다.";
          tr.appendChild(td);
          tbody.appendChild(tr);
          return;
        }
        filtered.forEach((r) => {
          const tr = document.createElement("tr");
          const tdChk = document.createElement("td");
          const chk = document.createElement("input");
          chk.type = "checkbox";
          chk.checked = selectedSet.has(r.name);
          chk.setAttribute("aria-label", `${r.name} 선택`);
          chk.addEventListener("change", () => {
            if (chk.checked) selectedSet.add(r.name);
            else selectedSet.delete(r.name);
            syncBulkCount();
          });
          tdChk.appendChild(chk);

          const tdName = document.createElement("td");
          tdName.append(el("span", "ov-dr-res-name", r.name), el("span", "ov-dr-res-sub", r.sub));

          const tdSt = document.createElement("td");
          tdSt.appendChild(makeBadge(r.status === "done" ? "tone-live" : "tone-sec", r.statusLabel));

          const tdRg = document.createElement("td");
          tdRg.textContent = r.rg;

          const tdNb = document.createElement("td");
          tdNb.appendChild(el("span", "cd-prim-tag", r.neighbors));

          const tdAct = document.createElement("td");
          const dryBtn = el("button", "ov-dr-util-btn", "사전 검증");
          dryBtn.type = "button";
          dryBtn.addEventListener("click", () => appendLog(`단건 사전 검증 실행: ${r.name} (${r.rg})`));
          tdAct.appendChild(dryBtn);

          tr.append(tdChk, tdName, tdSt, tdRg, tdNb, tdAct);
          tbody.appendChild(tr);
        });
      };

      allChk.addEventListener("change", () => {
        const filtered = (wa.rows || []).filter((r) => r.status === activeTabId);
        filtered.forEach((r) => {
          if (allChk.checked) selectedSet.add(r.name);
          else selectedSet.delete(r.name);
        });
        syncBulkCount();
        renderRows();
      });

      (wa.tabs || []).forEach((t) => {
        const tb = el("button", `ov-dr-tab${t.id === activeTabId ? " is-active" : ""}`);
        tb.type = "button";
        tb.setAttribute("role", "tab");
        tb.setAttribute("aria-selected", String(t.id === activeTabId));
        tb.append(document.createTextNode(t.label), el("span", "ov-dr-tab-cnt", String(t.count)));
        tb.addEventListener("click", () => {
          activeTabId = t.id;
          stateTabs.querySelectorAll(".ov-dr-tab").forEach((x) => {
            const on = x === tb;
            x.classList.toggle("is-active", on);
            x.setAttribute("aria-selected", String(on));
          });
          renderRows();
          appendLog(`영향 리소스 상태 탭 전환: ${t.label} (${t.count}건)`);
        });
        stateTabs.appendChild(tb);
      });
      renderRows();
      govSec.append(stateTabs, bulkBar, tblWrap);
      rich.appendChild(govSec);
    }

    // 0e. Optional Inline Form Fields (e.g. workflow-step)
    if (Array.isArray(spec.formFields) && spec.formFields.length) {
      const fSec = el("section", "ov-dr-section");
      const fHead = el("div", "ov-dr-sec-head");
      fHead.appendChild(el("span", "ov-dr-sec-title", "단계 설정"));
      fSec.append(fHead, buildFormFieldsGrid(spec.formFields));
      rich.appendChild(fSec);
    }

    // 0f. Optional Global AI Chat Stream (user neutral fill / agent transparent)
    if (Array.isArray(spec.chatThread) && spec.chatThread.length) {
      const chSec = el("section", "ov-dr-section");
      const stream = el("div", "ov-dr-chat-stream");
      spec.chatThread.forEach((msg) => {
        if (msg.role === "user") {
          stream.appendChild(el("div", "ov-dr-chat-user", msg.text));
        } else {
          const ag = el("div", "ov-dr-chat-agent");
          if (msg.agent) ag.appendChild(el("div", "ov-dr-chat-agent-meta", msg.agent));
          ag.appendChild(el("div", "", msg.text));
          if (Array.isArray(msg.routes) && msg.routes.length) {
            const rRow = el("div", "ov-dr-chat-routes");
            msg.routes.forEach((rt) => {
              const a = el("a", "chat-route-btn", rt.label);
              a.href = rt.href;
              a.setAttribute("data-action-surface", "navigate");
              a.addEventListener("click", (ev) => {
                ev.preventDefault();
                appendLog(`채팅 내 콘솔 경로 버튼 클릭: ${rt.label} (${rt.href})`);
              });
              rRow.appendChild(a);
            });
            ag.appendChild(rRow);
          }
          stream.appendChild(ag);
        }
      });
      chSec.appendChild(stream);
      rich.appendChild(chSec);
    }

    // 1. Optional Progress Bar
    if (spec.progress) {
      const pSec = el("section", "ov-dr-section");
      const pWrap = el("div", "ov-dr-progress");
      const pHead = el("div", "ov-dr-progress-head");
      pHead.append(el("span", "", spec.progress.label), el("span", "ov-dr-progress-pct", `${spec.progress.pct}% · ${spec.progress.detail || ""}`));
      const trk = el("div", "ov-dr-progress-track");
      const fill = el("span", "ov-dr-progress-fill");
      fill.style.width = `${Math.max(0, Math.min(100, spec.progress.pct))}%`;
      trk.appendChild(fill);
      pWrap.append(pHead, trk);
      pSec.appendChild(pWrap);
      rich.appendChild(pSec);
    }

    // 2. Top 3-column KPI strip + thin distribution bar (unified hover for both <a> and <button>)
    if (Array.isArray(spec.kpis) && spec.kpis.length) {
      const stripSec = el("section", "ov-dr-section ov-dr-strip-sec");
      stripSec.setAttribute("data-drawer-block", "facts");
      const grid = el("div", "ov-dr-kpi-strip");
      grid.style.gridTemplateColumns = `repeat(${spec.kpis.length}, minmax(0, 1fr))`;
      spec.kpis.forEach((k) => {
        const cell = el(k.href ? "a" : "button", "ov-dr-kpi-cell");
        if (k.href) {
          cell.href = k.href;
          cell.setAttribute("data-action-surface", "navigate");
          cell.addEventListener("click", (ev) => {
            ev.preventDefault();
            appendLog(`KPI 이동 클릭: ${k.label} (${k.href})`);
          });
        } else {
          cell.type = "button";
          cell.addEventListener("click", () => {
            document.getElementById(k.targetId)?.scrollIntoView({ behavior: "smooth", block: "start" });
            appendLog(`섹션 스크롤: ${k.label} (#${k.targetId})`);
          });
        }
        const lbl = el("span", "ov-dr-kpi-label");
        const dot = el("span", "ov-dr-sec-dot");
        dot.style.background = k.dot;
        dot.setAttribute("aria-hidden", "true");
        lbl.append(dot, document.createTextNode(k.label));
        const valCls = `ov-dr-kpi-val${k.alert ? " is-alert" : ""}${k.zero ? " is-zero" : ""}`;
        cell.append(lbl, el("strong", valCls, k.value));
        grid.appendChild(cell);
      });
      stripSec.appendChild(grid);
      if (spec.bar && spec.bar.length) {
        const bar = el("div", "ov-dr-bar ov-dr-bar-thin");
        spec.bar.forEach((seg) => {
          if (seg.pct > 0) {
            const s = document.createElement("span");
            s.style.width = `${seg.pct}%`;
            s.style.background = seg.color;
            bar.appendChild(s);
          }
        });
        stripSec.appendChild(bar);
      }
      rich.appendChild(stripSec);
    }

    // 2b. Optional Honest Empty/OK State Notice
    if (spec.stateNotice && spec.stateNotice.text) {
      const stSec = el("section", "ov-dr-section");
      stSec.appendChild(el("p", `ov-dr-loading ov-dr-state is-${spec.stateNotice.tone || "info"}`, spec.stateNotice.text));
      rich.appendChild(stSec);
    }

    // 2c. Optional Inline Utility Action Bar (copy / checklist / live check)
    if (Array.isArray(spec.utils) && spec.utils.length) {
      const uSec = el("section", "ov-dr-section");
      const uRow = el("div", "ov-dr-util-row");
      spec.utils.forEach((u) => {
        const b = el("button", "ov-dr-util-btn", u.label);
        b.type = "button";
        b.addEventListener("click", () => appendLog(u.log || `${u.label} 실행됨`));
        uRow.appendChild(b);
      });
      uSec.appendChild(uRow);
      rich.appendChild(uSec);
    }

    // 2d. Optional Inline Toggle Switches (rule activation / auto memory)
    if (Array.isArray(spec.toggles) && spec.toggles.length) {
      const tgSec = el("section", "ov-dr-section");
      const tgHead = el("div", "ov-dr-sec-head");
      tgHead.appendChild(el("span", "ov-dr-sec-title", "동작 제어"));
      tgSec.appendChild(tgHead);
      spec.toggles.forEach((tg) => {
        const row = el("div", "ov-dr-toggle-row");
        const cp = el("div", "ov-dr-toggle-copy");
        cp.append(el("span", "ov-dr-toggle-title", tg.title), el("span", "ov-dr-toggle-sub", tg.sub || ""));
        const sw = el("button", "ov-dr-switch");
        sw.type = "button";
        sw.setAttribute("role", "switch");
        sw.setAttribute("aria-checked", String(Boolean(tg.checked)));
        sw.setAttribute("aria-label", tg.title);
        if (tg.locked) sw.disabled = true;
        sw.addEventListener("click", () => {
          if (sw.disabled) return;
          const next = sw.getAttribute("aria-checked") !== "true";
          sw.setAttribute("aria-checked", String(next));
          appendLog(`토글 전환: ${tg.title} → ${next ? "활성" : "비활성"}`);
        });
        row.append(cp, sw);
        tgSec.appendChild(row);
      });
      rich.appendChild(tgSec);
    }

    // 3. Optional 6-Axis Matrix
    if (Array.isArray(spec.axes) && spec.axes.length) {
      const aSec = el("section", "ov-dr-section");
      const aHead = el("div", "ov-dr-sec-head");
      aHead.appendChild(el("span", "ov-dr-sec-title", "6축 상태 실측"));
      aSec.appendChild(aHead);
      const aGrid = el("div", "ov-dr-axes-grid");
      spec.axes.forEach((ax) => {
        const cell = el("div", "ov-dr-axis");
        const ah = el("span", "ov-dr-axis-head");
        const d = el("span", "ov-dr-sec-dot");
        d.style.background = ax.dot || "var(--sig-live)";
        ah.append(d, document.createTextNode(ax.label));
        cell.append(ah, el("span", "ov-dr-axis-val", ax.value));
        aGrid.appendChild(cell);
      });
      aSec.appendChild(aGrid);
      rich.appendChild(aSec);
    }

    // 4. Optional Key-Value Stats Rows
    if (Array.isArray(spec.stats) && spec.stats.length) {
      const kvSec = el("section", "ov-dr-section");
      const kvHead = el("div", "ov-dr-sec-head");
      kvHead.appendChild(el("span", "ov-dr-sec-title", "핵심 속성"));
      kvSec.appendChild(kvHead);
      const kvGrid = el("div", "ov-dr-stat-grid is-rows");
      spec.stats.forEach(([k, v]) => {
        const row = el("div", "ov-dr-stat");
        row.append(el("span", "ov-dr-stat-label", k), el("span", "ov-dr-stat-val", v));
        kvGrid.appendChild(row);
      });
      kvSec.appendChild(kvGrid);
      rich.appendChild(kvSec);
    }

    // 5. Optional 7 Safeguards Checklist
    if (Array.isArray(spec.guards) && spec.guards.length) {
      const gSec = el("section", "ov-dr-section");
      const gHead = el("div", "ov-dr-sec-head");
      const gt = el("span", "ov-dr-sec-title");
      gt.append(document.createTextNode("7대 안전장치 검증"), el("span", "ov-dr-sec-count", `${spec.guards.length}/${spec.guards.length}`));
      gHead.appendChild(gt);
      gSec.appendChild(gHead);
      const gList = el("div", "ov-dr-guards");
      spec.guards.forEach((g) => {
        const row = el("div", "ov-dr-guard-item");
        const left = el("span", "ov-dr-guard-left");
        const mark = el("span", `ov-dr-guard-mark is-${g.status || "pass"}`, g.status === "fail" ? "!" : "✓");
        left.append(mark, document.createTextNode(g.label));
        row.append(left, el("span", "ov-dr-guard-meta", g.meta || ""));
        gList.appendChild(row);
      });
      gSec.appendChild(gList);
      rich.appendChild(gSec);
    }

    // 6. Optional Relationship / Tag Chips
    if (spec.chips && Array.isArray(spec.chips.items) && spec.chips.items.length) {
      const cSec = el("section", "ov-dr-section");
      const cHead = el("div", "ov-dr-sec-head");
      cHead.appendChild(el("span", "ov-dr-sec-title", spec.chips.title || "관계 · 태그"));
      cSec.appendChild(cHead);
      const wrap = el("div", "ov-dr-chips");
      spec.chips.items.forEach((lbl) => {
        const btn = el("button", "ov-dr-chip", lbl);
        btn.type = "button";
        btn.addEventListener("click", () => appendLog(`관계/태그 칩 클릭: ${lbl}`));
        wrap.appendChild(btn);
      });
      cSec.appendChild(wrap);
      rich.appendChild(cSec);
    }

    // 7. Optional Vertical Timeline
    if (Array.isArray(spec.timeline) && spec.timeline.length) {
      const tSec = el("section", "ov-dr-section");
      const tHead = el("div", "ov-dr-sec-head");
      tHead.appendChild(el("span", "ov-dr-sec-title", "진행 타임라인"));
      tSec.appendChild(tHead);
      const ol = el("ol", "ov-dr-timeline");
      spec.timeline.forEach((st) => {
        const li = el("li", "ov-dr-tl-item");
        const dot = el("span", `ov-dr-tl-dot is-${st.tone || "live"}`);
        const copy = el("div", "ov-dr-tl-copy");
        copy.append(el("span", "ov-dr-tl-title", st.title), el("span", "ov-dr-tl-sub", st.sub || ""));
        li.append(dot, copy, el("span", "ov-dr-tl-time", st.time || ""));
        ol.appendChild(li);
      });
      tSec.appendChild(ol);
      rich.appendChild(tSec);
    }

    // 8. Flat 0-Nesting List Sections
    (spec.sections || []).forEach((secCfg) => {
      const sec = el("section", "ov-dr-section");
      if (secCfg.id) sec.id = secCfg.id;
      const head = el("div", "ov-dr-sec-head");
      const tWrap = el("span", "ov-dr-sec-title");
      if (secCfg.dot) {
        const d = el("span", "ov-dr-sec-dot");
        d.style.background = secCfg.dot;
        d.setAttribute("aria-hidden", "true");
        tWrap.appendChild(d);
      }
      tWrap.appendChild(document.createTextNode(secCfg.title));
      if (secCfg.count) tWrap.appendChild(el("span", "ov-dr-sec-count", secCfg.count));
      head.appendChild(tWrap);
      if (secCfg.moreHref && secCfg.moreLabel) {
        const more = el("a", "ov-dr-sec-link", secCfg.moreLabel);
        more.href = secCfg.moreHref;
        more.setAttribute("data-action-surface", "navigate");
        more.addEventListener("click", (ev) => {
          ev.preventDefault();
          appendLog(`섹션 링크 클릭: ${secCfg.title} → ${secCfg.moreLabel} (${secCfg.moreHref})`);
        });
        head.appendChild(more);
      }
      sec.appendChild(head);

      const list = el("div", "ov-dr-list");
      (secCfg.items || []).forEach((it) => {
        const a = el("a", "ov-dr-item");
        a.href = it.href || "/overview/resources";
        a.setAttribute("data-action-surface", "navigate");
        const fullName = it.parent ? `${it.parent} / ${it.title}` : it.title;
        a.addEventListener("click", (ev) => {
          ev.preventDefault();
          appendLog(`항목 선택: ${fullName}`);
        });

        const row = el("div", "ov-dr-item-row");
        const left = el("div", "ov-dr-item-left");
        const ico = el("img", "ov-dr-ico-sm");
        ico.src = it.icon || "/azure-icons/monitor.svg";
        ico.alt = "";
        ico.setAttribute("aria-hidden", "true");
        const copy = el("div", "ov-dr-item-copy");
        const ttl = el("span", "ov-dr-item-title");
        if (it.parent) {
          ttl.append(el("span", "ov-dr-item-parent", `${it.parent} / `), document.createTextNode(it.title));
        } else {
          ttl.textContent = it.title;
        }
        const sub = el("span", "ov-dr-item-sub", it.sub);
        copy.append(ttl, sub);
        left.append(ico, copy);

        const right = el("div", "ov-dr-item-right");
        if (it.rightLabel) right.appendChild(el("span", "ov-dr-item-metric", it.rightLabel));
        right.appendChild(el("span", "ov-dr-item-chev", ""));
        row.append(left, right);
        a.appendChild(row);

        if (typeof it.sharePct === "number") {
          const track = el("div", "ov-dr-share-track");
          const fill = el("span", "ov-dr-share-fill");
          fill.style.width = `${Math.max(2, Math.min(100, it.sharePct))}%`;
          track.appendChild(fill);
          a.appendChild(track);
        }
        list.appendChild(a);
      });

      if (secCfg.overflowLabel && secCfg.overflowHref) {
        const ov = el("a", "ov-dr-more-row", secCfg.overflowLabel);
        ov.href = secCfg.overflowHref;
        ov.setAttribute("data-action-surface", "navigate");
        ov.addEventListener("click", (ev) => {
          ev.preventDefault();
          appendLog(`더보기 클릭: ${secCfg.overflowLabel} (${secCfg.overflowHref})`);
        });
        list.appendChild(ov);
      }
      sec.appendChild(list);
      rich.appendChild(sec);
    });

    // 9. Optional Code / Policy Preview Block (Shared window.FdaiCodeBlock / .cs-code-block)
    if (spec.codeBlock) {
      const cbSec = el("section", "ov-dr-section");
      const cbHead = el("div", "ov-dr-sec-head");
      cbHead.appendChild(el("span", "ov-dr-sec-title", "코드 · 정책 미리보기"));
      cbSec.appendChild(cbHead);
      const host = el("div", "ov-dr-code-host");
      const hl = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (hl && typeof hl.createBlock === "function") {
        const block = hl.createBlock(spec.codeBlock.code, spec.codeBlock.lang || "", {
          title: spec.codeBlock.title,
          compact: true,
          wrap: true,
          copyable: true,
          lineNumbers: true,
          maxHeight: "240px",
        });
        const copyBtn = block.querySelector(".cs-code-copy");
        if (copyBtn) {
          copyBtn.addEventListener("click", () => {
            appendLog(`코드 복사: ${spec.codeBlock.title}`);
          });
        }
        host.appendChild(block);
      } else {
        const box = el("div", "ov-dr-code-block");
        const head = el("div", "ov-dr-code-head");
        const copyBtn = el("button", "ov-dr-code-copy", "복사");
        copyBtn.type = "button";
        copyBtn.addEventListener("click", () => {
          if (navigator.clipboard && navigator.clipboard.writeText) {
            navigator.clipboard.writeText(spec.codeBlock.code).catch(() => {});
          }
          copyBtn.textContent = "복사됨";
          window.setTimeout(() => { copyBtn.textContent = "복사"; }, 1200);
          appendLog(`코드 복사: ${spec.codeBlock.title}`);
        });
        head.append(el("span", "", spec.codeBlock.title), copyBtn);
        const pre = el("pre", "ov-dr-code-pre", spec.codeBlock.code);
        box.append(head, pre);
        host.appendChild(box);
      }
      cbSec.appendChild(host);
      rich.appendChild(cbSec);
    }

    // 10. Bottom Quick Shortcuts ("바로가기" - Primary 1 + Secondary up to 2)
    const quickList = Array.isArray(spec.quickActions) && spec.quickActions.length
      ? spec.quickActions
      : (spec.quickAction ? [{ label: spec.quickAction.label, href: spec.quickAction.href, primary: true }] : []);
    if (quickList.length) {
      const qSec = el("section", "ov-dr-section");
      qSec.setAttribute("data-drawer-block", "actions");
      const qHead = el("div", "ov-dr-sec-head");
      qHead.appendChild(el("span", "ov-dr-sec-title", "바로가기"));
      qSec.appendChild(qHead);
      const acts = el("div", "ov-dr-actions");
      quickList.forEach((qa) => {
        const qBtn = el("a", "ov-dr-action");
        qBtn.href = qa.href;
        qBtn.setAttribute("data-action-surface", "navigate");
        qBtn.appendChild(el("span", "ov-dr-action-label", qa.label));
        qBtn.addEventListener("click", (ev) => {
          ev.preventDefault();
          appendLog(`바로가기 클릭: ${qa.label} (${qa.href})`);
        });
        acts.appendChild(qBtn);
      });
      qSec.appendChild(acts);
      rich.appendChild(qSec);
    }

    // 11. Optional Collapsible Disclosure Block (<details>, e.g. 추적 참조 ID · 펼쳐서 확인)
    if (spec.disclosure) {
      const dSec = el("section", "ov-dr-section");
      const det = document.createElement("details");
      det.className = "ov-dr-disclosure";
      const sum = document.createElement("summary");
      const hintWrap = el("span", "ov-dr-disclosure-hint");
      hintWrap.appendChild(el("span", "", spec.disclosure.hint || "펼쳐서 확인"));
      sum.append(el("span", "", spec.disclosure.title || "참조 상세"), hintWrap);
      det.addEventListener("toggle", () => {
        appendLog(`접이식 상세 ${det.open ? "펼침" : "접힘"}: ${spec.disclosure.title}`);
      });
      const body = el("div", "ov-dr-disclosure-body");
      if (Array.isArray(spec.disclosure.rows) && spec.disclosure.rows.length) {
        const kv = el("div", "ov-dr-kv");
        spec.disclosure.rows.forEach(([k, v]) => {
          const r = el("div", "ov-dr-kv-row");
          r.append(el("span", "ov-dr-kv-k", k), el("span", "ov-dr-kv-v", v));
          kv.appendChild(r);
        });
        body.appendChild(kv);
      }
      if (spec.disclosure.codeBlock) {
        body.appendChild(buildHighlightedCodeHost(spec.disclosure.codeBlock));
      }
      det.append(sum, body);
      dSec.appendChild(det);
      rich.appendChild(dSec);
    }

    factsHost.replaceChildren(rich);
    renderFooter(spec);
    if (window.fdaiTip && typeof window.fdaiTip.enhance === "function") {
      window.fdaiTip.enhance(document.getElementById("cdDrawerSpecimen"));
    }
    updateMeasuredWidth();
  }

  async function hydrateLiveDashboardForSpecimen() {
    const statusEl = document.getElementById("cdLiveDataBadge");
    try {
      const resp = await fetch("/api/v1/overview/dashboard?subscription=all&window=15m", { cache: "no-store" });
      if (resp.ok) {
        const raw = await resp.json();
        const data = raw && raw.data && typeof raw.data === "object" ? raw.data : raw;
        if (data && typeof data === "object" && (Number(data.azure_resources || 0) > 0 || Number(data.observed_resources || 0) > 0)) {
          liveDashSnapshot = data;
          if (statusEl) statusEl.textContent = `실시간 실측 동기화됨 (Azure ${fmtNum(data.azure_resources)}개)`;
          renderDrawerSpecimen(activeVariant);
          appendLog(`실시간 대시보드 데이터 동기화 완료 (Azure ${fmtNum(data.azure_resources)}개)`);
          return;
        }
      }
    } catch (_e) {
      // Offline fallback
    }
    if (statusEl) statusEl.textContent = "오프라인 표본 모드";
    renderDrawerSpecimen(activeVariant);
  }

  function wireDrawerSpecimenControls() {
    const host = document.getElementById("cdDrawerSpecimen");
    if (!host || host.dataset.cdWired === "1") return;
    host.dataset.cdWired = "1";

    document.querySelectorAll("[data-cd-group]").forEach((gBtn) => {
      gBtn.addEventListener("click", () => {
        const grp = gBtn.getAttribute("data-cd-group") || "all";
        document.querySelectorAll("[data-cd-group]").forEach((b) => {
          const on = b === gBtn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        let firstVisible = null;
        document.querySelectorAll("[data-cd-variant]").forEach((vBtn) => {
          const show = grp === "all" || vBtn.getAttribute("data-cd-cat") === grp;
          vBtn.hidden = !show;
          if (show && !firstVisible) firstVisible = vBtn;
        });
        const curBtn = document.querySelector(`[data-cd-variant="${activeVariant}"]`);
        if (curBtn && curBtn.hidden && firstVisible) {
          firstVisible.click();
        }
      });
    });

    document.querySelectorAll("[data-cd-variant]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const v = btn.getAttribute("data-cd-variant") || "resources";
        renderDrawerSpecimen(v);
        appendLog(`사이드바 전환: ${btn.textContent.trim()}`);
      });
    });

    document.querySelectorAll("[data-cd-width]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const w = btn.getAttribute("data-cd-width") || "auto";
        document.querySelectorAll("[data-cd-width]").forEach((b) => b.classList.toggle("is-active", b === btn));
        if (w === "auto") {
          host.style.removeProperty("--cd-preview-w");
        } else {
          host.style.setProperty("--cd-preview-w", w);
        }
        updateMeasuredWidth();
        appendLog(`해상도 폭 프리셋: ${btn.textContent.trim()}`);
      });
    });

    document.getElementById("cdPinBtn")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget;
      const pinned = btn.getAttribute("aria-pressed") !== "true";
      btn.setAttribute("aria-pressed", String(pinned));
      btn.classList.toggle("is-pinned", pinned);
      appendLog(pinned ? "사이드바 핀 고정 활성화 (우측 도킹 유지)" : "사이드바 핀 고정 해제 (오버레이 모드)");
    });

    document.getElementById("cdCopyLinkBtn")?.addEventListener("click", () => {
      const spec = buildSpecFromLive(activeVariant, liveDashSnapshot);
      const url = `${location.origin}${spec.screenRef || "/overview/dashboard"}`;
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(url).catch(() => {});
      }
      appendLog(`링크 복사: ${url}`);
    });

    document.getElementById("cdCloseBtn")?.addEventListener("click", () => {
      appendLog("상단 닫기 버튼(X) 클릭됨 (Esc 동일)");
    });

    document.getElementById("cdOpenLiveSlideBtn")?.addEventListener("click", () => {
      const spec = buildSpecFromLive(activeVariant, liveDashSnapshot);
      const backdrop = document.getElementById("fdaiDrawerBackdrop");
      const titleEl = document.getElementById("fdaiDrawerTitle");
      const metaEl = document.getElementById("fdaiDrawerMeta");
      const bodyEl = document.getElementById("fdaiDrawerBody");
      const factsEl = document.getElementById("fdaiDrawerFacts");
      if (titleEl) titleEl.textContent = spec.title;
      if (metaEl) metaEl.replaceChildren(makeBadge(spec.badgeTone, spec.badgeText), el("span", "", spec.metaText));
      if (bodyEl) bodyEl.hidden = true;
      if (factsEl) {
        const clone = document.getElementById("cdSpecRich")?.cloneNode(true);
        if (clone) {
          clone.id = "";
          factsEl.replaceChildren(clone);
        }
      }
      if (backdrop) backdrop.hidden = false;
      appendLog(`실제 우측 슬라이드 드로어 열림 (${spec.title})`);
    });

    document.getElementById("cdClearLogBtn")?.addEventListener("click", () => {
      const log = document.getElementById("cdEventLog");
      if (log) log.replaceChildren();
    });

    window.addEventListener("resize", updateMeasuredWidth, { passive: true });
    renderDrawerSpecimen("resources");
    hydrateLiveDashboardForSpecimen();
  }

  let liveHmWired = false;
  let liveHmMode = "week";
  function renderLiveHmMatrixSpecimen() {
    const liveHmEl = document.getElementById("catLiveHmMatrix");
    if (!liveHmEl) return;
    const liveHmInfo = document.getElementById("catLiveHmCellInfo");
    const liveHmSum = document.getElementById("catLiveHmSummary");
    const LIVE_DAYS = ["11/23 월", "11/24 화", "11/25 수", "11/26 목", "11/27 금", "11/28 토", "오늘"];
    const LIVE_COL_LABELS = [
      { col: 0, text: "16:30" },
      { col: 4, text: "19:30" },
      { col: 8, text: "22:30" },
      { col: 12, text: "01:30" },
      { col: 16, text: "04:30" },
      { col: 20, text: "현재 16:00", now: true },
    ];
    liveHmEl.replaceChildren();
    const frag = document.createDocumentFragment();
    const rows = liveHmMode === "week" ? LIVE_DAYS : ["오늘 (5분)"];
    let seed = liveHmMode === "week" ? 41 : 89;

    const corner = el("span", "cat-live-hm-row-lbl", "");
    frag.appendChild(corner);
    LIVE_COL_LABELS.forEach((lbl) => {
      const sp = el("span", `cat-live-hm-col-lbl${lbl.now ? " is-now" : ""}`, lbl.text);
      sp.style.gridColumn = "span 4";
      frag.appendChild(sp);
    });

    rows.forEach((dayLbl, rIdx) => {
      const rl = el("span", `cat-live-hm-row-lbl${rIdx === rows.length - 1 ? " is-today" : ""}`, dayLbl);
      frag.appendChild(rl);
      for (let cIdx = 0; cIdx < 24; cIdx++) {
        seed = (seed * 1664525 + 1013904223) % 4294967296;
        const isPeak = cIdx >= 6 && cIdx <= 19;
        const raw = (seed % 100) / 100;
        let lv = isPeak
          ? (raw < 0.12 ? 1 : raw < 0.35 ? 2 : raw < 0.72 ? 3 : 4)
          : (raw < 0.45 ? 0 : raw < 0.75 ? 1 : 2);
        const isLastNow = rIdx === rows.length - 1 && cIdx === 23;
        if (isLastNow) lv = 0;
        const cell = document.createElement("button");
        cell.type = "button";
        cell.className = `cat-hm-cell${isLastNow ? " is-now-cell" : ""}`;
        cell.setAttribute("data-lv", String(lv));
        const hourStr = `${String((16 + cIdx) % 24).padStart(2, "0")}:00`;
        cell.setAttribute("aria-label", `${dayLbl} ${hourStr} 밀도 단계 ${lv}`);
        cell.addEventListener("click", () => {
          liveHmEl.querySelectorAll(".cat-hm-cell.is-selected").forEach((x) => x.classList.remove("is-selected"));
          cell.classList.add("is-selected");
          const total = lv === 0 ? 0 : lv * 14 + 4;
          const autoC = Math.max(0, total - lv);
          const hilC = lv >= 3 ? 2 : (lv >= 1 ? 1 : 0);
          const denyC = lv === 4 ? 1 : 0;
          if (liveHmInfo) {
            liveHmInfo.textContent = `${dayLbl} ${hourStr} (KST) · 총 ${total}건 (관측/자동 ${autoC} · 승인 ${hilC} · 차단 ${denyC})`;
          }
        });
        frag.appendChild(cell);
      }
    });
    liveHmEl.appendChild(frag);
    if (liveHmSum) {
      liveHmSum.textContent = liveHmMode === "week"
        ? "최근 7일 · 1시간 단위 (표본)"
        : "오늘 · 5분 단위 (표본)";
    }
    if (!liveHmWired) {
      liveHmWired = true;
      document.querySelectorAll("[data-cat-live-hm]").forEach((btn) => {
        btn.addEventListener("click", () => {
          liveHmMode = btn.getAttribute("data-cat-live-hm") || "week";
          document.querySelectorAll("[data-cat-live-hm]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          renderLiveHmMatrixSpecimen();
        });
      });
    }
  }

  window.fdaiInitLabsComponentPanel = function (pid) {
    if (pid === "components-drawer") {
      wireDrawerSpecimenControls();
      updateMeasuredWidth();
    }
    if (pid === "components-visuals") {
      renderLiveHmMatrixSpecimen();
    }
    const activeSec = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
    if (activeSec && window.fdaiTip && typeof window.fdaiTip.enhance === "function") {
      window.fdaiTip.enhance(activeSec);
    }
    if (activeSec && window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.enhanceAll === "function") {
      window.fdaiCodeHighlight.enhanceAll(activeSec);
    }
  };

  function initAllComponentCatalogPages() {
    wireDrawerSpecimenControls();
    renderLiveHmMatrixSpecimen();
    if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.enhanceAll === "function") {
      document.querySelectorAll('.panel-view[data-panel-id^="components-"]').forEach((sec) => {
        window.fdaiCodeHighlight.enhanceAll(sec);
      });
    }
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", initAllComponentCatalogPages);
  } else {
    initAllComponentCatalogPages();
  }
})();
