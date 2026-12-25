/** XML serialization, EMU coordinate geometry, and color/alpha helpers for 16:9 widescreen decks. */

export const SLIDE_WIDTH_IN = 13.333333333333334;
export const SLIDE_HEIGHT_IN = 7.5;
export const SLIDE_WIDTH_EMU = 12192000;
export const SLIDE_HEIGHT_EMU = 6858000;
export const CANVAS_WIDTH_PX = 1536;
export const CANVAS_HEIGHT_PX = 864;
export const EMU_PER_INCH = 914400;
export const EMU_PER_PT = 12700;
export const PX_PER_INCH = CANVAS_WIDTH_PX / SLIDE_WIDTH_IN; // 115.2 px/in

export function inToEmu(inches) {
  return Math.round(inches * EMU_PER_INCH);
}

export function emuToIn(emu) {
  return Number(emu) / EMU_PER_INCH;
}

export function ptToEmu(pt) {
  return Math.round(pt * EMU_PER_PT);
}

export function inToPx(inches) {
  return Number((inches * PX_PER_INCH).toFixed(2));
}

export function ptToPx(pt) {
  // 1 pt = 1/72 in; at 115.2 px/in (1536px wide 13.333in slide), 1 pt = 1.6 px
  return Number(((pt / 72) * PX_PER_INCH).toFixed(2));
}

export function escXml(value) {
  return String(value ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&apos;");
}

/** Six hex digits, never anything else: deck colors are untrusted and callers put the result in markup. */
export function normHex(hex) {
  const clean = String(hex ?? "000000").replace(/^#/, "").trim().toUpperCase();
  const full = clean.length === 3 ? clean.split("").map((c) => c + c).join("") : clean.slice(0, 6);
  return /^[0-9A-F]{6}$/.test(full) ? full : "000000";
}

/** Write an attribute map as `name="value"` pairs. Attributes set to undefined are left out. */
export function attributesMarkup(attrs = {}) {
  return Object.entries(attrs)
    .filter(([, value]) => value !== undefined)
    .map(([name, value]) => `${escXml(name)}="${escXml(value)}"`)
    .join(" ");
}

/** A single CSS keyword such as `center`. Characters that could start another declaration are dropped. */
export function cssKeyword(value) {
  return String(value ?? "").replace(/[^a-zA-Z-]/g, "");
}

/**
 * Convert opacity (0..1) to OOXML alpha percentage in 1/1000th percent (0..100000).
 */
export function opacityToAlpha(opacity) {
  const clamped = Math.max(0, Math.min(1, Number(opacity ?? 1)));
  return Math.round(clamped * 100000);
}

/**
 * Convert CSS-style degrees (0 = top-to-bottom or standard clockwise) to OOXML 60000ths of a degree.
 * OOXML linear angle: 0 = left-to-right, 5400000 (90 deg) = top-to-bottom.
 */
export function degToOoxmlAngle(deg) {
  const normalized = ((Number(deg ?? 0) % 360) + 360) % 360;
  return Math.round(normalized * 60000);
}

export function hexToRgba(hex, alpha = 1) {
  const h = normHex(hex);
  const r = parseInt(h.slice(0, 2), 16);
  const g = parseInt(h.slice(2, 4), 16);
  const b = parseInt(h.slice(4, 6), 16);
  return `rgba(${r}, ${g}, ${b}, ${Number(alpha).toFixed(3)})`;
}

export function colorXml(colorSpec) {
  if (!colorSpec) return "";
  if (typeof colorSpec === "string") {
    return `<a:srgbClr val="${normHex(colorSpec)}"/>`;
  }
  const hex = normHex(colorSpec.hex ?? colorSpec.color ?? "000000");
  const alpha = colorSpec.alpha !== undefined && colorSpec.alpha < 1
    ? `<a:alpha val="${opacityToAlpha(colorSpec.alpha)}"/>`
    : "";
  return `<a:srgbClr val="${hex}">${alpha}</a:srgbClr>`;
}
