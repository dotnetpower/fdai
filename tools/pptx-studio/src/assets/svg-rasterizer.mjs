/** Headless Chromium SVG -> 2x PNG rasterizer (asvg:svgBlip fallback) and live Console UI capture. */
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");

function loadPlaywright() {
  const req = createRequire(join(REPO_ROOT, "console/package.json"));
  return req("playwright");
}

/**
 * Fallback high-craft vector Console UI mockup SVG used when a live Console URL is unavailable.
 */
export function buildFallbackConsoleSvg() {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1280 800" width="1280" height="800">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#0B162C"/>
      <stop offset="100%" stop-color="#10213E"/>
    </linearGradient>
    <linearGradient id="accent" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#10B981"/>
      <stop offset="100%" stop-color="#38BDF8"/>
    </linearGradient>
  </defs>
  <rect width="1280" height="800" fill="url(#bg)"/>
  <rect x="0" y="0" width="220" height="800" fill="#071124"/>
  <rect x="24" y="26" width="132" height="28" rx="6" fill="url(#accent)" opacity="0.9"/>
  <text x="42" y="45" font-family="Segoe UI, sans-serif" font-size="14" font-weight="700" fill="#06202A">FDAI CONSOLE</text>
  <rect x="24" y="88" width="172" height="36" rx="8" fill="#10B981" opacity="0.18"/>
  <text x="40" y="111" font-family="Segoe UI, sans-serif" font-size="13" font-weight="600" fill="#34D399">Overview Dashboard</text>
  <text x="40" y="156" font-family="Segoe UI, sans-serif" font-size="13" fill="#94A3B8">Operations &amp; SLO</text>
  <text x="40" y="196" font-family="Segoe UI, sans-serif" font-size="13" fill="#94A3B8">Security &amp; Exposure</text>
  <text x="40" y="236" font-family="Segoe UI, sans-serif" font-size="13" fill="#94A3B8">Change Safety</text>
  <text x="40" y="276" font-family="Segoe UI, sans-serif" font-size="13" fill="#94A3B8">Cost Governance</text>
  <text x="40" y="316" font-family="Segoe UI, sans-serif" font-size="13" fill="#94A3B8">Evidence &amp; Audit</text>
  <text x="256" y="54" font-family="Segoe UI, sans-serif" font-size="22" font-weight="700" fill="#F8FAFC">Autonomous Cloud Operations Overview</text>
  <rect x="256" y="86" width="310" height="132" rx="14" fill="#132544" stroke="#38BDF8" stroke-opacity="0.25"/>
  <text x="280" y="118" font-family="Segoe UI, sans-serif" font-size="12" fill="#94A3B8">AGENT PANTHEON</text>
  <text x="280" y="168" font-family="Segoe UI, sans-serif" font-size="40" font-weight="700" fill="#34D399">15 Active</text>
  <rect x="590" y="86" width="310" height="132" rx="14" fill="#132544" stroke="#38BDF8" stroke-opacity="0.25"/>
  <text x="614" y="118" font-family="Segoe UI, sans-serif" font-size="12" fill="#94A3B8">SAFETY SAFEGUARDS</text>
  <text x="614" y="168" font-family="Segoe UI, sans-serif" font-size="40" font-weight="700" fill="#38BDF8">7 / 7</text>
  <rect x="924" y="86" width="316" height="132" rx="14" fill="#132544" stroke="#38BDF8" stroke-opacity="0.25"/>
  <text x="948" y="118" font-family="Segoe UI, sans-serif" font-size="12" fill="#94A3B8">DECISION ROUTING</text>
  <text x="948" y="168" font-family="Segoe UI, sans-serif" font-size="36" font-weight="700" fill="#F8FAFC">T0 / T1 / T2</text>
  <rect x="256" y="246" width="984" height="516" rx="16" fill="#0F1F3A" stroke="#38BDF8" stroke-opacity="0.2"/>
  <text x="284" y="288" font-family="Segoe UI, sans-serif" font-size="15" font-weight="700" fill="#E2E8F0">Real-Time Ontology Topology &amp; Verification Stream</text>
  <path d="M288 640 C 420 560, 520 590, 660 470 C 800 350, 960 410, 1200 330" fill="none" stroke="url(#accent)" stroke-width="5"/>
  <circle cx="660" cy="470" r="9" fill="#34D399"/>
  <circle cx="1200" cy="330" r="9" fill="#38BDF8"/>
</svg>`;
}

/**
 * Rasterize a batch of SVG buffers to crisp 2x PNGs and optionally capture a live Console URL.
 * @param {{ svgs: Array<{ pngKey: string, svgText: string, widthPx: number, heightPx: number }>, consoleUrl?: string | null }} task
 * @returns {Promise<{ pngs: Map<string, Buffer>, consoleCapturedLive: boolean }>}
 */
export async function rasterizeAssets({ svgs, consoleUrl }) {
  const { chromium } = loadPlaywright();
  const browser = await chromium.launch({ headless: true });
  const pngs = new Map();
  let consoleCapturedLive = false;

  try {
    const context = await browser.newContext({ deviceScaleFactor: 2 });
    const page = await context.newPage();

    for (const item of svgs) {
      await page.setViewportSize({
        width: Math.max(32, Math.round(item.widthPx)),
        height: Math.max(32, Math.round(item.heightPx)),
      });
      const b64 = Buffer.from(item.svgText, "utf8").toString("base64");
      await page.setContent(
        `<!doctype html><html><body style="margin:0;padding:0;background:transparent;overflow:hidden;display:flex;align-items:center;justify-content:center;width:100vw;height:100vh;"><img src="data:image/svg+xml;base64,${b64}" style="width:100%;height:100%;object-fit:contain;display:block;"/></body></html>`,
        { waitUntil: "load" },
      );
      const buf = await page.screenshot({ type: "png", omitBackground: true });
      pngs.set(item.pngKey, buf);
    }

    if (consoleUrl) {
      try {
        await page.setViewportSize({ width: 1440, height: 900 });
        const resp = await page.goto(consoleUrl, { waitUntil: "domcontentloaded", timeout: 10000 });
        if (resp && resp.ok()) {
          await page.waitForTimeout(1400);
          const buf = await page.screenshot({ type: "png" });
          pngs.set("console-showcase", buf);
          consoleCapturedLive = true;
        }
      } catch {
        consoleCapturedLive = false;
      }
    }

    if (!consoleCapturedLive) {
      await page.setViewportSize({ width: 1280, height: 800 });
      const b64 = Buffer.from(buildFallbackConsoleSvg(), "utf8").toString("base64");
      await page.setContent(
        `<!doctype html><html><body style="margin:0;padding:0;background:#0b162c;"><img src="data:image/svg+xml;base64,${b64}" style="width:100vw;height:100vh;display:block;"/></body></html>`,
        { waitUntil: "load" },
      );
      const buf = await page.screenshot({ type: "png" });
      pngs.set("console-showcase", buf);
    }

    await context.close();
  } finally {
    await browser.close();
  }

  return { pngs, consoleCapturedLive };
}
