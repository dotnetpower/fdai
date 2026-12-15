/** HTML 1:1 parity renderers for native OOXML table, chart (SVG), and vectorPath primitives. */
import { escXml, inToPx, normHex } from "../xml-utils.mjs";

function hexCss(col, fallback = "#0F172A") {
  if (!col) return fallback;
  if (typeof col === "object" && col.color) return `#${normHex(col.color)}`;
  return `#${normHex(col)}`;
}

export function renderTableHtml(prim, metaAttrs, theme) {
  const left = inToPx(prim.x ?? 0.72);
  const top = inToPx(prim.y ?? 1.6);
  const width = inToPx(prim.w ?? 11.89);
  const height = inToPx(prim.h ?? 4.8);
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
      return `<th style="background:${headerBg};color:${headerCol};text-align:${align};padding:8px 10px;border:1px solid ${borderCol};font-weight:700;font-size:15px;">${escXml(label)}</th>`;
    }).join("")}</tr></thead>`
    : "";

  const tbody = `<tbody>${rows.map((row, ri) => {
    const cells = Array.isArray(row) ? row : (row.cells ?? []);
    const bg = row?.fill ? hexCss(row.fill) : (prim.zebra !== false && ri % 2 === 1 ? zebraBg : baseBg);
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
      return `<td${cs}${rs} style="background:${cellBg};color:${cellCol};text-align:${align};font-weight:${fw};padding:7px 10px;border:1px solid ${borderCol};font-size:14px;">${escXml(c.text ?? c.label ?? "")}</td>`;
    }).join("");
    return `<tr>${tds}</tr>`;
  }).join("")}</tbody>`;

  const ff = theme?.fonts?.sansBody ?? "Pretendard";
  return `<div class="ps-el ps-table" ${metaAttrs} style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;overflow:hidden;border-radius:8px;">
    <table style="width:100%;height:100%;border-collapse:collapse;font-family:'${escXml(ff)}',sans-serif;">${thead}${tbody}</table>
  </div>`;
}

export function renderChartHtml(prim, metaAttrs, theme) {
  const left = inToPx(prim.x ?? 0.72);
  const top = inToPx(prim.y ?? 1.6);
  const width = Math.max(120, Math.round(inToPx(prim.w ?? 11.89)));
  const height = Math.max(90, Math.round(inToPx(prim.h ?? 4.8)));
  const type = String(prim.chartType ?? "bar").toLowerCase();
  const categories = prim.categories ?? ["Q1", "Q2", "Q3", "Q4"];
  const series = prim.series ?? [{ name: "Value", values: [25, 40, 58, 72] }];
  const palette = prim.palette ?? theme?.chartPalette ?? ["2563EB", "0EA5E9", "10B981", "F59E0B", "8B5CF6", "EC4899"];
  const dark = prim.dark === true;
  const fg = dark ? "#E2E8F0" : "#1E293B";
  const muted = dark ? "#94A3B8" : "#64748B";
  const grid = dark ? "rgba(148,163,184,0.22)" : "rgba(100,116,139,0.2)";

  const padL = 48;
  const padR = 20;
  const padT = prim.title ? 38 : 18;
  const padB = 42;
  const plotW = Math.max(40, width - padL - padR);
  const plotH = Math.max(40, height - padT - padB);

  const allVals = series.flatMap((s) => (s.values ?? []).map((v) => Number(v) || 0));
  const maxVal = Math.max(1, ...allVals);
  let bodySvg = "";

  if (type === "doughnut" || type === "pie" || type === "gauge") {
    const cx = width / 2;
    const cy = padT + plotH / 2;
    const r = Math.min(plotW, plotH) * 0.42;
    const vals = (series[0]?.values ?? [1]).map((v) => Math.max(0, Number(v) || 0));
    const total = vals.reduce((a, b) => a + b, 0) || 1;
    let angle = -Math.PI / 2;
    const slices = vals.map((v, i) => {
      const sweep = (v / total) * Math.PI * 2;
      const x1 = cx + r * Math.cos(angle);
      const y1 = cy + r * Math.sin(angle);
      angle += sweep;
      const x2 = cx + r * Math.cos(angle);
      const y2 = cy + r * Math.sin(angle);
      const large = sweep > Math.PI ? 1 : 0;
      const col = hexCss(palette[i % palette.length]);
      return `<path d="M ${cx} ${cy} L ${x1.toFixed(1)} ${y1.toFixed(1)} A ${r.toFixed(1)} ${r.toFixed(1)} 0 ${large} 1 ${x2.toFixed(1)} ${y2.toFixed(1)} Z" fill="${col}"/>`;
    }).join("");
    const hole = type === "pie" ? "" : `<circle cx="${cx}" cy="${cy}" r="${(r * 0.56).toFixed(1)}" fill="${dark ? "#0F172A" : "#FFFFFF"}"/>`;
    bodySvg = `${slices}${hole}`;
  } else if (type === "line" || type === "area") {
    const stepX = categories.length > 1 ? plotW / (categories.length - 1) : plotW;
    bodySvg = series.map((s, si) => {
      const col = hexCss(s.color ?? palette[si % palette.length]);
      const pts = categories.map((_, ci) => {
        const v = Number(s.values?.[ci] ?? 0);
        const x = padL + ci * stepX;
        const y = padT + plotH - (v / maxVal) * plotH;
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      });
      const area = type === "area"
        ? `<polygon points="${padL},${padT + plotH} ${pts.join(" ")} ${padL + plotW},${padT + plotH}" fill="${col}" fill-opacity="0.16"/>`
        : "";
      return `${area}<polyline points="${pts.join(" ")}" fill="none" stroke="${col}" stroke-width="2.6" stroke-linejoin="round" stroke-linecap="round"/>`;
    }).join("");
  } else {
    const groupW = plotW / Math.max(1, categories.length);
    const barW = Math.max(6, (groupW * 0.68) / Math.max(1, series.length));
    const bars = [];
    categories.forEach((cat, ci) => {
      const gx = padL + ci * groupW + groupW * 0.16;
      series.forEach((s, si) => {
        const v = Math.max(0, Number(s.values?.[ci] ?? 0));
        const bh = (v / maxVal) * plotH;
        const bx = gx + si * barW;
        const by = padT + plotH - bh;
        const col = hexCss(s.color ?? palette[si % palette.length]);
        bars.push(`<rect x="${bx.toFixed(1)}" y="${by.toFixed(1)}" width="${(barW - 2).toFixed(1)}" height="${bh.toFixed(1)}" rx="3" fill="${col}"/>`);
      });
      bars.push(`<text x="${(padL + ci * groupW + groupW / 2).toFixed(1)}" y="${padT + plotH + 18}" text-anchor="middle" fill="${muted}" font-size="11">${escXml(String(cat))}</text>`);
    });
    const gridLines = [0, 0.25, 0.5, 0.75, 1].map((t) => {
      const gy = padT + plotH - t * plotH;
      return `<line x1="${padL}" y1="${gy.toFixed(1)}" x2="${padL + plotW}" y2="${gy.toFixed(1)}" stroke="${grid}" stroke-width="1"/>`;
    }).join("");
    bodySvg = `${gridLines}${bars.join("")}`;
  }

  const titleSvg = prim.title
    ? `<text x="${padL}" y="24" fill="${fg}" font-size="15" font-weight="700">${escXml(prim.title)}</text>`
    : "";

  const targetLine = Number.isFinite(Number(prim.targetValue))
    ? (() => {
      const ty = padT + plotH - (Number(prim.targetValue) / maxVal) * plotH;
      return `<line x1="${padL}" y1="${ty.toFixed(1)}" x2="${padL + plotW}" y2="${ty.toFixed(1)}" stroke="#EF4444" stroke-width="1.5" stroke-dasharray="5 4"/>`;
    })()
    : "";

  return `<svg class="ps-el ps-chart" ${metaAttrs} viewBox="0 0 ${width} ${height}" style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;">${titleSvg}${bodySvg}${targetLine}</svg>`;
}

export function renderVectorPathHtml(prim, metaAttrs) {
  const left = inToPx(prim.x ?? 0);
  const top = inToPx(prim.y ?? 0);
  const width = Math.max(1, inToPx(prim.w ?? 1));
  const height = Math.max(1, inToPx(prim.h ?? 1));
  const vb = prim.viewBox ?? { x: 0, y: 0, w: 100, h: 100 };
  const fill = prim.fill && prim.fill !== "none" ? hexCss(prim.fill) : "none";
  const stroke = prim.border && prim.border !== "none" ? hexCss(prim.border) : "none";
  const sw = prim.border?.widthPt ? Number(prim.border.widthPt) * 1.33 : 1.5;
  const rot = Number(prim.rotationDeg) ? `transform:rotate(${Number(prim.rotationDeg)}deg);` : "";
  return `<svg class="ps-el ps-vector" ${metaAttrs} viewBox="${vb.x ?? 0} ${vb.y ?? 0} ${vb.w ?? 100} ${vb.h ?? 100}" preserveAspectRatio="none" style="left:${left}px;top:${top}px;width:${width}px;height:${height}px;${rot}"><path d="${escXml(prim.d ?? "")}" fill="${fill}" stroke="${stroke}" stroke-width="${sw}"/></svg>`;
}
