/** REST API routes for Phase 5 QA gates, I/O exporters/importers, and offline bundle (Items 93-107). */
import {
  buildHandoutPrintHtml,
  buildOfflineHtmlBundle,
  buildSlideExportZip,
  exportIrToMarkdown,
  importMarkdownToIr,
  importPptxToSlideIr,
  resolveLiveDataBindings,
} from "../io/exporters-importers.mjs";
import { exportDeckToPdfBuffer, exportDeckToPngZipBuffer } from "../io/pdf-png-exporter.mjs";
import {
  analyzeDeckDesignIntelligence,
  autoPolishDeckIr,
} from "../qa/design-intelligence.mjs";
import {
  auditAccessibilityAndReadability,
  auditFactsFreshness,
  autoFitScene,
  detectLayoutDefects,
  lintDeckConsistency,
} from "../qa/quality-gates.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

export async function handleQaIoRoutes(req, res, pathname) {
  if (req.method === "POST" && pathname === "/api/qa/audit-scene") {
    const body = await readJsonBody(req);
    sendJson(res, 200, {
      ok: true,
      layoutDefects: detectLayoutDefects(body.scene ?? {}, { aspectRatio: body.aspectRatio }),
      accessibility: auditAccessibilityAndReadability(body.scene ?? {}, body.bgHex ?? "FFFFFF"),
    });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/qa/lint-deck") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ...lintDeckConsistency(body.scenes ?? []) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/qa/facts-freshness") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ...auditFactsFreshness(body.facts ?? {}, body.maxAgeDays ?? 30) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/io/import-pptx") {
    const body = await readJsonBody(req);
    const buf = Buffer.from(String(body.base64 ?? ""), "base64");
    sendJson(res, 200, { ok: true, ir: importPptxToSlideIr(buf, body.title ?? "Imported Deck") });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/io/export-markdown") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, markdown: exportIrToMarkdown(body.ir ?? {}, body.format ?? "marp") });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/io/import-markdown") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ir: importMarkdownToIr(body.markdown ?? "", body.title ?? "Markdown Deck") });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/io/resolve-bindings") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ...resolveLiveDataBindings(body.ir ?? {}, body.data ?? {}) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/io/handout-html") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, html: buildHandoutPrintHtml(body.ir ?? {}, body) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/qa/auto-fit") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, scene: autoFitScene(body.scene ?? {}, { aspectRatio: body.aspectRatio, minFontPt: body.minFontPt }) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/qa/design-intelligence") {
    const body = await readJsonBody(req, 12 * 1024 * 1024);
    const report = analyzeDeckDesignIntelligence(body.ir ?? {}, {
      themeId: body.themeId,
      aspectRatio: body.aspectRatio,
      facts: body.facts,
    });
    sendJson(res, 200, { ok: true, report });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/qa/auto-polish") {
    const body = await readJsonBody(req, 12 * 1024 * 1024);
    const result = autoPolishDeckIr(body.ir ?? {}, {
      themeId: body.themeId,
      aspectRatio: body.aspectRatio,
      facts: body.facts,
    });
    sendJson(res, 200, { ok: true, ...result });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/io/export-zip") {
    const body = await readJsonBody(req, 8 * 1024 * 1024);
    const zipBuf = buildSlideExportZip(body.ir ?? {}, { resolution: body.resolution ?? "1080p", aspectRatio: body.aspectRatio });
    res.writeHead(200, {
      "Content-Type": "application/zip",
      "Content-Disposition": "attachment; filename=\"slides-export.zip\"",
      "Content-Length": zipBuf.length,
      "Cache-Control": "no-store",
    });
    res.end(zipBuf);
    return true;
  }
  if (req.method === "POST" && pathname === "/api/io/offline-bundle") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, html: buildOfflineHtmlBundle(body.ir ?? {}) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/export/pdf") {
    const body = await readJsonBody(req, 12 * 1024 * 1024);
    const out = await exportDeckToPdfBuffer(body.ir ?? {}, {
      themeId: body.themeId,
      aspectRatio: body.aspectRatio,
    });
    res.writeHead(200, {
      "Content-Type": "application/pdf",
      "Content-Disposition": "attachment; filename=\"presentation.pdf\"",
      "Content-Length": out.buffer.length,
      "X-Slides-Count": String(out.slides),
      "Cache-Control": "no-store",
    });
    res.end(out.buffer);
    return true;
  }
  if (req.method === "POST" && pathname === "/api/export/png-zip") {
    const body = await readJsonBody(req, 12 * 1024 * 1024);
    const out = await exportDeckToPngZipBuffer(body.ir ?? {}, {
      themeId: body.themeId,
      aspectRatio: body.aspectRatio,
      resolution: body.resolution === "4k" ? "4k" : "1080p",
    });
    res.writeHead(200, {
      "Content-Type": "application/zip",
      "Content-Disposition": "attachment; filename=\"slides-png-export.zip\"",
      "Content-Length": out.buffer.length,
      "X-Slides-Count": String(out.slides),
      "Cache-Control": "no-store",
    });
    res.end(out.buffer);
    return true;
  }
  return false;
}
