/**
 * Converts user-inserted or Copilot-generated `slide.customElements[]`
 * (charts, SVG diagrams/graphics, browser captures, callouts, badges)
 * into normalized layout primitives shared by HTML preview and OOXML export.
 */
import { convertDiagramDslToPrimitives } from "../assets/diagram-dsl.mjs";
import { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN } from "./shared.mjs";

function clamp(val, min, max, fallback) {
  const n = Number(val);
  if (!Number.isFinite(n)) return fallback;
  return Number(Math.max(min, Math.min(max, n)).toFixed(3));
}

export function buildCustomElementPrimitives(slide, theme) {
  const items = Array.isArray(slide?.customElements) ? slide.customElements : [];
  if (items.length === 0) return [];

  const isDark =
    slide.archetype === "cover" ||
    slide.archetype === "dark-statement" ||
    slide.archetype === "dark-paradigm-shift" ||
    slide.archetype === "closing";

  const prims = [];
  for (let i = 0; i < items.length; i += 1) {
    const el = items[i];
    if (!el || typeof el !== "object" || !el.id) continue;
    const x = clamp(el.x, 0.2, SLIDE_WIDTH_IN - 1.2, 6.2);
    const y = clamp(el.y, 0.2, SLIDE_HEIGHT_IN - 0.8, 1.8);
    const w = clamp(el.w, 1.0, SLIDE_WIDTH_IN - 0.4, 6.2);
    const h = clamp(el.h, 0.4, SLIDE_HEIGHT_IN - 0.4, 4.2);
    const irField = `custom:${el.id}`;
    const name = String(el.name || `${el.kind || "element"} ${i + 1}`);

    if (el.kind === "table") {
      prims.push({
        kind: "table",
        name,
        irField,
        x,
        y,
        w,
        h,
        columns: Array.isArray(el.columns) && el.columns.length > 0 ? el.columns : [{ label: "Item" }, { label: "Value" }],
        rows: Array.isArray(el.rows) ? el.rows : [["Metric", "100%"]],
        merges: Array.isArray(el.merges) ? el.merges : [],
        headerFill: el.headerFill ?? theme?.palette?.accent1 ?? "1D4ED8",
        zebra: el.zebra !== false,
        zebraFill: el.zebra === false ? (isDark ? "0B1220" : "FFFFFF") : (el.zebraFill ?? (isDark ? "1E293B" : "F8FAFC")),
        ...(el.animate !== undefined ? { animate: el.animate } : {}),
      });
      continue;
    }

    if (el.kind === "native-chart") {
      const spec = el.spec ?? el;
      prims.push({
        kind: "chart",
        name,
        irField,
        x,
        y,
        w,
        h,
        chartType: spec.chartType ?? spec.type ?? "bar",
        title: spec.title ?? name,
        categories: Array.isArray(spec.categories) && spec.categories.length > 0 ? spec.categories : ["Q1", "Q2", "Q3", "Q4"],
        series: Array.isArray(spec.series) && spec.series.length > 0 ? spec.series : [{ name: "Series 1", values: [25, 40, 58, 76] }],
        showDataLabels: spec.showDataLabels !== false,
        showLegend: spec.showLegend !== false,
        ...(el.animate !== undefined ? { animate: el.animate } : {}),
      });
      continue;
    }

    if (el.kind === "diagram" && typeof el.dsl === "string") {
      const diagRes = convertDiagramDslToPrimitives(el.dsl, { x, y, w, h });
      const diagPrims = Array.isArray(diagRes) ? diagRes : (diagRes?.primitives ?? []);
      for (const dp of diagPrims) {
        prims.push({ ...dp, irField });
      }
      continue;
    }

    if (el.kind === "chart" || el.kind === "svg" || el.kind === "qr" || el.kind === "math" || el.kind === "icon") {
      prims.push({
        kind: "svg",
        name,
        irField,
        x,
        y,
        w,
        h,
        svgKey: `custom-svg-${el.id}`,
        pngKey: `custom-png-${el.id}`,
        alt: el.caption || name,
        mask: "roundRect",
        cornerRadius: 3600,
        shadow: { color: "0F172A", alpha: isDark ? 0.32 : 0.12, blurPt: 14, distPt: 4, angleDeg: 90 },
        animate: el.animate !== undefined ? el.animate : { preset: "fade-glide", delayMs: 180 + i * 60, durMs: 420 },
      });
      continue;
    }

    if (el.kind === "capture" || el.kind === "image") {
      prims.push({
        kind: "image",
        name,
        irField,
        x,
        y,
        w,
        h,
        pngKey: el.captureKey ? `custom-cap-${el.id}` : `custom-img-${el.id}`,
        alt: el.caption || name,
        fit: el.fit === "contain" ? "contain" : "cover",
        mask: "roundRect",
        cornerRadius: 3800,
        shadow: { color: "0F172A", alpha: isDark ? 0.36 : 0.16, blurPt: 18, distPt: 6, angleDeg: 90 },
        animate: el.animate !== undefined ? el.animate : { preset: "fade-glide", delayMs: 180 + i * 60, durMs: 440 },
      });
      continue;
    }

    if (el.kind === "badge") {
      const accent = theme?.palette?.accent1 ?? "2563EB";
      prims.push({
        kind: "shape",
        name,
        irField,
        geom: "roundRect",
        cornerRadius: 50000,
        x,
        y,
        w: clamp(el.w, 1.2, 6.0, 2.8),
        h: clamp(el.h, 0.34, 1.0, 0.42),
        fill: { hex: isDark ? "1E293B" : "EFF6FF", alpha: 0.96 },
        border: { hex: accent, alpha: 0.55, widthPt: 1.0 },
        text: {
          text: String(el.text || "KEY INSIGHT"),
          fontRole: "display",
          sizePt: 11.5,
          bold: true,
          color: isDark ? "E0F2FE" : accent,
          align: "center",
          valign: "middle",
        },
        animate: { preset: "fade-glide", delayMs: 140 + i * 50, durMs: 360 },
      });
      continue;
    }

    // Default: callout / textbox card
    const titleText = String(el.title ?? "").trim();
    const bodyText = String(el.text ?? el.caption ?? "핵심 내용을 입력하세요.").trim();
    const paragraphs = [];
    if (titleText) {
      paragraphs.push({
        runs: [{ text: titleText, sizePt: 14, bold: true, color: isDark ? "F8FAFC" : "0F172A", fontRole: "display" }],
        lineHeight: 1.22,
        spaceAfterPt: 4,
      });
    }
    paragraphs.push({
      runs: [{ text: bodyText, sizePt: 12, color: isDark ? "CBD5E1" : "334155", fontRole: "body" }],
      lineHeight: 1.35,
    });

    prims.push({
      kind: "shape",
      name,
      irField,
      geom: "roundRect",
      cornerRadius: 5500,
      x,
      y,
      w: clamp(el.w, 1.8, 10.0, 4.4),
      h: clamp(el.h, 0.8, 5.0, 1.55),
      fill: { hex: isDark ? "132238" : "FFFFFF", alpha: 0.96 },
      border: { hex: isDark ? "334155" : "CBD5E1", alpha: 0.85, widthPt: 1.0 },
      shadow: { color: "0F172A", alpha: isDark ? 0.3 : 0.1, blurPt: 12, distPt: 4, angleDeg: 90 },
      text: {
        paragraphs,
        align: "left",
        valign: "top",
        paddingIn: { l: 0.16, t: 0.14, r: 0.16, b: 0.14 },
      },
      animate: { preset: "fade-glide", delayMs: 160 + i * 50, durMs: 380 },
    });
  }
  return prims;
}
