/** Font fallback PANOSE / metric mapping and subset embedding configuration for OOXML themes & runs. */
import { escXml } from "../xml-utils.mjs";

export const FONT_METRIC_MAP = Object.freeze({
  Pretendard: { panose: "020B0503020000020004", pitchFamily: 34, charset: -127, fallbackLatin: "Segoe UI", fallbackEa: "Malgun Gothic" },
  "Pretendard Variable": { panose: "020B0503020000020004", pitchFamily: 34, charset: -127, fallbackLatin: "Segoe UI", fallbackEa: "Malgun Gothic" },
  "Segoe UI": { panose: "020B0502040204020203", pitchFamily: 34, charset: 0, fallbackLatin: "Calibri", fallbackEa: "Malgun Gothic" },
  "Malgun Gothic": { panose: "020B0503020000020004", pitchFamily: 34, charset: -127, fallbackLatin: "Segoe UI", fallbackEa: "Apple SD Gothic Neo" },
  "Noto Sans KR": { panose: "020B0500000000000000", pitchFamily: 34, charset: -127, fallbackLatin: "Segoe UI", fallbackEa: "Malgun Gothic" },
  "Noto Serif KR": { panose: "02020500000000000000", pitchFamily: 18, charset: -127, fallbackLatin: "Georgia", fallbackEa: "Batang" },
  Georgia: { panose: "02040502050405020303", pitchFamily: 18, charset: 0, fallbackLatin: "Cambria", fallbackEa: "Noto Serif KR" },
  "JetBrains Mono": { panose: "020B0609030804020204", pitchFamily: 49, charset: 0, fallbackLatin: "Consolas", fallbackEa: "D2Coding" },
  Consolas: { panose: "020B0609020204030204", pitchFamily: 49, charset: 0, fallbackLatin: "Courier New", fallbackEa: "Malgun Gothic" },
});

export function getFontMetrics(face) {
  return FONT_METRIC_MAP[face] ?? {
    panose: "020B0502040204020203",
    pitchFamily: 34,
    charset: 0,
    fallbackLatin: "Segoe UI",
    fallbackEa: "Malgun Gothic",
  };
}

export function fontTagXml(tag, typeface) {
  const m = getFontMetrics(typeface);
  return `<a:${tag} typeface="${escXml(typeface)}" panose="${m.panose}" pitchFamily="${m.pitchFamily}" charset="${m.charset}"/>`;
}

export function resolveFontEmbedOptions(meta = {}) {
  return {
    saveSubsetFonts: meta?.embedFonts !== false ? "1" : "0",
    embedTrueTypeFonts: meta?.embedTrueTypeFonts === true ? "1" : "0",
  };
}
