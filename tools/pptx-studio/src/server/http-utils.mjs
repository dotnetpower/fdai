/** Shared HTTP request/response helpers and safe static file serving. */
import { readFile } from "node:fs/promises";
import { extname, resolve, sep } from "node:path";

export const MIME_MAP = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".webp": "image/webp",
};

export function readRequestBody(req, maxBytes = 64 * 1024 * 1024) {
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

export async function readJsonBody(req, maxBytes = 8 * 1024 * 1024) {
  const raw = await readRequestBody(req, maxBytes);
  return JSON.parse(raw.toString("utf8") || "{}");
}

export function sendJson(res, statusCode, payload) {
  const body = JSON.stringify(payload);
  res.writeHead(statusCode, {
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
  });
  res.end(body);
}

export async function serveStaticFile(res, webRoot, pathname) {
  const rel = pathname === "/" ? "index.html" : pathname.replace(/^\/+/, "");
  const target = resolve(webRoot, rel);
  if (target !== webRoot && !target.startsWith(webRoot + sep)) {
    return sendJson(res, 403, { ok: false, error: "Forbidden path." });
  }
  try {
    const data = await readFile(target);
    const mime = MIME_MAP[extname(target).toLowerCase()] ?? "application/octet-stream";
    res.writeHead(200, { "Content-Type": mime, "Cache-Control": "no-store" });
    res.end(data);
  } catch {
    return sendJson(res, 404, { ok: false, error: `Not found: ${pathname}` });
  }
}
