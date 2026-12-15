/** Business, governance & analytics archetypes (Items 13-17): 4-quadrant cards, team profiles, pricing tiers, gantt schedule, analytics dashboard. */
import { SLIDE_WIDTH_IN, makeFooter, makePill, normalizeRuns } from "./shared.mjs";

function baseColors(slide, theme) {
  const dark = slide.dark === true;
  return {
    dark,
    bg: dark ? (theme.surfaces?.darkCanvas ?? "0F172A") : (theme.surfaces?.lightCanvas ?? "FFFFFF"),
    primary: dark ? theme.text.onDarkPrimary : theme.text.onLightPrimary,
    secondary: dark ? theme.text.onDarkSecondary : theme.text.onLightSecondary,
    muted: dark ? theme.text.onDarkMuted : theme.text.onLightMuted,
    accent: dark ? theme.text.onDarkAccent : theme.text.onLightAccent,
    cardBg: dark ? (theme.surfaces?.darkCard ?? "152136") : (theme.surfaces?.lightCard ?? "FFFFFF"),
    cardBorder: { color: dark ? "334155" : "E2E8F0", widthPt: 0.9 },
    marginX: theme.layout?.marginXIn ?? 0.72,
  };
}

function headerPrims(slide, idx, c, theme) {
  const out = [];
  if (slide.eyebrow) out.push(makePill(`Eyebrow S${idx + 1}`, c.marginX, 0.56, 2.5, 0.3, slide.eyebrow, c.dark, theme));
  out.push({
    kind: "text",
    name: `Headline S${idx + 1}`,
    irField: "title",
    x: c.marginX,
    y: slide.eyebrow ? 0.94 : 0.56,
    w: SLIDE_WIDTH_IN - c.marginX * 2,
    h: 0.62,
    runs: normalizeRuns(slide.title ?? "Slide Title", c.accent, true),
    fontRole: "display",
    sizePt: 26,
    bold: true,
    color: c.primary,
  });
  return out;
}

/** 13. grid-4-quadrant-cards (SWOT / Risk-Mitigation, neutral border + semantic dot) */
export function renderGrid4QuadrantCards(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const cards = Array.isArray(slide.cards) && slide.cards.length > 0
    ? slide.cards.slice(0, 4)
    : [{ title: "Strengths", body: "Key capability advantages", dot: "10B981" }, { title: "Risks", body: "Operational risk exposure", dot: "EF4444" }, { title: "Opportunities", body: "Automation expansion", dot: "2563EB" }, { title: "Mitigations", body: "Policy guardrails", dot: "F59E0B" }];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;
  const gapX = 0.24;
  const gapY = 0.22;
  const cardW = (contentW - gapX) / 2;
  const cardH = 2.34;
  const dotColors = ["10B981", "EF4444", "2563EB", "F59E0B"];

  cards.forEach((card, ci) => {
    const col = ci % 2;
    const row = Math.floor(ci / 2);
    const x = c.marginX + col * (cardW + gapX);
    const y = 1.9 + row * (cardH + gapY);
    prims.push({
      kind: "shape",
      name: `Grid Card ${ci + 1}`,
      geom: "roundRect",
      cornerRadius: 10000,
      x,
      y,
      w: cardW,
      h: cardH,
      fill: c.cardBg,
      border: c.cardBorder,
    });
    prims.push({
      kind: "shape",
      name: `Card Dot ${ci + 1}`,
      geom: "ellipse",
      x: x + 0.22,
      y: y + 0.26,
      w: 0.14,
      h: 0.14,
      fill: card.dot ?? dotColors[ci % 4],
      border: "none",
    });
    prims.push({
      kind: "text",
      name: `Card Title ${ci + 1}`,
      x: x + 0.44,
      y: y + 0.16,
      w: cardW - 0.64,
      h: 0.36,
      runs: [{ text: String(card.title ?? `Block ${ci + 1}`), bold: true, sizePt: 15, color: c.primary }],
      valign: "middle",
    });
    const pts = Array.isArray(card.points) ? card.points : [card.body ?? ""];
    prims.push({
      kind: "text",
      name: `Card Body ${ci + 1}`,
      x: x + 0.22,
      y: y + 0.62,
      w: cardW - 0.44,
      h: cardH - 0.78,
      paragraphs: pts.map((p) => ({ bullet: pts.length > 1 ? "•" : false, runs: [{ text: String(p), sizePt: 12, color: c.secondary }], spaceAfterPt: 4 })),
      lineHeight: 1.32,
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 14. team-profiles */
export function renderTeamProfiles(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const members = Array.isArray(slide.members) && slide.members.length > 0
    ? slide.members.slice(0, 6)
    : [{ name: "Platform Lead", role: "Architecture", specialty: "Control Plane" }, { name: "SRE Lead", role: "Reliability", specialty: "SLO & Recovery" }, { name: "Security Lead", role: "Governance", specialty: "Policy & Audit" }];
  const cols = members.length <= 3 ? members.length : 3;
  const rows = Math.ceil(members.length / cols);
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;
  const gapX = 0.24;
  const gapY = 0.22;
  const cardW = (contentW - gapX * (cols - 1)) / cols;
  const cardH = rows === 1 ? 4.2 : 2.28;

  members.forEach((m, mi) => {
    const col = mi % cols;
    const row = Math.floor(mi / cols);
    const x = c.marginX + col * (cardW + gapX);
    const y = 1.95 + row * (cardH + gapY);
    const initials = String(m.initials ?? (m.name ?? "TM").split(/\s+/).map((w) => w[0]).join("").slice(0, 2).toUpperCase());
    prims.push({
      kind: "shape",
      name: `Member Card ${mi + 1}`,
      geom: "roundRect",
      cornerRadius: 10000,
      x,
      y,
      w: cardW,
      h: cardH,
      fill: c.cardBg,
      border: c.cardBorder,
    });
    prims.push({
      kind: "shape",
      name: `Member Avatar ${mi + 1}`,
      geom: "ellipse",
      x: x + 0.22,
      y: y + 0.22,
      w: 0.64,
      h: 0.64,
      fill: c.dark ? "1E3A8A" : "DBEAFE",
      border: { color: c.accent, widthPt: 1.0 },
      text: { runs: [{ text: initials, bold: true, sizePt: 14, color: c.accent }], align: "center", valign: "middle" },
    });
    prims.push({
      kind: "text",
      name: `Card Title ${mi + 1}`,
      x: x + 1.0,
      y: y + 0.22,
      w: cardW - 1.2,
      h: 0.34,
      runs: [{ text: String(m.name ?? `Member ${mi + 1}`), bold: true, sizePt: 14.5, color: c.primary }],
    });
    prims.push({
      kind: "text",
      name: `Member Role ${mi + 1}`,
      x: x + 1.0,
      y: y + 0.54,
      w: cardW - 1.2,
      h: 0.3,
      runs: [{ text: String(m.role ?? ""), bold: true, sizePt: 11, color: c.accent }],
    });
    prims.push({
      kind: "text",
      name: `Card Body ${mi + 1}`,
      x: x + 0.22,
      y: y + 1.02,
      w: cardW - 0.44,
      h: cardH - 1.18,
      runs: [{ text: String(m.specialty ?? m.bio ?? ""), sizePt: 11.5, color: c.secondary }],
      lineHeight: 1.32,
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 15. pricing-tiers */
export function renderPricingTiers(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const tiers = Array.isArray(slide.tiers) && slide.tiers.length > 0
    ? slide.tiers.slice(0, 4)
    : [{ name: "Starter", price: "$490/mo", features: ["Up to 5 subscriptions", "Policy monitoring"] }, { name: "Enterprise", price: "$1,950/mo", recommended: true, features: ["50+ subscriptions", "Two-phase audit", "Priority SLA"] }, { name: "Dedicated", price: "Custom", features: ["Private enclave", "Custom adapters"] }];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;
  const gap = 0.24;
  const cardW = (contentW - gap * (tiers.length - 1)) / tiers.length;

  tiers.forEach((t, ti) => {
    const x = c.marginX + ti * (cardW + gap);
    const rec = t.recommended === true;
    prims.push({
      kind: "shape",
      name: `Pricing Tier ${ti + 1}`,
      geom: "roundRect",
      cornerRadius: 12000,
      x,
      y: 1.92,
      w: cardW,
      h: 4.84,
      fill: rec ? (c.dark ? "172554" : "EFF6FF") : c.cardBg,
      border: rec ? { color: c.accent, widthPt: 1.4 } : c.cardBorder,
    });
    if (rec) {
      prims.push(makePill(`Tier Badge ${ti + 1}`, x + 0.2, 2.1, 1.5, 0.28, t.badge ?? "Recommended", c.dark, theme));
    }
    prims.push({
      kind: "text",
      name: `Card Title ${ti + 1}`,
      x: x + 0.22,
      y: rec ? 2.48 : 2.16,
      w: cardW - 0.44,
      h: 0.36,
      runs: [{ text: String(t.name ?? `Tier ${ti + 1}`), bold: true, sizePt: 16, color: c.primary }],
    });
    prims.push({
      kind: "text",
      name: `KPI Value ${ti + 1}`,
      x: x + 0.22,
      y: rec ? 2.88 : 2.58,
      w: cardW - 0.44,
      h: 0.56,
      runs: [{ text: String(t.price ?? ""), bold: true, sizePt: 26, color: c.accent }],
    });
    const feats = Array.isArray(t.features) ? t.features : [];
    prims.push({
      kind: "text",
      name: `Card Body ${ti + 1}`,
      x: x + 0.22,
      y: 3.56,
      w: cardW - 0.44,
      h: 2.35,
      paragraphs: feats.map((f) => ({ bullet: "✓", runs: [{ text: String(f), sizePt: 11.5, color: c.secondary }], spaceAfterPt: 6 })),
      lineHeight: 1.25,
    });
    if (t.cta) {
      prims.push({
        kind: "shape",
        name: `Tier CTA ${ti + 1}`,
        geom: "roundRect",
        cornerRadius: 8000,
        x: x + 0.22,
        y: 6.1,
        w: cardW - 0.44,
        h: 0.46,
        fill: rec ? c.accent : (c.dark ? "334155" : "0F172A"),
        border: "none",
        text: { runs: [{ text: String(t.cta), bold: true, sizePt: 11.5, color: "FFFFFF" }], align: "center", valign: "middle" },
      });
    }
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 16. gantt-schedule */
export function renderGanttSchedule(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const periods = Array.isArray(slide.periods) && slide.periods.length > 0 ? slide.periods : ["W1", "W2", "W3", "W4", "W5", "W6"];
  const tasks = Array.isArray(slide.tasks) && slide.tasks.length > 0
    ? slide.tasks.slice(0, 7)
    : [{ name: "Discovery", start: 0, span: 2, color: "2563EB" }, { name: "Pilot Build", start: 1, span: 3, color: "0EA5E9" }, { name: "Validation", start: 4, span: 2, color: "10B981", milestone: 5 }];
  const labelW = 2.6;
  const gridX = c.marginX + labelW;
  const gridW = SLIDE_WIDTH_IN - c.marginX * 2 - labelW;
  const colW = gridW / periods.length;

  periods.forEach((p, pi) => {
    prims.push({
      kind: "text",
      name: `Gantt Col ${pi + 1}`,
      x: gridX + pi * colW,
      y: 1.92,
      w: colW,
      h: 0.34,
      runs: [{ text: String(p), bold: true, sizePt: 11, color: c.muted }],
      align: "center",
      valign: "middle",
    });
  });

  const rowH = Math.min(0.62, 4.2 / Math.max(1, tasks.length));
  tasks.forEach((t, ti) => {
    const y = 2.34 + ti * (rowH + 0.1);
    prims.push({
      kind: "shape",
      name: `Gantt Row ${ti + 1}`,
      geom: "roundRect",
      cornerRadius: 4000,
      x: c.marginX,
      y,
      w: SLIDE_WIDTH_IN - c.marginX * 2,
      h: rowH,
      fill: ti % 2 === 0 ? c.cardBg : (c.dark ? "111827" : "F8FAFC"),
      border: c.cardBorder,
    });
    prims.push({
      kind: "text",
      name: `Gantt Task ${ti + 1}`,
      x: c.marginX + 0.14,
      y,
      w: labelW - 0.24,
      h: rowH,
      runs: [{ text: String(t.name ?? `Task ${ti + 1}`), bold: true, sizePt: 11.5, color: c.primary }],
      valign: "middle",
    });
    const bx = gridX + Math.max(0, Number(t.start ?? 0)) * colW + 0.04;
    const bw = Math.max(0.3, Math.min(gridW, Number(t.span ?? 1) * colW - 0.08));
    prims.push({
      kind: "shape",
      name: `Gantt Bar ${ti + 1}`,
      geom: "roundRect",
      cornerRadius: 6000,
      x: bx,
      y: y + 0.1,
      w: bw,
      h: rowH - 0.2,
      fill: t.color ?? c.accent,
      border: "none",
      text: t.owner ? { runs: [{ text: String(t.owner), bold: true, sizePt: 9.5, color: "FFFFFF" }], align: "center", valign: "middle" } : undefined,
    });
    if (Number.isFinite(Number(t.milestone))) {
      const mx = gridX + Number(t.milestone) * colW + colW * 0.5;
      prims.push({
        kind: "shape",
        name: `Gantt Milestone ${ti + 1}`,
        geom: "diamond",
        x: mx - 0.14,
        y: y + (rowH - 0.28) / 2,
        w: 0.28,
        h: 0.28,
        fill: "F59E0B",
        border: { color: "FFFFFF", widthPt: 1.2 },
      });
    }
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 17. analytics-dashboard */
export function renderAnalyticsDashboard(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;
  const kpis = Array.isArray(slide.kpis) && slide.kpis.length > 0
    ? slide.kpis.slice(0, 4)
    : [{ label: "Active Subscriptions", value: "52" }, { label: "MTTD", value: "14s" }, { label: "Auto-Resolved", value: "84%" }];
  const gap = 0.2;
  const kpiW = (contentW - gap * (kpis.length - 1)) / kpis.length;

  kpis.forEach((k, ki) => {
    const x = c.marginX + ki * (kpiW + gap);
    prims.push({
      kind: "shape",
      name: `KPI Strip ${ki + 1}`,
      geom: "roundRect",
      cornerRadius: 8000,
      x,
      y: 1.82,
      w: kpiW,
      h: 0.96,
      fill: c.cardBg,
      border: c.cardBorder,
    });
    prims.push({
      kind: "text",
      name: `KPI Value ${ki + 1}`,
      x: x + 0.16,
      y: 1.9,
      w: kpiW - 0.32,
      h: 0.44,
      runs: [{ text: String(k.value ?? ""), bold: true, sizePt: 22, color: c.accent }],
    });
    prims.push({
      kind: "text",
      name: `KPI Label ${ki + 1}`,
      x: x + 0.16,
      y: 2.38,
      w: kpiW - 0.32,
      h: 0.3,
      runs: [{ text: String(k.label ?? ""), sizePt: 10.5, color: c.muted }],
    });
  });

  const charts = Array.isArray(slide.charts) && slide.charts.length > 0
    ? slide.charts.slice(0, 4)
    : [
      { chartType: "bar", title: "Weekly Volume", categories: ["W1", "W2", "W3", "W4"], series: [{ name: "Events", values: [32, 48, 41, 63] }] },
      { chartType: "line", title: "Latency Trend", categories: ["W1", "W2", "W3", "W4"], series: [{ name: "p95 ms", values: [180, 152, 134, 118] }] },
    ];
  const chartCols = charts.length <= 2 ? charts.length : 2;
  const chartRows = Math.ceil(charts.length / chartCols);
  const chartW = (contentW - gap * (chartCols - 1)) / chartCols;
  const chartH = chartRows === 1 ? 3.7 : 1.8;

  charts.forEach((ch, ci) => {
    const col = ci % chartCols;
    const row = Math.floor(ci / chartCols);
    const x = c.marginX + col * (chartW + gap);
    const y = 3.0 + row * (chartH + 0.16);
    prims.push({
      kind: "shape",
      name: `Chart Card ${ci + 1}`,
      geom: "roundRect",
      cornerRadius: 10000,
      x,
      y,
      w: chartW,
      h: chartH,
      fill: c.cardBg,
      border: c.cardBorder,
    });
    prims.push({
      kind: "chart",
      name: `Dashboard Chart ${ci + 1}`,
      x: x + 0.12,
      y: y + 0.1,
      w: chartW - 0.24,
      h: chartH - 0.2,
      dark: c.dark,
      ...ch,
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}
