/** I/O Exporters & Importers: Structural PPTX->IR Round-Trip, Full-Scene Thumbnail Handout HTML, 1080p/4K Vector SVG ZIP, Markdown/Marp/Slidev, Live Data Binding, Interactive Offline HTML (Items 101-107). */
import { buildScenesFromIr } from "../archetypes/renderers.mjs";
import { renderSceneToSvg } from "../html/scene-svg-renderer.mjs";
import { parseCommentAuthorsXml, parseCommentsXml } from "../ooxml/comments.mjs";
import { openPptxArchiveFromBufferSync } from "../pptx-reader.mjs";
import { resolveTheme } from "../themes.mjs";
import { emuToIn, escXml } from "../xml-utils.mjs";
import { buildZip } from "../zip-writer.mjs";

const SINGLE_QUOTE = String.fromCharCode(39);
const BINDING_RE = new RegExp("\\{\\{\\s*([a-zA-Z0-9_.-]+)\\s*\\}\\}", "g");
const SLIDE_XML_RE = new RegExp("^ppt/slides/slide(\\d+)\\.xml$");
const CHART_REL_RE = new RegExp("Id=\"([^\"]+)\"[^>]*Type=\"[^\"]*/chart\"[^>]*Target=\"([^\"]+)\"", "g");

function unescXml(str) {
  return String(str ?? "")
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, "\"")
    .replace(/&apos;/g, SINGLE_QUOTE);
}

function extractTagTexts(xml, tagName) {
  const out = [];
  const re = new RegExp(`<${tagName}(?:\\s[^>]*)?>([\\s\\S]*?)<\\/${tagName}>`, "g");
  let m;
  while ((m = re.exec(String(xml ?? ""))) !== null) {
    const txt = unescXml(m[1]).trim();
    if (txt) out.push(txt);
  }
  return out;
}

function extractBlocks(xml, tagName) {
  const blocks = [];
  const re = new RegExp(`<${tagName}\\b[^>]*>[\\s\\S]*?<\\/${tagName}>`, "g");
  let m;
  while ((m = re.exec(xml)) !== null) blocks.push(m[0]);
  return blocks;
}

function parseXfrmInches(xml, fallback) {
  const offM = xml.match(new RegExp("<a:off\\s+x=\"(-?\\d+)\"\\s+y=\"(-?\\d+)\""));
  const extM = xml.match(new RegExp("<a:ext\\s+cx=\"(\\d+)\"\\s+cy=\"(\\d+)\""));
  if (!offM || !extM) return fallback;
  return {
    x: Number(emuToIn(Number(offM[1])).toFixed(3)),
    y: Number(emuToIn(Number(offM[2])).toFixed(3)),
    w: Number(emuToIn(Number(extM[1])).toFixed(3)),
    h: Number(emuToIn(Number(extM[2])).toFixed(3)),
  };
}

function detectAspectRatioFromPresentationXml(presXml) {
  const m = String(presXml ?? "").match(new RegExp("<p:sldSz\\b[^>]*cx=\"(\\d+)\"[^>]*cy=\"(\\d+)\""));
  if (!m) return "16:9";
  const wIn = emuToIn(Number(m[1]));
  const hIn = emuToIn(Number(m[2]));
  const ratio = wIn / Math.max(0.1, hIn);
  if (Math.abs(ratio - 16 / 9) < 0.06) return "16:9";
  if (Math.abs(ratio - 4 / 3) < 0.06) return "4:3";
  if (Math.abs(ratio - 16 / 10) < 0.06) return "16:10";
  if (Math.abs(ratio - 9 / 16) < 0.06) return "9:16";
  if (Math.abs(wIn - 11.693) < 0.25 && Math.abs(hIn - 8.268) < 0.25) return "A4-landscape";
  if (Math.abs(wIn - 8.268) < 0.25 && Math.abs(hIn - 11.693) < 0.25) return "A4-portrait";
  return { id: "custom", widthIn: Number(wIn.toFixed(3)), heightIn: Number(hIn.toFixed(3)) };
}

function extractThemePalette(themeXml) {
  const palette = {};
  const keys = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6"];
  for (const k of keys) {
    const m = String(themeXml ?? "").match(new RegExp(`<a:${k}>[\\s\\S]*?val="([0-9A-Fa-f]{6})"`, "i"));
    if (m) palette[k] = m[1].toUpperCase();
  }
  return palette;
}

function parseTablesFromSlideXml(slideXml) {
  const frames = extractBlocks(slideXml, "p:graphicFrame").filter((f) => f.includes("<a:tbl>"));
  return frames.map((frame, ti) => {
    const box = parseXfrmInches(frame, { x: 0.72, y: 1.7, w: 11.89, h: 4.5 });
    const trs = extractBlocks(frame, "a:tr");
    const matrix = trs.map((tr) => extractBlocks(tr, "a:tc").map((tc) => extractTagTexts(tc, "a:t").join(" ")));
    const columns = matrix[0] ?? [];
    const rows = matrix.slice(1);
    return { id: `imported-tbl-${ti + 1}`, kind: "table", ...box, columns, rows };
  });
}

function parseChartXml(chartXml, box, idx) {
  const xml = String(chartXml ?? "");
  let chartType = "bar";
  if (xml.includes("<c:lineChart")) chartType = "line";
  else if (xml.includes("<c:areaChart")) chartType = "area";
  else if (xml.includes("<c:doughnutChart")) chartType = "doughnut";
  else if (xml.includes("<c:pieChart")) chartType = "pie";
  else if (xml.includes("<c:scatterChart")) chartType = "scatter";
  else if (xml.includes("<c:radarChart")) chartType = "radar";
  else if (xml.includes("<c:barChart")) {
    if (xml.includes("barDir val=\"bar\"")) chartType = "hbar";
    else if (xml.includes("grouping val=\"percentStacked\"")) chartType = "stacked-bar-100";
    else if (xml.includes("grouping val=\"stacked\"")) chartType = "stacked-bar";
  }
  if (xml.includes("<c:barChart") && xml.includes("<c:lineChart")) chartType = "combo";

  const titleBlock = extractBlocks(xml, "c:title")[0] ?? "";
  const title = extractTagTexts(titleBlock, "a:t").join(" ");
  const serBlocks = extractBlocks(xml, "c:ser");
  let categories = [];
  const series = serBlocks.map((ser, si) => {
    const txBlock = extractBlocks(ser, "c:tx")[0] ?? "";
    const name = extractTagTexts(txBlock, "c:v")[0] ?? `Series ${si + 1}`;
    const catBlock = extractBlocks(ser, "c:cat")[0] ?? "";
    if (categories.length === 0 && catBlock) {
      categories = extractTagTexts(catBlock, "c:v");
    }
    const valBlock = extractBlocks(ser, "c:val")[0] ?? extractBlocks(ser, "c:yVal")[0] ?? "";
    const values = extractTagTexts(valBlock, "c:v").map((v) => Number(v) || 0);
    const xBlock = extractBlocks(ser, "c:xVal")[0] ?? "";
    const xValues = xBlock ? extractTagTexts(xBlock, "c:v").map((v) => Number(v) || 0) : undefined;
    return xValues && xValues.length > 0 ? { name, values, xValues } : { name, values };
  });
  if (categories.length === 0 && series[0]?.values?.length) {
    categories = series[0].values.map((_, i) => `Item ${i + 1}`);
  }
  return { id: `imported-chart-${idx + 1}`, kind: "native-chart", chartType, title, categories, series, ...box };
}

function buildSafeScenes(ir) {
  const theme = resolveTheme(ir?.meta?.theme ?? "copilot-luminous");
  const normalizedIr = {
    ...ir,
    slides: (ir?.slides ?? []).map((s, idx) => ({
      id: s.id ?? `s-${idx + 1}`,
      ...s,
      archetype: s.archetype ?? (idx === 0 ? "cover" : "visual-story-split"),
    })),
  };
  try {
    return { theme, scenes: buildScenesFromIr(normalizedIr, theme) };
  } catch {
    const fallbackIr = {
      ...normalizedIr,
      slides: normalizedIr.slides.map((s, idx) => ({ ...s, archetype: idx === 0 ? "cover" : "visual-story-split" })),
    };
    return { theme, scenes: buildScenesFromIr(fallbackIr, theme) };
  }
}

/** Item 101: Structural round-trip reverse-import of any .pptx Buffer into editable Slide IR JSON. */
const IMAGE_REL_RE = new RegExp("<Relationship[^>]+Id=\"([^\"]+)\"[^>]+Type=\"[^\"]*/image\"[^>]+Target=\"([^\"]+)\"", "g");
const COMMENT_REL_RE = new RegExp("<Relationship[^>]+Id=\"([^\"]+)\"[^>]+Type=\"[^\"]*/comments\"[^>]+Target=\"([^\"]+)\"", "g");
const EMBED_RID_RE = new RegExp("r:embed=\"([^\"]+)\"");
const CNVPR_NAME_RE = new RegExp("<p:cNvPr[^>]*\\bname=\"([^\"]*)\"");
const BG_SRGB_RE = new RegExp("<a:srgbClr\\b[^>]*val=\"([0-9A-Fa-f]{6})\"");

function mimeForMediaPath(path) {
  const lower = String(path ?? "").toLowerCase();
  if (lower.endsWith(".png")) return "image/png";
  if (lower.endsWith(".jpg") || lower.endsWith(".jpeg")) return "image/jpeg";
  if (lower.endsWith(".svg")) return "image/svg+xml";
  if (lower.endsWith(".gif")) return "image/gif";
  if (lower.endsWith(".webp")) return "image/webp";
  return "application/octet-stream";
}

export function importPptxToSlideIr(pptxBuffer, title = "Imported Deck") {
  const archive = openPptxArchiveFromBufferSync(pptxBuffer);
  const presXml = archive.readTextSync("ppt/presentation.xml") ?? "";
  const themeXml = archive.readTextSync("ppt/theme/theme1.xml") ?? "";
  const authorsXml = archive.readTextSync("ppt/commentAuthors.xml") ?? "";
  const authorsById = parseCommentAuthorsXml(authorsXml);
  const aspectRatio = detectAspectRatioFromPresentationXml(presXml);
  const extractedPalette = extractThemePalette(themeXml);

  const slideNames = archive.names
    .filter((n) => SLIDE_XML_RE.test(n))
    .sort((a, b) => Number(a.match(SLIDE_XML_RE)[1]) - Number(b.match(SLIDE_XML_RE)[1]));

  const slides = slideNames.map((name, idx) => {
    const slideNum = idx + 1;
    const xml = archive.readTextSync(name) ?? "";
    const relsXml = archive.readTextSync(`ppt/slides/_rels/slide${slideNum}.xml.rels`) ?? "";
    const notesXml = archive.readTextSync(`ppt/notesSlides/notesSlide${slideNum}.xml`) ?? "";
    const notes = extractTagTexts(notesXml, "a:t").join("\n");

    const tables = parseTablesFromSlideXml(xml);
    const chartRelMap = new Map();
    for (const m of relsXml.matchAll(CHART_REL_RE)) {
      const target = m[2].startsWith("../") ? `ppt/${m[2].slice(3)}` : m[2];
      chartRelMap.set(m[1], target);
    }
    const imageRelMap = new Map();
    for (const m of relsXml.matchAll(IMAGE_REL_RE)) {
      const target = m[2].startsWith("../") ? `ppt/${m[2].slice(3)}` : m[2];
      imageRelMap.set(m[1], target);
    }
    let commentTarget = null;
    for (const m of relsXml.matchAll(COMMENT_REL_RE)) {
      commentTarget = m[2].startsWith("../") ? `ppt/${m[2].slice(3)}` : m[2];
      break;
    }

    const chartFrames = extractBlocks(xml, "p:graphicFrame").filter((f) => f.includes("drawingml/2006/chart"));
    const charts = [];
    chartFrames.forEach((frame, ci) => {
      const ridM = frame.match(new RegExp("r:id=\"([^\"]+)\""));
      const target = ridM ? chartRelMap.get(ridM[1]) : null;
      const chartXml = target ? archive.readTextSync(target) : null;
      if (chartXml) {
        const box = parseXfrmInches(frame, { x: 0.72, y: 1.7, w: 11.89, h: 4.5 });
        charts.push(parseChartXml(chartXml, box, ci));
      }
    });

    const picBlocks = extractBlocks(xml, "p:pic");
    const images = [];
    picBlocks.forEach((pic, pi) => {
      const embedM = pic.match(EMBED_RID_RE);
      const target = embedM ? imageRelMap.get(embedM[1]) : null;
      if (!target) return;
      const imgBuf = archive.readBufferSync(target);
      if (!imgBuf || imgBuf.length === 0) return;
      const box = parseXfrmInches(pic, { x: 0.72, y: 1.6, w: 5.5, h: 3.6 });
      const mime = mimeForMediaPath(target);
      const nameM = pic.match(CNVPR_NAME_RE);
      images.push({
        id: `imported-img-${slideNum}-${pi + 1}`,
        kind: "image",
        name: nameM ? unescXml(nameM[1]) : `Imported Image ${pi + 1}`,
        x: box.x,
        y: box.y,
        w: box.w,
        h: box.h,
        dataUrl: `data:${mime};base64,${imgBuf.toString("base64")}`,
      });
    });

    const bgBlock = extractBlocks(xml, "p:bg")[0] ?? "";
    const bgHexM = bgBlock.match(BG_SRGB_RE);
    const backgroundColor = bgHexM ? bgHexM[1].toUpperCase() : null;

    const commentsXml = commentTarget ? archive.readTextSync(commentTarget) : null;
    const comments = commentsXml ? parseCommentsXml(commentsXml, authorsById) : [];

    const spBlocks = extractBlocks(xml, "p:sp");
    const shapeTexts = spBlocks.map((sp) => extractTagTexts(sp, "a:t").join(" ")).filter(Boolean);
    const allTexts = shapeTexts.length > 0 ? shapeTexts : extractTagTexts(xml, "a:t");
    const hidden = xml.includes("show=\"0\"");
    const customElements = [...tables, ...charts, ...images];
    const archetype = idx === 0
      ? "cover"
      : (tables.length > 0 ? "comparison-table-native" : (charts.length > 0 ? "analytics-dashboard" : "visual-story-split"));

    const slide = {
      id: `imported-s${slideNum}`,
      archetype,
      title: allTexts[0] ?? `Slide ${slideNum}`,
      subtitle: allTexts[1] ?? "",
      body: allTexts.slice(2).join("\n"),
      speakerNotes: notes,
      hidden,
    };
    if (backgroundColor) slide.backgroundColor = backgroundColor;
    if (tables.length > 0) {
      slide.columns = tables[0].columns;
      slide.rows = tables[0].rows;
    }
    if (customElements.length > 0) {
      slide.customElements = customElements;
    }
    if (comments.length > 0) {
      slide.comments = comments;
    }
    return slide;
  });

  return {
    meta: {
      title,
      aspectRatio,
      extractedPalette,
      importedAt: new Date().toISOString(),
      sourceSlides: slides.length,
    },
    slides,
  };
}

/** Item 102: Full-scene visual thumbnail Handout print HTML (1/2/4/6 slides per page + speaker notes + @media print). */
export function buildHandoutPrintHtml(ir = {}, options = {}) {
  const perPage = [1, 2, 4, 6].includes(Number(options.slidesPerPage)) ? Number(options.slidesPerPage) : 2;
  const includeNotes = options.includeNotes !== false;
  const cols = perPage === 1 ? 1 : (perPage === 6 ? 3 : 2);
  const { theme, scenes } = buildSafeScenes(ir);
  const aspectRatio = options.aspectRatio ?? ir?.meta?.aspectRatio ?? "16:9";
  const pageTitle = escXml(ir?.meta?.title ?? "Handout");
  const headTitle = escXml(ir?.meta?.title ?? "Presentation Handout");

  const cards = scenes.map((scene, idx) => {
    const slide = ir?.slides?.[idx] ?? {};
    const thumbSvg = renderSceneToSvg(scene, theme, {
      slideIndex: idx,
      aspectRatio,
      width: perPage === 1 ? 960 : 540,
      mediaDataUrls: options.mediaDataUrls ?? null,
    });
    const notesText = slide.speakerNotes ?? scene.speakerNotes ?? "";
    const archLabel = escXml(scene.archetype ?? "slide");
    const notesHtml = includeNotes && notesText
      ? `<div class="ho-notes"><strong>Speaker Notes:</strong> ${escXml(notesText)}</div>`
      : "";
    return `<article class="ho-card"><div class="ho-meta">#${idx + 1} / ${scenes.length} · ${archLabel}</div><div class="ho-thumb">${thumbSvg}</div>${notesHtml}</article>`;
  }).join("\n");

  const css = "@page{size:A4 landscape;margin:10mm;}*{box-sizing:border-box;}body{font-family:Pretendard,sans-serif;margin:0;padding:16px;color:#0F172A;background:#F8FAFC;}.ho-head{display:flex;justify-content:space-between;align-items:baseline;margin-bottom:14px;border-bottom:1px solid #CBD5E1;padding-bottom:8px;}.ho-head h1{margin:0;font-size:18px;}.ho-grid{display:grid;grid-template-columns:repeat(" + cols + ",1fr);gap:14px;}.ho-card{background:#FFFFFF;border:1px solid #CBD5E1;border-radius:10px;padding:10px;break-inside:avoid;}.ho-meta{font-size:11px;color:#475569;font-weight:600;margin-bottom:6px;}.ho-thumb{width:100%;border:1px solid #E2E8F0;border-radius:6px;overflow:hidden;background:#FFFFFF;}.ho-thumb svg{display:block;width:100%;height:auto;}.ho-notes{margin-top:8px;padding-top:8px;border-top:1px dashed #CBD5E1;font-size:11px;line-height:1.45;color:#334155;white-space:pre-wrap;}@media print{body{padding:0;background:#FFFFFF;}}";
  return `<!doctype html><html lang="ko"><head><meta charset="utf-8"/><title>${pageTitle}</title><style>${css}</style></head><body><header class="ho-head"><h1>${headTitle}</h1><span>${scenes.length} slides · ${perPage}-up</span></header><div class="ho-grid">${cards}</div></body></html>`;
}

/** Item 103: Batch full-scene 1080p/4K vector SVG ZIP packager. */
export function buildSlideExportZip(ir = {}, options = {}) {
  const resolution = options.resolution === "4k" ? "4k" : "1080p";
  const aspectRatio = options.aspectRatio ?? ir?.meta?.aspectRatio ?? "16:9";
  const { theme, scenes } = buildSafeScenes(ir);
  const entries = scenes.map((scene, idx) => {
    const svg = renderSceneToSvg(scene, theme, {
      slideIndex: idx,
      resolution,
      aspectRatio,
      mediaDataUrls: options.mediaDataUrls ?? null,
    });
    return { name: `slide-${String(idx + 1).padStart(2, "0")}.svg`, data: svg };
  });
  entries.push({
    name: "manifest.json",
    data: JSON.stringify({
      title: ir?.meta?.title ?? "Presentation",
      resolution,
      aspectRatio,
      slideCount: scenes.length,
      files: entries.map((e) => e.name),
    }, null, 2),
  });
  return buildZip(entries);
}

/** Item 104: Bidirectional Markdown / Marp / Slidev converter. */
export function exportIrToMarkdown(ir = {}, format = "marp") {
  const header = format === "marp"
    ? "---\nmarp: true\npaginate: true\n---\n\n"
    : (format === "slidev" ? "---\ntheme: default\n---\n\n" : "");

  const body = (ir?.slides ?? []).map((s, idx) => {
    const title = typeof s.title === "string" ? s.title : `Slide ${idx + 1}`;
    const lines = [`<!-- archetype: ${s.archetype ?? "visual-story-split"} -->`, `# ${title}`];
    if (s.subtitle) lines.push("", String(s.subtitle));
    if (Array.isArray(s.cards)) {
      for (const c of s.cards) lines.push(`- **${c.title ?? ""}**: ${c.body ?? ""}`);
    }
    if (s.speakerNotes) lines.push("", `<!--\n${s.speakerNotes}\n-->`);
    return lines.join("\n");
  }).join("\n\n---\n\n");

  return `${header}${body}\n`;
}

export function importMarkdownToIr(mdText, title = "Markdown Deck") {
  const cleaned = String(mdText ?? "").replace(/^---[\s\S]*?---\s*/, "");
  const chunks = cleaned.split(/\n---\n/).map((c) => c.trim()).filter(Boolean);
  const slides = chunks.map((chunk, idx) => {
    const archMatch = chunk.match(/<!--\s*archetype:\s*([a-z0-9-]+)\s*-->/i);
    const lines = chunk.replace(/<!--[\s\S]*?-->/g, "").split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
    const heading = (lines.find((l) => l.startsWith("#")) ?? `Slide ${idx + 1}`).replace(/^#+\s*/, "");
    const bullets = lines.filter((l) => l.startsWith("- ") || l.startsWith("* ")).map((l) => l.slice(2));
    return {
      id: `md-s${idx + 1}`,
      archetype: archMatch ? archMatch[1] : (idx === 0 ? "cover" : "visual-story-split"),
      title: heading,
      subtitle: bullets[0] ?? "",
      cards: bullets.map((b, bi) => ({ title: `Point ${bi + 1}`, body: b })),
    };
  });
  return { meta: { title }, slides };
}

/** Item 105: Live Data Binding placeholders resolved against JSON/facts payload. */
export function resolveLiveDataBindings(ir = {}, dataSource = {}) {
  const lookup = (path) => {
    const parts = String(path).trim().split(".");
    let cur = dataSource;
    for (const p of parts) {
      if (cur == null || typeof cur !== "object") return undefined;
      cur = cur[p];
    }
    return cur;
  };
  let replacedCount = 0;
  const resolveNode = (node) => {
    if (typeof node === "string") {
      return node.replace(BINDING_RE, (m, key) => {
        const val = lookup(key);
        if (val === undefined) return m;
        replacedCount += 1;
        return String(val);
      });
    }
    if (Array.isArray(node)) return node.map(resolveNode);
    if (node && typeof node === "object") {
      const out = {};
      for (const [k, v] of Object.entries(node)) out[k] = resolveNode(v);
      return out;
    }
    return node;
  };
  return { ir: resolveNode(ir), resolvedCount: replacedCount, replacedCount };
}

/** Item 107: Single-file interactive Offline HTML5 presentation bundle with full vector slides and keyboard navigation. */
export function buildOfflineHtmlBundle(ir = {}, options = {}) {
  const title = escXml(ir?.meta?.title ?? "Offline Presentation");
  const aspectRatio = options.aspectRatio ?? ir?.meta?.aspectRatio ?? "16:9";
  const { theme, scenes } = buildSafeScenes(ir);
  const slidesHtml = scenes.map((scene, idx) => {
    const svg = renderSceneToSvg(scene, theme, {
      slideIndex: idx,
      aspectRatio,
      width: 1536,
      mediaDataUrls: options.mediaDataUrls ?? null,
    });
    const slideTitle = escXml(String(ir?.slides?.[idx]?.title ?? scene.id ?? ""));
    const notes = escXml(ir?.slides?.[idx]?.speakerNotes ?? scene.speakerNotes ?? "");
    const activeCls = idx === 0 ? " active" : "";
    const notesBody = notes || "No speaker notes";
    return `<section class="slide${activeCls}" data-index="${idx}" data-search="${slideTitle} ${notes}"><div class="stage-svg">${svg}</div><aside class="notes-bar" hidden><strong>Speaker Notes</strong>: ${notesBody}</aside></section>`;
  }).join("");

  const css = "*{box-sizing:border-box}body{margin:0;background:#020617;color:#F8FAFC;font-family:Pretendard,sans-serif;display:flex;flex-direction:column;height:100vh;overflow:hidden}.deck{flex:1;display:flex;align-items:center;justify-content:center;padding:18px}.slide{display:none;max-width:1280px;width:100%}.slide.active{display:flex;flex-direction:column;gap:10px}.stage-svg{width:100%;border-radius:10px;overflow:hidden;box-shadow:0 24px 64px rgba(0,0,0,.55)}.stage-svg svg{display:block;width:100%;height:auto}.notes-bar{background:#0F172A;border:1px solid #334155;border-radius:8px;padding:10px 14px;font-size:13px;color:#CBD5E1;white-space:pre-wrap}.hud{display:flex;justify-content:space-between;align-items:center;gap:12px;padding:10px 20px;background:#0F172A;border-top:1px solid #1E293B;font-size:12px;color:#94A3B8}.hud input{background:#020617;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:5px 10px;font-size:12px;min-width:190px}.hud button{background:#1E293B;color:#F8FAFC;border:1px solid #334155;border-radius:6px;padding:5px 10px;cursor:pointer;margin-left:6px}";
  const js = [
    "const slides=[...document.querySelectorAll(\".slide\")];",
    "let idx=0,showNotes=false;",
    "const show=n=>{idx=Math.max(0,Math.min(slides.length-1,n));slides.forEach((s,i)=>{s.classList.toggle(\"active\",i===idx);const nb=s.querySelector(\".notes-bar\");if(nb)nb.hidden=!showNotes;});const c=document.getElementById(\"hudCounter\");if(c)c.textContent=(idx+1)+\" / \"+slides.length;};",
    "document.getElementById(\"prevBtn\").onclick=()=>show(idx-1);",
    "document.getElementById(\"nextBtn\").onclick=()=>show(idx+1);",
    "document.getElementById(\"notesBtn\").onclick=()=>{showNotes=!showNotes;show(idx);};",
    "const srch=document.getElementById(\"slideSearch\");if(srch)srch.oninput=()=>{const q=srch.value.trim().toLowerCase();if(!q)return;const hit=slides.findIndex(s=>(s.dataset.search||\"\").toLowerCase().includes(q));if(hit>=0)show(hit);};",
    "window.addEventListener(\"keydown\",e=>{if(document.activeElement===srch)return;if(e.key===\"ArrowRight\"||e.key===\" \")show(idx+1);if(e.key===\"ArrowLeft\")show(idx-1);if(e.key===\"Home\")show(0);if(e.key===\"End\")show(slides.length-1);if(e.key===\"n\"||e.key===\"N\"){showNotes=!showNotes;show(idx);}});",
  ].join("");
  return `<!doctype html><html lang="ko"><head><meta charset="utf-8"/><meta name="viewport" content="width=device-width,initial-scale=1"/><title>${title}</title><style>${css}</style></head><body><main class="deck">${slidesHtml}</main><footer class="hud"><span id="hudTitle">${title}</span><input id="slideSearch" type="search" placeholder="Search slides..."/><div><span id="hudCounter">1 / ${scenes.length}</span><button id="prevBtn">Prev</button><button id="nextBtn">Next</button><button id="notesBtn">Speaker Notes (N)</button></div></footer><script>${js}</script></body></html>`;
}
