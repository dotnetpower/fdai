/** Theme, settings, reference deck scan/extract, and live capture HTTP routes. */
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import {
  extractDesignProfileFromFile,
  extractDesignProfileFromPacket,
  extractStylePackFromPptxBuffer,
} from "../style-extractor.mjs";
import {
  extractDesignProfileViaCom,
  isPowerPointComAvailable,
} from "../com-bridge.mjs";
import { inspectPptxFileHeader } from "../pptx-reader.mjs";
import {
  listCachedCaptures,
  loadCachedProfiles,
  loadUserSettings,
  normalizeLocalPath,
  saveCachedCapture,
  saveCachedProfile,
  saveUserSettings,
  scanReferenceDirectory,
} from "../reference-library.mjs";
import { captureLiveScreens } from "../assets/svg-rasterizer.mjs";
import { listThemes, registerCustomTheme } from "../themes.mjs";
import { readJsonBody, readRequestBody, sendJson } from "./http-utils.mjs";

export async function handleStyleRoutes(req, res, pathname, { samplesRoot }) {
  if (req.method === "GET" && pathname === "/api/themes") {
    sendJson(res, 200, { ok: true, themes: listThemes() });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/settings") {
    const body = await readJsonBody(req, 64 * 1024);
    const patch = {};
    if (typeof body.activeThemeId === "string") patch.activeThemeId = body.activeThemeId.trim();
    if (typeof body.pinnedCoverBgThemeId === "string") patch.pinnedCoverBgThemeId = body.pinnedCoverBgThemeId.trim();
    if (typeof body.referenceDir === "string") patch.referenceDir = body.referenceDir.trim();
    if (typeof body.consoleBaseUrl === "string") patch.consoleBaseUrl = body.consoleBaseUrl.trim();
    const userSettings = await saveUserSettings(patch);
    sendJson(res, 200, { ok: true, userSettings });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/captures/refresh") {
    const body = await readJsonBody(req, 2 * 1024 * 1024);
    const userSettings = await loadUserSettings();
    const rawBase = String(body.consoleBaseUrl ?? userSettings.consoleBaseUrl ?? "http://127.0.0.1:5290").trim();
    let parsedBase;
    try {
      parsedBase = new URL(rawBase);
    } catch {
      sendJson(res, 400, { ok: false, error: "Invalid consoleBaseUrl." });
      return true;
    }
    const allowedHosts = new Set(["127.0.0.1", "localhost", "::1", "[::1]"]);
    if (!["http:", "https:"].includes(parsedBase.protocol) || !allowedHosts.has(parsedBase.hostname)) {
      sendJson(res, 400, {
        ok: false,
        error: "consoleBaseUrl must target a local loopback address (127.0.0.1 or localhost).",
      });
      return true;
    }

    let sourceAssets = Array.isArray(body.ir?.assets) ? body.ir.assets : null;
    if (!sourceAssets) {
      const sampleIr = JSON.parse(await readFile(join(samplesRoot, "fdai-keynote.ir.json"), "utf8"));
      sourceAssets = sampleIr.assets ?? [];
    }
    const captures = sourceAssets.filter((a) => a?.kind === "live-capture" && a.key && a.path);
    if (captures.length === 0) {
      sendJson(res, 400, { ok: false, error: "No live-capture assets defined in deck IR." });
      return true;
    }

    const consoleBaseUrl = parsedBase.origin;
    const { pngs, results } = await captureLiveScreens({ consoleBaseUrl, captures });
    for (const r of results) {
      if (r.capturedLive) {
        const buf = pngs.get(r.key);
        if (buf) {
          await saveCachedCapture(r.key, buf, { label: r.label, path: r.path, url: r.url });
        }
      }
    }
    await saveUserSettings({ consoleBaseUrl }).catch(() => {});
    const cachedCaptures = await listCachedCaptures();
    const liveCount = results.filter((r) => r.capturedLive).length;
    sendJson(res, 200, {
      ok: true,
      consoleBaseUrl,
      liveCount,
      totalCount: results.length,
      results,
      cachedCaptures,
    });
    return true;
  }

  if (req.method === "GET" && pathname === "/api/reference-decks") {
    const [userSettings, cachedProfiles, comBridgeAvailable] = await Promise.all([
      loadUserSettings(),
      loadCachedProfiles(),
      isPowerPointComAvailable(),
    ]);
    for (const prof of cachedProfiles) registerCustomTheme(prof);
    sendJson(res, 200, {
      ok: true,
      userSettings,
      cachedProfiles,
      themes: listThemes(),
      comBridgeAvailable,
    });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/reference-decks/scan") {
    const body = await readJsonBody(req, 1024 * 1024);
    const dirPath = String(body.dirPath ?? "").trim();
    if (!dirPath) {
      sendJson(res, 400, { ok: false, error: "dirPath is required." });
      return true;
    }
    const [scan, comBridgeAvailable] = await Promise.all([
      scanReferenceDirectory(dirPath),
      isPowerPointComAvailable(),
    ]);
    const userSettings = await saveUserSettings({ referenceDir: dirPath });
    sendJson(res, 200, { ok: true, scan, userSettings, comBridgeAvailable });
    return true;
  }

  if (
    req.method === "POST" &&
    (pathname === "/api/reference-decks/extract" || pathname === "/api/reference-decks/extract-com")
  ) {
    const body = await readJsonBody(req, 1024 * 1024);
    const rawPath = String(body.filePath ?? "").trim();
    if (!rawPath) {
      sendJson(res, 400, { ok: false, error: "filePath is required." });
      return true;
    }
    const resolvedPath = resolve(normalizeLocalPath(rawPath));
    const defaultName =
      resolvedPath.split(/[\\/]/).pop().replace(/\.(pptx|potx|thmx)$/i, "").trim() || "Reference Style";
    const extractOpts = {
      name: body.name ? String(body.name) : defaultName,
      masterIndex: body.masterIndex !== undefined && body.masterIndex !== null ? Number(body.masterIndex) : undefined,
      coverSlideNumber: body.coverSlideNumber ? Number(body.coverSlideNumber) : undefined,
      contentSlideNumber: body.contentSlideNumber ? Number(body.contentSlideNumber) : undefined,
    };
    const useCom = pathname === "/api/reference-decks/extract-com" || Boolean(body.viaCom);
    let stylePack;
    if (useCom) {
      stylePack = await extractDesignProfileViaCom(resolvedPath, extractOpts);
    } else {
      const check = await inspectPptxFileHeader(resolvedPath);
      if (check.status === "protected" && body.allowComFallback) {
        stylePack = await extractDesignProfileViaCom(resolvedPath, extractOpts);
      } else {
        stylePack = await extractDesignProfileFromFile(resolvedPath, extractOpts);
      }
    }
    registerCustomTheme(stylePack);
    await saveCachedProfile(stylePack).catch(() => {});
    await saveUserSettings({
      activeThemeId: stylePack.id,
      ...(stylePack.surfaces?.coverBackgroundImage?.dataUrl ? { pinnedCoverBgThemeId: stylePack.id } : {}),
    }).catch(() => {});
    sendJson(res, 200, { ok: true, stylePack, themes: listThemes() });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/import-style-packet") {
    const body = await readJsonBody(req, 24 * 1024 * 1024);
    const rawName = String(body.name ?? "Imported Style");
    const cleanName = rawName.replace(/\.(pptx|potx|thmx)$/i, "").trim() || "Imported Style";
    const inferredKind = /\.thmx$/i.test(rawName) ? "thmx" : /\.potx$/i.test(rawName) ? "potx" : undefined;
    const stylePack = await extractDesignProfileFromPacket(body, {
      name: cleanName,
      sourceKind: inferredKind,
      masterIndex: body.masterIndex !== undefined && body.masterIndex !== null ? Number(body.masterIndex) : undefined,
      coverSlideNumber: body.coverSlideNumber ? Number(body.coverSlideNumber) : undefined,
      contentSlideNumber: body.contentSlideNumber ? Number(body.contentSlideNumber) : undefined,
    });
    registerCustomTheme(stylePack);
    await saveCachedProfile(stylePack).catch(() => {});
    await saveUserSettings({
      activeThemeId: stylePack.id,
      ...(stylePack.surfaces?.coverBackgroundImage?.dataUrl ? { pinnedCoverBgThemeId: stylePack.id } : {}),
    }).catch(() => {});
    sendJson(res, 200, { ok: true, stylePack, themes: listThemes() });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/import-style") {
    const buf = await readRequestBody(req, 512 * 1024 * 1024);
    const rawName = req.headers["x-style-name"]
      ? decodeURIComponent(String(req.headers["x-style-name"]))
      : "Imported Style";
    const cleanName = rawName.replace(/\.(pptx|potx|thmx)$/i, "").trim() || "Imported Style";
    const inferredKind = /\.thmx$/i.test(rawName) ? "thmx" : /\.potx$/i.test(rawName) ? "potx" : undefined;
    const stylePack = extractStylePackFromPptxBuffer(buf, { name: cleanName, sourceKind: inferredKind });
    registerCustomTheme(stylePack);
    await saveCachedProfile(stylePack).catch(() => {});
    await saveUserSettings({
      activeThemeId: stylePack.id,
      ...(stylePack.surfaces?.coverBackgroundImage?.dataUrl ? { pinnedCoverBgThemeId: stylePack.id } : {}),
    }).catch(() => {});
    sendJson(res, 200, { ok: true, stylePack, themes: listThemes() });
    return true;
  }

  return false;
}
