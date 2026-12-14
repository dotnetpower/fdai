/** Zero-dependency PPTX Style Pack extractor: parses OOXML ZIP + theme1.xml + slide statistics into a reusable theme. */
import { inflateRawSync } from "node:zlib";

function readZipEntries(buffer) {
  const buf = Buffer.isBuffer(buffer) ? buffer : Buffer.from(buffer);
  // Locate End of Central Directory (EOCD) signature 0x06054b50 from end
  let eocdOffset = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65557); i -= 1) {
    if (buf.readUInt32LE(i) === 0x06054b50) {
      eocdOffset = i;
      break;
    }
  }
  if (eocdOffset < 0) {
    throw new Error("Invalid PPTX archive: EOCD signature not found.");
  }

  const cdCount = buf.readUInt16LE(eocdOffset + 10);
  const cdOffset = buf.readUInt32LE(eocdOffset + 16);
  const entries = new Map();

  let cursor = cdOffset;
  for (let i = 0; i < cdCount; i += 1) {
    if (cursor + 46 > buf.length || buf.readUInt32LE(cursor) !== 0x02014b50) {
      break;
    }
    const method = buf.readUInt16LE(cursor + 10);
    const compSize = buf.readUInt32LE(cursor + 20);
    const nameLen = buf.readUInt16LE(cursor + 28);
    const extraLen = buf.readUInt16LE(cursor + 30);
    const commentLen = buf.readUInt16LE(cursor + 32);
    const localOffset = buf.readUInt32LE(cursor + 42);
    const name = buf.subarray(cursor + 46, cursor + 46 + nameLen).toString("utf8");

    entries.set(name, { method, compSize, localOffset });
    cursor += 46 + nameLen + extraLen + commentLen;
  }

  function readText(name) {
    const meta = entries.get(name);
    if (!meta) return null;
    const off = meta.localOffset;
    if (off + 30 > buf.length || buf.readUInt32LE(off) !== 0x04034b50) {
      return null;
    }
    const ln = buf.readUInt16LE(off + 26);
    const ex = buf.readUInt16LE(off + 28);
    const dataStart = off + 30 + ln + ex;
    const compData = buf.subarray(dataStart, dataStart + meta.compSize);
    const raw = meta.method === 0 ? compData : inflateRawSync(compData);
    return raw.toString("utf8");
  }

  return { names: [...entries.keys()], readText };
}

function hexLuminance(hex) {
  const h = String(hex ?? "000000").replace(/^#/, "").padEnd(6, "0");
  const r = parseInt(h.slice(0, 2), 16) / 255;
  const g = parseInt(h.slice(2, 4), 16) / 255;
  const b = parseInt(h.slice(4, 6), 16) / 255;
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function hexSaturation(hex) {
  const h = String(hex ?? "000000").replace(/^#/, "").padEnd(6, "0");
  const r = parseInt(h.slice(0, 2), 16) / 255;
  const g = parseInt(h.slice(2, 4), 16) / 255;
  const b = parseInt(h.slice(4, 6), 16) / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  return max === 0 ? 0 : (max - min) / max;
}

function mixHex(hexA, hexB, ratio) {
  const a = String(hexA).replace(/^#/, "").padEnd(6, "0");
  const b = String(hexB).replace(/^#/, "").padEnd(6, "0");
  const clamp = (n) => Math.max(0, Math.min(255, Math.round(n)));
  const parts = [0, 2, 4].map((idx) => {
    const va = parseInt(a.slice(idx, idx + 2), 16);
    const vb = parseInt(b.slice(idx, idx + 2), 16);
    return clamp(va * (1 - ratio) + vb * ratio).toString(16).padStart(2, "0");
  });
  return parts.join("").toUpperCase();
}

function parseColorScheme(themeXml) {
  const colors = {};
  const schemeMatch = themeXml.match(/<a:clrScheme[^>]*name="([^"]*)"[^>]*>([\s\S]*?)<\/a:clrScheme>/);
  const schemeName = schemeMatch?.[1] ?? "Imported PPTX Style";
  const body = schemeMatch?.[2] ?? themeXml;
  const slots = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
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
  const major = themeXml.match(/<a:majorFont>[\s\S]*?<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? "Segoe UI";
  const minor = themeXml.match(/<a:minorFont>[\s\S]*?<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? major;
  return { major, minor };
}

/**
 * Extract an abstract, reusable Style Pack JSON from any .pptx Buffer.
 * Only reads theme tokens and geometric/color statistics (never copies slide text or media).
 * @param {Buffer} pptxBuffer
 * @param {{ id?: string, name?: string }} [options]
 */
export function extractStylePackFromPptxBuffer(pptxBuffer, options = {}) {
  const { names, readText } = readZipEntries(pptxBuffer);
  const themeXml = readText("ppt/theme/theme1.xml");
  if (!themeXml) {
    throw new Error("PPTX archive is missing ppt/theme/theme1.xml.");
  }

  const { schemeName, colors } = parseColorScheme(themeXml);
  const fonts = parseThemeFonts(themeXml);

  // Sample up to 16 slides for dominant accent fills and card corner roundness
  const slideNames = names
    .filter((n) => /^ppt\/slides\/slide\d+\.xml$/.test(n))
    .sort((a, b) => Number(a.match(/\d+/)[0]) - Number(b.match(/\d+/)[0]))
    .slice(0, 16);

  const fillCounts = new Map();
  const radii = [];
  for (const sn of slideNames) {
    const xml = readText(sn);
    if (!xml) continue;
    for (const m of xml.matchAll(/<a:solidFill>\s*<a:srgbClr[^>]*val="([0-9A-Fa-f]{6})"/g)) {
      const hex = m[1].toUpperCase();
      fillCounts.set(hex, (fillCounts.get(hex) ?? 0) + 1);
    }
    for (const m of xml.matchAll(/<a:prstGeom[^>]*prst="roundRect"[\s\S]*?<a:gd[^>]*name="adj"[^>]*fmla="val (\d+)"/g)) {
      const adj = Number(m[1]);
      if (adj >= 2000 && adj <= 22000) {
        radii.push(adj);
      }
    }
  }

  // Pick vibrant primary/secondary accents from theme accents + dominant slide chromatic fills
  const candidateAccents = [
    colors.accent1,
    colors.accent2,
    colors.accent3,
    colors.accent4,
    ...[...fillCounts.entries()]
      .sort((a, b) => b[1] - a[1])
      .map(([hex]) => hex)
      .slice(0, 12),
  ].filter(Boolean);

  const chromatic = [];
  for (const hex of candidateAccents) {
    if (!chromatic.includes(hex) && hexSaturation(hex) >= 0.25 && hexLuminance(hex) > 0.08 && hexLuminance(hex) < 0.88) {
      chromatic.push(hex);
    }
  }

  const primaryAccent = chromatic[0] ?? colors.accent1 ?? "0078D4";
  const secondaryAccent = chromatic[1] ?? colors.accent2 ?? mixHex(primaryAccent, "10B981", 0.45);
  const tertiaryAccent = chromatic[2] ?? colors.accent3 ?? mixHex(primaryAccent, "6366F1", 0.5);

  const dk1 = colors.dk1 ?? "1A1A1A";
  const lt1 = colors.lt1 ?? "FFFFFF";
  const lt2 = colors.lt2 && hexLuminance(colors.lt2) > 0.72 ? colors.lt2 : mixHex(lt1, primaryAccent, 0.06);
  const darkBase = hexLuminance(colors.dk2 ?? "0F172A") < 0.2 ? (colors.dk2 ?? "0F172A") : "0E1726";
  const softWash = mixHex("FFFFFF", primaryAccent, 0.09);
  const softWash2 = mixHex("FFFFFF", secondaryAccent, 0.12);

  radii.sort((a, b) => a - b);
  const cardRadius = radii.length > 0 ? radii[Math.floor(radii.length / 2)] : 7500;

  const slugBase = (options.id ?? options.name ?? schemeName)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "") || "imported-style";
  const id = slugBase.startsWith("imported-") ? slugBase : `imported-${slugBase}`;

  const isKoreanCompatible = /pretendard|malgun|noto|gothic/i.test(fonts.major);
  const sansDisplay = isKoreanCompatible ? fonts.major : "Pretendard";
  const sansBody = isKoreanCompatible ? fonts.minor : "Pretendard";

  return {
    id,
    name: options.name ?? `${schemeName} (Extracted)`,
    description: `Auto-extracted Style Pack from PPTX (${slideNames.length} slides sampled; fonts: ${fonts.major} / ${fonts.minor}).`,
    sourceMeta: {
      extracted: true,
      schemeName,
      originalFonts: fonts,
      sampledSlides: slideNames.length,
      detectedAccents: chromatic.slice(0, 6),
    },
    layout: {
      coverDark: false,
      chapterDark: false,
      archDark: false,
      cardRadius,
      uiFrameStyle: "glass-light",
      closingCardDark: true,
    },
    fonts: {
      sansDisplay,
      sansBody,
      serifAccent: "Noto Serif KR",
      latinFallbackSans: fonts.major || "Segoe UI",
      latinFallbackSerif: "Georgia",
    },
    palette: {
      dk1,
      lt1,
      dk2: darkBase,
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
      darkCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: darkBase },
          { pos: 55, hex: mixHex(darkBase, primaryAccent, 0.16) },
          { pos: 100, hex: mixHex(darkBase, secondaryAccent, 0.14) },
        ],
      },
      lightCanvas: {
        type: "linear",
        angle: 145,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 58, hex: lt2 },
          { pos: 100, hex: softWash },
        ],
      },
      chapterLightCanvas: {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 50, hex: softWash },
          { pos: 100, hex: softWash2 },
        ],
      },
      darkCard: { hex: mixHex(darkBase, "1E293B", 0.35), alpha: 0.9 },
      darkCardBorder: { hex: primaryAccent, alpha: 0.28 },
      lightCard: { hex: "FFFFFF", alpha: 0.96 },
      lightCardBorder: { hex: mixHex(dk1, "FFFFFF", 0.86), alpha: 0.9 },
      pillDarkBg: { hex: primaryAccent, alpha: 0.18 },
      pillDarkBorder: { hex: primaryAccent, alpha: 0.45 },
      pillLightBg: { hex: softWash, alpha: 1.0 },
      pillLightBorder: { hex: primaryAccent, alpha: 0.3 },
      orbPrimary: primaryAccent,
      orbSecondary: secondaryAccent,
      orbTertiary: tertiaryAccent,
    },
    text: {
      onDarkPrimary: "F8FAFC",
      onDarkSecondary: "CBD5E1",
      onDarkMuted: "94A3B8",
      onDarkAccent: mixHex(primaryAccent, "FFFFFF", 0.35),
      onLightPrimary: dk1,
      onLightSecondary: "3F3F46",
      onLightMuted: "6B7280",
      onLightAccent: hexLuminance(primaryAccent) > 0.55 ? mixHex(primaryAccent, "000000", 0.35) : primaryAccent,
    },
    shadows: {
      floatingUi: { blurPt: 25, distPt: 6, angleDeg: 90, hex: darkBase, alpha: 0.16 },
      cardLight: { blurPt: 14, distPt: 4, angleDeg: 90, hex: darkBase, alpha: 0.06 },
      cardDark: { blurPt: 18, distPt: 5, angleDeg: 90, hex: "020617", alpha: 0.35 },
    },
  };
}
