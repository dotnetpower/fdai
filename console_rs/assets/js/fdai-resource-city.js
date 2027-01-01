// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // <fdai-resource-city>
  // The resources as a city: a plate is a subscription, a building is a resource group, a cube is a resource. A large
  // group is a tall building. Problems lie on the roof with a beam above them, so that nothing hides them.
  //
  //   const city = window.fdaiResourceCity(host, options);   options and functions as in fdai-resource-map.js
  //   city.turn(angle) / city.tilt(angle)                    and these two for the camera
  (() => {
    const { tile, LOOK } = window.fdaiResourceMap.shared;
    const WARN = 3, SEC = 4, ALL = 0, SUB = 1, GROUP = 2, LENS = Math.tan((19 * Math.PI) / 180), FLAT = 1.5, LOW = 0.32, PLATE = 0.7;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
    const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
    const less = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]], dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    const unit = (a) => { const l = Math.hypot(...a) || 1; return a.map((v) => v / l); };

    // The three sides of a box that a viewer can see, as 18 corners.
    const HEAD = `#version 300 es
precision highp float;
uniform mat4 u_cam; uniform vec3 u_eye;
const vec2 Q[6] = vec2[6](vec2(0,0), vec2(1,0), vec2(0,1), vec2(0,1), vec2(1,0), vec2(1,1));
vec3 side(vec3 low, vec3 size, out vec2 uv, out float light){
  int f = gl_VertexID / 6; uv = Q[gl_VertexID % 6]; vec3 to = step(low + size * .5, u_eye);
  if (f == 0) { light = 1.; return low + size * vec3(uv.x, 1., uv.y); }
  if (f == 1) { light = .7; return low + size * vec3(to.x, 1. - uv.y, uv.x); }
  light = .52; return low + size * vec3(uv.x, 1. - uv.y, to.z);
}`;
    const FOG = `uniform vec3 u_back; uniform vec2 u_fog; vec3 fog(vec3 c, float d){ return mix(c, u_back, smoothstep(u_fog.x, u_fog.y, d) * .85); }`;
    const CUBE_V = `${HEAD}
layout(location=0) in vec4 a_at; layout(location=1) in uvec4 a_kind; layout(location=2) in uint a_on;
uniform int u_focus; uniform float u_dim, u_scale;
out vec2 v_uv; out float v_far; flat out float v_light, v_px, v_soft, v_up; flat out uint v_state, v_type, v_on;
void main(){
  vec2 uv; float light, gap = a_at.w * .07; vec3 p = side(a_at.xyz + vec3(gap, 0., gap), vec3(a_at.w - gap * 2., a_at.w - gap, a_at.w - gap * 2.), uv, light);
  int sub = int(a_kind.z) + int(a_kind.w) * 256; float far = distance(p, u_eye);
  v_uv = uv; v_light = light; v_state = a_kind.x; v_type = a_kind.y; v_on = a_on; v_far = far; v_px = a_at.w * u_scale / far; v_up = light > .9 ? 1. : 0.;
  v_soft = u_focus >= 0 && sub != u_focus ? u_dim : 1.;
  gl_Position = a_on == 0u ? vec4(2., 2., 2., 1.) : u_cam * vec4(p, 1.);
}`;
    const CUBE_F = `#version 300 es
precision highp float;
uniform vec3 u_far[5], u_near[5], u_ink, u_hit; uniform bool u_found; uniform sampler2D u_icons; uniform vec2 u_tiles; uniform float u_shade; ${FOG}
in vec2 v_uv; in float v_far; flat in float v_light, v_px, v_soft, v_up; flat in uint v_state, v_type, v_on; out vec4 o;
void main(){
  bool hot = v_state > 2u; float close = smoothstep(16., 30., v_px); vec3 far = u_found && !hot ? u_hit : u_far[v_state], c = mix(far, u_near[v_state], close * .75);
  c *= mix(1., v_light, u_shade);
  float edge = min(min(v_uv.x, 1. - v_uv.x), min(v_uv.y, 1. - v_uv.y)), line = fwidth(edge);
  if (close > 0.) {
    vec2 t = (v_uv - .17) / .66;
    vec2 dx = dFdx(v_uv) / .66 * .88 / u_tiles, dy = dFdy(v_uv) / .66 * .88 / u_tiles;
    if (t.x > 0. && t.y > 0. && t.x < 1. && t.y < 1.) { vec2 cell = vec2(float(v_type % uint(u_tiles.x)), float(v_type / uint(u_tiles.x))); vec4 i = textureGrad(u_icons, (cell + .06 + t * .88) / u_tiles, dx, dy); c = mix(c, i.rgb / max(i.a, .001) * mix(1., v_light, .45), i.a * close); }
    c = mix(c, far * mix(1., v_light, u_shade), (1. - smoothstep(line * 1.2, line * 2.2, edge)) * close);
  } else c *= 1. - .22 * (1. - smoothstep(0., line * 1.5, edge)) * smoothstep(3., 9., v_px);
  if (v_on == 2u) c = mix(c, u_ink, max(1. - smoothstep(line * 3., line * 4., edge), .25));
  o = vec4(mix(u_back, fog(c, v_far), v_soft), 1.);
}`;
    const SLAB_V = `${HEAD}
layout(location=0) in vec3 a_low; layout(location=1) in vec3 a_size; layout(location=2) in vec3 a_look; uniform int u_focus; uniform float u_dim;
out vec2 v_m; out float v_far; flat out vec2 v_s; flat out float v_light, v_kind, v_hot, v_soft;
void main(){
  vec2 uv; float light; vec3 p = side(a_low, a_size, uv, light); int f = gl_VertexID / 6;
  v_s = f == 0 ? a_size.xz : f == 1 ? a_size.zy : a_size.xy; v_m = uv * v_s; v_light = light; v_kind = a_look.x; v_hot = a_look.y; v_far = distance(p, u_eye);
  v_soft = u_focus >= 0 && int(a_look.z) != u_focus ? u_dim : 1.; gl_Position = u_cam * vec4(p, 1.);
}`;
    const SLAB_F = `#version 300 es
precision highp float; uniform vec3 u_sub, u_group, u_line, u_hot; uniform float u_shade; ${FOG}
in vec2 v_m; in float v_far; flat in vec2 v_s; flat in float v_light, v_kind, v_hot, v_soft; out vec4 o;
void main(){
  vec2 e = min(v_m, v_s - v_m); float edge = min(e.x, e.y), line = fwidth(edge); vec3 c = (v_kind > .5 ? u_group : u_sub) * mix(1., v_light, u_shade);
  c = mix(c, v_hot > .5 ? u_hot : u_line, 1. - smoothstep(line * .8, line * 1.8, edge)); o = vec4(mix(u_back, fog(c, v_far), v_soft), 1.);
}`;
    const BEAM_V = `#version 300 es
precision highp float; uniform mat4 u_cam; uniform vec3 u_eye; uniform float u_wide, u_tall;
layout(location=0) in vec4 a_at; layout(location=1) in vec3 a_look; uniform int u_focus; uniform float u_dim; out vec2 v_p; flat out float v_sec, v_see;
void main(){
  v_p = vec2(float(gl_VertexID & 1) * 2. - 1., float(gl_VertexID >> 1)); vec2 to = normalize(u_eye.xz - a_at.xz); vec3 right = vec3(to.y, 0., -to.x);
  v_sec = a_look.x; v_see = a_look.y * (u_focus >= 0 && int(a_look.z) != u_focus ? u_dim : 1.);
  gl_Position = u_cam * vec4(a_at.xyz + right * v_p.x * u_wide * distance(u_eye, a_at.xyz) + vec3(0., v_p.y * u_tall, 0.), 1.);
}`;
    const BEAM_F = `#version 300 es
precision highp float; uniform vec3 u_warn, u_sec; uniform float u_solid; in vec2 v_p; flat in float v_sec, v_see; out vec4 o;
void main(){ float a = (pow(1. - abs(v_p.x), 2.2) * .55 + smoothstep(.22, 0., abs(v_p.x)) * .5) * (1. - v_p.y * .55) * v_see; o = vec4((v_sec > .5 ? u_sec : u_warn) * a, a * u_solid); }`;

    window.fdaiResourceCity = (host, o = {}) => {
      const node = (tag, cls, more) => Object.assign(document.createElement(tag), { className: cls, ...more });
      const base = node("canvas", "rmap-gl"), over = node("canvas", "rmap-text"), pins = node("div", "rmap-pins"), tip = node("div", "rmap-tip", { hidden: true });
      const gl = o.noGl ? null : base.getContext("webgl2", { antialias: true, alpha: false, powerPreference: "high-performance" });
      if (!gl) return null;
      const pen = over.getContext("2d");
      host.classList.add("rmap", "is-3d"); host.tabIndex = 0; host.setAttribute("role", "application"); host.append(base, over, pins, tip);
      for (const n of [base, over]) n.setAttribute("aria-hidden", "true");

      let look = LOOK.dark, W = 1, H = 1, dpr = 1, D = null, subs = [], groups = [], order, spot, count = 0, land = { w: 1, h: 1, top: 1 };
      const START = { yaw: 0.34, pitch: 0.8 };
      let at = { x: 0, z: 0, d: 10, ...START }, aim = { ...at }, flight = null, frame = 0, last = 0, pace = 60, eye = [0, 1, 0], axes = [], cam = new Float32Array(16), shift = [0, 0];
      let focus = -1, dimNow = 1, picked = -1, hover = -1, view = { level: ALL, sub: null, group: null }, filter = null, parts = null, icons = null, tiles = [1, 1], lost = false;
      const cost = { draw: [], gap: [], on: false };

      // ---- The graphics card
      function program(v, f) {
        const p = gl.createProgram();
        for (const [kind, text] of [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]]) { const s = gl.createShader(kind); gl.shaderSource(s, text); gl.compileShader(s); gl.attachShader(p, s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) throw new Error(gl.getShaderInfoLog(s)); }
        gl.linkProgram(p); const at = {};
        return { p, u: (n) => (n in at ? at[n] : (at[n] = gl.getUniformLocation(p, n))) };
      }
      function start() {
        parts = { cube: program(CUBE_V, CUBE_F), slab: program(SLAB_V, SLAB_F), beam: program(BEAM_V, BEAM_F), cubes: gl.createBuffer(), on: gl.createBuffer(), slabs: gl.createBuffer(), beams: gl.createBuffer(), all: gl.createVertexArray(), ground: gl.createVertexArray(), light: gl.createVertexArray() };
        const use = (vao, buffer, stride, sizes) => { gl.bindVertexArray(vao); gl.bindBuffer(gl.ARRAY_BUFFER, buffer); let from = 0; sizes.forEach((n, i) => { gl.enableVertexAttribArray(i); gl.vertexAttribPointer(i, n, gl.FLOAT, false, stride, from); gl.vertexAttribDivisor(i, 1); from += n * 4; }); };
        use(parts.ground, parts.slabs, 36, [3, 3, 3]); use(parts.light, parts.beams, 28, [4, 3]);
        gl.bindVertexArray(parts.all); for (const i of [0, 1, 2]) { gl.enableVertexAttribArray(i); gl.vertexAttribDivisor(i, 1); }
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.on); gl.vertexAttribIPointer(2, 1, gl.UNSIGNED_BYTE, 1, 0);
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.cubes); gl.vertexAttribPointer(0, 4, gl.FLOAT, false, 20, 0); gl.vertexAttribIPointer(1, 4, gl.UNSIGNED_BYTE, 20, 16);
        gl.enable(gl.DEPTH_TEST); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
        icons = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, icons); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
      }
      async function loadIcons(n) {
        const S = 128, across = 8, down = Math.max(1, Math.ceil(n / across)), sheet = Object.assign(document.createElement("canvas"), { width: S * across, height: S * down }), c = sheet.getContext("2d");
        await Promise.all(Array.from({ length: n }, async (_, i) => {
          const src = o.icon?.(i); if (!src) return;
          const img = new Image(S, S); img.src = src; try { await img.decode(); c.drawImage(img, (i % across) * S + 8, Math.floor(i / across) * S + 8, S - 16, S - 16); } catch { /* the cube stays without a picture */ }
        }));
        if (lost) return;
        tiles = [across, down]; gl.bindTexture(gl.TEXTURE_2D, icons); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, sheet); gl.generateMipmap(gl.TEXTURE_2D);
        for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
        wake();
      }

      // ---- Where everything stands
      function place() {
        for (const s of subs) { for (const g of s.groups) { g.floor = Math.ceil(g.n / clamp(Math.round(g.n ** 0.45 * 0.85), 1, 16)); g.v = g.floor * 1.5 + 5; } s.v = s.groups.reduce((a, g) => a + g.v, 0) * 1.12 + 10; }
        const area = subs.reduce((a, s) => a + s.v, 0) * 1.25, wide = Math.sqrt(area * clamp((W / H) * 1.3, 1, 2.6)), deep = area / wide; land = { w: wide, h: deep, top: 1 };
        tile(subs, -wide / 2, -deep / 2, wide, deep);
        const cubes = new ArrayBuffer(count * 20), f = new Float32Array(cubes), b = new Uint8Array(cubes); let i = 0;
        for (const s of subs) {
          const gap = Math.min(1.1, s.w * 0.05, s.h * 0.05); for (const k of ["x", "y"]) s[k] += gap; s.w -= gap * 2; s.h -= gap * 2; s.top = 1;
          const m = Math.min(0.8, s.w * 0.04, s.h * 0.04); tile(s.groups, s.x + m, s.y + m, s.w - 2 * m, s.h - 2 * m);
          for (const g of s.groups) {
            const e = Math.min(0.5, g.w * 0.08, g.h * 0.08); g.x += e; g.y += e; g.w -= 2 * e; g.h -= 2 * e;
            const gw = g.w * 0.94, gh = g.h * 0.94; let c = 1, q = 0;
            for (let t = 1; t <= g.floor; t++) { const now = Math.min(gw / t, gh / Math.ceil(g.floor / t)); if (now > q) { q = now; c = t; } else if (now < q * 0.5) break; }
            q = Math.min(q, 1); const r = Math.max(1, Math.min(Math.floor(gh / q + 0.001), Math.ceil(g.floor / c))); c = Math.min(c, g.n);
            Object.assign(g, { c, r, q, cap: c * r, first: i, ix: g.x + (g.w - c * q) / 2, iy: g.y + (g.h - r * q) / 2 }); g.layers = Math.ceil(g.n / g.cap); g.top = g.layers * q; s.top = Math.max(s.top, g.top);
            // The worst come last, so that they lie on the roof.
            g.placed = Uint32Array.from(g.items).sort((x, y) => Math.max(D.state[x], 2) - Math.max(D.state[y], 2) || x - y); g.hx = g.hy = 0; let hots = 0;
            g.placed.forEach((n, k) => {
              const j = i * 5, x = g.ix + ((k % g.cap) % c) * q, y = g.iy + Math.floor((k % g.cap) / c) * q; f[j] = x; f[j + 1] = Math.floor(k / g.cap) * q + 0.12; f[j + 2] = y; f[j + 3] = q;
              b[i * 20 + 16] = D.state[n]; b[i * 20 + 17] = D.type[n]; b[i * 20 + 18] = s.i & 255; b[i * 20 + 19] = s.i >> 8; order[i] = n; spot[n] = i; i++;
              if (D.state[n] >= WARN) { hots++; g.hx = x + q / 2; g.hy = y + q / 2; }
            });
          }
          land.top = Math.max(land.top, s.top); const worst = s.groups.filter((g) => g.hot).sort((a, b) => b.hot - a.hot)[0]; if (worst) { s.hx = worst.hx; s.hy = worst.hy; s.beam = worst; }
        }
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.cubes); gl.bufferData(gl.ARRAY_BUFFER, cubes, gl.STATIC_DRAW);
        const slabs = []; for (const s of subs) slabs.push(s.x, -PLATE, s.y, s.w, PLATE - 0.02, s.h, 0, s.hot ? 1 : 0, s.i); for (const g of groups) slabs.push(g.x, 0, g.y, g.w, 0.1, g.h, 1, g.hot ? 1 : 0, g.sub.i);
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.slabs); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(slabs), gl.STATIC_DRAW); flags();
        for (const b of [...subs, ...groups]) b.near = fitTo(b, START).d;
      }
      function flags() {
        const on = new Uint8Array(count); let n = 0;
        for (const g of groups) { g.on = 0; g.hotOn = 0; for (let k = 0; k < g.n; k++) { const i = g.first + k; if (!filter || filter(order[i])) { on[i] = 1; g.on++; n++; if (D.state[order[i]] >= WARN) g.hotOn++; } } }
        if (picked >= 0) on[spot[picked]] = 2;
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.on); gl.bufferData(gl.ARRAY_BUFFER, on, gl.DYNAMIC_DRAW); D.on = on;
        const beams = []; for (const g of groups) if (g.hotOn) beams.push(g.hx, g.top, g.hy, 0, g.sec ? 1 : 0, 1, g.sub.i);
        parts.beamCount = beams.length / 7; gl.bindBuffer(gl.ARRAY_BUFFER, parts.beams); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(beams), gl.DYNAMIC_DRAW); return n;
      }

      // ---- The camera: it looks at a point of the ground from a distance
      const room = (more) => { const i = { l: 0, t: 0, r: 0, b: 0, ...o.inset?.(), ...more }; return { x: i.l, y: i.t, w: Math.max(80, W - i.l - i.r), h: Math.max(80, H - i.t - i.b) }; };
      function setup(c = at) {
        const r = room(), away = [Math.cos(c.pitch) * Math.sin(c.yaw), Math.sin(c.pitch), Math.cos(c.pitch) * Math.cos(c.yaw)]; eye = [c.x + away[0] * c.d, away[1] * c.d, c.z + away[2] * c.d];
        const front = away.map((v) => -v), right = unit(cross(front, [0, 1, 0])), top = cross(right, front); axes = [right, top, front];
        shift = [r.x + r.w / 2, r.y + r.h / 2]; const sy = 1 / LENS, sx = (sy * H) / W, near = c.d * 0.03, far = c.d * 3 + land.w * 4, ox = (shift[0] / W) * 2 - 1, oy = 1 - (shift[1] / H) * 2, a = (far + near) / (far - near), b = (-2 * far * near) / (far - near);
        // clip = shift of the middle, lens and view in one matrix
        for (let i = 0; i < 3; i++) { cam[i * 4] = sx * right[i] + ox * front[i]; cam[i * 4 + 1] = sy * top[i] + oy * front[i]; cam[i * 4 + 2] = a * front[i]; cam[i * 4 + 3] = front[i]; }
        const d = dot(front, eye); cam[12] = -sx * dot(right, eye) - ox * d; cam[13] = -sy * dot(top, eye) - oy * d; cam[14] = -a * d + b; cam[15] = -d;
      }
      /** A point of the world in the window: x, y and its distance. */
      function show(x, y, z) { const v = less([x, y, z], eye), f = dot(v, axes[2]); if (f <= 0.01) return null; const k = H / 2 / LENS / f; return [shift[0] + dot(v, axes[0]) * k, shift[1] - dot(v, axes[1]) * k, f]; }
      const ray = (x, y) => { const k = (LENS * 2) / H, a = (x - shift[0]) * k, b = (shift[1] - y) * k; return unit([0, 1, 2].map((i) => axes[2][i] + axes[0][i] * a + axes[1][i] * b)); };
      function ground(x, y) { const d = ray(x, y); if (d[1] > -0.02) return null; const t = -eye[1] / d[1]; return [eye[0] + d[0] * t, eye[2] + d[2] * t]; }
      const tall = () => at.d * 0.1; // the beams keep their height in the window
      const pixels = (far) => H / 2 / LENS / far;
      const home = () => fitTo({ x: -land.w / 2, y: -land.h / 2, w: land.w, h: land.h, top: land.top, hot: subs.some((s) => s.hot) }, { yaw: START.yaw, pitch: START.pitch });
      /** The nearest place from which the whole box is in the free part of the window, in its middle. */
      function fitTo(b, turn = aim) {
        const r = room(), c = { x: b.x + b.w / 2, z: b.y + b.h / 2, yaw: turn.yaw, pitch: turn.pitch, d: 1 }, pad = 14;
        const edges = () => { setup(c); const e = [Infinity, Infinity, -Infinity, -Infinity]; for (const x of [b.x, b.x + b.w]) for (const z of [b.y, b.y + b.h]) for (const y of [0, b.top + (b.hot && !b.sub ? c.d * 0.125 : 0)]) { const p = show(x, y, z); if (!p) return null; e[0] = Math.min(e[0], p[0]); e[1] = Math.min(e[1], p[1]); e[2] = Math.max(e[2], p[0]); e[3] = Math.max(e[3], p[1]); } return e; };
        for (let turns = 0; turns < 3; turns++) {
          let low = 0.5, high = land.w * 8 + 60;
          for (let i = 0; i < 24; i++) { c.d = Math.sqrt(low * high); const e = edges(); if (e && e[2] - e[0] < r.w - 2 * pad && e[3] - e[1] < r.h - 2 * pad) high = c.d; else low = c.d; }
          c.d = high; const e = edges(); if (!e) break;
          const a = ground(shift[0], shift[1]), m = ground((e[0] + e[2]) / 2, (e[1] + e[3]) / 2); if (a && m) { c.x += m[0] - a[0]; c.z += m[1] - a[1]; }
        }
        setup(at); return c;
      }
      const hold = (c) => ({ x: clamp(c.x, -land.w * 0.6, land.w * 0.6), z: clamp(c.z, -land.h * 0.6, land.h * 0.6), d: clamp(c.d, 3.2, Math.max(8, land.w * 3)), yaw: c.yaw, pitch: clamp(c.pitch, LOW, FLAT) });
      function wake() { if (!frame && !lost) { last = 0; frame = requestAnimationFrame(tick); } }
      function glide(to, ms = 60) { flight = null; aim = hold({ ...aim, ...to }); pace = ms; if (!ms || reduced.matches) at = { ...aim }; wake(); }
      /** The point of the ground under the mouse stays where it is. */
      function keepUnder(x, y, change, ms) { const c = flight ? at : aim, was = at; setup(c); const a = ground(x, y), next = hold({ ...c, ...change(c) }); setup(next); const b = ground(x, y); setup(was); flight = null; glide(a && b && Math.hypot(a[0] - b[0], a[1] - b[1]) < next.d * 3 ? { ...next, x: next.x + a[0] - b[0], z: next.z + a[1] - b[1] } : next, ms); }
      function zoom(by, x, y, ms = 60) { const r = room(); keepUnder(x ?? r.x + r.w / 2, y ?? r.y + r.h / 2, (c) => ({ d: c.d / by }), ms); }
      function pan(dx, dy, ms = 60) { const c = flight ? at : aim, k = 1 / pixels(c.d), s = Math.sin(c.yaw), n = Math.cos(c.yaw), v = dy / Math.max(0.35, Math.sin(c.pitch)); glide({ ...c, x: c.x - (dx * n + v * s) * k, z: c.z - (-dx * s + v * n) * k }, ms); }
      const turn = (a, ms = 90) => glide({ ...(flight ? at : aim), yaw: (flight ? at : aim).yaw + a }, ms), tilt = (a, ms = 90) => glide({ ...(flight ? at : aim), pitch: (flight ? at : aim).pitch + a }, ms);
      function flyTo(to) {
        if (reduced.matches) return glide(to, 0);
        const from = { ...at }, way = Math.hypot(to.x - from.x, to.z - from.z), rise = Math.max(0, Math.min(1.1, way / Math.max(from.d, to.d) - 0.35)), ms = clamp(420 + 260 * (Math.abs(Math.log(to.d / from.d)) + rise), 420, 1100), t0 = performance.now();
        let yaw = (to.yaw - from.yaw) % (2 * Math.PI); if (yaw > Math.PI) yaw -= 2 * Math.PI; if (yaw < -Math.PI) yaw += 2 * Math.PI; aim = { ...to };
        flight = (t) => { const k = Math.min(1, Math.max(0, t - t0) / ms), e = k < 0.5 ? 4 * k ** 3 : 1 - (-2 * k + 2) ** 3 / 2; if (k >= 1) { at = { ...to }; return false; } at = { x: from.x + (to.x - from.x) * e, z: from.z + (to.z - from.z) * e, d: from.d * (to.d / from.d) ** e * (1 + Math.sin(Math.PI * e) * rise), yaw: from.yaw + yaw * e, pitch: from.pitch + (to.pitch - from.pitch) * e }; return true; };
        wake();
      }
      const cubeOf = (n) => { const i = spot[n], g = groups[groupOf(i)], k = i - g.first, f = k % g.cap; return { g, x: g.ix + ((f % g.c) + 0.5) * g.q, y: (Math.floor(k / g.cap) + 0.5) * g.q + 0.12, z: g.iy + (Math.floor(f / g.c) + 0.5) * g.q, q: g.q, roof: k + g.cap >= g.n }; };
      function groupOf(i) { let a = 0, b = groups.length - 1; while (a < b) { const m = (a + b + 1) >> 1; if (groups[m].first <= i) a = m; else b = m - 1; } return a; }
      const fly = {
        all: () => flyTo(home()), sub: (s) => flyTo(fitTo(s)), group: (g) => flyTo(hold({ ...fitTo(g), d: Math.max(fitTo(g).d, 5) })),
        item: (n) => { const c = cubeOf(n), h = c.y / Math.tan(aim.pitch), far = Math.max(7 * c.q, 4), side = (o.cover?.().r || 0) / 2 / pixels(far); flyTo(hold({ x: c.x - Math.sin(aim.yaw) * h * 0.999 + Math.cos(aim.yaw) * side, z: c.z - Math.cos(aim.yaw) * h * 0.999 - Math.sin(aim.yaw) * side, d: c.y / Math.sin(aim.pitch) + far, yaw: aim.yaw, pitch: aim.pitch })); },
      };

      // ---- One picture
      function tick(t) {
        frame = 0; if (lost || !D) return;
        const step = last ? Math.min(40, t - last) : 16; if (cost.on && last) cost.gap.push(t - last); last = t; let busy = false;
        if (flight) { busy = flight(t); if (!busy) flight = null; } else {
          const k = 1 - Math.exp(-step / pace), next = {}; let left = 0;
          for (const p of ["x", "z", "d", "yaw", "pitch"]) { const d = aim[p] - at[p]; left += Math.abs(d) / (p === "yaw" || p === "pitch" ? 1 : at.d); next[p] = at[p] + d * k; }
          if (left < 0.0006) at = { ...aim }; else { at = next; busy = true; }
        }
        locate(); const dim = view.sub ? 0.3 : 1; if (Math.abs(dim - dimNow) > 0.01) { dimNow += (dim - dimNow) * (1 - Math.exp(-step / 90)); busy = true; } else dimNow = dim;
        if (dimNow === 1 && !view.sub) focus = -1;
        const from = performance.now(); draw(); if (cost.on) cost.draw.push(performance.now() - from);
        if (busy) frame = requestAnimationFrame(tick);
      }
      function shared(k) {
        gl.useProgram(k.p); gl.uniformMatrix4fv(k.u("u_cam"), false, cam); gl.uniform3fv(k.u("u_eye"), eye); gl.uniform1i(k.u("u_focus"), focus); gl.uniform1f(k.u("u_dim"), dimNow);
        gl.uniform3fv(k.u("u_back"), hex(look.back)); const wide = Math.max(land.w, land.h); gl.uniform2f(k.u("u_fog"), at.d + wide * 0.55, at.d + wide * 2.2); gl.uniform1f(k.u("u_shade"), look === LOOK.light ? 0.5 : 1);
      }
      function draw() {
        if (hover >= 0 && tip.at !== JSON.stringify(at)) hint(-1); // the map moved on: another resource may be under the pointer
        setup(); gl.viewport(0, 0, base.width, base.height); gl.clearColor(...hex(look.back), 1); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
        const { cube, slab, beam } = parts, far = look.far.flatMap(hex);
        shared(slab); for (const [u, c] of [["u_sub", look.sub], ["u_group", look.group], ["u_line", look.line], ["u_hot", look.hot]]) gl.uniform3fv(slab.u(u), hex(c));
        gl.bindVertexArray(parts.ground); gl.drawArraysInstanced(gl.TRIANGLES, 0, 18, subs.length + groups.length);
        shared(cube); gl.uniform3fv(cube.u("u_far[0]"), far); gl.uniform3fv(cube.u("u_near[0]"), look.near.flatMap(hex)); gl.uniform3fv(cube.u("u_ink"), hex(look.ink)); gl.uniform3fv(cube.u("u_hit"), hex(look.hit));
        gl.uniform1i(cube.u("u_found"), filter ? 1 : 0); gl.uniform2f(cube.u("u_tiles"), ...tiles); gl.uniform1f(cube.u("u_scale"), H / 2 / LENS); gl.bindTexture(gl.TEXTURE_2D, icons);
        gl.bindVertexArray(parts.all); gl.drawArraysInstanced(gl.TRIANGLES, 0, 18, count);
        if (parts.beamCount) {
          shared(beam); gl.uniform1f(beam.u("u_tall"), tall()); gl.uniform1f(beam.u("u_wide"), 7 / (H / 2 / LENS)); gl.uniform3fv(beam.u("u_warn"), hex(look.far[WARN])); gl.uniform3fv(beam.u("u_sec"), hex(look.far[SEC])); gl.uniform1f(beam.u("u_solid"), look === LOOK.light ? 1 : 0.15);
          gl.enable(gl.BLEND); gl.depthMask(false); gl.bindVertexArray(parts.light); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, parts.beamCount); gl.depthMask(true); gl.disable(gl.BLEND);
        }
        markers(); write();
      }

      // ---- Names. A name that would cover another one is left out; problems come first.
      const FONT = getComputedStyle(host).fontFamily, widths = new Map(), font = (px, bold) => `${bold ? 600 : 400} ${px}px ${FONT}`;
      const wide = (t, px, bold) => { const k = (bold ? "b" : "n") + t; let w = widths.get(k); if (w === undefined) { if (widths.size > 20000) widths.clear(); pen.font = font(20, bold); w = pen.measureText(t).width / 20; widths.set(k, w); } return w * px; };
      const cut = (t, room, px, bold) => { const w = wide(t, px, bold); if (w <= room) return t; const n = Math.floor((t.length * (room - px * 0.9)) / w); return n < 3 ? "" : `${t.slice(0, n).trimEnd()}…`; };
      function write() {
        pen.setTransform(dpr, 0, 0, dpr, 0, 0); pen.clearRect(0, 0, W, H); pen.textBaseline = "middle"; pen.textAlign = "center"; const taken = [...pool.values()].map((p) => p.box).filter(Boolean);
        const say = (t, x, y, px, color, bold, boxed) => {
          if (!t) return false; const w = wide(t, px, bold) + (boxed ? 14 : 4), h = px + (boxed ? 9 : 3), b = [x - w / 2, y - h / 2, x + w / 2, y + h / 2];
          if (b[2] < 0 || b[0] > W || b[3] < 0 || b[1] > H || taken.some((o) => b[0] < o[2] && b[2] > o[0] && b[1] < o[3] && b[3] > o[1])) return false;
          taken.push(b); if (boxed) { pen.globalAlpha *= 0.86; pen.fillStyle = look.back; pen.beginPath(); pen.roundRect(b[0], b[1], w, h, 5); pen.fill(); pen.globalAlpha /= 0.86; }
          pen.font = font(px, bold); pen.fillStyle = color; pen.fillText(t, x, y + 0.5); return true;
        };
        const sideX = Math.sin(at.yaw), sideZ = Math.cos(at.yaw), front = Math.abs(sideZ) >= Math.abs(sideX);
        for (const s of [...subs].sort((a, b) => (b.i === focus) - (a.i === focus) || b.hot - a.hot || b.n - a.n)) {
          pen.globalAlpha = focus >= 0 && s.i !== focus ? Math.max(0.4, dimNow) : 1;
          const a = front ? show(s.x, 0, sideZ > 0 ? s.y + s.h : s.y) : show(sideX > 0 ? s.x + s.w : s.x, 0, s.y), b = front ? show(s.x + s.w, 0, sideZ > 0 ? s.y + s.h : s.y) : show(sideX > 0 ? s.x + s.w : s.x, 0, s.y + s.h);
          if (!a || !b) continue; const w = Math.hypot(a[0] - b[0], a[1] - b[1]); if (w < 38) continue; const px = clamp(w / 15, 11, 17);
          const name = cut(s.name, w * 0.96, px, true); say(name, (a[0] + b[0]) / 2, Math.max(a[1], b[1]) * 0.5 + Math.min(a[1], b[1]) * 0.5 + px * 1.1, px, s.hot ? look.warm : look.ink, true, true);
        }
        const near = (view.sub ? view.sub.groups : groups).map((g) => { const pin = g.hotOn && pool.get(`g${g.first}`)?.box, p = show(g.x + g.w / 2, g.top + 0.3, g.y + g.h / 2); if (p && pin) { p[0] = (pin[0] + pin[2]) / 2; p[1] = pin[1] - 2; } return p && { g, p, pin, w: Math.max(g.w, g.h) * pixels(p[2]) }; }).filter((l) => l && l.w > 52 && (!filter || l.g.on)).sort((a, b) => (b.g === view.group) - (a.g === view.group) || b.g.hot - a.g.hot || b.w - a.w).slice(0, 140);
        pen.globalAlpha = 1; for (const { g, p, w } of near) { const px = clamp(w / 13, 11, 14); say(cut(`${g.name}  ${g.n}`, Math.max(w * 1.1, 96), px, true), p[0], p[1] - px, px, g.hot ? look.warm : look.ink, true, true); }
        const g = view.group; if (!g) return;
        for (let k = g.n - 1, shown = 0; k >= Math.max(0, g.n - g.cap) && shown < 90; k--) { const n = order[g.first + k]; if (!D.on[g.first + k]) continue; const c = cubeOf(n), p = show(c.x, c.y + c.q / 2, c.z); if (!p) continue; const q = c.q * pixels(p[2]); if (q < 58) continue; const hot = D.state[n] >= WARN; if (say(cut(D.name(n), q * 1.15, 12, hot), p[0], p[1] + q * 0.36, 12, hot ? look.warm : look.ink, hot, true)) shown++; }
      }

      const pool = new Map();
      function markers() {
        const now = new Map();
        for (const s of subs) {
          if (!s.hot) continue; const p = show(s.x + s.w / 2, 0, s.y + s.h / 2), split = view.sub === s || (p && Math.min(s.w, s.h) * pixels(p[2]) > Math.min(W, H) * 0.45), on = s.groups.reduce((a, g) => a + g.hotOn, 0);
          if (!split) { if (on) now.set(`s${s.i}`, { b: s, on, split, p: show(s.hx, s.beam.top + tall(), s.hy) }); continue; }
          for (const g of s.groups) if (g.hotOn) { const p = show(g.hx, g.top + tall(), g.hy); if (p && !(view.group === g && g.q * pixels(p[2]) > 40)) now.set(`g${g.first}`, { b: g, on: g.hotOn, split, p }); }
        }
        for (const [k, el] of pool) if (!now.get(k)?.p) { el.remove(); pool.delete(k); }
        for (const [k, { b, on, split, p }] of now) {
          if (!p) continue; let el = pool.get(k);
          if (!el) { el = node("button", "rmap-pin", { type: "button" }); el.append(node("i", ""), node("span", "")); el.addEventListener("click", (e) => { e.stopPropagation(); if (b.groups) fly.sub(b); else fly.group(b); }); pool.set(k, el); pins.append(el); }
          if (el.dataset.n !== String(on)) { el.dataset.n = on; el.lastChild.textContent = on; el.classList.toggle("is-sec", b.sec > 0); el.setAttribute("aria-label", o.text.pin(b.name, on)); }
          el.classList.toggle("is-small", split); el.style.opacity = focus >= 0 && (b.sub || b).i !== focus ? 0.35 : ""; el.style.transform = `translate(${p[0].toFixed(1)}px,${p[1].toFixed(1)}px)`; el.box = [p[0] - 15, p[1] - 15, p[0] + 15, p[1] + 15];
        }
      }

      // ---- What is under the mouse
      function under(x, y) {
        const d = ray(x, y), hits = [];
        for (const g of groups) {
          let a = 0, b = Infinity; const low = [g.ix, 0.12, g.iy], high = [g.ix + g.c * g.q, g.top + 0.12, g.iy + g.r * g.q];
          for (let i = 0; i < 3; i++) { const t0 = (low[i] - eye[i]) / d[i], t1 = (high[i] - eye[i]) / d[i]; a = Math.max(a, Math.min(t0, t1)); b = Math.min(b, Math.max(t0, t1)); }
          if (a < b) hits.push([a, b, g]);
        }
        hits.sort((a, b) => a[0] - b[0]);
        for (const [a, b, g] of hits) for (let t = a + 1e-4, step = g.q * 0.15; t < b; t += step) {
          const c = Math.floor((eye[0] + d[0] * t - g.ix) / g.q), r = Math.floor((eye[2] + d[2] * t - g.iy) / g.q), l = Math.floor((eye[1] + d[1] * t - 0.12) / g.q); if (c < 0 || r < 0 || l < 0 || c >= g.c || r >= g.r) continue;
          const k = l * g.cap + r * g.c + c; if (k < g.n && D.on[g.first + k]) return { n: order[g.first + k], g, s: g.sub, px: g.q * pixels(t) };
        }
        const p = ground(x, y), has = (b) => p && p[0] >= b.x && p[1] >= b.y && p[0] < b.x + b.w && p[1] < b.y + b.h, s = subs.find(has); return { n: -1, s, g: s?.groups.find(has), px: 0 };
      }
      function locate() {
        // The chosen resource says where one is while it is in the window; the drawer may cover the middle.
        const c = picked >= 0 && cubeOf(picked), p = c && show(c.x, c.y, c.z), mine = p && p[0] > 0 && p[1] > 0 && p[0] < W && p[1] < H && c.g;
        const inside = (b) => { if (mine) return b === mine || b === mine.sub; const k = b.top / 2 / Math.tan(at.pitch), x = at.x + Math.sin(at.yaw) * k, z = at.z + Math.cos(at.yaw) * k; return x >= b.x && z >= b.y && x < b.x + b.w && z < b.y + b.h; }, near = subs.find(inside), sub = near && at.d < near.near * 1.32 && at.d < home().d * 0.92 ? near : null;
        let group = sub?.groups.find((g) => inside(g) && at.d < Math.max(g.near, 5) * 1.5) || null; if (!group && mine && sub === mine.sub && at.d < Math.max(mine.near, 5) * 2) group = mine;
        if (sub) focus = sub.i; if (sub === view.sub && group === view.group) return;
        view = { level: group ? GROUP : sub ? SUB : ALL, sub, group }; o.onView?.(view);
      }
      function enter(x, y) {
        const { s, g, n, px } = under(x, y); if (!s) return pick(-1);
        if (n >= 0 && (px >= 26 || (view.level === GROUP && view.group === g))) return pick(n, "map");
        if (picked >= 0) pick(-1);
        if (view.sub !== s && subs.length > 1) return fly.sub(s);
        if (g) return fly.group(g);
      }
      function up() { if (picked >= 0) pick(-1); else if (view.group && subs.length > 1) fly.sub(view.sub); else fly.all(); }
      function pick(n, by) { if (picked === n) { if (n >= 0) o.onPick?.(n, by); return; } picked = n; flags(); wake(); o.onPick?.(n < 0 ? null : n, by); }

      // ---- Mouse, fingers and keys: move with the left button, turn with the right one or with Shift
      const fingers = new Map(); let moved = 0, gap = 0, angle = 0, turning = false;
      const inside = (e) => { const r = host.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
      host.addEventListener("wheel", (e) => {
        if (e.target.closest(".rmap-float") || !D) return;
        if (!e.ctrlKey && !e.metaKey) { window.FdaiParts?.zoomFlash(host); return; } // without the key the page scrolls, as on every diagram
        e.preventDefault(); window.FdaiParts?.zoomKnown();
        const d = e.deltaY * (e.deltaMode ? 33 : 1), touchpad = Math.abs(d) < 40; zoom(Math.exp(-d * (touchpad ? 0.006 : 0.0022)), ...inside(e), touchpad ? 18 : 70);
      }, { passive: false });
      host.addEventListener("contextmenu", (e) => { if (!e.target.closest(".rmap-float")) e.preventDefault(); });
      host.addEventListener("pointerdown", (e) => { if (e.button === 1 || e.target.closest(".rmap-float, button")) return; fingers.set(e.pointerId, [e.clientX, e.clientY]); if (fingers.size === 1) { moved = 0; turning = e.button === 2 || e.shiftKey; } gap = 0; host.focus({ preventScroll: true }); });
      const move = (e) => {
        const was = fingers.get(e.pointerId); if (!was) return;
        const dx = e.clientX - was[0], dy = e.clientY - was[1]; fingers.set(e.pointerId, [e.clientX, e.clientY]); moved += Math.abs(dx) + Math.abs(dy);
        if (fingers.size === 1) { if (moved <= 5) return; host.classList.add("is-dragged"); hint(-1); if (turning) glide({ ...aim, yaw: aim.yaw - dx * 0.006, pitch: aim.pitch + dy * 0.005 }, 0); else pan(dx, dy, 0); return; }
        const [a, b] = [...fingers.values()], d = Math.hypot(a[0] - b[0], a[1] - b[1]), t = Math.atan2(b[1] - a[1], b[0] - a[0]), r = host.getBoundingClientRect();
        if (gap) { zoom(d / gap, (a[0] + b[0]) / 2 - r.left, (a[1] + b[1]) / 2 - r.top, 0); const by = Math.atan2(Math.sin(t - angle), Math.cos(t - angle)); turn(by, 0); } gap = d; angle = t; moved = 99;
      };
      const drop = (e) => { const was = fingers.delete(e.pointerId); gap = 0; if (fingers.size) return; host.classList.remove("is-dragged"); if (was && e.type === "pointerup" && moved <= 5 && !turning) enter(...inside(e)); turning = false; };
      addEventListener("pointermove", move); addEventListener("pointerup", drop); addEventListener("pointercancel", drop);
      function hint(n, x, y) {
        if (n < 0) { tip.hidden = true; hover = -1; host.classList.remove("is-over"); return; }
        if (n !== hover) { hover = n; const { g } = cubeOf(n); tip.replaceChildren(node("b", "", { textContent: D.name(n) }), node("span", "", { textContent: `${D.kind(n)} · ${D.note(n)}` }), node("small", "", { textContent: `${g.sub.name} / ${g.name}` })); tip.hidden = false; host.classList.add("is-over"); tip.size = [tip.offsetWidth, tip.offsetHeight]; }
        tip.at = JSON.stringify(at); const [w, h] = tip.size; tip.style.transform = `translate(${x + 18 + w > W ? x - w - 12 : x + 18}px,${y + 18 + h > H ? y - h - 12 : y + 18}px)`;
      }
      let asked = null; host.addEventListener("pointermove", (e) => {
        if (e.pointerType === "touch" || fingers.size || !D) return; if (e.target.closest(".rmap-float, button")) { asked = null; return hint(-1); }
        const soon = !asked; asked = inside(e); if (soon) requestAnimationFrame(() => { if (!asked) return; const [x, y] = asked; asked = null; const u = under(x, y); hint(u.px >= 7 ? u.n : -1, x, y); });
      });
      host.addEventListener("pointerleave", () => { asked = null; hint(-1); });
      host.addEventListener("keydown", (e) => {
        if (e.ctrlKey || e.metaKey || e.altKey || e.target.closest("input, select, textarea, .rmap-float")) return; const r = room(), k = e.key;
        if (e.shiftKey && k.startsWith("Arrow")) { if (k === "ArrowLeft") turn(-0.26); else if (k === "ArrowRight") turn(0.26); else tilt(k === "ArrowUp" ? 0.14 : -0.14); } else if (k.startsWith("Arrow")) pan(...{ ArrowLeft: [110, 0], ArrowRight: [-110, 0], ArrowUp: [0, 110], ArrowDown: [0, -110] }[k]);
        else if (k === "+" || k === "=") zoom(1.35); else if (k === "-") zoom(1 / 1.35); else if (k === "0" || k === "Home") fly.all(); else if (k === "Enter" && e.target === host) enter(r.x + r.w / 2, r.y + r.h / 2); else if (k === "Escape" && (picked >= 0 || view.level)) up(); else return;
        e.preventDefault(); e.stopPropagation();
      });

      const settle = (keep) => { at = keep.group ? fitTo(keep.group) : keep.sub ? fitTo(keep.sub) : home(); aim = { ...at }; flight = null; };
      function size() {
        const w = host.clientWidth, h = host.clientHeight, d = Math.min(2, devicePixelRatio || 1); if (!w || !h || (w === W && h === H && d === dpr)) return;
        const keep = view; W = w; H = h; dpr = d; for (const c of [base, over]) { c.width = W * dpr; c.height = H * dpr; } if (D) { setup(); place(); settle(keep); draw(); }
      }
      base.addEventListener("webglcontextlost", (e) => { e.preventDefault(); lost = true; });
      base.addEventListener("webglcontextrestored", () => { lost = false; start(); if (D) { place(); loadIcons(D.types); } wake(); });
      start(); const watch = new ResizeObserver(size); watch.observe(host); setup(); size();

      return {
        /** With `keep` the map stays where it is, as after new data of the same scope. */
        data(d, keep) {
          keep = keep && D;
          count = d.subs.reduce((a, s) => a + s.groups.reduce((b, g) => b + g.items.length, 0), 0); order = new Uint32Array(count); spot = new Uint32Array(d.state.length); D = d; filter = null; picked = -1; focus = -1; view = { level: ALL, sub: null, group: null }; widths.clear(); pins.replaceChildren(); pool.clear();
          subs = d.subs.map((s) => { const r = { key: s.key, name: s.name }; r.groups = s.groups.filter((g) => g.items.length).map((g) => ({ key: g.key, name: g.name, items: g.items, n: g.items.length, sub: r })); r.n = r.groups.reduce((a, g) => a + g.n, 0); return r; }).filter((s) => s.n); subs.forEach((s, i) => { s.i = i; });
          for (const s of subs) { s.hot = s.sec = 0; for (const g of s.groups) { g.hot = g.sec = 0; for (const n of g.items) { if (d.state[n] >= WARN) g.hot++; if (d.state[n] === SEC) g.sec++; } s.hot += g.hot; s.sec += g.sec; } }
          groups = subs.flatMap((s) => s.groups); size(); place(); if (!keep) settle(view); flight = null; draw(); o.onView?.(view); loadIcons(d.types);
        },
        show(f) { filter = f; const n = flags(); wake(); return n; },
        pick: (n) => pick(n ?? -1, "page"), up, zoom: (by) => zoom(by), pan, glide, turn, tilt,
        fly: { all: fly.all, sub: (k) => { const s = subs.find((x) => x.key === k); if (s) fly.sub(s); return !!s; }, group: (k, j) => { const g = groups.find((x) => x.sub.key === k && x.key === j); if (g) fly.group(g); return !!g; }, item: fly.item },
        theme(name) { look = LOOK[name] || LOOK.dark; host.dataset.look = name; if (D) wake(); }, relay() { if (D) { place(); settle(view); wake(); } },
        view: () => view, colors: () => look.far, cost, camera: () => ({ ...at, W, H }), draw, gl, finish() { const p = new Uint8Array(4); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, p); },
        where: (n) => { const c = cubeOf(n), p = show(c.x, c.y + c.q / 2, c.z) || [0, 0, 1]; return { x: p[0], y: p[1], q: c.q * pixels(p[2]) }; }, busy: () => Boolean(frame),
        stop() { watch.disconnect(); cancelAnimationFrame(frame); lost = true; removeEventListener("pointermove", move); removeEventListener("pointerup", drop); removeEventListener("pointercancel", drop); gl.getExtension("WEBGL_lose_context")?.loseContext(); host.replaceChildren(); host.classList.remove("is-3d"); },
      };
    };
  })();
  // </fdai-resource-city>
