/** Shared HTTP request/response helpers and safe static file serving. */
import { readFile } from "node:fs/promises";
import net from "node:net";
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

/**
 * This server has no login and can read local files the user names, so other websites must not reach it.
 * - A Host header naming an unknown domain means DNS rebinding; IP literals cannot be rebound.
 * - An Origin or Sec-Fetch-Site from elsewhere means another site's page sent the request.
 * @param {import("node:http").IncomingMessage} req
 * @param {Iterable<string>} [allowedHosts] extra host names the operator configured
 * @returns {string | null} why the request is refused, or null
 */
export function foreignRequestReason(req, allowedHosts = []) {
  let host;
  try {
    host = new URL(`http://${req.headers.host ?? ""}`);
  } catch {
    return "Host header is missing or invalid.";
  }
  const name = host.hostname.replace(/^\[|\]$/g, "").toLowerCase();
  const known = name === "localhost" || net.isIP(name) !== 0 || [...allowedHosts].some((h) => h.toLowerCase() === name);
  if (!known) return "Host is not allowed. Set PPTX_STUDIO_ALLOWED_HOSTS to permit it.";

  const origin = req.headers.origin;
  if (origin !== undefined) {
    let originUrl = null;
    try {
      originUrl = new URL(origin);
    } catch {
      // "null" and malformed origins are never this page.
    }
    // Compare against the Host parsed with the same scheme, so default ports match behind a TLS proxy.
    if (!originUrl || originUrl.host !== new URL(`${originUrl.protocol}//${req.headers.host}`).host) {
      return "Cross-origin requests are not allowed.";
    }
  }
  const site = req.headers["sec-fetch-site"];
  const isPage = req.method === "GET" && !String(req.url ?? "").startsWith("/api/");
  if (site && site !== "same-origin" && site !== "none" && !isPage) return "Cross-site requests are not allowed.";
  return null;
}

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
