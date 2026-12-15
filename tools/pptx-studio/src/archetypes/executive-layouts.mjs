/** Executive & structured slide archetypes (Items 1-6): agenda, executive summary, native table, quadrant, chevron flow, timeline. */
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
  const y0 = 0.56;
  if (slide.eyebrow) {
    out.push(makePill(`Eyebrow S${idx + 1}`, c.marginX, y0, 2.5, 0.3, slide.eyebrow, c.dark, theme));
  }
  out.push({
    kind: "text",
    name: `Headline S${idx + 1}`,
    irField: "title",
    x: c.marginX,
    y: slide.eyebrow ? y0 + 0.38 : y0,
    w: SLIDE_WIDTH_IN - c.marginX * 2,
    h: 0.62,
    runs: normalizeRuns(slide.title ?? "Slide Title", c.accent, true),
    fontRole: "display",
    sizePt: 26,
    bold: true,
    color: c.primary,
    lineHeight: 1.12,
  });
  if (slide.subtitle) {
    out.push({
      kind: "text",
      name: `Subtitle S${idx + 1}`,
      irField: "subtitle",
      x: c.marginX,
      y: slide.eyebrow ? y0 + 1.0 : y0 + 0.64,
      w: SLIDE_WIDTH_IN - c.marginX * 2,
      h: 0.36,
      runs: [{ text: String(slide.subtitle), sizePt: 13, color: c.secondary }],
      lineHeight: 1.2,
    });
  }
  return out;
}

/** 1. agenda-index */
export function renderAgendaIndex(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const items = Array.isArray(slide.items) && slide.items.length > 0
    ? slide.items
    : [{ title: "Context & Objectives", detail: "Current state and target metrics" }, { title: "Architecture", detail: "Core platform structure" }, { title: "Execution Plan", detail: "Milestones and ownership" }];
  const activeIdx = Number.isInteger(slide.activeIndex) ? slide.activeIndex : 0;
  const prims = [...headerPrims(slide, idx, c, theme)];
  const startY = 2.0;
  const rowH = Math.min(0.86, 4.6 / Math.max(1, items.length));
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;

  items.slice(0, 7).forEach((item, i) => {
    const y = startY + i * (rowH + 0.12);
    const active = i === activeIdx;
    prims.push({
      kind: "shape",
      name: `Agenda Row ${i + 1}`,
      geom: "roundRect",
      cornerRadius: 10000,
      x: c.marginX,
      y,
      w: contentW,
      h: rowH,
      fill: active ? (c.dark ? "1E293B" : "EFF6FF") : c.cardBg,
      border: active ? { color: c.accent, widthPt: 1.1 } : c.cardBorder,
    });
    prims.push({
      kind: "shape",
      name: `Agenda Num ${i + 1}`,
      geom: "ellipse",
      x: c.marginX + 0.22,
      y: y + (rowH - 0.44) / 2,
      w: 0.44,
      h: 0.44,
      fill: active ? c.accent : (c.dark ? "334155" : "E2E8F0"),
      border: "none",
      text: {
        runs: [{ text: String(i + 1).padStart(2, "0"), bold: true, sizePt: 12, color: active ? "FFFFFF" : c.primary }],
        align: "center",
        valign: "middle",
      },
    });
    const title = typeof item === "string" ? item : (item.title ?? `Section ${i + 1}`);
    const detail = typeof item === "object" ? (item.detail ?? item.desc ?? "") : "";
    prims.push({
      kind: "text",
      name: `Agenda Title ${i + 1}`,
      x: c.marginX + 0.84,
      y: y + 0.1,
      w: contentW - 1.2,
      h: 0.34,
      runs: [{ text: title, bold: true, sizePt: 15, color: active ? c.accent : c.primary }],
      valign: "middle",
    });
    if (detail) {
      prims.push({
        kind: "text",
        name: `Agenda Detail ${i + 1}`,
        x: c.marginX + 0.84,
        y: y + 0.44,
        w: contentW - 1.2,
        h: 0.32,
        runs: [{ text: detail, sizePt: 11.5, color: c.secondary }],
      });
    }
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 2. executive-summary-3col */
export function renderExecutiveSummary3Col(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;

  // BLUF Banner (neutral border + semantic badge dot, no colored left/top rail)
  prims.push({
    kind: "shape",
    name: "BLUF Banner",
    geom: "roundRect",
    cornerRadius: 8000,
    x: c.marginX,
    y: 1.95,
    w: contentW,
    h: 0.86,
    fill: c.dark ? "1E293B" : "F1F5F9",
    border: c.cardBorder,
    text: {
      runs: [
        { text: "KEY TAKEAWAY  ", bold: true, sizePt: 10.5, color: c.accent },
        { text: String(slide.bluf ?? slide.summary ?? "Core decision summary goes here."), bold: true, sizePt: 14, color: c.primary },
      ],
      valign: "middle",
      paddingIn: { l: 0.22, r: 0.22, t: 0.08, b: 0.08 },
    },
  });

  const cols = Array.isArray(slide.columns) && slide.columns.length > 0
    ? slide.columns.slice(0, 3)
    : [{ title: "Pillar 1", metric: "01", points: ["Key evidence"] }, { title: "Pillar 2", metric: "02", points: ["Key evidence"] }, { title: "Pillar 3", metric: "03", points: ["Key evidence"] }];
  const gap = 0.24;
  const colW = (contentW - gap * (cols.length - 1)) / cols.length;
  cols.forEach((col, ci) => {
    const x = c.marginX + ci * (colW + gap);
    prims.push({
      kind: "shape",
      name: `Summary Pillar ${ci + 1}`,
      geom: "roundRect",
      cornerRadius: 10000,
      x,
      y: 3.02,
      w: colW,
      h: 2.86,
      fill: c.cardBg,
      border: c.cardBorder,
    });
    if (col.metric) {
      prims.push({
        kind: "text",
        name: `Pillar Metric ${ci + 1}`,
        x: x + 0.2,
        y: 3.16,
        w: colW - 0.4,
        h: 0.44,
        runs: [{ text: String(col.metric), bold: true, sizePt: 22, color: c.accent }],
      });
    }
    prims.push({
      kind: "text",
      name: `Card Title ${ci + 1}`,
      x: x + 0.2,
      y: col.metric ? 3.64 : 3.2,
      w: colW - 0.4,
      h: 0.36,
      runs: [{ text: String(col.title ?? `Pillar ${ci + 1}`), bold: true, sizePt: 14.5, color: c.primary }],
    });
    const pts = Array.isArray(col.points) ? col.points : (col.body ? [col.body] : []);
    prims.push({
      kind: "text",
      name: `Card Body ${ci + 1}`,
      x: x + 0.2,
      y: col.metric ? 4.08 : 3.66,
      w: colW - 0.4,
      h: 1.65,
      paragraphs: pts.map((p) => ({ bullet: "•", runs: [{ text: String(p), sizePt: 11.5, color: c.secondary }], spaceAfterPt: 5 })),
      lineHeight: 1.28,
    });
  });

  // Decision Ask Bar
  prims.push({
    kind: "shape",
    name: "Decision Ask Bar",
    geom: "roundRect",
    cornerRadius: 8000,
    x: c.marginX,
    y: 6.08,
    w: contentW,
    h: 0.68,
    fill: c.dark ? "0F172A" : "0F172A",
    border: { color: "334155", widthPt: 0.8 },
    text: {
      runs: [
        { text: "DECISION / ASK  ", bold: true, sizePt: 10.5, color: "38BDF8" },
        { text: String(slide.ask ?? "Approve next milestone scope and target schedule."), bold: true, sizePt: 12.5, color: "FFFFFF" },
      ],
      valign: "middle",
      paddingIn: { l: 0.22, r: 0.22, t: 0.06, b: 0.06 },
    },
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 3. comparison-table-native */
export function renderComparisonTableNative(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;
  prims.push({
    kind: "table",
    name: `Comparison Table S${idx + 1}`,
    x: c.marginX,
    y: 2.02,
    w: contentW,
    h: 4.72,
    dark: c.dark,
    columns: slide.columns ?? [{ label: "Criterion", widthRatio: 1.6 }, { label: "Legacy", align: "center" }, { label: "Target", align: "center" }],
    rows: slide.rows ?? [["Response Time", "Manual", "Automated"], ["Audit Trail", "Partial", "Two-Phase"]],
    headerFill: slide.headerFill ?? (c.dark ? "1E293B" : "0F172A"),
    zebra: slide.zebra !== false,
  });
  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 4. quadrant-matrix */
export function renderQuadrantMatrix(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const gx = c.marginX + 0.5;
  const gy = 2.05;
  const gw = SLIDE_WIDTH_IN - c.marginX * 2 - 0.6;
  const gh = 4.55;
  const halfW = gw / 2;
  const halfH = gh / 2;
  const labels = slide.quadrants ?? ["High Impact / Low Effort", "Strategic Bets", "Fill-ins", "Reconsider"];
  const fills = c.dark ? ["1E293B", "172554", "0F172A", "111827"] : ["F0FDF4", "EFF6FF", "F8FAFC", "FEF2F2"];

  [
    [0, 0, labels[0], fills[0]],
    [1, 0, labels[1], fills[1]],
    [0, 1, labels[2], fills[2]],
    [1, 1, labels[3], fills[3]],
  ].forEach(([cx, cy, lbl, fill], qi) => {
    prims.push({
      kind: "shape",
      name: `Quadrant ${qi + 1}`,
      geom: "roundRect",
      cornerRadius: 6000,
      x: gx + cx * halfW + 0.04,
      y: gy + cy * halfH + 0.04,
      w: halfW - 0.08,
      h: halfH - 0.08,
      fill,
      border: c.cardBorder,
      text: { runs: [{ text: String(lbl), bold: true, sizePt: 11, color: c.muted }], align: "left", valign: "top", paddingIn: { l: 0.14, t: 0.1, r: 0.1, b: 0.06 } },
    });
  });

  const points = Array.isArray(slide.points) ? slide.points : [{ label: "Primary Initiative", x: 0.72, y: 0.78, color: c.accent }];
  points.forEach((pt, pi) => {
    const px = gx + Math.max(0.06, Math.min(0.94, Number(pt.x ?? 0.5))) * gw;
    const py = gy + (1 - Math.max(0.06, Math.min(0.94, Number(pt.y ?? 0.5)))) * gh;
    prims.push({
      kind: "shape",
      name: `Matrix Dot ${pi + 1}`,
      geom: "ellipse",
      x: px - 0.14,
      y: py - 0.14,
      w: 0.28,
      h: 0.28,
      fill: pt.color ?? c.accent,
      border: { color: "FFFFFF", widthPt: 1.5 },
    });
    prims.push({
      kind: "text",
      name: `Matrix Label ${pi + 1}`,
      x: px + 0.18,
      y: py - 0.14,
      w: 2.1,
      h: 0.28,
      runs: [{ text: String(pt.label ?? `Item ${pi + 1}`), bold: true, sizePt: 10.5, color: c.primary }],
      valign: "middle",
    });
  });

  prims.push({
    kind: "text",
    name: "X Axis Label",
    x: gx,
    y: gy + gh + 0.08,
    w: gw,
    h: 0.28,
    runs: [{ text: String(slide.xAxisLabel ?? "Execution Readiness ->"), bold: true, sizePt: 10.5, color: c.muted }],
    align: "center",
  });
  prims.push({
    kind: "text",
    name: "Y Axis Label",
    x: c.marginX - 0.1,
    y: gy + gh / 2 - 0.18,
    w: 0.56,
    h: 0.36,
    runs: [{ text: String(slide.yAxisLabel ?? "Impact"), bold: true, sizePt: 10, color: c.muted }],
    align: "center",
    valign: "middle",
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 5. process-chevron-flow */
export function renderProcessChevronFlow(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const steps = Array.isArray(slide.steps) && slide.steps.length > 0
    ? slide.steps.slice(0, 6)
    : [{ title: "Discover", duration: "W1", output: "Scope Map" }, { title: "Design", duration: "W2", output: "Blueprint" }, { title: "Build", duration: "W3-4", output: "Pilot" }, { title: "Verify", duration: "W5", output: "Sign-off" }];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;
  const gap = 0.14;
  const stepW = (contentW - gap * (steps.length - 1)) / steps.length;

  steps.forEach((st, si) => {
    const x = c.marginX + si * (stepW + gap);
    prims.push({
      kind: "shape",
      name: `Chevron Step ${si + 1}`,
      geom: "chevron",
      x,
      y: 2.15,
      w: stepW,
      h: 0.88,
      fill: si === steps.length - 1 ? c.accent : (c.dark ? "1E293B" : "0F172A"),
      border: "none",
      text: {
        runs: [{ text: `${String(si + 1).padStart(2, "0")}  ${String(st.title ?? `Step ${si + 1}`)}`, bold: true, sizePt: 13, color: "FFFFFF" }],
        align: "center",
        valign: "middle",
      },
    });
    prims.push({
      kind: "shape",
      name: `Step Card ${si + 1}`,
      geom: "roundRect",
      cornerRadius: 8000,
      x,
      y: 3.22,
      w: stepW,
      h: 3.35,
      fill: c.cardBg,
      border: c.cardBorder,
    });
    if (st.duration) {
      prims.push(makePill(`Step Duration ${si + 1}`, x + 0.14, 3.38, Math.min(1.3, stepW - 0.28), 0.28, String(st.duration), c.dark, theme));
    }
    prims.push({
      kind: "text",
      name: `Card Body ${si + 1}`,
      x: x + 0.14,
      y: 3.8,
      w: stepW - 0.28,
      h: 1.85,
      runs: [{ text: String(st.detail ?? st.description ?? ""), sizePt: 11.5, color: c.secondary }],
      lineHeight: 1.3,
    });
    if (st.output) {
      prims.push({
        kind: "text",
        name: `Step Output ${si + 1}`,
        x: x + 0.14,
        y: 5.88,
        w: stepW - 0.28,
        h: 0.52,
        runs: [{ text: `Deliverable: ${st.output}`, bold: true, sizePt: 10.5, color: c.accent }],
      });
    }
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 6. milestone-timeline */
export function renderMilestoneTimeline(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const milestones = Array.isArray(slide.milestones) && slide.milestones.length > 0
    ? slide.milestones.slice(0, 6)
    : [{ date: "Q1", title: "Foundation", status: "done" }, { date: "Q2", title: "Pilot Rollout", status: "active" }, { date: "Q3", title: "Scale-out", status: "planned" }];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;
  const lineY = 3.85;

  prims.push({
    kind: "connector",
    name: "Timeline Spine",
    points: [[c.marginX + 0.2, lineY], [SLIDE_WIDTH_IN - c.marginX - 0.2, lineY]],
    color: c.dark ? "475569" : "CBD5E1",
    widthPt: 2.0,
    tailEnd: "none",
  });

  const stepW = contentW / milestones.length;
  const statusColor = { done: "10B981", active: "2563EB", planned: "94A3B8" };

  milestones.forEach((m, mi) => {
    const cx = c.marginX + stepW * (mi + 0.5);
    const col = statusColor[m.status] ?? c.accent;
    prims.push({
      kind: "shape",
      name: `Milestone Node ${mi + 1}`,
      geom: "ellipse",
      x: cx - 0.16,
      y: lineY - 0.16,
      w: 0.32,
      h: 0.32,
      fill: col,
      border: { color: "FFFFFF", widthPt: 2 },
    });
    const cardW = Math.min(2.6, stepW - 0.16);
    const above = mi % 2 === 0;
    const cardY = above ? 2.1 : 4.25;
    prims.push({
      kind: "shape",
      name: `Milestone Card ${mi + 1}`,
      geom: "roundRect",
      cornerRadius: 8000,
      x: cx - cardW / 2,
      y: cardY,
      w: cardW,
      h: 1.48,
      fill: c.cardBg,
      border: c.cardBorder,
    });
    prims.push({
      kind: "text",
      name: `Milestone Date ${mi + 1}`,
      x: cx - cardW / 2 + 0.14,
      y: cardY + 0.12,
      w: cardW - 0.28,
      h: 0.28,
      runs: [{ text: String(m.date ?? ""), bold: true, sizePt: 10.5, color: col }],
    });
    prims.push({
      kind: "text",
      name: `Card Title ${mi + 1}`,
      x: cx - cardW / 2 + 0.14,
      y: cardY + 0.42,
      w: cardW - 0.28,
      h: 0.34,
      runs: [{ text: String(m.title ?? ""), bold: true, sizePt: 13, color: c.primary }],
    });
    if (m.detail) {
      prims.push({
        kind: "text",
        name: `Card Body ${mi + 1}`,
        x: cx - cardW / 2 + 0.14,
        y: cardY + 0.78,
        w: cardW - 0.28,
        h: 0.58,
        runs: [{ text: String(m.detail), sizePt: 10.5, color: c.secondary }],
        lineHeight: 1.25,
      });
    }
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}
