/** Official Azure, Kubernetes, and brand SVG icon registry for native PPTX diagram primitives. */
import { existsSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ASSETS_ROOT = resolve(
  dirname(fileURLToPath(import.meta.url)),
  "../../../architecture-diagrams/assets",
);

const SAFE_ICON_NAME_RE = /^[a-z0-9-]+$/;

const PACK_DIRS = {
  azure: resolve(ASSETS_ROOT, "azure"),
  k8s: resolve(ASSETS_ROOT, "kubernetes"),
  kubernetes: resolve(ASSETS_ROOT, "kubernetes"),
  brand: resolve(ASSETS_ROOT, "brands"),
  brands: resolve(ASSETS_ROOT, "brands"),
};

/**
 * Parse an icon reference such as "azure:postgresql", "k8s:deploy", "brand:github", or bare "postgresql".
 */
export function parseIconRef(iconRef) {
  const raw = String(iconRef ?? "").trim().toLowerCase();
  if (!raw) return null;
  const colonIdx = raw.indexOf(":");
  if (colonIdx > 0) {
    const pack = raw.slice(0, colonIdx);
    const id = raw.slice(colonIdx + 1);
    if (!PACK_DIRS[pack] || !SAFE_ICON_NAME_RE.test(id)) return null;
    const normPack = pack === "kubernetes" ? "k8s" : pack === "brands" ? "brand" : pack;
    return { pack: normPack, id, normalized: `${normPack}:${id}` };
  }
  if (!SAFE_ICON_NAME_RE.test(raw)) return null;
  for (const pack of ["azure", "k8s", "brand"]) {
    const candidate = resolve(PACK_DIRS[pack], `${raw}.svg`);
    if (existsSync(candidate)) {
      return { pack, id: raw, normalized: `${pack}:${raw}` };
    }
  }
  return null;
}

export function resolveOfficialIconPath(iconRef) {
  const parsed = parseIconRef(iconRef);
  if (!parsed) return null;
  const absPath = resolve(PACK_DIRS[parsed.pack], `${parsed.id}.svg`);
  return existsSync(absPath) ? absPath : null;
}

export function iconSvgKey(iconRef) {
  const parsed = parseIconRef(iconRef);
  if (!parsed) return null;
  return `icon-svg-${parsed.pack}-${parsed.id}`;
}

export function iconPngKey(iconRef) {
  const parsed = parseIconRef(iconRef);
  if (!parsed) return null;
  return `icon-png-${parsed.pack}-${parsed.id}`;
}

/**
 * Build a native vector icon primitive (<p:pic> with svgBlip + PNG fallback) referencing an official SVG asset.
 */
export function makeIconPrimitive({ name, iconRef, x, y, w, h, alt, animate }) {
  const parsed = parseIconRef(iconRef);
  if (!parsed) return null;
  const prim = {
    kind: "svg",
    name: name ?? `Icon ${parsed.normalized}`,
    iconRef: parsed.normalized,
    svgKey: `icon-svg-${parsed.pack}-${parsed.id}`,
    pngKey: `icon-png-${parsed.pack}-${parsed.id}`,
    x: Number(x.toFixed(3)),
    y: Number(y.toFixed(3)),
    w: Number(w.toFixed(3)),
    h: Number(h.toFixed(3)),
    fit: "contain",
    alt: alt ?? parsed.id,
  };
  if (animate) prim.animate = animate;
  return prim;
}

/**
 * Walk rendered scenes and collect unique official icon assets referenced via `prim.iconRef`.
 */
export function collectIconRefsFromScenes(scenes) {
  const seen = new Map();
  const walk = (list) => {
    for (const p of list ?? []) {
      if (!p || typeof p !== "object") continue;
      if (p.iconRef && !seen.has(p.iconRef)) {
        const absPath = resolveOfficialIconPath(p.iconRef);
        const svgKey = p.svgKey ?? iconSvgKey(p.iconRef);
        const pngKey = p.pngKey ?? iconPngKey(p.iconRef);
        if (absPath && svgKey && pngKey) {
          seen.set(p.iconRef, { iconRef: p.iconRef, absPath, svgKey, pngKey });
        }
      }
      if (p.kind === "group" && Array.isArray(p.children)) {
        walk(p.children);
      }
    }
  };
  for (const scene of scenes ?? []) {
    walk(scene.primitives);
  }
  return Array.from(seen.values());
}
