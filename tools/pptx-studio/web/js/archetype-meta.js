/** Full 37-archetype catalog synced 1:1 with src/archetypes/renderers.mjs (ARCHETYPE_MAP). */

export const ARCHETYPE_CATEGORIES = [
  { id: "all", label: "전체 (37)" },
  { id: "opening", label: "오프닝·엔딩" },
  { id: "executive", label: "임원·전략" },
  { id: "kpi", label: "KPI·데이터" },
  { id: "diagram", label: "아키텍처·도식" },
  { id: "story", label: "스토리·비교" },
  { id: "business", label: "비즈니스·일정" },
  { id: "tech", label: "기술·미디어" },
];

export const ARCHETYPE_META = {
  cover: {
    label: "표지 (Cover)",
    category: "오프닝·엔딩",
    catId: "opening",
    desc: "강렬한 브랜드 타이틀과 핵심 필로 발표를 여는 표지",
    keywords: "표지 오프닝 타이틀 시작 hero cover",
  },
  "chapter-morph": {
    label: "챕터 전환 (Morph)",
    category: "오프닝·엔딩",
    catId: "opening",
    desc: "대형 섹션 번호와 모핑 전환으로 흐름을 구분하는 챕터",
    keywords: "챕터 섹션 전환 모핑 chapter morph divider",
  },
  closing: {
    label: "클로징 (Closing)",
    category: "오프닝·엔딩",
    catId: "opening",
    desc: "핵심 요약과 다음 단계 CTA로 발표를 마무리하는 엔딩",
    keywords: "클로징 마무리 엔딩 Q&A CTA closing",
  },
  "agenda-index": {
    label: "아젠다 인덱스",
    category: "임원·전략",
    catId: "executive",
    desc: "발표 전체 목차와 섹션 번호를 명료하게 안내하는 목차",
    keywords: "목차 아젠다 순서 agenda index",
  },
  "executive-summary-3col": {
    label: "임원 요약 3열",
    category: "임원·전략",
    catId: "executive",
    desc: "핵심 결론 3가지를 균형 잡힌 3단 카드로 요약",
    keywords: "임원 요약 3단 컬럼 전략 executive summary",
  },
  "dark-statement": {
    label: "다크 임팩트 선언",
    category: "임원·전략",
    catId: "executive",
    desc: "다크 캔버스 위 단 하나의 결정적 메시지를 각인",
    keywords: "선언 임팩트 다크 핵심 메시지 statement",
  },
  "dark-paradigm-shift": {
    label: "패러다임 전환",
    category: "임원·전략",
    catId: "executive",
    desc: "기존 방식(Before)과 새로운 접근(After)의 구조적 대비",
    keywords: "전환 대비 before after 패러다임 shift",
  },
  "quadrant-matrix": {
    label: "4사분면 매트릭스",
    category: "임원·전략",
    catId: "executive",
    desc: "2축 기준 전략 포지셔닝·우선순위 4사분면 분석",
    keywords: "4사분면 매트릭스 포지셔닝 2x2 quadrant",
  },
  "comparison-table-native": {
    label: "네이티브 비교표",
    category: "임원·전략",
    catId: "executive",
    desc: "편집 가능한 OOXML 네이티브 표로 대안·기능 비교",
    keywords: "비교표 테이블 표 table comparison",
  },
  "bento-kpi": {
    label: "벤토 KPI 쇼케이스",
    category: "KPI·데이터",
    catId: "kpi",
    desc: "핵심 성과 지표와 보조 인사이트를 벤토 그리드로 배치",
    keywords: "KPI 지표 벤토 수치 성과 bento metric",
  },
  "hero-metric-focus": {
    label: "히어로 메트릭 포커스",
    category: "KPI·데이터",
    catId: "kpi",
    desc: "초대형 단일 수치와 근거 설명으로 데이터 임팩트 극대화",
    keywords: "히어로 수치 대형 지표 KPI hero metric",
  },
  "analytics-dashboard": {
    label: "애널리틱스 대시보드",
    category: "KPI·데이터",
    catId: "kpi",
    desc: "차트와 KPI 타일을 결합한 실시간 운영 현황 대시보드",
    keywords: "대시보드 차트 분석 그래프 analytics chart",
  },
  "scale-cost-native": {
    label: "규모 · 비용 분석",
    category: "KPI·데이터",
    catId: "kpi",
    desc: "트래픽·구독 확장 대비 비용 최적화 구조를 시각화",
    keywords: "비용 규모 ROI 원가 절감 scale cost",
  },
  "funnel-conversion": {
    label: "퍼널 전환 분석",
    category: "KPI·데이터",
    catId: "kpi",
    desc: "단계별 유입·전환율 흐름을 직관적 퍼널로 표현",
    keywords: "퍼널 전환 단계 깔때기 funnel conversion",
  },
  "architecture-svg": {
    label: "아키텍처 SVG 다이어그램",
    category: "아키텍처·도식",
    catId: "diagram",
    desc: "고해상도 벡터 SVG 시스템 구조도와 핵심 해설",
    keywords: "아키텍처 SVG 다이어그램 구조도 diagram",
  },
  "architecture-native": {
    label: "네이티브 아키텍처",
    category: "아키텍처·도식",
    catId: "diagram",
    desc: "PowerPoint에서 직접 편집 가능한 네이티브 도형 구조도",
    keywords: "네이티브 아키텍처 블록 구조 architecture",
  },
  "architecture-overview-native": {
    label: "아키텍처 개요",
    category: "아키텍처·도식",
    catId: "diagram",
    desc: "계층별 구성요소와 데이터 흐름을 한눈에 조망",
    keywords: "아키텍처 개요 레이어 토폴로지 overview",
  },
  "icon-matrix": {
    label: "아이콘 역량 매트릭스",
    category: "아키텍처·도식",
    catId: "diagram",
    desc: "아이콘과 핵심 역량 카드를 정돈된 매트릭스로 나열",
    keywords: "아이콘 매트릭스 기능 목록 icon matrix",
  },
  "process-chevron-flow": {
    label: "프로세스 쉐브론 흐름",
    category: "아키텍처·도식",
    catId: "diagram",
    desc: "단계별 업무·운영 파이프라인을 쉐브론 화살표로 전개",
    keywords: "프로세스 단계 흐름 워크플로 process chevron",
  },
  "layered-pyramid": {
    label: "계층 피라미드",
    category: "아키텍처·도식",
    catId: "diagram",
    desc: "기반 인프라부터 상위 가치까지 계층 구조를 피라미드화",
    keywords: "피라미드 계층 스택 레이어 pyramid",
  },
  "venn-intersection": {
    label: "벤 다이어그램 교집합",
    category: "아키텍처·도식",
    catId: "diagram",
    desc: "2~3개 핵심 영역의 시너지와 교집합 가치를 시각화",
    keywords: "벤다이어그램 교집합 시너지 venn",
  },
  "visual-story-split": {
    label: "비주얼 스토리 분할",
    category: "스토리·비교",
    catId: "story",
    desc: "좌측 내러티브와 우측 비주얼을 50:50 균형으로 구성",
    keywords: "스토리 분할 좌우 레이아웃 split visual",
  },
  "dual-visual-showcase": {
    label: "듀얼 비주얼 쇼케이스",
    category: "스토리·비교",
    catId: "story",
    desc: "두 개의 핵심 화면·도식을 나란히 비교하는 쇼케이스",
    keywords: "듀얼 비교 두화면 쇼케이스 dual showcase",
  },
  "case-study-spotlight": {
    label: "고객 사례 스포트라이트",
    category: "스토리·비교",
    catId: "story",
    desc: "과제·해결·성과 3단 구조로 고객 도입 효과를 강조",
    keywords: "고객 사례 레퍼런스 성공 case study",
  },
  "quote-editorial": {
    label: "에디토리얼 인용구",
    category: "스토리·비교",
    catId: "story",
    desc: "임원·고객의 핵심 발언을 여백미 있는 타이포로 부각",
    keywords: "인용구 명언 인터뷰 발췌 quote editorial",
  },
  "grid-4-quadrant-cards": {
    label: "4분할 카드 그리드",
    category: "스토리·비교",
    catId: "story",
    desc: "4개의 균등한 주제로 인사이트·특장점을 명쾌하게 정리",
    keywords: "4분할 카드 그리드 2x2 grid cards",
  },
  "roadmap-lanes": {
    label: "로드맵 스윔레인",
    category: "비즈니스·일정",
    catId: "business",
    desc: "트랙별·분기별 실행 계획을 스윔레인으로 조망",
    keywords: "로드맵 스윔레인 분기 계획 roadmap lanes",
  },
  "milestone-timeline": {
    label: "마일스톤 타임라인",
    category: "비즈니스·일정",
    catId: "business",
    desc: "시간 축을 따라 주요 이정표와 목표 시점을 배치",
    keywords: "타임라인 마일스톤 연혁 일정 timeline",
  },
  "gantt-schedule": {
    label: "간트 일정표",
    category: "비즈니스·일정",
    catId: "business",
    desc: "프로젝트 작업 기간과 의존 일정을 간트 막대로 표시",
    keywords: "간트 일정 WBS 프로젝트 gantt schedule",
  },
  "pricing-tiers": {
    label: "요금제 · 플랜 티어",
    category: "비즈니스·일정",
    catId: "business",
    desc: "등급별 제공 범위와 추천 플랜을 직관적으로 비교",
    keywords: "요금제 가격 티어 플랜 pricing tiers",
  },
  "team-profiles": {
    label: "팀 · 조직 프로필",
    category: "비즈니스·일정",
    catId: "business",
    desc: "핵심 리더십·담당자 역할과 전문성을 카드로 소개",
    keywords: "팀 프로필 구성원 담당자 team profiles",
  },
  "faq-grid": {
    label: "FAQ 질문·답변 그리드",
    category: "비즈니스·일정",
    catId: "business",
    desc: "예상 질의응답을 명확한 Q&A 카드 그리드로 사전 해소",
    keywords: "FAQ 질문 답변 Q&A 예상질문",
  },
  "ui-showcase": {
    label: "UI 라이브 쇼케이스",
    category: "기술·미디어",
    catId: "tech",
    desc: "실제 제품·콘솔 스크린샷과 핵심 콜아웃을 배치",
    keywords: "UI 화면 캡처 데모 스크린샷 showcase",
  },
  "device-mockup-gallery": {
    label: "디바이스 목업 갤러리",
    category: "기술·미디어",
    catId: "tech",
    desc: "데스크톱·모바일 멀티 디바이스 화면을 깔끔하게 진열",
    keywords: "목업 디바이스 갤러리 모바일 웹 mockup",
  },
  "code-walkthrough": {
    label: "코드 워크스루",
    category: "기술·미디어",
    catId: "tech",
    desc: "코드 스니펫과 단계별 기술 해설을 나란히 제시",
    keywords: "코드 소스 API 스니펫 기술 code walkthrough",
  },
  "full-bleed-photo-overlay": {
    label: "풀블리드 사진 오버레이",
    category: "기술·미디어",
    catId: "tech",
    desc: "전체 배경 이미지 위 고대비 타이포그래피 오버레이",
    keywords: "풀블리드 사진 배경 이미지 photo overlay",
  },
  "freeform-blank": {
    label: "자유 캔버스 (Blank)",
    category: "기술·미디어",
    catId: "tech",
    desc: "차트·표·도형·이미지를 자유롭게 배치하는 빈 슬라이드",
    keywords: "빈 슬라이드 자유 캔버스 커스텀 blank freeform",
  },
};

export const ARCHETYPE_KEYS = Object.keys(ARCHETYPE_META);

export function getArchetypeInfo(key) {
  return (
    ARCHETYPE_META[key] ?? {
      label: key || "기본 레이아웃",
      category: "기타",
      catId: "all",
      desc: "사용자 정의 레이아웃",
      keywords: String(key || ""),
    }
  );
}

export function searchArchetypes(query = "", categoryId = "all") {
  const q = String(query ?? "").trim().toLowerCase();
  return ARCHETYPE_KEYS.filter((key) => {
    const meta = ARCHETYPE_META[key];
    if (categoryId && categoryId !== "all" && meta.catId !== categoryId) return false;
    if (!q) return true;
    const hay = `${key} ${meta.label} ${meta.category} ${meta.desc} ${meta.keywords}`.toLowerCase();
    return hay.includes(q);
  });
}

export function renderArchetypeSvg(key) {
  const darkBg =
    key === "cover" ||
    key === "dark-statement" ||
    key === "dark-paradigm-shift" ||
    key === "closing" ||
    key === "full-bleed-photo-overlay";
  const bg = darkBg ? "#111827" : "#f8fafc";
  const card = darkBg ? "#1f2937" : "#ffffff";
  const stroke = darkBg ? "#374151" : "#cbd5e1";
  const ink = darkBg ? "#f3f4f6" : "#0f172a";
  const muted = darkBg ? "#9ca3af" : "#94a3b8";
  const accent = "#2563eb";

  let inner = "";
  if (key === "cover" || key === "closing") {
    inner = `<rect x="8" y="12" width="18" height="3.5" rx="1.5" fill="${accent}"/>
      <rect x="8" y="19" width="44" height="5.5" rx="1.5" fill="${ink}"/>
      <rect x="8" y="27" width="32" height="3.5" rx="1" fill="${muted}"/>
      <rect x="8" y="34" width="14" height="4" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.8"/>`;
  } else if (key === "chapter-morph" || key === "dark-statement" || key === "quote-editorial") {
    inner = `<rect x="16" y="13" width="12" height="4" rx="1" fill="${accent}"/>
      <rect x="16" y="20" width="48" height="5" rx="1.5" fill="${ink}"/>
      <rect x="16" y="28" width="36" height="3.5" rx="1" fill="${muted}"/>`;
  } else if (key === "bento-kpi" || key === "analytics-dashboard" || key === "scale-cost-native") {
    inner = `<rect x="6" y="6" width="30" height="4" rx="1" fill="${ink}"/>
      <rect x="6" y="13" width="21" height="14" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="29.5" y="13" width="21" height="14" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="53" y="13" width="21" height="14" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="6" y="30" width="68" height="10" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="10" y="17" width="10" height="4" rx="1" fill="${accent}"/>`;
  } else if (key === "hero-metric-focus") {
    inner = `<rect x="8" y="8" width="28" height="3.5" rx="1" fill="${muted}"/>
      <rect x="8" y="16" width="32" height="14" rx="2" fill="${accent}"/>
      <rect x="44" y="16" width="28" height="14" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="8" y="34" width="64" height="5" rx="1.5" fill="${card}" stroke="${stroke}" stroke-width="0.8"/>`;
  } else if (key === "comparison-table-native" || key === "agenda-index") {
    inner = `<rect x="6" y="6" width="30" height="4" rx="1" fill="${ink}"/>
      <rect x="6" y="13" width="68" height="6" rx="1.5" fill="${accent}"/>
      <rect x="6" y="21" width="68" height="5" rx="1" fill="${card}" stroke="${stroke}" stroke-width="0.8"/>
      <rect x="6" y="28" width="68" height="5" rx="1" fill="${card}" stroke="${stroke}" stroke-width="0.8"/>
      <rect x="6" y="35" width="68" height="5" rx="1" fill="${card}" stroke="${stroke}" stroke-width="0.8"/>`;
  } else if (key === "executive-summary-3col" || key === "pricing-tiers" || key === "team-profiles") {
    inner = `<rect x="6" y="6" width="32" height="4" rx="1" fill="${ink}"/>
      <rect x="6" y="13" width="21" height="27" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="29.5" y="13" width="21" height="27" rx="2" fill="${card}" stroke="${accent}" stroke-width="1"/>
      <rect x="53" y="13" width="21" height="27" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>`;
  } else if (key === "quadrant-matrix" || key === "grid-4-quadrant-cards" || key === "faq-grid" || key === "icon-matrix") {
    inner = `<rect x="6" y="6" width="30" height="4" rx="1" fill="${ink}"/>
      <rect x="6" y="13" width="32" height="12.5" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="42" y="13" width="32" height="12.5" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="6" y="27.5" width="32" height="12.5" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="42" y="27.5" width="32" height="12.5" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>`;
  } else if (key === "roadmap-lanes" || key === "gantt-schedule" || key === "milestone-timeline") {
    inner = `<rect x="6" y="6" width="30" height="4" rx="1" fill="${ink}"/>
      <rect x="6" y="14" width="28" height="6" rx="1.5" fill="${accent}"/>
      <rect x="22" y="23" width="32" height="6" rx="1.5" fill="${muted}"/>
      <rect x="40" y="32" width="34" height="6" rx="1.5" fill="${accent}"/>`;
  } else if (key === "funnel-conversion" || key === "layered-pyramid") {
    inner = `<rect x="14" y="11" width="52" height="6" rx="1.5" fill="${accent}"/>
      <rect x="21" y="20" width="38" height="6" rx="1.5" fill="${muted}"/>
      <rect x="28" y="29" width="24" height="6" rx="1.5" fill="${ink}"/>`;
  } else if (key === "venn-intersection") {
    inner = `<circle cx="33" cy="24" r="12" fill="none" stroke="${accent}" stroke-width="1.6"/>
      <circle cx="47" cy="24" r="12" fill="none" stroke="${muted}" stroke-width="1.6"/>`;
  } else if (key === "process-chevron-flow") {
    inner = `<rect x="6" y="17" width="19" height="14" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="30.5" y="17" width="19" height="14" rx="2" fill="${card}" stroke="${accent}" stroke-width="1"/>
      <rect x="55" y="17" width="19" height="14" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>`;
  } else if (key === "architecture-svg" || key === "architecture-native" || key === "architecture-overview-native") {
    inner = `<rect x="6" y="6" width="30" height="4" rx="1" fill="${ink}"/>
      <rect x="6" y="13" width="44" height="27" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="12" y="18" width="13" height="7" rx="1" fill="${accent}"/>
      <rect x="31" y="18" width="13" height="7" rx="1" fill="${muted}"/>
      <rect x="21" y="29" width="15" height="7" rx="1" fill="${stroke}"/>
      <rect x="54" y="13" width="20" height="27" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>`;
  } else if (key === "freeform-blank") {
    inner = `<rect x="8" y="8" width="64" height="29" rx="2" fill="${card}" stroke="${stroke}" stroke-dasharray="3 2" stroke-width="1"/>`;
  } else {
    inner = `<rect x="6" y="6" width="30" height="4" rx="1" fill="${ink}"/>
      <rect x="6" y="13" width="32" height="27" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="42" y="13" width="32" height="27" rx="2" fill="${card}" stroke="${stroke}" stroke-width="0.9"/>
      <rect x="10" y="18" width="18" height="3.5" rx="1" fill="${accent}"/>`;
  }

  return `<svg viewBox="0 0 80 45" width="100%" height="100%" aria-hidden="true">
    <rect width="80" height="45" rx="3" fill="${bg}"/>
    ${inner}
  </svg>`;
}
