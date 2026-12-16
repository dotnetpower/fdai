/**
 * Procedural, image-free WebGL nebula backdrop for Hub sign-in screens.
 *
 * Ported directly from the FDAI landing site's `site/src/components/NebulaBackground.astro`
 * fragment shader (domain-warped 6-octave FBM emission clouds, Orion-style core bloom,
 * lower-left rose lobe, and four softly twinkling star layers), enhanced with smooth
 * pointer parallax and gentle cosmic drift for the sign-in surface.
 *
 * Invariants:
 * - Zero inline styles (`style-src 'self'` CSP compliant).
 * - Decorative only (`aria-hidden="true"`, `pointer-events: none`).
 * - No WebGL -> canvas stays transparent and CSS deep-space nebula fallback shows through.
 * - `prefers-reduced-motion: reduce` -> renders one crisp static frame with no rAF loop.
 * - `dispose()` tears down rAF, listeners, WebGL context, and DOM immediately on sign-in.
 */

export const AUTH_NEBULA_CLASS = "auth-nebula-backdrop";

const VERT = `
  attribute vec2 a;
  void main() { gl_Position = vec4(a, 0.0, 1.0); }
`;

const FRAG = `
  precision highp float;
  uniform vec2  u_res;
  uniform float u_time;
  uniform float u_intensity;
  uniform vec2  u_pointer;

  float hash(vec2 p){
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
  }
  vec2 hash2(vec2 p){
    return fract(sin(vec2(dot(p, vec2(127.1, 311.7)),
                          dot(p, vec2(269.5, 183.3)))) * 43758.5453);
  }
  float noise(vec2 p){
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = hash(i);
    float b = hash(i + vec2(1.0, 0.0));
    float c = hash(i + vec2(0.0, 1.0));
    float d = hash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
  }
  float fbm(vec2 p){
    float v = 0.0;
    float amp = 0.5;
    for (int i = 0; i < 6; i++){
      v += amp * noise(p);
      p *= 2.02;
      amp *= 0.5;
    }
    return v;
  }

  vec3 starLayer(vec2 uv, float scale, float density, float seed, float twMul){
    vec2 g  = uv * scale + seed;
    vec2 id = floor(g);
    vec2 f  = fract(g);
    vec3 acc = vec3(0.0);
    for (int y = -1; y <= 1; y++){
      for (int x = -1; x <= 1; x++){
        vec2 o   = vec2(float(x), float(y));
        vec2 cid = id + o;
        float present = hash(cid + seed * 3.7);
        if (present > 1.0 - density){
          vec2 pos   = hash2(cid + 1.3);
          float b    = hash(cid + 2.1);
          float ph   = hash(cid + 3.4) * 6.2831;
          float sp   = (0.12 + hash(cid + 4.7) * 0.72) * twMul;
          float temp = hash(cid + 5.9);
          float tw   = 0.52 + 0.48 * sin(u_time * sp + ph);
          vec2 d     = f - (o + pos);
          float dist = length(d);
          float core = smoothstep(0.062 * (0.5 + b), 0.0, dist);
          float halo = smoothstep(0.24 * (0.4 + b), 0.0, dist) * 0.28;
          vec3 warm  = vec3(1.0, 0.84, 0.64);
          vec3 cool  = vec3(0.70, 0.86, 1.0);
          vec3 sc    = mix(warm, cool, temp);
          acc += (core + halo) * tw * (0.38 + b) * sc;
        }
      }
    }
    return acc;
  }

  void main(){
    vec2 uv = gl_FragCoord.xy / u_res.xy;
    vec2 p  = (gl_FragCoord.xy - 0.5 * u_res.xy) / u_res.y;
    p += u_pointer * 0.055;

    float t = u_time * 0.011;
    float pulse = 0.96 + 0.06 * sin(u_time * 0.22);

    vec2 q = vec2(fbm(p * 2.5 + vec2(t, -t * 0.4)),
                  fbm(p * 2.5 + vec2(-t * 0.8 + 5.2, t * 0.6)));
    vec2 r = vec2(fbm(p * 2.5 + q * 1.85 + vec2(t * 1.35, -t * 0.55)),
                  fbm(p * 2.5 + q * 1.85 + vec2(-t * 0.75, t * 1.05)));
    float f = fbm(p * 2.55 + r * 2.05);

    float mHa   = fbm(p * 2.2 + r + vec2( 3.1,  t * 1.2));
    float mOiii = fbm(p * 2.5 + r + vec2(-4.0, -t * 0.9));
    float mDust = fbm(p * 1.8 + q + vec2( 8.0,  t * 0.6));
    float mMag  = fbm(p * 2.7 + r + vec2(-1.5,  t * 1.3));
    float mBlue = fbm(p * 2.3 + q + vec2( 5.5, -t * 1.1));

    // Orion-nebula core (upper frame) with gentle organic drift
    vec2  coreCentre = vec2(0.50 + sin(u_time * 0.08) * 0.035, 0.79 + cos(u_time * 0.07) * 0.025)
                     + u_pointer * 0.03;
    float coreAspect = u_res.x / u_res.y;
    vec2  coreOff    = (uv - coreCentre) * vec2(coreAspect * 0.55, 1.0);
    float coreDist   = length(coreOff);
    float coreWisp   = fbm(p * 1.45 + vec2(t * 0.5, -t * 0.35));
    float coreShape  = coreDist * (0.70 + coreWisp * 0.36);
    float coreBloom  = smoothstep(0.58, 0.0, coreShape);
    float coreHalo   = smoothstep(0.98, 0.08, coreShape)
                     * smoothstep(0.28, 0.85, f);

    // Lower-left rose lobe
    vec2  loCentre = vec2(0.17 + cos(u_time * 0.06) * 0.03, 0.16 + sin(u_time * 0.08) * 0.025)
                   - u_pointer * 0.025;
    vec2  loOff    = (uv - loCentre) * vec2(coreAspect * 0.60, 1.0);
    float loWisp   = fbm(p * 1.6 + vec2(-t * 0.35, t * 0.5));
    float loShape  = length(loOff) * (0.78 + loWisp * 0.42);
    float loGlow   = smoothstep(0.88, 0.05, loShape)
                   * smoothstep(0.24, 0.80, f);

    // Lower-right teal/cyan ionized plume for balanced dynamism
    vec2  hiCentre = vec2(0.84 - sin(u_time * 0.07) * 0.03, 0.22 + cos(u_time * 0.06) * 0.025)
                   + u_pointer * 0.02;
    vec2  hiOff    = (uv - hiCentre) * vec2(coreAspect * 0.62, 1.0);
    float hiWisp   = fbm(p * 1.7 + vec2(t * 0.4, t * 0.3));
    float hiShape  = length(hiOff) * (0.80 + hiWisp * 0.38);
    float hiGlow   = smoothstep(0.82, 0.06, hiShape)
                   * smoothstep(0.26, 0.82, f);

    vec3 space      = vec3(0.012, 0.015, 0.036);
    vec3 hAlpha     = vec3(0.54, 0.22, 0.18);
    vec3 oIII       = vec3(0.08, 0.58, 0.54);
    vec3 dust       = vec3(0.64, 0.47, 0.18);
    vec3 amber      = vec3(0.76, 0.55, 0.20);
    vec3 azure      = vec3(0.02, 0.38, 0.66);
    vec3 cyan       = vec3(0.28, 0.74, 0.88);
    vec3 coreCol    = vec3(0.70, 0.52, 0.20);
    vec3 reflectCol = vec3(0.40, 0.62, 1.00);
    vec3 loCol      = vec3(0.86, 0.24, 0.38);

    vec3 col = space;
    col = mix(col, azure,  smoothstep(0.46, 0.90, mBlue) * 0.46);
    col = mix(col, dust,   smoothstep(0.48, 0.90, mDust) * 0.56);
    col = mix(col, amber,  smoothstep(0.58, 0.94, mMag)  * 0.42);
    col = mix(col, oIII,   smoothstep(0.58, 0.95, mOiii) * 0.36);
    col = mix(col, hAlpha, smoothstep(0.64, 0.96, mHa)   * 0.24);
    col = mix(col, cyan,   pow(smoothstep(0.72, 1.0, f), 2.0) * 0.32);

    col = mix(col, reflectCol, coreHalo * 0.35);
    col += dust * coreHalo * smoothstep(0.28, 0.84, mDust) * 0.48;
    col += coreCol * coreBloom * (0.42 + coreWisp * 0.22);
    col = mix(col, loCol, loGlow * 0.48);
    col += oIII * hiGlow * 0.42;

    col *= (0.46 + 0.72 * f) * pulse;
    col *= u_intensity;

    // 4-layer twinkling starfield with subtle foreground parallax
    float aspect = u_res.x / u_res.y;
    vec2 starFar  = (uv + u_pointer * 0.010) * vec2(aspect, 1.0);
    vec2 starMid  = (uv + u_pointer * 0.020) * vec2(aspect, 1.0);
    vec2 starNear = (uv + u_pointer * 0.032) * vec2(aspect, 1.0);
    col += starLayer(starFar,  120.0, 0.11, 11.0, 5.5);
    col += starLayer(starMid,   70.0, 0.08, 47.0, 1.2);
    col += starLayer(starNear,  38.0, 0.055, 91.0, 0.75) * 1.45;
    vec3 coreStars = starLayer(starMid, 22.0, 0.14, 137.0, 0.40);
    col += coreStars * smoothstep(0.75, 0.05, coreShape) * 1.65;

    float vig = smoothstep(1.30, 0.32, length(uv - 0.5) * 1.38);
    col *= mix(0.58, 1.0, vig);

    col = col / (col + 0.52);
    col = pow(col, vec3(0.84));

    gl_FragColor = vec4(col, 1.0);
  }
`;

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

  let rafId = 0;
  let disposed = false;
  let gl: WebGLRenderingContext | null = null;
  let onResize: (() => void) | null = null;
  let onPointerMove: ((event: PointerEvent) => void) | null = null;
  let onPointerLeave: (() => void) | null = null;

  try {
    gl = canvas.getContext("webgl", {
      antialias: false,
      alpha: true,
      powerPreference: "low-power",
    });
  } catch {
    gl = null;
  }

  const cleanup = () => {
    if (disposed) return;
    disposed = true;
    if (rafId && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(rafId);
    }
    if (typeof window !== "undefined") {
      if (onResize) window.removeEventListener("resize", onResize);
      if (onPointerMove) window.removeEventListener("pointermove", onPointerMove);
      if (onPointerLeave) window.removeEventListener("pointerleave", onPointerLeave);
    }
    if (gl) {
      try {
        gl.getExtension("WEBGL_lose_context")?.loseContext();
      } catch {
        // Ignore context loss errors on teardown
      }
      gl = null;
    }
    wrapper.remove();
  };

  if (!gl) {
    return cleanup;
  }

  const compile = (type: number, src: string): WebGLShader | null => {
    if (!gl) return null;
    const shader = gl.createShader(type);
    if (!shader) return null;
    gl.shaderSource(shader, src);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
      gl.deleteShader(shader);
      return null;
    }
    return shader;
  };

  const vs = compile(gl.VERTEX_SHADER, VERT);
  const fs = compile(gl.FRAGMENT_SHADER, FRAG);
  const prog = vs && fs ? gl.createProgram() : null;
  if (!vs || !fs || !prog) {
    return cleanup;
  }

  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    return cleanup;
  }
  gl.useProgram(prog);

  const buf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const loc = gl.getAttribLocation(prog, "a");
  gl.enableVertexAttribArray(loc);
  gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);

  const uRes = gl.getUniformLocation(prog, "u_res");
  const uTime = gl.getUniformLocation(prog, "u_time");
  const uIntensity = gl.getUniformLocation(prog, "u_intensity");
  const uPointer = gl.getUniformLocation(prog, "u_pointer");

  const resize = () => {
    if (!gl || disposed) return;
    const dpr = Math.min(typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1, 2);
    const w = canvas.clientWidth || (typeof window !== "undefined" ? window.innerWidth : 1280);
    const h = canvas.clientHeight || (typeof window !== "undefined" ? window.innerHeight : 720);
    canvas.width = Math.max(1, Math.floor(w * dpr));
    canvas.height = Math.max(1, Math.floor(h * dpr));
    gl.viewport(0, 0, canvas.width, canvas.height);
  };

  let targetX = 0;
  let targetY = 0;
  let curX = 0;
  let curY = 0;

  onResize = resize;
  onPointerMove = (event: PointerEvent) => {
    if (typeof window === "undefined" || window.innerWidth <= 0 || window.innerHeight <= 0) return;
    targetX = (event.clientX / window.innerWidth - 0.5) * 2;
    targetY = -(event.clientY / window.innerHeight - 0.5) * 2;
  };
  onPointerLeave = () => {
    targetX = 0;
    targetY = 0;
  };

  if (typeof window !== "undefined") {
    window.addEventListener("resize", onResize, { passive: true });
    window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("pointerleave", onPointerLeave, { passive: true });
  }

  resize();

  const draw = (timeSeconds: number) => {
    if (!gl || disposed) return;
    gl.uniform2f(uRes, canvas.width, canvas.height);
    gl.uniform1f(uTime, timeSeconds);
    gl.uniform1f(uIntensity, 1.15);
    gl.uniform2f(uPointer, curX, curY);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };

  const reduceMotion =
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  if (reduceMotion) {
    draw(12.0);
    return cleanup;
  }

  const start = typeof performance !== "undefined" ? performance.now() : Date.now();
  const speed = 1.35;
  const frame = (now: number) => {
    if (disposed) return;
    curX += (targetX - curX) * 0.04;
    curY += (targetY - curY) * 0.04;
    draw(((now - start) / 1000) * speed + 6.0);
    rafId = requestAnimationFrame(frame);
  };
  if (typeof requestAnimationFrame === "function") {
    rafId = requestAnimationFrame(frame);
  } else {
    draw(12.0);
  }

  return cleanup;
}
