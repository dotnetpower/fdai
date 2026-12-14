/** Playwright visual geometry quality gate + 16:9 PNG slide capture for @fdai/pptx-studio. */
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const REPO_ROOT = resolve(STUDIO_ROOT, "../..");
const outDir = process.argv[2] ?? "/tmp/pptx-studio-verify";
assert.ok(isAbsolute(outDir), "Output artifact directory must be an absolute path.");

const htmlPath = join(outDir, "fdai-keynote-preview.html");
const { chromium } = createRequire(join(REPO_ROOT, "console/package.json"))("playwright");

const browser = await chromium.launch({ headless: true });
try {
  const context = await browser.newContext({
    viewport: { width: 1536, height: 864 },
    deviceScaleFactor: 2,
  });
  const page = await context.newPage();

  const slideMetrics = [];
  const failures = [];

  for (let i = 1; i <= 6; i += 1) {
    await page.goto(`file://${htmlPath}?slide=${i}`, { waitUntil: "load" });
    await page.waitForTimeout(200);

    const inspection = await page.evaluate((slideNum) => {
      const slide = document.querySelector(`.ps-slide-card[data-slide="${slideNum}"] .ps-slide`);
      const sRect = slide.getBoundingClientRect();
      const overflows = [];
      let textBoxes = 0;

      for (const el of slide.querySelectorAll(".ps-text, .ps-shape")) {
        const inner = el.querySelector(".ps-text-inner");
        if (!inner) continue;
        textBoxes += 1;
        const eRect = el.getBoundingClientRect();
        // Check vertical/horizontal overflow inside text box
        if (inner.scrollHeight > el.clientHeight + 6) {
          overflows.push({
            name: el.dataset.name,
            kind: "text-vertical-overflow",
            scrollH: inner.scrollHeight,
            clientH: el.clientHeight,
          });
        }
        if (eRect.right > sRect.right + 2 || eRect.bottom > sRect.bottom + 2) {
          overflows.push({
            name: el.dataset.name,
            kind: "slide-bounds-overflow",
          });
        }
      }

      const imgs = [...slide.querySelectorAll("img")];
      const brokenImgs = imgs.filter((img) => !img.complete || img.naturalWidth === 0).map((img) => img.dataset.name);
      return { textBoxes, imgCount: imgs.length, brokenImgs, overflows };
    }, i);

    const pngPath = join(outDir, `slide-0${i}.png`);
    await page.locator(`.ps-slide-card[data-slide="${i}"] .ps-slide`).screenshot({ path: pngPath });

    slideMetrics.push({ slide: i, png: pngPath, ...inspection });
    if (inspection.brokenImgs.length > 0) {
      failures.push({ slide: i, kind: "broken-image", detail: inspection.brokenImgs });
    }
    if (inspection.overflows.length > 0) {
      failures.push({ slide: i, kind: "layout-overflow", detail: inspection.overflows });
    }
  }

  // Generate 3x2 contact sheet PNG for fast side-by-side executive review
  await page.setViewportSize({ width: 1920, height: 760 });
  const thumbs = slideMetrics
    .map((m) => `<div style="background:#0f172a;padding:8px;border-radius:10px;border:1px solid #334155;"><img src="file://${m.png}" style="width:100%;display:block;border-radius:6px;"/><div style="color:#94a3b8;font:600 13px sans-serif;margin-top:6px;">Slide 0${m.slide}</div></div>`)
    .join("");
  await page.setContent(`<!doctype html><html><body style="margin:0;padding:18px;background:#020617;"><div style="display:grid;grid-template-columns:repeat(3,1fr);gap:14px;">${thumbs}</div></body></html>`, { waitUntil: "load" });
  const sheetPath = join(outDir, "contact-sheet.png");
  await page.screenshot({ path: sheetPath, fullPage: true });

  await mkdir(outDir, { recursive: true });
  await writeFile(join(outDir, "visual-report.json"), JSON.stringify({ failures, slideMetrics }, null, 2));

  console.log(JSON.stringify({ ok: failures.length === 0, sheetPath, failures, slideMetrics }, null, 2));
  assert.equal(failures.length, 0, `Visual layout gate failed: ${JSON.stringify(failures)}`);
} finally {
  await browser.close();
}
