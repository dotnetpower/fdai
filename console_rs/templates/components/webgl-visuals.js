// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Pure-Rust Console v1 Catalog Interactive WebGL2 / Canvas / Runtime Specimens
 * Strict invariants:
 * - On-demand event-driven rendering only (zero background frame loops or timers)
 * - Pure DOM API rendering only (textContent + createElement, zero HTML string sinks)
 * - Automatic WebGL2 -> WebGL1 -> Canvas 2D fallback + instant Light/Dark theme sync
 */
(function initCatalogPureRustVisuals() {
  "use strict";
  var doc = document;
  var rootEl = doc.getElementById("catWebglStudioRoot");
  if (!rootEl) return;

  function isDark() {
    return doc.documentElement.getAttribute("data-theme") === "dark";
  }

  function themePalette() {
    var dark = isDark();
    return {
      dark: dark,
      bg: dark ? "#0f141c" : "#f7f9fc",
      grid: dark ? "rgba(148,163,184,0.14)" : "rgba(15,23,42,0.08)",
      text: dark ? "#e5edf6" : "#16202e",
      soft: dark ? "#9fb0c6" : "#53647a",
      edge: dark ? "rgba(148,163,184,0.34)" : "rgba(71,85,105,0.28)",
      edgeHi: dark ? "rgba(56,189,248,0.88)" : "rgba(14,116,144,0.85)",
      card: dark ? "#141b26" : "#ffffff",
      live: dark ? "#2dd4bf" : "#0f766e",
      sre: dark ? "#f59e0b" : "#b45309",
      sec: dark ? "#fb7185" : "#be123c",
      human: dark ? "#a78bfa" : "#6d28d9",
      auto: dark ? "#38bdf8" : "#0369a1"
    };
  }

  function hexToRgba(hex, alpha) {
    var clean = String(hex || "#64748b").replace("#", "");
    if (clean.length !== 6) return [0.4, 0.5, 0.6, alpha];
    return [
      parseInt(clean.slice(0, 2), 16) / 255,
      parseInt(clean.slice(2, 4), 16) / 255,
      parseInt(clean.slice(4, 6), 16) / 255,
      alpha
    ];
  }

  function compileShader(gl, type, source) {
    var sh = gl.createShader(type);
    if (!sh) return null;
    gl.shaderSource(sh, source);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      gl.deleteShader(sh);
      return null;
    }
    return sh;
  }

  function buildProgram(gl, vsSrc, fsSrc) {
    var vs = compileShader(gl, gl.VERTEX_SHADER, vsSrc);
    var fs = compileShader(gl, gl.FRAGMENT_SHADER, fsSrc);
    if (!vs || !fs) return null;
    var prog = gl.createProgram();
    if (!prog) return null;
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
      gl.deleteProgram(prog);
      return null;
    }
    return prog;
  }

  /* =========================================================================
   * 1. WebGL2 Ontology Data Lineage (3-Level Semantic Zoom DAG)
   * ========================================================================= */
  var linStage = doc.getElementById("catLinStage");
  var linCanvas = doc.getElementById("catLinWebglCanvas");
  var linLabelCanvas = doc.getElementById("catLinLabelCanvas");
  var linEngineBadge = doc.getElementById("catLinEngineBadge");
  var linLodBadge = doc.getElementById("catLinLodBadge");
  var linSelName = doc.getElementById("catLinSelectedName");
  var linSelMeta = doc.getElementById("catLinSelectedMeta");

  var LIN_NODES = [
    // Column 0: Source (#0ea5e9)
    { id: "src-arg", label: "Azure Resource Graph", sub: "3개 구독", meta: "수집 원천 · 3개 구독 · 실시간 스냅샷", x: -0.84, y: -0.26, col: "#0ea5e9", minLod: 1, kids: 3, parent: null },
    { id: "src-mon", label: "Azure Monitor", sub: "메트릭 · 로그", meta: "수집 원천 · 메트릭/로그 스트림", x: -0.84, y: 0.28, col: "#0ea5e9", minLod: 1, kids: 2, parent: null },
    // Column 1: Snapshot (#6366f1)
    { id: "snap-muninn", label: "Muninn 스냅샷", sub: "2,213건", meta: "스냅샷 · 2,213개 정규화 객체 · 신선도 99.2%", x: -0.43, y: 0.0, col: "#6366f1", minLod: 1, kids: 6, parent: null },
    // Column 2: Domain / Resource Types (#8b5cf6)
    { id: "dom-comp", label: "Compute · AKS", sub: "142건", meta: "도메인 유형 · 클러스터/노드풀 142개", x: -0.02, y: -0.44, col: "#8b5cf6", minLod: 1, kids: 4, parent: "snap-muninn" },
    { id: "dom-net", label: "Network · Edge", sub: "86건", meta: "도메인 유형 · VNet/Gateway 86개", x: -0.02, y: 0.0, col: "#8b5cf6", minLod: 1, kids: 3, parent: "snap-muninn" },
    { id: "dom-sec", label: "Identity · Vault", sub: "119건", meta: "도메인 유형 · Key Vault/MI 119개", x: -0.02, y: 0.44, col: "#8b5cf6", minLod: 1, kids: 3, parent: "snap-muninn" },
    // Column 3: Individual Resources (#10b981) shown on LOD >= 2 / 3
    { id: "res-aks", label: "aks-example-01", sub: "AKS · 정상", meta: "개별 리소스 · 정상 관측 · 1-Hop 연결 6건", x: 0.41, y: -0.46, col: "#10b981", minLod: 2, kids: 0, parent: "dom-comp" },
    { id: "res-pg", label: "pg-example-01", sub: "PostgreSQL", meta: "개별 리소스 · 커넥션 풀 안정 · 정책 검증됨", x: 0.41, y: -0.14, col: "#10b981", minLod: 2, kids: 0, parent: "dom-comp" },
    { id: "res-gw", label: "edge-gw-01", sub: "WAF 활성", meta: "개별 리소스 · WAF 정책 활성", x: 0.41, y: 0.16, col: "#10b981", minLod: 3, kids: 0, parent: "dom-net" },
    { id: "res-kv", label: "kv-example-01", sub: "Key Vault", meta: "개별 리소스 · 임시 접근 예외 만료 추적", x: 0.41, y: 0.46, col: "#10b981", minLod: 2, kids: 0, parent: "dom-sec" },
    // Column 4: Audit & Control (#f59e0b)
    { id: "ctl-forseti", label: "Forseti 판정", sub: "Rego 규칙", meta: "감사·제어 · Rego 규칙 기반 정책 검증", x: 0.84, y: -0.22, col: "#f59e0b", minLod: 1, kids: 0, parent: null },
    { id: "ctl-saga", label: "Saga 운영 이력", sub: "해시 체인", meta: "감사·제어 · 변경 불가 해시 체인 기록", x: 0.84, y: 0.26, col: "#f59e0b", minLod: 1, kids: 0, parent: null }
  ];

  var LIN_EDGES = [
    ["src-arg", "snap-muninn"], ["src-mon", "snap-muninn"],
    ["snap-muninn", "dom-comp"], ["snap-muninn", "dom-net"], ["snap-muninn", "dom-sec"],
    // L1 direct edges when L2/L3 resources are folded
    ["dom-comp", "ctl-forseti", 1], ["dom-net", "ctl-forseti", 1], ["dom-sec", "ctl-saga", 1],
    // L2/L3 expanded edges
    ["dom-comp", "res-aks", 2], ["dom-comp", "res-pg", 2],
    ["dom-net", "res-gw", 3], ["dom-net", "res-aks", 2],
    ["dom-sec", "res-kv", 2],
    ["res-aks", "ctl-forseti", 2], ["res-pg", "ctl-forseti", 2], ["res-gw", "ctl-forseti", 3],
    ["res-kv", "ctl-saga", 2], ["ctl-forseti", "ctl-saga", 1]
  ];

  var linState = {
    lod: 1,
    zoom: 1.0,
    panX: 0,
    panY: 0,
    selectedId: "snap-muninn",
    backend: "2d",
    gl: null,
    edgeProg: null,
    nodeProg: null,
    dragging: false,
    lastX: 0,
    lastY: 0,
    renderedCards: []
  };

  function initLinWebGl() {
    if (!linCanvas) return;
    var gl = null;
    try {
      gl = linCanvas.getContext("webgl2", { antialias: true, alpha: true, powerPreference: "high-performance" });
    } catch (_e) {
      gl = null;
    }
    if (gl) {
      var edgeVs = "#version 300 es\nin vec2 a_pos;\nin vec4 a_col;\nout vec4 v_col;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); v_col = a_col; }";
      var edgeFs = "#version 300 es\nprecision mediump float;\nin vec4 v_col;\nout vec4 o_col;\nvoid main(){ o_col = v_col; }";
      var nodeVs = "#version 300 es\nin vec2 a_pos;\nin vec4 a_col;\nin float a_size;\nout vec4 v_col;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); gl_PointSize = a_size; v_col = a_col; }";
      var nodeFs = "#version 300 es\nprecision mediump float;\nin vec4 v_col;\nout vec4 o_col;\nvoid main(){ vec2 c = gl_PointCoord - vec2(0.5); float d = length(c); if(d > 0.5) discard; float a = smoothstep(0.5, 0.2, d); o_col = vec4(v_col.rgb, v_col.a * a); }";
      var ep = buildProgram(gl, edgeVs, edgeFs);
      var np = buildProgram(gl, nodeVs, nodeFs);
      if (ep && np) {
        linState.gl = gl;
        linState.edgeProg = ep;
        linState.nodeProg = np;
        linState.backend = "webgl2";
      }
    }
    if (linEngineBadge) {
      linEngineBadge.replaceChildren();
      var dot = doc.createElement("span");
      dot.className = "cat-legend-dot";
      dot.style.background = "var(--sig-live)";
      linEngineBadge.appendChild(dot);
      linEngineBadge.appendChild(doc.createTextNode(linState.backend === "webgl2" ? "WebGL2 셰이더 활성" : "Canvas 2D 폴백"));
    }
  }

  function visibleLinNodes() {
    return LIN_NODES.filter(function (n) { return n.minLod <= linState.lod; });
  }

  function linCardSize(n) {
    if (linState.lod === 1) return { w: 168, h: 52 };
    return n.minLod >= 2 ? { w: 146, h: 46 } : { w: 148, h: 48 };
  }

  function fitCanvasText(ctx, text, maxW) {
    var s = String(text || "");
    if (ctx.measureText(s).width <= maxW) return s;
    var ell = "…";
    while (s.length > 1 && ctx.measureText(s + ell).width > maxW) {
      s = s.slice(0, -1);
    }
    return s + ell;
  }

  function toNdc(n, w, h) {
    var x = n.x * linState.zoom + linState.panX;
    var y = n.y * linState.zoom + linState.panY;
    var padX = 96;
    var spanW = Math.max(240, w - padX * 2);
    var sx = padX + ((x + 0.84) / 1.68) * spanW;
    var sy = 62 + (y * 0.42 + 0.5) * (h - 118);
    return [(sx / w) * 2 - 1, 1 - (sy / h) * 2, sx, sy];
  }

  function roundRectPath(ctx, x, y, w, h, r) {
    if (ctx.roundRect) {
      ctx.beginPath();
      ctx.roundRect(x, y, w, h, r);
      return;
    }
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.lineTo(x + w - r, y);
    ctx.quadraticCurveTo(x + w, y, x + w, y + r);
    ctx.lineTo(x + w, y + h - r);
    ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
    ctx.lineTo(x + r, y + h);
    ctx.quadraticCurveTo(x, y + h, x, y + h - r);
    ctx.lineTo(x, y + r);
    ctx.quadraticCurveTo(x, y, x + r, y);
    ctx.closePath();
  }

  function renderLineage() {
    if (!linStage || !linCanvas || !linLabelCanvas) return;
    var rect = linStage.getBoundingClientRect();
    var w = Math.max(320, Math.round(rect.width));
    var h = Math.max(260, Math.round(rect.height));
    var dpr = Math.min(window.devicePixelRatio || 1, 2);
    linCanvas.width = Math.round(w * dpr);
    linCanvas.height = Math.round(h * dpr);
    linLabelCanvas.width = Math.round(w * dpr);
    linLabelCanvas.height = Math.round(h * dpr);

    var pal = themePalette();
    var nodes = visibleLinNodes();
    var nodeMap = {};
    nodes.forEach(function (n) { nodeMap[n.id] = n; });

    var activeEdges = LIN_EDGES.filter(function (e) {
      if (!nodeMap[e[0]] || !nodeMap[e[1]]) return false;
      var eLod = e[2] || 1;
      // Hide folded L1 skip-edges when L2/L3 resources are expanded
      if (linState.lod >= 2 && eLod === 1 && (e[0].indexOf("dom-") === 0) && (e[1].indexOf("ctl-") === 0)) return false;
      return eLod <= linState.lod;
    });

    var adj = {};
    activeEdges.forEach(function (e) {
      if (e[0] === linState.selectedId || e[1] === linState.selectedId) {
        adj[e[0]] = true;
        adj[e[1]] = true;
      }
    });
    adj[linState.selectedId] = true;

    // Layer 1: WebGL2 smooth cubic Bézier polylines + subtle halo glow behind cards (matches ontology/04-lineage-picture.js)
    if (linState.backend === "webgl2" && linState.gl) {
      var gl = linState.gl;
      gl.viewport(0, 0, linCanvas.width, linCanvas.height);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);

      var edgePos = [];
      var edgeCol = [];
      activeEdges.forEach(function (e) {
        var a = nodeMap[e[0]];
        var b = nodeMap[e[1]];
        var pa = toNdc(a, w, h);
        var pb = toNdc(b, w, h);
        var da = linCardSize(a).w / 2;
        var db = linCardSize(b).w / 2;
        var sx0 = pa[2] + da;
        var sy0 = pa[3];
        var ex0 = pb[2] - db;
        var ey0 = pb[3];
        var dx = (ex0 - sx0) * 0.45;
        var hi = (e[0] === linState.selectedId || e[1] === linState.selectedId);
        var rgba = hi ? hexToRgba(pal.dark ? "#38bdf8" : "#0284c7", 0.62) : (pal.dark ? [0.58, 0.64, 0.72, 0.20] : [0.28, 0.33, 0.41, 0.16]);
        var segs = 10;
        var px = sx0, py = sy0;
        for (var s = 1; s <= segs; s++) {
          var t = s / segs;
          var mt = 1 - t;
          var nx = mt * mt * mt * sx0 + 3 * mt * mt * t * (sx0 + dx) + 3 * mt * t * t * (ex0 - dx) + t * t * t * ex0;
          var ny = mt * mt * mt * sy0 + 3 * mt * mt * t * sy0 + 3 * mt * t * t * ey0 + t * t * t * ey0;
          edgePos.push((px / w) * 2 - 1, 1 - (py / h) * 2, (nx / w) * 2 - 1, 1 - (ny / h) * 2);
          edgeCol.push(rgba[0], rgba[1], rgba[2], rgba[3], rgba[0], rgba[1], rgba[2], rgba[3]);
          px = nx; py = ny;
        }
      });

      if (edgePos.length) {
        gl.useProgram(linState.edgeProg);
        var ePosBuf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, ePosBuf);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(edgePos), gl.STREAM_DRAW);
        var locEP = gl.getAttribLocation(linState.edgeProg, "a_pos");
        gl.enableVertexAttribArray(locEP);
        gl.vertexAttribPointer(locEP, 2, gl.FLOAT, false, 0, 0);

        var eColBuf = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, eColBuf);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(edgeCol), gl.STREAM_DRAW);
        var locEC = gl.getAttribLocation(linState.edgeProg, "a_col");
        gl.enableVertexAttribArray(locEC);
        gl.vertexAttribPointer(locEC, 4, gl.FLOAT, false, 0, 0);

        gl.drawArrays(gl.LINES, 0, edgePos.length / 2);
        gl.disableVertexAttribArray(locEP);
        gl.disableVertexAttribArray(locEC);
        gl.bindBuffer(gl.ARRAY_BUFFER, null);
        gl.deleteBuffer(ePosBuf);
        gl.deleteBuffer(eColBuf);
      }

      var nPos = [];
      var nCol = [];
      var nSize = [];
      nodes.forEach(function (n) {
        var p = toNdc(n, w, h);
        var hi = (n.id === linState.selectedId);
        var rgba = hexToRgba(n.col, hi ? 0.28 : 0.10);
        nPos.push(p[0], p[1]);
        nCol.push(rgba[0], rgba[1], rgba[2], rgba[3]);
        nSize.push((hi ? 36 : 22) * dpr);
      });

      gl.useProgram(linState.nodeProg);
      var nPosBuf = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, nPosBuf);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(nPos), gl.STREAM_DRAW);
      var locNP = gl.getAttribLocation(linState.nodeProg, "a_pos");
      gl.enableVertexAttribArray(locNP);
      gl.vertexAttribPointer(locNP, 2, gl.FLOAT, false, 0, 0);

      var nColBuf = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, nColBuf);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(nCol), gl.STREAM_DRAW);
      var locNC = gl.getAttribLocation(linState.nodeProg, "a_col");
      gl.enableVertexAttribArray(locNC);
      gl.vertexAttribPointer(locNC, 4, gl.FLOAT, false, 0, 0);

      var nSizeBuf = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, nSizeBuf);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(nSize), gl.STREAM_DRAW);
      var locNS = gl.getAttribLocation(linState.nodeProg, "a_size");
      gl.enableVertexAttribArray(locNS);
      gl.vertexAttribPointer(locNS, 1, gl.FLOAT, false, 0, 0);

      gl.drawArrays(gl.POINTS, 0, nodes.length);
      gl.disableVertexAttribArray(locNP);
      gl.disableVertexAttribArray(locNC);
      gl.disableVertexAttribArray(locNS);
      gl.bindBuffer(gl.ARRAY_BUFFER, null);
      gl.deleteBuffer(nPosBuf);
      gl.deleteBuffer(nColBuf);
      gl.deleteBuffer(nSizeBuf);
    }

    // Layer 2: Unified Ontology Card + Cubic Bézier Arrows + Dashed Parent Envelope (100% parity with ontology/04-lineage-picture.js)
    var lctx = linLabelCanvas.getContext("2d");
    if (lctx) {
      lctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      lctx.clearRect(0, 0, w, h);

      // Subtle vertical stage guides
      lctx.strokeStyle = pal.grid;
      lctx.lineWidth = 1;
      for (var c = 1; c < 4; c++) {
        var gx = Math.round((w / 4) * c) + 0.5;
        lctx.beginPath();
        lctx.moveTo(gx, 44);
        lctx.lineTo(gx, h - 46);
        lctx.stroke();
      }

      // Dashed parent envelope on L2/L3 for expanded Compute resources
      if (linState.lod >= 2 && nodeMap["res-aks"] && nodeMap["res-pg"]) {
        var p1 = toNdc(nodeMap["res-aks"], w, h);
        var p2 = toNdc(nodeMap["res-pg"], w, h);
        var ds = linCardSize(nodeMap["res-aks"]);
        var ex = Math.min(p1[2], p2[2]) - ds.w / 2 - 10;
        var ey = Math.min(p1[3], p2[3]) - ds.h / 2 - 22;
        var ew = ds.w + 20;
        var eh = Math.abs(p2[3] - p1[3]) + ds.h + 32;
        lctx.save();
        lctx.fillStyle = pal.dark ? "rgba(148,163,184,0.05)" : "rgba(15,23,42,0.025)";
        lctx.strokeStyle = pal.dark ? "rgba(148,163,184,0.28)" : "rgba(100,116,139,0.28)";
        lctx.lineWidth = 1;
        lctx.setLineDash([4, 4]);
        roundRectPath(lctx, ex, ey, ew, eh, 9);
        lctx.fill();
        lctx.stroke();
        lctx.setLineDash([]);
        lctx.font = "600 12px system-ui, -apple-system, sans-serif";
        lctx.fillStyle = pal.soft;
        lctx.textAlign = "left";
        lctx.fillText("Compute · AKS 분할 2/4", ex + 8, ey + 14);
        lctx.restore();
      }

      // Crisp directional cubic Bézier curves meeting card borders with arrowheads
      activeEdges.forEach(function (e) {
        var a = nodeMap[e[0]];
        var b = nodeMap[e[1]];
        var pa = toNdc(a, w, h);
        var pb = toNdc(b, w, h);
        var da = linCardSize(a).w / 2;
        var db = linCardSize(b).w / 2 + 2;
        var sx0 = pa[2] + da;
        var sy0 = pa[3];
        var ex0 = pb[2] - db;
        var ey0 = pb[3];
        var dx = (ex0 - sx0) * 0.45;
        var hi = (e[0] === linState.selectedId || e[1] === linState.selectedId);
        var strokeCol = hi ? pal.edgeHi : (pal.dark ? "rgba(148,163,184,0.42)" : "rgba(71,85,105,0.36)");
        lctx.save();
        lctx.strokeStyle = strokeCol;
        lctx.fillStyle = strokeCol;
        lctx.lineWidth = hi ? 2.1 : 1.3;
        lctx.beginPath();
        lctx.moveTo(sx0, sy0);
        lctx.bezierCurveTo(sx0 + dx, sy0, ex0 - dx, ey0, ex0, ey0);
        lctx.stroke();
        lctx.beginPath();
        lctx.moveTo(ex0, ey0);
        lctx.lineTo(ex0 - 7, ey0 - 3.6);
        lctx.lineTo(ex0 - 7, ey0 + 3.6);
        lctx.closePath();
        lctx.fill();
        lctx.restore();
      });

      // Draw Ontology Cards with Stacked-Deck Silhouette & ⊞ N Split Pill
      linState.renderedCards = [];
      nodes.forEach(function (n) {
        var p = toNdc(n, w, h);
        var dim = linCardSize(n);
        var bx = Math.round(p[2] - dim.w / 2);
        var by = Math.round(p[3] - dim.h / 2);
        var isSel = n.id === linState.selectedId;
        var hi = !!adj[n.id];
        var alpha = hi ? 1.0 : 0.48;
        var isExpandable = n.kids > 0 && linState.lod < 3;

        linState.renderedCards.push({ id: n.id, x0: bx, y0: by, x1: bx + dim.w, y1: by + dim.h });

        lctx.save();
        // Stacked-deck silhouette behind expandable parent cards
        if (isExpandable) {
          var layers = n.kids >= 4 ? 2 : 1;
          for (var ly = layers; ly >= 1; ly--) {
            var off = ly * 3;
            lctx.globalAlpha = alpha * (ly === 2 ? 0.52 : 0.76);
            lctx.fillStyle = pal.card;
            lctx.strokeStyle = pal.dark ? "#2d3748" : "#d8dee6";
            lctx.lineWidth = 1;
            roundRectPath(lctx, bx + off, by + off, dim.w, dim.h, 7);
            lctx.fill();
            lctx.stroke();
          }
        }

        lctx.globalAlpha = alpha;
        lctx.fillStyle = pal.card;
        lctx.strokeStyle = isSel ? pal.edgeHi : (pal.dark ? "#334155" : "#d0d7e2");
        lctx.lineWidth = isSel ? 1.8 : 1;
        roundRectPath(lctx, bx, by, dim.w, dim.h, 7);
        lctx.fill();
        lctx.stroke();

        // Top-right stage status dot
        lctx.fillStyle = n.col;
        lctx.beginPath();
        lctx.arc(bx + dim.w - 10, by + 10, 3.5, 0, Math.PI * 2);
        lctx.fill();

        // Left colored icon badge
        lctx.fillStyle = pal.dark ? "rgba(148,163,184,0.12)" : "rgba(15,23,42,0.04)";
        roundRectPath(lctx, bx + 8, by + Math.round((dim.h - 24) / 2), 24, 24, 5);
        lctx.fill();
        lctx.fillStyle = n.col;
        lctx.beginPath();
        lctx.arc(bx + 20, by + dim.h / 2, 5, 0, Math.PI * 2);
        lctx.fill();

        // Compact neutral split-preview pill on bottom-right (⊞ N)
        var pillReserve = 0;
        if (isExpandable) {
          var pillTxt = "⊞ " + n.kids;
          lctx.font = "600 12px system-ui, -apple-system, sans-serif";
          var tw = Math.ceil(lctx.measureText(pillTxt).width) + 10;
          var px = bx + dim.w - tw - 6;
          var py = by + dim.h - 22;
          lctx.fillStyle = pal.dark ? "rgba(148,163,184,0.14)" : "rgba(15,23,42,0.05)";
          lctx.strokeStyle = pal.dark ? "#334155" : "#d8dee6";
          lctx.lineWidth = 1;
          roundRectPath(lctx, px, py, tw, 17, 8);
          lctx.fill();
          lctx.stroke();
          lctx.fillStyle = pal.soft;
          lctx.textAlign = "left";
          lctx.textBaseline = "middle";
          lctx.fillText(pillTxt, px + 5, py + 9);
          pillReserve = tw + 10;
        }

        // Title + subtitle cleanly measured with fitCanvasText so zero overlap with ⊞ N pill
        var titleMaxW = Math.max(48, dim.w - 56);
        var subMaxW = Math.max(42, dim.w - 44 - pillReserve);
        lctx.textAlign = "left";
        lctx.textBaseline = "middle";
        lctx.fillStyle = pal.text;
        lctx.font = "600 12px system-ui, -apple-system, sans-serif";
        lctx.fillText(fitCanvasText(lctx, n.label, titleMaxW), bx + 38, by + 16);

        lctx.fillStyle = pal.soft;
        lctx.font = "500 12px system-ui, -apple-system, sans-serif";
        lctx.fillText(fitCanvasText(lctx, n.sub, subMaxW), bx + 38, by + dim.h - 14);
        lctx.restore();
      });
    }

    var lodLabels = { 1: "L1 개념", 2: "L2 리소스 유형", 3: "L3 개별 리소스" };
    if (linLodBadge) {
      linLodBadge.textContent = lodLabels[linState.lod] + " · " + Math.round(linState.zoom * 100) + "% · " + nodes.length + "카드";
    }
    var selNode = nodeMap[linState.selectedId] || nodes[0];
    if (selNode && linSelName && linSelMeta) {
      linSelName.textContent = selNode.label;
      linSelMeta.textContent = selNode.meta + " · 의미 검증 전용 (권한 미부여)";
    }
  }

  doc.querySelectorAll("[data-cat-lin-lod]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var nextLod = Number(btn.getAttribute("data-cat-lin-lod") || "1");
      linState.lod = nextLod;
      doc.querySelectorAll("[data-cat-lin-lod]").forEach(function (b) {
        var active = b === btn;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-pressed", String(active));
      });
      renderLineage();
    });
  });

  function bindClick(id, fn) {
    var el = doc.getElementById(id);
    if (el) el.addEventListener("click", fn);
  }

  bindClick("catLinZoomIn", function () {
    linState.zoom = Math.min(2.2, Number((linState.zoom + 0.2).toFixed(2)));
    renderLineage();
  });
  bindClick("catLinZoomOut", function () {
    linState.zoom = Math.max(0.65, Number((linState.zoom - 0.2).toFixed(2)));
    renderLineage();
  });
  bindClick("catLinZoomFit", function () {
    linState.zoom = 1.0;
    linState.panX = 0;
    linState.panY = 0;
    renderLineage();
  });

  if (linStage) {
    linStage.addEventListener("pointerdown", function (ev) {
      if (ev.target && ev.target.closest && ev.target.closest("button")) return;
      linState.dragging = true;
      linState.lastX = ev.clientX;
      linState.lastY = ev.clientY;
      linStage.classList.add("is-dragging");
    });
    window.addEventListener("pointermove", function (ev) {
      if (!linState.dragging) return;
      var rect = linStage.getBoundingClientRect();
      var dx = (ev.clientX - linState.lastX) / Math.max(200, rect.width) * 2;
      var dy = (ev.clientY - linState.lastY) / Math.max(200, rect.height) * 2;
      linState.lastX = ev.clientX;
      linState.lastY = ev.clientY;
      linState.panX = Math.max(-0.8, Math.min(0.8, linState.panX + dx));
      linState.panY = Math.max(-0.6, Math.min(0.6, linState.panY + dy));
      renderLineage();
    });
    window.addEventListener("pointerup", function () {
      if (!linState.dragging) return;
      linState.dragging = false;
      linStage.classList.remove("is-dragging");
    });
    linStage.addEventListener("click", function (ev) {
      if (ev.target && ev.target.closest && ev.target.closest("button")) return;
      var rect = linStage.getBoundingClientRect();
      var mx = ev.clientX - rect.left;
      var my = ev.clientY - rect.top;
      var hit = null;
      for (var i = linState.renderedCards.length - 1; i >= 0; i--) {
        var c = linState.renderedCards[i];
        if (mx >= c.x0 && mx <= c.x1 && my >= c.y0 && my <= c.y1) {
          hit = c.id;
          break;
        }
      }
      if (hit) {
        linState.selectedId = hit;
        renderLineage();
      }
    });
  }

  /* =========================================================================
   * 2. Ontology Knowledge Graph (6-Cluster Interactive Canvas)
   * ========================================================================= */
  var kgCanvas = doc.getElementById("catKgCanvas");
  var kgStage = doc.getElementById("catKgStage");
  var kgSelName = doc.getElementById("catKgSelectedName");
  var kgSelMeta = doc.getElementById("catKgSelectedMeta");
  var kgFocusBtn = doc.getElementById("catKgFocusBtn");

  var KG_NODES = [
    { id: "Resource", label: "Resource", cluster: "클라우드 인프라", col: "#2563eb", x: 0.24, y: 0.42, r: 12 },
    { id: "Subnet", label: "VNet / Subnet", cluster: "클라우드 인프라", col: "#2563eb", x: 0.14, y: 0.66, r: 9 },
    { id: "Identity", label: "ManagedIdentity", cluster: "보안·접근 통제", col: "#dc2626", x: 0.42, y: 0.22, r: 10 },
    { id: "KeyVault", label: "KeyVault", cluster: "보안·접근 통제", col: "#dc2626", x: 0.56, y: 0.18, r: 9 },
    { id: "PolicyRule", label: "PolicyRule", cluster: "거버넌스·정책", col: "#7c3aed", x: 0.52, y: 0.46, r: 11 },
    { id: "PromotionGate", label: "PromotionGate", cluster: "거버넌스·정책", col: "#7c3aed", x: 0.68, y: 0.36, r: 9 },
    { id: "Telemetry", label: "TelemetryStream", cluster: "관측·진단", col: "#0284c7", x: 0.36, y: 0.72, r: 10 },
    { id: "Incident", label: "Incident", cluster: "장애·원인분석", col: "#d97706", x: 0.64, y: 0.72, r: 10 },
    { id: "Forseti", label: "Forseti (Judge)", cluster: "자율 실행·에이전트", col: "#059669", x: 0.80, y: 0.56, r: 11 },
    { id: "Saga", label: "Saga (Audit)", cluster: "자율 실행·에이전트", col: "#059669", x: 0.86, y: 0.30, r: 9 }
  ];

  var KG_EDGES = [
    ["Resource", "Subnet", "link_type"],
    ["Resource", "Identity", "interface"],
    ["Identity", "KeyVault", "link_type"],
    ["Resource", "PolicyRule", "rule_dispatch"],
    ["PolicyRule", "PromotionGate", "rule_dispatch"],
    ["Resource", "Telemetry", "instance_of"],
    ["Telemetry", "Incident", "link_type"],
    ["Incident", "PolicyRule", "rule_dispatch"],
    ["PolicyRule", "Forseti", "rule_dispatch"],
    ["Forseti", "Saga", "interface"],
    ["PromotionGate", "Saga", "instance_of"]
  ];

  var kgState = {
    selectedId: "Resource",
    focus1Hop: false,
    filters: { link_type: true, interface: true, instance_of: true, rule_dispatch: true }
  };

  function renderKg() {
    if (!kgCanvas || !kgStage) return;
    var rect = kgStage.getBoundingClientRect();
    var w = Math.max(320, Math.round(rect.width));
    var h = Math.max(220, Math.round(rect.height));
    var dpr = Math.min(window.devicePixelRatio || 1, 2);
    kgCanvas.width = Math.round(w * dpr);
    kgCanvas.height = Math.round(h * dpr);
    var ctx = kgCanvas.getContext("2d");
    if (!ctx) return;
    var pal = themePalette();
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    var nMap = {};
    KG_NODES.forEach(function (n) { nMap[n.id] = n; });
    var neighbors = {};
    neighbors[kgState.selectedId] = true;
    var deg = 0;

    KG_EDGES.forEach(function (e) {
      if (!kgState.filters[e[2]]) return;
      if (e[0] === kgState.selectedId) { neighbors[e[1]] = true; deg += 1; }
      if (e[1] === kgState.selectedId) { neighbors[e[0]] = true; deg += 1; }
    });

    KG_EDGES.forEach(function (e) {
      if (!kgState.filters[e[2]]) return;
      var a = nMap[e[0]];
      var b = nMap[e[1]];
      if (!a || !b) return;
      var hi = (e[0] === kgState.selectedId || e[1] === kgState.selectedId);
      if (kgState.focus1Hop && !hi) return;
      ctx.beginPath();
      ctx.moveTo(a.x * w, a.y * h);
      ctx.lineTo(b.x * w, b.y * h);
      ctx.strokeStyle = hi ? pal.edgeHi : pal.edge;
      ctx.lineWidth = hi ? 2 : 1.2;
      ctx.stroke();
    });

    ctx.font = "600 12px system-ui, -apple-system, sans-serif";
    ctx.textAlign = "center";
    KG_NODES.forEach(function (n) {
      var inFocus = !!neighbors[n.id];
      if (kgState.focus1Hop && !inFocus) return;
      var cx = n.x * w;
      var cy = n.y * h;
      ctx.globalAlpha = inFocus ? 1.0 : 0.35;
      ctx.beginPath();
      ctx.arc(cx, cy, n.id === kgState.selectedId ? n.r + 2 : n.r, 0, Math.PI * 2);
      ctx.fillStyle = n.col;
      ctx.fill();
      if (n.id === kgState.selectedId) {
        ctx.beginPath();
        ctx.arc(cx, cy, n.r + 6, 0, Math.PI * 2);
        ctx.strokeStyle = pal.edgeHi;
        ctx.lineWidth = 2;
        ctx.stroke();
      }
      ctx.fillStyle = pal.text;
      ctx.fillText(n.label, cx, cy + n.r + 15);
      ctx.globalAlpha = 1.0;
    });

    var cur = nMap[kgState.selectedId] || KG_NODES[0];
    if (kgSelName && kgSelMeta && cur) {
      kgSelName.textContent = cur.label + " (ObjectType)";
      kgSelMeta.textContent = cur.cluster + " 클러스터 · 활성 관계 " + deg + "건" + (kgState.focus1Hop ? " · 1-Hop 포커스 활성" : "");
    }
  }

  doc.querySelectorAll("[data-cat-kg-filter]").forEach(function (cb) {
    cb.addEventListener("change", function () {
      var k = cb.getAttribute("data-cat-kg-filter");
      if (k) kgState.filters[k] = !!cb.checked;
      renderKg();
    });
  });

  if (kgFocusBtn) {
    kgFocusBtn.addEventListener("click", function () {
      kgState.focus1Hop = !kgState.focus1Hop;
      kgFocusBtn.setAttribute("aria-pressed", String(kgState.focus1Hop));
      kgFocusBtn.classList.toggle("cs-btn-accent", kgState.focus1Hop);
      renderKg();
    });
  }

  if (kgStage) {
    kgStage.addEventListener("click", function (ev) {
      var rect = kgStage.getBoundingClientRect();
      var mx = ev.clientX - rect.left;
      var my = ev.clientY - rect.top;
      var best = null;
      var bestD = 26;
      KG_NODES.forEach(function (n) {
        var d = Math.hypot(mx - n.x * rect.width, my - n.y * rect.height);
        if (d < bestD) { bestD = d; best = n; }
      });
      if (best) {
        kgState.selectedId = best.id;
        renderKg();
      }
    });
  }

  /* =========================================================================
   * 3. WebGL Live Agent Telemetry Scatter + Forecast + Minimap
   * ========================================================================= */
  var scStage = doc.getElementById("catScatterStage");
  var scCanvas = doc.getElementById("catScatterWebglCanvas");
  var scHud = doc.getElementById("catScatterHudCanvas");
  var scMini = doc.getElementById("catScatterMinimapCanvas");
  var scEngineBadge = doc.getElementById("catScatterEngineBadge");
  var scCountEl = doc.getElementById("catScatterCount");

  var scState = {
    win: "15m",
    series: { auto: true, sre: true, sec: true, human: true },
    backend: "2d",
    gl: null,
    prog: null
  };

  function generateScatterPoints(winKey) {
    // Matches actual /overview/dashboard 5-band Y-levels: 관측(0.12), 낮음(0.32), 보통(0.54), 높음(0.75), 긴급(0.90)
    var countMap = { "1m": 18, "15m": 28, "1h": 42, "24h": 56 };
    var total = countMap[winKey] || 28;
    var pts = [];
    var seed = winKey.charCodeAt(0) * 97 + total * 13;
    function rand() {
      seed = (seed * 1664525 + 1013904223) % 4294967296;
      return seed / 4294967296;
    }
    for (var i = 0; i < total; i++) {
      var u = rand();
      var kind = u < 0.56 ? "auto" : u < 0.76 ? "sre" : u < 0.90 ? "sec" : "human";
      var x = 0.08 + ((i + 0.35 + rand() * 0.4) / total) * 0.68; // inside [0.08..0.76] left of NOW (0.78)
      var y = kind === "auto" ? 0.31 + (rand() - 0.5) * 0.03
        : kind === "sre" ? (u > 0.72 ? 0.74 : 0.53) + (rand() - 0.5) * 0.03
        : kind === "sec" ? 0.74 + (rand() - 0.5) * 0.03
        : (u > 0.96 ? 0.89 : 0.74) + (rand() - 0.5) * 0.03;
      pts.push({ x: Math.min(0.765, Math.max(0.08, x)), y: y, kind: kind });
    }
    return pts;
  }

  function initScatterWebGl() {
    if (!scCanvas) return;
    var gl = null;
    try {
      gl = scCanvas.getContext("webgl2", { antialias: true, alpha: true })
        || scCanvas.getContext("webgl", { antialias: true, alpha: true });
    } catch (_e) {
      gl = null;
    }
    if (gl) {
      // Shape-aware SDF fragment shader: 0=circle (auto), 1=triangle (sre), 2=diamond (sec), 3=rounded square (human)
      var vs = "attribute vec2 a_pos; attribute vec4 a_col; attribute float a_size; attribute float a_shape; varying vec4 v_col; varying float v_shape; void main(){ gl_Position = vec4(a_pos, 0.0, 1.0); gl_PointSize = a_size; v_col = a_col; v_shape = a_shape; }";
      var fs = "precision mediump float; varying vec4 v_col; varying float v_shape; void main(){ vec2 p = gl_PointCoord * 2.0 - 1.0; float d = 1.0; if (v_shape < 0.5) { d = length(p) - 0.82; } else if (v_shape < 1.5) { vec2 q = vec2(abs(p.x), -p.y); d = max(q.x * 0.866 + q.y * 0.5 - 0.42, -q.y - 0.72); } else if (v_shape < 2.5) { d = abs(p.x) + abs(p.y) - 0.88; } else { vec2 b = abs(p) - vec2(0.62); d = length(max(b, 0.0)) + min(max(b.x, b.y), 0.0) - 0.16; } if (d > 0.06) discard; float a = 1.0 - smoothstep(-0.08, 0.06, d); gl_FragColor = vec4(v_col.rgb, v_col.a * a); }";
      var prog = buildProgram(gl, vs, fs);
      if (prog) {
        scState.gl = gl;
        scState.prog = prog;
        scState.backend = (typeof WebGL2RenderingContext !== "undefined" && gl instanceof WebGL2RenderingContext) ? "webgl2" : "webgl";
      }
    }
    if (scEngineBadge) {
      scEngineBadge.replaceChildren();
      var dot = doc.createElement("span");
      dot.className = "cat-legend-dot";
      dot.style.background = "var(--sig-live)";
      scEngineBadge.appendChild(dot);
      scEngineBadge.appendChild(doc.createTextNode(scState.backend === "2d" ? "Canvas 2D 폴백" : scState.backend.toUpperCase() + " 가속"));
    }
  }

  function renderScatter() {
    if (!scStage || !scCanvas || !scHud || !scMini) return;
    var rect = scStage.getBoundingClientRect();
    var w = Math.max(320, Math.round(rect.width));
    var h = Math.max(220, Math.round(rect.height));
    var dpr = Math.min(window.devicePixelRatio || 1, 2);
    scCanvas.width = Math.round(w * dpr);
    scCanvas.height = Math.round(h * dpr);
    scHud.width = Math.round(w * dpr);
    scHud.height = Math.round(h * dpr);

    var pal = themePalette();
    // Exact Calm Slate Deep Amethyst & Teal palette matching /overview/dashboard
    var colMap = {
      auto: pal.dark ? "#2dd4bf" : "#3a8f85",
      sre: pal.dark ? "#e69545" : "#c86d18",
      sec: pal.dark ? "#d96275" : "#a63446",
      human: pal.dark ? "#a78bfa" : "#6d28d9"
    };
    var shapeMap = { auto: 0.0, sre: 1.0, sec: 2.0, human: 3.0 };
    var sizeMap = { auto: 14.0, sre: 17.0, sec: 17.0, human: 16.0 };
    var allPts = generateScatterPoints(scState.win);
    var visPts = allPts.filter(function (p) { return !!scState.series[p.kind]; });

    // 1. Background Grid + 5-Band Y Labels + Hatched Forecast Zone (+5m) + NOW Dashed Line
    var hctx = scHud.getContext("2d");
    if (hctx) {
      hctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      hctx.clearRect(0, 0, w, h);

      var padLeft = 56;
      var padTop = 44;
      var padBot = 30;
      var plotH = h - padTop - padBot;
      var nowX = Math.round(w * 0.78) + 0.5;

      // Diagonal hatched future forecast band on right of NOW (matches actual dashboard screenshot)
      hctx.save();
      hctx.beginPath();
      hctx.rect(nowX, padTop, w - nowX - 10, plotH);
      hctx.clip();
      hctx.fillStyle = pal.dark ? "rgba(148,163,184,0.03)" : "rgba(15,23,42,0.02)";
      hctx.fillRect(nowX, padTop, w - nowX - 10, plotH);
      hctx.strokeStyle = pal.dark ? "rgba(148,163,184,0.09)" : "rgba(15,23,42,0.06)";
      hctx.lineWidth = 1;
      for (var hx = nowX - plotH; hx < w + plotH; hx += 12) {
        hctx.beginPath();
        hctx.moveTo(hx, padTop + plotH);
        hctx.lineTo(hx + plotH, padTop);
        hctx.stroke();
      }
      hctx.restore();

      // 5 horizontal Y-axis bands matching /overview/dashboard
      var yBands = [
        { lbl: "긴급", y: 0.90 },
        { lbl: "높음", y: 0.74 },
        { lbl: "보통", y: 0.53 },
        { lbl: "낮음", y: 0.31 },
        { lbl: "관측", y: 0.10 }
      ];
      hctx.font = "500 12px system-ui, -apple-system, sans-serif";
      hctx.textBaseline = "middle";
      yBands.forEach(function (b) {
        var py = Math.round(padTop + (1 - b.y) * plotH) + 0.5;
        hctx.strokeStyle = pal.grid;
        hctx.lineWidth = 1;
        hctx.setLineDash([2, 3]);
        hctx.beginPath();
        hctx.moveTo(padLeft, py);
        hctx.lineTo(w - 10, py);
        hctx.stroke();
        hctx.setLineDash([]);
        hctx.fillStyle = pal.soft;
        hctx.textAlign = "right";
        hctx.fillText(b.lbl, padLeft - 10, py);
      });

      // Vertical dashed NOW divider
      hctx.save();
      hctx.strokeStyle = pal.live;
      hctx.lineWidth = 1.5;
      hctx.setLineDash([4, 4]);
      hctx.beginPath();
      hctx.moveTo(nowX, padTop);
      hctx.lineTo(nowX, padTop + plotH);
      hctx.stroke();
      hctx.restore();

      // X-axis time ticks + NOW + +5m forecast header
      var ticks = ["15:24", "15:27", "15:30", "15:33"];
      hctx.textAlign = "center";
      hctx.fillStyle = pal.soft;
      ticks.forEach(function (tk, idx) {
        var tx = padLeft + ((nowX - padLeft) * (idx + 0.6) / 4.2);
        hctx.fillText(tk, tx, h - 12);
      });
      hctx.fillStyle = pal.live;
      hctx.font = "600 12px system-ui, -apple-system, sans-serif";
      hctx.fillText("NOW 15:37:30", nowX - 36, h - 12);
      var midForecastX = nowX + (w - 10 - nowX) / 2;
      hctx.fillText("미래 예측 (+5m)", midForecastX, padTop + 14);
      hctx.fillStyle = pal.soft;
      hctx.font = "500 12px system-ui, -apple-system, sans-serif";
      hctx.fillText("+5분 (예측)", midForecastX, h - 12);

      // Forecast confidence diamond inside hatched band
      var fy = Math.round(padTop + (1 - 0.74) * plotH);
      hctx.save();
      hctx.setLineDash([3, 3]);
      hctx.beginPath();
      hctx.arc(midForecastX, fy, 18, 0, Math.PI * 2);
      hctx.fillStyle = pal.dark ? "rgba(230,149,69,0.14)" : "rgba(200,109,24,0.10)";
      hctx.fill();
      hctx.strokeStyle = colMap.sre;
      hctx.lineWidth = 1.4;
      hctx.stroke();
      hctx.restore();

      hctx.beginPath();
      hctx.moveTo(midForecastX, fy - 7);
      hctx.lineTo(midForecastX + 7, fy);
      hctx.lineTo(midForecastX, fy + 7);
      hctx.lineTo(midForecastX - 7, fy);
      hctx.closePath();
      hctx.fillStyle = pal.card;
      hctx.fill();
      hctx.strokeStyle = colMap.sre;
      hctx.lineWidth = 2;
      hctx.stroke();
    }

    // 2. WebGL Shape-Specific Markers (● circle, ▲ triangle, ◆ diamond, ■ rounded square)
    var padTopGl = 44;
    var padBotGl = 30;
    var plotHGl = h - padTopGl - padBotGl;
    if (scState.gl && scState.prog) {
      var gl = scState.gl;
      gl.viewport(0, 0, scCanvas.width, scCanvas.height);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);

      var pos = [];
      var col = [];
      var sz = [];
      var shp = [];
      visPts.forEach(function (p) {
        var sx = p.x * w;
        var sy = padTopGl + (1 - p.y) * plotHGl;
        pos.push((sx / w) * 2 - 1, 1 - (sy / h) * 2);
        var rgba = hexToRgba(colMap[p.kind], 0.94);
        col.push(rgba[0], rgba[1], rgba[2], rgba[3]);
        sz.push(sizeMap[p.kind] * dpr);
        shp.push(shapeMap[p.kind]);
      });

      if (visPts.length) {
        gl.useProgram(scState.prog);
        var bP = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, bP);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(pos), gl.STREAM_DRAW);
        var lP = gl.getAttribLocation(scState.prog, "a_pos");
        gl.enableVertexAttribArray(lP);
        gl.vertexAttribPointer(lP, 2, gl.FLOAT, false, 0, 0);

        var bC = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, bC);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(col), gl.STREAM_DRAW);
        var lC = gl.getAttribLocation(scState.prog, "a_col");
        gl.enableVertexAttribArray(lC);
        gl.vertexAttribPointer(lC, 4, gl.FLOAT, false, 0, 0);

        var bS = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, bS);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(sz), gl.STREAM_DRAW);
        var lS = gl.getAttribLocation(scState.prog, "a_size");
        gl.enableVertexAttribArray(lS);
        gl.vertexAttribPointer(lS, 1, gl.FLOAT, false, 0, 0);

        var bH = gl.createBuffer();
        gl.bindBuffer(gl.ARRAY_BUFFER, bH);
        gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(shp), gl.STREAM_DRAW);
        var lH = gl.getAttribLocation(scState.prog, "a_shape");
        gl.enableVertexAttribArray(lH);
        gl.vertexAttribPointer(lH, 1, gl.FLOAT, false, 0, 0);

        gl.drawArrays(gl.POINTS, 0, visPts.length);
        gl.disableVertexAttribArray(lP);
        gl.disableVertexAttribArray(lC);
        gl.disableVertexAttribArray(lS);
        gl.disableVertexAttribArray(lH);
        gl.bindBuffer(gl.ARRAY_BUFFER, null);
        gl.deleteBuffer(bP);
        gl.deleteBuffer(bC);
        gl.deleteBuffer(bS);
        gl.deleteBuffer(bH);
      }
    } else {
      var c2 = scCanvas.getContext("2d");
      if (c2) {
        c2.setTransform(dpr, 0, 0, dpr, 0, 0);
        c2.clearRect(0, 0, w, h);
        visPts.forEach(function (p) {
          var sx = p.x * w;
          var sy = padTopGl + (1 - p.y) * plotHGl;
          c2.fillStyle = colMap[p.kind];
          c2.beginPath();
          if (p.kind === "auto") {
            c2.arc(sx, sy, 6, 0, Math.PI * 2);
          } else if (p.kind === "sre") {
            c2.moveTo(sx, sy - 7); c2.lineTo(sx + 7, sy + 6); c2.lineTo(sx - 7, sy + 6); c2.closePath();
          } else if (p.kind === "sec") {
            c2.moveTo(sx, sy - 7); c2.lineTo(sx + 7, sy); c2.lineTo(sx, sy + 7); c2.lineTo(sx - 7, sy); c2.closePath();
          } else {
            roundRectPath(c2, sx - 6, sy - 6, 12, 12, 3);
          }
          c2.fill();
        });
      }
    }

    // 3. Slim Scrubber-Bar Minimap with vertical color ticks (matches actual /overview/dashboard screenshot)
    var mRect = scMini.getBoundingClientRect();
    var mw = Math.max(320, Math.round(mRect.width));
    var mh = Math.max(18, Math.round(mRect.height));
    scMini.width = Math.round(mw * dpr);
    scMini.height = Math.round(mh * dpr);
    var mctx = scMini.getContext("2d");
    if (mctx) {
      mctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      mctx.clearRect(0, 0, mw, mh);
      mctx.fillStyle = pal.dark ? "rgba(148,163,184,0.12)" : "rgba(15,23,42,0.06)";
      mctx.fillRect(0, 0, Math.round(mw * 0.78), mh);
      visPts.forEach(function (p) {
        var tx = Math.round(p.x * mw);
        mctx.fillStyle = colMap[p.kind];
        mctx.fillRect(tx, 4, 2, mh - 8);
      });
    }

    var winKo = { "1m": "1분", "15m": "15분", "1h": "1시간", "24h": "24시간" }[scState.win] || "15분";
    if (scCountEl) scCountEl.textContent = winKo + " · " + visPts.length + "건";
  }

  doc.querySelectorAll("[data-cat-win]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      scState.win = btn.getAttribute("data-cat-win") || "15m";
      doc.querySelectorAll("[data-cat-win]").forEach(function (b) {
        var active = b === btn;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-pressed", String(active));
      });
      renderScatter();
    });
  });

  doc.querySelectorAll("[data-cat-series]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var s = btn.getAttribute("data-cat-series");
      if (!s) return;
      scState.series[s] = !scState.series[s];
      btn.setAttribute("aria-pressed", String(scState.series[s]));
      renderScatter();
    });
  });

  /* =========================================================================
   * 4. Blast Radius Node Selection + 5. Activity Density Heatmap
   * ========================================================================= */
  var blastReadout = doc.getElementById("catBlastReadout");
  doc.querySelectorAll("#catBlastSvg .cat-blast-node").forEach(function (node) {
    function selectBlast() {
      var name = node.getAttribute("data-blast-name") || "";
      var detail = node.getAttribute("data-blast-detail") || "";
      if (!blastReadout) return;
      blastReadout.replaceChildren();
      var sp = doc.createElement("span");
      sp.appendChild(doc.createTextNode("선택 대상: "));
      var st = doc.createElement("strong");
      st.textContent = name;
      sp.appendChild(st);
      sp.appendChild(doc.createTextNode(" · " + detail));
      blastReadout.appendChild(sp);
    }
    node.addEventListener("click", selectBlast);
    node.addEventListener("keydown", function (ev) {
      if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); selectBlast(); }
    });
  });

  var hmGrid = doc.getElementById("catHmGrid");
  var hmReadout = doc.getElementById("catHmReadout");
  var hmMode = "week";
  var HM_WEEK = [0,1,0,1,2,1,2,3,4,3,2,1,1,2,3,4,2,2,1,1,0,1,2,1, 1,1,2,1,1,2,3,2,3,4,3,2,2,1,2,3,3,2,1,0,1,1,1,0];
  var HM_DAY = [0,0,1,1,1,2,2,3,4,4,3,2,2,3,3,4,3,2,2,1,1,1,0,1, 1,2,2,3,2,1,2,3,4,3,3,2,1,2,3,2,2,1,1,1,0,0,1,1];

  function renderHeatmap() {
    if (!hmGrid) return;
    hmGrid.replaceChildren();
    var data = hmMode === "week" ? HM_WEEK : HM_DAY;
    var labels = ["0건 (한산)", "낮음", "보통", "높음", "집중"];
    var frag = doc.createDocumentFragment();
    data.forEach(function (lv, idx) {
      var cell = doc.createElement("button");
      cell.type = "button";
      cell.className = "cat-hm-cell" + (idx === 8 ? " is-selected" : "");
      cell.setAttribute("data-lv", String(lv));
      var hh = String(idx % 24).padStart(2, "0") + ":00";
      cell.setAttribute("aria-label", hh + " 활동 밀도 " + labels[lv]);
      cell.addEventListener("click", function () {
        hmGrid.querySelectorAll(".cat-hm-cell.is-selected").forEach(function (c) { c.classList.remove("is-selected"); });
        cell.classList.add("is-selected");
        if (hmReadout) {
          var firstSpan = hmReadout.querySelector("span");
          if (firstSpan) {
            firstSpan.replaceChildren();
            firstSpan.appendChild(doc.createTextNode("구간 리드아웃: "));
            var b = doc.createElement("strong");
            b.textContent = hh + " · " + (lv * 9 + 2) + "건 (" + labels[lv] + ")";
            firstSpan.appendChild(b);
            firstSpan.appendChild(doc.createTextNode(" · 주요 대상: aks-example-01"));
          }
        }
      });
      frag.appendChild(cell);
    });
    hmGrid.appendChild(frag);
  }

  doc.querySelectorAll("[data-cat-hm-mode]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      hmMode = btn.getAttribute("data-cat-hm-mode") || "week";
      doc.querySelectorAll("[data-cat-hm-mode]").forEach(function (b) {
        var active = b === btn;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-pressed", String(active));
      });
      renderHeatmap();
    });
  });

  /* =========================================================================
   * 6. Ticker Next Cycle, Audit KPI Strip Selection & One-Shot Shimmer
   * ========================================================================= */
  var TICKER_MESSAGES = [
    { cat: "스케줄러", tone: "var(--sig-live)", msg: "주기적 인벤토리 동기화·기준선 점검·비용 집계 작업의 실행 상태는 스케줄러 실행 이력에서 확인하세요." },
    { cat: "비밀 보호", tone: "var(--sig-auto)", msg: "자격 증명·토큰·고객 식별 정보는 콘솔 화면·로그·티커·채팅 출력에서 자동으로 제외됩니다." },
    { cat: "경보 품질", tone: "var(--sig-sre)", msg: "중복·노이즈 알림을 억제해 운영자에게 정말 확인이 필요한 신호만 전달합니다." }
  ];
  var tickerIdx = 0;
  var tickerBtn = doc.getElementById("catTickerToggleBtn");
  var tickerCat = doc.getElementById("catTickerCat");
  var tickerMsg = doc.getElementById("catTickerMsg");
  var tickerCount = doc.getElementById("catTickerCount");
  if (tickerBtn && tickerCat && tickerMsg && tickerCount) {
    tickerBtn.addEventListener("click", function () {
      tickerIdx = (tickerIdx + 1) % TICKER_MESSAGES.length;
      var item = TICKER_MESSAGES[tickerIdx];
      tickerCat.replaceChildren();
      var d = doc.createElement("span");
      d.className = "cat-legend-dot";
      d.style.background = item.tone;
      tickerCat.appendChild(d);
      tickerCat.appendChild(doc.createTextNode(item.cat));
      tickerMsg.textContent = item.msg;
      tickerCount.textContent = (tickerIdx + 1) + " / " + TICKER_MESSAGES.length;
    });
  }

  var auditStrip = doc.getElementById("catAuditKpiStrip");
  if (auditStrip) {
    var auditCells = auditStrip.querySelectorAll(".cat-audit-kpi");
    auditCells.forEach(function (cell) {
      cell.addEventListener("click", function () {
        auditCells.forEach(function (other) {
          var active = other === cell;
          other.classList.toggle("is-active", active);
          other.setAttribute("aria-pressed", String(active));
        });
      });
    });
  }

  var shimmerBtn = doc.getElementById("catShimmerTriggerBtn");
  var shimmerBox = doc.getElementById("catShimmerBox");
  if (shimmerBtn && shimmerBox) {
    shimmerBtn.addEventListener("click", function () {
      shimmerBox.classList.remove("is-pulse-once");
      void shimmerBox.offsetWidth;
      shimmerBox.classList.add("is-pulse-once");
      window.setTimeout(function () { shimmerBox.classList.remove("is-pulse-once"); }, 900);
    });
  }

  function renderAll() {
    renderLineage();
    renderKg();
    renderScatter();
  }

  initLinWebGl();
  initScatterWebGl();
  renderHeatmap();
  renderAll();

  if (typeof ResizeObserver !== "undefined") {
    var ro = new ResizeObserver(function () { renderAll(); });
    ro.observe(rootEl);
  } else {
    window.addEventListener("resize", renderAll);
  }

  if (typeof MutationObserver !== "undefined") {
    var mo = new MutationObserver(function () { renderAll(); });
    mo.observe(doc.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  }

  /* =========================================================================
   * 7. Extended Suite Interactions: 3-Pane Chat Studio, 7-Day Live Monitoring,
   *    Tile Wall, Sortable Table, Settings Switch / Radio / Dirty Bar
   * ========================================================================= */
  // 7a. 3-Pane Chat Studio
  var chatComposer = doc.getElementById("catChatComposerInput");
  var chatTitle = doc.getElementById("catChatStageTitle");
  var chatNote = doc.getElementById("catChatStatusNote");
  var chatSessCount = doc.getElementById("catChatSessCount");
  var chatSessBtns = doc.querySelectorAll("#catChatSessionList .cat-chat3-sess");

  doc.querySelectorAll("[data-cat-chat-filter]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var filt = btn.getAttribute("data-cat-chat-filter") || "all";
      doc.querySelectorAll("[data-cat-chat-filter]").forEach(function (b) {
        var on = b === btn;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
      var vis = 0;
      chatSessBtns.forEach(function (s) {
        var show = filt === "all" || s.getAttribute("data-cat-sess-kind") === filt;
        s.hidden = !show;
        if (show) vis += 1;
      });
      if (chatSessCount) chatSessCount.textContent = vis + "건";
    });
  });

  chatSessBtns.forEach(function (s) {
    s.addEventListener("click", function () {
      chatSessBtns.forEach(function (o) { o.classList.toggle("is-active", o === s); });
      if (chatTitle) chatTitle.textContent = s.getAttribute("data-cat-sess-title") || "새 운영 대화";
    });
  });

  doc.querySelectorAll("[data-cat-starter]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      if (chatComposer) {
        chatComposer.value = btn.getAttribute("data-cat-starter") || "";
        chatComposer.focus();
      }
      if (chatNote) chatNote.textContent = "추천 질의를 컴포저에 입력했습니다 · 조회 전용 표본";
    });
  });

  var slashBtn = doc.getElementById("catChatSlashBtn");
  if (slashBtn && chatComposer) {
    slashBtn.addEventListener("click", function () {
      chatComposer.value = "/risks 현재 진행 중인 인시던트와 핵심 리스크를 요약해 줘";
      chatComposer.focus();
    });
  }

  var chatSendBtn = doc.getElementById("catChatSendBtn");
  if (chatSendBtn && chatComposer && chatNote) {
    chatSendBtn.addEventListener("click", function () {
      var v = (chatComposer.value || "").trim();
      chatNote.textContent = v ? ("표본 전송 완료: \"" + v.slice(0, 42) + "\" (실제 백엔드 미호출)") : "질문을 입력하거나 추천 질의 카드를 클릭하세요.";
    });
  }

  var inspTabs = doc.querySelectorAll("[data-cat-chat-insp]");
  var inspMap = {
    evidence: doc.getElementById("catChatInspPaneEvidence"),
    env: doc.getElementById("catChatInspPaneEnv"),
    audit: doc.getElementById("catChatInspPaneAudit")
  };
  inspTabs.forEach(function (tab) {
    tab.addEventListener("click", function () {
      var key = tab.getAttribute("data-cat-chat-insp") || "evidence";
      inspTabs.forEach(function (t) {
        var on = t === tab;
        t.classList.toggle("is-active", on);
        t.setAttribute("aria-selected", String(on));
      });
      Object.keys(inspMap).forEach(function (k) {
        if (inspMap[k]) inspMap[k].hidden = k !== key;
      });
    });
  });

  // 7b. Live Monitoring 7-Day Activity Density Matrix (Parity with /operations/live)
  var liveHmEl = doc.getElementById("catLiveHmMatrix");
  var liveHmInfo = doc.getElementById("catLiveHmCellInfo");
  var liveHmSum = doc.getElementById("catLiveHmSummary");
  var liveHmMode = "week";
  var LIVE_DAYS = ["11/23 월", "11/24 화", "11/25 수", "11/26 목", "11/27 금", "11/28 토", "오늘"];
  var LIVE_COL_LABELS = [
    { col: 0, text: "16:30" },
    { col: 4, text: "19:30" },
    { col: 8, text: "22:30" },
    { col: 12, text: "01:30" },
    { col: 16, text: "04:30" },
    { col: 20, text: "현재 16:00", now: true }
  ];

  function renderLiveHmMatrix() {
    if (!liveHmEl) return;
    liveHmEl.replaceChildren();
    var frag = doc.createDocumentFragment();
    var rows = liveHmMode === "week" ? LIVE_DAYS : ["오늘 (5분)"];
    var seed = liveHmMode === "week" ? 41 : 89;

    // Header row: empty corner + 6 evenly spaced time labels spanning 4 columns each
    var corner = doc.createElement("span");
    corner.className = "cat-live-hm-row-lbl";
    corner.textContent = "";
    frag.appendChild(corner);

    LIVE_COL_LABELS.forEach(function (lbl) {
      var sp = doc.createElement("span");
      sp.className = "cat-live-hm-col-lbl" + (lbl.now ? " is-now" : "");
      sp.style.gridColumn = "span 4";
      sp.textContent = lbl.text;
      frag.appendChild(sp);
    });

    rows.forEach(function (dayLbl, rIdx) {
      var rl = doc.createElement("span");
      rl.className = "cat-live-hm-row-lbl" + (rIdx === rows.length - 1 ? " is-today" : "");
      rl.textContent = dayLbl;
      frag.appendChild(rl);

      for (var cIdx = 0; cIdx < 24; cIdx++) {
        seed = (seed * 1664525 + 1013904223) % 4294967296;
        var isPeak = cIdx >= 6 && cIdx <= 19;
        var raw = (seed % 100) / 100;
        var lv = isPeak ? (raw < 0.12 ? 1 : raw < 0.35 ? 2 : raw < 0.72 ? 3 : 4) : (raw < 0.45 ? 0 : raw < 0.75 ? 1 : 2);
        var isLastNow = (rIdx === rows.length - 1 && cIdx === 23);
        if (isLastNow) lv = 0;

        var cell = doc.createElement("button");
        cell.type = "button";
        cell.className = "cat-hm-cell" + (isLastNow ? " is-now-cell" : "");
        cell.setAttribute("data-lv", String(lv));
        var hourStr = String((16 + cIdx) % 24).padStart(2, "0") + ":00";
        cell.setAttribute("aria-label", dayLbl + " " + hourStr + " 밀도 단계 " + lv);
        (function (dStr, hStr, level) {
          cell.addEventListener("click", function () {
            liveHmEl.querySelectorAll(".cat-hm-cell.is-selected").forEach(function (x) { x.classList.remove("is-selected"); });
            cell.classList.add("is-selected");
            var total = level === 0 ? 0 : level * 14 + 4;
            var autoC = Math.max(0, total - level);
            var hilC = level >= 3 ? 2 : (level >= 1 ? 1 : 0);
            var denyC = level === 4 ? 1 : 0;
            if (liveHmInfo) {
              liveHmInfo.textContent = dStr + " " + hStr + " (KST) · 총 " + total + "건 (관측/자동 " + autoC + " · 승인 " + hilC + " · 차단 " + denyC + ")";
            }
          });
        })(dayLbl, hourStr, lv);
        frag.appendChild(cell);
      }
    });
    liveHmEl.appendChild(frag);
    if (liveHmSum) {
      liveHmSum.textContent = liveHmMode === "week"
        ? "최근 7일 · 30분 단위(168칸 표본) · 마지막 칸 현재 16:00"
        : "오늘 하루 · 5분 단위 집중 구간 표본 · 마지막 칸 현재 16:00";
    }
  }

  doc.querySelectorAll("[data-cat-live-hm]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      liveHmMode = btn.getAttribute("data-cat-live-hm") || "week";
      doc.querySelectorAll("[data-cat-live-hm]").forEach(function (b) {
        var on = b === btn;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
      renderLiveHmMatrix();
    });
  });
  renderLiveHmMatrix();

  // 7c. Live Tile Wall Filter & View Switch
  var tileWall = doc.getElementById("catTileWall");
  doc.querySelectorAll("[data-cat-tile-filter]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var filt = btn.getAttribute("data-cat-tile-filter") || "all";
      doc.querySelectorAll("[data-cat-tile-filter]").forEach(function (b) {
        var on = b === btn;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
      if (!tileWall) return;
      tileWall.querySelectorAll(".cat-live-tile").forEach(function (t) {
        var kinds = (t.getAttribute("data-tile-kind") || "").split(" ");
        t.hidden = filt !== "all" && kinds.indexOf(filt) === -1;
      });
    });
  });
  doc.querySelectorAll("[data-cat-tile-view]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var v = btn.getAttribute("data-cat-tile-view") || "flow";
      doc.querySelectorAll("[data-cat-tile-view]").forEach(function (b) {
        var on = b === btn;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
      if (tileWall) tileWall.setAttribute("data-view", v);
    });
  });

  // 7d. Sortable Table Demo
  var sortBody = doc.getElementById("catSortableDemoBody");
  var sortDir = { risk: -1, cost: -1 };
  doc.querySelectorAll("[data-cat-tbl-sort]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      if (!sortBody) return;
      var k = btn.getAttribute("data-cat-tbl-sort") || "risk";
      sortDir[k] = -(sortDir[k] || -1);
      var rows = Array.prototype.slice.call(sortBody.querySelectorAll("tr"));
      rows.sort(function (a, b) {
        var av = Number(a.getAttribute("data-" + k) || "0");
        var bv = Number(b.getAttribute("data-" + k) || "0");
        return (av - bv) * sortDir[k];
      });
      rows.forEach(function (r) { sortBody.appendChild(r); });
    });
  });

  // 7e. Settings Switch / Radio Card / Dirty Bar
  var setSw = doc.getElementById("catDemoSetSwitch");
  if (setSw) {
    setSw.addEventListener("click", function () {
      var next = setSw.getAttribute("aria-checked") !== "true";
      setSw.setAttribute("aria-checked", String(next));
    });
  }
  var radioCards = doc.querySelectorAll("[data-cat-radio-card]");
  radioCards.forEach(function (card) {
    card.addEventListener("click", function () {
      radioCards.forEach(function (o) {
        var on = o === card;
        o.classList.toggle("is-selected", on);
        o.setAttribute("aria-checked", String(on));
      });
    });
  });

  /* =========================================================================
   * 8. Action Affordance 8-Type Catalog Specimen Interactions
   * ========================================================================= */
  var affSec = doc.getElementById("sec-action-affordance");
  if (affSec) {
    if (window.fdaiActionAffordance && typeof window.fdaiActionAffordance.enhance === "function") {
      window.fdaiActionAffordance.enhance(affSec);
    }
    var affStatus = doc.getElementById("catAffStatusText");
    var setAffStatus = function (msg) {
      if (affStatus) affStatus.textContent = msg;
    };

    var drawerBackdrop = doc.getElementById("catAffDemoDrawerBackdrop");
    var drawerTitle = doc.getElementById("catAffDemoDrawerTitle");
    var lastDrawerTrigger = null;
    var closeAffDrawer = function () {
      if (!drawerBackdrop || drawerBackdrop.hidden) return;
      drawerBackdrop.hidden = true;
      if (lastDrawerTrigger && typeof lastDrawerTrigger.focus === "function") lastDrawerTrigger.focus();
    };
    var openAffSidebarPreview = function (title, trigger) {
      setAffStatus("우측 사이드바 열기(sidebar) 표본 실행: '" + title + "' 상세 드로어를 표시했습니다.");
      if (drawerBackdrop) {
        lastDrawerTrigger = trigger || null;
        if (drawerTitle) drawerTitle.textContent = title + " · 우측 사이드바 표본";
        drawerBackdrop.hidden = false;
        var closeBtn = doc.getElementById("catAffDemoDrawerCloseBtn");
        if (closeBtn) closeBtn.focus();
      }
    };
    ["catAffDemoDrawerCloseBtn", "catAffDemoDrawerDoneBtn"].forEach(function (id) {
      var b = doc.getElementById(id);
      if (b) b.addEventListener("click", closeAffDrawer);
    });
    if (drawerBackdrop) {
      drawerBackdrop.addEventListener("click", function (ev) {
        if (ev.target === drawerBackdrop) closeAffDrawer();
      });
      doc.addEventListener("keydown", function (ev) {
        if (ev.key === "Escape" && !drawerBackdrop.hidden) closeAffDrawer();
      });
    }
    ["catAffDemoSidebarBtn", "catAffDemoSidebarAccentBtn"].forEach(function (id) {
      var b = doc.getElementById(id);
      if (b) b.addEventListener("click", function () { openAffSidebarPreview(b.textContent.trim(), b); });
    });

    var modalBackdrop = doc.getElementById("catAffDemoModalBackdrop");
    var modalTitle = doc.getElementById("catAffDemoModalTitle");
    var modalBody = doc.getElementById("catAffDemoModalBody");
    var lastModalTrigger = null;
    var openAffModal = function (trigger, heading, desc) {
      if (!modalBackdrop) return;
      lastModalTrigger = trigger || null;
      if (modalTitle) modalTitle.textContent = heading;
      if (modalBody) {
        var p = doc.createElement("p");
        p.style.margin = "0";
        p.textContent = desc;
        modalBody.replaceChildren(p);
      }
      modalBackdrop.hidden = false;
      setAffStatus("모달 창 열기(modal) 표본 실행: '" + heading + "' 다이얼로그를 열었습니다.");
      var closeBtn = doc.getElementById("catAffDemoModalCloseBtn");
      if (closeBtn) closeBtn.focus();
    };
    var closeAffModal = function () {
      if (!modalBackdrop || modalBackdrop.hidden) return;
      modalBackdrop.hidden = true;
      if (lastModalTrigger && typeof lastModalTrigger.focus === "function") lastModalTrigger.focus();
    };
    [
      ["catAffDemoModalBtn", "전체 프롬프트 보기 (모달 A안)", "data-action-surface=\"modal\" 표본입니다. 조회 전용 중앙 팝업으로 본문을 확인하고 Esc 또는 닫기 버튼으로 복귀합니다."],
      ["catAffDemoModalWriteBtn", "새 인시던트 등록 (쓰기 확인 모달)", "data-action-surface=\"modal\" + data-action-risk=\"write\" 표본입니다. 좌측 확인 점과 툴팁으로 원장 기록 전 확인 단계가 있음을 사전 예고합니다."],
      ["catAffCompareModalA", "모달 기호 A안 · 창 팝업형", "사이드바 분할([ |▌ ])과 시각적 대칭을 이루고 외부 새 탭(↗) 화살표와 충돌하지 않는 창 팝업형 모달 기호입니다."],
      ["catAffCompareModalB", "모달 기호 B안 · 확대 팝업형", "전체 보기·확대 의미를 강조하는 대각선 확대형(⤢) 모달 기호 비교안입니다."],
      ["catAffAfterModalBtn", "전체 프롬프트 보기 (After 툴바 표본)", "복합 툴바에서 '단계 상세(사이드바)' 및 '추적 열기(화면 이동)'와 명확히 구분되는 모달 열기 표본입니다."]
    ].forEach(function (spec) {
      var b = doc.getElementById(spec[0]);
      if (b) b.addEventListener("click", function () { openAffModal(b, spec[1], spec[2]); });
    });
    ["catAffDemoModalCloseBtn", "catAffDemoModalCancelBtn", "catAffDemoModalOkBtn"].forEach(function (id) {
      var b = doc.getElementById(id);
      if (b) b.addEventListener("click", function () {
        if (id === "catAffDemoModalOkBtn") setAffStatus("모달 확인 버튼 클릭됨 (표본 데모이므로 실제 원장은 변경하지 않습니다).");
        closeAffModal();
      });
    });
    if (modalBackdrop) {
      modalBackdrop.addEventListener("click", function (ev) {
        if (ev.target === modalBackdrop) closeAffModal();
      });
      doc.addEventListener("keydown", function (ev) {
        if (ev.key === "Escape" && !modalBackdrop.hidden) closeAffModal();
      });
    }

    var bindCopyDemo = function (id, payload) {
      var b = doc.getElementById(id);
      if (!b) return;
      b.addEventListener("click", function () {
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(payload).catch(function () {});
        }
        if (window.fdaiActionAffordance && typeof window.fdaiActionAffordance.setCopied === "function") {
          window.fdaiActionAffordance.setCopied(b, true);
          window.setTimeout(function () { window.fdaiActionAffordance.setCopied(b, false); }, 1600);
        }
        setAffStatus("클립보드 복사(copy) 표본 실행: 좌측 기호가 1.6초 동안 체크(✓)로 전환됩니다.");
      });
    };
    bindCopyDemo("catAffDemoCopyBtn", "publicNetworkAccess: Disabled");
    bindCopyDemo("catAffDemoCopyLinkBtn", window.location.origin + "/components#sec-action-affordance");
    bindCopyDemo("catAffAfterCopyBtn", "fdai-action-affordance-sample");

    var menuBtn = doc.getElementById("catAffDemoMenuBtn");
    var menuPop = doc.getElementById("catAffDemoPopover");
    if (menuBtn && menuPop) {
      var closeMenuPop = function () {
        menuPop.hidden = true;
        menuBtn.setAttribute("aria-expanded", "false");
      };
      menuBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        var nextOpen = menuPop.hidden;
        menuPop.hidden = !nextOpen;
        menuBtn.setAttribute("aria-expanded", String(nextOpen));
        setAffStatus(nextOpen ? "드롭다운 메뉴(menu) 펼침: 우측 셰브론이 180도 회전했습니다." : "드롭다운 메뉴를 접었습니다.");
      });
      menuPop.querySelectorAll("[data-cat-aff-menu-item]").forEach(function (mi) {
        mi.addEventListener("click", function () {
          var lbl = mi.getAttribute("data-cat-aff-menu-item") || "메뉴 항목";
          closeMenuPop();
          if (lbl.indexOf("인스펙터") !== -1) openAffSidebarPreview("메뉴에서 연 상세 인스펙터");
          else setAffStatus("드롭다운 메뉴 항목 선택: '" + lbl + "' (메뉴 내부 항목도 동일한 동작 기호를 상속합니다).");
        });
      });
      doc.addEventListener("click", function (ev) {
        if (!menuPop.hidden && !menuPop.contains(ev.target) && ev.target !== menuBtn) closeMenuPop();
      });
    }
    var filtMenuBtn = doc.getElementById("catAffDemoFilterMenuBtn");
    if (filtMenuBtn) {
      filtMenuBtn.addEventListener("click", function () {
        var next = filtMenuBtn.getAttribute("aria-expanded") !== "true";
        filtMenuBtn.setAttribute("aria-expanded", String(next));
        setAffStatus(next ? "세부 필터 펼침 상태(aria-expanded=true): 셰브론 180도 회전 확인." : "세부 필터 접힘 상태(aria-expanded=false).");
      });
    }

    ["catAffDemoDlCsvBtn", "catAffDemoDlPdfBtn"].forEach(function (id) {
      var b = doc.getElementById(id);
      if (b) b.addEventListener("click", function () {
        setAffStatus("파일 다운로드(download) 표본 클릭: '" + b.textContent.trim() + "' (표본 데모에서는 실제 파일을 내려받지 않고 동작만 확인합니다).");
      });
    });
    ["catAffDemoChatBtn", "catAffDemoBriefBtn"].forEach(function (id) {
      var b = doc.getElementById(id);
      if (b) b.addEventListener("click", function () {
        setAffStatus("채팅 패널 열기(chat) 표본 클릭: '" + b.textContent.trim() + "' 현재 항목 맥락을 담아 채팅 패널로 인계합니다.");
      });
    });
    affSec.querySelectorAll("[data-cat-aff-ping]").forEach(function (b) {
      b.addEventListener("click", function () {
        var kind = b.getAttribute("data-cat-aff-ping") || "";
        if (b.getAttribute("data-action-surface") === "sidebar") openAffSidebarPreview(b.textContent.trim());
        else setAffStatus("표본 클릭 확인: " + kind);
      });
    });
  }
})();
