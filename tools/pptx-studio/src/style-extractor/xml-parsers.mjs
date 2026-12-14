/**
 * OOXML relationship, theme, background, layout, and slide-sampling parsers.
 */
import { posix } from "node:path";
import { hexLuminance, resolveColorFromXml } from "./color-utils.mjs";

export const EMU_PER_INCH = 914400;
export const EMU_PER_PT = 12700;

export function parseRelsMap(relsXml, basePartPath) {
  const map = new Map();
  if (!relsXml) return map;
  const baseDir = posix.dirname(basePartPath);
  for (const m of relsXml.matchAll(/<Relationship\b[^>]*>/g)) {
    const tag = m[0];
    const id = tag.match(/\bId="([^"]+)"/)?.[1];
    const type = tag.match(/\bType="([^"]+)"/)?.[1] ?? "";
    const target = tag.match(/\bTarget="([^"]+)"/)?.[1];
    const mode = tag.match(/\bTargetMode="([^"]+)"/)?.[1] ?? "";
    if (!id || !target || mode === "External") continue;
    const resolved = target.startsWith("/") ? target.slice(1) : posix.normalize(posix.join(baseDir, target));
    map.set(id, { id, type, target: resolved });
  }
  return map;
}

export function relsPathFor(partPath) {
  const dir = posix.dirname(partPath);
  const base = posix.basename(partPath);
  return `${dir}/_rels/${base}.rels`;
}

export function parseColorScheme(themeXml) {
  const colors = {};
  const schemeMatch = themeXml.match(/<a:clrScheme[^>]*name="([^"]*)"[^>]*>([\s\S]*?)<\/a:clrScheme>/);
  const schemeName = schemeMatch?.[1] ?? "Imported PPTX Style";
  const body = schemeMatch?.[2] ?? themeXml;
  const slots = [
    "dk1",
    "lt1",
    "dk2",
    "lt2",
    "accent1",
    "accent2",
    "accent3",
    "accent4",
    "accent5",
    "accent6",
    "hlink",
    "folHlink",
  ];
  for (const slot of slots) {
    const slotMatch = body.match(new RegExp(`<a:${slot}>([\\s\\S]*?)<\\/a:${slot}>`));
    if (!slotMatch) continue;
    const srgb = slotMatch[1].match(/<a:srgbClr[^>]*val="([0-9A-Fa-f]{6})"/);
    const sys = slotMatch[1].match(/<a:sysClr[^>]*lastClr="([0-9A-Fa-f]{6})"/);
    const val = (srgb?.[1] ?? sys?.[1] ?? "").toUpperCase();
    if (val) colors[slot] = val;
  }
  return { schemeName, colors };
}

export function parseThemeFonts(themeXml) {
  const majorLatin = themeXml.match(/<a:majorFont>[\s\S]*?<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? "Segoe UI";
  const minorLatin = themeXml.match(/<a:minorFont>[\s\S]*?<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? majorLatin;
  const majorEa = themeXml.match(/<a:majorFont>[\s\S]*?<a:ea[^>]*typeface="([^"]+)"/)?.[1] ?? "";
  const minorEa = themeXml.match(/<a:minorFont>[\s\S]*?<a:ea[^>]*typeface="([^"]+)"/)?.[1] ?? "";
  return { major: majorLatin, minor: minorLatin, majorEa, minorEa };
}

export function parseClrMap(masterXml) {
  const defaults = {
    bg1: "lt1",
    tx1: "dk1",
    bg2: "lt2",
    tx2: "dk2",
    accent1: "accent1",
    accent2: "accent2",
    accent3: "accent3",
    accent4: "accent4",
    accent5: "accent5",
    accent6: "accent6",
    hlink: "hlink",
    folHlink: "folHlink",
  };
  if (!masterXml) return defaults;
  const m = masterXml.match(/<p:clrMap\b([^>]*)\/>/);
  if (!m) return defaults;
  const attrs = m[1];
  for (const key of Object.keys(defaults)) {
    const am = attrs.match(new RegExp(`\\b${key}="([^"]+)"`));
    if (am) defaults[key] = am[1];
  }
  return defaults;
}

export function parseBgSpec(xml, colorCtx) {
  if (!xml) return null;
  const bgMatch = xml.match(/<p:bg\b[^>]*>([\s\S]*?)<\/p:bg>/);
  if (!bgMatch) return null;
  const inner = bgMatch[1];

  const gradM = inner.match(/<a:gradFill\b[^>]*>([\s\S]*?)<\/a:gradFill>/);
  if (gradM) {
    const gBody = gradM[1];
    const stops = [];
    for (const sm of gBody.matchAll(/<a:gs\s+pos="(\d+)">([\s\S]*?)<\/a:gs>/g)) {
      const col = resolveColorFromXml(sm[2], colorCtx);
      if (col) {
        stops.push({
          pos: Math.round(Number(sm[1]) / 1000),
          hex: col.hex,
          alpha: col.alpha,
        });
      }
    }
    if (stops.length >= 2) {
      stops.sort((a, b) => a.pos - b.pos);
      const angM = gBody.match(/<a:lin[^>]*ang="(\d+)"/);
      const angle = angM ? Math.round(Number(angM[1]) / 60000) : 135;
      const avgLum = stops.reduce((acc, s) => acc + hexLuminance(s.hex), 0) / stops.length;
      return {
        kind: "gradient",
        fill: { type: "linear", angle, stops },
        luminance: avgLum,
      };
    }
  }

  const solidM = inner.match(/<a:solidFill>([\s\S]*?)<\/a:solidFill>/);
  if (solidM) {
    const col = resolveColorFromXml(solidM[1], colorCtx);
    if (col) {
      return {
        kind: "solid",
        fill: { hex: col.hex, alpha: col.alpha },
        luminance: hexLuminance(col.hex),
      };
    }
  }

  const bgRefM = inner.match(/<p:bgRef\b[^>]*>([\s\S]*?)<\/p:bgRef>/);
  if (bgRefM) {
    const col = resolveColorFromXml(bgRefM[1], colorCtx);
    if (col) {
      return {
        kind: "solid",
        fill: { hex: col.hex, alpha: col.alpha },
        luminance: hexLuminance(col.hex),
      };
    }
  }

  if (/<a:blipFill\b/.test(inner)) {
    return { kind: "image", fill: null, luminance: null };
  }

  return null;
}

export function inferSlideTextLuminance(slideXml, colorCtx) {
  if (!slideXml) return null;
  let lumSum = 0;
  let count = 0;
  for (const m of slideXml.matchAll(/<a:rPr\b[^>]*>([\s\S]*?)<\/a:rPr>/g)) {
    const solid = m[1].match(/<a:solidFill>([\s\S]*?)<\/a:solidFill>/);
    if (!solid) continue;
    const col = resolveColorFromXml(solid[1], colorCtx);
    if (col) {
      lumSum += hexLuminance(col.hex);
      count += 1;
    }
  }
  return count > 0 ? lumSum / count : null;
}

export function classifyLayoutRole(layoutName = "", placeholders = []) {
  const n = layoutName.toLowerCase();
  if (/cover|title slide|^title\s*$/i.test(n)) return "cover";
  if (/section|divider|agenda|chapter|break/i.test(n)) return "section";
  if (/comparison|compare|vs\b/i.test(n)) return "comparison";
  if (/two\s+content|two\s+column|2\s*col|split/i.test(n)) return "two-column";
  if (/blank/i.test(n) || placeholders.every((p) => p.type === "ftr" || p.type === "sldNum" || p.type === "dt")) {
    return "blank";
  }
  if (placeholders.some((p) => p.type === "ctrTitle")) return "cover";
  if (placeholders.some((p) => p.type === "title") && placeholders.some((p) => p.type === "body")) {
    return "content";
  }
  return "other";
}

export function parseLayoutInfo(layoutPath, layoutXml) {
  const name = layoutXml.match(/<p:cSld[^>]*name="([^"]*)"/)?.[1] ?? posix.basename(layoutPath, ".xml");
  const placeholders = [];
  for (const sp of layoutXml.matchAll(/<p:sp\b[^>]*>([\s\S]*?)<\/p:sp>/g)) {
    const body = sp[1];
    const ph = body.match(/<p:ph\b([^>]*)\/?>/);
    if (!ph) continue;
    const type = ph[1].match(/\btype="([^"]+)"/)?.[1] ?? "body";
    const off = body.match(/<a:off\s+x="(-?\d+)"\s+y="(-?\d+)"/);
    const ext = body.match(/<a:ext\s+cx="(\d+)"\s+cy="(\d+)"/);
    placeholders.push({
      type,
      x: off ? Number((Number(off[1]) / EMU_PER_INCH).toFixed(2)) : null,
      y: off ? Number((Number(off[2]) / EMU_PER_INCH).toFixed(2)) : null,
      w: ext ? Number((Number(ext[1]) / EMU_PER_INCH).toFixed(2)) : null,
      h: ext ? Number((Number(ext[2]) / EMU_PER_INCH).toFixed(2)) : null,
    });
  }
  const hasExplicitBg = /<p:bg\b/.test(layoutXml);
  const hasBgImage = /<p:bg\b[\s\S]*?<a:blipFill\b/.test(layoutXml);
  return {
    path: layoutPath,
    name,
    role: classifyLayoutRole(name, placeholders),
    placeholderCount: placeholders.length,
    placeholders,
    hasExplicitBg,
    hasBgImage,
  };
}

export function numericMode(values, step = 0.05) {
  if (!values || values.length === 0) return null;
  const buckets = new Map();
  for (const v of values) {
    const b = Math.round(v / step) * step;
    const key = b.toFixed(2);
    buckets.set(key, (buckets.get(key) ?? 0) + 1);
  }
  let bestKey = null;
  let bestCnt = -1;
  for (const [k, cnt] of buckets.entries()) {
    if (cnt > bestCnt) {
      bestCnt = cnt;
      bestKey = k;
    }
  }
  return bestKey !== null ? Number(bestKey) : null;
}

export function pickRepresentativeSlides(slidePaths, options = {}, maxSamples = 20) {
  const ordered = [...slidePaths].sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );
  if (ordered.length <= maxSamples) return ordered;
  const chosen = new Set();
  chosen.add(ordered[0]);
  chosen.add(ordered[ordered.length - 1]);
  if (options.coverSlideNumber) {
    const p = `ppt/slides/slide${Number(options.coverSlideNumber)}.xml`;
    if (ordered.includes(p)) chosen.add(p);
  }
  if (options.contentSlideNumber) {
    const p = `ppt/slides/slide${Number(options.contentSlideNumber)}.xml`;
    if (ordered.includes(p)) chosen.add(p);
  }
  const step = ordered.length / (maxSamples - chosen.size);
  for (let i = 0; i < ordered.length && chosen.size < maxSamples; i += Math.max(1, step)) {
    chosen.add(ordered[Math.floor(i)]);
  }
  return [...chosen].sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );
}
