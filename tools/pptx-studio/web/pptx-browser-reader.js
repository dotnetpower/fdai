/**
 * Browser-side Random-Access PPTX XML extractor using File.slice() + DecompressionStream("deflate-raw").
 * Analyzes 150MB-640MB+ PowerPoint files without reading media/video payloads into browser RAM or uploading raw binaries.
 */

const SIG_EOCD = 0x06054b50;
const SIG_ZIP64_LOCATOR = 0x07064b50;
const SIG_ZIP64_EOCD = 0x06064b50;
const SIG_CD_HEADER = 0x02014b50;
const SIG_LOCAL_HEADER = 0x04034b50;

function readU64(view, offset) {
  const lo = view.getUint32(offset, true);
  const hi = view.getUint32(offset + 4, true);
  return hi * 4294967296 + lo;
}

function parseZip64Extra(view, start, length, needUncomp, needComp, needOffset) {
  const out = {};
  let pos = start;
  const end = start + length;
  while (pos + 4 <= end) {
    const headerId = view.getUint16(pos, true);
    const dataSize = view.getUint16(pos + 2, true);
    pos += 4;
    if (headerId === 0x0001) {
      let cur = pos;
      if (needUncomp && cur + 8 <= pos + dataSize) {
        out.uncompSize = readU64(view, cur);
        cur += 8;
      }
      if (needComp && cur + 8 <= pos + dataSize) {
        out.compSize = readU64(view, cur);
        cur += 8;
      }
      if (needOffset && cur + 8 <= pos + dataSize) {
        out.localOffset = readU64(view, cur);
      }
      break;
    }
    pos += dataSize;
  }
  return out;
}

async function inflateRawBytes(uint8) {
  if (typeof DecompressionStream !== "function") {
    throw new Error("This browser does not support DecompressionStream('deflate-raw').");
  }
  const ds = new DecompressionStream("deflate-raw");
  const writer = ds.writable.getWriter();
  writer.write(uint8);
  writer.close();
  const ab = await new Response(ds.readable).arrayBuffer();
  return new Uint8Array(ab);
}

function bytesToBase64(bytes) {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function pickRepresentativeSlides(slidePaths, maxSamples = 20, coverSlideNumber = 1) {
  const ordered = [...slidePaths].sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );
  if (ordered.length <= maxSamples) return ordered;
  const chosen = new Set([ordered[0], ordered[ordered.length - 1]]);
  const coverPath = `ppt/slides/slide${Math.max(1, Number(coverSlideNumber) || 1)}.xml`;
  if (ordered.includes(coverPath)) chosen.add(coverPath);
  const step = ordered.length / Math.max(1, maxSamples - chosen.size);
  for (let i = 0; i < ordered.length && chosen.size < maxSamples; i += Math.max(1, step)) {
    chosen.add(ordered[Math.floor(i)]);
  }
  return [...chosen];
}

function resolveRelativePart(basePartPath, target) {
  if (target.startsWith("/")) return target.slice(1);
  const baseParts = basePartPath.split("/").slice(0, -1);
  for (const seg of target.split("/")) {
    if (!seg || seg === ".") continue;
    if (seg === "..") baseParts.pop();
    else baseParts.push(seg);
  }
  return baseParts.join("/");
}

function relsPathForPart(partPath) {
  const idx = partPath.lastIndexOf("/");
  return idx >= 0
    ? `${partPath.slice(0, idx)}/_rels/${partPath.slice(idx + 1)}.rels`
    : `_rels/${partPath}.rels`;
}

function parseRelsSimple(relsXml, basePartPath) {
  const map = new Map();
  if (!relsXml) return map;
  for (const m of relsXml.matchAll(/<Relationship\b[^>]*>/g)) {
    const tag = m[0];
    const id = tag.match(/\bId="([^"]+)"/)?.[1];
    const type = tag.match(/\bType="([^"]+)"/)?.[1] ?? "";
    const target = tag.match(/\bTarget="([^"]+)"/)?.[1];
    const mode = tag.match(/\bTargetMode="([^"]+)"/)?.[1] ?? "";
    if (!id || !target || mode === "External") continue;
    map.set(id, { id, type, resolved: resolveRelativePart(basePartPath, target) });
  }
  return map;
}

/**
 * Extract a lightweight XML + thumbnail + cover-background packet from a user-selected File object using File.slice().
 * @param {File} file
 * @param {{ coverSlideNumber?: number }} [options]
 */
export async function extractDesignPacketFromFile(file, options = {}) {
  if (!file || file.size < 22) {
    throw new Error("유효한 .pptx / .potx / .thmx 파일이 아닙니다.");
  }

  // 1. Check first 8 bytes for PK ZIP vs OLE2/DRM container
  const headBytes = new Uint8Array(await file.slice(0, 8).arrayBuffer());
  if (
    headBytes[0] === 0xd0 &&
    headBytes[1] === 0xcf &&
    headBytes[2] === 0x11 &&
    headBytes[3] === 0xe0
  ) {
    throw new Error(
      "보안 암호화(RMS/DRM)된 Office 파일입니다. 아래 '로컬 폴더 연결' 스캔 후 [PowerPoint로 추출]을 사용하거나, PowerPoint에서 [디자인 > 현재 테마 저장(.thmx)]으로 내보내어 열어 주세요.",
    );
  }
  if (!(headBytes[0] === 0x50 && headBytes[1] === 0x4b && headBytes[2] === 0x03 && headBytes[3] === 0x04)) {
    throw new Error("표준 OOXML ZIP(.pptx / .potx / .thmx) 형식이 아닙니다.");
  }

  // 2. Locate EOCD from tail slice (<= 65557 bytes)
  const tailLen = Math.min(file.size, 65557);
  const tailStart = file.size - tailLen;
  const tailAb = await file.slice(tailStart, file.size).arrayBuffer();
  const tailView = new DataView(tailAb);

  let relEocd = -1;
  for (let i = tailLen - 22; i >= 0; i -= 1) {
    if (tailView.getUint32(i, true) === SIG_EOCD) {
      relEocd = i;
      break;
    }
  }
  if (relEocd < 0) {
    throw new Error("ZIP EOCD 헤더를 찾지 못했습니다.");
  }

  let cdCount = tailView.getUint16(relEocd + 10, true);
  let cdSize = tailView.getUint32(relEocd + 12, true);
  let cdOffset = tailView.getUint32(relEocd + 16, true);

  // Support ZIP64
  if (cdCount === 0xffff || cdSize === 0xffffffff || cdOffset === 0xffffffff) {
    const locPos = relEocd - 20;
    if (locPos >= 0 && tailView.getUint32(locPos, true) === SIG_ZIP64_LOCATOR) {
      const z64Offset = readU64(tailView, locPos + 8);
      const z64Ab = await file.slice(z64Offset, z64Offset + 56).arrayBuffer();
      const z64View = new DataView(z64Ab);
      if (z64View.getUint32(0, true) === SIG_ZIP64_EOCD) {
        cdCount = readU64(z64View, 32);
        cdSize = readU64(z64View, 40);
        cdOffset = readU64(z64View, 48);
      }
    }
  }

  // 3. Parse Central Directory
  const cdAb = await file.slice(cdOffset, cdOffset + cdSize).arrayBuffer();
  const cdBytes = new Uint8Array(cdAb);
  const cdView = new DataView(cdAb);
  const decoder = new TextDecoder("utf-8");

  const metaByName = new Map();
  let cursor = 0;
  for (let i = 0; i < cdCount && cursor + 46 <= cdBytes.length; i += 1) {
    if (cdView.getUint32(cursor, true) !== SIG_CD_HEADER) break;
    const method = cdView.getUint16(cursor + 10, true);
    let compSize = cdView.getUint32(cursor + 20, true);
    let uncompSize = cdView.getUint32(cursor + 24, true);
    const nameLen = cdView.getUint16(cursor + 28, true);
    const extraLen = cdView.getUint16(cursor + 30, true);
    const commentLen = cdView.getUint16(cursor + 32, true);
    let localOffset = cdView.getUint32(cursor + 42, true);
    const name = decoder.decode(cdBytes.subarray(cursor + 46, cursor + 46 + nameLen));

    if (
      extraLen > 0 &&
      (compSize === 0xffffffff || uncompSize === 0xffffffff || localOffset === 0xffffffff)
    ) {
      const z64 = parseZip64Extra(
        cdView,
        cursor + 46 + nameLen,
        extraLen,
        uncompSize === 0xffffffff,
        compSize === 0xffffffff,
        localOffset === 0xffffffff,
      );
      if (z64.compSize !== undefined) compSize = z64.compSize;
      if (z64.uncompSize !== undefined) uncompSize = z64.uncompSize;
      if (z64.localOffset !== undefined) localOffset = z64.localOffset;
    }

    metaByName.set(name, { method, compSize, uncompSize, localOffset });
    cursor += 46 + nameLen + extraLen + commentLen;
  }

  async function readEntryBytes(name) {
    const meta = metaByName.get(name);
    if (!meta) return null;
    const lhAb = await file.slice(meta.localOffset, meta.localOffset + 30).arrayBuffer();
    const lhView = new DataView(lhAb);
    if (lhView.getUint32(0, true) !== SIG_LOCAL_HEADER) return null;
    const ln = lhView.getUint16(26, true);
    const ex = lhView.getUint16(28, true);
    const dataStart = meta.localOffset + 30 + ln + ex;
    const compBytes = new Uint8Array(await file.slice(dataStart, dataStart + meta.compSize).arrayBuffer());
    if (meta.method === 0) return compBytes;
    if (meta.method === 8) return inflateRawBytes(compBytes);
    return null;
  }

  // 4. Select only lightweight XML + thumbnail + cover background entries
  const coverSlideNumber = Math.max(1, Number(options.coverSlideNumber ?? 1) || 1);
  const allNames = [...metaByName.keys()];
  const slidePaths = allNames.filter((n) => /^ppt\/slides\/slide\d+\.xml$/.test(n));
  const sampleSlides = new Set(pickRepresentativeSlides(slidePaths, 20, coverSlideNumber));

  const wantedXml = new Set([
    "ppt/presentation.xml",
    "ppt/_rels/presentation.xml.rels",
    "theme/themeManager.xml",
  ]);
  for (const n of allNames) {
    if (
      /^(?:ppt|theme)\/theme\/theme\d+\.xml$/.test(n) ||
      /^ppt\/slideMasters\/slideMaster\d+\.xml$/.test(n) ||
      /^ppt\/slideMasters\/_rels\/slideMaster\d+\.xml\.rels$/.test(n) ||
      /^ppt\/slideLayouts\/slideLayout\d+\.xml$/.test(n) ||
      /^ppt\/slideLayouts\/_rels\/slideLayout\d+\.xml\.rels$/.test(n) ||
      /^ppt\/slides\/_rels\/slide\d+\.xml\.rels$/.test(n) ||
      sampleSlides.has(n)
    ) {
      wantedXml.add(n);
    }
  }

  const entries = {};
  for (const name of wantedXml) {
    if (!metaByName.has(name)) continue;
    const raw = await readEntryBytes(name);
    if (raw) {
      entries[name] = decoder.decode(raw);
    }
  }

  let thumbnailDataUrl = null;
  const thumbName = allNames.find((n) => /^docProps\/thumbnail\.(jpe?g|png)$/i.test(n));
  if (thumbName) {
    const raw = await readEntryBytes(thumbName);
    if (raw && raw.length > 0 && raw.length <= 512 * 1024) {
      const mime = /\.png$/i.test(thumbName) ? "image/png" : "image/jpeg";
      thumbnailDataUrl = `data:${mime};base64,${bytesToBase64(raw)}`;
    }
  }

  let coverBackgroundImage = null;
  let closingBackgroundImage = null;
  const orderedSlides = [...slidePaths].sort(
    (a, b) => Number(a.match(/slide(\d+)\.xml$/)?.[1] ?? 0) - Number(b.match(/slide(\d+)\.xml$/)?.[1] ?? 0),
  );
  const extractBgForSlide = async (targetSlidePath, slideNum) => {
    if (!targetSlidePath) return null;
    const cands = [targetSlidePath];
    const sRels = parseRelsSimple(entries[relsPathForPart(targetSlidePath)], targetSlidePath);
    const layoutRel = [...sRels.values()].find((r) => r.type.includes("/slideLayout"));
    if (layoutRel?.resolved) {
      cands.push(layoutRel.resolved);
      const lRels = parseRelsSimple(entries[relsPathForPart(layoutRel.resolved)], layoutRel.resolved);
      const masterRel = [...lRels.values()].find((r) => r.type.includes("/slideMaster"));
      if (masterRel?.resolved) cands.push(masterRel.resolved);
    }
    for (const partPath of cands) {
      const xml = entries[partPath];
      if (!xml) continue;
      const bgM = xml.match(/<p:bg\b[^>]*>([\s\S]*?)<\/p:bg>/);
      const rid = bgM?.[1]?.match(/<a:blip\b[^>]*\br:embed="([^"]+)"/)?.[1];
      if (!rid) continue;
      const rels = parseRelsSimple(entries[relsPathForPart(partPath)], partPath);
      const mediaPath = rels.get(rid)?.resolved;
      if (mediaPath && /\.(jpe?g|png|webp)$/i.test(mediaPath) && metaByName.has(mediaPath)) {
        const raw = await readEntryBytes(mediaPath);
        if (raw && raw.length > 0 && raw.length <= 6 * 1024 * 1024) {
          const rawExt = (mediaPath.match(/\.([a-z0-9]+)$/i)?.[1] ?? "jpeg").toLowerCase();
          const ext = rawExt === "jpg" ? "jpeg" : rawExt;
          const mime = ext === "png" ? "image/png" : ext === "webp" ? "image/webp" : "image/jpeg";
          return {
            dataUrl: `data:${mime};base64,${bytesToBase64(raw)}`,
            ext,
            mediaPath,
            sourceSlideNumber: slideNum,
            sourcePart: partPath.split("/").pop(),
          };
        }
      }
    }
    return null;
  };

  const coverSlidePath =
    orderedSlides.find((p) => p.endsWith(`/slide${coverSlideNumber}.xml`)) ?? orderedSlides[0] ?? null;
  coverBackgroundImage = await extractBgForSlide(coverSlidePath, coverSlideNumber);

  if (orderedSlides.length >= 2) {
    const lastSlidePath = orderedSlides[orderedSlides.length - 1];
    const lastSlideNum = Number(lastSlidePath.match(/slide(\d+)\.xml$/)?.[1] ?? orderedSlides.length);
    if (!entries[lastSlidePath] && metaByName.has(lastSlidePath)) {
      entries[lastSlidePath] = await readEntryText(lastSlidePath);
    }
    closingBackgroundImage = await extractBgForSlide(lastSlidePath, lastSlideNum);
  }

  return {
    name: file.name,
    sizeBytes: file.size,
    totalSlides: slidePaths.length,
    entries,
    thumbnailDataUrl,
    coverBackgroundImage,
    closingBackgroundImage,
  };
}
