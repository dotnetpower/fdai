/**
 * Color math and DrawingML XML color resolution helpers for PPTX Design DNA extraction.
 */

export function clamp(n, min, max) {
  return Math.max(min, Math.min(max, n));
}

export function normHex(hex) {
  const clean = String(hex ?? "000000").replace(/^#/, "").trim().toUpperCase();
  return clean.padEnd(6, "0").slice(0, 6);
}

export function hexToRgb(hex) {
  const h = normHex(hex);
  return [
    parseInt(h.slice(0, 2), 16),
    parseInt(h.slice(2, 4), 16),
    parseInt(h.slice(4, 6), 16),
  ];
}

export function rgbToHex(r, g, b) {
  return [r, g, b]
    .map((v) => clamp(Math.round(v), 0, 255).toString(16).padStart(2, "0"))
    .join("")
    .toUpperCase();
}

export function rgbToHsl(r, g, b) {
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

export function hslToRgb(h, s, l) {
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

export function hexLuminance(hex) {
  const [r, g, b] = hexToRgb(hex);
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

export function hexSaturation(hex) {
  const [r, g, b] = hexToRgb(hex);
  const max = Math.max(r, g, b) / 255;
  const min = Math.min(r, g, b) / 255;
  return max === 0 ? 0 : (max - min) / max;
}

export function mixHex(hexA, hexB, ratio) {
  const [r1, g1, b1] = hexToRgb(hexA);
  const [r2, g2, b2] = hexToRgb(hexB);
  const t = clamp(ratio, 0, 1);
  return rgbToHex(r1 * (1 - t) + r2 * t, g1 * (1 - t) + g2 * t, b1 * (1 - t) + b2 * t);
}

export function applyColorModifiers(baseHex, innerXml) {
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

export function resolveColorFromXml(xmlFragment, colorCtx) {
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
