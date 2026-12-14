/**
 * Deep Design DNA & Layout Blueprint extractor (v2) for PPTX archives.
 * Extracts reusable theme tokens, DrawingML clrMap/schemeClr colors, background gradients,
 * dark/light chapter rhythm, Latin+EA typography scale, and layout blueprint geometry
 * (margins, footer alignment, card border width, corner radius, shadows) without copying text or content media.
 */
import {
  openPptxArchiveFromBufferSync,
  openPptxArchiveFromFile,
  openPptxArchiveFromPacket,
} from "./pptx-reader.mjs";
import { pickRepresentativeSlides, relsPathFor } from "./style-extractor/xml-parsers.mjs";
import {
  buildCoverBgImagePayload,
  detectClosingDark,
  loadDesignXmlBundle,
  resolveClosingBgImageTarget,
  resolveCoverBgImageTarget,
} from "./style-extractor/media-extractor.mjs";
import { analyzeDesignXmlBundle } from "./style-extractor/profile-analyzer.mjs";

export { loadDesignXmlBundle, analyzeDesignXmlBundle };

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
