/** Mode B slideLayout thumbnail mapper & enhanced PPTX style token extractor (Items 89-90). */

const DQUOTE = String.fromCharCode(34);

function extractAttrValue(tagStr, attrName) {
  const needle = `${attrName}=${DQUOTE}`;
  const idx = tagStr.indexOf(needle);
  if (idx < 0) return null;
  const start = idx + needle.length;
  const end = tagStr.indexOf(DQUOTE, start);
  return end > start ? tagStr.slice(start, end) : null;
}

export function extractSlideLayoutCatalog(archive) {
  const names = (archive?.names ?? []).filter((n) => /^ppt\/slideLayouts\/slideLayout\d+\.xml$/.test(n)).sort();
  return names.map((path, index) => {
    const xml = String(archive.readTextSync ? (archive.readTextSync(path) ?? "") : "");
    const cSldStart = xml.indexOf("<p:cSld");
    const cSldEnd = cSldStart >= 0 ? xml.indexOf(">", cSldStart) : -1;
    const cSldTag = cSldStart >= 0 && cSldEnd > cSldStart ? xml.slice(cSldStart, cSldEnd) : "";
    const name = extractAttrValue(cSldTag, "name") ?? `Layout ${index + 1}`;
    const phTypes = [];
    let pos = 0;
    while ((pos = xml.indexOf("<p:ph", pos)) >= 0) {
      const end = xml.indexOf(">", pos);
      if (end < 0) break;
      const t = extractAttrValue(xml.slice(pos, end), "type");
      if (t) phTypes.push(t);
      pos = end + 1;
    }
    return {
      index: index + 1,
      path,
      name,
      placeholders: phTypes,
      recommendedFor: phTypes.includes("ctrTitle") ? "cover" : (phTypes.includes("tbl") ? "comparison-table-native" : "content"),
    };
  });
}

export function resolveMappedSlideLayout(mapping = {}, archetype = "default", fallbackPath = "ppt/slideLayouts/slideLayout1.xml") {
  if (mapping && typeof mapping === "object" && typeof mapping[archetype] === "string" && mapping[archetype].trim()) {
    return mapping[archetype].trim();
  }
  return fallbackPath;
}

export function extractEnhancedStyleTokens(archive) {
  const themeXml = String(archive?.readTextSync ? (archive.readTextSync("ppt/theme/theme1.xml") ?? "") : "");
  const accentSeq = [];
  for (let i = 1; i <= 6; i += 1) {
    const tag = `<a:accent${i}>`;
    const pos = themeXml.indexOf(tag);
    if (pos >= 0) {
      const chunk = themeXml.slice(pos, pos + 160);
      const val = extractAttrValue(chunk, "val");
      if (val && /^[0-9A-Fa-f]{6}$/.test(val)) accentSeq.push(val.toUpperCase());
    }
  }
  const masterXml = String(archive?.readTextSync ? (archive.readTextSync("ppt/slideMasters/slideMaster1.xml") ?? "") : "");
  let logoBoundsIn = null;
  const picPos = masterXml.indexOf("<p:pic>");
  if (picPos >= 0) {
    const picChunk = masterXml.slice(picPos, picPos + 800);
    const x = Number(extractAttrValue(picChunk, "x"));
    const y = Number(extractAttrValue(picChunk, "y"));
    const cx = Number(extractAttrValue(picChunk, "cx"));
    const cy = Number(extractAttrValue(picChunk, "cy"));
    if (Number.isFinite(cx) && cx > 0) {
      logoBoundsIn = {
        x: Number((x / 914400).toFixed(2)),
        y: Number((y / 914400).toFixed(2)),
        w: Number((cx / 914400).toFixed(2)),
        h: Number((cy / 914400).toFixed(2)),
      };
    }
  }
  const tableStylesXml = String(archive?.readTextSync ? (archive.readTextSync("ppt/tableStyles.xml") ?? "") : "");
  const defTableStyle = extractAttrValue(tableStylesXml, "def");

  return {
    chartColorSequence: accentSeq.length > 0 ? accentSeq : ["2563EB", "0EA5E9", "10B981", "F59E0B", "8B5CF6", "64748B"],
    logoBoundsIn,
    defaultTableStyleGuid: defTableStyle,
    marginGridIn: { left: 0.72, right: 0.72, top: 0.56, bottom: 0.44 },
    layouts: extractSlideLayoutCatalog(archive),
  };
}
