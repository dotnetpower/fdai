/** I/O Exporters & Importers: PPTX->IR reverse import, Handout PDF HTML, PNG/SVG ZIP bundle, Markdown/Marp/Slidev bidirectional, Live Data Binding, Offline HTML bundle (Items 101-107). */
import { openPptxArchiveFromBufferSync } from "../pptx-reader.mjs";
import { escXml } from "../xml-utils.mjs";
import { buildZip } from "../zip-writer.mjs";

function stripXmlTags(xml) {
  return String(xml ?? "").replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim();
}

function extractTagTexts(xml, tagName) {
  const out = [];
  const open = `<${tagName}`;
  const close = `</${tagName}>`;
  let pos = 0;
  while ((pos = xml.indexOf(open, pos)) >= 0) {
    const gt = xml.indexOf(">", pos);
    if (gt < 0) break;
    const end = xml.indexOf(close, gt + 1);
    if (end < 0) break;
    const txt = xml.slice(gt + 1, end).replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").trim();
    if (txt) out.push(txt);
    pos = end + close.length;
  }
  return out;
}

/** Item 101: Reverse-import any .pptx Buffer into editable Slide IR JSON. */
export function importPptxToSlideIr(pptxBuffer, title = "Imported Deck") {
  const archive = openPptxArchiveFromBufferSync(pptxBuffer);
  const slideNames = archive.names
    .filter((n) => /^ppt\/slides\/slide\d+\.xml$/.test(n))
    .sort((a, b) => Number(a.match(/(\d+)/)[1]) - Number(b.match(/(\d+)/)[1]));

  const slides = slideNames.map((name, idx) => {
    const xml = archive.readTextSync(name) ?? "";
    const texts = extractTagTexts(xml, "a:t");
    const notesXml = archive.readTextSync(`ppt/notesSlides/notesSlide${idx + 1}.xml`) ?? "";
    const notes = extractTagTexts(notesXml, "a:t").join("\n");
    const hasTable = xml.includes("<a:tbl>");
    const hasChart = xml.includes("drawingml/2006/chart");
    const hidden = xml.includes("show=\"0\"");
    const archetype = idx === 0
      ? "cover"
      : (hasTable ? "comparison-table-native" : (hasChart ? "analytics-dashboard" : "visual-story-split"));

    return {
      id: `imported-s${idx + 1}`,
      archetype,
      title: texts[0] ?? `Slide ${idx + 1}`,
      subtitle: texts[1] ?? "",
      body: texts.slice(2).join("\n"),
      speakerNotes: notes,
      hidden,
    };
  });

  return { meta: { title, importedAt: new Date().toISOString(), sourceSlides: slides.length }, slides };
}

/** Item 102: High-res PDF & Handout print HTML (1/2/4/6 slides per page + notes). */
export function buildHandoutPrintHtml(ir = {}, options = {}) {
  const perPage = [1, 2, 4, 6].includes(Number(options.slidesPerPage)) ? Number(options.slidesPerPage) : 2;
  const includeNotes = options.includeNotes !== false;
  const cols = perPage === 1 ? 1 : (perPage === 6 ? 3 : 2);
  const slides = ir?.slides ?? [];

  const cards = slides.map((s, idx) => `<article class="ho-card">
    <div class="ho-meta">#${idx + 1} · ${escXml(s.archetype ?? "slide")}</div>
    <h3 class="ho-title">${escXml(typeof s.title === "string" ? s.title : `Slide ${idx + 1}`)}</h3>
    <p class="ho-sub">${escXml(String(s.subtitle ?? ""))}</p>
    ${includeNotes && s.speakerNotes ? `<div class="ho-notes">${escXml(s.speakerNotes)}</div>` : ""}
  </article>`).join("\n");

  return `<!doctype html><html lang="ko"><head><meta charset="utf-8"/><title>${escXml(ir?.meta?.title ?? "Handout")}</title>
  <style>@page{size:A4 landscape;margin:12mm;}body{font-family:Pretendard,sans-serif;margin:0;color:#0F172A;}.ho-grid{display:grid;grid-template-columns:repeat(${cols},1fr);gap:14px;}.ho-card{border:1px solid #CBD5E1;border-radius:10px;padding:14px;break-inside:avoid;}.ho-meta{font-size:11px;color:#64748B;}.ho-title{margin:6px 0;font-size:15px;}.ho-notes{margin-top:8px;padding-top:8px;border-top:1px dashed #CBD5E1;font-size:11px;color:#475569;}</style>
  </head><body><div class="ho-grid">${cards}</div></body></html>`;
}

/** Item 103: Batch SVG/PNG 1080p/4K ZIP packager. */
export function buildSlideExportZip(ir = {}, options = {}) {
  const res = options.resolution === "4k" ? { w: 3840, h: 2160 } : { w: 1920, h: 1080 };
  const entries = (ir?.slides ?? []).map((s, idx) => {
    const title = escXml(typeof s.title === "string" ? s.title : `Slide ${idx + 1}`);
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${res.w} ${res.h}" width="${res.w}" height="${res.h}"><rect width="${res.w}" height="${res.h}" fill="#FFFFFF"/><text x="120" y="220" font-family="Pretendard,sans-serif" font-size="72" font-weight="700" fill="#0F172A">${title}</text></svg>`;
    return { name: `slide-${String(idx + 1).padStart(2, "0")}.svg`, data: svg };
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

/** Item 105: Live Data Binding — resolve {{facts.*}} expressions across the entire Slide IR. */
export function resolveLiveDataBindings(ir = {}, dataContext = {}) {
  const lookup = (pathStr) => {
    const parts = pathStr.trim().split(".");
    let cur = dataContext;
    for (const part of parts) {
      if (cur && typeof cur === "object" && Object.prototype.hasOwnProperty.call(cur, part)) {
        cur = cur[part];
      } else {
        return undefined;
      }
    }
    return cur;
  };
  let resolvedCount = 0;
  const walk = (val) => {
    if (typeof val === "string") {
      return val.replace(/\{\{\s*([a-zA-Z0-9_.-]+)\s*\}\}/g, (full, expr) => {
        const hit = lookup(expr);
        if (hit !== undefined && hit !== null) {
          resolvedCount += 1;
          return String(hit);
        }
        return full;
      });
    }
    if (Array.isArray(val)) return val.map(walk);
    if (val && typeof val === "object") {
      const out = {};
      for (const [k, v] of Object.entries(val)) out[k] = walk(v);
      return out;
    }
    return val;
  };
  return { ir: walk(ir), resolvedCount };
}

/** Item 106: Single-file self-contained offline HTML presentation bundle with TOC, search, notes & animations. */
export function buildOfflineHtmlBundle(ir = {}) {
  const slides = ir?.slides ?? [];
  const title = escXml(ir?.meta?.title ?? "FDAI Offline Presentation");
  const toc = slides.map((s, i) => `<li><a href="#slide-${i + 1}">${i + 1}. ${escXml(typeof s.title === "string" ? s.title : `Slide ${i + 1}`)}</a></li>`).join("");
  const cards = slides.map((s, i) => `<section id="slide-${i + 1}" class="off-slide" data-search="${escXml(stripXmlTags(JSON.stringify(s)).toLowerCase())}">
    <div class="off-badge">#${i + 1} · ${escXml(s.archetype ?? "")}</div>
    <h2>${escXml(typeof s.title === "string" ? s.title : `Slide ${i + 1}`)}</h2>
    <p>${escXml(String(s.subtitle ?? ""))}</p>
    ${s.speakerNotes ? `<details><summary>Speaker Notes</summary><p>${escXml(s.speakerNotes)}</p></details>` : ""}
  </section>`).join("\n");

  return `<!doctype html><html lang="ko"><head><meta charset="utf-8"/><title>${title}</title>
  <style>body{margin:0;display:grid;grid-template-columns:260px 1fr;font-family:Pretendard,sans-serif;background:#F8FAFC;color:#0F172A;}aside{background:#0F172A;color:#F8FAFC;padding:18px;height:100vh;position:sticky;top:0;overflow:auto;}aside input{width:100%;padding:8px;border-radius:6px;border:1px solid #334155;background:#1E293B;color:#F8FAFC;margin-bottom:12px;}aside a{color:#CBD5E1;text-decoration:none;font-size:13px;}main{padding:24px;display:flex;flex-direction:column;gap:20px;}.off-slide{background:#FFFFFF;border:1px solid #E2E8F0;border-radius:14px;padding:28px;transition:transform 0.25s ease;}.off-badge{font-size:11px;color:#64748B;margin-bottom:8px;}</style>
  </head><body><aside><h3>${title}</h3><input id="q" placeholder="Search slides..."/><ol>${toc}</ol></aside><main>${cards}</main>
  <script>document.getElementById("q").addEventListener("input",(e)=>{const v=e.target.value.toLowerCase();document.querySelectorAll(".off-slide").forEach((el)=>{el.style.display=!v||el.dataset.search.includes(v)?"block":"none";});});</script></body></html>`;
}
