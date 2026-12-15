/** Strict allowlist-oriented SVG sanitizer for user-supplied and AI-generated vector graphics. */

const DANGEROUS_TAGS = [
  "script",
  "foreignobject",
  "iframe",
  "object",
  "embed",
  "applet",
  "meta",
  "link",
  "base",
  "audio",
  "video",
  "animate",
  "set",
];

function stripDangerousBlocks(svg) {
  let out = String(svg ?? "");
  // Remove XML processing instructions and DOCTYPE/ENTITY declarations
  out = out.replace(/<\?xml[\s\S]*?\?>/gi, "");
  out = out.replace(/<!DOCTYPE[\s\S]*?>/gi, "");
  out = out.replace(/<!ENTITY[\s\S]*?>/gi, "");
  out = out.replace(/<!--[\s\S]*?-->/g, "");

  for (const tag of DANGEROUS_TAGS) {
    const pairRe = new RegExp(`<${tag}\\b[^>]*>[\\s\\S]*?<\\/${tag}\\s*>`, "gi");
    const selfRe = new RegExp(`<${tag}\\b[^>]*\\/?>`, "gi");
    out = out.replace(pairRe, "").replace(selfRe, "");
  }
  return out;
}

function stripDangerousAttributes(svg) {
  let out = svg;
  // Remove inline event handlers (onload, onclick, etc.)
  out = out.replace(/\s+on[a-z0-9_-]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, "");
  // Block javascript:, vbscript:, and external http(s): href/xlink:href/src (allow only internal #id refs)
  out = out.replace(
    /\s+(?:xlink:)?(?:href|src)\s*=\s*(?:"([^"]*)"|'([^']*)')/gi,
    (match, dq, sq) => {
      const val = String(dq ?? sq ?? "").trim();
      if (val.startsWith("#") && /^#[a-zA-Z0-9_-]+$/.test(val)) {
        return match;
      }
      return "";
    },
  );
  // Strip javascript:/expression()/url(http...) inside style attributes
  out = out.replace(/\s+style\s*=\s*(?:"([^"]*)"|'([^']*)')/gi, (_m, dq, sq) => {
    const raw = String(dq ?? sq ?? "");
    if (/javascript:|expression\s*\(|url\s*\(\s*['"]?\s*(?:https?:|data:|\/\/)/i.test(raw)) {
      return "";
    }
    return ` style="${raw.replaceAll('"', "'")}"`;
  });
  return out;
}

/**
 * Extract and sanitize an <svg> element. Guarantees valid xmlns and viewBox,
 * returning null if no valid SVG root exists.
 * @param {string} rawSvg
 * @param {{ defaultWidth?: number, defaultHeight?: number }} [opts]
 * @returns {string | null}
 */
export function sanitizeSvg(rawSvg, { defaultWidth = 960, defaultHeight = 540 } = {}) {
  const input = String(rawSvg ?? "").trim();
  const startIdx = input.search(/<svg\b/i);
  const endIdx = input.toLowerCase().lastIndexOf("</svg>");
  if (startIdx < 0 || endIdx < startIdx) return null;

  const sliced = input.slice(startIdx, endIdx + 6);
  let clean = stripDangerousAttributes(stripDangerousBlocks(sliced)).trim();
  if (!/^<svg\b/i.test(clean) || !/<\/svg>\s*$/i.test(clean)) return null;

  // Ensure xmlns and viewBox are present on root <svg>
  clean = clean.replace(/^<svg\b([^>]*)>/i, (_full, attrs) => {
    let nextAttrs = attrs;
    if (!/\bxmlns\s*=/i.test(nextAttrs)) {
      nextAttrs += ' xmlns="http://www.w3.org/2000/svg"';
    }
    if (!/\bviewBox\s*=/i.test(nextAttrs)) {
      nextAttrs += ` viewBox="0 0 ${defaultWidth} ${defaultHeight}"`;
    }
    return `<svg${nextAttrs}>`;
  });

  // Cap overly large SVG payloads (256 KiB)
  if (Buffer.byteLength(clean, "utf8") > 256 * 1024) {
    return null;
  }
  return clean;
}

/**
 * Normalize SVG markup for PowerPoint (Direct2D / Office SVG Engine) compatibility.
 * PowerPoint drops entire subtrees referencing <filter> blocks that contain <feDropShadow>
 * (SVG 2.0), causing cards/nodes inside asvg:svgBlip diagrams to vanish on export.
 * Plain <feGaussianBlur> glow filters render cleanly and are preserved.
 * @param {string} svgText
 * @returns {string}
 */
export function normalizeSvgForPowerPoint(svgText) {
  let out = String(svgText ?? "");
  if (!out) return out;

  const droppedFilterIds = new Set();
  out = out.replace(/<filter\b([^>]*)>([\s\S]*?)<\/filter>/gi, (full, attrs, inner) => {
    if (/<feDropShadow\b/i.test(inner)) {
      const idMatch = /\bid\s*=\s*(?:"([^"]+)"|'([^']+)')/i.exec(attrs);
      const filterId = idMatch?.[1] ?? idMatch?.[2];
      if (filterId) droppedFilterIds.add(filterId);
      return "";
    }
    return full;
  });

  if (droppedFilterIds.size > 0) {
    for (const id of droppedFilterIds) {
      const escaped = id.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      const attrRe = new RegExp(`\\s+filter\\s*=\\s*(?:"url\\(#${escaped}\\)"|'url\\(#${escaped}\\)')`, "gi");
      out = out.replace(attrRe, "");
    }
  }

  return out;
}

