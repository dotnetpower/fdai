/** Metadata and mini-wireframe icons for all 12 Keynote slide archetypes. */

export const ARCHETYPE_META = {
  cover: {
    label: "표지",
    en: "Cover",
    category: "오프닝",
    desc: "임원 발표용 풀블리드 히어로 표지",
    wireframe: `<rect x="4" y="10" width="18" height="3" rx="1" fill="currentColor"/><rect x="4" y="15" width="13" height="2" rx="1" fill="currentColor" opacity="0.5"/><circle cx="30" cy="14" r="6" fill="currentColor" opacity="0.22"/>`,
  },
  "dark-statement": {
    label: "다크 스테이트먼트",
    en: "Dark Statement",
    category: "내러티브",
    desc: "핵심 메시지와 3개 필러를 강조하는 다크 장표",
    wireframe: `<rect x="4" y="4" width="24" height="3" rx="1" fill="currentColor"/><rect x="4" y="10" width="32" height="6" rx="1.5" fill="currentColor" opacity="0.25"/><rect x="4" y="18" width="10" height="4" rx="1" fill="currentColor" opacity="0.45"/><rect x="15" y="18" width="10" height="4" rx="1" fill="currentColor" opacity="0.45"/><rect x="26" y="18" width="10" height="4" rx="1" fill="currentColor" opacity="0.45"/>`,
  },
  "dual-visual-showcase": {
    label: "듀얼 비주얼 비교",
    en: "Dual Visual",
    category: "비교",
    desc: "좌·우 2열 카드 + 도식화로 두 축을 대비",
    wireframe: `<rect x="4" y="3" width="20" height="2.5" rx="1" fill="currentColor"/><rect x="4" y="8" width="15" height="14" rx="1.5" fill="currentColor" opacity="0.25"/><rect x="21" y="8" width="15" height="14" rx="1.5" fill="currentColor" opacity="0.45"/>`,
  },
  "dark-paradigm-shift": {
    label: "패러다임 전환",
    en: "Paradigm Shift",
    category: "비교",
    desc: "Before / After 전환 대비를 강렬하게 제시",
    wireframe: `<rect x="4" y="3" width="22" height="2.5" rx="1" fill="currentColor"/><rect x="4" y="8" width="13" height="13" rx="1.5" fill="currentColor" opacity="0.2"/><path d="M18.5 14.5h3" stroke="currentColor" stroke-width="1.5"/><rect x="23" y="8" width="13" height="13" rx="1.5" fill="currentColor" opacity="0.5"/>`,
  },
  "visual-story-split": {
    label: "비주얼 스토리 분할",
    en: "Story Split",
    category: "내러티브",
    desc: "좌측 텍스트 인사이트 + 우측 히어로 시각물",
    wireframe: `<rect x="4" y="4" width="13" height="3" rx="1" fill="currentColor"/><rect x="4" y="9" width="12" height="2" rx="1" fill="currentColor" opacity="0.45"/><rect x="4" y="13" width="11" height="2" rx="1" fill="currentColor" opacity="0.45"/><rect x="20" y="4" width="16" height="17" rx="2" fill="currentColor" opacity="0.28"/>`,
  },
  "ui-showcase": {
    label: "제품 UI 쇼케이스",
    en: "UI Showcase",
    category: "제품",
    desc: "콘솔 라이브 캡처 화면 + 핵심 포인트",
    wireframe: `<rect x="4" y="3" width="18" height="2.5" rx="1" fill="currentColor"/><rect x="4" y="8" width="11" height="14" rx="1.5" fill="currentColor" opacity="0.2"/><rect x="17" y="8" width="19" height="14" rx="1.5" fill="currentColor" opacity="0.42"/>`,
  },
  "roadmap-lanes": {
    label: "로드맵 레인",
    en: "Roadmap Lanes",
    category: "실행",
    desc: "4단계 PoC/도입 여정 하이브리드 레인",
    wireframe: `<rect x="4" y="4" width="32" height="3" rx="1" fill="currentColor" opacity="0.25"/><rect x="4" y="8.5" width="10" height="5" rx="1" fill="currentColor" opacity="0.4"/><rect x="15" y="8.5" width="10" height="5" rx="1" fill="currentColor" opacity="0.4"/><rect x="26" y="8.5" width="10" height="5" rx="1" fill="currentColor" opacity="0.4"/><rect x="4" y="15" width="32" height="3" rx="1" fill="currentColor" opacity="0.55"/><rect x="4" y="19" width="32" height="3" rx="1" fill="currentColor" opacity="0.55"/>`,
  },
  "bento-kpi": {
    label: "Bento KPI",
    en: "Bento KPI",
    category: "지표",
    desc: "핵심 수치와 인사이트를 벤토 카드로 정돈",
    wireframe: `<rect x="4" y="3" width="18" height="2.5" rx="1" fill="currentColor"/><rect x="4" y="8" width="10" height="14" rx="1.5" fill="currentColor" opacity="0.45"/><rect x="15" y="8" width="10" height="14" rx="1.5" fill="currentColor" opacity="0.28"/><rect x="26" y="8" width="10" height="14" rx="1.5" fill="currentColor" opacity="0.28"/>`,
  },
  "chapter-morph": {
    label: "챕터 모프",
    en: "Chapter Morph",
    category: "전환",
    desc: "섹션 전환용 미니멀 모프 브리지 장표",
    wireframe: `<rect x="11" y="7" width="18" height="3" rx="1.5" fill="currentColor" opacity="0.45"/><rect x="8" y="12" width="24" height="3.5" rx="1" fill="currentColor"/><rect x="13" y="17.5" width="14" height="2" rx="1" fill="currentColor" opacity="0.35"/>`,
  },
  "architecture-svg": {
    label: "아키텍처 SVG",
    en: "Architecture",
    category: "구조",
    desc: "고해상도 벡터 다이어그램과 3단 요약",
    wireframe: `<rect x="4" y="3" width="20" height="2.5" rx="1" fill="currentColor"/><rect x="4" y="7.5" width="32" height="10" rx="1.5" fill="currentColor" opacity="0.3"/><rect x="4" y="19" width="10" height="3" rx="1" fill="currentColor" opacity="0.45"/><rect x="15" y="19" width="10" height="3" rx="1" fill="currentColor" opacity="0.45"/><rect x="26" y="19" width="10" height="3" rx="1" fill="currentColor" opacity="0.45"/>`,
  },
  "icon-matrix": {
    label: "아이콘 매트릭스",
    en: "Icon Matrix",
    category: "목록",
    desc: "다수 구성 요소·연동 에코시스템 그리드",
    wireframe: `<rect x="4" y="7" width="7" height="6" rx="1" fill="currentColor" opacity="0.35"/><rect x="12.5" y="7" width="7" height="6" rx="1" fill="currentColor" opacity="0.35"/><rect x="21" y="7" width="7" height="6" rx="1" fill="currentColor" opacity="0.35"/><rect x="29.5" y="7" width="7" height="6" rx="1" fill="currentColor" opacity="0.35"/><rect x="4" y="15" width="7" height="6" rx="1" fill="currentColor" opacity="0.22"/><rect x="12.5" y="15" width="7" height="6" rx="1" fill="currentColor" opacity="0.22"/><rect x="21" y="15" width="7" height="6" rx="1" fill="currentColor" opacity="0.22"/><rect x="29.5" y="15" width="7" height="6" rx="1" fill="currentColor" opacity="0.22"/>`,
  },
  closing: {
    label: "클로징 (Thank you)",
    en: "Closing",
    category: "마무리",
    desc: "템플릿 아트워크 기반 엔딩 슬라이드",
    wireframe: `<rect x="5" y="6" width="16" height="3.5" rx="1" fill="currentColor"/><path d="M24 22L36 10V22Z" fill="currentColor" opacity="0.32"/>`,
  },
  "agenda-index": { label: "아젠다 목차", en: "Agenda Index", category: "오프닝", desc: "번호 매김 목차 + 현재 섹션 자동 하이라이트", wireframe: `<rect x="4" y="4" width="16" height="2.5" rx="1" fill="currentColor"/><rect x="4" y="9" width="32" height="3.5" rx="1" fill="currentColor" opacity="0.5"/><rect x="4" y="14" width="32" height="3.5" rx="1" fill="currentColor" opacity="0.22"/><rect x="4" y="19" width="32" height="3.5" rx="1" fill="currentColor" opacity="0.22"/>` },
  "executive-summary-3col": { label: "임원 요약 3단", en: "Executive Summary", category: "내러티브", desc: "상단 BLUF + 3단 기둥 + 하단 의사결정 Ask 바", wireframe: `<rect x="4" y="4" width="32" height="4" rx="1" fill="currentColor" opacity="0.35"/><rect x="4" y="10" width="10" height="8" rx="1" fill="currentColor" opacity="0.25"/><rect x="15" y="10" width="10" height="8" rx="1" fill="currentColor" opacity="0.25"/><rect x="26" y="10" width="10" height="8" rx="1" fill="currentColor" opacity="0.25"/><rect x="4" y="20" width="32" height="3" rx="1" fill="currentColor" opacity="0.6"/>` },
  "comparison-table-native": { label: "네이티브 비교표", en: "Comparison Table", category: "비교", desc: "PPT 편집 가능 네이티브 비교 매트릭스", wireframe: `<rect x="4" y="4" width="32" height="3.5" rx="1" fill="currentColor" opacity="0.6"/><rect x="4" y="9" width="32" height="3.5" rx="0.5" fill="currentColor" opacity="0.2"/><rect x="4" y="14" width="32" height="3.5" rx="0.5" fill="currentColor" opacity="0.32"/><rect x="4" y="19" width="32" height="3.5" rx="0.5" fill="currentColor" opacity="0.2"/>` },
  "quadrant-matrix": { label: "2x2 사분면 맵", en: "Quadrant Matrix", category: "비교", desc: "포지셔닝·우선순위 2x2 사분면 차트", wireframe: `<rect x="5" y="4" width="14" height="9" rx="1" fill="currentColor" opacity="0.2"/><rect x="21" y="4" width="14" height="9" rx="1" fill="currentColor" opacity="0.4"/><rect x="5" y="14.5" width="14" height="9" rx="1" fill="currentColor" opacity="0.18"/><rect x="21" y="14.5" width="14" height="9" rx="1" fill="currentColor" opacity="0.28"/>` },
  "process-chevron-flow": { label: "셰브론 프로세스", en: "Chevron Flow", category: "실행", desc: "3~6단계 셰브론 스텝 플로우 + 산출물 카드", wireframe: `<polygon points="4,5 12,5 14,8.5 12,12 4,12" fill="currentColor" opacity="0.45"/><polygon points="15,5 23,5 25,8.5 23,12 15,12" fill="currentColor" opacity="0.45"/><polygon points="26,5 34,5 36,8.5 34,12 26,12" fill="currentColor" opacity="0.7"/><rect x="4" y="14" width="10" height="8" rx="1" fill="currentColor" opacity="0.2"/><rect x="15" y="14" width="10" height="8" rx="1" fill="currentColor" opacity="0.2"/><rect x="26" y="14" width="10" height="8" rx="1" fill="currentColor" opacity="0.2"/>` },
  "milestone-timeline": { label: "마일스톤 타임라인", en: "Milestone Timeline", category: "실행", desc: "연도·분기별 마일스톤 타임라인 + 상태 마커", wireframe: `<line x1="4" y1="13" x2="36" y2="13" stroke="currentColor" stroke-width="1.5"/><circle cx="10" cy="13" r="2.2" fill="currentColor"/><circle cx="20" cy="13" r="2.2" fill="currentColor"/><circle cx="30" cy="13" r="2.2" fill="currentColor"/><rect x="6" y="5" width="8" height="5" rx="1" fill="currentColor" opacity="0.28"/><rect x="16" y="16" width="8" height="5" rx="1" fill="currentColor" opacity="0.28"/><rect x="26" y="5" width="8" height="5" rx="1" fill="currentColor" opacity="0.28"/>` },
  "case-study-spotlight": { label: "케이스 스터디", en: "Case Study", category: "내러티브", desc: "고객 프로필 + 과제→해결→성과 3단 스포트라이트", wireframe: `<rect x="4" y="4" width="32" height="3.5" rx="1" fill="currentColor" opacity="0.25"/><rect x="4" y="9.5" width="10" height="12" rx="1" fill="currentColor" opacity="0.22"/><rect x="15" y="9.5" width="10" height="12" rx="1" fill="currentColor" opacity="0.3"/><rect x="26" y="9.5" width="10" height="12" rx="1" fill="currentColor" opacity="0.55"/>` },
  "quote-editorial": { label: "에디토리얼 인용", en: "Editorial Quote", category: "내러티브", desc: "대형 세리프 인용문 + 발화자 프로필", wireframe: `<rect x="6" y="6" width="28" height="3" rx="1" fill="currentColor"/><rect x="6" y="11" width="22" height="3" rx="1" fill="currentColor" opacity="0.7"/><rect x="6" y="17" width="14" height="4" rx="1" fill="currentColor" opacity="0.25"/>` },
  "hero-metric-focus": { label: "히어로 핵심 수치", en: "Hero Metric", category: "지표", desc: "초대형 핵심 KPI + 트렌드 스파크라인 차트", wireframe: `<rect x="4" y="7" width="15" height="6" rx="1" fill="currentColor"/><rect x="4" y="15" width="14" height="2.5" rx="1" fill="currentColor" opacity="0.4"/><polyline points="22,19 26,15 30,16 36,8" stroke="currentColor" stroke-width="1.8" fill="none"/>` },
  "funnel-conversion": { label: "전환 퍼널", en: "Conversion Funnel", category: "지표", desc: "4~5단 전환 퍼널 + 단계별 전환율 강조", wireframe: `<rect x="4" y="5" width="22" height="3.5" rx="1" fill="currentColor" opacity="0.65"/><rect x="6.5" y="10" width="17" height="3.5" rx="1" fill="currentColor" opacity="0.5"/><rect x="9" y="15" width="12" height="3.5" rx="1" fill="currentColor" opacity="0.38"/><rect x="11" y="20" width="8" height="3" rx="1" fill="currentColor" opacity="0.3"/>` },
  "layered-pyramid": { label: "계층 피라미드", en: "Layered Pyramid", category: "구조", desc: "전략-플랫폼-인프라 계층 피라미드 모델", wireframe: `<rect x="12" y="5" width="8" height="4" rx="1" fill="currentColor" opacity="0.65"/><rect x="9" y="10.5" width="14" height="4" rx="1" fill="currentColor" opacity="0.48"/><rect x="6" y="16" width="20" height="4.5" rx="1" fill="currentColor" opacity="0.32"/>` },
  "venn-intersection": { label: "벤 다이어그램", en: "Venn Diagram", category: "구조", desc: "2원·3원 네이티브 교집합 벤 다이어그램", wireframe: `<circle cx="16" cy="13" r="7" fill="currentColor" opacity="0.28"/><circle cx="24" cy="13" r="7" fill="currentColor" opacity="0.28"/>` },
  "grid-4-quadrant-cards": { label: "4블록 카드 그리드", en: "4-Block Cards", category: "비교", desc: "SWOT·리스크-완화책 2x2 균형 4블록 카드", wireframe: `<rect x="4" y="5" width="15" height="8" rx="1.5" fill="currentColor" opacity="0.3"/><rect x="21" y="5" width="15" height="8" rx="1.5" fill="currentColor" opacity="0.3"/><rect x="4" y="15" width="15" height="8" rx="1.5" fill="currentColor" opacity="0.3"/><rect x="21" y="15" width="15" height="8" rx="1.5" fill="currentColor" opacity="0.3"/>` },
  "team-profiles": { label: "팀 프로필 그리드", en: "Team Profiles", category: "목록", desc: "3~6인 아바타·역할·전문 영역 카드", wireframe: `<circle cx="9" cy="10" r="3" fill="currentColor" opacity="0.45"/><circle cx="20" cy="10" r="3" fill="currentColor" opacity="0.45"/><circle cx="31" cy="10" r="3" fill="currentColor" opacity="0.45"/><rect x="5" y="15" width="8" height="5" rx="1" fill="currentColor" opacity="0.2"/><rect x="16" y="15" width="8" height="5" rx="1" fill="currentColor" opacity="0.2"/><rect x="27" y="15" width="8" height="5" rx="1" fill="currentColor" opacity="0.2"/>` },
  "pricing-tiers": { label: "요금제 티어", en: "Pricing Tiers", category: "비교", desc: "3~4개 플랜 비교(추천 티어 강조 + CTA)", wireframe: `<rect x="4" y="5" width="10" height="17" rx="1.5" fill="currentColor" opacity="0.22"/><rect x="15" y="4" width="10" height="18" rx="1.5" fill="currentColor" opacity="0.5"/><rect x="26" y="5" width="10" height="17" rx="1.5" fill="currentColor" opacity="0.22"/>` },
  "gantt-schedule": { label: "간트 일정표", en: "Gantt Schedule", category: "실행", desc: "워크스트림별 간트 바 + 마일스톤 다이아몬드", wireframe: `<rect x="10" y="6" width="12" height="3" rx="1" fill="currentColor" opacity="0.55"/><rect x="15" y="11" width="14" height="3" rx="1" fill="currentColor" opacity="0.45"/><rect x="22" y="16" width="12" height="3" rx="1" fill="currentColor" opacity="0.65"/>` },
  "analytics-dashboard": { label: "분석 대시보드", en: "Analytics Dashboard", category: "지표", desc: "상단 KPI 스트립 + 2~4개 네이티브 차트", wireframe: `<rect x="4" y="4" width="10" height="4" rx="1" fill="currentColor" opacity="0.35"/><rect x="15" y="4" width="10" height="4" rx="1" fill="currentColor" opacity="0.35"/><rect x="26" y="4" width="10" height="4" rx="1" fill="currentColor" opacity="0.35"/><rect x="4" y="10" width="15" height="12" rx="1.5" fill="currentColor" opacity="0.25"/><rect x="21" y="10" width="15" height="12" rx="1.5" fill="currentColor" opacity="0.4"/>` },
  "code-walkthrough": { label: "코드 워크스루", en: "Code Walkthrough", category: "제품", desc: "좌측 코드 하이라이트 + 우측 설명 콜아웃", wireframe: `<rect x="4" y="5" width="19" height="16" rx="1.5" fill="currentColor" opacity="0.55"/><rect x="25" y="5" width="11" height="7" rx="1" fill="currentColor" opacity="0.25"/><rect x="25" y="14" width="11" height="7" rx="1" fill="currentColor" opacity="0.25"/>` },
  "device-mockup-gallery": { label: "디바이스 목업", en: "Device Gallery", category: "제품", desc: "노트북·태블릿·모바일 프레임 스크린샷 배치", wireframe: `<rect x="4" y="6" width="17" height="13" rx="1.5" fill="currentColor" opacity="0.4"/><rect x="23" y="8" width="7" height="11" rx="1" fill="currentColor" opacity="0.3"/><rect x="32" y="10" width="4" height="9" rx="1" fill="currentColor" opacity="0.25"/>` },
  "full-bleed-photo-overlay": { label: "풀블리드 포토", en: "Photo Overlay", category: "오프닝", desc: "고해상도 배경 + 가독성 스크림 + 플로팅 카드", wireframe: `<rect x="2" y="2" width="36" height="21" rx="1" fill="currentColor" opacity="0.2"/><rect x="5" y="7" width="18" height="11" rx="1.5" fill="currentColor" opacity="0.6"/>` },
  "faq-grid": { label: "FAQ 2단 그리드", en: "FAQ Grid", category: "목록", desc: "예상 질문-답변 4~6쌍 2단 FAQ 카드", wireframe: `<rect x="4" y="5" width="15" height="7.5" rx="1" fill="currentColor" opacity="0.25"/><rect x="21" y="5" width="15" height="7.5" rx="1" fill="currentColor" opacity="0.25"/><rect x="4" y="14.5" width="15" height="7.5" rx="1" fill="currentColor" opacity="0.25"/><rect x="21" y="14.5" width="15" height="7.5" rx="1" fill="currentColor" opacity="0.25"/>` },
  "freeform-blank": { label: "자유 캔버스", en: "Freeform Blank", category: "기타", desc: "슬롯 제약 없는 자유 배치 캔버스", wireframe: `<rect x="4" y="4" width="32" height="17" rx="1.5" stroke="currentColor" stroke-dasharray="2 2" fill="none" opacity="0.5"/>` },
};

export const ARCHETYPE_KEYS = Object.keys(ARCHETYPE_META);

export function getArchetypeInfo(key) {
  return ARCHETYPE_META[key] ?? {
    label: key || "커스텀",
    en: key || "Custom",
    category: "기타",
    desc: "슬라이드 레이아웃",
    wireframe: `<rect x="4" y="6" width="32" height="14" rx="2" fill="currentColor" opacity="0.25"/>`,
  };
}

export function renderArchetypeSvg(key) {
  const info = getArchetypeInfo(key);
  return `<svg class="arch-wireframe" viewBox="0 0 40 25" fill="none" aria-hidden="true">${info.wireframe}</svg>`;
}
