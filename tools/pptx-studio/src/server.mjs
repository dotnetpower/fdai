/** Zero-dependency local HTTP API & SPA server for @fdai/pptx-studio. */
import http from "node:http";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { handleCaptureRoutes } from "./server/capture-routes.mjs";
import { handleCompileRoutes } from "./server/compile-routes.mjs";
import { handleAiAuthoringRoutes } from "./server/ai-authoring-routes.mjs";
import { createInfraCollabState, handleInfraCollabRoutes, initStudioPlugins } from "./server/infra-collab-routes.mjs";
import { handleQaIoRoutes } from "./server/qa-io-routes.mjs";
import { handleCopilotRoutes } from "./server/copilot-routes.mjs";
import { handleDeckOpsRoutes } from "./server/deck-ops-routes.mjs";
import { handleDeckRoutes } from "./server/deck-routes.mjs";
import { foreignRequestReason, sendJson, serveStaticFile } from "./server/http-utils.mjs";
import { handleStudioAssetsRoutes } from "./server/studio-assets-routes.mjs";
import { handleStyleRoutes } from "./server/style-routes.mjs";
import { handleVersionRoutes } from "./server/version-routes.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const WEB_ROOT = resolve(STUDIO_ROOT, "web");
const SAMPLES_ROOT = resolve(STUDIO_ROOT, "samples");

export function createStudioServer(options = {}) {
  const infra = createInfraCollabState(options);
  initStudioPlugins(infra).catch(() => {});
  const ctx = { studioRoot: STUDIO_ROOT, webRoot: WEB_ROOT, samplesRoot: SAMPLES_ROOT, infra };
  const allowedHosts = `${process.env.PPTX_STUDIO_HOST ?? ""},${process.env.PPTX_STUDIO_ALLOWED_HOSTS ?? ""}`
    .split(",")
    .map((host) => host.trim())
    .filter(Boolean);
  return http.createServer(async (req, res) => {
    try {
      const refused = foreignRequestReason(req, allowedHosts);
      if (refused) {
        sendJson(res, 403, { ok: false, error: refused });
        return;
      }
      const url = new URL(req.url ?? "/", "http://127.0.0.1");
      const pathname = url.pathname;

      if (await handleDeckRoutes(req, res, pathname, ctx)) return;
      if (await handleDeckOpsRoutes(req, res, pathname, ctx)) return;
      if (await handleCompileRoutes(req, res, pathname, ctx)) return;
      if (await handleStyleRoutes(req, res, pathname, ctx)) return;
      if (await handleStudioAssetsRoutes(req, res, pathname, ctx)) return;
      if (await handleCaptureRoutes(req, res, pathname, ctx)) return;
      if (await handleCopilotRoutes(req, res, pathname, ctx)) return;
      if (await handleAiAuthoringRoutes(req, res, pathname, ctx)) return;
      if (await handleVersionRoutes(req, res, pathname, ctx)) return;
      if (await handleQaIoRoutes(req, res, pathname, ctx)) return;
      if (await handleInfraCollabRoutes(req, res, pathname, ctx)) return;

      if (req.method === "GET") {
        // SPA client-side route fallback for unique deck URLs: /decks/:deckId
        if (/^\/decks\/[a-zA-Z0-9_-]{1,80}\/?$/.test(pathname)) {
          await serveStaticFile(res, WEB_ROOT, "/");
          return;
        }
        await serveStaticFile(res, WEB_ROOT, pathname);
        return;
      }

      sendJson(res, 405, { ok: false, error: "Method not allowed." });
    } catch (err) {
      sendJson(res, 500, { ok: false, error: err.message ?? String(err) });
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
