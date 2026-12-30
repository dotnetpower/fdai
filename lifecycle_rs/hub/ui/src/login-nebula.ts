// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * Procedural, image-free, GPU-free 2D Canvas nebula backdrop for Hub sign-in screens.
 *
 * Preserves the Orion-style deep-space emission nebula aesthetic (domain-warped FBM clouds,
 * golden-amber upper core bloom, blue reflection halo, lower-left rose lobe, lower-right teal
 * plume, and crisp multi-layer starfield) while eliminating WebGL shader compilation and
 * continuous 60fps `requestAnimationFrame` GPU/CPU load:
 * - Bakes the low-frequency nebula clouds once into a compact offscreen buffer (~256x144) using
 *   zero-allocation scalar math (~10-20ms one-time work) and bilinearly upscales onto a DPR-1
 *   bounded 2D canvas, then stamps crisp stars on top.
 * - Steady-state GPU & CPU usage is ~0% (no WebGL context, no continuous rAF loop).
 * - Renders identically on GPU-less environments (VDI, RDP, software renderers, disabled WebGL).
 * - Zero inline styles (`style-src 'self'` CSP compliant).
 * - Decorative only (`aria-hidden="true"`, `pointer-events: none`).
 * - Falls back cleanly to the CSS deep-space gradient when 2D canvas is unavailable.
 */

export const AUTH_NEBULA_CLASS = "auth-nebula-backdrop";

const MAX_DISPLAY_WIDTH = 1600;
const MAX_DISPLAY_HEIGHT = 900;
const NEBULA_LONG_EDGE = 256;
const NEBULA_MIN_EDGE = 96;
const RESIZE_DEBOUNCE_MS = 150;
const STATIC_TIME_SEC = 12.0;

function fract(x: number): number {
  return x - Math.floor(x);
}

function clamp01(x: number): number {
  return x < 0 ? 0 : x > 1 ? 1 : x;
}

function smoothstep(edge0: number, edge1: number, x: number): number {
  const t = clamp01((x - edge0) / (edge1 - edge0));
  return t * t * (3 - 2 * t);
}

function mix(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

function hash21(px: number, py: number): number {
  const fx = fract(px * 123.34);
  const fy = fract(py * 456.21);
  const dot = fx * (fy + 45.32) + fy * (fx + 45.32);
  const gx = fx + dot;
  const gy = fy + dot;
  return fract(gx * gy);
}

function noise2d(px: number, py: number): number {
  const ix = Math.floor(px);
  const iy = Math.floor(py);
  const fx = px - ix;
  const fy = py - iy;
  const ux = fx * fx * (3 - 2 * fx);
  const uy = fy * fy * (3 - 2 * fy);
  const a = hash21(ix, iy);
  const b = hash21(ix + 1, iy);
  const c = hash21(ix, iy + 1);
  const d = hash21(ix + 1, iy + 1);
  return mix(mix(a, b, ux), mix(c, d, ux), uy);
}

function fbm4(px: number, py: number): number {
  let x = px;
  let y = py;
  let v = 0;
  let amp = 0.5;
  for (let i = 0; i < 4; i += 1) {
    v += amp * noise2d(x, y);
    x *= 2.02;
    y *= 2.02;
    amp *= 0.5;
  }
  return v;
}

/**
 * Generates RGBA pixel data for the low-frequency Orion-style nebula clouds in a single pass.
 * Exported for deterministic unit testing and benchmark verification.
 */
export function renderNebulaCloudPixels(
  width: number,
  height: number,
  intensity = 1.15,
): Uint8ClampedArray {
  const w = Math.max(1, Math.floor(width));
  const h = Math.max(1, Math.floor(height));
  const out = new Uint8ClampedArray(w * h * 4);

  const aspect = w / h;
  const t = STATIC_TIME_SEC * 0.011;
  const pulse = 0.96 + 0.06 * Math.sin(STATIC_TIME_SEC * 0.22);

  const coreCx = 0.5 + Math.sin(STATIC_TIME_SEC * 0.08) * 0.035;
  const coreCy = 0.79 + Math.cos(STATIC_TIME_SEC * 0.07) * 0.025;
  const loCx = 0.17 + Math.cos(STATIC_TIME_SEC * 0.06) * 0.03;
  const loCy = 0.16 + Math.sin(STATIC_TIME_SEC * 0.08) * 0.025;
  const hiCx = 0.84 - Math.sin(STATIC_TIME_SEC * 0.07) * 0.03;
  const hiCy = 0.22 + Math.cos(STATIC_TIME_SEC * 0.06) * 0.025;

  const invW = 1 / w;
  const invH = 1 / h;

  let offset = 0;
  for (let py = 0; py < h; py += 1) {
    // Match GLSL uv.y (0 at bottom, 1 at top) so core bloom sits at upper center.
    const uvY = 1 - (py + 0.5) * invH;
    const pY = (uvY - 0.5);

    for (let px = 0; px < w; px += 1) {
      const uvX = (px + 0.5) * invW;
      const pX = (uvX - 0.5) * aspect;

      const qx = fbm4(pX * 2.5 + t, pY * 2.5 - t * 0.4);
      const qy = fbm4(pX * 2.5 - t * 0.8 + 5.2, pY * 2.5 + t * 0.6);

      const rx = fbm4(pX * 2.5 + qx * 1.85 + t * 1.35, pY * 2.5 + qy * 1.85 - t * 0.55);
      const ry = fbm4(pX * 2.5 + qx * 1.85 - t * 0.75, pY * 2.5 + qy * 1.85 + t * 1.05);

      const f = fbm4(pX * 2.55 + rx * 2.05, pY * 2.55 + ry * 2.05);

      // Reuse warped channels for secondary emission bands to keep per-pixel work minimal.
      const mHa = fbm4(pX * 2.2 + rx + 3.1, pY * 2.2 + ry + t * 1.2);
      const mOiii = fbm4(pX * 2.5 + rx - 4.0, pY * 2.5 + ry - t * 0.9);
      const mDust = fbm4(pX * 1.8 + qx + 8.0, pY * 1.8 + qy + t * 0.6);
      const mMag = clamp01(0.55 * f + 0.45 * mHa);
      const mBlue = clamp01(0.6 * qy + 0.4 * mOiii);

      const coreOffX = (uvX - coreCx) * aspect * 0.55;
      const coreOffY = uvY - coreCy;
      const coreDist = Math.hypot(coreOffX, coreOffY);
      const coreWisp = 0.5 * (qx + mDust);
      const coreShape = coreDist * (0.7 + coreWisp * 0.36);
      const coreBloom = smoothstep(0.58, 0.0, coreShape);
      const coreHalo = smoothstep(0.98, 0.08, coreShape) * smoothstep(0.28, 0.85, f);

      const loOffX = (uvX - loCx) * aspect * 0.6;
      const loOffY = uvY - loCy;
      const loShape = Math.hypot(loOffX, loOffY) * (0.78 + mHa * 0.42);
      const loGlow = smoothstep(0.88, 0.05, loShape) * smoothstep(0.24, 0.8, f);

      const hiOffX = (uvX - hiCx) * aspect * 0.62;
      const hiOffY = uvY - hiCy;
      const hiShape = Math.hypot(hiOffX, hiOffY) * (0.8 + mOiii * 0.38);
      const hiGlow = smoothstep(0.82, 0.06, hiShape) * smoothstep(0.26, 0.82, f);

      // Deep-space base + emission palette
      let r = 0.012;
      let g = 0.015;
      let b = 0.036;

      const tBlue = smoothstep(0.46, 0.9, mBlue) * 0.46;
      r = mix(r, 0.02, tBlue);
      g = mix(g, 0.38, tBlue);
      b = mix(b, 0.66, tBlue);

      const tDust = smoothstep(0.48, 0.9, mDust) * 0.56;
      r = mix(r, 0.64, tDust);
      g = mix(g, 0.47, tDust);
      b = mix(b, 0.18, tDust);

      const tAmber = smoothstep(0.58, 0.94, mMag) * 0.42;
      r = mix(r, 0.76, tAmber);
      g = mix(g, 0.55, tAmber);
      b = mix(b, 0.2, tAmber);

      const tOiii = smoothstep(0.58, 0.95, mOiii) * 0.36;
      r = mix(r, 0.08, tOiii);
      g = mix(g, 0.58, tOiii);
      b = mix(b, 0.54, tOiii);

      const tHa = smoothstep(0.64, 0.96, mHa) * 0.24;
      r = mix(r, 0.54, tHa);
      g = mix(g, 0.22, tHa);
      b = mix(b, 0.18, tHa);

      const cyanBase = smoothstep(0.72, 1.0, f);
      const tCyan = cyanBase * cyanBase * 0.32;
      r = mix(r, 0.28, tCyan);
      g = mix(g, 0.74, tCyan);
      b = mix(b, 0.88, tCyan);

      const tRefl = coreHalo * 0.35;
      r = mix(r, 0.4, tRefl);
      g = mix(g, 0.62, tRefl);
      b = mix(b, 1.0, tRefl);

      const dustAdd = coreHalo * smoothstep(0.28, 0.84, mDust) * 0.48;
      r += 0.64 * dustAdd;
      g += 0.47 * dustAdd;
      b += 0.18 * dustAdd;

      const coreAdd = coreBloom * (0.42 + coreWisp * 0.22);
      r += 0.7 * coreAdd;
      g += 0.52 * coreAdd;
      b += 0.2 * coreAdd;

      const tLo = loGlow * 0.48;
      r = mix(r, 0.86, tLo);
      g = mix(g, 0.24, tLo);
      b = mix(b, 0.38, tLo);

      const hiAdd = hiGlow * 0.42;
      r += 0.08 * hiAdd;
      g += 0.58 * hiAdd;
      b += 0.54 * hiAdd;

      const gain = (0.46 + 0.72 * f) * pulse * intensity;
      const vigDist = Math.hypot(uvX - 0.5, uvY - 0.5) * 1.38;
      const vig = mix(0.58, 1.0, smoothstep(1.3, 0.32, vigDist));
      const scale = gain * vig;

      r *= scale;
      g *= scale;
      b *= scale;

      // Filmic tone-mapping + gamma curve matching the original shader
      r = Math.pow(Math.max(0, r / (r + 0.52)), 0.84);
      g = Math.pow(Math.max(0, g / (g + 0.52)), 0.84);
      b = Math.pow(Math.max(0, b / (b + 0.52)), 0.84);

      out[offset] = Math.min(255, Math.round(r * 255));
      out[offset + 1] = Math.min(255, Math.round(g * 255));
      out[offset + 2] = Math.min(255, Math.round(b * 255));
      out[offset + 3] = 255;
      offset += 4;
    }
  }

  return out;
}

function createMulberry32(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function drawStarfield(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
): void {
  const rand = createMulberry32(0x46444149);

  const drawGroup = (
    count: number,
    minRadius: number,
    maxRadius: number,
    alphaScale: number,
    haloScale: number,
    clusterCore: boolean,
  ) => {
    for (let i = 0; i < count; i += 1) {
      let x: number;
      let y: number;
      if (clusterCore) {
        // Box-Muller cluster around upper-center Orion core (0.50, 0.21)
        const u1 = Math.max(1e-4, rand());
        const u2 = rand();
        const mag = Math.sqrt(-2 * Math.log(u1));
        x = (0.5 + mag * Math.cos(6.2831853 * u2) * 0.16) * width;
        y = (0.21 + mag * Math.sin(6.2831853 * u2) * 0.12) * height;
        if (x < 0 || x > width || y < 0 || y > height) continue;
      } else {
        x = rand() * width;
        y = rand() * height;
      }

      const brightness = rand();
      const temp = rand();
      const rCol = Math.round(mix(255, 178, temp));
      const gCol = Math.round(mix(214, 220, temp));
      const bCol = Math.round(mix(163, 255, temp));
      const radius = mix(minRadius, maxRadius, brightness);
      const alpha = clamp01((0.35 + brightness * 0.65) * alphaScale);

      if (haloScale > 0 && radius >= 0.9) {
        const haloR = radius * haloScale;
        ctx.fillStyle = `rgba(${rCol},${gCol},${bCol},${(alpha * 0.22).toFixed(3)})`;
        ctx.beginPath();
        ctx.arc(x, y, haloR, 0, Math.PI * 2);
        ctx.fill();
      }

      ctx.fillStyle = `rgba(${rCol},${gCol},${bCol},${alpha.toFixed(3)})`;
      ctx.beginPath();
      ctx.arc(x, y, radius, 0, Math.PI * 2);
      ctx.fill();
    }
  };

  // 4-tier depth starfield matching far, mid, near, and Orion core cluster stars
  drawGroup(150, 0.45, 0.95, 0.68, 0, false);
  drawGroup(68, 0.85, 1.35, 0.82, 2.6, false);
  drawGroup(24, 1.15, 1.85, 0.95, 3.4, false);
  drawGroup(34, 0.85, 1.65, 0.92, 3.2, true);
}

function computeNebulaBufferSize(displayWidth: number, displayHeight: number): [number, number] {
  const aspect = Math.max(0.4, Math.min(3.0, displayWidth / Math.max(1, displayHeight)));
  if (aspect >= 1) {
    const w = NEBULA_LONG_EDGE;
    const h = Math.max(NEBULA_MIN_EDGE, Math.round(w / aspect));
    return [w, h];
  }
  const h = NEBULA_LONG_EDGE;
  const w = Math.max(NEBULA_MIN_EDGE, Math.round(h * aspect));
  return [w, h];
}

export function mountAuthNebula(doc: Document = document): () => void {
  if (typeof doc === "undefined" || !doc.body || typeof doc.createElement !== "function") {
    return () => undefined;
  }

  doc.querySelector(`.${AUTH_NEBULA_CLASS}`)?.remove();

  const wrapper = doc.createElement("div");
  wrapper.className = AUTH_NEBULA_CLASS;
  wrapper.setAttribute("aria-hidden", "true");

  const canvas = doc.createElement("canvas");
  canvas.className = "auth-nebula-canvas";
  canvas.setAttribute("aria-hidden", "true");

  const vignette = doc.createElement("div");
  vignette.className = "auth-nebula-vignette";
  vignette.setAttribute("aria-hidden", "true");

  wrapper.append(canvas, vignette);
  doc.body.appendChild(wrapper);

  let disposed = false;
  let resizeTimer: ReturnType<typeof setTimeout> | null = null;
  let onResize: (() => void) | null = null;
  let cachedCloudCanvas: HTMLCanvasElement | null = null;
  let cachedAspect = 0;

  let ctx: CanvasRenderingContext2D | null = null;
  try {
    ctx = canvas.getContext("2d", { alpha: false });
  } catch {
    ctx = null;
  }

  const cleanup = () => {
    if (disposed) return;
    disposed = true;
    if (resizeTimer !== null) {
      clearTimeout(resizeTimer);
      resizeTimer = null;
    }
    if (typeof window !== "undefined" && onResize) {
      window.removeEventListener("resize", onResize);
      onResize = null;
    }
    cachedCloudCanvas = null;
    ctx = null;
    wrapper.remove();
  };

  if (!ctx || typeof ctx.createImageData !== "function" || typeof ctx.drawImage !== "function") {
    return cleanup;
  }

  const ensureCloudTexture = (displayW: number, displayH: number): HTMLCanvasElement | null => {
    const aspect = displayW / Math.max(1, displayH);
    if (
      cachedCloudCanvas &&
      cachedAspect > 0 &&
      Math.abs(aspect - cachedAspect) / cachedAspect < 0.3
    ) {
      return cachedCloudCanvas;
    }
    const [bufW, bufH] = computeNebulaBufferSize(displayW, displayH);
    const offscreen = doc.createElement("canvas");
    offscreen.width = bufW;
    offscreen.height = bufH;
    const offCtx = offscreen.getContext("2d");
    if (!offCtx || typeof offCtx.createImageData !== "function") {
      return null;
    }
    const pixels = renderNebulaCloudPixels(bufW, bufH, 1.15);
    const imgData = offCtx.createImageData(bufW, bufH);
    imgData.data.set(pixels);
    offCtx.putImageData(imgData, 0, 0);
    cachedCloudCanvas = offscreen;
    cachedAspect = aspect;
    return offscreen;
  };

  const renderOnce = () => {
    if (!ctx || disposed) return;
    const rawW = canvas.clientWidth || (typeof window !== "undefined" ? window.innerWidth : 1280);
    const rawH = canvas.clientHeight || (typeof window !== "undefined" ? window.innerHeight : 720);
    const scale = Math.min(1, MAX_DISPLAY_WIDTH / Math.max(1, rawW), MAX_DISPLAY_HEIGHT / Math.max(1, rawH));
    const displayW = Math.max(1, Math.round(rawW * scale));
    const displayH = Math.max(1, Math.round(rawH * scale));

    if (canvas.width !== displayW || canvas.height !== displayH) {
      canvas.width = displayW;
      canvas.height = displayH;
    }

    const cloud = ensureCloudTexture(displayW, displayH);
    if (cloud) {
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(cloud, 0, 0, displayW, displayH);
    } else {
      ctx.fillStyle = "#050712";
      ctx.fillRect(0, 0, displayW, displayH);
    }

    drawStarfield(ctx, displayW, displayH);
  };

  onResize = () => {
    if (disposed) return;
    if (resizeTimer !== null) {
      clearTimeout(resizeTimer);
    }
    resizeTimer = setTimeout(() => {
      resizeTimer = null;
      renderOnce();
    }, RESIZE_DEBOUNCE_MS);
  };

  if (typeof window !== "undefined") {
    window.addEventListener("resize", onResize, { passive: true });
  }

  renderOnce();
  return cleanup;
}
