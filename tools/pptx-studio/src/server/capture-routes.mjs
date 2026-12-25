/**
 * Universal Browser Screen Capture & Chart Render HTTP routes.
 * Enforces SSRF protection: loopback URLs allowed immediately; external HTTPS URLs
 * require explicit operator confirmation (`allowExternal: true`) and block private/metadata IPs.
 */
import dns from "node:dns/promises";
import net from "node:net";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { normalizeChartSpec, renderChartSvg } from "../assets/chart-renderer.mjs";
import { sanitizeSvg } from "../assets/svg-sanitizer.mjs";
import { saveCachedCapture } from "../reference-library.mjs";
import { resolveTheme } from "../themes.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const LOOPBACK_HOSTS = new Set(["127.0.0.1", "localhost", "::1", "[::1]"]);

function loadPlaywright() {
  const req = createRequire(join(REPO_ROOT, "console/package.json"));
  return req("playwright");
}

function isPrivateOrMetadataIp(ip) {
  const norm = String(ip ?? "").toLowerCase().replace(/^::ffff:/, "");
  if (net.isIPv4(norm)) {
    const parts = norm.split(".").map(Number);
    if (parts[0] === 0 || parts[0] === 10 || parts[0] === 127) return true;
    if (parts[0] === 169 && parts[1] === 254) return true; // link-local & cloud metadata
    if (parts[0] === 172 && parts[1] >= 16 && parts[1] <= 31) return true;
    if (parts[0] === 192 && parts[1] === 168) return true;
    if (parts[0] === 100 && parts[1] >= 64 && parts[1] <= 127) return true; // CGNAT
    return false;
  }
  if (net.isIPv6(norm)) {
    if (norm === "::1" || norm === "::") return true;
    if (/^(fc|fd|fe8|fe9|fea|feb)/i.test(norm)) return true;
    return false;
  }
  return true;
}

export async function validateCaptureTargetUrl(rawUrl, { allowExternal = false } = {}) {
  let parsed;
  try {
    parsed = new URL(String(rawUrl ?? "").trim());
  } catch {
    return { ok: false, error: "유효한 URL 형식이 아닙니다." };
  }

  const hostname = parsed.hostname.toLowerCase();
  const isLoopback = LOOPBACK_HOSTS.has(hostname);

  if (isLoopback) {
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
      return { ok: false, error: "http 또는 https URL만 캡처할 수 있습니다." };
    }
    return { ok: true, url: parsed.toString(), isLoopback: true };
  }

  if (!allowExternal) {
    return {
      ok: false,
      needsConfirmation: true,
      error: "외부 URL 캡처는 사용자 승인(allowExternal: true)이 필요합니다.",
    };
  }

  if (parsed.protocol !== "https:") {
    return { ok: false, error: "외부 URL은 HTTPS만 캡처할 수 있습니다." };
  }

  if (net.isIP(hostname) && isPrivateOrMetadataIp(hostname)) {
    return { ok: false, error: "사설망 또는 메타데이터 IP 주소는 캡처할 수 없습니다." };
  }

  try {
    const addrs = await dns.lookup(hostname, { all: true });
    if (!addrs.length || addrs.some((a) => isPrivateOrMetadataIp(a.address))) {
      return { ok: false, error: "사설 IP 또는 내부망으로 해석되는 호스트는 차단됩니다." };
    }
  } catch {
    return { ok: false, error: `호스트를 확인할 수 없습니다: ${hostname}` };
  }

  return { ok: true, url: parsed.toString(), isLoopback: false };
}

async function runPlaywrightCapture({ url, isLoopback, viewportWidth, viewportHeight, selector, waitMs }) {
  const { chromium } = loadPlaywright();
  const browser = await chromium.launch({
    headless: true,
    args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-webgl"],
  });
  try {
    const page = await browser.newPage({
      viewport: { width: viewportWidth, height: viewportHeight },
      deviceScaleFactor: 2,
    });
    const isAllowed = async (target) => {
      const check = await validateCaptureTargetUrl(target, { allowExternal: true });
      return check.ok && !check.isLoopback;
    };
    if (!isLoopback) {
      // An approved external page must not pull this machine's or the private network's pages into the picture.
      await page.route("**/*", async (route) => {
        const target = route.request().url();
        if (/^(?:data|blob):/i.test(target) || (await isAllowed(target))) await route.continue();
        else await route.abort("blockedbyclient");
      });
    }
    const resp = await page.goto(url, { waitUntil: "domcontentloaded", timeout: 20000 });
    if (!resp || resp.status() >= 400) {
      throw new Error(`페이지 응답 오류 (HTTP ${resp?.status() ?? "timeout"})`);
    }
    await page.waitForTimeout(waitMs);
    // Redirects are not intercepted by page.route, so check where the page ended up.
    if (!isLoopback && !(await isAllowed(page.url()))) {
      throw new Error("외부 페이지가 사설망 또는 로컬 주소로 이동해 캡처를 중단했습니다.");
    }
    const title = await page.title().catch(() => "");
    let pngBuffer;
    if (selector) {
      const target = page.locator(selector).first();
      if (!(await target.count())) {
        throw new Error(`선택자를 찾을 수 없습니다: ${selector}`);
      }
      pngBuffer = await target.screenshot({ type: "png" });
    } else {
      pngBuffer = await page.screenshot({ type: "png" });
    }
    return { pngBuffer, title };
  } finally {
    await browser.close();
  }
}

export async function handleCaptureRoutes(req, res, pathname) {
  if (req.method === "POST" && pathname === "/api/charts/render") {
    const body = await readJsonBody(req, 512 * 1024);
    const theme = resolveTheme(body.themeId ?? "copilot-luminous");
    const spec = normalizeChartSpec(body.spec ?? body);
    const svg = renderChartSvg(spec, theme);
    sendJson(res, 200, { ok: true, spec, svg });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/svg/sanitize") {
    const body = await readJsonBody(req, 512 * 1024);
    const clean = sanitizeSvg(body.svg ?? "");
    if (!clean) {
      sendJson(res, 400, { ok: false, error: "유효한 SVG 마크업이 아닙니다." });
      return true;
    }
    sendJson(res, 200, { ok: true, svg: clean });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/captures/url") {
    const body = await readJsonBody(req, 256 * 1024);
    const check = await validateCaptureTargetUrl(body.url, { allowExternal: Boolean(body.allowExternal) });
    if (!check.ok) {
      sendJson(res, check.needsConfirmation ? 403 : 400, check);
      return true;
    }

    const viewportWidth = Math.max(640, Math.min(1920, Math.round(Number(body.viewportWidth ?? 1440))));
    const viewportHeight = Math.max(400, Math.min(1200, Math.round(Number(body.viewportHeight ?? 900))));
    const waitMs = Math.max(300, Math.min(6000, Math.round(Number(body.waitMs ?? 1200))));
    const selector = typeof body.selector === "string" && body.selector.trim() ? body.selector.trim().slice(0, 160) : null;

    const { pngBuffer, title } = await runPlaywrightCapture({
      url: check.url,
      isLoopback: check.isLoopback,
      viewportWidth,
      viewportHeight,
      selector,
      waitMs,
    });

    const captureKey = `cap-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
    const label = String(body.label || title || check.url).slice(0, 80);
    await saveCachedCapture(captureKey, pngBuffer, { label, url: check.url, path: new URL(check.url).pathname });

    sendJson(res, 200, {
      ok: true,
      captureKey,
      label,
      title,
      url: check.url,
      width: viewportWidth,
      height: viewportHeight,
      dataUrl: `data:image/png;base64,${pngBuffer.toString("base64")}`,
    });
    return true;
  }

  return false;
}
