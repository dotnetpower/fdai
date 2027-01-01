// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // <fdai-resource-map>
  // A map of every resource that a person zooms into: all subscriptions, one subscription, one resource group, one
  // resource. The graphics card draws the squares (WebGL2), a second canvas above it writes the names, and problems
  // are buttons, so that Tab and a screen reader reach them.
  //
  //   const map = window.fdaiResourceMap(host, {
  //     text: { ... },                 the words, see TEXT
  //     icon: (type) => url,           the picture of a type number
  //     inset: () => ({ l, t, r, b }), the part of the host that other panels cover
  //     onView: ({ level, sub, group }) => {},   where the person is now
  //     onPick: (item, by) => {},      a resource was chosen, or null
  //   });                              returns null when this browser has no WebGL2: show the list instead
  //   map.data({ subs: [{ key, name, groups: [{ key, name, items: [n, ...] }] }], state, type, name, note });
  //       state[n] is 0 normal, 1 not reported, 2 stopped, 3 failed or degraded, 4 security; `name` and `note` are functions
  //   map.show(null | (n) => boolean)  leaves only some of them bright
  //   map.fly.all() / .sub(key) / .group(sub, group) / .item(n)
  // The 3D map (fdai-resource-city.js) takes the same data and has the same functions, so a screen can swap them.
  (() => {
    const OK = 0, NONE = 1, STOP = 2, WARN = 3, SEC = 4, ALL = 0, SUB = 1, GROUP = 2, ITEM = 3;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    const LOOK = {
      dark: { back: "#0d1419", sub: "#141e25", group: "#19252d", line: "#2a3a45", hot: "#a4672f", ink: "#dbe5ea", dim: "#93a7b2", warm: "#ffd3a3", far: ["#2f877d", "#3f545d", "#7b8a92", "#ff9838", "#ff5468"], near: ["#1f4a47", "#24343d", "#3b474f", "#4a321b", "#4d222b"], off: "#1b272f", hit: "#5ff0dc" },
      light: { back: "#eef2f4", sub: "#ffffff", group: "#f5f8f9", line: "#ccd6db", hot: "#d58a45", ink: "#1c2a33", dim: "#5a6b75", warm: "#8a4708", far: ["#5fb3a8", "#b9c6cc", "#8d9aa2", "#ef7d14", "#d92f49"], near: ["#d5ece8", "#e6ecef", "#d5dce0", "#ffe3c7", "#ffd9de"], off: "#e6ebee", hit: "#0b8f7f" },
    };
    const hex = (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16) / 255);
    const clamp = (v, a, b) => Math.max(a, Math.min(b, v));

    /** Puts `items` (with a weight `v`) into a box, as near to squares as possible. */
    function tile(items, x, y, w, h) {
      const all = [...items].sort((a, b) => b.v - a.v), k = (w * h) / (all.reduce((s, o) => s + o.v, 0) || 1);
      for (let i = 0; i < all.length;) {
        const side = Math.min(w, h), start = i; let sum = 0, best = Infinity;
        for (; i < all.length; i++) {
          const next = sum + all[i].v * k, big = all[start].v * k, small = all[i].v * k, worst = Math.max((side * side * big) / (next * next), (next * next) / (side * side * small));
          if (worst > best) break;
          best = worst; sum = next;
        }
        const deep = sum / side; let at = 0;
        for (let j = start; j < i; j++) {
          const len = (all[j].v * k) / deep;
          Object.assign(all[j], w >= h ? { x, y: y + at, w: deep, h: len } : { x: x + at, y, w: len, h: deep }); at += len;
        }
        if (w >= h) { x += deep; w -= deep; } else { y += deep; h -= deep; }
      }
    }

    /** What the 3D map shares with this one. */
    const shared3d = { tile, LOOK };

    const HEAD = `#version 300 es
precision highp float;
uniform vec3 u_cam; uniform vec2 u_view; uniform float u_dpr;
vec4 onScreen(vec2 p){ vec2 c = p / u_view * 2. - 1.; return vec4(c.x, -c.y, 0., 1.); }
vec2 corner(){ return vec2(gl_VertexID & 1, gl_VertexID >> 1); }`;
    const ROUND = `float edge(vec2 p, vec2 s, float r){ vec2 d = abs(p - s * .5) - s * .5 + r; return length(max(d, 0.)) + min(max(d.x, d.y), 0.) - r; }`;
    const CELL_V = `${HEAD}
layout(location=0) in vec3 a_at; layout(location=1) in uvec4 a_kind; layout(location=2) in uint a_on;
uniform float u_least, u_found; uniform int u_focus; uniform float u_dim;
out vec2 v_p; flat out float v_s; flat out float v_q; flat out uint v_state; flat out uint v_type; flat out uint v_on; flat out float v_soft;
void main(){
  float q = a_at.z * u_cam.z, gap = clamp(q * .09, min(.35, q * .2), 7.), s = max(q - gap, a_on > 0u ? max(u_least, u_found) : u_least);
  vec2 mid = (a_at.xy + a_at.z * .5) * u_cam.z + u_cam.xy, p = mid + (corner() - .5) * (s + 2.);
  v_p = (corner() - .5) * (s + 2.) + s * .5; v_s = s; v_q = q; v_state = a_kind.x; v_type = a_kind.y; v_on = a_on;
  int sub = int(a_kind.z) + int(a_kind.w) * 256; v_soft = u_focus >= 0 && sub != u_focus ? u_dim : 1.;
  gl_Position = onScreen(p);
}`;
    const CELL_F = `#version 300 es
precision highp float;
uniform vec3 u_far[5], u_near[5], u_off, u_ink, u_hit; uniform float u_found; uniform sampler2D u_icons; uniform vec2 u_tiles; uniform float u_dpr;
in vec2 v_p; flat in float v_s; flat in float v_q; flat in uint v_state; flat in uint v_type; flat in uint v_on; flat in float v_soft; out vec4 o;
${ROUND}
void main(){
  float d = edge(v_p, vec2(v_s), min(9., v_s * .12)), a = clamp(.5 - d * u_dpr, 0., 1.); if (a <= 0.) discard;
  bool hot = v_state > 2u; float close = smoothstep(11., 17., v_q), card = smoothstep(88., 104., v_q);
  vec3 far = u_found > 0. && v_on > 0u && !hot ? mix(u_hit, u_far[v_state], close) : u_far[v_state], c = mix(far, u_near[v_state], close); float see = 1.;
  if (v_on == 0u) { c = u_off; see = .35; a *= .15 + close * .85; }
  if (close > 0.) {
    float big = mix(v_s * .62, v_s * .27, card); vec2 from = mix(vec2((v_s - big) * .5), vec2(v_s * .09), card), t = (v_p - from) / big;
    if (t.x > 0. && t.y > 0. && t.x < 1. && t.y < 1.) {
      vec2 cell = vec2(float(v_type % uint(u_tiles.x)), float(v_type / uint(u_tiles.x)));
      vec4 i = textureGrad(u_icons, (cell + .06 + t * .88) / u_tiles, dFdx(v_p) * .88 / big / u_tiles, dFdy(v_p) * .88 / big / u_tiles);
      c = mix(c, i.rgb / max(i.a, .001), i.a * close * see);
    }
    if (v_on > 0u) { float line = hot ? 2.5 : 1.; c = mix(c, far, clamp((d + line) * u_dpr + .5, 0., 1.) * (hot ? 1. : .55) * close); }
  }
  if (v_on == 2u) c = mix(c, u_ink, clamp((d + 3.) * u_dpr + .5, 0., 1.));
  o = vec4(c, 1.) * a * v_soft;
}`;
    const GLOW_V = `${HEAD}
layout(location=0) in vec3 a_at; layout(location=1) in uvec4 a_kind; layout(location=2) in uint a_on;
uniform int u_focus; uniform float u_dim; out vec2 v_p; flat out uint v_state; flat out float v_see;
void main(){
  float q = a_at.z * u_cam.z, r = q * .5 + clamp(q * .5, 9., 26.); v_p = corner() * 2. - 1.; v_state = a_kind.x;
  int sub = int(a_kind.z) + int(a_kind.w) * 256; v_see = a_on == 0u ? 0. : u_focus >= 0 && sub != u_focus ? u_dim : 1.;
  gl_Position = onScreen((a_at.xy + a_at.z * .5) * u_cam.z + u_cam.xy + v_p * r * 1.25);
}`;
    const GLOW_F = `#version 300 es
precision highp float; uniform vec3 u_far[5]; in vec2 v_p; flat in uint v_state; flat in float v_see; out vec4 o;
void main(){ float a = pow(max(0., 1. - length(v_p)), 1.6) * .62 * v_see; o = vec4(u_far[v_state] * a, a); }`;
    const BOX_V = `${HEAD}
layout(location=0) in vec4 a_box; layout(location=1) in vec4 a_look; uniform int u_focus; uniform float u_dim;
out vec2 v_p; flat out vec2 v_s; flat out vec4 v_look; flat out float v_see;
void main(){
  float gap = a_look.x > .5 ? clamp(u_cam.z * .8, .4, 4.) : 2.; vec2 s = a_box.zw * u_cam.z - gap * 2.;
  v_p = corner() * s; v_s = s; v_look = a_look; v_see = (a_look.x > .5 ? smoothstep(10., 26., min(s.x, s.y)) : 1.) * (u_focus >= 0 && int(a_look.z) != u_focus ? u_dim : 1.);
  gl_Position = s.x <= 0. || s.y <= 0. ? vec4(2., 2., 0., 1.) : onScreen(a_box.xy * u_cam.z + u_cam.xy + gap + v_p);
}`;
    const BOX_F = `#version 300 es
precision highp float; uniform vec3 u_sub, u_group, u_line, u_hot; uniform float u_dpr;
in vec2 v_p; flat in vec2 v_s; flat in vec4 v_look; flat in float v_see; out vec4 o;
${ROUND}
void main(){
  float d = edge(v_p, v_s, min(8., min(v_s.x, v_s.y) * .12)), a = clamp(.5 - d * u_dpr, 0., 1.);
  bool hot = v_look.y > .5; vec3 c = mix(v_look.x > .5 ? u_group : u_sub, hot ? u_hot : u_line, clamp((d + (hot ? 1.5 : 1.)) * u_dpr + .5, 0., 1.));
  o = vec4(c, 1.) * a * v_see;
}`;

    window.fdaiResourceMap = (host, o = {}) => {
      const node = (tag, cls, more) => Object.assign(document.createElement(tag), { className: cls, ...more });
      const base = node("canvas", "rmap-gl"), over = node("canvas", "rmap-text"), pins = node("div", "rmap-pins"), tip = node("div", "rmap-tip", { hidden: true }), mini = node("canvas", "rmap-mini", { hidden: true });
      const gl = o.noGl ? null : base.getContext("webgl2", { antialias: false, alpha: false, powerPreference: "high-performance" });
      if (!gl) return null;
      const pen = over.getContext("2d"), small = mini.getContext("2d");
      host.classList.add("rmap"); host.tabIndex = 0; host.setAttribute("role", "application"); host.append(base, over, pins, mini, tip);
      for (const n of [base, over, mini]) n.setAttribute("aria-hidden", "true");

      let look = LOOK.dark, W = 1, H = 1, dpr = 1, D = null, subs = [], groups = [], order, spot, count = 0, hotCount = 0, cellSize = 1;
      let at = { x: 0, y: 0, z: 1 }, aim = { ...at }, flight = null, frame = 0, last = 0, pace = 60, most = 60;
      let focus = -1, dimNow = 1, picked = -1, hover = -1, links = [], view = { level: ALL, sub: null, group: null }, filter = null;
      let parts = null, icons = null, tiles = [1, 1], lost = false;
      const cost = { draw: [], gap: [], on: false };

      // ---- The graphics card
      function program(v, f) {
        const p = gl.createProgram();
        for (const [kind, text] of [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]]) { const s = gl.createShader(kind); gl.shaderSource(s, text); gl.compileShader(s); gl.attachShader(p, s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) throw new Error(gl.getShaderInfoLog(s)); }
        gl.linkProgram(p); const at = {};
        return { p, u: (n) => (n in at ? at[n] : (at[n] = gl.getUniformLocation(p, n))) };
      }
      function start() {
        parts = { cell: program(CELL_V, CELL_F), glow: program(GLOW_V, GLOW_F), box: program(BOX_V, BOX_F), cells: gl.createBuffer(), on: gl.createBuffer(), hots: gl.createBuffer(), hotOn: gl.createBuffer(), boxes: gl.createBuffer(), all: gl.createVertexArray(), hot: gl.createVertexArray(), frames: gl.createVertexArray() };
        for (const [vao, a, b] of [[parts.all, parts.cells, parts.on], [parts.hot, parts.hots, parts.hotOn]]) {
          gl.bindVertexArray(vao); gl.bindBuffer(gl.ARRAY_BUFFER, a);
          gl.enableVertexAttribArray(0); gl.enableVertexAttribArray(1); gl.enableVertexAttribArray(2);
          for (const i of [0, 1, 2]) gl.vertexAttribDivisor(i, 1);
          gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.vertexAttribIPointer(2, 1, gl.UNSIGNED_BYTE, 1, 0);
        }
        gl.bindVertexArray(parts.frames); gl.bindBuffer(gl.ARRAY_BUFFER, parts.boxes);
        for (const i of [0, 1]) { gl.enableVertexAttribArray(i); gl.vertexAttribPointer(i, 4, gl.FLOAT, false, 32, i * 16); gl.vertexAttribDivisor(i, 1); }
        gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
        icons = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, icons); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
      }
      const point = (vao, buffer, first) => { gl.bindVertexArray(vao); gl.bindBuffer(gl.ARRAY_BUFFER, buffer); gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 16, first * 16); gl.vertexAttribIPointer(1, 4, gl.UNSIGNED_BYTE, 16, first * 16 + 12); };
      const pointOn = (buffer, first) => { gl.bindBuffer(gl.ARRAY_BUFFER, buffer); gl.vertexAttribIPointer(2, 1, gl.UNSIGNED_BYTE, 1, first); };
      /** All pictures of the types in one texture. A picture that cannot be loaded leaves its square empty. */
      async function loadIcons(n) {
        const S = 128, across = 8, down = Math.max(1, Math.ceil(n / across)), sheet = Object.assign(document.createElement("canvas"), { width: S * across, height: S * down }), c = sheet.getContext("2d");
        await Promise.all(Array.from({ length: n }, async (_, i) => {
          const src = o.icon?.(i); if (!src) return;
          const img = new Image(S, S); img.src = src; try { await img.decode(); c.drawImage(img, (i % across) * S + 8, Math.floor(i / across) * S + 8, S - 16, S - 16); } catch { /* the square stays without a picture */ }
        }));
        if (lost) return;
        tiles = [across, down]; gl.bindTexture(gl.TEXTURE_2D, icons); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, sheet); gl.generateMipmap(gl.TEXTURE_2D);
        for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
        wake();
      }

      // ---- Where everything stands
      const room = (more) => { const i = { l: 0, t: 0, r: 0, b: 0, ...o.inset?.(), ...more }; return { x: i.l, y: i.t, w: Math.max(80, W - i.l - i.r), h: Math.max(80, H - i.t - i.b) }; };
      function place() {
        if (!D) return;
        const r = room(), w = r.w, h = r.h;
        // A group with one resource stays large enough to point at, so the size grows more slowly than the number.
        for (const s of subs) { for (const g of s.groups) g.v = g.n ** 0.88 + 3; s.v = s.groups.reduce((a, g) => a + g.v, 0); }
        const low = subs.reduce((a, s) => a + s.v, 0) / Math.max(1, subs.length) * 0.12; for (const s of subs) s.v = Math.max(s.v, low);
        tile(subs, 0, 0, w, h);
        const cells = new ArrayBuffer(count * 16), f = new Float32Array(cells), b = new Uint8Array(cells); cellSize = Infinity;
        let i = 0; const hot = [];
        for (const s of subs) {
          s.head = Math.min(s.h * 0.25, clamp(s.h * 0.13, 17, 24)); const m = Math.min(5, s.w * 0.03);
          tile(s.groups, s.x + m, s.y + s.head, s.w - 2 * m, s.h - s.head - m);
          for (const g of s.groups) {
            g.head = clamp(g.h * 0.115, 1, 17); const e = Math.min(2.4, g.w * 0.05, g.h * 0.05), gw = g.w - 2 * e, gh = g.h - g.head - e;
            let c = 1, q = 0;
            for (let t = Math.max(1, Math.floor(Math.sqrt((g.n * gw) / gh)) - 1), end = t + 4; t < end; t++) { const now = Math.min(gw / t, gh / Math.ceil(g.n / t)); if (now > q) { q = now; c = t; } }
            q = Math.min(q, 46); g.c = c; g.q = q; g.ix = g.x + (g.w - Math.min(c, g.n) * q) / 2; g.iy = g.y + g.head; g.first = i; cellSize = Math.min(cellSize, q);
            g.items.forEach((n, k) => {
              const j = i * 4; f[j] = g.ix + (k % c) * q; f[j + 1] = g.iy + Math.floor(k / c) * q; f[j + 2] = q;
              b[i * 16 + 12] = D.state[n]; b[i * 16 + 13] = D.type[n]; b[i * 16 + 14] = s.i & 255; b[i * 16 + 15] = s.i >> 8;
              order[i] = n; spot[n] = i; if (D.state[n] >= WARN) hot.push(i); i++;
            });
          }
          s.first = s.groups[0]?.first ?? i; s.last = i;
        }
        hotCount = hot.length; const hots = new Uint8Array(hotCount * 16), all = new Uint8Array(cells); hot.forEach((k, j) => hots.set(all.subarray(k * 16, k * 16 + 16), j * 16)); D.hot = hot;
        most = 190 / Math.min(46, cellSize || 46);
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.cells); gl.bufferData(gl.ARRAY_BUFFER, cells, gl.STATIC_DRAW);
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.hots); gl.bufferData(gl.ARRAY_BUFFER, hots, gl.STATIC_DRAW);
        const boxes = new Float32Array((subs.length + groups.length) * 8); let k = 0;
        for (const s of subs) { boxes.set([s.x, s.y, s.w, s.h, 0, s.hot ? 1 : 0, s.i, 0], k); k += 8; }
        for (const g of groups) { boxes.set([g.x, g.y, g.w, g.h, 1, g.hot ? 1 : 0, g.sub.i, 0], k); k += 8; }
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.boxes); gl.bufferData(gl.ARRAY_BUFFER, boxes, gl.STATIC_DRAW);
        flags(); drawMini();
      }
      /** Which resources are bright: 0 not, 1 yes, 2 the chosen one. */
      function flags() {
        const on = new Uint8Array(count); let n = 0;
        for (const g of groups) g.on = 0;
        for (const g of groups) for (let k = 0; k < g.n; k++) { const i = g.first + k; if (!filter || filter(order[i])) { on[i] = 1; g.on++; n++; } }
        if (picked >= 0) on[spot[picked]] = 2;
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.on); gl.bufferData(gl.ARRAY_BUFFER, on, gl.DYNAMIC_DRAW);
        gl.bindBuffer(gl.ARRAY_BUFFER, parts.hotOn); gl.bufferData(gl.ARRAY_BUFFER, Uint8Array.from(D.hot, (i) => on[i]), gl.DYNAMIC_DRAW);
        D.on = on; return n;
      }

      // ---- Moving
      const home = () => { const r = room(); return { x: r.x, y: r.y, z: 1 }; };
      function fitTo(b, pad = 10) { const r = room(), z = Math.min((r.w - 2 * pad) / b.w, (r.h - 2 * pad) / b.h, most); return { z, x: r.x + (r.w - b.w * z) / 2 - b.x * z, y: r.y + (r.h - b.h * z) / 2 - b.y * z }; }
      function hold(c) { // the map never leaves the window
        const r = room(), z = clamp(c.z, 0.8, most), w = r.w * z, h = r.h * z, k = 0.45;
        return { z, x: clamp(c.x, r.x + r.w * (1 - k) - w, r.x + r.w * k), y: clamp(c.y, r.y + r.h * (1 - k) - h, r.y + r.h * k) };
      }
      function wake() { if (!frame && !lost) { last = 0; frame = requestAnimationFrame(tick); } }
      function glide(to, ms = 60) { flight = null; aim = hold({ ...aim, ...to }); pace = ms; if (!ms || reduced.matches) at = { ...aim }; wake(); }
      function zoom(by, x, y, ms = 60) { const r = room(); x ??= r.x + r.w / 2; y ??= r.y + r.h / 2; const from = flight ? at : aim, z = clamp(from.z * by, 0.8, most); glide({ z, x: x - (x - from.x) * (z / from.z), y: y - (y - from.y) * (z / from.z) }, ms); }
      function pan(dx, dy, ms = 60) { const from = flight ? at : aim; glide({ ...from, x: from.x + dx, y: from.y + dy }, ms); }
      /** A flight goes up a little, across, and down again, so that the person keeps the overview (van Wijk and Nuij). */
      function flyTo(to) {
        if (reduced.matches) return glide(to, 0);
        const r = room(), mx = r.x + r.w / 2, my = r.y + r.h / 2, of = (c) => [(mx - c.x) / c.z, (my - c.y) / c.z, r.w / c.z], a = of(at), b = of(to);
        const dx = b[0] - a[0], dy = b[1] - a[1], d2 = dx * dx + dy * dy, p = 1.35, p2 = p * p, p4 = p2 * p2; let S, go;
        if (d2 < 1e-6) { S = Math.log(b[2] / a[2]) / p; go = (s) => [a[0] + (s / (S || 1)) * dx, a[1] + (s / (S || 1)) * dy, a[2] * Math.exp(p * s)]; } else {
          const d = Math.sqrt(d2), f = (w, sign) => { const v = (b[2] ** 2 - a[2] ** 2 + sign * p4 * d2) / (2 * w * p2 * d); return Math.log(Math.sqrt(v * v + 1) - v); }, r0 = f(a[2], 1), r1 = f(b[2], -1), c0 = Math.cosh(r0); S = (r1 - r0) / p;
          go = (s) => { const u = (a[2] / (p2 * d)) * (c0 * Math.tanh(p * s + r0) - Math.sinh(r0)); return [a[0] + u * dx, a[1] + u * dy, (a[2] * c0) / Math.cosh(p * s + r0)]; };
        }
        const ms = clamp(Math.abs(S) * 330, 260, 900), t0 = performance.now(); aim = { ...to };
        flight = (t) => { const k = Math.min(1, Math.max(0, t - t0) / ms), e = k < 0.5 ? 4 * k ** 3 : 1 - (-2 * k + 2) ** 3 / 2; if (k >= 1) { at = { ...to }; return false; } const [cx, cy, w] = go(e * S), z = r.w / w; at = { z, x: mx - cx * z, y: my - cy * z }; return true; };
        wake();
      }
      const cellBox = (n) => { const i = spot[n], g = groups[groupOf(i)], k = i - g.first; return { x: g.ix + (k % g.c) * g.q, y: g.iy + Math.floor(k / g.c) * g.q, w: g.q, h: g.q, g }; };
      function groupOf(i) { let a = 0, b = groups.length - 1; while (a < b) { const m = (a + b + 1) >> 1; if (groups[m].first <= i) a = m; else b = m - 1; } return a; }
      const fly = {
        all: () => flyTo(home()), sub: (s) => flyTo(fitTo(s)), group: (g) => { // large enough to read the names, also when a large group then needs moving
          const to = fitTo(g), z = clamp(118 / g.q, to.z, to.z * 1.5), r = room(); if (z > to.z) { to.z = z; to.x = g.w * z > r.w ? r.x + 8 - g.x * z : r.x + (r.w - g.w * z) / 2 - g.x * z; to.y = r.y + 8 - g.y * z; } flyTo(to);
        },
        item: (n) => { const b = cellBox(n), r = room(o.cover?.()), z = Math.min(most, 132 / b.w); flyTo({ z, x: r.x + r.w / 2 - (b.x + b.w / 2) * z, y: r.y + r.h / 2 - (b.y + b.h / 2) * z }); },
      };

      // ---- One picture
      const seen = (b) => b.x * at.z + at.x < W && b.y * at.z + at.y < H && (b.x + b.w) * at.z + at.x > 0 && (b.y + b.h) * at.z + at.y > 0;
      function tick(t) {
        frame = 0; if (lost || !D) return;
        const step = last ? Math.min(40, t - last) : 16; if (cost.on && last) cost.gap.push(t - last); last = t; let busy = false;
        if (flight) { busy = flight(t); if (!busy) flight = null; } else {
          const k = 1 - Math.exp(-step / pace), dx = aim.x - at.x, dy = aim.y - at.y, dz = aim.z - at.z;
          if (Math.abs(dx) + Math.abs(dy) < 0.4 && Math.abs(dz) < 0.0008 * at.z) at = { ...aim }; else { at = { x: at.x + dx * k, y: at.y + dy * k, z: at.z + dz * k }; busy = true; }
        }
        locate(); const dim = view.sub ? 0.34 : 1; if (Math.abs(dim - dimNow) > 0.01) { dimNow += (dim - dimNow) * (1 - Math.exp(-step / 90)); busy = true; } else dimNow = dim;
        if (dimNow === 1 && !view.sub) focus = -1;
        const from = performance.now(); draw(); if (cost.on) cost.draw.push(performance.now() - from);
        if (busy) frame = requestAnimationFrame(tick);
      }
      function shared(k) { gl.useProgram(k.p); gl.uniform3f(k.u("u_cam"), at.x, at.y, at.z); gl.uniform2f(k.u("u_view"), W, H); gl.uniform1f(k.u("u_dpr"), dpr); gl.uniform1i(k.u("u_focus"), focus); gl.uniform1f(k.u("u_dim"), dimNow); }
      function draw() {
        if (hover >= 0 && tip.at !== JSON.stringify(at)) hint(-1); // the map moved on: another resource may be under the pointer
        gl.viewport(0, 0, base.width, base.height); gl.clearColor(...hex(look.back), 1); gl.clear(gl.COLOR_BUFFER_BIT);
        const { cell, glow, box } = parts, far = look.far.flatMap(hex);
        shared(box); for (const [u, c] of [["u_sub", look.sub], ["u_group", look.group], ["u_line", look.line], ["u_hot", look.hot]]) gl.uniform3fv(box.u(u), hex(c));
        gl.bindVertexArray(parts.frames); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, subs.length + groups.length);
        shared(cell); gl.uniform3fv(cell.u("u_far[0]"), far); gl.uniform3fv(cell.u("u_near[0]"), look.near.flatMap(hex)); gl.uniform3fv(cell.u("u_off"), hex(look.off)); gl.uniform3fv(cell.u("u_ink"), hex(look.ink));
        gl.uniform2f(cell.u("u_tiles"), ...tiles); gl.uniform1f(cell.u("u_least"), 0); gl.uniform1f(cell.u("u_found"), filter ? 5.5 : 0); gl.uniform3fv(cell.u("u_hit"), hex(look.hit)); gl.bindTexture(gl.TEXTURE_2D, icons);
        // Only what is in the window is drawn: neighbours in one run.
        const near = at.z > 1.6; let a = -1, b = -1;
        const run = () => { if (b > a && a >= 0) { point(parts.all, parts.cells, a); pointOn(parts.on, a); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, b - a); } };
        for (const s of subs) { if (!seen(s)) continue; for (const g of near ? s.groups : [{ first: s.first, n: s.last - s.first }]) { if (near && !seen(g)) continue; if (g.first !== b) { run(); a = g.first; } b = g.first + g.n; } } run();
        if (hotCount) {
          shared(glow); gl.uniform3fv(glow.u("u_far[0]"), far); point(parts.hot, parts.hots, 0); pointOn(parts.hotOn, 0); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, hotCount);
          gl.useProgram(cell.p); gl.uniform1f(cell.u("u_least"), 4.5); gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, hotCount);
        }
        write(); markers(); if (!mini.hidden) frameMini();
      }

      // ---- Names
      const FONT = getComputedStyle(host).fontFamily, widths = new Map();
      const font = (px, bold) => `${bold ? 600 : 400} ${px}px ${FONT}`;
      const wide = (t, px, bold) => { const k = (bold ? "b" : "n") + t; let w = widths.get(k); if (w === undefined) { if (widths.size > 20000) widths.clear(); pen.font = font(20, bold); w = pen.measureText(t).width / 20; widths.set(k, w); } return w * px; };
      function cut(t, room, px, bold) {
        const w = wide(t, px, bold); if (w <= room) return t;
        const n = Math.floor((t.length * (room - px * 0.9)) / w); return n < 3 ? "" : `${t.slice(0, n).trimEnd()}…`;
      }
      const say = (t, x, y, px, color, bold, right) => { if (!t) return; pen.font = font(px, bold); pen.fillStyle = color; pen.textAlign = right ? "right" : "left"; pen.fillText(t, x, y); };
      function write() {
        pen.setTransform(dpr, 0, 0, dpr, 0, 0); pen.clearRect(0, 0, W, H); pen.textBaseline = "middle"; const z = at.z;
        for (const s of subs) {
          if (!seen(s)) continue;
          pen.globalAlpha = focus >= 0 && s.i !== focus ? Math.max(0.45, dimNow) : 1;
          const x = s.x * z + at.x, y = s.y * z + at.y, w = s.w * z, head = s.head * z, px = clamp(head * 0.52, 11, 20);
          if (head >= 9 && w > 44) {
            const left = Math.max(x, 0) + Math.min(12, w * 0.05) + 2, end = Math.min(x + w, W) - 12, note = w > 230 ? o.text.count(s.n) : "", more = note ? wide(note, 12.5) + 16 : 0;
            say(cut(s.name, end - left - more, px, true), left, y + head / 2 + 1, px, s.hot ? look.warm : look.ink, true);
            if (more && end - left > more + 60) say(note, end, y + head / 2 + 1, 12.5, look.dim, false, true);
          }
          for (const g of s.groups) {
            const gh = g.head * z; if (gh < 11 && g.q * z < 92) continue; if (!seen(g)) continue;
            const gx = g.x * z + at.x, gy = g.y * z + at.y, gw = g.w * z, gp = clamp(gh * 0.6, 10.5, 15);
            if (gh >= 11 && gw > 40) { const num = String(g.n), l = Math.max(gx, 0) + 7, e = Math.min(gx + gw, W) - 9; const nw = gw > 90 ? wide(num, 11.5) + 8 : 0; say(cut(g.name, e - l - nw, gp, true), l, gy + gh / 2 + 1.5, gp, g.hot ? look.warm : look.ink, true); if (nw) say(num, e, gy + gh / 2 + 1.5, 11.5, look.dim, false, true); }
            const q = g.q * z; if (q < 92) continue;
            const r0 = Math.max(0, Math.floor((-at.y / z - g.iy) / g.q)), r1 = Math.min(Math.ceil(g.n / g.c), Math.ceil(((H - at.y) / z - g.iy) / g.q)), c0 = Math.max(0, Math.floor((-at.x / z - g.ix) / g.q)), c1 = Math.min(g.c, Math.ceil(((W - at.x) / z - g.ix) / g.q));
            const keep = pen.globalAlpha, fade = clamp((q - 102) / 12, 0, 1);
            for (let r = r0; r < r1; r++) for (let c = c0; c < c1; c++) {
              const k = r * g.c + c; if (k >= g.n) break;
              const i = g.first + k, n = order[i], cx = (g.ix + c * g.q) * z + at.x + q * 0.045 + q * 0.08, cy = (g.iy + r * g.q) * z + at.y, st = D.state[n], len = q * 0.78, p = clamp(q * 0.085, 10.5, 14.5);
              pen.globalAlpha = keep * fade * (D.on[i] ? 1 : 0.35);
              say(cut(D.name(n), len, p, true), cx, cy + q * 0.5, p, look.ink, true); say(cut(D.kind(n), len, p - 1), cx, cy + q * 0.65, p - 1, look.dim);
              pen.fillStyle = look.far[st]; pen.beginPath(); pen.arc(cx + 4, cy + q * 0.82, 4, 0, 7); pen.fill(); say(cut(D.note(n), len - 14, p - 0.5, st >= WARN), cx + 14, cy + q * 0.82, p - 0.5, st >= WARN ? look.warm : look.dim, st >= WARN);
            }
            pen.globalAlpha = keep;
          }
        }
        pen.globalAlpha = 1; if (picked >= 0 && links.length) wires();
      }
      function wires() {
        const mid = (n) => { const b = cellBox(n); return [(b.x + b.w / 2) * at.z + at.x, (b.y + b.h / 2) * at.z + at.y, (b.w * at.z) / 2]; }, [x, y] = mid(picked);
        for (const n of links) {
          const [a, b, h] = mid(n), hot = D.state[n] >= WARN, bend = Math.min(90, Math.hypot(a - x, b - y) * 0.22);
          pen.strokeStyle = hot ? look.far[WARN] : look.far[OK]; pen.lineWidth = hot ? 3 : 2; pen.beginPath(); pen.moveTo(x, y); pen.quadraticCurveTo((x + a) / 2 + (y - b) / (Math.hypot(a - x, b - y) || 1) * bend, (y + b) / 2 + (a - x) / (Math.hypot(a - x, b - y) || 1) * bend, a, b); pen.stroke();
          pen.lineWidth = 2; pen.strokeRect(a - h + 1, b - h + 1, 2 * h - 2, 2 * h - 2);
        }
      }

      // ---- Problems that show from far away
      const pool = new Map();
      function markers() {
        const now = new Map();
        for (const s of subs) {
          if (!s.hot || !seen(s)) continue;
          const split = Math.min(s.w, s.h) * at.z > Math.min(W, H) * 0.6;
          for (const b of split ? s.groups : [s]) {
            if (!b.hot || !seen(b)) continue;
            if (split && b.q * at.z > 19) continue; // from here on the square itself is easy to see
            const n = split ? b.hot : s.hot, on = filter ? (split ? b : s).hots.filter((k) => D.on[k]).length : n; if (on) now.set(split ? `g${b.first}` : `s${b.i}`, { b, on, split });
          }
        }
        for (const [k, el] of pool) if (!now.has(k)) { el.remove(); pool.delete(k); }
        for (const [k, { b, on, split }] of now) {
          let el = pool.get(k);
          if (!el) { el = node("button", "rmap-pin", { type: "button" }); el.append(node("i", ""), node("span", "")); el.addEventListener("click", (e) => { e.stopPropagation(); if (b.groups) fly.sub(b); else fly.group(b); }); pool.set(k, el); pins.append(el); }
          if (el.dataset.n !== String(on)) { el.dataset.n = on; el.lastChild.textContent = on; el.classList.toggle("is-sec", b.sec > 0); el.setAttribute("aria-label", o.text.pin(b.name, on)); }
          el.classList.toggle("is-small", split); el.style.transform = `translate(${(b.hx * at.z + at.x).toFixed(1)}px,${(b.hy * at.z + at.y).toFixed(1)}px)`;
        }
      }
      function drawMini() {
        const r = room(), w = 190, h = clamp((w * r.h) / r.w, 60, 150); mini.width = w * 2; mini.height = h * 2; mini.style.width = `${w}px`; mini.style.height = `${h}px`; mini.k = [(w - 6) / r.w, (h - 6) / r.h];
        const c = document.createElement("canvas"); c.width = mini.width; c.height = mini.height; const p = c.getContext("2d"); p.scale(2, 2);
        for (const s of subs) { p.fillStyle = s.hot ? (s.sec ? look.far[SEC] : look.far[WARN]) : look.far[OK]; p.globalAlpha = s.hot ? 0.85 : 0.4; p.fillRect(3 + s.x * mini.k[0], 3 + s.y * mini.k[1], Math.max(1, s.w * mini.k[0] - 1), Math.max(1, s.h * mini.k[1] - 1)); }
        mini.still = c;
      }
      function frameMini() {
        const [kx, ky] = mini.k, r = room(); small.setTransform(1, 0, 0, 1, 0, 0); small.clearRect(0, 0, mini.width, mini.height); small.drawImage(mini.still, 0, 0); small.scale(2, 2);
        const x = clamp((r.x - at.x) / at.z, 0, r.w), y = clamp((r.y - at.y) / at.z, 0, r.h), w = clamp((r.x + r.w - at.x) / at.z, 0, r.w) - x, h = clamp((r.y + r.h - at.y) / at.z, 0, r.h) - y;
        small.strokeStyle = look.ink; small.lineWidth = 2; small.strokeRect(3 + x * kx - 1, 3 + y * ky - 1, Math.max(7, w * kx), Math.max(7, h * ky));
      }

      // ---- Where the person is
      const under = (x, y) => {
        const wx = (x - at.x) / at.z, wy = (y - at.y) / at.z, has = (b) => wx >= b.x && wy >= b.y && wx < b.x + b.w && wy < b.y + b.h, s = subs.find(has), g = s?.groups.find(has); let n = -1;
        if (g) { const c = Math.floor((wx - g.ix) / g.q), r = Math.floor((wy - g.iy) / g.q), k = r * g.c + c; if (c >= 0 && c < g.c && r >= 0 && k < g.n) n = order[g.first + k]; }
        return { s, g, n };
      };
      function locate() {
        // The chosen resource says where one is while it is in the window; the drawer may cover the middle.
        const r = room(), c = picked >= 0 && cellBox(picked), [px, py] = c ? [(c.x + c.w / 2) * at.z + at.x, (c.y + c.h / 2) * at.z + at.y] : [-1, -1], mine = px > 0 && py > 0 && px < W && py < H && c.g;
        const { s, g } = mine ? { s: mine.sub, g: mine } : under(r.x + r.w / 2, r.y + r.h / 2), large = (b, k) => b && (b.w * at.z > r.w * k || b.h * at.z > r.h * k);
        const sub = at.z > 1.15 && large(s, 0.62) ? s : null, group = sub && large(g, 0.62) ? g : null, level = group ? GROUP : sub ? SUB : ALL;
        if (sub) focus = sub.i;
        if (sub === view.sub && group === view.group) return;
        view = { level, sub, group }; const was = mini.hidden; mini.hidden = level === ALL || o.mini === false; if (was && !mini.hidden) frameMini(); o.onView?.(view);
      }
      /** One step nearer to what is under this point; the last step chooses the resource. */
      function enter(x, y) {
        const { s, g, n } = under(x, y);
        if (!s) return pick(-1);
        if (n >= 0 && (g.q * at.z >= 26 || (view.level === GROUP && view.group === g))) return pick(n, "map");
        if (picked >= 0) pick(-1);
        if (view.sub !== s && Math.max((s.w * at.z) / W, (s.h * at.z) / H) < 0.9 && subs.length > 1) return fly.sub(s);
        if (g) return fly.group(g);
      }
      function up() { if (picked >= 0) pick(-1); else if (view.group && subs.length > 1) fly.sub(view.sub); else fly.all(); }
      function pick(n, by) { if (picked === n) { if (n >= 0) o.onPick?.(n, by); return; } picked = n; links = n >= 0 ? (o.links?.(n) || []) : []; flags(); wake(); o.onPick?.(n < 0 ? null : n, by); }

      // ---- Mouse, fingers and keys
      const fingers = new Map(); let moved = 0, gap = 0;
      const inside = (e) => { const r = host.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
      host.addEventListener("wheel", (e) => {
        if (e.target.closest(".rmap-float")) return;
        if (!e.ctrlKey && !e.metaKey) { window.FdaiParts?.zoomFlash(host); return; } // without the key the page scrolls, as on every diagram
        e.preventDefault(); window.FdaiParts?.zoomKnown();
        const d = e.deltaY * (e.deltaMode ? 33 : 1), [x, y] = inside(e), touchpad = Math.abs(d) < 40; let by = Math.exp(-d * (touchpad ? 0.006 : 0.0024)); if (aim.z * by < 1) by = 1 / aim.z;
        if (by * aim.z <= 1.0001) return glide(home(), 70);
        zoom(by, x, y, touchpad ? 18 : 70);
      }, { passive: false });
      host.addEventListener("pointerdown", (e) => { if (e.button || e.target.closest(".rmap-float, .rmap-mini, button")) return; fingers.set(e.pointerId, [e.clientX, e.clientY]); if (fingers.size === 1) moved = 0; gap = 0; host.focus({ preventScroll: true }); });
      const move = (e) => {
        const was = fingers.get(e.pointerId);
        if (!was) return;
        const dx = e.clientX - was[0], dy = e.clientY - was[1]; fingers.set(e.pointerId, [e.clientX, e.clientY]); moved += Math.abs(dx) + Math.abs(dy);
        if (fingers.size === 1) { if (moved > 5) { host.classList.add("is-dragged"); hint(-1); pan(dx, dy, 0); } } else { const [a, b] = [...fingers.values()], d = Math.hypot(a[0] - b[0], a[1] - b[1]), r = host.getBoundingClientRect(); if (gap) zoom(d / gap, (a[0] + b[0]) / 2 - r.left, (a[1] + b[1]) / 2 - r.top, 0); gap = d; moved = 99; }
      };
      const drop = (e) => { const was = fingers.delete(e.pointerId); gap = 0; if (fingers.size) return; host.classList.remove("is-dragged"); if (was && e.type === "pointerup" && moved <= 5) enter(...inside(e)); };
      addEventListener("pointermove", move); addEventListener("pointerup", drop); addEventListener("pointercancel", drop);
      let miniOn = false; const toMini = (e) => { const r = mini.getBoundingClientRect(), q = room(), x = (e.clientX - r.left - 3) / mini.k[0], y = (e.clientY - r.top - 3) / mini.k[1]; glide({ z: aim.z, x: q.x + q.w / 2 - x * aim.z, y: q.y + q.h / 2 - y * aim.z }, 60); };
      mini.addEventListener("pointerdown", (e) => { miniOn = true; mini.setPointerCapture(e.pointerId); toMini(e); }); mini.addEventListener("pointermove", (e) => miniOn && toMini(e)); mini.addEventListener("pointerup", () => { miniOn = false; });
      function hint(n, x, y) {
        if (n < 0) { tip.hidden = true; hover = -1; host.classList.remove("is-over"); return; }
        if (n !== hover) { hover = n; const b = cellBox(n).g; tip.replaceChildren(node("b", "", { textContent: D.name(n) }), node("span", "", { textContent: `${D.kind(n)} · ${D.note(n)}` }), node("small", "", { textContent: `${b.sub.name} / ${b.name}` })); tip.hidden = false; host.classList.add("is-over"); tip.size = [tip.offsetWidth, tip.offsetHeight]; }
        tip.at = JSON.stringify(at); const [w, h] = tip.size; tip.style.transform = `translate(${x + 18 + w > W ? x - w - 12 : x + 18}px,${y + 18 + h > H ? y - h - 12 : y + 18}px)`;
      }
      host.addEventListener("pointermove", (e) => { if (e.pointerType === "touch" || fingers.size || !D) return; if (e.target.closest(".rmap-float, .rmap-mini, button")) return hint(-1); const [x, y] = inside(e), f = under(x, y); hint(f.g && f.g.q * at.z >= 9 && f.g.q * at.z < 104 ? f.n : -1, x, y); });
      host.addEventListener("pointerleave", () => hint(-1));
      host.addEventListener("keydown", (e) => {
        if (e.ctrlKey || e.metaKey || e.altKey || e.target.closest("input, select, textarea, .rmap-float")) return;
        const r = room(), to = { ArrowLeft: [110, 0], ArrowRight: [-110, 0], ArrowUp: [0, 110], ArrowDown: [0, -110] }[e.key];
        if (to) pan(...to); else if (e.key === "+" || e.key === "=") zoom(1.35); else if (e.key === "-") zoom(1 / 1.35); else if (e.key === "0" || e.key === "Home") fly.all();
        else if (e.key === "Enter" && e.target === host) enter(r.x + r.w / 2, r.y + r.h / 2); else if (e.key === "Escape" && (picked >= 0 || view.level)) up(); else return;
        e.preventDefault(); e.stopPropagation();
      });

      function size() {
        const w = host.clientWidth, h = host.clientHeight; if (!w || !h) return;
        const d = Math.min(2, devicePixelRatio || 1); if (w === W && h === H && d === dpr) return;
        const keep = view; W = w; H = h; dpr = d; for (const c of [base, over]) { c.width = W * dpr; c.height = H * dpr; }
        if (D) { place(); at = aim = keep.group ? fitTo(keep.group) : keep.sub ? fitTo(keep.sub) : home(); aim = { ...at }; flight = null; draw(); }
      }
      base.addEventListener("webglcontextlost", (e) => { e.preventDefault(); lost = true; });
      base.addEventListener("webglcontextrestored", () => { lost = false; start(); if (D) { place(); loadIcons(D.types); } wake(); });
      start(); const watch = new ResizeObserver(size); watch.observe(host); size();

      const api = {
        /** With `keep` the map stays where it is, as after new data of the same scope. */
        data(d, keep) {
          keep = keep && D && at;
          count = d.subs.reduce((a, s) => a + s.groups.reduce((b, g) => b + g.items.length, 0), 0); order = new Uint32Array(count); spot = new Uint32Array(d.state.length); D = null; W = H = 0; size(); D = d; filter = null; picked = -1; links = []; focus = -1; view = { level: ALL, sub: null, group: null }; widths.clear(); pins.replaceChildren(); pool.clear();
          subs = d.subs.map((s, i) => { const r = { key: s.key, name: s.name, i }; r.groups = s.groups.filter((g) => g.items.length).map((g) => ({ key: g.key, name: g.name, items: g.items, n: g.items.length, sub: r })); r.n = r.groups.reduce((a, g) => a + g.n, 0); return r; }).filter((s) => s.n); subs.forEach((s, i) => { s.i = i; });
          for (const s of subs) { s.hot = s.sec = 0; for (const g of s.groups) { g.hot = g.sec = 0; for (const n of g.items) { if (d.state[n] >= WARN) g.hot++; if (d.state[n] === SEC) g.sec++; } s.hot += g.hot; s.sec += g.sec; } }
          groups = []; W ||= 1; H ||= 1; relist(); at = keep ? { ...at } : home(); aim = { ...at }; flight = null; mini.hidden = true; draw(); o.onView?.(view); loadIcons(d.types);
        },
        show(f) { filter = f; const n = flags(); wake(); return n; },
        pick: (n) => pick(n ?? -1, "page"), up, zoom: (by) => zoom(by), glide, pan, fly: { all: fly.all, sub: (k) => { const s = subs.find((x) => x.key === k); if (s) fly.sub(s); return !!s; }, group: (k, j) => { const g = groups.find((x) => x.sub.key === k && x.key === j); if (g) fly.group(g); return !!g; }, item: fly.item },
        theme(name) { look = LOOK[name] || LOOK.dark; host.dataset.look = name; if (D) { drawMini(); wake(); } }, relay() { if (!D) return; relist(); at = aim = view.group ? fitTo(view.group) : view.sub ? fitTo(view.sub) : home(); aim = { ...at }; wake(); },
        view: () => view, colors: () => look.far, cost, camera: () => ({ ...at, W, H, most, cellSize }), draw, gl, finish() { const p = new Uint8Array(4); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, p); },
        /** Where a resource stands in the host, for a test or a panel. */
        where: (n) => { const b = cellBox(n); return { x: (b.x + b.w / 2) * at.z + at.x, y: (b.y + b.h / 2) * at.z + at.y, q: b.w * at.z }; }, busy: () => Boolean(frame),
        stop() { watch.disconnect(); cancelAnimationFrame(frame); lost = true; removeEventListener("pointermove", move); removeEventListener("pointerup", drop); removeEventListener("pointercancel", drop); gl.getExtension("WEBGL_lose_context")?.loseContext(); host.replaceChildren(); },
      };
      /** Layout, and then the middle of the problems of every box. */
      function relist() {
        // The order of the squares follows the layout, so the runs of neighbours stay long.
        place0(); for (const b of [...subs, ...groups]) { b.hx = b.hy = 0; b.hots = []; }
        for (const i of D.hot) { const g = groups[groupOf(i)], k = i - g.first, x = g.ix + ((k % g.c) + 0.5) * g.q, y = g.iy + (Math.floor(k / g.c) + 0.5) * g.q; for (const b of [g, g.sub]) { b.hx += x; b.hy += y; b.hots.push(i); } }
        for (const b of [...subs, ...groups]) if (b.hots.length) { // the pin stands on a problem, the one nearest to the middle of them
          b.hx /= b.hots.length; b.hy /= b.hots.length; let best = Infinity, to = null;
          for (const i of b.hots) { const c = cellBox(order[i]), x = c.x + c.w / 2, y = c.y + c.h / 2, d = (x - b.hx) ** 2 + (y - b.hy) ** 2; if (d < best) { best = d; to = [x, y]; } } [b.hx, b.hy] = to;
        }
      }
      function place0() { groups = subs.flatMap((s) => s.groups); place(); }
      return api;
    };
    window.fdaiResourceMap.shared = shared3d;
  })();
  // </fdai-resource-map>
