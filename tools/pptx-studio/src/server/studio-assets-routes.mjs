/** Studio REST API routes for icons, architecture presets, diagram DSL, media library, QR/math, and Brand Kit themes (Phase 2). */
import { convertDiagramDslToPrimitives } from "../assets/diagram-dsl.mjs";
import { ARCHITECTURE_PRESETS, buildArchitecturePresetPrimitives, searchIcons } from "../assets/icon-packs.mjs";
import { collectLiveCaptureTargets, deleteMediaAsset, listMediaAssets, saveMediaAsset } from "../assets/media-library.mjs";
import { buildOmmlXml, renderMathSvg, renderQrSvg } from "../assets/qr-and-math.mjs";
import { buildCustomBrandTheme, toggleThemeLightDark } from "../themes-extended.mjs";
import { registerCustomTheme, resolveTheme } from "../themes.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

export async function handleStudioAssetsRoutes(req, res, pathname) {
  if (req.method === "GET" && pathname === "/api/icons") {
    const url = new URL(req.url ?? "/api/icons", "http://127.0.0.1");
    const q = url.searchParams.get("q") ?? "";
    const pack = url.searchParams.get("pack") ?? "all";
    sendJson(res, 200, { ok: true, items: searchIcons(q, pack) });
    return true;
  }

  if (req.method === "GET" && pathname === "/api/architecture-presets") {
    sendJson(res, 200, {
      ok: true,
      presets: Object.values(ARCHITECTURE_PRESETS).map((p) => ({ id: p.id, name: p.name, nodeCount: p.nodes.length })),
    });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/architecture-presets/build") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, primitives: buildArchitecturePresetPrimitives(body.presetId) });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/diagram-dsl/convert") {
    const body = await readJsonBody(req);
    const result = convertDiagramDslToPrimitives(body.source ?? "", { format: body.format ?? "auto" });
    sendJson(res, 200, { ok: true, ...result });
    return true;
  }

  if (req.method === "GET" && pathname === "/api/media-library") {
    sendJson(res, 200, { ok: true, items: await listMediaAssets() });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/media-library") {
    const body = await readJsonBody(req);
    const buf = Buffer.from(String(body.base64 ?? ""), "base64");
    const saved = await saveMediaAsset(buf, { name: body.name, ext: body.ext ?? "png" });
    sendJson(res, 200, { ok: true, item: saved });
    return true;
  }

  if (req.method === "DELETE" && pathname.startsWith("/api/media-library/")) {
    const id = pathname.slice("/api/media-library/".length);
    const deleted = await deleteMediaAsset(id);
    sendJson(res, 200, { ok: deleted });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/qr") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, svg: renderQrSvg(body.payload ?? "", body) });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/math") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, svg: renderMathSvg(body.latex ?? "", body), omml: buildOmmlXml(body.latex ?? "") });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/brand-kit/themes") {
    const body = await readJsonBody(req);
    const base = resolveTheme(body.baseThemeId ?? "copilot-luminous");
    let built = buildCustomBrandTheme(base, body.overrides ?? {});
    if (body.mode === "dark" || body.mode === "light") {
      built = toggleThemeLightDark(built, body.mode);
    }
    if (body.register !== false && built.id) {
      registerCustomTheme(built);
    }
    sendJson(res, 200, { ok: true, theme: built });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/capture/refresh-targets") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, targets: collectLiveCaptureTargets(body.ir ?? {}) });
    return true;
  }

  return false;
}
