/** Extended chart types (stacked-bar, 100% stacked, combo, waterfall, radar, treemap, scatter/bubble, gauge), CSV/TSV spreadsheet parser, and chart annotations. */

const esc = (s) => String(s ?? "").replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll("\"", "&quot;");

export const EXTENDED_CHART_TYPES = Object.freeze([
  "bar", "hbar", "stacked-bar", "stacked-bar-100", "line", "area",
  "combo", "waterfall", "doughnut", "pie", "radar", "treemap", "scatter", "bubble", "gauge",
]);

export function parseTabularData(rawText) {
  const lines = String(rawText ?? "").trim().split(/\r?\n/).filter((l) => l.trim().length > 0);
  if (lines.length < 2) {
    return { categories: [], series: [] };
  }
  const delim = lines[0].includes("\t") ? "\t" : ",";
  const splitRow = (line) => line.split(delim).map((cell) => cell.trim().replace(/^"|"$/g, ""));
  const headers = splitRow(lines[0]);
  const seriesNames = headers.slice(1);
  const categories = [];
  const series = seriesNames.map((name) => ({ name: name || "Series", values: [] }));

  for (let i = 1; i < lines.length; i += 1) {
    const cols = splitRow(lines[i]);
    categories.push(cols[0] ?? `Row ${i}`);
    for (let s = 0; s < series.length; s += 1) {
      const num = Number(String(cols[s + 1] ?? "0").replace(/[%,$]/g, ""));
      series[s].values.push(Number.isFinite(num) ? num : 0);
    }
  }
  return { categories, series };
}

export function serializeTabularData(categories = [], series = [], delim = "\t") {
  const header = ["Category", ...series.map((s, i) => s.name ?? `Series ${i + 1}`)].join(delim);
  const rows = categories.map((cat, ri) => [cat, ...series.map((s) => s.values?.[ri] ?? 0)].join(delim));
  return [header, ...rows].join("\n");
}

export function computeChartAnnotations(series = [], options = {}) {
  const all = series.flatMap((s) => (s.values ?? []).map((v) => Number(v))).filter(Number.isFinite);
  const avg = all.length > 0 ? all.reduce((a, b) => a + b, 0) / all.length : 0;
  let peakVal = -Infinity;
  let peakIndex = 0;
  const primary = series[0]?.values ?? [];
  primary.forEach((v, i) => {
    const n = Number(v);
    if (Number.isFinite(n) && n > peakVal) {
      peakVal = n;
      peakIndex = i;
    }
  });
  return {
    targetValue: Number.isFinite(Number(options.targetValue)) ? Number(options.targetValue) : null,
    targetLabel: options.targetLabel ?? "Target",
    showAverage: options.showAverage === true,
    averageValue: Number(avg.toFixed(2)),
    showPeak: options.showPeak === true && Number.isFinite(peakVal),
    peak: Number.isFinite(peakVal) ? { index: peakIndex, value: peakVal } : null,
    notes: Array.isArray(options.annotations) ? options.annotations : [],
  };
}

export function renderAdvancedChartSvg(spec, opts = {}) {
  const w = Math.max(240, Number(opts.width ?? 640));
  const h = Math.max(180, Number(opts.height ?? 360));
  const type = String(spec?.chartType ?? "bar").toLowerCase();
  const categories = spec?.categories ?? ["Q1", "Q2", "Q3", "Q4"];
  const series = spec?.series ?? [{ name: "Value", values: [30, 45, 38, 62] }];
  const palette = spec?.palette ?? ["#2563EB", "#0EA5E9", "#10B981", "#F59E0B", "#8B5CF6", "#EC4899"];
  const dark = spec?.dark === true;
  const fg = dark ? "#F8FAFC" : "#0F172A";
  const muted = dark ? "#94A3B8" : "#64748B";
  const bg = dark ? "#0F172A" : "#FFFFFF";
  const ann = computeChartAnnotations(series, spec);

  const padL = 52;
  const padR = 24;
  const padT = spec?.title ? 40 : 20;
  const padB = 42;
  const plotW = w - padL - padR;
  const plotH = h - padT - padB;
  let body = "";

  if (type === "radar") {
    const cx = w / 2;
    const cy = padT + plotH / 2 + 6;
    const r = Math.min(plotW, plotH) * 0.4;
    const n = Math.max(3, categories.length);
    const maxV = Math.max(1, ...series.flatMap((s) => s.values ?? []).map(Number));
    const rings = [0.25, 0.5, 0.75, 1].map((t) => {
      const pts = [...Array(n).keys()].map((i) => {
        const a = (Math.PI * 2 * i) / n - Math.PI / 2;
        return `${(cx + r * t * Math.cos(a)).toFixed(1)},${(cy + r * t * Math.sin(a)).toFixed(1)}`;
      }).join(" ");
      return `<polygon points="${pts}" fill="none" stroke="${muted}" stroke-opacity="0.25"/>`;
    }).join("");
    const polys = series.map((s, si) => {
      const col = esc(palette[si % palette.length]);
      const pts = categories.map((_, i) => {
        const a = (Math.PI * 2 * i) / n - Math.PI / 2;
        const frac = Math.max(0, Number(s.values?.[i] ?? 0)) / maxV;
        return `${(cx + r * frac * Math.cos(a)).toFixed(1)},${(cy + r * frac * Math.sin(a)).toFixed(1)}`;
      }).join(" ");
      return `<polygon points="${pts}" fill="${col}" fill-opacity="0.22" stroke="${col}" stroke-width="2"/>`;
    }).join("");
    const labels = categories.map((cat, i) => {
      const a = (Math.PI * 2 * i) / n - Math.PI / 2;
      const lx = cx + (r + 18) * Math.cos(a);
      const ly = cy + (r + 18) * Math.sin(a);
      return `<text x="${lx.toFixed(1)}" y="${ly.toFixed(1)}" text-anchor="middle" fill="${muted}" font-size="11">${esc(cat)}</text>`;
    }).join("");
    body = `${rings}${polys}${labels}`;
  } else if (type === "treemap") {
    const vals = (series[0]?.values ?? []).map((v, i) => ({ label: categories[i] ?? `Item ${i + 1}`, val: Math.max(0.1, Number(v) || 0.1) }));
    const total = vals.reduce((a, b) => a + b.val, 0) || 1;
    let curX = padL;
    body = vals.map((item, i) => {
      const bw = (item.val / total) * plotW;
      const col = esc(palette[i % palette.length]);
      const rect = `<rect x="${curX.toFixed(1)}" y="${padT}" width="${Math.max(4, bw - 3).toFixed(1)}" height="${plotH}" rx="6" fill="${col}" fill-opacity="0.88"/>`
        + `<text x="${(curX + bw / 2).toFixed(1)}" y="${(padT + plotH / 2).toFixed(1)}" text-anchor="middle" fill="#FFFFFF" font-size="12" font-weight="700">${esc(item.label)}</text>`;
      curX += bw;
      return rect;
    }).join("");
  } else if (type === "gauge") {
    const val = Math.max(0, Math.min(100, Number(series[0]?.values?.[0] ?? 75)));
    const cx = w / 2;
    const cy = padT + plotH * 0.78;
    const r = Math.min(plotW * 0.42, plotH * 0.68);
    const endA = Math.PI + (val / 100) * Math.PI;
    const x1 = cx - r, y1 = cy;
    const x2 = cx + r * Math.cos(endA), y2 = cy + r * Math.sin(endA);
    body = `<path d="M ${x1} ${y1} A ${r} ${r} 0 0 1 ${cx + r} ${cy}" fill="none" stroke="${muted}" stroke-opacity="0.22" stroke-width="20" stroke-linecap="round"/>`
      + `<path d="M ${x1} ${y1} A ${r} ${r} 0 0 1 ${x2.toFixed(1)} ${y2.toFixed(1)}" fill="none" stroke="${esc(palette[0])}" stroke-width="20" stroke-linecap="round"/>`
      + `<text x="${cx}" y="${cy - 10}" text-anchor="middle" fill="${fg}" font-size="32" font-weight="800">${val}%</text>`;
  } else if (type === "waterfall") {
    const vals = (series[0]?.values ?? []).map(Number);
    let running = 0;
    const steps = vals.map((v, i) => {
      const start = running;
      running += v;
      return { label: categories[i] ?? `S${i + 1}`, start, end: running, delta: v };
    });
    const maxV = Math.max(1, ...steps.flatMap((s) => [Math.abs(s.start), Math.abs(s.end)]));
    const slotW = plotW / Math.max(1, steps.length);
    body = steps.map((s, i) => {
      const bx = padL + i * slotW + slotW * 0.18;
      const bw = slotW * 0.64;
      const yTop = padT + plotH - (Math.max(s.start, s.end) / maxV) * plotH;
      const yBot = padT + plotH - (Math.min(s.start, s.end) / maxV) * plotH;
      const col = s.delta >= 0 ? "#10B981" : "#EF4444";
      return `<rect x="${bx.toFixed(1)}" y="${yTop.toFixed(1)}" width="${bw.toFixed(1)}" height="${Math.max(4, yBot - yTop).toFixed(1)}" rx="3" fill="${col}"/>`
        + `<text x="${(bx + bw / 2).toFixed(1)}" y="${padT + plotH + 18}" text-anchor="middle" fill="${muted}" font-size="11">${esc(s.label)}</text>`;
    }).join("");
  } else if (type === "scatter" || type === "bubble") {
    const maxY = Math.max(1, ...series.flatMap((s) => s.values ?? []).map(Number));
    const maxX = Math.max(1, categories.length);
    body = series.map((s, si) => {
      const col = esc(palette[si % palette.length]);
      return (s.values ?? []).map((v, i) => {
        const px = padL + ((Number(s.xValues?.[i] ?? i + 1)) / maxX) * plotW;
        const py = padT + plotH - (Number(v) / maxY) * plotH;
        const rad = type === "bubble" ? Math.max(6, Math.min(22, Number(s.sizes?.[i] ?? 10))) : 5.5;
        return `<circle cx="${px.toFixed(1)}" cy="${py.toFixed(1)}" r="${rad}" fill="${col}" fill-opacity="0.72" stroke="#FFFFFF" stroke-width="1.2"/>`;
      }).join("");
    }).join("");
  } else {
    const slotW = plotW / Math.max(1, categories.length);
    const barW = slotW * 0.56;
    const totals = categories.map((_, ci) => series.reduce((acc, s) => acc + Math.max(0, Number(s.values?.[ci] ?? 0)), 0) || 1);
    const maxV = type === "stacked-bar-100" ? 100 : Math.max(1, ...totals);
    const rects = categories.map((cat, ci) => {
      let accY = padT + plotH;
      const bx = padL + ci * slotW + slotW * 0.22;
      const segs = series.map((s, si) => {
        const raw = Math.max(0, Number(s.values?.[ci] ?? 0));
        const val = type === "stacked-bar-100" ? (raw / totals[ci]) * 100 : raw;
        const sh = (val / maxV) * plotH;
        accY -= sh;
        return `<rect x="${bx.toFixed(1)}" y="${accY.toFixed(1)}" width="${barW.toFixed(1)}" height="${Math.max(1, sh).toFixed(1)}" fill="${esc(palette[si % palette.length])}"/>`;
      }).join("");
      return `${segs}<text x="${(bx + barW / 2).toFixed(1)}" y="${padT + plotH + 18}" text-anchor="middle" fill="${muted}" font-size="11">${esc(cat)}</text>`;
    }).join("");
    body = rects;
    if (ann.targetValue !== null) {
      const ty = padT + plotH - (ann.targetValue / maxV) * plotH;
      body += `<line x1="${padL}" y1="${ty.toFixed(1)}" x2="${padL + plotW}" y2="${ty.toFixed(1)}" stroke="#EF4444" stroke-dasharray="5 4" stroke-width="1.5"/>`;
    }
    if (ann.showAverage) {
      const ay = padT + plotH - (ann.averageValue / maxV) * plotH;
      body += `<line x1="${padL}" y1="${ay.toFixed(1)}" x2="${padL + plotW}" y2="${ay.toFixed(1)}" stroke="#F59E0B" stroke-dasharray="3 3" stroke-width="1.5"/>`;
    }
  }

  const titleSvg = spec?.title ? `<text x="${padL}" y="24" fill="${fg}" font-size="15" font-weight="700">${esc(spec.title)}</text>` : "";
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><rect width="${w}" height="${h}" fill="${bg}" rx="8"/>${titleSvg}${body}</svg>`;
}
