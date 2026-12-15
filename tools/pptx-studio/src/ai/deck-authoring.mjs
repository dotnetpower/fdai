/** AI Deck Authoring: Document/MD->Deck, 3-option Layout Recommender, Inplace Actions, NL->Diagram/Chart, Personas, Multilingual Auto-Fit (Items 74-76, 81, 84-85). */

export const AUDIENCE_PERSONAS = Object.freeze({
  cio: { id: "cio", label: "CIO / IT Executive", tone: "outcome-driven", preferredArchetypes: ["executive-summary-3col", "hero-metric-focus", "comparison-table-native", "milestone-timeline"], maxBulletsPerSlide: 3 },
  "security-auditor": { id: "security-auditor", label: "Security & Compliance Auditor", tone: "evidence-strict", preferredArchetypes: ["comparison-table-native", "grid-4-quadrant-cards", "process-chevron-flow", "faq-grid"], maxBulletsPerSlide: 4 },
  "developer-meetup": { id: "developer-meetup", label: "Developer / SRE Meetup", tone: "technical-direct", preferredArchetypes: ["code-walkthrough", "analytics-dashboard", "architecture-native", "device-mockup-gallery"], maxBulletsPerSlide: 4 },
  "board-executive": { id: "board-executive", label: "Board / Steering Committee", tone: "bluf-concise", preferredArchetypes: ["executive-summary-3col", "hero-metric-focus", "quadrant-matrix", "pricing-tiers"], maxBulletsPerSlide: 3 },
});

/** Item 74: Convert Markdown / Document / Codebase outline into a multi-archetype Slide IR deck. */
export function generateDeckFromSource(sourceText, options = {}) {
  const persona = AUDIENCE_PERSONAS[options.persona] ?? AUDIENCE_PERSONAS.cio;
  const lines = String(sourceText ?? "").split(/\r?\n/);
  const sections = [];
  let current = null;

  for (const raw of lines) {
    const line = raw.trim();
    if (!line) continue;
    const hMatch = line.match(/^#{1,3}\s+(.+)$/);
    if (hMatch) {
      current = { heading: hMatch[1].trim(), bullets: [], hasCode: false, hasTable: false, hasNumbers: false };
      sections.push(current);
    } else {
      if (!current) {
        current = { heading: options.title ?? "Executive Overview", bullets: [], hasCode: false, hasTable: false, hasNumbers: false };
        sections.push(current);
      }
      if (line.startsWith("```")) current.hasCode = true;
      if (line.includes("|") && line.split("|").length >= 3) current.hasTable = true;
      if (/\d+%|\$\d+|\d+x/i.test(line)) current.hasNumbers = true;
      current.bullets.push(line.replace(/^[-*•]\s*/, ""));
    }
  }

  const deckTitle = options.title ?? sections[0]?.heading ?? "Autonomous Cloud Operations";
  const slides = [
    { id: "gen-cover", archetype: "cover", title: deckTitle, subtitle: `${persona.label} Briefing`, eyebrow: "EXECUTIVE BRIEF" },
  ];

  if (sections.length >= 3) {
    slides.push({
      id: "gen-agenda",
      archetype: "agenda-index",
      title: "Agenda",
      activeIndex: 0,
      items: sections.slice(0, 6).map((s) => ({ title: s.heading, detail: s.bullets[0] ?? "" })),
    });
  }

  sections.forEach((sec, idx) => {
    let archetype = persona.preferredArchetypes[idx % persona.preferredArchetypes.length];
    if (sec.hasCode) archetype = "code-walkthrough";
    else if (sec.hasTable) archetype = "comparison-table-native";
    else if (sec.hasNumbers) archetype = "hero-metric-focus";

    const slide = {
      id: `gen-s${idx + 1}`,
      archetype,
      eyebrow: `SECTION ${idx + 1}`,
      title: sec.heading,
      subtitle: sec.bullets[0] ?? "",
      bluf: sec.bullets[0] ?? sec.heading,
      columns: sec.bullets.slice(0, 3).map((b, bi) => ({ title: `Point ${bi + 1}`, points: [b] })),
      cards: sec.bullets.slice(0, 4).map((b, bi) => ({ title: `Item ${bi + 1}`, body: b })),
      code: sec.hasCode ? sec.bullets.join("\n") : undefined,
      speakerNotes: sec.bullets.join(" "),
    };
    slides.push(slide);
  });

  slides.push({ id: "gen-closing", archetype: "closing", title: "Thank You", subtitle: "Questions & Next Steps" });
  return { meta: { title: deckTitle, persona: persona.id, generatedAt: new Date().toISOString() }, slides };
}

/** Item 75: Content-aware 3-option layout recommender with suitability scores. */
export function recommendLayoutsForSlide(slide = {}) {
  const candidates = [];
  const textLen = JSON.stringify(slide).length;
  const hasKpis = Array.isArray(slide.kpis) && slide.kpis.length > 0;
  const hasTable = Array.isArray(slide.rows) && slide.rows.length > 0;
  const hasSteps = Array.isArray(slide.steps) || Array.isArray(slide.milestones);
  const hasCards = Array.isArray(slide.cards) && slide.cards.length >= 3;

  if (hasTable) candidates.push({ archetype: "comparison-table-native", score: 0.96, reason: "Structured rows map cleanly to a native PowerPoint table." });
  if (hasKpis) candidates.push({ archetype: "analytics-dashboard", score: 0.94, reason: "KPI metrics pair cleanly with chart panels." });
  if (hasKpis) candidates.push({ archetype: "hero-metric-focus", score: 0.88, reason: "Highlights the primary quantitative figure with a trend sparkline." });
  if (hasSteps) candidates.push({ archetype: "process-chevron-flow", score: 0.92, reason: "Sequential stages fit a horizontal chevron step flow." });
  if (hasSteps) candidates.push({ archetype: "milestone-timeline", score: 0.89, reason: "Chronological milestones visualize status clearly." });
  if (hasCards) candidates.push({ archetype: "grid-4-quadrant-cards", score: 0.9, reason: "Balanced 2x2 grid keeps 3-4 cards scannable." });

  const fallbacks = [
    { archetype: "executive-summary-3col", score: textLen > 240 ? 0.86 : 0.8, reason: "BLUF header + 3 pillars + Ask bar structures executive takeaways." },
    { archetype: "visual-story-split", score: 0.78, reason: "Left narrative and right visual anchor maintain keynote whitespace." },
    { archetype: "quote-editorial", score: 0.72, reason: "Distills a single high-impact statement into serif typography." },
  ];
  for (const fb of fallbacks) {
    if (!candidates.some((c) => c.archetype === fb.archetype)) candidates.push(fb);
  }
  return candidates.sort((a, b) => b.score - a.score).slice(0, 3);
}

/** Item 76: Selected-element AI inplace text actions (concise, metric-focus, 3-bullets, tone-polish, translate). */
export function applyInplaceTextAction(text, action = "concise", opts = {}) {
  const raw = String(text ?? "").trim();
  if (!raw) return "";
  if (action === "concise") {
    const sentences = raw.split(/(?<=[.!?])\s+/).filter(Boolean);
    return (sentences[0] ?? raw).slice(0, 120).trim();
  }
  if (action === "metric-focus") {
    const nums = raw.match(/\d+(?:\.\d+)?%|\$?\d[\d,.]*(?:\s*(?:ms|s|x|개|건))?/g) ?? [];
    return nums.length > 0 ? `[Key Metrics: ${nums.slice(0, 3).join(" · ")}] ${raw.slice(0, 90)}` : raw;
  }
  if (action === "three-bullets") {
    const parts = raw.split(/[.;,\n]+/).map((s) => s.trim()).filter(Boolean).slice(0, 3);
    return parts.map((p) => `• ${p}`).join("\n");
  }
  if (action === "tone-polish") {
    return raw
      .replaceAll("원천 차단", "사전 차단 기준 적용")
      .replaceAll("완벽하게", "일관되게")
      .replaceAll("혁신적", "검증된")
      .replace(/\s+/g, " ")
      .trim();
  }
  if (action === "translate") {
    const lang = String(opts.targetLang ?? "en").toLowerCase();
    return translatePresentationText(raw, lang, opts.translations);
  }
  return raw;
}

const PRESENTATION_GLOSSARY = [
  { ko: "아젠다", en: "Agenda", ja: "アジェンダ" },
  { ko: "임원 요약", en: "Executive Summary", ja: "エグゼクティブサマリー" },
  { ko: "핵심 지표", en: "Key Metrics", ja: "主要指標" },
  { ko: "아키텍처", en: "Architecture", ja: "アーキテクチャ" },
  { ko: "보안 가드", en: "Security Guard", ja: "セキュリティガード" },
  { ko: "로드맵", en: "Roadmap", ja: "ロードマップ" },
  { ko: "감사합니다", en: "Thank You", ja: "ありがとうございます" },
  { ko: "질문 및 다음 단계", en: "Questions & Next Steps", ja: "質疑応答と次のステップ" },
  { ko: "구독", en: "Subscriptions", ja: "サブスクリプション" },
  { ko: "실시간 감지", en: "Real-Time Detection", ja: "リアルタイム検知" },
];

export function translatePresentationText(text, targetLang = "en", customMap = null) {
  const raw = String(text ?? "");
  if (!raw.trim()) return raw;
  const lang = ["ko", "en", "ja"].includes(targetLang) ? targetLang : "en";
  if (customMap && typeof customMap[raw] === "string") return customMap[raw];
  let out = raw;
  for (const entry of PRESENTATION_GLOSSARY) {
    const targetTerm = entry[lang];
    for (const srcLang of ["ko", "en", "ja"]) {
      if (srcLang === lang) continue;
      const srcTerm = entry[srcLang];
      if (srcTerm && out.includes(srcTerm)) {
        out = out.split(srcTerm).join(targetTerm);
      }
    }
  }
  return out;
}

/** Item 81: Natural language -> native OOXML chart or diagram IR patch generator. */
export function generateVisualIrFromPrompt(prompt) {
  const q = String(prompt ?? "").toLowerCase();
  if (/chart|차트|trend|트렌드|bar|line|pie|doughnut|매출|비용|지표/.test(q)) {
    const chartType = /line|트렌드|추이/.test(q) ? "line" : (/pie|doughnut|비중/.test(q) ? "doughnut" : "bar");
    return {
      kind: "chart",
      chartType,
      title: String(prompt).slice(0, 48),
      categories: ["Q1", "Q2", "Q3", "Q4"],
      series: [{ name: "Actual", values: [28, 42, 56, 74] }],
      x: 0.9, y: 2.0, w: 11.5, h: 4.5,
    };
  }
  if (/table|표|비교|matrix/.test(q)) {
    return {
      kind: "table",
      x: 0.72, y: 2.0, w: 11.89, h: 4.4,
      columns: [{ label: "Dimension" }, { label: "Baseline", align: "center" }, { label: "Target", align: "center" }],
      rows: [["Detection", "Manual", "Continuous"], ["Verification", "Ad-hoc", "Authoritative"]],
    };
  }
  return {
    kind: "diagram",
    archetype: "process-chevron-flow",
    steps: [
      { title: "Ingest", duration: "Step 1", detail: "Collect real-time telemetry" },
      { title: "Evaluate", duration: "Step 2", detail: "Run deterministic policies" },
      { title: "Verify", duration: "Step 3", detail: "Confirm authoritative state" },
    ],
  };
}

/** Item 85: Multilingual 1-click deck translator (KO <-> EN <-> JA) with glossary/map text translation and auto-fit scale. */
export function translateDeckWithAutoFit(ir, targetLang = "en", opts = {}) {
  const lang = ["ko", "en", "ja"].includes(String(targetLang).toLowerCase()) ? String(targetLang).toLowerCase() : "en";
  const expansionFactor = lang === "en" ? 1.18 : (lang === "ja" ? 1.05 : 0.95);
  const fontScale = expansionFactor > 1.1 ? 0.9 : 1.0;
  const customMap = opts?.translations ?? null;
  const clone = JSON.parse(JSON.stringify(ir));
  let translatedFields = 0;

  const tx = (v) => {
    if (typeof v !== "string") return v;
    const next = translatePresentationText(v, lang, customMap);
    if (next !== v) translatedFields += 1;
    return next;
  };

  clone.meta = { ...(clone.meta ?? {}), title: tx(clone.meta?.title), language: lang, autoFitFontScale: fontScale };
  clone.slides = (clone.slides ?? []).map((s) => ({
    ...s,
    title: tx(s.title),
    subtitle: tx(s.subtitle),
    eyebrow: tx(s.eyebrow),
    bluf: tx(s.bluf),
    speakerNotes: tx(s.speakerNotes),
    language: lang,
    autoFitFontScale: fontScale,
  }));
  return { ir: clone, targetLang: lang, expansionFactor, autoFitFontScale: fontScale, translatedFields };
}
