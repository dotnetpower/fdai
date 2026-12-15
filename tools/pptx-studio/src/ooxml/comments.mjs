/** ECMA-376 PowerPoint native comments (`ppt/commentAuthors.xml` & `ppt/comments/commentN.xml`) + parser. */
import { escXml } from "../xml-utils.mjs";

const XML_DECL = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";
const EIGHTH_PT_PER_IN = 72 * 8;
const AUTHOR_RE = new RegExp("<p:cmAuthor\\b[^>]*\\bid=\"(\\d+)\"[^>]*\\bname=\"([^\"]*)\"[^>]*>", "g");
const CM_BLOCK_RE = new RegExp("<p:cm\\b([^>]*)>([\\s\\S]*?)</p:cm>", "g");
const AUTHOR_ID_RE = new RegExp("\\bauthorId=\"(\\d+)\"");
const DT_RE = new RegExp("\\bdt=\"([^\"]*)\"");
const POS_RE = new RegExp("<p:pos\\b[^>]*\\bx=\"(-?\\d+)\"[^>]*\\by=\"(-?\\d+)\"");
const TEXT_RE = new RegExp("<p:text>([\\s\\S]*?)</p:text>");

function unescXml(str) {
  return String(str ?? "")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, "\"")
    .replace(/&apos;/g, "\x27")
    .replace(/&amp;/g, "&");
}

function makeInitials(name) {
  const parts = String(name ?? "OP").trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "OP";
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return `${parts[0][0] ?? ""}${parts[1][0] ?? ""}`.toUpperCase();
}

export function collectCommentAuthors(scenes = []) {
  const authorMap = new Map();
  let nextId = 0;
  for (const scene of scenes) {
    const comments = Array.isArray(scene?.comments) ? scene.comments : [];
    for (const c of comments) {
      const name = String(c?.author ?? "Reviewer").trim() || "Reviewer";
      if (!authorMap.has(name)) {
        authorMap.set(name, {
          id: nextId,
          name,
          initials: String(c?.initials ?? makeInitials(name)).slice(0, 4),
          lastIdx: 0,
          clrIdx: nextId % 8,
        });
        nextId += 1;
      }
      const entry = authorMap.get(name);
      entry.lastIdx += 1;
    }
  }
  return authorMap;
}

export function commentAuthorsXml(authorMap) {
  const items = [...authorMap.values()].map((a) =>
    `<p:cmAuthor id="${a.id}" name="${escXml(a.name)}" initials="${escXml(a.initials)}" lastIdx="${Math.max(1, a.lastIdx)}" clrIdx="${a.clrIdx}"/>`,
  );
  return `${XML_DECL}
<p:cmAuthorLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  ${items.join("\n  ")}
</p:cmAuthorLst>`;
}

export function slideCommentsXml(comments = [], authorMap = new Map()) {
  const perAuthorIdx = new Map();
  const cmNodes = comments.map((c, ci) => {
    const authorName = String(c?.author ?? "Reviewer").trim() || "Reviewer";
    const author = authorMap.get(authorName) ?? { id: 0 };
    const idx = (perAuthorIdx.get(author.id) ?? 0) + 1;
    perAuthorIdx.set(author.id, idx);
    const dt = String(c?.createdAt ?? new Date().toISOString()).replace(/\.\d+Z$/, ".000");
    const xPos = Math.max(0, Math.round(Number(c?.x ?? 1.0 + ci * 0.4) * EIGHTH_PT_PER_IN));
    const yPos = Math.max(0, Math.round(Number(c?.y ?? 1.0 + ci * 0.3) * EIGHTH_PT_PER_IN));
    const prefix = c?.resolved ? "[Resolved] " : "";
    const replies = Array.isArray(c?.replies) && c.replies.length > 0
      ? `\n${c.replies.map((r) => `- ${r.author ?? "Reviewer"}: ${r.text ?? ""}`).join("\n")}`
      : "";
    const text = `${prefix}${String(c?.text ?? "")}${replies}`.trim();
    return `<p:cm authorId="${author.id}" dt="${escXml(dt)}" idx="${idx}"><p:pos x="${xPos}" y="${yPos}"/><p:text>${escXml(text)}</p:text></p:cm>`;
  });

  return `${XML_DECL}
<p:cmLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  ${cmNodes.join("\n  ")}
</p:cmLst>`;
}

export function parseCommentAuthorsXml(xml = "") {
  const byId = new Map();
  AUTHOR_RE.lastIndex = 0;
  let m;
  while ((m = AUTHOR_RE.exec(String(xml ?? ""))) !== null) {
    byId.set(Number(m[1]), unescXml(m[2]));
  }
  return byId;
}

export function parseCommentsXml(xml = "", authorsById = new Map()) {
  const results = [];
  CM_BLOCK_RE.lastIndex = 0;
  let m;
  let seq = 0;
  while ((m = CM_BLOCK_RE.exec(String(xml ?? ""))) !== null) {
    seq += 1;
    const attrs = m[1];
    const body = m[2];
    const authorIdM = attrs.match(AUTHOR_ID_RE);
    const dtM = attrs.match(DT_RE);
    const posM = body.match(POS_RE);
    const txtM = body.match(TEXT_RE);
    const authorId = authorIdM ? Number(authorIdM[1]) : 0;
    const rawText = txtM ? unescXml(txtM[1]) : "";
    const resolved = rawText.startsWith("[Resolved] ");
    const text = resolved ? rawText.slice("[Resolved] ".length) : rawText;
    results.push({
      id: `cmt-imp-${seq}`,
      author: authorsById.get(authorId) ?? `Author ${authorId + 1}`,
      createdAt: dtM ? dtM[1] : new Date().toISOString(),
      x: posM ? Number((Number(posM[1]) / EIGHTH_PT_PER_IN).toFixed(3)) : 1.0,
      y: posM ? Number((Number(posM[2]) / EIGHTH_PT_PER_IN).toFixed(3)) : 1.0,
      text,
      resolved,
      replies: [],
    });
  }
  return results;
}
