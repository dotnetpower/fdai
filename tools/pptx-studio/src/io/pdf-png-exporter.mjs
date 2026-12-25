/** Playwright Chromium print-grade Vector PDF & 1080p/4K Raster PNG ZIP exporters. */
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { buildScenesFromIr } from "../archetypes/renderers.mjs";
import { renderPreviewHtml } from "../html/canvas-renderer.mjs";
import { resolveSlideDimensions } from "../ooxml/aspect-ratios.mjs";
import { resolveTheme } from "../themes.mjs";
import { buildZip } from "../zip-writer.mjs";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");

async function loadChromium() {
  try {
    const pw = await import("playwright");
    if (pw.chromium ?? pw.default?.chromium) return pw.chromium ?? pw.default.chromium;
  } catch {
    // fall through to monorepo console/package.json
  }
  try {
    const req = createRequire(join(REPO_ROOT, "console/package.json"));
    const pw = req("playwright");
    return pw?.chromium ?? null;
  } catch {
    return null;
  }
}

function collectInlineMediaRegistry(ir) {
  const mediaRegistry = new Map();
  for (const slide of ir?.slides ?? []) {
    for (const el of slide?.customElements ?? []) {
      const rawUrl = el?.dataUrl ?? el?.imageDataUrl;
      if (typeof rawUrl === "string" && rawUrl.includes("base64,")) {
        const mime = rawUrl.slice(5, rawUrl.indexOf(";")) || "image/png";
        const ext = mime.includes("jpeg") ? "jpeg" : (mime.includes("svg") ? "svg" : "png");
        const key = el.captureKey ? `custom-cap-${el.id}` : `custom-img-${el.id}`;
        mediaRegistry.set(key, {
          mime,
          ext,
          data: Buffer.from(rawUrl.split("base64,")[1], "base64"),
        });
      }
    }
  }
  return mediaRegistry;
}

function buildPrintableDeckHtml(ir, theme, scenes, dims) {
  const mediaRegistry = collectInlineMediaRegistry(ir);
  const rawHtml = renderPreviewHtml({
    meta: { ...(ir?.meta ?? {}), aspectRatio: dims.id },
    theme,
    scenes,
    mediaRegistry,
  });
  const wPx = Math.round(dims.widthIn * 115.2);
  const hPx = Math.round(dims.heightIn * 115.2);
  const printCss = `
    <style id="ps-pdf-print-override">
      @page { size: ${Number(dims.widthIn)}in ${Number(dims.heightIn)}in; margin: 0; }
      html, body { margin: 0 !important; padding: 0 !important; background: transparent !important; }
      .ps-toolbar, .ps-toc, .ps-header, .ps-meta-bar, header, nav { display: none !important; }
      .ps-deck, .ps-stage, main { display: block !important; margin: 0 !important; padding: 0 !important; gap: 0 !important; }
      .ps-slide-wrap, .ps-slide-card {
        margin: 0 !important;
        padding: 0 !important;
        border: 0 !important;
        border-radius: 0 !important;
        box-shadow: none !important;
        page-break-after: always;
        break-after: page;
        width: ${wPx}px !important;
        height: ${hPx}px !important;
        overflow: hidden !important;
      }
      .ps-slide-wrap:last-child, .ps-slide-card:last-child {
        page-break-after: auto;
        break-after: auto;
      }
      .ps-slide {
        width: ${wPx}px !important;
        height: ${hPx}px !important;
        transform: none !important;
        margin: 0 !important;
        border-radius: 0 !important;
        box-shadow: none !important;
      }
    </style>
  `;
  return rawHtml.includes("</head>") ? rawHtml.replace("</head>", `${printCss}</head>`) : `${printCss}${rawHtml}`;
}

export async function exportDeckToPdfBuffer(ir = {}, options = {}) {
  const chromium = await loadChromium();
  if (!chromium) {
    throw new Error("Playwright Chromium is not installed in this environment for PDF export.");
  }
  const theme = options.theme ?? resolveTheme(options.themeId ?? ir?.meta?.theme ?? "copilot-luminous");
  const aspectRatio = options.aspectRatio ?? ir?.meta?.aspectRatio ?? "16:9";
  const dims = resolveSlideDimensions(aspectRatio);
  const scenes = buildScenesFromIr({ ...ir, meta: { ...(ir?.meta ?? {}), aspectRatio: dims.id } }, theme);
  const html = buildPrintableDeckHtml(ir, theme, scenes, dims);

  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({
      viewport: {
        width: Math.round(dims.widthIn * 115.2),
        height: Math.round(dims.heightIn * 115.2),
      },
    });
    await page.setContent(html, { waitUntil: "load" });
    await page.emulateMedia({ media: "print" });
    const pdfBuf = await page.pdf({
      width: `${dims.widthIn}in`,
      height: `${dims.heightIn}in`,
      printBackground: true,
      preferCSSPageSize: true,
      margin: { top: "0", right: "0", bottom: "0", left: "0" },
    });
    return {
      buffer: Buffer.from(pdfBuf),
      slides: scenes.length,
      aspectRatio: dims.id,
    };
  } finally {
    await browser.close();
  }
}

export async function exportDeckToPngZipBuffer(ir = {}, options = {}) {
  const chromium = await loadChromium();
  if (!chromium) {
    throw new Error("Playwright Chromium is not installed in this environment for PNG export.");
  }
  const theme = options.theme ?? resolveTheme(options.themeId ?? ir?.meta?.theme ?? "copilot-luminous");
  const aspectRatio = options.aspectRatio ?? ir?.meta?.aspectRatio ?? "16:9";
  const dims = resolveSlideDimensions(aspectRatio);
  const resolution = options.resolution === "4k" ? "4k" : "1080p";
  const scaleFactor = resolution === "4k" ? 2.5 : 1.25;
  const scenes = buildScenesFromIr({ ...ir, meta: { ...(ir?.meta ?? {}), aspectRatio: dims.id } }, theme);
  const html = buildPrintableDeckHtml(ir, theme, scenes, dims);
  const wPx = Math.round(dims.widthIn * 115.2);
  const hPx = Math.round(dims.heightIn * 115.2);

  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({
      viewport: { width: wPx, height: hPx },
      deviceScaleFactor: scaleFactor,
    });
    await page.setContent(html, { waitUntil: "load" });
    const slideLocs = page.locator(".ps-slide");
    const count = await slideLocs.count();
    const entries = [];
    for (let i = 0; i < count; i += 1) {
      const pngBuf = await slideLocs.nth(i).screenshot({ type: "png" });
      entries.push({
        name: `slides/slide-${String(i + 1).padStart(2, "0")}-${resolution}.png`,
        data: Buffer.from(pngBuf),
      });
    }
    entries.push({
      name: "manifest.json",
      data: JSON.stringify({
        title: ir?.meta?.title ?? "Deck",
        slides: count,
        resolution,
        aspectRatio: dims.id,
        widthPx: Math.round(wPx * scaleFactor),
        heightPx: Math.round(hPx * scaleFactor),
      }, null, 2),
    });
    return {
      buffer: buildZip(entries),
      slides: count,
      resolution,
      aspectRatio: dims.id,
    };
  } finally {
    await browser.close();
  }
}
