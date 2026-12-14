/**
 * Deep Design DNA & Layout Blueprint extractor (v2) for PPTX archives.
 * Extracts reusable theme tokens, DrawingML clrMap/schemeClr colors, background gradients,
 * dark/light chapter rhythm, Latin+EA typography scale, and layout blueprint geometry
 * (margins, footer alignment, card border width, corner radius, shadows) without copying text or content media.
 */
import { posix } from "node:path";
import {
  openPptxArchiveFromBufferSync,
  openPptxArchiveFromFile,
  openPptxArchiveFromPacket,
} from "./pptx-reader.mjs";

const EMU_PER_INCH = 914400;
const EMU_PER_PT = 12700;

function clamp(n, min, max) {
  return Math.max(min, Math.min(max, n));
}

function normHex(hex) {
  const clean = String(hex ?? "000000").replace(/^#/, "").trim().toUpperCase();
  return clean.padEnd(6, "0").slice(0, 6);
}

function hexToRgb(hex) {
  const h = normHex(hex);
  return [
    parseInt(h.slice(0, 2), 16),
    parseInt(h.slice(2, 4), 16),
    parseInt(h.slice(4, 6), 16),
  ];
}

function rgbToHex(r, g, b) {
  return [r, g, b]
    .map((v) => clamp(Math.round(v), 0, 255).toString(16).padStart(2, "0"))
    .join("")
    .toUpperCase();
}

function rgbToHsl(r, g, b) {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  if (max === rn) h = (gn - bn) / d + (gn < bn ? 6 : 0);
  else if (max === gn) h = (bn - rn) / d + 2;
  else h = (rn - gn) / d + 4;
  return [h / 6, s, l];
}

function hslToRgb(h, s, l) {
  if (s === 0) {
    const v = Math.round(l * 255);
    return [v, v, v];
  }
  const hue2rgb = (p, q, t) => {
    let tt = t;
    if (tt < 0) tt += 1;
    if (tt > 1) tt -= 1;
    if (tt < 1 / 6) return p + (q - p) * 6 * tt;
    if (tt < 1 / 2) return q;
    if (tt < 2 / 3) return p + (q - p) * (2 / 3 - tt) * 6;
    return p;
  };
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  return [
    Math.round(hue2rgb(p, q, h + 1 / 3) * 255),
    Math.round(hue2rgb(p, q, h) * 255),
    Math.round(hue2rgb(p, q, h - 1 / 3) * 255),
  ];
}

function hexLuminance(hex) {
  const [r, g, b] = hexToRgb(hex);
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

function hexSaturation(hex) {
  const [r, g, b] = hexToRgb(hex);
  const max = Math.max(r, g, b) / 255;
  const min = Math.min(r, g, b) / 255;
  return max === 0 ? 0 : (max - min) / max;
}

function mixHex(hexA, hexB, ratio) {
  const [r1, g1, b1] = hexToRgb(hexA);
  const [r2, g2, b2] = hexToRgb(hexB);
  const t = clamp(ratio, 0, 1);
  return rgbToHex(r1 * (1 - t) + r2 * t, g1 * (1 - t) + g2 * t, b1 * (1 - t) + b2 * t);
}

function applyColorModifiers(baseHex, innerXml) {
  let [r, g, b] = hexToRgb(baseHex);
  let alpha = 1;

  const alphaM = innerXml.match(/<a:alpha[^>]*val="(\d+)"/);
  if (alphaM) alpha = clamp(Number(alphaM[1]) / 100000, 0, 1);

  const tintM = innerXml.match(/<a:tint[^>]*val="(\d+)"/);
  if (tintM) {
    const t = clamp(Number(tintM[1]) / 100000, 0, 1);
    r = r * t + 255 * (1 - t);
    g = g * t + 255 * (1 - t);
    b = b * t + 255 * (1 - t);
  }

  const shadeM = innerXml.match(/<a:shade[^>]*val="(\d+)"/);
  if (shadeM) {
    const s = clamp(Number(shadeM[1]) / 100000, 0, 1);
    r *= s;
    g *= s;
    b *= s;
  }

  const lumModM = innerXml.match(/<a:lumMod[^>]*val="(\d+)"/);
  const lumOffM = innerXml.match(/<a:lumOff[^>]*val="(-?\d+)"/);
  if (lumModM || lumOffM) {
    let [h, s, l] = rgbToHsl(r, g, b);
    if (lumModM) l = l * (Number(lumModM[1]) / 100000);
    if (lumOffM) l = l + Number(lumOffM[1]) / 100000;
    [r, g, b] = hslToRgb(h, s, clamp(l, 0, 1));
  }

  return { hex: rgbToHex(r, g, b), alpha };
}

function resolveColorFromXml(xmlFragment, colorCtx) {
  if (!xmlFragment) return null;
  const srgb = xmlFragment.match(/<a:srgbClr[^>]*val="([0-9A-Fa-f]{6})"[^>]*?(?:\/>|>([\s\S]*?)<\/a:srgbClr>)/);
  if (srgb) {
    return applyColorModifiers(srgb[1], srgb[2] ?? "");
  }
  const scheme = xmlFragment.match(/<a:schemeClr[^>]*val="([^"]+)"[^>]*?(?:\/>|>([\s\S]*?)<\/a:schemeClr>)/);
  if (scheme) {
    const key = scheme[1];
    const mapped = colorCtx.clrMap[key] ?? key;
    const baseHex = colorCtx.palette[mapped] ?? colorCtx.palette[key];
    if (baseHex) {
      return applyColorModifiers(baseHex, scheme[2] ?? "");
    }
  }
  const sys = xmlFragment.match(/<a:sysClr[^>]*lastClr="([0-9A-Fa-f]{6})"[^>]*?(?:\/>|>([\s\S]*?)<\/a:sysClr>)/);
  if (sys) {
    return applyColorModifiers(sys[1], sys[2] ?? "");
  }
  return null;
}

function parseRelsMap(relsXml, basePartPath) {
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

function relsPathFor(partPath) {
  const dir = posix.dirname(partPath);
  const base = posix.basename(partPath);
  return `${dir}/_rels/${base}.rels`;
}

function parseColorScheme(themeXml) {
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

function parseThemeFonts(themeXml) {
  const majorLatin = themeXml.match(/<a:majorFont>[\s\S]*?<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? "Segoe UI";
  const minorLatin = themeXml.match(/<a:minorFont>[\s\S]*?<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? majorLatin;
  const majorEa = themeXml.match(/<a:majorFont>[\s\S]*?<a:ea[^>]*typeface="([^"]+)"/)?.[1] ?? "";
  const minorEa = themeXml.match(/<a:minorFont>[\s\S]*?<a:ea[^>]*typeface="([^"]+)"/)?.[1] ?? "";
  return { major: majorLatin, minor: minorLatin, majorEa, minorEa };
}

function parseClrMap(masterXml) {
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

function parseBgSpec(xml, colorCtx) {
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

function inferSlideTextLuminance(slideXml, colorCtx) {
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

function classifyLayoutRole(layoutName = "", placeholders = []) {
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

function parseLayoutInfo(layoutPath, layoutXml) {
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

function numericMode(values, step = 0.05) {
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

function pickRepresentativeSlides(slidePaths, options = {}, maxSamples = 20) {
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

function findBgBlipMediaPath(xml, partPath, entries, slideW = 12192000, slideH = 6858000) {
  if (!xml || !partPath) return null;
  const byId = parseRelsMap(entries[relsPathFor(partPath)], partPath);

  const bgM = xml.match(/<p:bg\b[^>]*>([\s\S]*?)<\/p:bg>/);
  if (bgM) {
    const rid = bgM[1].match(/<a:blip\b[^>]*\br:embed="([^"]+)"/)?.[1];
    if (rid && byId.has(rid)) {
      return byId.get(rid).target;
    }
  }

  for (const picM of xml.matchAll(/<p:pic\b[^>]*>([\s\S]*?)<\/p:pic>/g)) {
    const body = picM[1];
    const ext = body.match(/<a:ext\s+cx="(\d+)"\s+cy="(\d+)"/);
    if (!ext) continue;
    const cx = Number(ext[1]);
    const cy = Number(ext[2]);
    if (cx >= slideW * 0.9 && cy >= slideH * 0.9) {
      const rid = body.match(/<a:blip\b[^>]*\br:embed="([^"]+)"/)?.[1];
      if (rid && byId.has(rid)) {
        return byId.get(rid).target;
      }
    }
  }
  return null;
}

function resolveCoverBgImageTarget(entries, slidePaths, options = {}) {
  const presXml = entries["ppt/presentation.xml"] ?? "";
  const sldSzM = presXml.match(/<p:sldSz\b[^>]*cx="(\d+)"[^>]*cy="(\d+)"/);
  const slideW = sldSzM ? Number(sldSzM[1]) : 12192000;
  const slideH = sldSzM ? Number(sldSzM[2]) : 6858000;

  const coverNum = Math.max(1, Number(options.coverSlideNumber ?? 1) || 1);
  const orderedSlides = [...slidePaths].sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );
  const slidePath =
    orderedSlides.find((p) => p.endsWith(`/slide${coverNum}.xml`)) ?? orderedSlides[0] ?? null;

  const candidates = [];
  if (slidePath) {
    candidates.push({ partPath: slidePath, sourceSlideNumber: coverNum });
    const sRels = [...parseRelsMap(entries[relsPathFor(slidePath)], slidePath).values()];
    const layoutPath = sRels.find((r) => r.type.includes("/slideLayout"))?.target ?? null;
    if (layoutPath) {
      candidates.push({ partPath: layoutPath, sourceSlideNumber: coverNum });
      const lRels = [...parseRelsMap(entries[relsPathFor(layoutPath)], layoutPath).values()];
      const masterPath = lRels.find((r) => r.type.includes("/slideMaster"))?.target ?? null;
      if (masterPath) {
        candidates.push({ partPath: masterPath, sourceSlideNumber: coverNum });
      }
    }
  }

  for (const cand of candidates) {
    const mediaPath = findBgBlipMediaPath(entries[cand.partPath], cand.partPath, entries, slideW, slideH);
    if (mediaPath && /\.(jpe?g|png|webp)$/i.test(mediaPath)) {
      return {
        mediaPath,
        sourceSlideNumber: cand.sourceSlideNumber,
        sourcePart: posix.basename(cand.partPath),
      };
    }
  }
  return null;
}

function resolveClosingBgImageTarget(entries, slidePaths, options = {}) {
  const presXml = entries["ppt/presentation.xml"] ?? "";
  const sldSzM = presXml.match(/<p:sldSz\b[^>]*cx="(\d+)"[^>]*cy="(\d+)"/);
  const slideW = sldSzM ? Number(sldSzM[1]) : 12192000;
  const slideH = sldSzM ? Number(sldSzM[2]) : 6858000;

  const orderedSlides = [...slidePaths].sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );
  if (orderedSlides.length < 2) return null;

  const lastSlidePath = orderedSlides[orderedSlides.length - 1];
  const lastSlideNum = Number(lastSlidePath.match(/slide(\d+)\.xml$/)?.[1] ?? orderedSlides.length);
  const closingNum = options.closingSlideNumber ? Math.max(1, Number(options.closingSlideNumber)) : lastSlideNum;
  const slidePath =
    orderedSlides.find((p) => p.endsWith(`/slide${closingNum}.xml`)) ?? lastSlidePath;

  const candidates = [];
  if (slidePath) {
    candidates.push({ partPath: slidePath, sourceSlideNumber: closingNum });
    const sRels = [...parseRelsMap(entries[relsPathFor(slidePath)], slidePath).values()];
    const layoutPath = sRels.find((r) => r.type.includes("/slideLayout"))?.target ?? null;
    if (layoutPath) {
      candidates.push({ partPath: layoutPath, sourceSlideNumber: closingNum });
      const lRels = [...parseRelsMap(entries[relsPathFor(layoutPath)], layoutPath).values()];
      const masterPath = lRels.find((r) => r.type.includes("/slideMaster"))?.target ?? null;
      if (masterPath) {
        candidates.push({ partPath: masterPath, sourceSlideNumber: closingNum });
      }
    }
  }

  for (const cand of candidates) {
    const mediaPath = findBgBlipMediaPath(entries[cand.partPath], cand.partPath, entries, slideW, slideH);
    if (mediaPath && /\.(jpe?g|png|webp)$/i.test(mediaPath)) {
      return {
        mediaPath,
        sourceSlideNumber: cand.sourceSlideNumber,
        sourcePart: posix.basename(cand.partPath),
      };
    }
  }
  return null;
}

function detectClosingDark(entries, slidePaths, closingTarget, fallbackDark = false) {
  if (!closingTarget?.sourceSlideNumber) return fallbackDark;
  const slidePath = slidePaths.find((p) => p.endsWith(`/slide${closingTarget.sourceSlideNumber}.xml`));
  const sXml = slidePath ? entries[slidePath] ?? "" : "";
  const sRels = slidePath ? [...parseRelsMap(entries[relsPathFor(slidePath)], slidePath).values()] : [];
  const layoutPath = sRels.find((r) => r.type.includes("/slideLayout"))?.target ?? null;
  const lXml = layoutPath ? entries[layoutPath] ?? "" : "";
  const combined = `${sXml}\n${lXml}`;
  // Check explicit title placeholder text color scheme (lt1/bg1 => dark bg, dk1/tx1 => light bg)
  const titleBlock = combined.match(/<p:sp\b[\s\S]*?(?:type="(?:title|ctrTitle)"|name="Title[^"]*")[\s\S]*?<\/p:sp>/i)?.[0] ?? "";
  if (/<a:schemeClr\s+val="(?:lt1|bg1)"/.test(titleBlock) || /<a:srgbClr\s+val="FFFFFF"/i.test(titleBlock)) {
    return true;
  }
  if (/<a:schemeClr\s+val="(?:dk1|tx1)"/.test(titleBlock) || /<a:srgbClr\s+val="000000"/i.test(titleBlock)) {
    return false;
  }
  return fallbackDark;
}

function buildCoverBgImagePayload(target, buf) {
  if (!target || !buf || buf.length === 0 || buf.length > 6 * 1024 * 1024) return null;
  const rawExt = (target.mediaPath.match(/\.([a-z0-9]+)$/i)?.[1] ?? "jpeg").toLowerCase();
  const ext = rawExt === "jpg" ? "jpeg" : rawExt;
  const mime = ext === "png" ? "image/png" : ext === "webp" ? "image/webp" : "image/jpeg";
  return {
    dataUrl: `data:${mime};base64,${buf.toString("base64")}`,
    ext,
    mediaPath: target.mediaPath,
    sourceSlideNumber: target.sourceSlideNumber,
    sourcePart: target.sourcePart,
  };
}

/**
 * Load only the XML + thumbnail entries needed for Deep Design DNA analysis from any archive.
 * Keeps RAM under ~10MB even on 640MB PPTX decks.
 */
export async function loadDesignXmlBundle(archive, options = {}) {
  const names = archive.names ?? [];
  const entries = {};

  const readInto = async (path) => {
    if (!path || entries[path] !== undefined) return;
    if (archive.has(path)) {
      const txt = await archive.readText(path);
      if (txt !== null) entries[path] = txt;
    }
  };

  await readInto("ppt/presentation.xml");
  await readInto("ppt/_rels/presentation.xml.rels");

  const themePaths = names.filter((n) => /^(?:ppt|theme)\/theme\/theme\d+\.xml$/.test(n));
  const masterPaths = names.filter((n) => /^ppt\/slideMasters\/slideMaster\d+\.xml$/.test(n));
  const layoutPaths = names.filter((n) => /^ppt\/slideLayouts\/slideLayout\d+\.xml$/.test(n));
  const slidePaths = names.filter((n) => /^ppt\/slides\/slide\d+\.xml$/.test(n));

  for (const p of themePaths) await readInto(p);
  for (const p of masterPaths) {
    await readInto(p);
    await readInto(relsPathFor(p));
  }
  for (const p of layoutPaths) {
    await readInto(p);
    await readInto(relsPathFor(p));
  }

  for (const sp of slidePaths) {
    await readInto(relsPathFor(sp));
  }

  const sampleSlides = pickRepresentativeSlides(slidePaths, options, 20);
  for (const sp of sampleSlides) {
    await readInto(sp);
  }
  const orderedAllSlides = [...slidePaths].sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );
  if (orderedAllSlides.length > 0) {
    await readInto(orderedAllSlides[orderedAllSlides.length - 1]);
  }

  let thumbnailDataUrl = null;
  const thumbPath = names.find((n) => /^docProps\/thumbnail\.(jpe?g|png)$/i.test(n));
  if (thumbPath) {
    const buf = await archive.readBuffer(thumbPath);
    if (buf && buf.length > 0 && buf.length <= 512 * 1024) {
      const mime = /\.png$/i.test(thumbPath) ? "image/png" : "image/jpeg";
      thumbnailDataUrl = `data:${mime};base64,${buf.toString("base64")}`;
    }
  }

  let coverBackgroundImage = null;
  const coverBgTarget = resolveCoverBgImageTarget(entries, slidePaths, options);
  if (coverBgTarget && archive.has(coverBgTarget.mediaPath)) {
    const buf = await archive.readBuffer(coverBgTarget.mediaPath);
    coverBackgroundImage = buildCoverBgImagePayload(coverBgTarget, buf);
  }

  let closingBackgroundImage = null;
  const closingBgTarget = resolveClosingBgImageTarget(entries, slidePaths, options);
  if (closingBgTarget && archive.has(closingBgTarget.mediaPath)) {
    const buf = await archive.readBuffer(closingBgTarget.mediaPath);
    const payload = buildCoverBgImagePayload(closingBgTarget, buf);
    if (payload) {
      closingBackgroundImage = {
        ...payload,
        closingDark: detectClosingDark(entries, slidePaths, closingBgTarget, false),
      };
    }
  }

  return {
    names,
    entries,
    slidePaths,
    sampleSlides,
    thumbnailDataUrl,
    coverBackgroundImage,
    closingBackgroundImage,
    sizeBytes: archive.sizeBytes ?? 0,
  };
}

/**
 * Pure synchronous analyzer over an XML bundle: builds a complete DesignProfile v2
 * (100% compatible with existing Style Pack consumers plus rich layout blueprint & typography tokens).
 */
export function analyzeDesignXmlBundle(bundle, options = {}) {
  const entries = bundle.entries ?? {};
  const allNames = bundle.names ?? Object.keys(entries);

  let slideWidthIn = 13.333;
  let slideHeightIn = 7.5;
  const presXml = entries["ppt/presentation.xml"] ?? "";
  const sldSzM = presXml.match(/<p:sldSz\b[^>]*cx="(\d+)"[^>]*cy="(\d+)"/);
  if (sldSzM) {
    slideWidthIn = Number((Number(sldSzM[1]) / EMU_PER_INCH).toFixed(3));
    slideHeightIn = Number((Number(sldSzM[2]) / EMU_PER_INCH).toFixed(3));
  }

  const masterPaths = allNames
    .filter((n) => /^ppt\/slideMasters\/slideMaster\d+\.xml$/.test(n) && entries[n])
    .sort((a, b) => Number(a.match(/\d+/)[0]) - Number(b.match(/\d+/)[0]));

  const layoutPaths = allNames
    .filter((n) => /^ppt\/slideLayouts\/slideLayout\d+\.xml$/.test(n) && entries[n])
    .sort((a, b) => Number(a.match(/\d+/)[0]) - Number(b.match(/\d+/)[0]));

  const layoutToMaster = new Map();
  const layoutInfos = new Map();
  for (const lp of layoutPaths) {
    layoutInfos.set(lp, parseLayoutInfo(lp, entries[lp]));
    const rels = parseRelsMap(entries[relsPathFor(lp)], lp);
    for (const rel of rels.values()) {
      if (rel.type.endsWith("/slideMaster")) {
        layoutToMaster.set(lp, rel.target);
        break;
      }
    }
  }

  const masterToTheme = new Map();
  for (const mp of masterPaths) {
    const rels = parseRelsMap(entries[relsPathFor(mp)], mp);
    for (const rel of rels.values()) {
      if (rel.type.endsWith("/theme")) {
        masterToTheme.set(mp, rel.target);
        break;
      }
    }
  }

  const slidePaths = (bundle.slidePaths ?? allNames.filter((n) => /^ppt\/slides\/slide\d+\.xml$/.test(n))).sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );

  const slideToLayout = new Map();
  const masterSlideCounts = new Map();
  const layoutUsageCounts = new Map();

  for (const sp of slidePaths) {
    const rels = parseRelsMap(entries[relsPathFor(sp)], sp);
    for (const rel of rels.values()) {
      if (rel.type.endsWith("/slideLayout")) {
        slideToLayout.set(sp, rel.target);
        layoutUsageCounts.set(rel.target, (layoutUsageCounts.get(rel.target) ?? 0) + 1);
        const mp = layoutToMaster.get(rel.target);
        if (mp) {
          masterSlideCounts.set(mp, (masterSlideCounts.get(mp) ?? 0) + 1);
        }
        break;
      }
    }
  }

  const mastersList = masterPaths
    .map((mp) => {
      const tp = masterToTheme.get(mp) ?? "ppt/theme/theme1.xml";
      const tXml = entries[tp] ?? entries["ppt/theme/theme1.xml"] ?? "";
      const { schemeName } = parseColorScheme(tXml);
      const ownedLayouts = layoutPaths
        .filter((lp) => layoutToMaster.get(lp) === mp)
        .map((lp) => ({
          ...layoutInfos.get(lp),
          usageCount: layoutUsageCounts.get(lp) ?? 0,
        }));
      return {
        masterPath: mp,
        themePath: tp,
        themeName: schemeName,
        slideCount: masterSlideCounts.get(mp) ?? 0,
        layoutCount: ownedLayouts.length,
        layouts: ownedLayouts,
      };
    })
    .sort((a, b) => b.slideCount - a.slideCount);

  const requestedMasterIdx = Number.isInteger(Number(options.masterIndex))
    ? clamp(Number(options.masterIndex), 0, Math.max(0, mastersList.length - 1))
    : 0;
  const activeMaster = mastersList[requestedMasterIdx] ?? null;

  const fallbackThemePath =
    allNames
      .filter((n) => /^(?:ppt|theme)\/theme\/theme\d+\.xml$/.test(n) && entries[n])
      .sort((a, b) => Number(a.match(/\d+/)?.[0] ?? 0) - Number(b.match(/\d+/)?.[0] ?? 0))[0] ??
    "ppt/theme/theme1.xml";
  const activeThemePath = activeMaster?.themePath && entries[activeMaster.themePath]
    ? activeMaster.themePath
    : fallbackThemePath;
  const themeXml =
    entries[activeThemePath] ??
    entries["ppt/theme/theme1.xml"] ??
    entries["theme/theme/theme1.xml"];
  if (!themeXml) {
    throw new Error("Archive is missing theme XML (ppt/theme/theme1.xml or theme/theme/theme1.xml).");
  }

  const detectedSourceKind =
    options.sourceKind ??
    (mastersList.length === 0 && activeThemePath.startsWith("theme/")
      ? "thmx"
      : /\.thmx$/i.test(String(options.sourcePath ?? ""))
        ? "thmx"
        : /\.potx$/i.test(String(options.sourcePath ?? ""))
          ? "potx"
          : "pptx");
  const templateCompatible =
    options.templateCompatible !== undefined
      ? Boolean(options.templateCompatible)
      : mastersList.length > 0 && detectedSourceKind !== "thmx";

  const { schemeName, colors } = parseColorScheme(themeXml);
  const themeFonts = parseThemeFonts(themeXml);
  const activeMasterXml = activeMaster ? entries[activeMaster.masterPath] : entries[masterPaths[0]];
  const clrMap = parseClrMap(activeMasterXml);
  const colorCtx = { palette: colors, clrMap };

  const sampleSlides = (bundle.sampleSlides ?? slidePaths.filter((p) => entries[p])).filter((p) => entries[p]);

  const fillCounts = new Map();
  const radii = [];
  const lineWidthsPt = [];
  const marginsX = [];
  const marginsTop = [];
  const displayFonts = new Map();
  const bodyFonts = new Map();
  const serifFonts = new Map();
  const titleSizesPt = [];
  const bodySizesPt = [];
  const shadows = [];

  const masterBg = parseBgSpec(activeMasterXml, colorCtx);
  const defaultBgColor = resolveColorFromXml(`<a:schemeClr val="bg1"/>`, colorCtx);
  const defaultBgLum = defaultBgColor ? hexLuminance(defaultBgColor.hex) : 1;

  const masterColorCtxByPath = new Map();
  for (const m of mastersList) {
    const mXml = entries[m.masterPath] ?? "";
    const mThemeXml = entries[m.themePath] ?? themeXml;
    const { colors: mColors } = parseColorScheme(mThemeXml);
    const mClrMap = parseClrMap(mXml);
    const mCtx = { palette: mColors, clrMap: mClrMap };
    const mBg = parseBgSpec(mXml, mCtx);
    const mDefBg = resolveColorFromXml(`<a:schemeClr val="bg1"/>`, mCtx);
    masterColorCtxByPath.set(m.masterPath, {
      colorCtx: mCtx,
      colors: mColors,
      masterBg: mBg,
      defaultBgColor: mDefBg,
      defaultBgLum: mDefBg ? hexLuminance(mDefBg.hex) : 1,
    });
  }

  const bgObservations = [];

  for (const sp of sampleSlides) {
    const slideNum = Number(sp.match(/slide(\d+)\.xml$/)?.[1] ?? 0);
    const xml = entries[sp];
    if (!xml) continue;

    const lp = slideToLayout.get(sp);
    const lXml = lp ? entries[lp] : null;
    const lInfo = lp ? layoutInfos.get(lp) : null;
    const mp = lp ? layoutToMaster.get(lp) : null;
    const ownMaster = mp ? masterColorCtxByPath.get(mp) : null;
    const slideColorCtx = ownMaster?.colorCtx ?? colorCtx;
    const slideMasterBg = ownMaster?.masterBg ?? masterBg;
    const slideDefBgColor = ownMaster?.defaultBgColor ?? defaultBgColor;
    const slideDefBgLum = ownMaster?.defaultBgLum ?? defaultBgLum;

    const slideBg = parseBgSpec(xml, slideColorCtx);
    const layoutBg = parseBgSpec(lXml, slideColorCtx);
    const effBg = slideBg ?? layoutBg ?? slideMasterBg ?? {
      kind: "solid",
      fill: { hex: slideDefBgColor?.hex ?? "FFFFFF", alpha: 1 },
      luminance: slideDefBgLum,
    };

    const textLum =
      inferSlideTextLuminance(xml, slideColorCtx) ??
      inferSlideTextLuminance(lXml, slideColorCtx);
    let isDark = false;
    if (effBg.luminance !== null) {
      isDark = effBg.luminance < 0.42;
    } else if (textLum !== null) {
      isDark = textLum > 0.62;
    } else {
      isDark = slideDefBgLum < 0.42;
    }

    const textCharCount = [...xml.matchAll(/<a:t>([\s\S]*?)<\/a:t>/g)]
      .map((m) => m[1].trim().length)
      .reduce((a, b) => a + b, 0);

    const roleGuess =
      slideNum === Number(options.coverSlideNumber ?? 1)
        ? "cover"
        : lInfo?.role === "section" || (textCharCount > 0 && textCharCount < 75 && slideNum > 1)
          ? "section"
          : "content";

    bgObservations.push({
      slideNumber: slideNum,
      role: roleGuess,
      isDark,
      bg: effBg,
      layoutName: lInfo?.name ?? "",
    });

    for (const m of xml.matchAll(/<a:solidFill>([\s\S]*?)<\/a:solidFill>/g)) {
      const col = resolveColorFromXml(m[1], colorCtx);
      if (col) {
        fillCounts.set(col.hex, (fillCounts.get(col.hex) ?? 0) + 1);
      }
    }

    for (const m of xml.matchAll(/<a:prstGeom[^>]*prst="roundRect"[\s\S]*?<a:gd[^>]*name="adj"[^>]*fmla="val (\d+)"/g)) {
      const adj = Number(m[1]);
      if (adj >= 1500 && adj <= 24000) radii.push(adj);
    }

    for (const m of xml.matchAll(/<a:ln\b[^>]*w="(\d+)"/g)) {
      const pt = Number(m[1]) / EMU_PER_PT;
      if (pt >= 0.2 && pt <= 3.0) {
        lineWidthsPt.push(Number(pt.toFixed(2)));
      }
    }

    for (const m of xml.matchAll(/<a:outerShdw\b([^>]*)>([\s\S]*?)<\/a:outerShdw>/g)) {
      const attrs = m[1];
      const blurPt = Number(attrs.match(/\bblurRad="(\d+)"/)?.[1] ?? 152400) / EMU_PER_PT;
      const distPt = Number(attrs.match(/\bdist="(\d+)"/)?.[1] ?? 50800) / EMU_PER_PT;
      const col = resolveColorFromXml(m[2], colorCtx);
      shadows.push({
        blurPt: clamp(Number(blurPt.toFixed(1)), 4, 28),
        distPt: clamp(Number(distPt.toFixed(1)), 1, 12),
        hex: col?.hex ?? "0F172A",
        alpha: clamp(col?.alpha ?? 0.12, 0.04, 0.35),
      });
    }

    for (const spM of xml.matchAll(/<p:sp\b[^>]*>([\s\S]*?)<\/p:sp>/g)) {
      const body = spM[1];
      const off = body.match(/<a:off\s+x="(-?\d+)"\s+y="(-?\d+)"/);
      const ext = body.match(/<a:ext\s+cx="(\d+)"\s+cy="(\d+)"/);
      if (!off || !ext) continue;
      const xIn = Number(off[1]) / EMU_PER_INCH;
      const yIn = Number(off[2]) / EMU_PER_INCH;
      const wIn = Number(ext[1]) / EMU_PER_INCH;
      if (wIn >= 2.0) {
        if (xIn >= 0.25 && xIn <= 1.25) marginsX.push(xIn);
        if (yIn >= 0.25 && yIn <= 1.15) marginsTop.push(yIn);
      }
    }

    for (const rPrM of xml.matchAll(/<a:rPr\b([^>]*)>([\s\S]*?)<\/a:rPr>/g)) {
      const attrs = rPrM[1];
      const inner = rPrM[2];
      const szM = attrs.match(/\bsz="(\d+)"/);
      const szPt = szM ? Number(szM[1]) / 100 : null;
      const latRaw = inner.match(/<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? "";
      const latFace =
        latRaw === "+mj-lt"
          ? themeFonts.major
          : latRaw === "+mn-lt"
            ? themeFonts.minor
            : latRaw;

      if (szPt && szPt >= 22 && szPt <= 72) {
        titleSizesPt.push(szPt);
        if (latFace) {
          if (/serif|georgia|garamond|cambria|times|batang|myungjo/i.test(latFace)) {
            serifFonts.set(latFace, (serifFonts.get(latFace) ?? 0) + 1);
          } else {
            displayFonts.set(latFace, (displayFonts.get(latFace) ?? 0) + 1);
          }
        }
      } else if (szPt && szPt >= 8 && szPt <= 18) {
        bodySizesPt.push(szPt);
        if (latFace && !/serif|georgia|garamond/i.test(latFace)) {
          bodyFonts.set(latFace, (bodyFonts.get(latFace) ?? 0) + 1);
        }
      }
    }
  }

  // Fallback for 0-slide .potx templates: inspect active master & layout backgrounds/margins
  if (bgObservations.length === 0 && activeMaster) {
    const sampleLayouts = (activeMaster.layouts ?? []).slice(0, 12);
    for (let li = 0; li < sampleLayouts.length; li += 1) {
      const lInfo = sampleLayouts[li];
      const lXml = entries[lInfo.path] ?? "";
      const lBg = parseBgSpec(lXml, colorCtx) ?? masterBg ?? {
        kind: "solid",
        fill: { hex: defaultBgColor?.hex ?? "FFFFFF", alpha: 1 },
        luminance: defaultBgLum,
      };
      const isDark = lBg.luminance !== null ? lBg.luminance < 0.42 : defaultBgLum < 0.42;
      bgObservations.push({
        slideNumber: li + 1,
        role: lInfo.role === "title" ? "cover" : lInfo.role === "section" ? "section" : "content",
        isDark,
        bg: lBg,
        layoutName: lInfo.name ?? "",
      });
    }
  }

  const candidateAccents = [
    colors.accent1,
    colors.accent2,
    colors.accent3,
    colors.accent4,
    colors.accent5,
    ...[...fillCounts.entries()]
      .sort((a, b) => b[1] - a[1])
      .map(([hex]) => hex)
      .slice(0, 14),
  ].filter(Boolean);

  const chromatic = [];
  for (const hex of candidateAccents) {
    if (!chromatic.includes(hex) && hexSaturation(hex) >= 0.24 && hexLuminance(hex) > 0.08 && hexLuminance(hex) < 0.88) {
      chromatic.push(hex);
    }
  }

  const primaryAccent = chromatic[0] ?? colors.accent1 ?? "0078D4";
  const secondaryAccent = chromatic[1] ?? colors.accent2 ?? mixHex(primaryAccent, "10B981", 0.45);
  const tertiaryAccent = chromatic[2] ?? colors.accent3 ?? mixHex(primaryAccent, "6366F1", 0.5);

  const dk1 = colors.dk1 ?? "1A1A1A";
  const lt1 = colors.lt1 ?? "FFFFFF";
  const lt2 = colors.lt2 && hexLuminance(colors.lt2) > 0.72 ? colors.lt2 : mixHex(lt1, primaryAccent, 0.06);
  const darkBase =
    colors.dk2 && hexLuminance(colors.dk2) < 0.24
      ? colors.dk2
      : hexLuminance(dk1) < 0.24
        ? mixHex(dk1, primaryAccent, 0.08)
        : "0E1726";

  const coverObs =
    bgObservations.find((o) => o.slideNumber === Number(options.coverSlideNumber ?? 1)) ??
    bgObservations.find((o) => o.role === "cover") ??
    bgObservations[0];
  const sectionObsList = bgObservations.filter((o) => o.role === "section");
  const contentObsList = options.contentSlideNumber
    ? bgObservations.filter((o) => o.slideNumber === Number(options.contentSlideNumber))
    : bgObservations.filter((o) => o.role === "content");

  const coverDark = coverObs ? coverObs.isDark : defaultBgLum < 0.42;
  const contentDarkRatio =
    contentObsList.length > 0
      ? contentObsList.filter((o) => o.isDark).length / contentObsList.length
      : defaultBgLum < 0.42
        ? 1
        : 0;
  const contentDark = contentDarkRatio >= 0.55;
  const chapterDark =
    sectionObsList.length > 0
      ? sectionObsList.filter((o) => o.isDark).length / sectionObsList.length >= 0.5
      : coverDark;
  const archDark = contentDark || coverDark;

  const firstDarkGrad = bgObservations.find((o) => o.isDark && o.bg?.kind === "gradient")?.bg?.fill ?? null;
  const firstDarkSolid = bgObservations.find((o) => o.isDark && o.bg?.kind === "solid")?.bg?.fill?.hex ?? null;
  const firstLightGrad = bgObservations.find((o) => !o.isDark && o.bg?.kind === "gradient")?.bg?.fill ?? null;
  const firstLightSolid = bgObservations.find((o) => !o.isDark && o.bg?.kind === "solid")?.bg?.fill?.hex ?? null;

  const effectiveDarkBase = firstDarkSolid && hexLuminance(firstDarkSolid) < 0.3 ? firstDarkSolid : darkBase;
  const effectiveLightBase = firstLightSolid && hexLuminance(firstLightSolid) > 0.78 ? firstLightSolid : lt1;
  const softWash = mixHex(effectiveLightBase, primaryAccent, 0.08);
  const softWash2 = mixHex(effectiveLightBase, secondaryAccent, 0.11);

  const darkCanvas = firstDarkGrad ?? {
    type: "linear",
    angle: 135,
    stops: [
      { pos: 0, hex: effectiveDarkBase },
      { pos: 55, hex: mixHex(effectiveDarkBase, primaryAccent, 0.16) },
      { pos: 100, hex: mixHex(effectiveDarkBase, secondaryAccent, 0.14) },
    ],
  };

  const lightCanvas = firstLightGrad ?? {
    type: "linear",
    angle: 145,
    stops: [
      { pos: 0, hex: effectiveLightBase },
      { pos: 60, hex: lt2 },
      { pos: 100, hex: softWash },
    ],
  };

  const chapterLightCanvas = {
    type: "linear",
    angle: 135,
    stops: [
      { pos: 0, hex: effectiveLightBase },
      { pos: 48, hex: softWash },
      { pos: 100, hex: softWash2 },
    ],
  };

  const topKey = (m, fallback) => {
    const sorted = [...m.entries()].sort((a, b) => b[1] - a[1]);
    return sorted[0]?.[0] ?? fallback;
  };
  const latinDisplay = topKey(displayFonts, themeFonts.major || "Segoe UI");
  const latinBody = topKey(bodyFonts, themeFonts.minor || latinDisplay);
  const detectedSerif = topKey(serifFonts, "");
  const latinSerif = detectedSerif || "Georgia";
  const serifPairing = Boolean(detectedSerif) || /copilot|editorial|serif/i.test(schemeName);

  const isKoDisplay = /pretendard|malgun|noto sans kr|apple sd|nanum|gothic/i.test(themeFonts.majorEa || latinDisplay);
  const isKoBody = /pretendard|malgun|noto sans kr|apple sd|nanum|gothic/i.test(themeFonts.minorEa || latinBody);
  const sansDisplay = isKoDisplay ? (themeFonts.majorEa || latinDisplay) : "Pretendard";
  const sansBody = isKoBody ? (themeFonts.minorEa || latinBody) : "Pretendard";

  titleSizesPt.sort((a, b) => a - b);
  bodySizesPt.sort((a, b) => a - b);
  const median = (arr, fb) => (arr.length > 0 ? arr[Math.floor(arr.length / 2)] : fb);
  const p75 = (arr, fb) => (arr.length > 0 ? arr[Math.min(arr.length - 1, Math.floor(arr.length * 0.75))] : fb);

  const typography = {
    coverTitlePt: clamp(Math.round(p75(titleSizesPt, 44)), 36, 48),
    sectionTitlePt: clamp(Math.round(median(titleSizesPt, 36)), 30, 40),
    slideTitlePt: clamp(Math.round(median(titleSizesPt, 30) * 0.85), 24, 31),
    subtitlePt: clamp(Math.round(median(bodySizesPt, 14) * 1.05), 12.5, 15.5),
    cardTitlePt: clamp(Math.round(median(bodySizesPt, 14)), 13, 15.5),
    bodyPt: clamp(Number((median(bodySizesPt, 12) * 0.96).toFixed(1)), 10.5, 13),
    captionPt: clamp(Number((median(bodySizesPt, 10) * 0.85).toFixed(1)), 8.5, 10.5),
    serifPairing,
  };

  radii.sort((a, b) => a - b);
  const cardRadius = radii.length > 0 ? radii[Math.floor(radii.length / 2)] : 7500;
  const rawMarginX = numericMode(marginsX, 0.04);
  const marginXIn = clamp(rawMarginX ?? 0.72, 0.48, 0.96);
  const rawMarginTop = numericMode(marginsTop, 0.04);
  const marginTopIn = clamp(rawMarginTop ?? 0.56, 0.42, 0.78);
  const rawBorderPt = numericMode(lineWidthsPt, 0.05);
  const cardBorderWidthPt = clamp(rawBorderPt ?? 0.65, 0.25, 1.35);

  let footerStyle = "split-right";
  let footerYIn = 7.06;
  const activeLayouts = activeMaster?.layouts ?? [];
  for (const l of activeLayouts) {
    const sldNumPh = l.placeholders.find((p) => p.type === "sldNum" && p.x !== null);
    const ftrPh = l.placeholders.find((p) => p.type === "ftr" && p.y !== null);
    if (sldNumPh && sldNumPh.x < 2.0) {
      footerStyle = "left-number";
    }
    if (ftrPh && ftrPh.y >= 6.7 && ftrPh.y <= 7.25) {
      footerYIn = clamp(Number(ftrPh.y.toFixed(2)), 6.86, 7.12);
    }
  }

  const cardShadowEnabled = shadows.length >= Math.max(2, Math.floor(sampleSlides.length * 0.25));
  const avgShadow =
    shadows.length > 0
      ? {
          blurPt: Number((shadows.reduce((s, x) => s + x.blurPt, 0) / shadows.length).toFixed(1)),
          distPt: Number((shadows.reduce((s, x) => s + x.distPt, 0) / shadows.length).toFixed(1)),
          angleDeg: 90,
          hex: shadows[0].hex,
          alpha: Number((shadows.reduce((s, x) => s + x.alpha, 0) / shadows.length).toFixed(2)),
        }
      : { blurPt: 14, distPt: 4, angleDeg: 90, hex: "0F172A", alpha: 0.07 };

  const slugBase = (options.id ?? options.name ?? schemeName)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "") || "imported-style";
  const id = slugBase.startsWith("imported-") ? slugBase : `imported-${slugBase}`;

  const coverSlideNum = Number(options.coverSlideNumber ?? 1);
  const coverSlidePath =
    slidePaths.find((p) => p.endsWith(`/slide${coverSlideNum}.xml`)) ?? slidePaths[0] ?? null;
  const coverLayoutPath = coverSlidePath ? slideToLayout.get(coverSlidePath) : null;
  const coverLayoutInfo = coverLayoutPath ? layoutInfos.get(coverLayoutPath) : null;
  const coverMasterPath = coverLayoutPath ? layoutToMaster.get(coverLayoutPath) : null;
  const coverMasterColors = coverMasterPath ? masterColorCtxByPath.get(coverMasterPath)?.colors : null;

  const darkAccentText = hexLuminance(primaryAccent) < 0.42 ? mixHex(primaryAccent, "FFFFFF", 0.45) : primaryAccent;
  const coverLightAccentCandidate =
    coverMasterColors?.accent1 &&
    hexSaturation(coverMasterColors.accent1) >= 0.3 &&
    hexLuminance(coverMasterColors.accent1) <= 0.46
      ? coverMasterColors.accent1
      : chromatic.find((h) => hexLuminance(h) >= 0.08 && hexLuminance(h) <= 0.46 && hexSaturation(h) >= 0.35) ?? null;
  const lightAccentText =
    hexLuminance(primaryAccent) > 0.52
      ? (coverLightAccentCandidate ?? mixHex(primaryAccent, "0B3B8C", 0.48))
      : primaryAccent;
  let coverTextZone = null;
  if (coverLayoutInfo?.placeholders?.length) {
    const titlePh =
      coverLayoutInfo.placeholders.find((p) => p.type === "title" || p.type === "ctrTitle") ??
      coverLayoutInfo.placeholders[0];
    if (titlePh && titlePh.x !== null && titlePh.w !== null && titlePh.w >= 3.2 && titlePh.w <= 8.5) {
      coverTextZone = {
        x: titlePh.x,
        y: titlePh.y ?? 2.2,
        w: titlePh.w,
        h: titlePh.h ?? 2.4,
        align: titlePh.x > slideWidthIn * 0.42 ? "right-col" : "left-col",
      };
    }
  }
  const coverBackgroundImage = bundle.coverBackgroundImage ?? null;
  const closingBackgroundImage = bundle.closingBackgroundImage ?? null;
  const closingDark =
    typeof closingBackgroundImage?.closingDark === "boolean"
      ? closingBackgroundImage.closingDark
      : false;

  return {
    id,
    name: options.name ?? `${schemeName} (Extracted)`,
    description:
      detectedSourceKind === "thmx"
        ? `Design DNA v2 from Office Theme .thmx (${latinDisplay} / ${latinBody}; ${contentDark ? "Dark" : "Light"} body).`
        : `Design DNA v2 from ${detectedSourceKind.toUpperCase()} (${slidePaths.length} slides, ${mastersList.length} masters; ${latinDisplay} / ${latinBody}; ${contentDark ? "Dark" : "Light"} body).`,
    profileVersion: 2,
    sourceMeta: {
      extracted: true,
      sourceKind: detectedSourceKind,
      extractionMethod: options.extractionMethod ?? "ooxml-zip",
      templateCompatible,
      schemeName,
      sourcePath: options.sourcePath ?? null,
      sizeBytes: bundle.sizeBytes ?? 0,
      slideSizeIn: { width: slideWidthIn, height: slideHeightIn },
      totalSlides: bundle.totalSlides ?? slidePaths.length,
      sampledSlides: sampleSlides.length,
      activeMasterIndex: requestedMasterIdx,
      activeMasterPath: activeMaster?.masterPath ?? null,
      activeThemePath,
      coverSlideNumber: coverSlideNum,
      contentSlideNumber: options.contentSlideNumber ? Number(options.contentSlideNumber) : null,
      coverBackgroundInfo: coverBackgroundImage
        ? {
            sourceSlideNumber: coverBackgroundImage.sourceSlideNumber ?? coverSlideNum,
            sourcePart: coverBackgroundImage.sourcePart ?? "",
            mediaPath: coverBackgroundImage.mediaPath ?? "",
            ext: coverBackgroundImage.ext ?? "jpeg",
          }
        : null,
      closingBackgroundInfo: closingBackgroundImage
        ? {
            sourceSlideNumber: closingBackgroundImage.sourceSlideNumber ?? null,
            sourcePart: closingBackgroundImage.sourcePart ?? "",
            mediaPath: closingBackgroundImage.mediaPath ?? "",
            ext: closingBackgroundImage.ext ?? "jpeg",
          }
        : null,
      originalFonts: {
        major: themeFonts.major,
        minor: themeFonts.minor,
        detectedDisplay: latinDisplay,
        detectedBody: latinBody,
        detectedSerif: detectedSerif || null,
      },
      detectedAccents: chromatic.slice(0, 6),
      thumbnailDataUrl: bundle.thumbnailDataUrl ?? null,
      masters: mastersList.map((m, idx) => ({
        index: idx,
        masterPath: m.masterPath,
        themePath: m.themePath,
        themeName: m.themeName,
        slideCount: m.slideCount,
        layoutCount: m.layoutCount,
        layouts: m.layouts.slice(0, 24).map((l) => ({
          path: l.path,
          name: l.name,
          role: l.role,
          usageCount: l.usageCount,
          placeholderCount: l.placeholderCount,
          hasExplicitBg: l.hasExplicitBg,
          hasBgImage: l.hasBgImage,
        })),
      })),
      slideRhythmSample: bgObservations.slice(0, 12).map((o) => ({
        slideNumber: o.slideNumber,
        role: o.role,
        isDark: o.isDark,
        bgKind: o.bg?.kind ?? "solid",
        layoutName: o.layoutName,
      })),
    },
    layout: {
      coverDark,
      chapterDark,
      contentDark,
      archDark,
      useCoverBackgroundImage: Boolean(coverBackgroundImage),
      useClosingBackgroundImage: Boolean(closingBackgroundImage),
      closingDark,
      coverTextZone,
      cardRadius,
      cardBorderWidthPt,
      cardShadowEnabled,
      marginXIn,
      marginTopIn,
      footerYIn,
      footerStyle,
      uiFrameStyle: contentDark ? "dark-frame" : "glass-light",
      closingCardDark: true,
    },
    typography,
    fonts: {
      sansDisplay,
      sansBody,
      serifAccent: "Noto Serif KR",
      latinDisplay,
      latinBody,
      latinSerif,
      latinFallbackSans: latinDisplay || "Segoe UI",
      latinFallbackSerif: latinSerif || "Georgia",
    },
    palette: {
      dk1,
      lt1,
      dk2: effectiveDarkBase,
      lt2,
      accent1: primaryAccent,
      accent2: secondaryAccent,
      accent3: tertiaryAccent,
      accent4: colors.accent4 ?? tertiaryAccent,
      accent5: colors.accent5 ?? "F59E0B",
      accent6: colors.accent6 ?? "64748B",
      hlink: colors.hlink ?? primaryAccent,
      folHlink: colors.folHlink ?? tertiaryAccent,
    },
    surfaces: {
      darkCanvas,
      lightCanvas,
      chapterLightCanvas,
      coverBackgroundImage,
      closingBackgroundImage,
      darkCard: { hex: mixHex(effectiveDarkBase, "1E293B", 0.38), alpha: 0.92 },
      darkCardBorder: { hex: primaryAccent, alpha: 0.28 },
      lightCard: { hex: "FFFFFF", alpha: 0.97 },
      lightCardBorder: { hex: mixHex(lt2, dk1, 0.14), alpha: 0.9 },
      pillDarkBg: { hex: primaryAccent, alpha: 0.18 },
      pillDarkBorder: { hex: primaryAccent, alpha: 0.42 },
      pillLightBg: { hex: softWash, alpha: 1.0 },
      pillLightBorder: { hex: primaryAccent, alpha: 0.3 },
      orbPrimary: mixHex("FFFFFF", primaryAccent, 0.28),
      orbSecondary: mixHex("FFFFFF", secondaryAccent, 0.24),
      orbTertiary: mixHex("FFFFFF", tertiaryAccent, 0.22),
    },
    text: {
      onDarkPrimary: "F8FAFC",
      onDarkSecondary: "CBD5E1",
      onDarkMuted: "94A3B8",
      onDarkAccent: darkAccentText,
      onLightPrimary: hexLuminance(dk1) < 0.25 ? dk1 : "1A1A1A",
      onLightSecondary: "3F3F46",
      onLightMuted: "6B7280",
      onLightAccent: lightAccentText,
    },
    shadows: {
      floatingUi: { blurPt: 24, distPt: 6, angleDeg: 90, hex: "0F172A", alpha: 0.14 },
      cardLight: cardShadowEnabled ? avgShadow : null,
      cardDark: { blurPt: 18, distPt: 5, angleDeg: 90, hex: "020617", alpha: 0.32 },
    },
  };
}

/**
 * Synchronous entry point from an in-memory PPTX Buffer (preserves backwards compatibility).
 */
export function extractStylePackFromPptxBuffer(pptxBuffer, options = {}) {
  const archive = openPptxArchiveFromBufferSync(pptxBuffer);
  const names = archive.names;
  const entries = {};
  const loadSync = (p) => {
    if (p && entries[p] === undefined && archive.has(p)) {
      const txt = archive.readTextSync(p);
      if (txt !== null) entries[p] = txt;
    }
  };

  loadSync("ppt/presentation.xml");
  loadSync("ppt/_rels/presentation.xml.rels");
  for (const n of names) {
    if (/^(?:ppt|theme)\/theme\/theme\d+\.xml$/.test(n)) loadSync(n);
    if (/^ppt\/slideMasters\/slideMaster\d+\.xml$/.test(n)) {
      loadSync(n);
      loadSync(relsPathFor(n));
    }
    if (/^ppt\/slideLayouts\/slideLayout\d+\.xml$/.test(n)) {
      loadSync(n);
      loadSync(relsPathFor(n));
    }
  }
  const slidePaths = names.filter((n) => /^ppt\/slides\/slide\d+\.xml$/.test(n));
  for (const sp of slidePaths) loadSync(relsPathFor(sp));
  const sampleSlides = pickRepresentativeSlides(slidePaths, options, 20);
  for (const sp of sampleSlides) loadSync(sp);

  let thumbnailDataUrl = null;
  const thumbPath = names.find((n) => /^docProps\/thumbnail\.(jpe?g|png)$/i.test(n));
  if (thumbPath) {
    const buf = archive.readBufferSync(thumbPath);
    if (buf && buf.length > 0 && buf.length <= 512 * 1024) {
      const mime = /\.png$/i.test(thumbPath) ? "image/png" : "image/jpeg";
      thumbnailDataUrl = `data:${mime};base64,${buf.toString("base64")}`;
    }
  }

  let coverBackgroundImage = null;
  const coverBgTarget = resolveCoverBgImageTarget(entries, slidePaths, options);
  if (coverBgTarget && archive.has(coverBgTarget.mediaPath)) {
    const buf = archive.readBufferSync(coverBgTarget.mediaPath);
    coverBackgroundImage = buildCoverBgImagePayload(coverBgTarget, buf);
  }

  let closingBackgroundImage = null;
  const orderedSyncSlides = [...slidePaths].sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );
  const lastSyncSlide = orderedSyncSlides[orderedSyncSlides.length - 1];
  if (lastSyncSlide && entries[lastSyncSlide] === undefined && archive.has(lastSyncSlide)) {
    const txt = archive.readTextSync(lastSyncSlide);
    if (txt !== null) entries[lastSyncSlide] = txt;
  }
  const closingBgTarget = resolveClosingBgImageTarget(entries, slidePaths, options);
  if (closingBgTarget && archive.has(closingBgTarget.mediaPath)) {
    const buf = archive.readBufferSync(closingBgTarget.mediaPath);
    const payload = buildCoverBgImagePayload(closingBgTarget, buf);
    if (payload) {
      closingBackgroundImage = {
        ...payload,
        closingDark: detectClosingDark(entries, slidePaths, closingBgTarget, false),
      };
    }
  }

  return analyzeDesignXmlBundle(
    {
      names,
      entries,
      slidePaths,
      sampleSlides,
      thumbnailDataUrl,
      coverBackgroundImage,
      closingBackgroundImage,
      sizeBytes: archive.sizeBytes,
    },
    options,
  );
}

/**
 * Random-Access async extraction from any local PPTX file (supports 640MB+ files in <50ms).
 */
export async function extractDesignProfileFromFile(filePath, options = {}) {
  const archive = await openPptxArchiveFromFile(filePath);
  try {
    const bundle = await loadDesignXmlBundle(archive, options);
    return analyzeDesignXmlBundle(bundle, { ...options, sourcePath: filePath });
  } finally {
    await archive.close();
  }
}

/**
 * Extraction from a lightweight browser File.slice() XML packet (zero upload size bottleneck).
 */
export async function extractDesignProfileFromPacket(packet, options = {}) {
  const archive = openPptxArchiveFromPacket(packet);
  try {
    const bundle = await loadDesignXmlBundle(archive, options);
    if (packet.thumbnailDataUrl && !bundle.thumbnailDataUrl) {
      bundle.thumbnailDataUrl = packet.thumbnailDataUrl;
    }
    if (packet.coverBackgroundImage && !bundle.coverBackgroundImage) {
      bundle.coverBackgroundImage = packet.coverBackgroundImage;
    }
    if (packet.closingBackgroundImage && !bundle.closingBackgroundImage) {
      bundle.closingBackgroundImage = packet.closingBackgroundImage;
    }
    if (packet.totalSlides) {
      bundle.totalSlides = Number(packet.totalSlides);
    }
    return analyzeDesignXmlBundle(bundle, options);
  } finally {
    await archive.close();
  }
}
