/**
 * Background image discovery and async XML bundle loading for PPTX archives.
 */
import { posix } from "node:path";
import { parseRelsMap, pickRepresentativeSlides, relsPathFor } from "./xml-parsers.mjs";

export function findBgBlipMediaPath(xml, partPath, entries, slideW = 12192000, slideH = 6858000) {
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

export function resolveCoverBgImageTarget(entries, slidePaths, options = {}) {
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

export function resolveClosingBgImageTarget(entries, slidePaths, options = {}) {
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

export function detectClosingDark(entries, slidePaths, closingTarget, fallbackDark = false) {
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

export function buildCoverBgImagePayload(target, buf) {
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
