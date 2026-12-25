/**
 * Allowlist SVG sanitizer for user-supplied and AI-generated vector graphics.
 *
 * The input is tokenized and written out again from scratch, so only known elements and
 * attributes reach the output, always quoted and escaped. Nothing is "removed by pattern":
 * markup the tokenizer does not recognize never makes it into the result.
 */

const MAX_SVG_BYTES = 256 * 1024;

const byLowerCase = (names) => new Map(names.split(/\s+/).filter(Boolean).map((name) => [name.toLowerCase(), name]));

const ELEMENTS = byLowerCase(`
  svg g defs symbol use title desc switch
  path rect circle ellipse line polyline polygon
  text tspan textPath
  linearGradient radialGradient stop pattern clipPath mask marker
  filter feBlend feColorMatrix feComponentTransfer feComposite feConvolveMatrix feDiffuseLighting
  feDisplacementMap feDistantLight feDropShadow feFlood feFuncA feFuncB feFuncG feFuncR feGaussianBlur
  feMerge feMergeNode feMorphology feOffset fePointLight feSpecularLighting feSpotLight feTile feTurbulence
`);

// Usable both as XML attributes and as CSS properties inside style="".
const PRESENTATION = byLowerCase(`
  alignment-baseline baseline-shift clip-path clip-rule color color-interpolation color-interpolation-filters
  direction display dominant-baseline fill fill-opacity fill-rule filter flood-color flood-opacity
  font-family font-size font-size-adjust font-stretch font-style font-variant font-weight
  image-rendering letter-spacing lighting-color marker-end marker-mid marker-start mask mask-type
  opacity overflow paint-order pointer-events shape-rendering stop-color stop-opacity
  stroke stroke-dasharray stroke-dashoffset stroke-linecap stroke-linejoin stroke-miterlimit
  stroke-opacity stroke-width text-anchor text-decoration text-rendering transform transform-origin
  unicode-bidi vector-effect visibility word-spacing writing-mode
`);

const CSS_ONLY = new Set(["font", "isolation", "line-height", "marker", "mix-blend-mode", "text-transform", "transform-box", "white-space"]);

const ATTRIBUTES = byLowerCase(`
  id class role lang version x y x1 y1 x2 y2 cx cy r rx ry fx fy fr dx dy d points width height
  viewBox preserveAspectRatio pathLength rotate textLength lengthAdjust startOffset method spacing side
  offset gradientUnits gradientTransform spreadMethod patternUnits patternContentUnits patternTransform
  clipPathUnits maskUnits maskContentUnits markerUnits markerWidth markerHeight refX refY orient
  filterUnits primitiveUnits in in2 result mode type values tableValues slope intercept amplitude exponent
  operator k1 k2 k3 k4 stdDeviation edgeMode order kernelMatrix divisor bias targetX targetY preserveAlpha
  kernelUnitLength surfaceScale diffuseConstant specularConstant specularExponent limitingConeAngle
  pointsAtX pointsAtY pointsAtZ azimuth elevation z scale xChannelSelector yChannelSelector radius
  baseFrequency numOctaves seed stitchTiles xml:space
`);

const ENTITIES = { lt: "<", gt: ">", quot: '"', apos: "'", amp: "&", nbsp: "\u00a0" };

function decodeEntities(text) {
  return text.replace(/&(?:#x([0-9a-f]{1,6})|#([0-9]{1,7})|([a-z]{2,4}));/gi, (match, hex, dec, name) => {
    if (name) return ENTITIES[name.toLowerCase()] ?? match;
    const code = hex ? Number.parseInt(hex, 16) : Number(dec);
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "";
  });
}

function escapeXml(text) {
  return (
    text
      // eslint-disable-next-line no-control-regex
      .replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/g, "")
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;")
  );
}

/** Any url() must point inside the same document, and no other fetching or escaping syntax is accepted. */
function isLocalValue(value) {
  if (/[\\<]|\/\*|javascript:|vbscript:|expression\s*\(|(?:image|image-set|src|element)\s*\(/i.test(value)) return false;
  const withoutLocalRefs = value.replace(/url\(\s*(["']?)#[\w.:-]+\1\s*\)/gi, "");
  return !/url\s*\(/i.test(withoutLocalRefs);
}

function sanitizeDeclarations(css) {
  const kept = [];
  for (const part of css.split(";")) {
    const colon = part.indexOf(":");
    if (colon < 1) continue;
    const prop = part.slice(0, colon).trim().toLowerCase();
    const value = part.slice(colon + 1).trim();
    if (value && (PRESENTATION.has(prop) || CSS_ONLY.has(prop)) && isLocalValue(value)) kept.push(`${prop}: ${value}`);
  }
  return kept.join("; ");
}

/**
 * Drawing tools export colors as `<style>.cls-1{fill:#fff}</style>`. A stylesheet would also restyle the page
 * that shows the graphic, so simple `.class` and `element` rules are copied to the elements instead.
 */
function parseStyleRules(css) {
  const rules = [];
  const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  for (const block of text.split("}").slice(0, 2000)) {
    const open = block.indexOf("{");
    if (open < 0 || block.includes("@")) continue;
    const declarations = sanitizeDeclarations(block.slice(open + 1));
    if (!declarations) continue;
    for (const raw of block.slice(0, open).split(",")) {
      const selector = raw.trim();
      if (/^\.?[\w-]+$/.test(selector)) rules.push({ selector, declarations });
    }
  }
  return rules;
}

const NAME_END = /[\s/>=]/;

/** Read one tag that starts at `<`. Slashes separate attributes, as they do in an HTML parser. */
function readTag(src, start) {
  let i = start + 1;
  const closing = src[i] === "/";
  if (closing) i += 1;
  const nameStart = i;
  while (i < src.length && !NAME_END.test(src[i])) i += 1;
  const name = src.slice(nameStart, i);
  const attrs = [];
  let selfClosing = false;
  while (i < src.length && src[i] !== ">") {
    if (/\s/.test(src[i])) {
      i += 1;
      continue;
    }
    if (src[i] === "/") {
      selfClosing = src[i + 1] === ">";
      i += 1;
      continue;
    }
    const attrStart = i;
    i += 1;
    while (i < src.length && !NAME_END.test(src[i])) i += 1;
    const attrName = src.slice(attrStart, i);
    let next = i;
    while (next < src.length && /\s/.test(src[next])) next += 1;
    let value = "";
    if (src[next] === "=") {
      i = next + 1;
      while (i < src.length && /\s/.test(src[i])) i += 1;
      const quote = src[i];
      if (quote === '"' || quote === "'") {
        const end = src.indexOf(quote, i + 1);
        if (end < 0) return null;
        value = src.slice(i + 1, end);
        i = end + 1;
      } else {
        const valueStart = i;
        while (i < src.length && !/[\s>]/.test(src[i])) i += 1;
        value = src.slice(valueStart, i);
      }
    }
    attrs.push([attrName, decodeEntities(value)]);
  }
  if (i >= src.length) return null;
  return { name, closing, selfClosing, attrs, end: i + 1 };
}

function tokenize(src) {
  const tokens = [];
  let i = 0;
  while (i < src.length) {
    const lt = src.indexOf("<", i);
    if (lt < 0) {
      tokens.push({ text: decodeEntities(src.slice(i)) });
      break;
    }
    if (lt > i) tokens.push({ text: decodeEntities(src.slice(i, lt)) });
    if (src.startsWith("<!--", lt)) {
      const end = src.indexOf("-->", lt + 4);
      if (end < 0) break;
      i = end + 3;
    } else if (src.startsWith("<![CDATA[", lt)) {
      const end = src.indexOf("]]>", lt + 9);
      if (end < 0) break;
      tokens.push({ text: src.slice(lt + 9, end) });
      i = end + 3;
    } else if (/^<\/?[a-z]/i.test(src.slice(lt, lt + 3))) {
      const tag = readTag(src, lt);
      if (!tag) break;
      tokens.push(tag);
      i = tag.end;
    } else {
      // Processing instruction, DOCTYPE or a stray "<".
      const end = src.indexOf(">", lt + 1);
      if (end < 0) break;
      i = end + 1;
    }
  }
  return tokens;
}

function writeAttributes(element, attrs, rules, { isRoot, defaultWidth, defaultHeight }) {
  const out = new Map();
  let inlineStyle = "";
  for (const [rawName, value] of attrs) {
    const lower = rawName.toLowerCase();
    if (lower === "style") {
      inlineStyle = sanitizeDeclarations(value);
    } else if (lower === "href" || lower === "xlink:href") {
      const target = value.trim();
      if (/^#[\w.:-]+$/.test(target)) out.set("href", target);
    } else {
      const name = ATTRIBUTES.get(lower) ?? PRESENTATION.get(lower) ?? (/^(?:data|aria)-[a-z0-9-]+$/.test(lower) ? lower : null);
      if (name && !out.has(name) && isLocalValue(value)) out.set(name, value);
    }
  }
  if (rules.length > 0) {
    const classes = new Set((out.get("class") ?? "").split(/\s+/).filter(Boolean).map((name) => `.${name}`));
    const matched = rules.filter((rule) => rule.selector === element || classes.has(rule.selector));
    // Class rules win over element rules, and the element's own style wins over both.
    matched.sort((a, b) => Number(a.selector.startsWith(".")) - Number(b.selector.startsWith(".")));
    inlineStyle = [...matched.map((rule) => rule.declarations), inlineStyle].filter(Boolean).join("; ");
  }
  if (inlineStyle) out.set("style", inlineStyle);
  if (isRoot && !out.has("viewBox")) out.set("viewBox", `0 0 ${defaultWidth} ${defaultHeight}`);
  const text = [...out].map(([name, value]) => ` ${escapeXml(name)}="${escapeXml(value)}"`).join("");
  return isRoot ? ` xmlns="http://www.w3.org/2000/svg"${text}` : text;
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
  if (Buffer.byteLength(input, "utf8") > MAX_SVG_BYTES * 4) return null;
  const startIdx = input.search(/<svg[\s/>]/i);
  const endIdx = input.toLowerCase().lastIndexOf("</svg");
  if (startIdx < 0 || endIdx < startIdx) return null;

  const tokens = tokenize(input.slice(startIdx));
  let css = "";
  for (let i = 0; i < tokens.length; i += 1) {
    if (tokens[i].name?.toLowerCase() !== "style" || tokens[i].closing || tokens[i].selfClosing) continue;
    while (tokens[i + 1] && tokens[i + 1].name === undefined) css += tokens[(i += 1)].text;
  }
  const rules = parseStyleRules(css);

  const open = [];
  const dropped = [];
  let out = "";
  for (const token of tokens) {
    if (out.length > MAX_SVG_BYTES) return null;
    if (token.name === undefined) {
      if (dropped.length === 0) out += escapeXml(token.text);
      continue;
    }
    const lower = token.name.toLowerCase();
    if (dropped.length > 0) {
      // Inside a rejected element: only track nesting until it closes.
      if (token.closing) {
        const at = dropped.lastIndexOf(lower);
        if (at >= 0) dropped.length = at;
      } else if (!token.selfClosing) {
        dropped.push(lower);
      }
      continue;
    }
    const element = ELEMENTS.get(lower);
    if (token.closing) {
      const at = open.lastIndexOf(element);
      if (!element || at < 0) continue;
      while (open.length > at) out += `</${escapeXml(open.pop())}>`;
      if (open.length === 0) break;
      continue;
    }
    // An HTML parser treats the inside of <title> and <desc> as HTML, so they may only hold text.
    const parent = open.at(-1);
    if (!element || parent === "title" || parent === "desc") {
      if (!token.selfClosing) dropped.push(lower);
      continue;
    }
    out += `<${escapeXml(element)}${writeAttributes(element, token.attrs, rules, { isRoot: open.length === 0, defaultWidth, defaultHeight })}`;
    if (token.selfClosing) {
      out += "/>";
      if (open.length === 0) return null;
    } else {
      out += ">";
      open.push(element);
    }
  }
  while (open.length > 0) out += `</${escapeXml(open.pop())}>`;

  return Buffer.byteLength(out, "utf8") > MAX_SVG_BYTES ? null : out;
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

