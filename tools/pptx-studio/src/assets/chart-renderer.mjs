/**
 * Deterministic, keynote-grade, theme-aware Pure-JS SVG Chart Engine.
 * Produces crisp vector charts (bar, horizontal-bar, line, donut, comparison)
 * shared identically by HTML Canvas preview and OOXML PPTX export.
 */

function esc(v) {
  return String(v ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function cleanHex(hex, fallback) {
  const raw = String(hex ?? "").replace(/^#/, "").trim();
  return /^[0-9a-fA-F]{6}$/.test(raw) ? `#${esc(raw.toUpperCase())}` : fallback;
}

function resolvePalette(theme, dark = false) {
  const p = theme?.palette ?? {};
  const t = theme?.text ?? {};
  return {
    bg: dark ? "#0F172A" : "#FFFFFF",
    surface: dark ? "#162033" : "#F8FAFC",
    border: dark ? "#334155" : "#E2E8F0",
    grid: dark ? "rgba(148,163,184,0.18)" : "rgba(15,23,42,0.09)",
    textPrimary: dark ? cleanHex(t.onDarkPrimary, "#F8FAFC") : cleanHex(t.onLightPrimary, "#0F172A"),
    textMuted: dark ? cleanHex(t.onDarkSecondary, "#94A3B8") : cleanHex(t.onLightMuted, "#64748B"),
    series: [
      cleanHex(p.accent1, "#2563EB"),
      cleanHex(p.accent2, "#0EA5E9"),
      cleanHex(p.accent3, "#10B981"),
      cleanHex(p.accent4, "#8B5CF6"),
      "#F59E0B",
      "#EC4899",
    ],
  };
}

function formatNum(val, unit = "") {
  const n = Number(val);
  if (!Number.isFinite(n)) return `${val}${unit}`;
  const formatted = Math.abs(n) >= 1000 ? n.toLocaleString("en-US", { maximumFractionDigits: 1 }) : String(Number(n.toFixed(1)));
  return unit ? `${formatted}${unit}` : formatted;
}

/**
 * Normalize raw/LLM ChartSpec into a safe deterministic structure.
 * @param {object} raw
 */
export function normalizeChartSpec(raw = {}) {
  const allowedTypes = new Set(["bar", "horizontal-bar", "line", "donut", "comparison"]);
  const type = allowedTypes.has(raw.type) ? raw.type : "bar";
  const items = (Array.isArray(raw.data) ? raw.data : [])
    .slice(0, 12)
    .map((d, idx) => ({
      label: String(d?.label ?? `Item ${idx + 1}`).slice(0, 28),
      value: Number.isFinite(Number(d?.value)) ? Number(d.value) : 0,
      compareValue: Number.isFinite(Number(d?.compareValue)) ? Number(d.compareValue) : null,
      highlight: Boolean(d?.highlight),
    }));

  const safeItems = items.length > 0
    ? items
    : [
        { label: "Q1", value: 120, compareValue: 140, highlight: false },
        { label: "Q2", value: 98, compareValue: 132, highlight: false },
        { label: "Q3", value: 76, compareValue: 128, highlight: false },
        { label: "Q4", value: 58, compareValue: 125, highlight: true },
      ];

  return {
    type,
    title: String(raw.title ?? "핵심 추이 분석").slice(0, 64),
    subtitle: String(raw.subtitle ?? "").slice(0, 90),
    unit: String(raw.unit ?? "").slice(0, 12),
    primaryLabel: String(raw.primaryLabel ?? "개선 후").slice(0, 24),
    compareLabel: String(raw.compareLabel ?? "기존").slice(0, 24),
    dark: Boolean(raw.dark),
    data: safeItems,
  };
}

function renderHeader(spec, pal, w) {
  const titleY = 44;
  const sub = spec.subtitle
    ? `<text x="36" y="70" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" fill="${pal.textMuted}">${esc(spec.subtitle)}</text>`
    : "";
  const unitPill = spec.unit
    ? `<rect x="${w - 118}" y="22" width="82" height="26" rx="13" fill="${pal.surface}" stroke="${pal.border}" stroke-width="1"/>
       <text x="${w - 77}" y="39" text-anchor="middle" font-family="Segoe UI, Pretendard, sans-serif" font-size="12" font-weight="600" fill="${pal.textMuted}">단위: ${esc(spec.unit)}</text>`
    : "";
  return `<text x="36" y="${titleY}" font-family="Segoe UI, Pretendard, sans-serif" font-size="22" font-weight="700" fill="${pal.textPrimary}">${esc(spec.title)}</text>${sub}${unitPill}`;
}

function renderBarChart(spec, pal, w, h) {
  const padL = 64;
  const padR = 36;
  const padT = spec.subtitle ? 100 : 84;
  const padB = 64;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  const maxVal = Math.max(1, ...spec.data.map((d) => Math.max(0, d.value))) * 1.15;

  const gridLines = [0, 0.25, 0.5, 0.75, 1].map((t) => {
    const y = padT + plotH * (1 - t);
    const tick = formatNum(maxVal * t);
    return `<line x1="${padL}" y1="${y.toFixed(1)}" x2="${w - padR}" y2="${y.toFixed(1)}" stroke="${pal.grid}" stroke-width="1" stroke-dasharray="${t === 0 ? "" : "4 4"}"/>
      <text x="${padL - 10}" y="${(y + 4).toFixed(1)}" text-anchor="end" font-family="Segoe UI, sans-serif" font-size="11.5" fill="${pal.textMuted}">${esc(tick)}</text>`;
  }).join("");

  const slotW = plotW / spec.data.length;
  const barW = Math.min(72, Math.max(24, slotW * 0.54));

  const bars = spec.data.map((d, idx) => {
    const barH = Math.max(4, (Math.max(0, d.value) / maxVal) * plotH);
    const x = padL + slotW * idx + (slotW - barW) / 2;
    const y = padT + plotH - barH;
    const color = d.highlight ? pal.series[2] : pal.series[0];
    const gradId = d.highlight ? "barHi" : "barMain";
    return `<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${barW.toFixed(1)}" height="${barH.toFixed(1)}" rx="8" fill="url(#${gradId})"/>
      <text x="${(x + barW / 2).toFixed(1)}" y="${(y - 10).toFixed(1)}" text-anchor="middle" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" font-weight="700" fill="${d.highlight ? color : pal.textPrimary}">${esc(formatNum(d.value, spec.unit))}</text>
      <text x="${(x + barW / 2).toFixed(1)}" y="${(padT + plotH + 26).toFixed(1)}" text-anchor="middle" font-family="Segoe UI, Pretendard, sans-serif" font-size="13" font-weight="600" fill="${pal.textMuted}">${esc(d.label)}</text>`;
  }).join("");

  const defs = `<defs>
    <linearGradient id="barMain" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="${pal.series[0]}" stop-opacity="0.98"/>
      <stop offset="100%" stop-color="${pal.series[1]}" stop-opacity="0.72"/>
    </linearGradient>
    <linearGradient id="barHi" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="${pal.series[2]}" stop-opacity="0.98"/>
      <stop offset="100%" stop-color="${pal.series[1]}" stop-opacity="0.8"/>
    </linearGradient>
  </defs>`;

  return `${defs}${gridLines}${bars}`;
}

function renderHorizontalBarChart(spec, pal, w, h) {
  const padL = 170;
  const padR = 90;
  const padT = spec.subtitle ? 96 : 80;
  const padB = 34;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  const maxVal = Math.max(1, ...spec.data.map((d) => Math.max(0, d.value))) * 1.1;
  const rowH = plotH / spec.data.length;
  const barH = Math.min(34, Math.max(16, rowH * 0.56));

  const rows = spec.data.map((d, idx) => {
    const bw = Math.max(8, (Math.max(0, d.value) / maxVal) * plotW);
    const y = padT + rowH * idx + (rowH - barH) / 2;
    const fill = d.highlight ? pal.series[2] : pal.series[idx % 2 === 0 ? 0 : 1];
    return `<rect x="${padL}" y="${y.toFixed(1)}" width="${plotW}" height="${barH.toFixed(1)}" rx="8" fill="${pal.surface}"/>
      <rect x="${padL}" y="${y.toFixed(1)}" width="${bw.toFixed(1)}" height="${barH.toFixed(1)}" rx="8" fill="${fill}"/>
      <text x="${padL - 14}" y="${(y + barH / 2 + 5).toFixed(1)}" text-anchor="end" font-family="Segoe UI, Pretendard, sans-serif" font-size="13.5" font-weight="600" fill="${pal.textPrimary}">${esc(d.label)}</text>
      <text x="${(padL + bw + 12).toFixed(1)}" y="${(y + barH / 2 + 5).toFixed(1)}" font-family="Segoe UI, Pretendard, sans-serif" font-size="13.5" font-weight="700" fill="${pal.textPrimary}">${esc(formatNum(d.value, spec.unit))}</text>`;
  }).join("");

  return rows;
}

function renderLineChart(spec, pal, w, h) {
  const padL = 64;
  const padR = 44;
  const padT = spec.subtitle ? 100 : 84;
  const padB = 64;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  const maxVal = Math.max(1, ...spec.data.map((d) => Math.max(0, d.value))) * 1.18;

  const gridLines = [0, 0.25, 0.5, 0.75, 1].map((t) => {
    const y = padT + plotH * (1 - t);
    return `<line x1="${padL}" y1="${y.toFixed(1)}" x2="${w - padR}" y2="${y.toFixed(1)}" stroke="${pal.grid}" stroke-width="1" stroke-dasharray="${t === 0 ? "" : "4 4"}"/>
      <text x="${padL - 10}" y="${(y + 4).toFixed(1)}" text-anchor="end" font-family="Segoe UI, sans-serif" font-size="11.5" fill="${pal.textMuted}">${esc(formatNum(maxVal * t))}</text>`;
  }).join("");

  const stepX = spec.data.length > 1 ? plotW / (spec.data.length - 1) : 0;
  const pts = spec.data.map((d, idx) => ({
    x: spec.data.length > 1 ? padL + stepX * idx : padL + plotW / 2,
    y: padT + plotH - (Math.max(0, d.value) / maxVal) * plotH,
    d,
  }));

  const linePath = pts.map((p, i) => `${i === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
  const areaPath = pts.length > 1
    ? `${linePath} L${pts[pts.length - 1].x.toFixed(1)},${(padT + plotH).toFixed(1)} L${pts[0].x.toFixed(1)},${(padT + plotH).toFixed(1)} Z`
    : "";

  const nodes = pts.map((p) => {
    const c = p.d.highlight ? pal.series[2] : pal.series[0];
    return `<circle cx="${p.x.toFixed(1)}" cy="${p.y.toFixed(1)}" r="${p.d.highlight ? 7.5 : 5.5}" fill="${pal.bg}" stroke="${c}" stroke-width="3.5"/>
      <text x="${p.x.toFixed(1)}" y="${(p.y - 14).toFixed(1)}" text-anchor="middle" font-family="Segoe UI, Pretendard, sans-serif" font-size="13.5" font-weight="700" fill="${pal.textPrimary}">${esc(formatNum(p.d.value, spec.unit))}</text>
      <text x="${p.x.toFixed(1)}" y="${(padT + plotH + 26).toFixed(1)}" text-anchor="middle" font-family="Segoe UI, Pretendard, sans-serif" font-size="13" font-weight="600" fill="${pal.textMuted}">${esc(p.d.label)}</text>`;
  }).join("");

  const defs = `<defs>
    <linearGradient id="lineArea" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="${pal.series[0]}" stop-opacity="0.28"/>
      <stop offset="100%" stop-color="${pal.series[0]}" stop-opacity="0.01"/>
    </linearGradient>
  </defs>`;

  return `${defs}${gridLines}${areaPath ? `<path d="${areaPath}" fill="url(#lineArea)"/>` : ""}<path d="${linePath}" fill="none" stroke="${pal.series[0]}" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round"/>${nodes}`;
}

function renderDonutChart(spec, pal, w, h) {
  const total = spec.data.reduce((acc, d) => acc + Math.max(0, d.value), 0) || 1;
  const cx = Math.round(w * 0.31);
  const cy = Math.round((h + 52) * 0.5);
  const r = Math.min(138, Math.round((h - 140) * 0.42));
  const strokeW = 36;
  const circ = 2 * Math.PI * r;

  let offset = 0;
  const slices = spec.data.map((d, idx) => {
    const frac = Math.max(0, d.value) / total;
    const len = frac * circ;
    const color = pal.series[idx % pal.series.length];
    const seg = `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${color}" stroke-width="${strokeW}" stroke-dasharray="${len.toFixed(1)} ${(circ - len).toFixed(1)}" stroke-dashoffset="${(-offset).toFixed(1)}" transform="rotate(-90 ${cx} ${cy})"/>`;
    offset += len;
    return seg;
  }).join("");

  const centerText = `<text x="${cx}" y="${cy - 4}" text-anchor="middle" font-family="Segoe UI, Pretendard, sans-serif" font-size="28" font-weight="800" fill="${pal.textPrimary}">${esc(formatNum(total, spec.unit))}</text>
    <text x="${cx}" y="${cy + 20}" text-anchor="middle" font-family="Segoe UI, Pretendard, sans-serif" font-size="12.5" font-weight="600" fill="${pal.textMuted}">합계</text>`;

  const legX = Math.round(w * 0.58);
  const legStartY = Math.max(106, cy - (spec.data.length * 42) / 2);
  const legend = spec.data.map((d, idx) => {
    const y = legStartY + idx * 44;
    const pct = Math.round((Math.max(0, d.value) / total) * 100);
    const color = pal.series[idx % pal.series.length];
    return `<rect x="${legX}" y="${y}" width="14" height="14" rx="4" fill="${color}"/>
      <text x="${legX + 24}" y="${y + 12}" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" font-weight="600" fill="${pal.textPrimary}">${esc(d.label)}</text>
      <text x="${w - 40}" y="${y + 12}" text-anchor="end" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" font-weight="700" fill="${pal.textMuted}">${esc(formatNum(d.value, spec.unit))} (${pct}%)</text>`;
  }).join("");

  return `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${pal.surface}" stroke-width="${strokeW}"/>${slices}${centerText}${legend}`;
}

function renderComparisonChart(spec, pal, w, h) {
  const padL = 64;
  const padR = 36;
  const padT = spec.subtitle ? 116 : 100;
  const padB = 64;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  const allVals = spec.data.flatMap((d) => [Math.max(0, d.value), Math.max(0, d.compareValue ?? 0)]);
  const maxVal = Math.max(1, ...allVals) * 1.18;

  const legend = `<rect x="36" y="${padT - 30}" width="12" height="12" rx="3" fill="${pal.border}"/>
    <text x="54" y="${padT - 20}" font-family="Segoe UI, Pretendard, sans-serif" font-size="12.5" font-weight="600" fill="${pal.textMuted}">${esc(spec.compareLabel)}</text>
    <rect x="148" y="${padT - 30}" width="12" height="12" rx="3" fill="${pal.series[0]}"/>
    <text x="166" y="${padT - 20}" font-family="Segoe UI, Pretendard, sans-serif" font-size="12.5" font-weight="600" fill="${pal.textPrimary}">${esc(spec.primaryLabel)}</text>`;

  const gridLines = [0, 0.25, 0.5, 0.75, 1].map((t) => {
    const y = padT + plotH * (1 - t);
    return `<line x1="${padL}" y1="${y.toFixed(1)}" x2="${w - padR}" y2="${y.toFixed(1)}" stroke="${pal.grid}" stroke-width="1" stroke-dasharray="${t === 0 ? "" : "4 4"}"/>`;
  }).join("");

  const slotW = plotW / spec.data.length;
  const barW = Math.min(44, Math.max(18, slotW * 0.28));
  const gap = 8;

  const groups = spec.data.map((d, idx) => {
    const cx = padL + slotW * idx + slotW / 2;
    const baseVal = d.compareValue ?? d.value;
    const h1 = Math.max(4, (Math.max(0, baseVal) / maxVal) * plotH);
    const h2 = Math.max(4, (Math.max(0, d.value) / maxVal) * plotH);
    const x1 = cx - barW - gap / 2;
    const x2 = cx + gap / 2;
    const y1 = padT + plotH - h1;
    const y2 = padT + plotH - h2;
    return `<rect x="${x1.toFixed(1)}" y="${y1.toFixed(1)}" width="${barW.toFixed(1)}" height="${h1.toFixed(1)}" rx="6" fill="${pal.border}"/>
      <rect x="${x2.toFixed(1)}" y="${y2.toFixed(1)}" width="${barW.toFixed(1)}" height="${h2.toFixed(1)}" rx="6" fill="${d.highlight ? pal.series[2] : pal.series[0]}"/>
      <text x="${(x1 + barW / 2).toFixed(1)}" y="${(y1 - 7).toFixed(1)}" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="11.5" font-weight="600" fill="${pal.textMuted}">${esc(formatNum(baseVal, spec.unit))}</text>
      <text x="${(x2 + barW / 2).toFixed(1)}" y="${(y2 - 7).toFixed(1)}" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="12.5" font-weight="700" fill="${pal.textPrimary}">${esc(formatNum(d.value, spec.unit))}</text>
      <text x="${cx.toFixed(1)}" y="${(padT + plotH + 26).toFixed(1)}" text-anchor="middle" font-family="Segoe UI, Pretendard, sans-serif" font-size="13" font-weight="600" fill="${pal.textMuted}">${esc(d.label)}</text>`;
  }).join("");

  return `${legend}${gridLines}${groups}`;
}

/**
 * Render a normalized ChartSpec into a crisp 960x540 theme-aligned SVG string.
 * @param {object} rawSpec
 * @param {object} [theme]
 */
export function renderChartSvg(rawSpec, theme = null) {
  const spec = normalizeChartSpec(rawSpec);
  const pal = resolvePalette(theme, spec.dark);
  const w = 960;
  const h = 540;

  let body = "";
  if (spec.type === "horizontal-bar") body = renderHorizontalBarChart(spec, pal, w, h);
  else if (spec.type === "line") body = renderLineChart(spec, pal, w, h);
  else if (spec.type === "donut") body = renderDonutChart(spec, pal, w, h);
  else if (spec.type === "comparison") body = renderComparisonChart(spec, pal, w, h);
  else body = renderBarChart(spec, pal, w, h);

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">
  <rect x="1" y="1" width="${w - 2}" height="${h - 2}" rx="20" fill="${pal.bg}" stroke="${pal.border}" stroke-width="1.5"/>
  ${renderHeader(spec, pal, w)}
  ${body}
</svg>`;
}
