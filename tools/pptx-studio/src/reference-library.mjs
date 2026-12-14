/**
 * Local reference PPTX directory scanner and user-local profile cache (~/.fdai/pptx-studio).
 * Keeps external paths and extracted user profiles strictly outside the repository workspace.
 */
import { mkdir, readdir, readFile, stat, unlink, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, join, resolve } from "node:path";
import { inspectPptxFileHeader, openPptxArchiveFromFile } from "./pptx-reader.mjs";

function getScanCachePath() {
  return join(getUserStateDir(), "scan-cache.json");
}

async function loadScanCache() {
  try {
    return JSON.parse(await readFile(getScanCachePath(), "utf8"));
  } catch {
    return {};
  }
}

async function saveScanCache(cache) {
  await mkdir(getUserStateDir(), { recursive: true });
  await writeFile(getScanCachePath(), JSON.stringify(cache), "utf8");
}

export function getUserStateDir() {
  if (process.env.PPTX_STUDIO_STATE_DIR) {
    return resolve(process.env.PPTX_STUDIO_STATE_DIR);
  }
  return join(homedir(), ".fdai", "pptx-studio");
}

function getSettingsPath() {
  return join(getUserStateDir(), "settings.json");
}

function getProfilesDir() {
  return join(getUserStateDir(), "profiles");
}

export function getCapturesDir() {
  return join(getUserStateDir(), "captures");
}

function getCapturesManifestPath() {
  return join(getCapturesDir(), "manifest.json");
}

function sanitizeCaptureKey(key) {
  return String(key ?? "")
    .replace(/[^a-zA-Z0-9._-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 120);
}

export async function listCachedCaptures() {
  try {
    const raw = await readFile(getCapturesManifestPath(), "utf8");
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    return {};
  }
}

export async function loadCachedCapture(key) {
  const safeKey = sanitizeCaptureKey(key);
  if (!safeKey) return null;
  try {
    const data = await readFile(join(getCapturesDir(), `${safeKey}.png`));
    const manifest = await listCachedCaptures();
    return { ext: "png", data, meta: manifest[safeKey] ?? null };
  } catch {
    return null;
  }
}

export async function saveCachedCapture(key, pngBuffer, meta = {}) {
  const safeKey = sanitizeCaptureKey(key);
  if (!safeKey || !Buffer.isBuffer(pngBuffer) || pngBuffer.length === 0) return null;
  const dir = getCapturesDir();
  await mkdir(dir, { recursive: true });
  const target = join(dir, `${safeKey}.png`);
  await writeFile(target, pngBuffer);
  const manifest = await listCachedCaptures();
  manifest[safeKey] = {
    key: safeKey,
    label: meta.label ?? safeKey,
    path: meta.path ?? "",
    url: meta.url ?? "",
    capturedAt: meta.capturedAt ?? new Date().toISOString(),
    bytes: pngBuffer.length,
  };
  await writeFile(getCapturesManifestPath(), JSON.stringify(manifest, null, 2), "utf8");
  return target;
}

/**
 * Normalize a Windows drive path (e.g. G:\Folder\Sub) to WSL /mnt/<drive>/... when running on Linux.
 * Preserves native POSIX paths untouched.
 * @param {string} rawPath
 */
export function normalizeLocalPath(rawPath) {
  const trimmed = String(rawPath ?? "").trim().replace(/^["']|["']$/g, "");
  if (!trimmed) return "";
  if (process.platform !== "win32") {
    const winDrive = trimmed.match(/^([A-Za-z]):[\\/](.*)$/);
    if (winDrive) {
      const drive = winDrive[1].toLowerCase();
      const rest = winDrive[2].replaceAll("\\", "/");
      return `/mnt/${drive}/${rest}`;
    }
  }
  return trimmed;
}

export async function loadUserSettings() {
  try {
    const raw = await readFile(getSettingsPath(), "utf8");
    const parsed = JSON.parse(raw);
    return {
      referenceDir: parsed.referenceDir ?? process.env.PPTX_STUDIO_REFERENCE_DIR ?? "",
      recentDirs: Array.isArray(parsed.recentDirs) ? parsed.recentDirs.slice(0, 8) : [],
      activeThemeId: typeof parsed.activeThemeId === "string" ? parsed.activeThemeId : "",
      pinnedCoverBgThemeId: typeof parsed.pinnedCoverBgThemeId === "string" ? parsed.pinnedCoverBgThemeId : "",
      consoleBaseUrl:
        typeof parsed.consoleBaseUrl === "string" && parsed.consoleBaseUrl.trim()
          ? parsed.consoleBaseUrl.trim()
          : (process.env.PPTX_STUDIO_CONSOLE_URL ?? "http://127.0.0.1:5290"),
    };
  } catch {
    return {
      referenceDir: process.env.PPTX_STUDIO_REFERENCE_DIR ?? "",
      recentDirs: [],
      activeThemeId: "",
      pinnedCoverBgThemeId: "",
      consoleBaseUrl: process.env.PPTX_STUDIO_CONSOLE_URL ?? "http://127.0.0.1:5290",
    };
  }
}

export async function saveUserSettings(patch = {}) {
  const current = await loadUserSettings();
  const nextDir = patch.referenceDir !== undefined ? String(patch.referenceDir) : current.referenceDir;
  const nextThemeId =
    patch.activeThemeId !== undefined ? String(patch.activeThemeId ?? "") : current.activeThemeId;
  const nextPinnedCoverBgThemeId =
    patch.pinnedCoverBgThemeId !== undefined
      ? String(patch.pinnedCoverBgThemeId ?? "")
      : current.pinnedCoverBgThemeId;
  const nextConsoleBaseUrl =
    patch.consoleBaseUrl !== undefined
      ? String(patch.consoleBaseUrl ?? "").trim() || "http://127.0.0.1:5290"
      : current.consoleBaseUrl;
  const recent = new Set(current.recentDirs ?? []);
  if (nextDir) {
    recent.delete(nextDir);
  }
  const merged = {
    referenceDir: nextDir,
    recentDirs: nextDir ? [nextDir, ...recent].slice(0, 8) : [...recent].slice(0, 8),
    activeThemeId: nextThemeId,
    pinnedCoverBgThemeId: nextPinnedCoverBgThemeId,
    consoleBaseUrl: nextConsoleBaseUrl,
  };
  await mkdir(getUserStateDir(), { recursive: true });
  await writeFile(getSettingsPath(), JSON.stringify(merged, null, 2), "utf8");
  return merged;
}

export async function loadCachedProfiles() {
  const dir = getProfilesDir();
  try {
    const files = await readdir(dir);
    const out = [];
    for (const f of files.sort()) {
      if (!f.endsWith(".json")) continue;
      try {
        const raw = await readFile(join(dir, f), "utf8");
        const parsed = JSON.parse(raw);
        if (parsed?.id && parsed?.palette) {
          out.push(parsed);
        }
      } catch {
        // Ignore malformed cache entries
      }
    }
    return out;
  } catch {
    return [];
  }
}

export async function saveCachedProfile(profile) {
  if (!profile?.id) return null;
  const safeId = String(profile.id).replace(/[^a-zA-Z0-9._-]+/g, "-").slice(0, 120);
  const dir = getProfilesDir();
  await mkdir(dir, { recursive: true });
  const target = join(dir, `${safeId}.json`);
  await writeFile(target, JSON.stringify(profile, null, 2), "utf8");
  return target;
}

export async function deleteCachedProfile(id) {
  const safeId = String(id ?? "").replace(/[^a-zA-Z0-9._-]+/g, "-").slice(0, 120);
  if (!safeId) return false;
  try {
    await unlink(join(getProfilesDir(), `${safeId}.json`));
    return true;
  } catch {
    return false;
  }
}

function quickExtractThemePreview(themeXml) {
  if (!themeXml) return { themeName: "Unknown", swatches: [], majorFont: "", minorFont: "" };
  const nameMatch = themeXml.match(/<a:clrScheme[^>]*name="([^"]*)"/);
  const slots = ["dk1", "lt1", "accent1", "accent2", "accent3"];
  const swatches = [];
  for (const slot of slots) {
    const m = themeXml.match(new RegExp(`<a:${slot}>([\\s\\S]*?)<\\/a:${slot}>`));
    if (!m) continue;
    const srgb = m[1].match(/<a:srgbClr[^>]*val="([0-9A-Fa-f]{6})"/);
    const sys = m[1].match(/<a:sysClr[^>]*lastClr="([0-9A-Fa-f]{6})"/);
    const hex = (srgb?.[1] ?? sys?.[1] ?? "").toUpperCase();
    if (hex) swatches.push(hex);
  }
  const majorFont = themeXml.match(/<a:majorFont>[\s\S]*?<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? "";
  const minorFont = themeXml.match(/<a:minorFont>[\s\S]*?<a:latin[^>]*typeface="([^"]+)"/)?.[1] ?? "";
  return {
    themeName: nameMatch?.[1] ?? "Office Theme",
    swatches,
    majorFont,
    minorFont,
  };
}

/**
 * Scan a local directory for .pptx reference decks and return fast metadata + thumbnails
 * without loading full multi-hundred-MB archives into RAM.
 * @param {string} rawDirPath
 */
export async function scanReferenceDirectory(rawDirPath) {
  const normalizedDir = normalizeLocalPath(rawDirPath);
  if (!normalizedDir) {
    throw new Error("Directory path is required.");
  }
  const absDir = resolve(normalizedDir);
  const dirents = await readdir(absDir, { withFileTypes: true });
  const discovered = [];
  for (const d of dirents) {
    if (d.name.startsWith(".") || d.name.startsWith("~$")) continue;
    if (d.isFile() && /\.(pptx|potx|thmx)$/i.test(d.name)) {
      discovered.push({ relName: d.name, fullPath: join(absDir, d.name) });
    } else if (d.isDirectory() && d.name !== "node_modules") {
      try {
        const subEntries = await readdir(join(absDir, d.name), { withFileTypes: true });
        for (const sub of subEntries) {
          if (sub.isFile() && /\.(pptx|potx|thmx)$/i.test(sub.name) && !sub.name.startsWith("~$")) {
            discovered.push({
              relName: `${d.name}/${sub.name}`,
              fullPath: join(absDir, d.name, sub.name),
            });
          }
        }
      } catch {
        // Skip unreadable subdirectory
      }
    }
  }
  discovered.sort((a, b) => a.relName.localeCompare(b.relName));

  const scanCache = await loadScanCache();
  let cacheDirty = false;

  const inspectOne = async ({ relName, fullPath }) => {
    const fileName = relName;
    const filePath = fullPath;
    let cacheKey = null;
    try {
      const st = await stat(filePath);
      cacheKey = `v2|${filePath}|${st.size}|${Math.trunc(st.mtimeMs)}`;
      if (scanCache[cacheKey]) {
        return scanCache[cacheKey];
      }
    } catch {
      // Fall through to header inspection
    }

    const fileKind = /\.thmx$/i.test(fileName)
      ? "thmx"
      : /\.potx$/i.test(fileName)
        ? "potx"
        : "pptx";
    const check = await inspectPptxFileHeader(filePath);
    const baseItem = {
      fileName,
      fileKind,
      displayName: fileName.replace(/\.(pptx|potx|thmx)$/i, "").replaceAll("/", " / "),
      filePath,
      status: check.status,
      sizeBytes: check.sizeBytes,
      sizeMb: Number((check.sizeBytes / (1024 * 1024)).toFixed(1)),
      reason: check.reason ?? null,
      slideCount: 0,
      masterCount: 0,
      layoutCount: 0,
      themeName: "",
      majorFont: "",
      minorFont: "",
      swatches: [],
      thumbnailDataUrl: null,
    };

    if (check.status !== "ready") {
      if (cacheKey) {
        scanCache[cacheKey] = baseItem;
        cacheDirty = true;
      }
      return baseItem;
    }

    let archive;
    try {
      archive = await openPptxArchiveFromFile(filePath);
      const slideNames = archive.names.filter((n) => /^ppt\/slides\/slide\d+\.xml$/.test(n));
      const masterNames = archive.names.filter((n) => /^ppt\/slideMasters\/slideMaster\d+\.xml$/.test(n));
      const layoutNames = archive.names.filter((n) => /^ppt\/slideLayouts\/slideLayout\d+\.xml$/.test(n));
      const themeNames = archive.names
        .filter((n) => /^(?:ppt|theme)\/theme\/theme\d+\.xml$/.test(n))
        .sort((a, b) => Number(a.match(/\d+/)[0]) - Number(b.match(/\d+/)[0]));

      const themeXml = themeNames.length > 0 ? await archive.readText(themeNames[0]) : null;
      const preview = quickExtractThemePreview(themeXml);

      let thumbnailDataUrl = null;
      const thumbPath = archive.names.find((n) => /^docProps\/thumbnail\.(jpe?g|png)$/i.test(n));
      if (thumbPath) {
        const thumbBuf = await archive.readBuffer(thumbPath);
        if (thumbBuf && thumbBuf.length > 0 && thumbBuf.length <= 512 * 1024) {
          const mime = /\.png$/i.test(thumbPath) ? "image/png" : "image/jpeg";
          thumbnailDataUrl = `data:${mime};base64,${thumbBuf.toString("base64")}`;
        }
      }

      const item = {
        ...baseItem,
        slideCount: slideNames.length,
        masterCount: masterNames.length,
        layoutCount: layoutNames.length,
        themeName: preview.themeName,
        majorFont: preview.majorFont,
        minorFont: preview.minorFont,
        swatches: preview.swatches,
        thumbnailDataUrl,
      };
      if (cacheKey) {
        scanCache[cacheKey] = item;
        cacheDirty = true;
      }
      return item;
    } catch (err) {
      return {
        ...baseItem,
        status: "unavailable",
        reason: err?.message ?? "Failed to parse OOXML archive.",
      };
    } finally {
      if (archive) {
        await archive.close();
      }
    }
  };

  const items = new Array(discovered.length);
  let cursor = 0;
  const workerCount = Math.min(4, Math.max(1, discovered.length));
  await Promise.all(
    Array.from({ length: workerCount }, async () => {
      while (cursor < discovered.length) {
        const idx = cursor++;
        items[idx] = await inspectOne(discovered[idx]);
      }
    }),
  );

  if (cacheDirty) {
    await saveScanCache(scanCache).catch(() => {});
  }

  return {
    inputPath: rawDirPath,
    resolvedDir: absDir,
    folderName: basename(absDir),
    total: items.length,
    readyCount: items.filter((i) => i.status === "ready").length,
    protectedCount: items.filter((i) => i.status === "protected").length,
    unavailableCount: items.filter((i) => i.status === "unavailable").length,
    items,
  };
}
