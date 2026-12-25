/** Native OOXML `<a:tbl>` table emitter inside `<p:graphicFrame>` with merges, borders, zebra stripes, and cell styles. */
import { colorXml, escXml, inToEmu, ptToEmu } from "../xml-utils.mjs";

function cellBorderXml(tag, border) {
  if (!border || border === "none") {
    return `<a:${tag}><a:noFill/></a:${tag}>`;
  }
  const w = ptToEmu(border.widthPt ?? 0.75);
  return `<a:${tag} w="${w}" cap="flat" cmpd="sng" algn="ctr"><a:solidFill>${colorXml(border.color ?? border)}</a:solidFill><a:prstDash val="${escXml(border.dash ?? "solid")}"/></a:${tag}>`;
}

function cellTextXml(cell, defaults, theme) {
  const alignMap = { left: "l", center: "ctr", right: "r" };
  const algn = alignMap[cell.align ?? defaults.align ?? "left"] ?? "l";
  const color = cell.color ?? defaults.color ?? theme?.text?.onLightPrimary ?? "0F172A";
  const sizePt = cell.sizePt ?? defaults.sizePt ?? 11;
  const bold = cell.bold ?? defaults.bold ?? false;
  const fontFace = cell.fontFace ?? theme?.fonts?.sansBody ?? "Pretendard";
  const latinFace = theme?.fonts?.latinBody ?? fontFace;
  const runs = Array.isArray(cell.runs)
    ? cell.runs
    : [{ text: String(cell.text ?? cell.label ?? ""), bold, color, sizePt }];

  const runsXml = runs.map((r) => {
    const txt = typeof r === "string" ? r : String(r.text ?? "");
    const rSz = Math.round((r.sizePt ?? sizePt) * 100);
    const rBold = (r.bold ?? bold) ? "1" : "0";
    const rItalic = r.italic ? "1" : "0";
    const rCol = r.color ?? color;
    return `<a:r><a:rPr lang="ko-KR" sz="${rSz}" b="${rBold}" i="${rItalic}" dirty="0"><a:solidFill>${colorXml(rCol)}</a:solidFill><a:latin typeface="${escXml(latinFace)}"/><a:ea typeface="${escXml(fontFace)}"/></a:rPr><a:t>${escXml(txt)}</a:t></a:r>`;
  }).join("");

  return `<a:txBody><a:bodyPr wrap="square" rtlCol="0"/><a:lstStyle/><a:p><a:pPr algn="${algn}"/><a:endParaRPr lang="ko-KR" sz="${Math.round(sizePt * 100)}"/>${runsXml}</a:p></a:txBody>`;
}

export function emitNativeTableXml(prim, ctx, theme) {
  const id = ctx.nextId();
  const name = escXml(prim.name ?? `Table ${id}`);
  const x = inToEmu(prim.x ?? 0.72);
  const y = inToEmu(prim.y ?? 1.6);
  const wIn = Number(prim.w ?? 11.89);
  const hIn = Number(prim.h ?? 4.8);
  const cx = inToEmu(wIn);
  const cy = inToEmu(hIn);

  const columns = Array.isArray(prim.columns) ? prim.columns : [];
  const rows = Array.isArray(prim.rows) ? prim.rows : [];
  const colCount = Math.max(1, columns.length || (rows[0]?.cells?.length ?? rows[0]?.length ?? 1));
  const rawWidths = columns.map((c) => Number(c?.widthRatio ?? c?.w ?? 1));
  while (rawWidths.length < colCount) rawWidths.push(1);
  const totalRatio = rawWidths.reduce((a, b) => a + (b > 0 ? b : 1), 0) || colCount;
  const colWidthsEmu = rawWidths.map((r) => Math.round((r / totalRatio) * cx));

  const gridColsXml = colWidthsEmu.map((cw) => `<a:gridCol w="${cw}"/>`).join("");

  const hasHeader = columns.length > 0 && prim.showHeader !== false;
  const totalRows = (hasHeader ? 1 : 0) + rows.length;
  const defaultRowH = Math.max(inToEmu(0.32), Math.round(cy / Math.max(1, totalRows)));

  const dark = prim.dark === true;
  const borderCol = prim.borderColor ?? (dark ? "334155" : "CBD5E1");
  const headerBg = prim.headerFill ?? (dark ? "1E293B" : "0F172A");
  const headerColor = prim.headerColor ?? "FFFFFF";
  const zebraBg = prim.zebraFill ?? (dark ? "111827" : "F8FAFC");
  const baseBg = prim.rowFill ?? (dark ? "0B1220" : "FFFFFF");
  const baseTextColor = prim.textColor ?? (dark ? "F8FAFC" : "0F172A");
  const padIn = prim.cellPaddingIn ?? { l: 0.1, r: 0.1, t: 0.06, b: 0.06 };
  const marL = inToEmu(padIn.l ?? 0.1);
  const marR = inToEmu(padIn.r ?? 0.1);
  const marT = inToEmu(padIn.t ?? 0.06);
  const marB = inToEmu(padIn.b ?? 0.06);

  const rowXmls = [];

  if (hasHeader) {
    const hdrH = prim.headerHeightIn ? inToEmu(prim.headerHeightIn) : Math.round(defaultRowH * 1.05);
    const hdrCells = columns.map((col, ci) => {
      const label = typeof col === "string" ? col : (col.label ?? col.title ?? `Col ${ci + 1}`);
      const align = typeof col === "object" ? (col.align ?? "left") : "left";
      const cell = { text: label, align, bold: true, color: headerColor, sizePt: prim.headerSizePt ?? 11.5 };
      const border = { color: borderCol, widthPt: 0.75 };
      return `<a:tc>${cellTextXml(cell, { align, bold: true, color: headerColor, sizePt: 11.5 }, theme)}<a:tcPr marL="${marL}" marR="${marR}" marT="${marT}" marB="${marB}" anchor="ctr">${cellBorderXml("lnL", border)}${cellBorderXml("lnR", border)}${cellBorderXml("lnT", border)}${cellBorderXml("lnB", { color: borderCol, widthPt: 1.25 })}<a:solidFill>${colorXml(headerBg)}</a:solidFill></a:tcPr></a:tc>`;
    }).join("");
    rowXmls.push(`<a:tr h="${hdrH}">${hdrCells}</a:tr>`);
  }

  rows.forEach((row, ri) => {
    const cells = Array.isArray(row) ? row : (row.cells ?? []);
    const rowH = row?.heightIn ? inToEmu(row.heightIn) : defaultRowH;
    const isZebra = prim.zebra !== false && ri % 2 === 1;
    const rowBg = (Array.isArray(row) ? undefined : row?.fill) ?? (isZebra ? zebraBg : baseBg);
    const cellsXml = [];
    for (let ci = 0; ci < colCount; ci += 1) {
      const rawCell = cells[ci];
      const cell = typeof rawCell === "object" && rawCell !== null ? rawCell : { text: String(rawCell ?? "") };
      const attrs = [];
      if (cell.gridSpan > 1) attrs.push(`gridSpan="${Math.round(cell.gridSpan)}"`);
      if (cell.rowSpan > 1) attrs.push(`rowSpan="${Math.round(cell.rowSpan)}"`);
      if (cell.hMerge) attrs.push('hMerge="1"');
      if (cell.vMerge) attrs.push('vMerge="1"');
      const attrStr = attrs.length > 0 ? ` ${attrs.join(" ")}` : "";
      const fill = cell.fill ?? rowBg;
      const border = { color: borderCol, widthPt: 0.6 };
      const colAlign = typeof columns[ci] === "object" ? columns[ci]?.align : undefined;
      const tcPr = `<a:tcPr marL="${marL}" marR="${marR}" marT="${marT}" marB="${marB}" anchor="${cell.valign === "top" ? "t" : "ctr"}">${cellBorderXml("lnL", border)}${cellBorderXml("lnR", border)}${cellBorderXml("lnT", border)}${cellBorderXml("lnB", border)}<a:solidFill>${colorXml(fill)}</a:solidFill></a:tcPr>`;
      cellsXml.push(`<a:tc${attrStr}>${cellTextXml(cell, { align: colAlign ?? "left", color: baseTextColor, sizePt: prim.bodySizePt ?? 10.5 }, theme)}${tcPr}</a:tc>`);
    }
    rowXmls.push(`<a:tr h="${rowH}">${cellsXml.join("")}</a:tr>`);
  });

  return `<p:graphicFrame>
    <p:nvGraphicFramePr>
      <p:cNvPr id="${id}" name="${name}" descr="${escXml(prim.alt ?? name)}"/>
      <p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr>
      <p:nvPr/>
    </p:nvGraphicFramePr>
    <p:xfrm><a:off x="${x}" y="${y}"/><a:ext cx="${cx}" cy="${cy}"/></p:xfrm>
    <a:graphic>
      <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table">
        <a:tbl>
          <a:tblPr firstRow="${hasHeader ? "1" : "0"}" bandRow="${prim.zebra !== false ? "1" : "0"}"/>
          <a:tblGrid>${gridColsXml}</a:tblGrid>
          ${rowXmls.join("\n")}
        </a:tbl>
      </a:graphicData>
    </a:graphic>
  </p:graphicFrame>`;
}
