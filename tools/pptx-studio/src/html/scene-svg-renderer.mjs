/** Full-scene vector SVG renderer (1080p / 4K / dynamic aspect ratio) sharing 1:1 contracts with HTML Canvas and OOXML. */
import { resolveSlideDimensions } from "../ooxml/aspect-ratios.mjs";
import { escXml, inToPx, normHex, ptToPx } from "../xml-utils.mjs";
import { renderChartSvgMarkup } from "./native-primitives-html.mjs";

function svgHex(col, fallback = "#0F172A") {
  if (!col) return fallback;
  if (typeof col === "object") {
    const h = col.hex ?? col.color;
    return h ? `#${escXml(normHex(h))}` : fallback;
  }
  return `#${escXml(normHex(col))}`;
}

function svgAlpha(col, fallback = 1) {
  if (col && typeof col === "object" && Number.isFinite(col.alpha)) {
    return Math.max(0, Math.min(1, Number(col.alpha)));
  }
  return fallback;
}

function charWidthRatio(ch) {
  const code = ch.charCodeAt(0);
  if ((code >= 0x1100 && code <= 0x11FF) || (code >= 0x3000 && code <= 0x9FFF) || (code >= 0xAC00 && code <= 0xD7AF) || (code >= 0xFF00 && code <= 0xFFEF)) {
    return 1.0;
  }
  if ("ilI1.,;:!|()[] ".includes(ch)) return 0.36;
  if (ch >= "A" && ch <= "Z") return 0.66;
  return 0.56;
}

function wrapTextLines(text, maxWidthPx, fontPx, maxLines = 24) {
  const rawParagraphs = String(text ?? "").split(/\r?\n/);
  const lines = [];
  const limit = Math.max(24, maxWidthPx);

  for (const para of rawParagraphs) {
    if (!para) {
      lines.push("");
      continue;
    }
    let cur = "";
    let curW = 0;
    for (let i = 0; i < para.length; i += 1) {
      const ch = para[i];
      const w = charWidthRatio(ch) * fontPx;
      if (cur && curW + w > limit) {
        const lastSpace = cur.lastIndexOf(" ");
        if (lastSpace > Math.floor(cur.length * 0.45)) {
          lines.push(cur.slice(0, lastSpace));
          const rem = cur.slice(lastSpace + 1) + ch;
          cur = rem;
          curW = [...rem].reduce((acc, c) => acc + charWidthRatio(c) * fontPx, 0);
        } else {
          lines.push(cur);
          cur = ch;
          curW = w;
        }
        if (lines.length >= maxLines) return lines;
      } else {
        cur += ch;
        curW += w;
      }
    }
    if (cur) lines.push(cur);
    if (lines.length >= maxLines) return lines.slice(0, maxLines);
  }
  return lines;
}

function extractTextSpec(prim, theme) {
  if (Array.isArray(prim.paragraphs) && prim.paragraphs.length > 0) {
    const firstRun = prim.paragraphs[0]?.runs?.[0] ?? {};
    const text = prim.paragraphs
      .map((p) => (p.runs ?? []).map((r) => (typeof r === "string" ? r : (r.text ?? ""))).join(""))
      .join("\n");
    return {
      text,
      sizePt: Number(firstRun.sizePt ?? prim.sizePt ?? 14),
      bold: Boolean(firstRun.bold ?? prim.bold),
      color: svgHex(firstRun.color ?? prim.color ?? theme?.text?.onLightPrimary ?? "0F172A"),
      align: prim.paragraphs[0]?.align ?? prim.align ?? "left",
      valign: prim.valign ?? "top",
      lineHeight: Number(prim.lineHeight ?? 1.24),
    };
  }
  if (Array.isArray(prim.runs) && prim.runs.length > 0) {
    const first = typeof prim.runs[0] === "object" ? prim.runs[0] : {};
    const text = prim.runs.map((r) => (typeof r === "string" ? r : (r.text ?? ""))).join("");
    return {
      text,
      sizePt: Number(first.sizePt ?? prim.sizePt ?? 14),
      bold: Boolean(first.bold ?? prim.bold),
      color: svgHex(first.color ?? prim.color ?? theme?.text?.onLightPrimary ?? "0F172A"),
      align: prim.align ?? "left",
      valign: prim.valign ?? "top",
      lineHeight: Number(prim.lineHeight ?? 1.24),
    };
  }
  const raw = typeof prim.text === "object" && prim.text !== null ? prim.text : { text: String(prim.text ?? "") };
  return {
    text: String(raw.text ?? ""),
    sizePt: Number(raw.sizePt ?? prim.sizePt ?? 14),
    bold: Boolean(raw.bold ?? prim.bold),
    color: svgHex(raw.color ?? prim.color ?? theme?.text?.onLightPrimary ?? "0F172A"),
    align: raw.align ?? prim.align ?? "left",
    valign: raw.valign ?? prim.valign ?? "top",
    lineHeight: Number(raw.lineHeight ?? prim.lineHeight ?? 1.24),
  };
}

function resolveSvgFill(fill, defs, prefix) {
  if (!fill || fill === "none") return { fillAttr: "none", opacityAttr: "" };
  if (typeof fill === "string") return { fillAttr: svgHex(fill), opacityAttr: "" };
  if (fill.type === "linear" && Array.isArray(fill.stops) && fill.stops.length > 0) {
    const id = `${escXml(prefix)}-lg-${defs.length}`;
    const angle = Number(fill.angle ?? 135) % 360;
    const rad = (angle * Math.PI) / 180;
    const x2 = (50 + Math.cos(rad) * 50).toFixed(1);
    const y2 = (50 + Math.sin(rad) * 50).toFixed(1);
    const stops = fill.stops
      .map((s) => `<stop offset="${Math.round(Number(s.pos ?? s.offset ?? 0) * (Number(s.pos ?? s.offset ?? 0) <= 1 ? 100 : 1))}%" stop-color="${svgHex(s.color ?? s.hex)}" stop-opacity="${svgAlpha(s, 1)}"/>`)
      .join("");
    defs.push(`<linearGradient id="${id}" x1="0%" y1="0%" x2="${x2}%" y2="${y2}%">${stops}</linearGradient>`);
    return { fillAttr: `url(#${id})`, opacityAttr: "" };
  }
  if (fill.type === "radial" && Array.isArray(fill.stops) && fill.stops.length > 0) {
    const id = `${escXml(prefix)}-rg-${defs.length}`;
    const stops = fill.stops
      .map((s) => `<stop offset="${Math.round(Number(s.pos ?? s.offset ?? 0) * (Number(s.pos ?? s.offset ?? 0) <= 1 ? 100 : 1))}%" stop-color="${svgHex(s.color ?? s.hex)}" stop-opacity="${svgAlpha(s, 1)}"/>`)
      .join("");
    defs.push(`<radialGradient id="${id}" cx="50%" cy="50%" r="70%">${stops}</radialGradient>`);
    return { fillAttr: `url(#${id})`, opacityAttr: "" };
  }
  const op = svgAlpha(fill, 1);
  return { fillAttr: svgHex(fill), opacityAttr: op < 1 ? ` fill-opacity="${op.toFixed(2)}"` : "" };
}

function renderTableSvg(prim, theme) {
  const x = inToPx(prim.x ?? 0.72);
  const y = inToPx(prim.y ?? 1.6);
  const w = Math.max(80, inToPx(prim.w ?? 11.89));
  const h = Math.max(60, inToPx(prim.h ?? 4.8));
  const dark = prim.dark === true;
  const borderCol = svgHex(prim.borderColor ?? (dark ? "334155" : "CBD5E1"));
  const headerBg = svgHex(prim.headerFill ?? (dark ? "1E293B" : "0F172A"));
  const headerCol = svgHex(prim.headerColor ?? "FFFFFF");
  const zebraBg = svgHex(prim.zebraFill ?? (dark ? "111827" : "F8FAFC"));
  const baseBg = svgHex(prim.rowFill ?? (dark ? "0B1220" : "FFFFFF"));
  const textCol = svgHex(prim.textColor ?? (dark ? "F8FAFC" : "0F172A"));
  const ff = escXml(theme?.fonts?.sansBody ?? "Pretendard");

  const columns = Array.isArray(prim.columns) ? prim.columns : [];
  const rows = Array.isArray(prim.rows) ? prim.rows : [];
  const showHeader = columns.length > 0 && prim.showHeader !== false;
  const totalRows = (showHeader ? 1 : 0) + rows.length;
  const colCount = Math.max(1, columns.length, rows[0] ? (Array.isArray(rows[0]) ? rows[0].length : (rows[0].cells?.length ?? 1)) : 1);
  const rowH = h / Math.max(1, totalRows);
  const colW = w / colCount;

  const parts = [];
  let rowOffset = 0;

  if (showHeader) {
    columns.forEach((col, ci) => {
      const label = typeof col === "string" ? col : (col.label ?? col.title ?? "");
      const cx = x + ci * colW;
      parts.push(`<rect x="${cx.toFixed(1)}" y="${y.toFixed(1)}" width="${colW.toFixed(1)}" height="${rowH.toFixed(1)}" fill="${headerBg}" stroke="${borderCol}" stroke-width="1"/>`);
      parts.push(`<text x="${(cx + 10).toFixed(1)}" y="${(y + rowH * 0.62).toFixed(1)}" fill="${headerCol}" font-size="14" font-weight="700" font-family="${ff},sans-serif">${escXml(label)}</text>`);
    });
    rowOffset = 1;
  }

  rows.forEach((row, ri) => {
    const cells = Array.isArray(row) ? row : (row.cells ?? []);
    const ry = y + (ri + rowOffset) * rowH;
    const rowBg = !Array.isArray(row) && row?.fill ? svgHex(row.fill) : (prim.zebra !== false && ri % 2 === 1 ? zebraBg : baseBg);
    cells.forEach((raw, ci) => {
      const cell = typeof raw === "object" && raw !== null ? raw : { text: String(raw ?? "") };
      if (cell.hMerge || cell.vMerge) return;
      const span = Math.max(1, Number(cell.gridSpan ?? 1));
      const cx = x + ci * colW;
      const cw = colW * span;
      const cellBg = cell.fill ? svgHex(cell.fill) : rowBg;
      const cellCol = cell.color ? svgHex(cell.color) : textCol;
      parts.push(`<rect x="${cx.toFixed(1)}" y="${ry.toFixed(1)}" width="${cw.toFixed(1)}" height="${rowH.toFixed(1)}" fill="${cellBg}" stroke="${borderCol}" stroke-width="1"/>`);
      parts.push(`<text x="${(cx + 10).toFixed(1)}" y="${(ry + rowH * 0.62).toFixed(1)}" fill="${cellCol}" font-size="13" font-weight="${cell.bold ? 700 : 400}" font-family="${ff},sans-serif">${escXml(cell.text ?? cell.label ?? "")}</text>`);
    });
  });

  return `<g data-kind="table">${parts.join("")}</g>`;
}

function renderTextSvg(prim, theme, clipBox) {
  const x = clipBox ? clipBox.x : inToPx(prim.x ?? 0);
  const y = clipBox ? clipBox.y : inToPx(prim.y ?? 0);
  const w = clipBox ? clipBox.w : inToPx(prim.w ?? 4);
  const h = clipBox ? clipBox.h : inToPx(prim.h ?? 1);
  const spec = extractTextSpec(prim, theme);
  if (!spec.text.trim()) return "";

  const fontPx = Math.max(9, ptToPx(spec.sizePt));
  const lineH = fontPx * spec.lineHeight;
  const padX = clipBox ? 10 : 4;
  const lines = wrapTextLines(spec.text, Math.max(20, w - padX * 2), fontPx, Math.max(1, Math.ceil(h / lineH) + 1));
  const anchor = spec.align === "center" ? "middle" : (spec.align === "right" ? "end" : "start");
  const tx = spec.align === "center" ? x + w / 2 : (spec.align === "right" ? x + w - padX : x + padX);
  const totalTextH = lines.length * lineH;
  const startY = spec.valign === "middle"
    ? y + Math.max(fontPx, (h - totalTextH) / 2 + fontPx * 0.85)
    : (spec.valign === "bottom" ? y + h - totalTextH + fontPx * 0.85 : y + fontPx * 0.92);
  const ff = escXml(theme?.fonts?.sansBody ?? "Pretendard");

  const tspans = lines
    .map((line, li) => `<tspan x="${tx.toFixed(1)}" y="${(startY + li * lineH).toFixed(1)}">${escXml(line)}</tspan>`)
    .join("");
  return `<text text-anchor="${anchor}" fill="${escXml(spec.color)}" font-size="${fontPx.toFixed(1)}" font-weight="${spec.bold ? 700 : 400}" font-family="${ff},sans-serif">${tspans}</text>`;
}

function renderPrimitiveSvg(prim, theme, defs, prefix, mediaDataUrls) {
  if (!prim) return "";
  if (prim.kind === "group") {
    return `<g data-kind="group">${(prim.children ?? []).map((c) => renderPrimitiveSvg(c, theme, defs, prefix, mediaDataUrls)).join("")}</g>`;
  }
  if (prim.kind === "table") {
    return renderTableSvg(prim, theme);
  }
  if (prim.kind === "chart") {
    const x = inToPx(prim.x ?? 0.72);
    const y = inToPx(prim.y ?? 1.6);
    const w = Math.max(120, Math.round(inToPx(prim.w ?? 11.89)));
    const h = Math.max(90, Math.round(inToPx(prim.h ?? 4.8)));
    return `<g data-kind="chart" transform="translate(${x.toFixed(1)},${y.toFixed(1)})">${renderChartSvgMarkup(prim, w, h, theme)}</g>`;
  }
  if (prim.kind === "vectorPath") {
    const x = inToPx(prim.x ?? 1);
    const y = inToPx(prim.y ?? 1);
    const w = Math.max(16, Math.round(inToPx(prim.w ?? 2)));
    const h = Math.max(16, Math.round(inToPx(prim.h ?? 2)));
    const fill = prim.fill && prim.fill !== "none" ? svgHex(prim.fill) : "none";
    const stroke = prim.stroke ? svgHex(prim.stroke.color ?? prim.stroke) : "none";
    const sw = Number(prim.stroke?.widthPt ?? 1.5);
    const vb = prim.viewBox ?? `0 0 ${w} ${h}`;
    return `<g data-kind="vectorPath" transform="translate(${x.toFixed(1)},${y.toFixed(1)})"><svg viewBox="${escXml(vb)}" width="${w}" height="${h}"><path d="${escXml(prim.pathData ?? "")}" fill="${fill}" stroke="${stroke}" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round"/></svg></g>`;
  }
  if (prim.kind === "connector") {
    const x1 = inToPx(prim.x1 ?? prim.x ?? 0);
    const y1 = inToPx(prim.y1 ?? prim.y ?? 0);
    const x2 = inToPx(prim.x2 ?? ((prim.x ?? 0) + (prim.w ?? 1)));
    const y2 = inToPx(prim.y2 ?? ((prim.y ?? 0) + (prim.h ?? 0)));
    const col = svgHex(prim.stroke?.color ?? prim.color ?? "64748B");
    const sw = Math.max(1, ptToPx(prim.stroke?.widthPt ?? 1.5));
    const marker = prim.endArrow ? ` marker-end="url(#${escXml(prefix)}-arrow)"` : "";
    return `<line x1="${x1.toFixed(1)}" y1="${y1.toFixed(1)}" x2="${x2.toFixed(1)}" y2="${y2.toFixed(1)}" stroke="${col}" stroke-width="${sw.toFixed(1)}"${marker}/>`;
  }
  if (prim.kind === "image" || prim.kind === "svg") {
    const x = inToPx(prim.x ?? 0);
    const y = inToPx(prim.y ?? 0);
    const w = inToPx(prim.w ?? 4);
    const h = inToPx(prim.h ?? 3);
    const dataUrl = mediaDataUrls?.get?.(prim.svgKey) ?? mediaDataUrls?.get?.(prim.pngKey) ?? prim.dataUrl ?? "";
    if (dataUrl) {
      return `<image x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${w.toFixed(1)}" height="${h.toFixed(1)}" href="${escXml(dataUrl)}" preserveAspectRatio="xMidYMid meet"/>`;
    }
    return `<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${w.toFixed(1)}" height="${h.toFixed(1)}" rx="6" fill="#E2E8F0" stroke="#94A3B8" stroke-width="1"/>`;
  }
  if (prim.kind === "text") {
    return renderTextSvg(prim, theme, null);
  }

  const x = inToPx(prim.x ?? 0);
  const y = inToPx(prim.y ?? 0);
  const w = Math.max(1, inToPx(prim.w ?? 1));
  const h = Math.max(1, inToPx(prim.h ?? 1));
  const paint = resolveSvgFill(prim.fill, defs, prefix);
  const strokeCol = prim.stroke ? svgHex(prim.stroke.color ?? prim.stroke) : "none";
  const strokeW = prim.stroke ? Math.max(0.75, ptToPx(prim.stroke.widthPt ?? 1)) : 0;
  const strokeAttr = strokeCol !== "none" ? ` stroke="${strokeCol}" stroke-width="${strokeW.toFixed(1)}"` : "";
  const shape = String(prim.shape ?? "rect");

  let geomXml = "";
  if (shape === "ellipse") {
    geomXml = `<ellipse cx="${(x + w / 2).toFixed(1)}" cy="${(y + h / 2).toFixed(1)}" rx="${(w / 2).toFixed(1)}" ry="${(h / 2).toFixed(1)}" fill="${paint.fillAttr}"${paint.opacityAttr}${strokeAttr}/>`;
  } else if (shape === "diamond") {
    const pts = `${(x + w / 2).toFixed(1)},${y.toFixed(1)} ${(x + w).toFixed(1)},${(y + h / 2).toFixed(1)} ${(x + w / 2).toFixed(1)},${(y + h).toFixed(1)} ${x.toFixed(1)},${(y + h / 2).toFixed(1)}`;
    geomXml = `<polygon points="${pts}" fill="${paint.fillAttr}"${paint.opacityAttr}${strokeAttr}/>`;
  } else if (shape === "chevron") {
    const tip = Math.min(w * 0.22, h * 0.45);
    const pts = `${x.toFixed(1)},${y.toFixed(1)} ${(x + w - tip).toFixed(1)},${y.toFixed(1)} ${(x + w).toFixed(1)},${(y + h / 2).toFixed(1)} ${(x + w - tip).toFixed(1)},${(y + h).toFixed(1)} ${x.toFixed(1)},${(y + h).toFixed(1)} ${(x + tip).toFixed(1)},${(y + h / 2).toFixed(1)}`;
    geomXml = `<polygon points="${pts}" fill="${paint.fillAttr}"${paint.opacityAttr}${strokeAttr}/>`;
  } else {
    const rx = shape === "pill" ? Math.min(w, h) / 2 : (shape === "roundRect" ? Math.min(18, Number(prim.radiusPx ?? 10)) : 0);
    const rxAttr = rx > 0 ? ` rx="${rx.toFixed(1)}"` : "";
    geomXml = `<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${w.toFixed(1)}" height="${h.toFixed(1)}"${rxAttr} fill="${paint.fillAttr}"${paint.opacityAttr}${strokeAttr}/>`;
  }

  const innerText = (prim.text || prim.runs || prim.paragraphs) ? renderTextSvg(prim, theme, { x, y, w, h }) : "";
  return `${geomXml}${innerText}`;
}

/** Render one normalized Slide Scene into a complete standalone 1080p / 4K vector SVG document. */
export function renderSceneToSvg(scene, theme, options = {}) {
  const dims = resolveSlideDimensions(options.aspectRatio ?? scene?.aspectRatio ?? "16:9");
  const baseW = Math.round(inToPx(dims.widthIn));
  const baseH = Math.round(inToPx(dims.heightIn));
  const targetW = options.resolution === "4k" ? 3840 : Number(options.width ?? 1920);
  const targetH = Number(options.height ?? Math.round((targetW * baseH) / Math.max(1, baseW)));
  const prefix = `sc${Number(options.slideIndex ?? 0)}`;
  const defs = [
    `<marker id="${escXml(prefix)}-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path d="M 0 1 L 10 5 L 0 9 z" fill="#64748B"/></marker>`,
  ];
  const bg = resolveSvgFill(scene?.background ?? "#FFFFFF", defs, prefix);
  const body = (scene?.primitives ?? [])
    .map((p) => renderPrimitiveSvg(p, theme, defs, prefix, options.mediaDataUrls ?? null))
    .join("");
  const slideId = escXml(scene?.id ?? "");
  const archName = escXml(scene?.archetype ?? "");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${baseW} ${baseH}" width="${targetW}" height="${targetH}" data-slide-id="${slideId}" data-archetype="${archName}"><defs>${defs.join("")}</defs><rect width="${baseW}" height="${baseH}" fill="${bg.fillAttr}"${bg.opacityAttr}/>${body}</svg>`;
}
