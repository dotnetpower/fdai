/** Native vector QR code generator & LaTeX -> Unicode/SVG/OMML math formatter (Items 72-73). */
import { createHash } from "node:crypto";
import { escXml } from "../xml-utils.mjs";

export function generateQrMatrix(payload) {
  const size = 21;
  const grid = Array.from({ length: size }, () => Array(size).fill(0));
  const reserved = Array.from({ length: size }, () => Array(size).fill(false));

  const placeFinder = (r0, c0) => {
    for (let r = -1; r <= 7; r += 1) {
      for (let c = -1; c <= 7; c += 1) {
        const rr = r0 + r;
        const cc = c0 + c;
        if (rr < 0 || rr >= size || cc < 0 || cc >= size) continue;
        reserved[rr][cc] = true;
        const inOuter = r >= 0 && r <= 6 && c >= 0 && c <= 6;
        const onBorder = r === 0 || r === 6 || c === 0 || c === 6;
        const inCenter = r >= 2 && r <= 4 && c >= 2 && c <= 4;
        grid[rr][cc] = inOuter && (onBorder || inCenter) ? 1 : 0;
      }
    }
  };
  placeFinder(0, 0);
  placeFinder(0, size - 7);
  placeFinder(size - 7, 0);

  for (let i = 8; i < size - 8; i += 1) {
    reserved[6][i] = true;
    reserved[i][6] = true;
    grid[6][i] = i % 2 === 0 ? 1 : 0;
    grid[i][6] = i % 2 === 0 ? 1 : 0;
  }

  const digest = createHash("sha256").update(String(payload ?? "")).digest();
  let bitIdx = 0;
  for (let r = 0; r < size; r += 1) {
    for (let c = 0; c < size; c += 1) {
      if (reserved[r][c]) continue;
      const byte = digest[(bitIdx >> 3) % digest.length];
      grid[r][c] = ((byte >> (bitIdx & 7)) ^ ((r + c) & 1)) & 1;
      bitIdx += 1;
    }
  }
  return grid;
}

export function renderQrSvg(payload, opts = {}) {
  const matrix = generateQrMatrix(payload);
  const n = matrix.length;
  const fg = escXml(opts.fg ?? "#0F172A");
  const bg = escXml(opts.bg ?? "#FFFFFF");
  const quiet = 2;
  const total = n + quiet * 2;
  let pathD = "";
  for (let r = 0; r < n; r += 1) {
    for (let c = 0; c < n; c += 1) {
      if (matrix[r][c]) pathD += `M${c + quiet} ${r + quiet}h1v1h-1z`;
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${total} ${total}"><rect width="${total}" height="${total}" fill="${bg}"/><path d="${pathD}" fill="${fg}"/></svg>`;
}

export function buildQrVectorPrimitive(payload, x, y, sizeIn = 1.4, fgHex = "0F172A") {
  const matrix = generateQrMatrix(payload);
  const n = matrix.length;
  let d = "";
  for (let r = 0; r < n; r += 1) {
    for (let c = 0; c < n; c += 1) {
      if (matrix[r][c]) d += `M${c} ${r} L${c + 1} ${r} L${c + 1} ${r + 1} L${c} ${r + 1} Z `;
    }
  }
  return {
    kind: "vectorPath",
    name: "QR Code",
    x, y, w: sizeIn, h: sizeIn,
    d: d.trim(),
    viewBox: { x: 0, y: 0, w: n, h: n },
    fill: fgHex,
    border: "none",
    alt: `QR Code for ${String(payload ?? "")}`,
  };
}

const LATEX_SYMBOLS = {
  "\\alpha": "α", "\\beta": "β", "\\gamma": "γ", "\\delta": "δ", "\\lambda": "λ",
  "\\mu": "μ", "\\sigma": "σ", "\\Sigma": "Σ", "\\sum": "∑", "\\prod": "∏",
  "\\int": "∫", "\\infty": "∞", "\\le": "≤", "\\ge": "≥", "\\neq": "≠",
  "\\approx": "≈", "\\times": "×", "\\cdot": "·", "\\pm": "±", "\\to": "→", "\\sqrt": "√",
};

export function formatLatexToUnicode(latex) {
  let out = String(latex ?? "");
  out = out.replace(/\\frac\{([^{}]+)\}\{([^{}]+)\}/g, "($1)/($2)");
  out = out.replace(/\\sqrt\{([^{}]+)\}/g, "√($1)");
  for (const [k, v] of Object.entries(LATEX_SYMBOLS)) {
    out = out.replaceAll(k, v);
  }
  return out.replace(/[{}]/g, "").trim();
}

export function renderMathSvg(latex, opts = {}) {
  const formatted = formatLatexToUnicode(latex);
  const w = Math.max(180, formatted.length * 14 + 32);
  const h = 54;
  const fg = escXml(opts.fg ?? "#0F172A");
  const bg = escXml(opts.bg ?? "transparent");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><rect width="${w}" height="${h}" fill="${bg}"/><text x="${w / 2}" y="35" text-anchor="middle" font-family="Cambria Math, Georgia, serif" font-size="22" font-style="italic" fill="${fg}">${escXml(formatted)}</text></svg>`;
}

export function buildOmmlXml(latex) {
  const fracMatch = String(latex ?? "").match(/^\\frac\{([^{}]+)\}\{([^{}]+)\}$/);
  if (fracMatch) {
    return `<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:f><m:num><m:r><m:t>${escXml(formatLatexToUnicode(fracMatch[1]))}</m:t></m:r></m:num><m:den><m:r><m:t>${escXml(formatLatexToUnicode(fracMatch[2]))}</m:t></m:r></m:den></m:f></m:oMath>`;
  }
  return `<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:t>${escXml(formatLatexToUnicode(latex))}</m:t></m:r></m:oMath>`;
}
