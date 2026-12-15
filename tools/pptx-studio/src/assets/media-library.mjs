/** Media Asset Library with SHA-256 deduplication, screenshot annotations, and live capture target collector (Items 69-71). */
import { createHash } from "node:crypto";
import { mkdir, readFile, readdir, unlink, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const DEFAULT_MEDIA_DIR = resolve(homedir(), ".fdai", "pptx-studio", "media");

export function computeSha256Hex(buffer) {
  return createHash("sha256").update(buffer).digest("hex");
}

export async function saveMediaAsset(buffer, meta = {}, dir = DEFAULT_MEDIA_DIR) {
  await mkdir(dir, { recursive: true });
  const hash = computeSha256Hex(buffer);
  const ext = String(meta.ext ?? "png").toLowerCase().replace(/[^a-z0-9]/g, "") || "png";
  const fileName = `${hash.slice(0, 16)}.${ext}`;
  const filePath = join(dir, fileName);
  const metaPath = join(dir, `${hash.slice(0, 16)}.meta.json`);

  let deduplicated = false;
  try {
    await readFile(metaPath, "utf8");
    deduplicated = true;
  } catch {
    await writeFile(filePath, buffer);
    await writeFile(metaPath, JSON.stringify({
      id: hash.slice(0, 16),
      sha256: hash,
      ext,
      fileName,
      name: meta.name ?? fileName,
      bytes: buffer.length,
      createdAt: new Date().toISOString(),
    }, null, 2));
  }
  return { id: hash.slice(0, 16), sha256: hash, fileName, filePath, ext, bytes: buffer.length, deduplicated };
}

export async function listMediaAssets(dir = DEFAULT_MEDIA_DIR) {
  try {
    const files = await readdir(dir);
    const items = [];
    for (const f of files) {
      if (!f.endsWith(".meta.json")) continue;
      try {
        const parsed = JSON.parse(await readFile(join(dir, f), "utf8"));
        items.push(parsed);
      } catch { /* skip corrupt metadata */ }
    }
    return items.sort((a, b) => String(b.createdAt ?? "").localeCompare(String(a.createdAt ?? "")));
  } catch {
    return [];
  }
}

export async function deleteMediaAsset(id, dir = DEFAULT_MEDIA_DIR) {
  const safe = String(id ?? "").replace(/[^a-f0-9]/gi, "");
  if (!safe) return false;
  try {
    const meta = JSON.parse(await readFile(join(dir, `${safe}.meta.json`), "utf8"));
    await unlink(join(dir, `${safe}.meta.json`)).catch(() => {});
    if (meta.fileName) await unlink(join(dir, meta.fileName)).catch(() => {});
    return true;
  } catch {
    return false;
  }
}

export function buildScreenshotAnnotations(annotations = []) {
  const circled = ["①", "②", "③", "④", "⑤", "⑥", "⑦", "⑧", "⑨"];
  const prims = [];
  annotations.forEach((ann, idx) => {
    const x = Number(ann.x ?? 1);
    const y = Number(ann.y ?? 2);
    const w = Number(ann.w ?? 1.5);
    const h = Number(ann.h ?? 0.8);
    if (ann.type === "callout") {
      prims.push({
        kind: "shape",
        name: `Annotation Callout ${idx + 1}`,
        geom: "ellipse",
        x, y, w: 0.36, h: 0.36,
        fill: ann.color ?? "2563EB",
        border: { color: "FFFFFF", widthPt: 1.5 },
        text: { runs: [{ text: circled[idx] ?? String(idx + 1), bold: true, sizePt: 12, color: "FFFFFF" }], align: "center", valign: "middle" },
      });
    } else if (ann.type === "highlight-box") {
      prims.push({
        kind: "shape",
        name: `Annotation Highlight ${idx + 1}`,
        geom: "roundRect",
        cornerRadius: 6000,
        x, y, w, h,
        fill: { color: ann.color ?? "EF4444", alpha: 0.1 },
        border: { color: ann.color ?? "EF4444", widthPt: 2.0 },
      });
    } else if (ann.type === "blur") {
      prims.push({
        kind: "shape",
        name: `Annotation Blur ${idx + 1}`,
        geom: "roundRect",
        cornerRadius: 4000,
        x, y, w, h,
        fill: { color: "0F172A", alpha: 0.92 },
        border: "none",
        text: { runs: [{ text: "REDACTED", bold: true, sizePt: 8.5, color: "94A3B8" }], align: "center", valign: "middle" },
      });
    } else if (ann.type === "magnifier") {
      const size = Math.max(w, h, 1.2);
      prims.push({
        kind: "shape",
        name: `Annotation Magnifier ${idx + 1}`,
        geom: "ellipse",
        x, y, w: size, h: size,
        fill: { color: "FFFFFF", alpha: 0.12 },
        border: { color: ann.color ?? "2563EB", widthPt: 2.5 },
      });
    }
  });
  return prims;
}

export function collectLiveCaptureTargets(ir) {
  const targets = [];
  (ir?.slides ?? []).forEach((slide, idx) => {
    if (slide?.captureUrl || slide?.liveCapture?.url) {
      targets.push({
        slideIndex: idx,
        slideId: slide.id ?? `slide-${idx + 1}`,
        url: slide.captureUrl ?? slide.liveCapture.url,
        selector: slide.captureSelector ?? slide.liveCapture?.selector ?? null,
        imageKey: slide.screenshotKey ?? slide.imageKey ?? `capture-s${idx + 1}`,
      });
    }
  });
  return targets;
}
