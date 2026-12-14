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
