/** Quality Gates: CJK/Latin overflow+overlap+safe-margin detector, iterative Auto-Fit, WCAG 4.5:1 & readability, consistency linter, editorial policy, facts freshness, SSIM & parity drift (Items 93-100). */
import { SAFE_MARGIN_IN } from "../editor/canvas-geometry.mjs";
import { resolveSlideDimensions } from "../ooxml/aspect-ratios.mjs";

function hexToRgb(hex) {
  const clean = String(hex ?? "000000").replace(/^#/, "").padEnd(6, "0").slice(0, 6);
  return [parseInt(clean.slice(0, 2), 16) || 0, parseInt(clean.slice(2, 4), 16) || 0, parseInt(clean.slice(4, 6), 16) || 0];
}

function relativeLuminance(hex) {
  const [r, g, b] = hexToRgb(hex).map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** Item 94: WCAG 2.1 contrast ratio (target >= 4.5:1 for normal text). */
export function wcagContrastRatio(hexA, hexB) {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return Number(((hi + 0.05) / (lo + 0.05)).toFixed(2));
}

function extractPlainText(prim) {
  if (prim == null) return "";
  if (typeof prim === "string") return prim;
  if (Array.isArray(prim.runs)) return prim.runs.map((r) => (typeof r === "string" ? r : (r?.text ?? ""))).join("");
  if (Array.isArray(prim.paragraphs)) {
    return prim.paragraphs
      .map((p) => (Array.isArray(p?.runs) ? p.runs.map((r) => (typeof r === "string" ? r : (r?.text ?? ""))).join("") : String(p?.text ?? "")))
      .join("\n");
  }
  if (typeof prim.text === "string") return prim.text;
  if (typeof prim.text === "object" && prim.text !== null) return extractPlainText(prim.text);
  return "";
}

/** Estimate rendered line count using CJK full-width (1.0em) vs Latin (0.56em) vs narrow glyph (0.32em) weighting. */
export function estimateWeightedLines(text, boxWidthIn, sizePt) {
  const str = String(text ?? "");
  if (!str.trim()) return 0;
  const maxWidthPt = Math.max(24, Number(boxWidthIn || 4) * 72 - 8);
  const pt = Math.max(8, Number(sizePt || 14));
  const lines = str.split(/\r?\n/);
  let totalLines = 0;

  for (const line of lines) {
    if (!line.length) {
      totalLines += 1;
      continue;
    }
    let widthPt = 0;
    for (let i = 0; i < line.length; i += 1) {
      const code = line.charCodeAt(i);
      const ch = line[i];
      if ((code >= 0x1100 && code <= 0x11FF) || (code >= 0x3000 && code <= 0x9FFF) || (code >= 0xAC00 && code <= 0xD7AF) || (code >= 0xFF00 && code <= 0xFFEF)) {
        widthPt += pt * 1.0;
      } else if ("ilI1.,;:!|()[] ".includes(ch)) {
        widthPt += pt * 0.34;
      } else if (ch >= "A" && ch <= "Z") {
        widthPt += pt * 0.66;
      } else {
        widthPt += pt * 0.56;
      }
    }
    totalLines += Math.max(1, Math.ceil(widthPt / maxWidthPt));
  }
  return totalLines;
}

/** Item 93: Real-time CJK/Latin text overflow, element overlap, and safe-margin detector. */
export function detectLayoutDefects(scene = {}, options = {}) {
  const dims = resolveSlideDimensions(options.aspectRatio ?? scene.aspectRatio ?? "16:9");
  const slideW = dims.widthIn;
  const slideH = dims.heightIn;
  const defects = [];
  const prims = (scene.primitives ?? []).filter((p) => p && p.kind !== "connector");

  for (let i = 0; i < prims.length; i += 1) {
    const p = prims[i];
    const x = Number(p.x ?? 0);
    const y = Number(p.y ?? 0);
    const w = Number(p.w ?? 0);
    const h = Number(p.h ?? 0);
    const isBg = w >= slideW - 0.5 && h >= slideH - 0.5;
    if (!isBg && (x < SAFE_MARGIN_IN - 0.1 || x + w > slideW - SAFE_MARGIN_IN + 0.1 || y < -0.05 || y + h > slideH + 0.05)) {
      defects.push({ code: "SAFE_MARGIN_VIOLATION", name: p.name ?? `el-${i}`, x, y, w, h });
    }
    if (p.kind === "text") {
      const txt = extractPlainText(p);
      const sizePt = Number(p.sizePt ?? p.runs?.[0]?.sizePt ?? 14);
      const lineHeight = Number(p.lineHeight ?? 1.2);
      const estLines = estimateWeightedLines(txt, w, sizePt);
      const maxLines = Math.max(1, Math.floor((h * 72) / (sizePt * lineHeight)));
      if (txt.trim().length > 0 && estLines > maxLines + 1) {
        defects.push({ code: "TEXT_OVERFLOW", name: p.name ?? `el-${i}`, estLines, maxLines, sizePt });
      }
    }
  }

  const textBoxes = prims.filter((p) => p.kind === "text");
  for (let i = 0; i < textBoxes.length; i += 1) {
    for (let j = i + 1; j < textBoxes.length; j += 1) {
      const a = textBoxes[i];
      const b = textBoxes[j];
      const overlapX = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x);
      const overlapY = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
      if (overlapX > 0.12 && overlapY > 0.12) {
        defects.push({ code: "ELEMENT_OVERLAP", a: a.name ?? `t-${i}`, b: b.name ?? `t-${j}` });
      }
    }
  }
  return defects;
}

/** Iterative convergence Auto-Fit: shrinks font & line-height down to 11pt floor across up to 6 passes until CJK/Latin text fits. */
export function autoFitScene(scene = {}, options = {}) {
  const dims = resolveSlideDimensions(options.aspectRatio ?? scene.aspectRatio ?? "16:9");
  const minFontPt = Number(options.minFontPt ?? 11);
  const next = JSON.parse(JSON.stringify(scene));
  const adjustments = [];

  next.primitives = (next.primitives ?? []).map((p, idx) => {
    if (p.kind !== "text") return p;
    const txt = extractPlainText(p);
    if (!txt.trim()) return p;

    let sizePt = Number(p.sizePt ?? p.runs?.[0]?.sizePt ?? 14);
    let lineHeight = Number(p.lineHeight ?? 1.2);
    const origSize = sizePt;
    let h = Number(p.h ?? 1);
    const w = Number(p.w ?? 4);

    for (let pass = 0; pass < 6; pass += 1) {
      const estLines = estimateWeightedLines(txt, w, sizePt);
      const maxLines = Math.max(1, Math.floor((h * 72) / (sizePt * lineHeight)));
      if (estLines <= maxLines) break;
      if (sizePt > minFontPt) {
        const ratio = Math.max(0.82, Math.min(0.92, maxLines / estLines));
        sizePt = Math.max(minFontPt, Number((sizePt * ratio).toFixed(1)));
      } else if (lineHeight > 1.08) {
        lineHeight = Math.max(1.08, Number((lineHeight - 0.06).toFixed(2)));
      } else {
        const maxH = Math.max(h, dims.heightIn - Number(p.y ?? 0) - 0.35);
        const neededH = Math.min(maxH, Number(((estLines * sizePt * lineHeight) / 72 + 0.08).toFixed(3)));
        if (neededH > h) h = neededH;
        break;
      }
    }

    if (sizePt !== origSize || lineHeight !== Number(p.lineHeight ?? 1.2) || h !== Number(p.h ?? 1)) {
      p.sizePt = sizePt;
      p.lineHeight = lineHeight;
      p.h = h;
      if (Array.isArray(p.runs)) {
        p.runs = p.runs.map((r) => (typeof r === "object" && r !== null ? { ...r, sizePt } : r));
      }
      adjustments.push({ name: p.name ?? `el-${idx}`, fromPt: origSize, toPt: sizePt, lineHeight, h });
    }
    return p;
  });

  next.autoFitReport = { adjustedCount: adjustments.length, adjustments };
  return next;
}

/** Item 94 & 100: WCAG 4.5:1 contrast, minimum font >=11pt, word count ceiling, and Alt Text / reading order audit. */
export function auditAccessibilityAndReadability(scene = {}, bgHex = "FFFFFF") {
  const findings = [];
  let totalWords = 0;
  (scene.primitives ?? []).forEach((p, idx) => {
    const txt = extractPlainText(p);
    totalWords += txt.split(/\s+/).filter(Boolean).length;
    if (p.kind === "text") {
      const sz = Number(p.sizePt ?? p.runs?.[0]?.sizePt ?? 14);
      if (sz < 11 && !/Footer|Counter|Master/i.test(String(p.name ?? ""))) {
        findings.push({ code: "FONT_TOO_SMALL", name: p.name ?? `el-${idx}`, sizePt: sz });
      }
      const fg = p.color ?? p.runs?.[0]?.color;
      if (typeof fg === "string" && /^[0-9A-Fa-f]{6}$/.test(fg)) {
        const ratio = wcagContrastRatio(fg, bgHex);
        if (ratio < 4.5) {
          findings.push({ code: "WCAG_LOW_CONTRAST", name: p.name ?? `el-${idx}`, ratio });
        }
      }
    }
    if ((p.kind === "image" || p.kind === "svg" || p.kind === "chart") && !p.alt && !p.name) {
      findings.push({ code: "MISSING_ALT_TEXT", index: idx });
    }
  });
  if (totalWords > 160) {
    findings.push({ code: "EXCESSIVE_WORD_COUNT", totalWords });
  }
  const readingOrder = (scene.primitives ?? [])
    .map((p, idx) => ({ idx, name: p.name ?? `el-${idx}`, y: Number(p.y ?? 0), x: Number(p.x ?? 0) }))
    .sort((a, b) => (Math.abs(a.y - b.y) > 0.25 ? a.y - b.y : a.x - b.x))
    .map((item) => item.name);
  return { ok: findings.length === 0, totalWords, findings, readingOrder };
}

/** Item 95: Deck visual consistency linter (margins, headline sizes, footer placement). */
export function lintDeckConsistency(scenes = []) {
  const headlineSizes = new Set();
  const footerYs = new Set();
  for (const s of scenes) {
    for (const p of s.primitives ?? []) {
      if (/Headline/i.test(String(p.name ?? ""))) {
        headlineSizes.add(Number(p.sizePt ?? p.runs?.[0]?.sizePt ?? 26));
      }
      if (/Footer Left/i.test(String(p.name ?? ""))) {
        footerYs.add(Number(Number(p.y ?? 0).toFixed(2)));
      }
    }
  }
  const issues = [];
  if (headlineSizes.size > 3) issues.push({ code: "INCONSISTENT_HEADLINE_SIZES", sizes: [...headlineSizes] });
  if (footerYs.size > 1) issues.push({ code: "INCONSISTENT_FOOTER_Y", values: [...footerYs] });
  return { ok: issues.length === 0, issues };
}

/** Item 96: Merge base editorial-policy.json with per-deck custom glossary overrides. */
export function mergeEditorialPolicy(basePolicy = {}, overrides = {}) {
  return {
    ...basePolicy,
    prohibitedTerms: [...new Set([...(basePolicy.prohibitedTerms ?? []), ...(overrides.prohibitedTerms ?? [])])],
    preferredTerms: { ...(basePolicy.preferredTerms ?? {}), ...(overrides.preferredTerms ?? {}) },
  };
}

/** Item 97: Audit facts.json source links & flag entries older than maxAgeDays (default 30). */
export function auditFactsFreshness(factsDoc = {}, maxAgeDays = 30, nowMs = Date.now()) {
  const items = Array.isArray(factsDoc.facts) ? factsDoc.facts : Object.entries(factsDoc).map(([k, v]) => (typeof v === "object" && v !== null ? { key: k, ...v } : { key: k, value: v }));
  const expired = [];
  const missingSource = [];
  const cutoffMs = maxAgeDays * 86400 * 1000;

  for (const item of items) {
    if (!item.source && !item.sourceUrl) missingSource.push(item.key ?? item.id ?? "unknown");
    const ts = Date.parse(item.asOf ?? item.recordedAt ?? factsDoc.asOf ?? "");
    if (Number.isFinite(ts) && nowMs - ts > cutoffMs) {
      expired.push({ key: item.key ?? item.id ?? "unknown", asOf: item.asOf ?? item.recordedAt ?? factsDoc.asOf, ageDays: Math.floor((nowMs - ts) / 86400000) });
    }
  }
  return { ok: expired.length === 0, total: items.length, expired, missingSource };
}

/** Item 98 & 99: Deterministic buffer similarity (SSIM proxy) & HTML<->PPTX parity drift metric. */
export function computeBufferSimilarity(bufA, bufB) {
  const a = Buffer.isBuffer(bufA) ? bufA : Buffer.from(bufA ?? "");
  const b = Buffer.isBuffer(bufB) ? bufB : Buffer.from(bufB ?? "");
  const len = Math.max(a.length, b.length);
  if (len === 0) return 1.0;
  let same = 0;
  const minLen = Math.min(a.length, b.length);
  for (let i = 0; i < minLen; i += 1) {
    if (Math.abs(a[i] - b[i]) <= 2) same += 1;
  }
  return Number((same / len).toFixed(4));
}

export function measureHtmlPptxParityDrift(htmlBoxes = [], pptxBoxes = []) {
  const count = Math.min(htmlBoxes.length, pptxBoxes.length);
  if (count === 0) return { count: 0, maxDriftIn: 0, avgDriftIn: 0, withinTolerance: true };
  let sum = 0;
  let max = 0;
  for (let i = 0; i < count; i += 1) {
    const h = htmlBoxes[i];
    const p = pptxBoxes[i];
    const d = Math.hypot(Number(h.x ?? 0) - Number(p.x ?? 0), Number(h.y ?? 0) - Number(p.y ?? 0));
    sum += d;
    if (d > max) max = d;
  }
  const avg = sum / count;
  return { count, maxDriftIn: Number(max.toFixed(4)), avgDriftIn: Number(avg.toFixed(4)), withinTolerance: max <= 0.08 };
}
