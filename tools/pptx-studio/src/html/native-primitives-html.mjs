/** HTML & SVG 1:1 parity renderers for native OOXML table, 12-type chart (SVG), and vectorPath primitives. */
import { attributesMarkup, cssKeyword, escXml, inToPx, normHex } from "../xml-utils.mjs";

function hexCss(col, fallback = "#0F172A") {
  if (!col) return fallback;
  const hex = typeof col === "object" ? col.color ?? col.hex : col;
  return `#${escXml(normHex(hex))}`;
}

function fmtNum(v, valueFormat = null) {
  const n = Number(v);
  if (!Number.isFinite(n)) return "0";
  if (valueFormat === "percent") return `${Math.round(n)}%`;
  if (valueFormat === "currency") {
    if (Math.abs(n) >= 1000000) return `$${(n / 1000000).toFixed(1)}M`;
    if (Math.abs(n) >= 1000) return `$${(n / 1000).toFixed(1)}k`;
    return `$${Math.round(n).toLocaleString("en-US")}`;
  }
  if (Math.abs(n) >= 1000000) return `${(n / 1000000).toFixed(1)}M`;
  if (Math.abs(n) >= 1000) return `${(n / 1000).toFixed(1)}k`;
  return Number.isInteger(n) ? String(n) : n.toFixed(1);
}

function buildLinearTrendlineSvg(values, xs, padT, plotH, minV, span, color) {
  const n = Math.min(values.length, xs.length);
  if (n < 2) return "";
  let sumX = 0;
  let sumY = 0;
  let sumXY = 0;
  let sumXX = 0;
  for (let i = 0; i < n; i += 1) {
    const y = Number(values[i] ?? 0);
    sumX += i;
    sumY += y;
    sumXY += i * y;
    sumXX += i * i;
  }
  const denom = n * sumXX - sumX * sumX;
  if (Math.abs(denom) < 1e-9) return "";
  const slope = (n * sumXY - sumX * sumY) / denom;
  const intercept = (sumY - slope * sumX) / n;
  const y0Val = intercept;
  const y1Val = intercept + slope * (n - 1);
  const y0 = Math.max(padT, Math.min(padT + plotH, padT + plotH - ((y0Val - minV) / span) * plotH));
  const y1 = Math.max(padT, Math.min(padT + plotH, padT + plotH - ((y1Val - minV) / span) * plotH));
  return `<line data-trendline="linear" x1="${xs[0].toFixed(1)}" y1="${y0.toFixed(1)}" x2="${xs[n - 1].toFixed(1)}" y2="${y1.toFixed(1)}" stroke="${escXml(color)}" stroke-width="2" stroke-dasharray="6 4" stroke-opacity="0.85"/>`;
}

export function renderTableHtml(prim, meta, theme) {
  const left = Number(inToPx(prim.x ?? 0.72));
  const top = Number(inToPx(prim.y ?? 1.6));
  const width = Number(inToPx(prim.w ?? 11.89));
  const height = Number(inToPx(prim.h ?? 4.8));
  const dark = prim.dark === true;
  const borderCol = hexCss(prim.borderColor ?? (dark ? "334155" : "CBD5E1"));
  const headerBg = hexCss(prim.headerFill ?? (dark ? "1E293B" : "0F172A"));
  const headerCol = hexCss(prim.headerColor ?? "FFFFFF");
  const zebraBg = hexCss(prim.zebraFill ?? (dark ? "111827" : "F8FAFC"));
  const baseBg = hexCss(prim.rowFill ?? (dark ? "0B1220" : "FFFFFF"));
  const textCol = hexCss(prim.textColor ?? (dark ? "F8FAFC" : "0F172A"));

  const columns = Array.isArray(prim.columns) ? prim.columns : [];
  const rows = Array.isArray(prim.rows) ? prim.rows : [];
  const showHeader = columns.length > 0 && prim.showHeader !== false;

  const thead = showHeader
    ? `<thead><tr>${columns.map((c) => {
      const label = typeof c === "string" ? c : (c.label ?? c.title ?? "");
      const align = typeof c === "object" ? (c.align ?? "left") : "left";
      return `<th style="background:${headerBg};color:${headerCol};text-align:${escXml(cssKeyword(align))};padding:8px 10px;border:1px solid ${borderCol};font-weight:700;font-size:15px;">${escXml(label)}</th>`;
    }).join("")}</tr></thead>`
    : "";

  const tbody = `<tbody>${rows.map((row, ri) => {
    const cells = Array.isArray(row) ? row : (row.cells ?? []);
    // A plain array row has no fill of its own; `row.fill` would be Array.prototype.fill.
    const bg = !Array.isArray(row) && row?.fill ? hexCss(row.fill) : (prim.zebra !== false && ri % 2 === 1 ? zebraBg : baseBg);
    const tds = cells.map((raw, ci) => {
      const c = typeof raw === "object" && raw !== null ? raw : { text: String(raw ?? "") };
      if (c.hMerge || c.vMerge) return "";
      const cs = c.gridSpan > 1 ? ` colspan="${Math.round(c.gridSpan)}"` : "";
      const rs = c.rowSpan > 1 ? ` rowspan="${Math.round(c.rowSpan)}"` : "";
      const cellBg = c.fill ? hexCss(c.fill) : bg;
      const cellCol = c.color ? hexCss(c.color) : textCol;
      const colAlign = typeof columns[ci] === "object" ? columns[ci]?.align : undefined;
      const align = c.align ?? colAlign ?? "left";
      const fw = c.bold ? 700 : 400;
      return `<td${cs}${rs} style="background:${cellBg};color:${cellCol};text-align:${escXml(cssKeyword(align))};font-weight:${fw};padding:7px 10px;border:1px solid ${borderCol};font-size:14px;">${escXml(c.text ?? c.label ?? "")}</td>`;
    }).join("");
    return `<tr>${tds}</tr>`;
  }).join("")}</tbody>`;

  const ff = theme?.fonts?.sansBody ?? "Pretendard";
  return `<div class="ps-el ps-table" ${attributesMarkup(meta)} style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;overflow:hidden;border-radius:8px;">
    <table style="width:100%;height:100%;border-collapse:collapse;font-family:${escXml(ff)},sans-serif;">${thead}${tbody}</table>
  </div>`;
}

/** Shared pure-SVG 12-type chart generator used by both HTML Canvas and 4K SVG Scene Exporter. */
export function renderChartSvgMarkup(prim, widthPx, heightPx, theme) {
  const width = Number(widthPx);
  const height = Number(heightPx);
  const type = String(prim.chartType ?? "bar").toLowerCase();
  const categories = Array.isArray(prim.categories) && prim.categories.length > 0 ? prim.categories : ["Q1", "Q2", "Q3", "Q4"];
  const series = Array.isArray(prim.series) && prim.series.length > 0 ? prim.series : [{ name: "Value", values: [25, 40, 58, 72] }];
  const palette = prim.palette ?? theme?.chartPalette ?? ["2563EB", "0EA5E9", "10B981", "F59E0B", "8B5CF6", "EC4899"];
  const dark = prim.dark === true;
  const fg = dark ? "#E2E8F0" : "#1E293B";
  const muted = dark ? "#94A3B8" : "#64748B";
  const grid = dark ? "rgba(148,163,184,0.22)" : "rgba(100,116,139,0.22)";
  const bgFill = dark ? "#0F172A" : "#FFFFFF";
  const ff = escXml(theme?.fonts?.sansBody ?? "Pretendard");
  const showLegend = prim.showLegend !== false;
  const showDataLabels = prim.showDataLabels === true;

  const valueFormat = prim.valueFormat ?? null;
  const hasSecondaryAxis = type === "combo" && prim.secondaryAxis === true && series.length >= 2;
  const padL = type === "hbar" ? 92 : 52;
  const padR = hasSecondaryAxis ? 54 : 24;
  const padT = prim.title ? 40 : 20;
  const padB = showLegend ? 54 : 34;
  const plotW = Math.max(60, width - padL - padR);
  const plotH = Math.max(50, height - padT - padB);

  const allVals = series.flatMap((s) => (s.values ?? []).map((v) => Number(v) || 0));
  const rawMax = Math.max(1, ...allVals);
  const rawMin = Math.min(0, ...allVals);
  const rangeSpan = Math.max(1e-6, rawMax - rawMin);

  let gridSvg = "";
  let bodySvg = "";
  let axisSvg = "";

  const drawHorizontalGrid = (minV, maxV, isPct = false) => {
    const ticks = 4;
    const out = [];
    for (let t = 0; t <= ticks; t += 1) {
      const ratio = t / ticks;
      const y = padT + plotH - ratio * plotH;
      const val = minV + ratio * (maxV - minV);
      out.push(`<line x1="${padL}" y1="${y.toFixed(1)}" x2="${padL + plotW}" y2="${y.toFixed(1)}" stroke="${grid}" stroke-width="1"/>`);
      out.push(`<text x="${padL - 8}" y="${(y + 4).toFixed(1)}" text-anchor="end" fill="${muted}" font-size="11" font-family="${ff},sans-serif">${isPct ? `${Math.round(val)}%` : escXml(fmtNum(val, valueFormat))}</text>`);
    }
    return out.join("");
  };

  if (type === "doughnut" || type === "pie" || type === "gauge") {
    const cx = width / 2;
    const cy = padT + plotH / 2;
    const r = Math.min(plotW, plotH) * 0.43;
    const vals = (series[0]?.values ?? [1]).map((v) => Math.max(0, Number(v) || 0));
    const total = vals.reduce((a, b) => a + b, 0) || 1;
    let angle = type === "gauge" ? Math.PI : -Math.PI / 2;
    const fullSweep = type === "gauge" ? Math.PI : Math.PI * 2;
    const slices = vals.map((v, i) => {
      const sweep = Math.min(fullSweep - 0.0001, (v / total) * fullSweep);
      const x1 = cx + r * Math.cos(angle);
      const y1 = cy + r * Math.sin(angle);
      const midA = angle + sweep / 2;
      angle += sweep;
      const x2 = cx + r * Math.cos(angle);
      const y2 = cy + r * Math.sin(angle);
      const large = sweep > Math.PI ? 1 : 0;
      const col = hexCss(palette[i % palette.length]);
      const lbl = showDataLabels && sweep > 0.25
        ? `<text x="${(cx + r * 0.72 * Math.cos(midA)).toFixed(1)}" y="${(cy + r * 0.72 * Math.sin(midA)).toFixed(1)}" text-anchor="middle" fill="#FFFFFF" font-size="11" font-weight="700">${Math.round((v / total) * 100)}%</text>`
        : "";
      return `<path d="M ${cx.toFixed(1)} ${cy.toFixed(1)} L ${x1.toFixed(1)} ${y1.toFixed(1)} A ${r.toFixed(1)} ${r.toFixed(1)} 0 ${large} 1 ${x2.toFixed(1)} ${y2.toFixed(1)} Z" fill="${col}"/>${lbl}`;
    }).join("");
    const hole = type === "pie" ? "" : `<circle cx="${cx.toFixed(1)}" cy="${cy.toFixed(1)}" r="${(r * (type === "gauge" ? 0.64 : 0.56)).toFixed(1)}" fill="${bgFill}"/>`;
    const centerVal = type === "gauge"
      ? `<text x="${cx.toFixed(1)}" y="${(cy + 6).toFixed(1)}" text-anchor="middle" fill="${fg}" font-size="22" font-weight="700">${escXml(fmtNum(vals[0] ?? 0))}</text>`
      : "";
    bodySvg = `${slices}${hole}${centerVal}`;
  } else if (type === "radar") {
    const cx = width / 2;
    const cy = padT + plotH / 2;
    const r = Math.min(plotW, plotH) * 0.4;
    const n = Math.max(3, categories.length);
    const rings = [0.25, 0.5, 0.75, 1.0].map((frac) => {
      const pts = [...Array(n).keys()].map((i) => {
        const a = -Math.PI / 2 + (i * Math.PI * 2) / n;
        return `${(cx + r * frac * Math.cos(a)).toFixed(1)},${(cy + r * frac * Math.sin(a)).toFixed(1)}`;
      }).join(" ");
      return `<polygon points="${pts}" fill="none" stroke="${grid}" stroke-width="1"/>`;
    }).join("");
    const spokes = categories.map((cat, i) => {
      const a = -Math.PI / 2 + (i * Math.PI * 2) / n;
      const lx = cx + (r + 16) * Math.cos(a);
      const ly = cy + (r + 16) * Math.sin(a);
      return `<line x1="${cx.toFixed(1)}" y1="${cy.toFixed(1)}" x2="${(cx + r * Math.cos(a)).toFixed(1)}" y2="${(cy + r * Math.sin(a)).toFixed(1)}" stroke="${grid}" stroke-width="1"/><text x="${lx.toFixed(1)}" y="${(ly + 4).toFixed(1)}" text-anchor="middle" fill="${muted}" font-size="11" font-family="${ff},sans-serif">${escXml(String(cat))}</text>`;
    }).join("");
    gridSvg = `${rings}${spokes}`;
    bodySvg = series.map((s, si) => {
      const col = hexCss(s.color ?? palette[si % palette.length]);
      const pts = [...Array(n).keys()].map((i) => {
        const v = Math.max(0, Number(s.values?.[i] ?? 0));
        const a = -Math.PI / 2 + (i * Math.PI * 2) / n;
        const rad = (v / rawMax) * r;
        return `${(cx + rad * Math.cos(a)).toFixed(1)},${(cy + rad * Math.sin(a)).toFixed(1)}`;
      }).join(" ");
      return `<polygon points="${pts}" fill="${col}" fill-opacity="0.2" stroke="${col}" stroke-width="2.2"/>`;
    }).join("");
  } else if (type === "scatter") {
    const allX = series.flatMap((s) => categories.map((_, ri) => Number(s.xValues?.[ri] ?? ri + 1)));
    const minX = Math.min(0, ...allX);
    const maxX = Math.max(1, ...allX);
    const spanX = Math.max(1e-6, maxX - minX);
    gridSvg = drawHorizontalGrid(rawMin, rawMax);
    bodySvg = series.map((s, si) => {
      const col = hexCss(s.color ?? palette[si % palette.length]);
      const dots = categories.map((_, ri) => {
        const xv = Number(s.xValues?.[ri] ?? ri + 1);
        const yv = Number(s.values?.[ri] ?? 0);
        const cx = padL + ((xv - minX) / spanX) * plotW;
        const cy = padT + plotH - ((yv - rawMin) / rangeSpan) * plotH;
        const lbl = showDataLabels ? `<text x="${cx.toFixed(1)}" y="${(cy - 8).toFixed(1)}" text-anchor="middle" fill="${fg}" font-size="10">${escXml(fmtNum(yv))}</text>` : "";
        return `<circle cx="${cx.toFixed(1)}" cy="${cy.toFixed(1)}" r="5" fill="${col}" stroke="${bgFill}" stroke-width="1.5"/>${lbl}`;
      }).join("");
      return dots;
    }).join("");
    axisSvg = `<line x1="${padL}" y1="${padT + plotH}" x2="${padL + plotW}" y2="${padT + plotH}" stroke="${muted}" stroke-width="1"/>`;
  } else if (type === "hbar") {
    const rowH = plotH / Math.max(1, categories.length);
    const barH = Math.max(6, (rowH * 0.68) / Math.max(1, series.length));
    const bars = [];
    categories.forEach((cat, ci) => {
      const gy = padT + ci * rowH + rowH * 0.16;
      axisSvg += `<text x="${padL - 8}" y="${(padT + (ci + 0.55) * rowH).toFixed(1)}" text-anchor="end" fill="${muted}" font-size="11" font-family="${ff},sans-serif">${escXml(String(cat))}</text>`;
      series.forEach((s, si) => {
        const v = Math.max(0, Number(s.values?.[ci] ?? 0));
        const bw = (v / rawMax) * plotW;
        const y = gy + si * barH;
        const col = hexCss(s.color ?? palette[si % palette.length]);
        bars.push(`<rect x="${padL}" y="${y.toFixed(1)}" width="${bw.toFixed(1)}" height="${Math.max(4, barH - 2).toFixed(1)}" rx="3" fill="${col}"/>`);
        if (showDataLabels) {
          bars.push(`<text x="${(padL + bw + 5).toFixed(1)}" y="${(y + barH * 0.72).toFixed(1)}" fill="${fg}" font-size="10" font-weight="600">${escXml(fmtNum(v))}</text>`);
        }
      });
    });
    for (let t = 0; t <= 4; t += 1) {
      const x = padL + (t / 4) * plotW;
      gridSvg += `<line x1="${x.toFixed(1)}" y1="${padT}" x2="${x.toFixed(1)}" y2="${padT + plotH}" stroke="${grid}" stroke-width="1"/>`;
      gridSvg += `<text x="${x.toFixed(1)}" y="${padT + plotH + 15}" text-anchor="middle" fill="${muted}" font-size="10">${escXml(fmtNum((rawMax * t) / 4))}</text>`;
    }
    bodySvg = bars.join("");
  } else if (type === "stacked-bar" || type === "stacked-bar-100" || type === "stacked100") {
    const isPct = type === "stacked-bar-100" || type === "stacked100";
    const totals = categories.map((_, ci) => series.reduce((sum, s) => sum + Math.max(0, Number(s.values?.[ci] ?? 0)), 0) || 1);
    const maxStack = isPct ? 100 : Math.max(1, ...totals);
    gridSvg = drawHorizontalGrid(0, maxStack, isPct);
    const groupW = plotW / Math.max(1, categories.length);
    const barW = Math.max(10, groupW * 0.56);
    const bars = [];
    categories.forEach((cat, ci) => {
      const x = padL + ci * groupW + (groupW - barW) / 2;
      let acc = 0;
      series.forEach((s, si) => {
        const rawV = Math.max(0, Number(s.values?.[ci] ?? 0));
        const val = isPct ? (rawV / totals[ci]) * 100 : rawV;
        const bh = (val / maxStack) * plotH;
        const y = padT + plotH - ((acc + val) / maxStack) * plotH;
        acc += val;
        const col = hexCss(s.color ?? palette[si % palette.length]);
        bars.push(`<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${barW.toFixed(1)}" height="${Math.max(1, bh).toFixed(1)}" fill="${col}"/>`);
      });
      axisSvg += `<text x="${(x + barW / 2).toFixed(1)}" y="${padT + plotH + 16}" text-anchor="middle" fill="${muted}" font-size="11" font-family="${ff},sans-serif">${escXml(String(cat))}</text>`;
    });
    bodySvg = bars.join("");
  } else if (type === "line" || type === "area") {
    gridSvg = drawHorizontalGrid(rawMin, rawMax);
    const stepX = categories.length > 1 ? plotW / (categories.length - 1) : plotW;
    bodySvg = series.map((s, si) => {
      const col = hexCss(s.color ?? palette[si % palette.length]);
      const coords = categories.map((_, ci) => {
        const v = Number(s.values?.[ci] ?? 0);
        return { x: padL + ci * stepX, y: padT + plotH - ((v - rawMin) / rangeSpan) * plotH, v };
      });
      const pts = coords.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`);
      const baseY = padT + plotH - ((0 - rawMin) / rangeSpan) * plotH;
      const area = type === "area"
        ? `<polygon points="${padL},${baseY.toFixed(1)} ${pts.join(" ")} ${padL + plotW},${baseY.toFixed(1)}" fill="${col}" fill-opacity="0.18"/>`
        : "";
      const dots = coords.map((p) => {
        const lbl = showDataLabels ? `<text x="${p.x.toFixed(1)}" y="${(p.y - 8).toFixed(1)}" text-anchor="middle" fill="${fg}" font-size="10">${escXml(fmtNum(p.v))}</text>` : "";
        return `<circle cx="${p.x.toFixed(1)}" cy="${p.y.toFixed(1)}" r="3.5" fill="${col}" stroke="${bgFill}" stroke-width="1.2"/>${lbl}`;
      }).join("");
      return `${area}<polyline points="${pts.join(" ")}" fill="none" stroke="${col}" stroke-width="2.6" stroke-linejoin="round" stroke-linecap="round"/>${dots}`;
    }).join("");
    axisSvg = categories.map((cat, ci) => `<text x="${(padL + ci * stepX).toFixed(1)}" y="${padT + plotH + 16}" text-anchor="middle" fill="${muted}" font-size="11" font-family="${ff},sans-serif">${escXml(String(cat))}</text>`).join("");
  } else if (type === "combo" && series.length >= 2) {
    const barSeries = series[0];
    const barVals = (barSeries.values ?? []).map((v) => Number(v) || 0);
    const pMin = hasSecondaryAxis ? Math.min(0, ...barVals) : rawMin;
    const pMax = hasSecondaryAxis ? Math.max(1, ...barVals) : rawMax;
    const pSpan = Math.max(1e-6, pMax - pMin);
    const lineVals = series.slice(1).flatMap((s) => (s.values ?? []).map((v) => Number(v) || 0));
    const sMin = hasSecondaryAxis ? Math.min(0, ...lineVals) : pMin;
    const sMax = hasSecondaryAxis ? Math.max(1, ...lineVals) : pMax;
    const sSpan = Math.max(1e-6, sMax - sMin);
    gridSvg = drawHorizontalGrid(pMin, pMax);
    if (hasSecondaryAxis) {
      const rTicks = [];
      for (let t = 0; t <= 4; t += 1) {
        const ratio = t / 4;
        const y = padT + plotH - ratio * plotH;
        const val = sMin + ratio * (sMax - sMin);
        rTicks.push(`<text x="${(padL + plotW + 8).toFixed(1)}" y="${(y + 4).toFixed(1)}" text-anchor="start" fill="${muted}" font-size="11" font-family="${ff},sans-serif">${escXml(fmtNum(val))}</text>`);
      }
      axisSvg += `<g data-secondary-axis="true"><line x1="${(padL + plotW).toFixed(1)}" y1="${padT}" x2="${(padL + plotW).toFixed(1)}" y2="${padT + plotH}" stroke="${grid}" stroke-width="1"/>${rTicks.join("")}</g>`;
    }
    const groupW = plotW / Math.max(1, categories.length);
    const barW = Math.max(10, groupW * 0.48);
    const barCol = hexCss(barSeries.color ?? palette[0]);
    const centerXs = [];
    const bars = categories.map((cat, ci) => {
      const v = Math.max(0, Number(barSeries.values?.[ci] ?? 0));
      const bh = ((v - pMin) / pSpan) * plotH;
      const x = padL + ci * groupW + (groupW - barW) / 2;
      centerXs.push(x + barW / 2);
      const y = padT + plotH - bh;
      axisSvg += `<text x="${(x + barW / 2).toFixed(1)}" y="${padT + plotH + 16}" text-anchor="middle" fill="${muted}" font-size="11" font-family="${ff},sans-serif">${escXml(String(cat))}</text>`;
      return `<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${barW.toFixed(1)}" height="${Math.max(1, bh).toFixed(1)}" rx="3" fill="${barCol}" fill-opacity="0.88"/>`;
    }).join("");
    const lines = series.slice(1).map((s, si) => {
      const col = hexCss(s.color ?? palette[(si + 1) % palette.length]);
      const pts = categories.map((_, ci) => {
        const v = Number(s.values?.[ci] ?? 0);
        const x = padL + (ci + 0.5) * groupW;
        const y = padT + plotH - ((v - sMin) / sSpan) * plotH;
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      }).join(" ");
      return `<polyline points="${pts}" fill="none" stroke="${col}" stroke-width="2.8" stroke-linecap="round" stroke-linejoin="round"/>`;
    }).join("");
    const trend = prim.trendline === "linear"
      ? buildLinearTrendlineSvg(barSeries.values ?? [], centerXs, padT, plotH, pMin, pSpan, barCol)
      : "";
    bodySvg = `${bars}${lines}${trend}`;
  } else {
    gridSvg = drawHorizontalGrid(rawMin, rawMax);
    const groupW = plotW / Math.max(1, categories.length);
    const barW = Math.max(6, (groupW * 0.68) / Math.max(1, series.length));
    const zeroY = padT + plotH - ((0 - rawMin) / rangeSpan) * plotH;
    const bars = [];
    categories.forEach((cat, ci) => {
      const gx = padL + ci * groupW + groupW * 0.16;
      series.forEach((s, si) => {
        const v = Number(s.values?.[ci] ?? 0);
        const hPx = (Math.abs(v) / rangeSpan) * plotH;
        const y = v >= 0 ? zeroY - hPx : zeroY;
        const x = gx + si * barW;
        const col = hexCss(s.color ?? palette[si % palette.length]);
        bars.push(`<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${Math.max(4, barW - 2).toFixed(1)}" height="${Math.max(1, hPx).toFixed(1)}" rx="3" fill="${col}"/>`);
        if (showDataLabels) {
          bars.push(`<text x="${(x + (barW - 2) / 2).toFixed(1)}" y="${(y - 4).toFixed(1)}" text-anchor="middle" fill="${fg}" font-size="10" font-weight="600">${escXml(fmtNum(v, valueFormat))}</text>`);
        }
      });
      axisSvg += `<text x="${(padL + (ci + 0.5) * groupW).toFixed(1)}" y="${padT + plotH + 16}" text-anchor="middle" fill="${muted}" font-size="11" font-family="${ff},sans-serif">${escXml(String(cat))}</text>`;
    });
    const trendXs = categories.map((_, ci) => padL + (ci + 0.5) * groupW);
    const trendSvg = prim.trendline === "linear" && series[0]
      ? buildLinearTrendlineSvg(series[0].values ?? [], trendXs, padT, plotH, rawMin, rangeSpan, hexCss(series[0].color ?? palette[0]))
      : "";
    bodySvg = `${bars.join("")}${trendSvg}`;
  }

  const titleSvg = prim.title
    ? `<text x="${padL}" y="22" fill="${fg}" font-size="14" font-weight="700" font-family="${ff},sans-serif">${escXml(prim.title)}</text>`
    : "";

  let legendSvg = "";
  if (showLegend) {
    const items = (type === "pie" || type === "doughnut" || type === "gauge")
      ? categories.map((c, i) => ({ name: String(c), color: hexCss(palette[i % palette.length]) }))
      : series.map((s, si) => ({ name: String(s.name ?? `Series ${si + 1}`), color: hexCss(s.color ?? palette[si % palette.length]) }));
    const itemW = Math.min(130, Math.floor(plotW / Math.max(1, items.length)));
    const startX = padL + Math.max(0, (plotW - itemW * items.length) / 2);
    const ly = height - 14;
    legendSvg = items.map((it, idx) => {
      const ix = startX + idx * itemW;
      return `<rect x="${ix.toFixed(1)}" y="${(ly - 8).toFixed(1)}" width="10" height="10" rx="2" fill="${escXml(it.color)}"/><text x="${(ix + 14).toFixed(1)}" y="${ly}" fill="${muted}" font-size="11" font-family="${ff},sans-serif">${escXml(it.name.slice(0, 14))}</text>`;
    }).join("");
  }

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}" data-chart-type="${escXml(type)}">${titleSvg}${gridSvg}${bodySvg}${axisSvg}${legendSvg}</svg>`;
}

export function renderChartHtml(prim, meta, theme) {
  const left = Number(inToPx(prim.x ?? 0.72));
  const top = Number(inToPx(prim.y ?? 1.6));
  const width = Math.max(120, Math.round(inToPx(prim.w ?? 11.89)));
  const height = Math.max(90, Math.round(inToPx(prim.h ?? 4.8)));
  const svg = renderChartSvgMarkup(prim, width, height, theme);
  return `<div class="ps-el ps-chart" ${attributesMarkup(meta)} style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;">${svg}</div>`;
}

export function renderVectorPathHtml(prim, meta) {
  const left = Number(inToPx(prim.x ?? 1));
  const top = Number(inToPx(prim.y ?? 1));
  const width = Math.max(16, Math.round(inToPx(prim.w ?? 2)));
  const height = Math.max(16, Math.round(inToPx(prim.h ?? 2)));
  const fill = prim.fill && prim.fill !== "none" ? hexCss(prim.fill) : "none";
  const stroke = prim.stroke ? hexCss(prim.stroke.color ?? prim.stroke) : "none";
  const sw = Number(prim.stroke?.widthPt ?? 1.5);
  const vb = prim.viewBox ?? `0 0 ${width} ${height}`;
  return `<div class="ps-el ps-vector" ${attributesMarkup(meta)} style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;">
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="${escXml(vb)}" width="${width}" height="${height}">
      <path d="${escXml(prim.pathData ?? "")}" fill="${fill}" stroke="${stroke}" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round"/>
    </svg>
  </div>`;
}
