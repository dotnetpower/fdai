/** Native editable OOXML Chart (`ppt/charts/chartN.xml`) + embedded `.xlsx` workbook emitter. */
import { buildZip } from "../zip-writer.mjs";
import { escXml, inToEmu, normHex } from "../xml-utils.mjs";

const XML_DECL = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';

function colLetter(index) {
  let n = index + 1;
  let out = "";
  while (n > 0) {
    const rem = (n - 1) % 26;
    out = String.fromCharCode(65 + rem) + out;
    n = Math.floor((n - 1) / 26);
  }
  return out;
}

/** Build a minimal valid OOXML `.xlsx` Buffer containing the chart categories & series values. */
export function buildEmbeddedChartXlsx(categories, series) {
  const cats = Array.isArray(categories) && categories.length > 0 ? categories : ["Item 1", "Item 2"];
  const sers = Array.isArray(series) && series.length > 0 ? series : [{ name: "Series 1", values: cats.map(() => 0) }];

  const rowsXml = [];
  // Row 1: header
  const headerCells = [
    `<c r="A1" t="inlineStr"><is><t>Category</t></is></c>`,
    ...sers.map((s, si) => `<c r="${colLetter(si + 1)}1" t="inlineStr"><is><t>${escXml(s.name ?? `Series ${si + 1}`)}</t></is></c>`),
  ];
  rowsXml.push(`<row r="1">${headerCells.join("")}</row>`);

  cats.forEach((cat, ri) => {
    const rNum = ri + 2;
    const cells = [
      `<c r="A${rNum}" t="inlineStr"><is><t>${escXml(String(cat))}</t></is></c>`,
      ...sers.map((s, si) => {
        const val = Number(s.values?.[ri] ?? 0);
        return `<c r="${colLetter(si + 1)}${rNum}"><v>${Number.isFinite(val) ? val : 0}</v></c>`;
      }),
    ];
    rowsXml.push(`<row r="${rNum}">${cells.join("")}</row>`);
  });

  const sheetXml = `${XML_DECL}
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>${rowsXml.join("")}</sheetData>
</worksheet>`;

  const workbookXml = `${XML_DECL}
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets>
</workbook>`;

  const wbRels = `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>`;

  const rootRels = `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>`;

  const contentTypes = `${XML_DECL}
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>`;

  return buildZip([
    { name: "[Content_Types].xml", data: contentTypes },
    { name: "_rels/.rels", data: rootRels },
    { name: "xl/workbook.xml", data: workbookXml },
    { name: "xl/_rels/workbook.xml.rels", data: wbRels },
    { name: "xl/worksheets/sheet1.xml", data: sheetXml },
  ]);
}

function resolveNumFmtCode(valueFormat) {
  if (valueFormat === "percent") return "0%";
  if (valueFormat === "currency") return "$#,##0";
  if (valueFormat === "compact") return "#,##0";
  return "General";
}

function buildSeriesXml(categories, sers, palette, chartType, options = {}) {
  const cats = Array.isArray(categories) && categories.length > 0 ? categories : ["Item 1", "Item 2"];
  const catPts = cats.map((c, i) => `<c:pt idx="${i}"><c:v>${escXml(String(c))}</c:v></c:pt>`).join("");
  const catRef = `<c:cat><c:strRef><c:f>Sheet1!$A$2:$A$${cats.length + 1}</c:f><c:strCache><c:ptCount val="${cats.length}"/>${catPts}</c:strCache></c:strRef></c:cat>`;
  const idxOffset = Number(options.idxOffset ?? 0);
  const trendlineType = options.trendline === "linear" ? "linear" : null;
  const fmtCode = resolveNumFmtCode(options.valueFormat);

  return sers.map((s, si) => {
    const absIdx = idxOffset + si;
    const col = colLetter(absIdx + 1);
    const colorHex = normHex(s.color ?? palette[absIdx % palette.length] ?? "2563EB");
    const vals = cats.map((_, ri) => {
      const v = Number(s.values?.[ri] ?? 0);
      return `<c:pt idx="${ri}"><c:v>${Number.isFinite(v) ? v : 0}</c:v></c:pt>`;
    }).join("");
    const txXml = `<c:tx><c:strRef><c:f>Sheet1!$${col}$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>${escXml(s.name ?? `Series ${absIdx + 1}`)}</c:v></c:pt></c:strCache></c:strRef></c:tx>`;
    const spPr = chartType === "line" || chartType === "radar"
      ? `<c:spPr><a:ln w="25400"><a:solidFill><a:srgbClr val="${colorHex}"/></a:solidFill></a:ln></c:spPr>`
      : `<c:spPr><a:solidFill><a:srgbClr val="${colorHex}"/></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr>`;
    const trendXml = trendlineType && si === 0 && !["pie", "doughnut", "gauge", "radar"].includes(chartType)
      ? `<c:trendline><c:spPr><a:ln w="15875"><a:solidFill><a:srgbClr val="${colorHex}"/></a:solidFill><a:prstDash val="dash"/></a:ln></c:spPr><c:trendlineType val="linear"/></c:trendline>`
      : "";

    if (chartType === "scatter") {
      const xPts = cats.map((_, ri) => `<c:pt idx="${ri}"><c:v>${Number(s.xValues?.[ri] ?? ri + 1)}</c:v></c:pt>`).join("");
      return `<c:ser><c:idx val="${absIdx}"/><c:order val="${absIdx}"/>${txXml}${spPr}${trendXml}<c:xVal><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="${cats.length}"/>${xPts}</c:numLit></c:xVal><c:yVal><c:numRef><c:f>Sheet1!$${col}$2:$${col}$${cats.length + 1}</c:f><c:numCache><c:formatCode>${escXml(fmtCode)}</c:formatCode><c:ptCount val="${cats.length}"/>${vals}</c:numCache></c:numRef></c:yVal></c:ser>`;
    }

    return `<c:ser><c:idx val="${absIdx}"/><c:order val="${absIdx}"/>${txXml}${spPr}${trendXml}${catRef}<c:val><c:numRef><c:f>Sheet1!$${col}$2:$${col}$${cats.length + 1}</c:f><c:numCache><c:formatCode>${escXml(fmtCode)}</c:formatCode><c:ptCount val="${cats.length}"/>${vals}</c:numCache></c:numRef></c:val></c:ser>`;
  }).join("");
}

export function buildChartXml(chartSpec, theme, embedRelId = "rId1") {
  const type = String(chartSpec.chartType ?? "bar").toLowerCase();
  const categories = chartSpec.categories ?? ["Q1", "Q2", "Q3", "Q4"];
  const series = chartSpec.series ?? [{ name: "Value", values: [25, 40, 58, 72] }];
  const palette = chartSpec.palette ?? theme?.chartPalette ?? ["2563EB", "0EA5E9", "10B981", "F59E0B", "8B5CF6", "EC4899"];
  const dark = chartSpec.dark === true;
  const textColor = normHex(dark ? (theme?.text?.onDarkMuted ?? "CBD5E1") : (theme?.text?.onLightSecondary ?? "475569"));
  const gridColor = normHex(dark ? "334155" : "E2E8F0");

  const serOpts = { trendline: chartSpec.trendline, valueFormat: chartSpec.valueFormat };
  const serXml = buildSeriesXml(categories, series, palette, type, serOpts);
  const titleXml = chartSpec.title
    ? `<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="ko-KR" sz="1300" b="1"><a:solidFill><a:srgbClr val="${normHex(dark ? "F8FAFC" : "0F172A")}"/></a:solidFill></a:rPr><a:t>${escXml(chartSpec.title)}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>`
    : `<c:autoTitleDeleted val="1"/>`;

  const isHbar = type === "hbar";
  const catPos = isHbar ? "l" : "b";
  const valPos = isHbar ? "b" : "l";
  const fmtCode = resolveNumFmtCode(type === "stacked-bar-100" || type === "stacked100" ? "percent" : chartSpec.valueFormat);
  const numFmtXml = `<c:numFmt formatCode="${escXml(fmtCode)}" sourceLinked="0"/>`;
  const catAxXml = `<c:catAx><c:axId val="1111"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="${catPos}"/><c:tickLblPos val="nextTo"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="950"><a:solidFill><a:srgbClr val="${textColor}"/></a:solidFill></a:defRPr></a:pPr><a:endParaRPr lang="ko-KR"/></a:p></c:txPr><c:crossAx val="2222"/><c:crosses val="autoZero"/></c:catAx>`;
  const valAxXml = `<c:valAx><c:axId val="2222"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="${valPos}"/><c:majorGridlines><c:spPr><a:ln w="6350"><a:solidFill><a:srgbClr val="${gridColor}"/></a:solidFill></a:ln></c:spPr></c:majorGridlines>${numFmtXml}<c:tickLblPos val="nextTo"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="950"><a:solidFill><a:srgbClr val="${textColor}"/></a:solidFill></a:defRPr></a:pPr><a:endParaRPr lang="ko-KR"/></a:p></c:txPr><c:crossAx val="1111"/><c:crosses val="autoZero"/></c:valAx>`;
  const dLblsXml = chartSpec.showDataLabels === true
    ? `<c:dLbls>${numFmtXml}<c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="${type === "pie" || type === "doughnut" ? 1 : 0}"/></c:dLbls>`
    : "";

  let plotXml = "";
  if (type === "line") {
    plotXml = `<c:lineChart><c:grouping val="standard"/>${serXml}${dLblsXml}<c:axId val="1111"/><c:axId val="2222"/></c:lineChart>${catAxXml}${valAxXml}`;
  } else if (type === "area") {
    plotXml = `<c:areaChart><c:grouping val="standard"/>${serXml}${dLblsXml}<c:axId val="1111"/><c:axId val="2222"/></c:areaChart>${catAxXml}${valAxXml}`;
  } else if (type === "doughnut" || type === "gauge") {
    plotXml = `<c:doughnutChart><c:varyColors val="1"/>${serXml}${dLblsXml}<c:holeSize val="${type === "gauge" ? 68 : 55}"/></c:doughnutChart>`;
  } else if (type === "pie") {
    plotXml = `<c:pieChart><c:varyColors val="1"/>${serXml}${dLblsXml}</c:pieChart>`;
  } else if (type === "scatter") {
    const xAx = `<c:valAx><c:axId val="1111"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorGridlines><c:spPr><a:ln w="6350"><a:solidFill><a:srgbClr val="${gridColor}"/></a:solidFill></a:ln></c:spPr></c:majorGridlines><c:tickLblPos val="nextTo"/><c:crossAx val="2222"/><c:crosses val="autoZero"/></c:valAx>`;
    plotXml = `<c:scatterChart><c:scatterStyle val="lineMarker"/>${serXml}${dLblsXml}<c:axId val="1111"/><c:axId val="2222"/></c:scatterChart>${xAx}${valAxXml}`;
  } else if (type === "radar") {
    plotXml = `<c:radarChart><c:radarStyle val="marker"/>${serXml}${dLblsXml}<c:axId val="1111"/><c:axId val="2222"/></c:radarChart>${catAxXml}${valAxXml}`;
  } else if (type === "combo" && series.length >= 2) {
    const barSer = buildSeriesXml(categories, [series[0]], palette, "bar", { ...serOpts, idxOffset: 0 });
    const lineSer = buildSeriesXml(categories, series.slice(1), palette, "line", { ...serOpts, idxOffset: 1 });
    if (chartSpec.secondaryAxis === true) {
      const secValAxXml = `<c:valAx><c:axId val="3333"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="r"/><c:tickLblPos val="nextTo"/><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="950"><a:solidFill><a:srgbClr val="${textColor}"/></a:solidFill></a:defRPr></a:pPr><a:endParaRPr lang="ko-KR"/></a:p></c:txPr><c:crossAx val="1111"/><c:crosses val="max"/></c:valAx>`;
      plotXml = `<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>${barSer}${dLblsXml}<c:axId val="1111"/><c:axId val="2222"/></c:barChart><c:lineChart><c:grouping val="standard"/>${lineSer}<c:axId val="1111"/><c:axId val="3333"/></c:lineChart>${catAxXml}${valAxXml}${secValAxXml}`;
    } else {
      plotXml = `<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>${barSer}${dLblsXml}<c:axId val="1111"/><c:axId val="2222"/></c:barChart><c:lineChart><c:grouping val="standard"/>${lineSer}<c:axId val="1111"/><c:axId val="2222"/></c:lineChart>${catAxXml}${valAxXml}`;
    }
  } else {
    const barDir = isHbar ? "bar" : "col";
    const grouping = (type === "stacked-bar-100" || type === "stacked100") ? "percentStacked" : (type === "stacked-bar" ? "stacked" : "clustered");
    const overlapXml = grouping === "stacked" || grouping === "percentStacked" ? `<c:overlap val="100"/>` : "";
    plotXml = `<c:barChart><c:barDir val="${barDir}"/><c:grouping val="${grouping}"/>${serXml}${dLblsXml}${overlapXml}<c:axId val="1111"/><c:axId val="2222"/></c:barChart>${catAxXml}${valAxXml}`;
  }

  const legendXml = chartSpec.showLegend === false
    ? ""
    : `<c:legend><c:legendPos val="b"/><c:overlay val="0"/></c:legend>`;

  return `${XML_DECL}
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <c:lang val="ko-KR"/>
  <c:roundedCorners val="0"/>
  <c:chart>
    ${titleXml}
    <c:plotArea><c:layout/>${plotXml}</c:plotArea>
    ${legendXml}
    <c:plotVisOnly val="1"/>
  </c:chart>
  <c:externalData r:id="${embedRelId}"><c:autoUpdate val="0"/></c:externalData>
</c:chartSpace>`;
}

export function chartRelsXml(embedIndex) {
  return `${XML_DECL}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/package" Target="../embeddings/Microsoft_Excel_Worksheet${embedIndex}.xlsx"/>
</Relationships>`;
}

export function emitNativeChartFrameXml(prim, ctx, theme) {
  const id = ctx.nextId();
  const name = escXml(prim.name ?? `Chart ${id}`);
  const x = inToEmu(prim.x ?? 0.72);
  const y = inToEmu(prim.y ?? 1.6);
  const cx = inToEmu(prim.w ?? 11.89);
  const cy = inToEmu(prim.h ?? 4.8);
  const chartRelId = ctx.addChart(prim, theme);

  return `<p:graphicFrame>
    <p:nvGraphicFramePr>
      <p:cNvPr id="${id}" name="${name}" descr="${escXml(prim.alt ?? prim.title ?? name)}"/>
      <p:cNvGraphicFramePr/>
      <p:nvPr/>
    </p:nvGraphicFramePr>
    <p:xfrm><a:off x="${x}" y="${y}"/><a:ext cx="${cx}" cy="${cy}"/></p:xfrm>
    <a:graphic>
      <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
        <c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="${chartRelId}"/>
      </a:graphicData>
    </a:graphic>
  </p:graphicFrame>`;
}
