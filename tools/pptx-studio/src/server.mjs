/** Zero-dependency local HTTP API & SPA server for @fdai/pptx-studio. */
import http from "node:http";
import { readFile } from "node:fs/promises";
import { dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  DEFAULT_POLICY_PATH,
  compileDeckInMemory,
  loadDefaultPolicy,
} from "./cli.mjs";
import { formatPolicyPromptBlock, runCopyGuard } from "./copy-guard.mjs";
import { runFactCheck } from "./fact-check.mjs";
import {
  extractDesignProfileFromFile,
  extractDesignProfileFromPacket,
  extractStylePackFromPptxBuffer,
} from "./style-extractor.mjs";
import {
  extractDesignProfileViaCom,
  isPowerPointComAvailable,
} from "./com-bridge.mjs";
import { inspectPptxFileHeader } from "./pptx-reader.mjs";
import {
  loadCachedProfiles,
  loadUserSettings,
  normalizeLocalPath,
  saveCachedProfile,
  saveUserSettings,
  scanReferenceDirectory,
} from "./reference-library.mjs";
import { listThemes, registerCustomTheme, resolveTheme } from "./themes.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const WEB_ROOT = resolve(STUDIO_ROOT, "web");
const SAMPLES_ROOT = resolve(STUDIO_ROOT, "samples");

const MIME_MAP = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
};

function readRequestBody(req, maxBytes = 64 * 1024 * 1024) {
  return new Promise((resolveBody, rejectBody) => {
    const chunks = [];
    let total = 0;
    req.on("data", (chunk) => {
      total += chunk.length;
      if (total > maxBytes) {
        rejectBody(new Error(`Request body exceeded limit (${maxBytes} bytes).`));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on("end", () => resolveBody(Buffer.concat(chunks)));
    req.on("error", rejectBody);
  });
}

function sendJson(res, statusCode, payload) {
  const body = JSON.stringify(payload);
  res.writeHead(statusCode, {
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
  });
  res.end(body);
}

export function createStudioServer() {
  return http.createServer(async (req, res) => {
    try {
      const url = new URL(req.url ?? "/", "http://127.0.0.1");
      const pathname = url.pathname;

      if (req.method === "GET" && pathname === "/api/bootstrap") {
        const [irRaw, factsRaw, policy, userSettings, cachedProfiles, comBridgeAvailable] = await Promise.all([
          readFile(join(SAMPLES_ROOT, "fdai-keynote.ir.json"), "utf8"),
          readFile(join(SAMPLES_ROOT, "fdai-keynote.facts.json"), "utf8"),
          loadDefaultPolicy(DEFAULT_POLICY_PATH),
          loadUserSettings(),
          loadCachedProfiles(),
          isPowerPointComAvailable(),
        ]);
        for (const prof of cachedProfiles) {
          registerCustomTheme(prof);
        }
        const ir = JSON.parse(irRaw);
        const facts = JSON.parse(factsRaw);
        return sendJson(res, 200, {
          ok: true,
          ir,
          facts,
          policy,
          policyPromptBlock: formatPolicyPromptBlock(policy, "executive"),
          themes: listThemes(),
          userSettings,
          cachedProfiles,
          comBridgeAvailable,
        });
      }

      if (req.method === "GET" && pathname === "/api/themes") {
        return sendJson(res, 200, { ok: true, themes: listThemes() });
      }

      if (req.method === "GET" && pathname === "/api/reference-decks") {
        const [userSettings, cachedProfiles, comBridgeAvailable] = await Promise.all([
          loadUserSettings(),
          loadCachedProfiles(),
          isPowerPointComAvailable(),
        ]);
        for (const prof of cachedProfiles) {
          registerCustomTheme(prof);
        }
        return sendJson(res, 200, {
          ok: true,
          userSettings,
          cachedProfiles,
          themes: listThemes(),
          comBridgeAvailable,
        });
      }

      if (req.method === "POST" && pathname === "/api/reference-decks/scan") {
        const raw = await readRequestBody(req, 1024 * 1024);
        const body = JSON.parse(raw.toString("utf8") || "{}");
        const dirPath = String(body.dirPath ?? "").trim();
        if (!dirPath) {
          return sendJson(res, 400, { ok: false, error: "dirPath is required." });
        }
        const [scan, comBridgeAvailable] = await Promise.all([
          scanReferenceDirectory(dirPath),
          isPowerPointComAvailable(),
        ]);
        const userSettings = await saveUserSettings({ referenceDir: dirPath });
        return sendJson(res, 200, {
          ok: true,
          scan,
          userSettings,
          comBridgeAvailable,
        });
      }

      if (req.method === "POST" && (pathname === "/api/reference-decks/extract" || pathname === "/api/reference-decks/extract-com")) {
        const raw = await readRequestBody(req, 1024 * 1024);
        const body = JSON.parse(raw.toString("utf8") || "{}");
        const rawPath = String(body.filePath ?? "").trim();
        if (!rawPath) {
          return sendJson(res, 400, { ok: false, error: "filePath is required." });
        }
        const resolvedPath = resolve(normalizeLocalPath(rawPath));
        const defaultName = resolvedPath.split(/[\\/]/).pop().replace(/\.(pptx|potx|thmx)$/i, "").trim() || "Reference Style";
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
        return sendJson(res, 200, {
          ok: true,
          stylePack,
          themes: listThemes(),
        });
      }

      if (req.method === "POST" && pathname === "/api/import-style-packet") {
        const raw = await readRequestBody(req, 24 * 1024 * 1024);
        const body = JSON.parse(raw.toString("utf8") || "{}");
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
        return sendJson(res, 200, {
          ok: true,
          stylePack,
          themes: listThemes(),
        });
      }

      if (req.method === "POST" && pathname === "/api/preview") {
        const raw = await readRequestBody(req, 8 * 1024 * 1024);
        const body = JSON.parse(raw.toString("utf8") || "{}");
        const ir = body.ir;
        if (!ir || !Array.isArray(ir.slides)) {
          return sendJson(res, 400, { ok: false, error: "Request must include ir.slides array." });
        }
        const factsDoc = body.facts ?? null;
        const policyDoc = body.policy ?? (await loadDefaultPolicy(DEFAULT_POLICY_PATH));
        const themeSpec = body.customTheme ?? body.themeId ?? ir.theme;
        if (body.customTheme?.id) {
          registerCustomTheme(body.customTheme);
        }

        const factReport = factsDoc ? runFactCheck(ir, factsDoc) : null;
        const copyReport = policyDoc ? runCopyGuard(ir, policyDoc) : null;

        const compiled = await compileDeckInMemory({
          ir,
          irDir: SAMPLES_ROOT,
          factsDoc: null,
          policyDoc: null,
          themeOverride: themeSpec,
          strictPolicy: false,
          skipRasterize: true,
        });

        return sendJson(res, 200, {
          ok: true,
          html: compiled.htmlContent,
          theme: {
            id: compiled.theme.id,
            name: compiled.theme.name,
            layout: compiled.theme.layout ?? {},
          },
          factReport,
          copyReport,
          slideCount: compiled.scenes.length,
        });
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
        return sendJson(res, 200, {
          ok: true,
          stylePack,
          themes: listThemes(),
        });
      }

      if (req.method === "POST" && pathname === "/api/export") {
        const raw = await readRequestBody(req, 8 * 1024 * 1024);
        const body = JSON.parse(raw.toString("utf8") || "{}");
        const ir = body.ir;
        if (!ir || !Array.isArray(ir.slides)) {
          return sendJson(res, 400, { ok: false, error: "Request must include ir.slides array." });
        }
        const factsDoc = body.facts ?? null;
        const policyDoc = body.policy ?? (await loadDefaultPolicy(DEFAULT_POLICY_PATH));
        if (body.customTheme?.id) {
          registerCustomTheme(body.customTheme);
        }
        const themeOverride = body.customTheme ?? body.themeId ?? ir.theme;
        const resolvedTheme = resolveTheme(themeOverride);
        const requestedMode = body.exportMode === "template-master" ? "template-master" : "design-dna";
        const canInheritTemplate = resolvedTheme?.sourceMeta?.templateCompatible !== false;
        const exportMode = requestedMode === "template-master" && canInheritTemplate ? "template-master" : "design-dna";
        const templateSourcePath = canInheritTemplate
          ? (body.templateSourcePath ?? resolvedTheme?.sourceMeta?.sourcePath ?? null)
          : null;

        const compiled = await compileDeckInMemory({
          ir,
          irDir: SAMPLES_ROOT,
          factsDoc: body.skipFactGate ? null : factsDoc,
          policyDoc: body.skipCopyGate ? null : policyDoc,
          themeOverride,
          captureConsoleUrl: body.captureConsoleUrl ?? null,
          strictPolicy: body.strictPolicy !== false,
          skipRasterize: false,
          exportMode,
          templateSourcePath,
          preserveTemplateBackground: Boolean(body.preserveTemplateBackground),
        });

        const safeSlug = String(ir.meta?.title ?? "fdai-presentation")
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, "-")
          .replace(/^-|-$/g, "") || "fdai-presentation";

        res.writeHead(200, {
          "Content-Type": "application/vnd.openxmlformats-officedocument.presentationml.presentation",
          "Content-Disposition": `attachment; filename="${safeSlug}.pptx"`,
          "Content-Length": compiled.buffer.length,
          "Cache-Control": "no-store",
        });
        res.end(compiled.buffer);
        return;
      }

      // Static SPA assets
      if (req.method === "GET") {
        const rel = pathname === "/" ? "index.html" : pathname.replace(/^\/+/, "");
        const target = resolve(WEB_ROOT, rel);
        if (!target.startsWith(WEB_ROOT)) {
          return sendJson(res, 403, { ok: false, error: "Forbidden path." });
        }
        try {
          const data = await readFile(target);
          const mime = MIME_MAP[extname(target).toLowerCase()] ?? "application/octet-stream";
          res.writeHead(200, { "Content-Type": mime, "Cache-Control": "no-store" });
          res.end(data);
          return;
        } catch {
          return sendJson(res, 404, { ok: false, error: `Not found: ${pathname}` });
        }
      }

      return sendJson(res, 405, { ok: false, error: "Method not allowed." });
    } catch (err) {
      return sendJson(res, 500, { ok: false, error: err.message ?? String(err) });
    }
  });
}

async function main() {
  const portIdx = process.argv.indexOf("--port");
  const port = portIdx >= 0 ? Number(process.argv[portIdx + 1]) : Number(process.env.PPTX_STUDIO_PORT ?? 5298);
  const host = process.env.PPTX_STUDIO_HOST ?? "127.0.0.1";
  const server = createStudioServer();
  server.listen(port, host, () => {
    console.log(`FDAI PPTX Studio SPA listening on http://${host}:${port}`);
  });
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`pptx-studio server error: ${err.message}`);
    process.exitCode = 1;
  });
}
