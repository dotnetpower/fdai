/** Quality Gates: overflow/overlap/safe-margin detector + Auto-Fit, WCAG 4.5:1 & readability, consistency linter, editorial policy, facts freshness, SSIM & parity drift (Items 93-100). */
import { SAFE_MARGIN_IN, SLIDE_H_IN, SLIDE_W_IN } from "../editor/canvas-geometry.mjs";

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
  if (Array.isArray(prim.runs)) return prim.runs.map((r) => (typeof r === "string" ? r : (r.text ?? ""))).join("");
  if (Array.isArray(prim.paragraphs)) return prim.paragraphs.map((p) => (p.runs ?? []).map((r) => r.text ?? "").join("")).join(" ");
  if (prim.text) return extractPlainText(prim.text);
  return String(prim.text ?? "");
}

/** Item 93: Real-time text overflow, element overlap, and safe-margin detector + Auto-Fit. */
export function detectLayoutDefects(scene = {}) {
  const defects = [];
  const prims = (scene.primitives ?? []).filter((p) => p && p.kind !== "connector");

  for (let i = 0; i < prims.length; i += 1) {
    const p = prims[i];
    const x = Number(p.x ?? 0), y = Number(p.y ?? 0), w = Number(p.w ?? 0), h = Number(p.h ?? 0);
    const isBg = w >= SLIDE_W_IN - 0.5 && h >= SLIDE_H_IN - 0.5;
    if (!isBg && (x < SAFE_MARGIN_IN - 0.1 || x + w > SLIDE_W_IN - SAFE_MARGIN_IN + 0.1)) {
      defects.push({ code: "SAFE_MARGIN_VIOLATION", name: p.name ?? `el-${i}`, x, w });
    }
    if (p.kind === "text") {
      const txt = extractPlainText(p);
      const sizePt = Number(p.sizePt ?? p.runs?.[0]?.sizePt ?? 14);
      const charsPerLine = Math.max(6, Math.floor((w * 72) / (sizePt * 0.58)));
      const estLines = Math.ceil(txt.length / charsPerLine);
      const maxLines = Math.max(1, Math.floor((h * 72) / (sizePt * (p.lineHeight ?? 1.2))));
      if (txt.length > 0 && estLines > maxLines + 1) {
        defects.push({ code: "TEXT_OVERFLOW", name: p.name ?? `el-${i}`, estLines, maxLines });
      }
    }
  }

  const textBoxes = prims.filter((p) => p.kind === "text");
  for (let i = 0; i < textBoxes.length; i += 1) {
    for (let j = i + 1; j < textBoxes.length; j += 1) {
      const a = textBoxes[i], b = textBoxes[j];
      const overlapX = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x);
      const overlapY = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
      if (overlapX > 0.12 && overlapY > 0.12) {
        defects.push({ code: "ELEMENT_OVERLAP", a: a.name ?? `t-${i}`, b: b.name ?? `t-${j}` });
      }
    }
  }
  return defects;
}

export function autoFitScene(scene = {}) {
  const next = JSON.parse(JSON.stringify(scene));
  next.primitives = (next.primitives ?? []).map((p) => {
    if (p.kind === "text") {
      const txt = extractPlainText(p);
      const sizePt = Number(p.sizePt ?? p.runs?.[0]?.sizePt ?? 14);
      const charsPerLine = Math.max(6, Math.floor((Number(p.w ?? 4) * 72) / (sizePt * 0.58)));
      const estLines = Math.ceil(txt.length / charsPerLine);
      const maxLines = Math.max(1, Math.floor((Number(p.h ?? 1) * 72) / (sizePt * 1.2)));
      if (estLines > maxLines + 1 && sizePt > 11) {
        const shrunk = Math.max(11, Number((sizePt * 0.85).toFixed(1)));
        p.sizePt = shrunk;
        if (Array.isArray(p.runs)) p.runs = p.runs.map((r) => (typeof r === "object" ? { ...r, sizePt: shrunk } : r));
      }
    }
    return p;
  });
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
    const h = htmlBoxes[i], p = pptxBoxes[i];
    const d = Math.hypot(Number(h.x ?? 0) - Number(p.x ?? 0), Number(h.y ?? 0) - Number(p.y ?? 0));
    sum += d;
    if (d > max) max = d;
  }
  const avg = sum / count;
  return { count, maxDriftIn: Number(max.toFixed(4)), avgDriftIn: Number(avg.toFixed(4)), withinTolerance: max <= 0.08 };
}
