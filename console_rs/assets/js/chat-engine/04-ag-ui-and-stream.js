// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* 6b. Zero-Dependency Declarative AG-UI Visuals Preference (default ON) + Pure-SVG/DOM Surface Renderer */
  const VISUALS_KEY_FULL = "fdai-chat-visuals-fullscreen";
  const VISUALS_KEY_SIDEBAR = "fdai-chat-visuals-sidebar";
  function detectVisualSurfaceMode() {
    try {
      const sidebar = document.getElementById("fdaiChatSidebar");
      if (sidebar && !sidebar.classList.contains("is-fullscreen")) {
        return "sidebar";
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    return "fullscreen";
  }
  function readVisualsEnabled(explicitMode) {
    const mode = explicitMode || detectVisualSurfaceMode();
    const key = mode === "sidebar" ? VISUALS_KEY_SIDEBAR : VISUALS_KEY_FULL;
    try {
      const v = window.localStorage.getItem(key);
      if (v === "0" || v === "false") return false;
      if (v === "1" || v === "true") return true;
      return true;
    } catch {
      return true;
    }
  }
  function syncVisualToggleButtons(enabled) {
    const isEn = !!(window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn());
    document.querySelectorAll("[data-chat-visuals-toggle]").forEach((btn) => {
      btn.setAttribute("aria-checked", enabled ? "true" : "false");
      btn.classList.toggle("is-on", enabled);
      const lbl = btn.querySelector(".ed-visuals-toggle-lbl");
      if (lbl) lbl.textContent = enabled ? (isEn ? "On" : "켜짐") : (isEn ? "Off" : "꺼짐");
    });
  }
  function syncVisualsDomState(enabled) {
    try {
      document.documentElement.setAttribute("data-chat-visuals", enabled ? "on" : "off");
      syncVisualToggleButtons(enabled);
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
  }
  function setVisualsEnabled(enabled, explicitMode) {
    const mode = explicitMode || detectVisualSurfaceMode();
    const key = mode === "sidebar" ? VISUALS_KEY_SIDEBAR : VISUALS_KEY_FULL;
    const flag = !!enabled;
    try {
      window.localStorage.setItem(key, flag ? "1" : "0");
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    syncVisualsDomState(flag);
    try {
      window.dispatchEvent(new CustomEvent("fdai:chat-visuals-change", { detail: { enabled: flag, mode } }));
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
    return flag;
  }
  syncVisualsDomState(readVisualsEnabled());
  document.addEventListener("click", (ev) => {
    const btn = ev.target && typeof ev.target.closest === "function"
      ? ev.target.closest("[data-chat-visuals-toggle]")
      : null;
    if (!btn) return;
    ev.preventDefault();
    const mode = detectVisualSurfaceMode();
    setVisualsEnabled(!readVisualsEnabled(mode), mode);
  });
  window.addEventListener("fdai:locale-change", () => syncVisualToggleButtons(readVisualsEnabled()));
  window.fdaiChatVisuals = {
    detectMode: detectVisualSurfaceMode,
    isEnabled: readVisualsEnabled,
    setEnabled: setVisualsEnabled,
    sync: (explicitMode) => syncVisualsDomState(readVisualsEnabled(explicitMode)),
  };

  function safeAzureIconPath(rawIcon, kind) {
    const s = String(rawIcon || "").trim();
    if (/^\/(azure|vendor)-icons\//.test(s) && s.endsWith(".svg") && !s.includes("..")) {
      return s;
    }
    const map = {
      vnet: "/azure-icons/virtual-network.svg",
      subnet: "/azure-icons/subnet.svg",
      nsg: "/azure-icons/network-security-group.svg",
      pe: "/azure-icons/private-endpoint.svg",
      firewall: "/azure-icons/firewall.svg",
      aks: "/azure-icons/kubernetes-services.svg",
      pod: "/azure-icons/kubernetes-services.svg",
      vm: "/azure-icons/virtual-machine.svg",
      vmss: "/azure-icons/vm-scale-sets.svg",
      nic: "/azure-icons/network-interface.svg",
      lb: "/azure-icons/load-balancer.svg",
      pip: "/azure-icons/public-ip.svg",
      rg: "/azure-icons/resource-groups.svg",
      keyvault: "/azure-icons/key-vault.svg",
      postgres: "/azure-icons/postgresql.svg",
      database: "/azure-icons/postgresql.svg",
      disk: "/azure-icons/disks.svg",
      run_command: "/azure-icons/virtual-machine.svg",
      container_app: "/azure-icons/container-apps.svg",
      acr: "/azure-icons/container-registry.svg",
      identity: "/azure-icons/managed-identity.svg",
      dns: "/azure-icons/dns-zones.svg",
      apim: "/azure-icons/api-management-services.svg",
      openai: "/azure-icons/azure-openai.svg",
      storage: "/azure-icons/storage-account.svg",
      monitor: "/azure-icons/monitor.svg",
      policy: "/azure-icons/policy.svg",
    };
    return map[String(kind || "").toLowerCase()] || "/azure-icons/resource-graph.svg";
  }

  /** Height in pixels that a graph should fit in before it scrolls. */
  const GRAPH_FIT_HEIGHT = 680;

  // Shortens a name in the middle, because the ends tell similar names apart.
  function fitNodeName(name, room) {
    const width = (text) => Array.from(text).reduce((sum, c) => sum + (/[A-Z\u3130-\uD7AF_m]/.test(c) ? 10.4 : 7.2), 0);
    if (width(name) <= room) return name;
    let keep = name.length - 2;
    const cut = () => `${name.slice(0, Math.ceil(keep / 2))}…${name.slice(name.length - Math.floor(keep / 2))}`;
    while (keep > 4 && width(cut()) > room) keep -= 1;
    return cut();
  }

  function createAgUiSurfaceCard(surface, opts) {
    if (!surface || typeof surface !== "object" || !surface.kind) return null;
    const o = opts || {};
    const isEn = !!(window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn());
    const t = (ko, en) => (isEn ? en : ko);
    // What was settled before is not asked again.
    const lesson = surface.kind === "lesson" ? window.fdaiLesson?.(surface.payload) : null;
    if (surface.kind === "lesson" && !lesson) return null;
    const title = isEn ? (surface.title_en || surface.title_ko || surface.kind) : (surface.title_ko || surface.title_en || surface.kind);
    const subtitle = isEn ? (surface.subtitle_en || surface.subtitle_ko || "") : (surface.subtitle_ko || surface.subtitle_en || "");
    const payload = surface.payload && typeof surface.payload === "object" ? surface.payload : {};

    const toolsWrap = el("div", { className: "ed-agui-tools" });
    const bodyWrap = el("div", { className: "ed-agui-body" });
    const card = el(
      "section",
      {
        className: "ed-agui-card",
        // The console words this card, also when it stands inside an answer.
        "data-i18n-notes": "",
        "data-agui-surface": String(surface.surface_id || ""),
        "data-agui-kind": String(surface.kind || ""),
        "aria-label": title,
      },
      [
        el("div", { className: "ed-agui-head" }, [
          el("div", { className: "ed-agui-head-text" }, [
            el("span", { className: "ed-agui-title" }, title),
            subtitle ? el("span", { className: "ed-agui-sub" }, subtitle) : null,
          ]),
          toolsWrap,
        ]),
        bodyWrap,
      ]
    );

    const dispatchUiAction = async (actionId, params) => {
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      const timer = ctrl ? window.setTimeout(() => ctrl.abort(), 10000) : null;
      try {
        const resp = await fetch("/api/v1/chat/ui-action", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          signal: ctrl ? ctrl.signal : undefined,
          body: JSON.stringify({ action_id: actionId, params: params || {} }),
        });
        const data = await resp.json().catch(() => ({}));
        return { ok: resp.ok, status: resp.status, data };
      } catch {
        return { ok: false, status: 0, data: { error: "network_or_timeout" } };
      } finally {
        if (timer) window.clearTimeout(timer);
      }
    };

    if (surface.kind === "topology_graph") {
      let graphCleanupCtrl = null;
      let activeGraphRo = null;
      const renderGraphContent = (graphPayload) => {
        if (graphCleanupCtrl) {
          try { graphCleanupCtrl.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        }
        if (activeGraphRo) {
          try { activeGraphRo.disconnect(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
          activeGraphRo = null;
        }
        graphCleanupCtrl = typeof AbortController === "function" ? new AbortController() : null;
        const graphSig = graphCleanupCtrl ? graphCleanupCtrl.signal : undefined;
        bodyWrap.replaceChildren();
        const nodes = Array.isArray(graphPayload.nodes) ? graphPayload.nodes : [];
        const edges = Array.isArray(graphPayload.edges) ? graphPayload.edges : [];
        const columns = Array.isArray(graphPayload.columns) ? graphPayload.columns : [];
        const vb = graphPayload.view_box || { width: 760, height: 280 };
        const vbW = Math.max(360, Number(vb.width) || 760);
        const vbH = Math.max(200, Number(vb.height) || 280);
        let zoom = 1.0;

        const svg = svgNode("svg", "ed-agui-svg", {
          viewBox: `0 0 ${vbW} ${vbH}`,
          role: "img",
          "aria-label": title,
        });
        const defs = svgNode("defs", "");
        const markerId = `agui-arrow-${String(surface.surface_id || "g").replace(/[^a-zA-Z0-9_-]/g, "")}-${Math.floor(Math.random() * 10000)}`;
        const marker = svgNode("marker", "", {
          id: markerId,
          viewBox: "0 0 10 10",
          refX: "8",
          refY: "5",
          markerWidth: "6",
          markerHeight: "6",
          orient: "auto-start-reverse",
        });
        marker.appendChild(svgNode("path", "", { d: "M 0 1 L 10 5 L 0 9 z", fill: "currentColor" }));
        defs.appendChild(marker);
        svg.appendChild(defs);

        const laneLayer = svgNode("g", "ed-agui-lane-layer");
        const edgeLayer = svgNode("g", "ed-agui-edge-layer");
        const nodeLayer = svgNode("g", "ed-agui-node-layer");
        svg.append(laneLayer, edgeLayer, nodeLayer);

        // Structured hop column lane guides & headers
        columns.forEach((col) => {
          const cx = Number(col.x) || 0;
          const cw = Number(col.w) || 216;
          laneLayer.appendChild(
            svgNode("rect", "ed-agui-lane-bg", {
              x: String(cx - 8),
              y: "8",
              width: String(cw + 16),
              height: String(Math.max(120, vbH - 16)),
              rx: "6",
            })
          );
          const hdrTxt = svgNode("text", "ed-agui-lane-hdr", {
            x: String(cx + 4),
            y: "28",
          });
          const lbl = isEn ? (col.label_en || `Hop ${col.hop}`) : (col.label_ko || `Hop ${col.hop}`);
          hdrTxt.textContent = `${lbl} · ${col.count || 0}`;
          laneLayer.appendChild(hdrTxt);
        });

        const edgeDomRefs = [];
        edges.forEach((e) => {
          const safeD = safeSvgPathD(e.path_d);
          if (!safeD) return;
          const path = svgNode("path", "ed-agui-edge", {
            d: safeD,
            "marker-end": `url(#${markerId})`,
          });
          edgeLayer.appendChild(path);
          if (!e.label_shared && (e.label_ko || e.label_en || e.link_type) && Number.isFinite(e.mid_x) && Number.isFinite(e.mid_y)) {
            const rawLbl = String(isEn ? (e.label_en || e.link_type || "") : (e.label_ko || e.link_type || "")).slice(0, 18);
            const hasCjk = /[\u3130-\uD7AF]/.test(rawLbl);
            const pillW = Math.max(46, Math.round(rawLbl.length * (hasCjk ? 11.2 : 6.8) + 16));
            const pill = svgNode("rect", "ed-agui-edge-pill", {
              x: String(Number(e.mid_x) - pillW / 2),
              y: String(Number(e.mid_y) - 11),
              width: String(pillW),
              height: "18",
              rx: "9",
            });
            const lbl = svgNode("text", "ed-agui-edge-lbl", {
              x: String(e.mid_x),
              y: String(Number(e.mid_y) + 2),
              "text-anchor": "middle",
            });
            lbl.textContent = rawLbl;
            edgeLayer.append(pill, lbl);
          }
          edgeDomRefs.push({ edge: e, el: path });
        });

        const selLabel = el("span", {}, t("리소스를 누르면 그 리소스를 중심으로 다시 보거나 질문할 수 있습니다.", "Select a resource to center the graph on it or to ask about it."));
        const expandBtn = el("button", { type: "button", className: "ed-agui-tool-btn", hidden: true }, t("이 리소스 중심으로 보기", "Center on this"));
        const askBtn = el("button", { type: "button", className: "ed-agui-tool-btn", hidden: true }, t("이 리소스 질문", "Ask about this"));
        const selBar = el("div", { className: "ed-agui-selbar" }, [selLabel, el("div", { className: "ed-agui-tools" }, [expandBtn, askBtn])]);
        let selectedNode = null;
        const nodeDomMap = new Map();

        const selectNode = (n) => {
          selectedNode = n;
          nodeDomMap.forEach((g, id) => g.classList.toggle("is-selected", id === n.id));
          edgeDomRefs.forEach((ref) => {
            const linked = ref.edge.from === n.id || ref.edge.to === n.id;
            ref.el.classList.toggle("is-highlight", linked);
          });
          const kLbl = isEn ? (n.kind_label_en || n.kind) : (n.kind_label_ko || n.kind);
          const zLbl = isEn ? (n.zone_label_en || `Hop ${n.hop}`) : (n.zone_label_ko || `Hop ${n.hop}`);
          selLabel.textContent = `${n.label} (${kLbl} · ${zLbl})`;
          expandBtn.hidden = false;
          askBtn.hidden = typeof o.onQuickAsk !== "function";
        };

        nodes.forEach((n) => {
          const g = svgNode("g", `ed-agui-node${n.is_seed ? " is-seed" : ""}`, {
            transform: `translate(${Number(n.x) || 0}, ${Number(n.y) || 0})`,
            tabindex: "0",
            role: "button",
            "aria-label": `${n.label} (${n.kind}, Hop ${n.hop})`,
          });
          const w = Number(n.w) || 216;
          const h = Number(n.h) || 52;
          const titleTag = svgNode("title", "");
          titleTag.textContent = `${n.label}\n${n.id}`;
          g.appendChild(titleTag);
          g.appendChild(svgNode("rect", "", { width: String(w), height: String(h) }));
          // Official local Azure SVG icon
          const iconHref = safeAzureIconPath(n.icon, n.kind);
          const iconImg = svgNode("image", "ed-agui-node-icon", {
            href: iconHref,
            x: "10",
            y: String(Math.round((h - 24) / 2)),
            width: "24",
            height: "24",
          });
          g.appendChild(iconImg);
          const tMain = svgNode("text", "ed-agui-node-title", { x: "42", y: String(h / 2 - 4) });
          const rawName = String(n.label || "");
          tMain.textContent = fitNodeName(rawName, w - 54);
          const tSub = svgNode("text", "ed-agui-node-sub", { x: "42", y: String(h / 2 + 13) });
          const kLbl = isEn ? (n.kind_label_en || n.kind || "Resource") : (n.kind_label_ko || n.kind || "리소스");
          tSub.textContent = kLbl;
          g.append(tMain, tSub);
          g.addEventListener("click", () => selectNode(n));
          g.addEventListener("keydown", (ev) => {
            if (ev.key === "Enter" || ev.key === " ") {
              ev.preventDefault();
              selectNode(n);
            }
          });
          nodeLayer.appendChild(g);
          nodeDomMap.set(n.id, g);
        });

        expandBtn.addEventListener("click", async () => {
          if (!selectedNode) return;
          expandBtn.disabled = true;
          selLabel.textContent = t(`${selectedNode.label} 중심으로 다시 그리는 중…`, `Centering on ${selectedNode.label}…`);
          const res = await dispatchUiAction("expand_hop", { node_id: selectedNode.id, max_hops: 3 });
          expandBtn.disabled = false;
          if (res.ok && res.data && res.data.surface && res.data.surface.payload) {
            renderGraphContent(res.data.surface.payload);
          } else {
            selLabel.textContent = t("더 기록된 관계가 없거나 조회할 수 없습니다.", "No further relations are recorded, or they could not be read.");
          }
        });
        askBtn.addEventListener("click", () => {
          if (!selectedNode || typeof o.onQuickAsk !== "function") return;
          o.onQuickAsk(
            isEn
              ? `Analyze the dependencies, posture risks, and recent changes for ${selectedNode.label}`
              : `${selectedNode.label} 리소스의 연결 관계, 보안/운영 위험 및 최근 변경 이력을 심층 분석해줘`
          );
        });

        // A narrow card lists each resource with its relations, because a graph would not fit.
        const nodeById = new Map(nodes.map((n) => [n.id, n]));
        const kindOf = (n) => (isEn ? (n.kind_label_en || n.kind) : (n.kind_label_ko || n.kind)) || "";
        const nameButton = (n) => {
          const btn = el("button", { type: "button", className: "ed-agui-rel-node" }, [
            el("img", { src: safeAzureIconPath(n.icon, n.kind), alt: "", width: "16", height: "16" }),
            el("strong", {}, String(n.label || "")),
            el("span", {}, kindOf(n)),
          ]);
          btn.addEventListener("click", () => selectNode(n));
          return btn;
        };
        const relationGroups = new Map();
        edges.forEach((e) => {
          if (!nodeById.has(e.from) || !nodeById.has(e.to)) return;
          const relation = String((isEn ? e.label_en : e.label_ko) || e.link_type || "");
          const byRelation = relationGroups.get(e.from) || new Map();
          byRelation.set(relation, [...(byRelation.get(relation) || []), nodeById.get(e.to)]);
          relationGroups.set(e.from, byRelation);
        });
        const relationList = el(
          "div",
          { className: "ed-agui-tree", hidden: true },
          Array.from(relationGroups, ([fromId, byRelation]) =>
            el("div", { className: "ed-agui-rel" }, [
              nameButton(nodeById.get(fromId)),
              ...Array.from(byRelation, ([relation, targets]) =>
                el("div", { className: "ed-agui-rel-group" }, [
                  el("span", { className: "ed-agui-rel-lbl" }, `${relation} ${targets.length} →`),
                  ...targets.map(nameButton),
                ])
              ),
            ])
          )
        );

        // Canvas stage with Ctrl+Scroll zoom, drag pan, and the shared zoom hint
        const svgWrap = el("div", { className: "ed-agui-svg-wrap ed-agui-canvas-scroll" }, svg);
        const zoomKey = /Mac|iPhone|iPad/i.test(navigator.platform || navigator.userAgent || "") ? "⌘" : "Ctrl";
        const cornerHint = el(
          "div",
          { className: "ed-agui-canvas-hint", "aria-hidden": "true" },
          t(`${zoomKey} + 스크롤로 확대/축소`, `${zoomKey} + scroll to zoom`)
        );
        const canvasStage = el("div", { className: "ed-agui-canvas-stage" }, [svgWrap, cornerHint]);

        const zoomInBtn = el("button", { type: "button", className: "ed-agui-tool-btn", "aria-label": t("확대", "Zoom in") }, "+");
        const zoomOutBtn = el("button", { type: "button", className: "ed-agui-tool-btn", "aria-label": t("축소", "Zoom out") }, "−");
        const resetBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, "100%");
        const fsBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("전체화면", "Fullscreen"));
        const exportBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, "SVG");

        // True-pixel zoom: NEVER stretch viewBox > 1:1 on initial fit (keeps SVG fonts crisp 12px),
        // and apply explicit px width/height so global `svg { max-width: 100% }` can NEVER block zoom!
        const computeFitZoom = (containerEl) => {
          const cw = (containerEl && containerEl.clientWidth) ? containerEl.clientWidth - 20 : 720;
          if (cw <= 0) return 0.9;
          return Math.max(0.57, Math.min(1.0, cw / vbW, GRAPH_FIT_HEIGHT / vbH));
        };
        // A graph that is larger than its frame opens on the resource that the question is about.
        const showSeed = () => {
          const seed = nodes.find((n) => n.is_seed) || nodes[0];
          if (!seed) return;
          const center = (at, size) => ((Number(at) || 0) + size / 2) * zoom;
          svgWrap.scrollLeft = Math.max(0, center(seed.x, Number(seed.w) || 220) - svgWrap.clientWidth / 2);
          svgWrap.scrollTop = Math.max(0, center(seed.y, Number(seed.h) || 52) - svgWrap.clientHeight / 2);
        };
        const applyZoom = (anchorEvent) => {
          const prevW = parseFloat(svg.style.width) || (vbW * zoom);
          const prevH = parseFloat(svg.style.height) || (vbH * zoom);
          zoom = Math.max(0.45, Math.min(2.8, Math.round(zoom * 100) / 100));
          const nextW = Math.round(vbW * zoom);
          const nextH = Math.round(vbH * zoom);
          svg.setAttribute("width", String(nextW));
          svg.setAttribute("height", String(nextH));
          svg.style.width = `${nextW}px`;
          svg.style.height = `${nextH}px`;
          resetBtn.textContent = `${Math.round(zoom * 100)}%`;
          if (anchorEvent && prevW > 0 && prevH > 0) {
            const rect = svgWrap.getBoundingClientRect();
            const relX = (svgWrap.scrollLeft + (anchorEvent.clientX - rect.left)) / prevW;
            const relY = (svgWrap.scrollTop + (anchorEvent.clientY - rect.top)) / prevH;
            svgWrap.scrollLeft = Math.max(0, relX * nextW - (anchorEvent.clientX - rect.left));
            svgWrap.scrollTop = Math.max(0, relY * nextH - (anchorEvent.clientY - rect.top));
          }
        };

        svgWrap.addEventListener(
          "wheel",
          (ev) => {
            if (ev.ctrlKey || ev.metaKey) {
              ev.preventDefault();
              ev.stopPropagation();
              window.FdaiParts?.zoomKnown();
              zoom += ev.deltaY < 0 ? 0.18 : -0.18;
              applyZoom(ev);
            } else {
              window.FdaiParts?.zoomFlash(canvasStage);
            }
          },
          { passive: false }
        );

        let dragState = null;
        svgWrap.addEventListener("mousedown", (ev) => {
          if (ev.button !== 0 || ev.target.closest(".ed-agui-node")) return;
          dragState = { x: ev.clientX, y: ev.clientY, sl: svgWrap.scrollLeft, st: svgWrap.scrollTop };
          svgWrap.classList.add("is-dragging");
        });
        window.addEventListener("mousemove", (ev) => {
          if (!dragState) return;
          svgWrap.scrollLeft = dragState.sl - (ev.clientX - dragState.x);
          svgWrap.scrollTop = dragState.st - (ev.clientY - dragState.y);
        }, graphSig ? { signal: graphSig } : undefined);
        window.addEventListener("mouseup", () => {
          if (!dragState) return;
          dragState = null;
          svgWrap.classList.remove("is-dragging");
        }, graphSig ? { signal: graphSig } : undefined);

        zoomInBtn.addEventListener("click", () => { zoom += 0.25; applyZoom(); });
        zoomOutBtn.addEventListener("click", () => { zoom -= 0.25; applyZoom(); });
        resetBtn.addEventListener("click", () => { zoom = computeFitZoom(svgWrap); applyZoom(); });
        exportBtn.addEventListener("click", () => {
          try {
            const xml = new XMLSerializer().serializeToString(svg);
            const blob = new Blob([xml], { type: "image/svg+xml;charset=utf-8" });
            const url = URL.createObjectURL(blob);
            const a = document.createElement("a");
            a.href = url;
            a.download = `${String(surface.surface_id || "fdai-topology").replace(/[^a-zA-Z0-9_-]/g, "_")}.svg`;
            a.click();
            window.setTimeout(() => URL.revokeObjectURL(url), 1500);
          } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e); }
        });

        // Fullscreen Lightbox Modal for comfortable full-viewport graph exploration
        fsBtn.addEventListener("click", () => {
          const prevZoom = zoom;
          const fsZoomOut = el("button", { type: "button", className: "ed-agui-tool-btn" }, "−");
          const fsZoomFit = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("화면 맞춤", "Fit"));
          const fsZoomIn = el("button", { type: "button", className: "ed-agui-tool-btn" }, "+");
          const fsCloseBtn = el("button", { type: "button", className: "ed-agui-tool-btn" }, t("닫기 (Esc)", "Close (Esc)"));
          const fsBody = el("div", { className: "ed-agui-fs-body" });
          const modal = el("div", { className: "ed-agui-fs-modal", role: "dialog", "aria-modal": "true", "aria-label": title }, [
            el("div", { className: "ed-agui-fs-head" }, [
              el("div", { className: "ed-agui-head-text" }, [
                el("span", { className: "ed-agui-title" }, title),
                subtitle ? el("span", { className: "ed-agui-sub" }, subtitle) : null,
              ]),
              el("div", { className: "ed-agui-tools" }, [fsZoomOut, fsZoomFit, fsZoomIn, fsCloseBtn]),
            ]),
            fsBody,
          ]);
          const backdrop = el("div", { className: "ed-agui-fs-backdrop" }, modal);
          const closeFs = () => {
            document.removeEventListener("keydown", onEsc);
            canvasStage.classList.remove("is-fullscreen-stage");
            canvasStage.hidden = false;
            bodyWrap.prepend(canvasStage);
            bodyWrap.appendChild(selBar);
            zoom = prevZoom;
            applyZoom();
            backdrop.remove();
          };
          const onEsc = (ev) => {
            if (ev.key === "Escape") {
              ev.preventDefault();
              closeFs();
            }
          };
          fsCloseBtn.addEventListener("click", closeFs);
          backdrop.addEventListener("click", (ev) => {
            if (ev.target === backdrop) closeFs();
          });
          fsZoomIn.addEventListener("click", () => { zoom += 0.25; applyZoom(); });
          fsZoomOut.addEventListener("click", () => { zoom -= 0.25; applyZoom(); });
          fsZoomFit.addEventListener("click", () => { zoom = computeFitZoom(svgWrap); applyZoom(); });
          document.addEventListener("keydown", onEsc);
          canvasStage.hidden = false;
          canvasStage.classList.add("is-fullscreen-stage");
          fsBody.append(canvasStage, selBar);
          document.body.appendChild(backdrop);
          window.requestAnimationFrame(() => {
            zoom = Math.min(1.15, Math.max(0.85, computeFitZoom(svgWrap)));
            applyZoom();
          });
        });

        toolsWrap.querySelectorAll("[data-agui-zoom-ctl]").forEach((n) => n.remove());
        [zoomOutBtn, resetBtn, zoomInBtn, fsBtn, exportBtn].forEach((b) => {
          b.setAttribute("data-agui-zoom-ctl", "1");
          toolsWrap.appendChild(b);
        });

        bodyWrap.append(canvasStage, relationList, selBar);
        window.requestAnimationFrame(() => {
          zoom = computeFitZoom(svgWrap);
          applyZoom();
          showSeed();
        });

        if (typeof ResizeObserver === "function") {
          activeGraphRo = new ResizeObserver((entries) => {
            if (canvasStage.classList.contains("is-fullscreen-stage")) return;
            const w = entries[0]?.contentRect?.width || 600;
            const narrow = w > 0 && w <= 440;
            canvasStage.hidden = narrow;
            relationList.hidden = !narrow;
            [zoomOutBtn, resetBtn, zoomInBtn].forEach((b) => { b.hidden = narrow; });
          });
          activeGraphRo.observe(card);
        }
      };
      renderGraphContent(payload);
    } else if (surface.kind === "cidr_overlap_map") {
      const tracks = Array.isArray(payload.tracks) ? payload.tracks : [];
      // Clear Legend bar so users immediately understand Track A, Track B, and Collision Zone
      const legend = el("div", { className: "ed-agui-cidr-legend" }, [
        el("span", { className: "ed-agui-legend-item" }, [el("span", { className: "ed-agui-swatch seg-a" }), el("span", {}, t("VNet A 주소 대역", "VNet A CIDR"))]),
        el("span", { className: "ed-agui-legend-item" }, [el("span", { className: "ed-agui-swatch seg-b" }), el("span", {}, t("VNet B 주소 대역", "VNet B CIDR"))]),
        el("span", { className: "ed-agui-legend-item" }, [el("span", { className: "ed-agui-swatch seg-ov" }), el("span", {}, t("겹침(충돌) IP 구간", "Overlapping IP Range"))]),
      ]);
      bodyWrap.appendChild(legend);

      const listWrap = el("div", { className: "ed-agui-cidr-list" });
      const INITIAL_SHOW = 5;
      const hiddenCards = [];

      tracks.forEach((tr, idx) => {
        const relLabel = isEn
          ? (tr.relation_en || tr.relation || "Overlap")
          : (tr.relation_ko || (tr.relation === "identical" ? "완전 동일 대역" : tr.relation === "contains" ? "A가 B 포함" : tr.relation === "contained_by" ? "B가 A 포함" : "부분 대역 충돌"));
        const ovLeft = Number(tr.overlap_left_pct) || 0;
        const ovWidth = Number(tr.overlap_width_pct) || 0;

        const buildLane = (vnetName, cidrText, ipCountFmt, leftPct, widthPct, segClass) =>
          el("div", { className: "ed-agui-cidr-lane" }, [
            el("div", { className: "ed-agui-cidr-lane-lbl" }, [
              el("img", { src: "/azure-icons/virtual-network.svg", alt: "", width: "14", height: "14" }),
              el("span", { className: "ed-agui-cidr-vnet" }, String(vnetName || "")),
              el("code", { className: "cs-inline-code" }, String(cidrText || "")),
              ipCountFmt ? el("span", { className: "ed-agui-cidr-ips" }, `${ipCountFmt} IPs`) : null,
            ]),
            el("div", { className: "ed-agui-cidr-rail" }, [
              el("div", { className: `ed-agui-cidr-seg ${segClass}`, style: `left:${Number(leftPct) || 0}%;width:${Math.max(4, Number(widthPct) || 4)}%` }),
              ovWidth > 0
                ? el("div", { className: "ed-agui-cidr-ov-band", style: `left:${ovLeft}%;width:${Math.max(4, ovWidth)}%`, "aria-hidden": "true" })
                : null,
            ]),
          ]);

        const ovCaption = tr.overlap_range
          ? t(
              `충돌 구간: ${tr.overlap_range} (${tr.overlap_ip_count_fmt || tr.overlap_ip_count || ""} IPs) — VNet 피어링 시 라우팅 충돌 발생`,
              `Overlap: ${tr.overlap_range} (${tr.overlap_ip_count_fmt || tr.overlap_ip_count || ""} IPs) — blocks direct VNet peering`
            )
          : t("동일/중첩 IPv4 대역으로 직접 VNet 피어링 불가", "Overlapping IPv4 address space blocks direct peering");

        const pairCard = el("div", { className: "ed-agui-cidr-track", hidden: idx >= INITIAL_SHOW }, [
          el("div", { className: "ed-agui-cidr-pair-head" }, [
            el("span", { className: "ed-agui-cidr-idx" }, `#${idx + 1}`),
            el("span", { className: "cs-badge tone-neutral" }, relLabel),
          ]),
          buildLane(tr.vnet_a, tr.cidr_a, tr.a_ip_count_fmt, tr.a_left_pct, tr.a_width_pct, "seg-a"),
          buildLane(tr.vnet_b, tr.cidr_b, tr.b_ip_count_fmt, tr.b_left_pct, tr.b_width_pct, "seg-b"),
          el("div", { className: "ed-agui-cidr-foot" }, ovCaption),
        ]);
        if (idx >= INITIAL_SHOW) hiddenCards.push(pairCard);
        listWrap.appendChild(pairCard);
      });
      bodyWrap.appendChild(listWrap);

      if (hiddenCards.length > 0) {
        let expanded = false;
        const moreBtn = el(
          "button",
          { type: "button", className: "ed-agui-tool-btn ed-agui-more-btn" },
          t(`나머지 ${hiddenCards.length}쌍 모두 펼치기`, `Show ${hiddenCards.length} more pairs`)
        );
        moreBtn.addEventListener("click", () => {
          expanded = !expanded;
          hiddenCards.forEach((c) => { c.hidden = !expanded; });
          moreBtn.textContent = expanded
            ? t("상위 5쌍만 접기", "Collapse to top 5")
            : t(`나머지 ${hiddenCards.length}쌍 모두 펼치기`, `Show ${hiddenCards.length} more pairs`);
        });
        bodyWrap.appendChild(moreBtn);
      }
    } else if (surface.kind === "twin_conformal_chart") {
      const branches = Array.isArray(payload.branches) ? payload.branches : [];
      if (payload.abstained_unknown) {
        bodyWrap.appendChild(
          el("p", { className: "ed-insight-note" }, t("3-valued 불확실 억제자(Unknown) 감지: 자동 권장을 안전 기권했습니다.", "3-valued Unknown inhibitor detected: automatic recommendation abstained safely."))
        );
      }
      const rowH = 38;
      const svgH = Math.max(84, branches.length * rowH + 28);
      const svg = svgNode("svg", "ed-agui-svg", { viewBox: `0 0 600 ${svgH}`, role: "img", "aria-label": title });
      const plotL = 185;
      const plotR = 560;
      const plotW = plotR - plotL;
      [0, 0.5, 1.0].forEach((tk) => {
        const x = plotL + tk * plotW;
        svg.appendChild(svgNode("line", "ed-agui-edge", { x1: String(x), y1: "8", x2: String(x), y2: String(svgH - 18) }));
        const tx = svgNode("text", "ed-agui-edge-lbl", { x: String(x), y: String(svgH - 4), "text-anchor": "middle" });
        tx.textContent = `${Math.round(tk * 100)}%`;
        svg.appendChild(tx);
      });
      branches.forEach((b, idx) => {
        const cy = 22 + idx * rowH;
        const lbl = svgNode("text", "", { x: "8", y: String(cy + 4), fill: "currentColor", "font-size": "12" });
        lbl.textContent = `${String(b.branch_id || "").slice(0, 22)}${b.recommended ? " ★" : ""}`;
        svg.appendChild(lbl);
        const xLow = plotL + Math.max(0, Math.min(1, Number(b.lower) || 0)) * plotW;
        const xPt = plotL + Math.max(0, Math.min(1, Number(b.point) || 0)) * plotW;
        const xHi = plotL + Math.max(0, Math.min(1, Number(b.upper) || 0)) * plotW;
        svg.appendChild(svgNode("line", "ed-agui-edge is-highlight", { x1: String(xLow), y1: String(cy), x2: String(xHi), y2: String(cy) }));
        svg.appendChild(svgNode("circle", "", { cx: String(xPt), cy: String(cy), r: b.recommended ? "5.5" : "4", fill: b.recommended ? "#2f7d57" : "#4b6f96" }));
        const valT = svgNode("text", "ed-agui-edge-lbl", { x: String(Math.min(592, xHi + 6)), y: String(cy + 4) });
        valT.textContent = `${Number(b.point).toFixed(2)}`;
        svg.appendChild(valT);
      });
      bodyWrap.appendChild(el("div", { className: "ed-agui-svg-wrap" }, svg));
    } else if (surface.kind === "metric_bar_chart") {
      const items = Array.isArray(payload.items) ? payload.items : [];
      const barsWrap = el("div", { className: "ed-agui-bars" });
      items.forEach((it) => {
        const isMeasured = it.measured === true && typeof it.value === "number";
        const detail = it.detail ? ` · ${it.detail}` : "";
        const unit = /^[A-Za-z]/.test(it.unit || "") ? ` ${it.unit}` : it.unit || "";
        const valText = `${isMeasured ? `${it.value.toLocaleString("en-US")}${unit}` : t("미측정", "Not measured")}${detail}`;
        const fillNode = isMeasured
          ? el("div", { className: `ed-agui-bar-fill tone-${it.tone || "neutral"}`, style: `width:${Number(it.value) === 0 ? 0 : Math.max(2, Math.min(100, Number(it.pct) || 0))}%` })
          : el("div", { className: "ed-agui-bar-unmeasured", "aria-label": t("미측정", "Not measured") });
        barsWrap.appendChild(
          el("div", { className: "ed-agui-bar-row" }, [
            el("div", { className: "ed-agui-bar-meta" }, [
              el("span", {}, recordWord(it.label)),
              el("strong", {}, valText),
            ]),
            el("div", { className: "ed-agui-bar-track" }, fillNode),
          ])
        );
      });
      bodyWrap.appendChild(barsWrap);
    } else if (surface.kind === "metric_line_chart") {
      appendMetricLines(bodyWrap, payload, title, t);
    } else if (surface.kind === "calculation") {
      appendCalculation(bodyWrap, payload, t);
    } else if (surface.kind === "connection_path") {
      appendConnectionPath(bodyWrap, payload, t);
    } else if (surface.kind === "call_map") {
      appendCallMap(bodyWrap, payload, t);
    } else if (surface.kind === "request_flow") {
      appendRequestFlow(bodyWrap, payload, t);
    } else if (surface.kind === "cause_candidates") {
      appendCauses(bodyWrap, payload, t);
    } else if (surface.kind === "lesson") {
      bodyWrap.append(lesson);
    } else if (surface.kind === "bitemporal_timeline") {
      appendChangeTimeline(bodyWrap, payload, t);
    } else if (surface.kind === "pantheon_tradeoff_matrix") {
      const agents = Array.isArray(payload.agents) ? payload.agents : [];
      const barsWrap = el("div", { className: "ed-agui-bars" });
      agents.forEach((a) => {
        barsWrap.appendChild(
          el("div", { className: "ed-agui-bar-row" }, [
            el("div", { className: "ed-agui-bar-meta" }, [
              el("strong", {}, `${a.agent} (${a.stance})`),
              el("span", {}, `${Number(a.confidence_pct) || 0}%`),
            ]),
            el("div", { className: "ed-agui-bar-track" }, el("div", { className: "ed-agui-bar-fill", style: `width:${Math.max(4, Math.min(100, Number(a.confidence_pct) || 0))}%` })),
          ])
        );
      });
      bodyWrap.appendChild(barsWrap);
    } else if (surface.kind === "hil_proposal_surface") {
      const prop = payload.proposal && typeof payload.proposal === "object" ? payload.proposal : {};
      const steps = Array.isArray(prop.closed_loop_pipeline) ? prop.closed_loop_pipeline : [];
      bodyWrap.appendChild(
        el(
          "div",
          { className: "ed-agui-stepper" },
          steps.map((st, idx) => el("span", { className: "ed-agui-step-pill" }, `${idx + 1}. ${st}`))
        )
      );
    } else {
      return null;
    }

    return card;
  }

  /** Measured values over time. A slot without a measurement leaves a gap in the line. */
  function appendMetricLines(bodyWrap, payload, title, t) {
    const lines = Array.isArray(payload.lines) ? payload.lines : [];
    const slots = Array.isArray(payload.slots) ? payload.slots : [];
    const top = Number(payload.axis_max) || 1;
    const unit = String(payload.unit || "");
    const show = (v) => `${v.toLocaleString("en-US", { maximumFractionDigits: 2 })}${/^[A-Za-z]/.test(unit) ? ` ${unit}` : unit}`;
    const [left, right, high, low] = [52, 588, 12, 172];
    const x = (at) => left + (slots.length > 1 ? slots.indexOf(at) / (slots.length - 1) : 0.5) * (right - left);
    const y = (v) => low - (Math.max(0, v) / top) * (low - high);
    const svg = svgNode("svg", "ed-agui-svg", { viewBox: "0 0 600 196", role: "img", "aria-label": title });
    [0, 0.5, 1].forEach((share) => {
      const v = top * share;
      svg.appendChild(svgNode("line", "ed-agui-axis", { x1: String(left), x2: String(right), y1: String(y(v)), y2: String(y(v)) }));
      const label = svgNode("text", "ed-agui-edge-lbl", { x: String(left - 6), y: String(y(v) + 4), "text-anchor": "end" });
      label.textContent = show(v);
      svg.appendChild(label);
    });
    [[0, "start"], [Math.floor((slots.length - 1) / 2), "middle"], [slots.length - 1, "end"]].forEach(([i, anchor]) => {
      if (slots.length < 3 && anchor === "middle") return;
      const label = svgNode("text", "ed-agui-edge-lbl", { x: String(x(slots[i])), y: "190", "text-anchor": anchor });
      label.textContent = String(slots[i] || "");
      svg.appendChild(label);
    });
    lines.forEach((line, n) => {
      let last = -2;
      const path = line.points.map((p) => {
        const at = slots.indexOf(p.at);
        const step = `${at === last + 1 ? "L" : "M"}${x(p.at).toFixed(1)} ${y(p.value).toFixed(1)}`;
        last = at;
        return step;
      }).join(" ");
      svg.appendChild(svgNode("path", `ed-agui-line line-${n}`, { d: path }));
      line.points.forEach((p) => {
        const dot = svgNode("circle", `ed-agui-dot line-${n}`, { cx: x(p.at).toFixed(1), cy: y(p.value).toFixed(1), r: slots.length > 60 ? "1.5" : "2.5" });
        const tip = svgNode("title", "", {});
        tip.textContent = `${line.label} · ${p.at} · ${show(p.value)}`;
        dot.appendChild(tip);
        svg.appendChild(dot);
      });
    });
    const legend = lines.map((line, n) => {
      const values = line.points.map((p) => p.value);
      const newest = values[values.length - 1];
      return el("span", { className: "ed-agui-legend-item" }, [
        el("span", { className: `ed-agui-swatch line-${n}` }),
        el("span", {}, `${line.label} · ${t("최근", "latest")} ${show(newest)} · ${t("최고", "peak")} ${show(Math.max(...values))}`),
      ]);
    });
    bodyWrap.append(el("div", { className: "ed-agui-svg-wrap" }, svg), el("div", { className: "ed-agui-cidr-legend" }, legend), metricTable(lines, slots, show, t));
  }

  /* The same values as a table, newest first. It is built when it is opened. */
  function metricTable(lines, slots, show, t) {
    const box = el("details", { className: "ed-agui-values" }, el("summary", {}, t("표로 보기", "Show as a table")));
    box.addEventListener("toggle", () => {
      if (!box.open || box.querySelector("table")) return;
      const cells = (tag, texts) => el("tr", {}, texts.map((text) => el(tag, {}, text)));
      const values = lines.map((line) => new Map(line.points.map((p) => [p.at, p.value])));
      box.appendChild(el("div", { className: "chat-md-table-wrap" }, el("table", { className: "chat-md-table" }, [
        el("thead", {}, cells("th", [t("시각", "Time"), ...lines.map((line) => line.label)])),
        el("tbody", {}, slots.slice().reverse().map((at) => cells("td", [at, ...values.map((own) => (own.has(at) ? show(own.get(at)) : "-"))]))),
      ])));
    });
    return box;
  }

  /** The tables that a calculation gave back, each with a file of all its rows, and the program behind them. */
  function appendCalculation(bodyWrap, payload, t) {
    const cells = (tag, texts) => el("tr", {}, texts.map((text) => el(tag, {}, text)));
    (payload.tables || []).forEach((table, n) => {
      const rows = table.rows || [];
      const body = el("tbody", {});
      const more = el("button", { type: "button", className: "ed-sheet-btn" });
      const show = () => {
        const shown = body.children.length;
        rows.slice(shown, shown + (shown ? 100 : 10)).forEach((row) => body.append(cells("td", row)));
        const left = rows.length - body.children.length;
        more.hidden = left < 1;
        more.textContent = t(`더 보기 (${left.toLocaleString("en-US")}줄 남음)`, `Show more (${left.toLocaleString("en-US")} rows left)`);
      };
      more.addEventListener("click", show);
      show();
      const file = el("button", { type: "button", className: "ed-sheet-btn" }, t("CSV 내려받기", "Download CSV"));
      file.addEventListener("click", () => window.fdaiExportTableCsv?.([table.columns, ...rows], `fdai-calculation-${n + 1}.csv`));
      const total = Number(table.total_rows) || rows.length;
      const count = total > rows.length
        ? t(`전체 ${total.toLocaleString("en-US")}줄 가운데 앞의 ${rows.length.toLocaleString("en-US")}줄`, `the first ${rows.length.toLocaleString("en-US")} of ${total.toLocaleString("en-US")} rows`)
        : t(`${total.toLocaleString("en-US")}줄`, `${total.toLocaleString("en-US")} ${total === 1 ? "row" : "rows"}`);
      bodyWrap.append(el("section", { className: "ed-sheet" }, [
        el("div", { className: "ed-sheet-head" }, [el("strong", { "data-i18n-skip": "" }, table.title || t("표", "Table")), el("span", {}, count), file]),
        el("div", { className: "chat-md-table-wrap", "data-i18n-skip": "" }, el("table", { className: "chat-md-table" }, [el("thead", {}, cells("th", table.columns || [])), body])),
        more,
      ]));
    });
    bodyWrap.append(el("details", { className: "ed-agui-values ed-sheet-program" }, [
      el("summary", {}, t("계산식 보기", "Show the program")),
      el("pre", { "data-i18n-skip": "", "data-raw": "" }, el("code", {}, String(payload.program || ""))),
    ]));
  }

  /** One line from the source to the target. Each step says in words and with a sign whether it lets the traffic through. */
  function appendConnectionPath(bodyWrap, payload, t) {
    const words = { open: ["✓", t("통과", "Open")], blocked: ["✕", t("막힘", "Blocked")], unknown: ["?", t("확인 못 함", "Not known")] };
    const end = (one, label) => el("li", { className: "ed-way-step is-end" }, [
      el("span", { className: "ed-way-mark", "aria-hidden": "true" }),
      el("div", { className: "ed-way-text" }, [el("span", {}, label), el("strong", { "data-i18n-skip": "" }, one?.name || "-"), one?.address ? el("span", {}, one.address) : null].filter(Boolean)),
    ]);
    let isCut = false;
    const steps = (payload.steps || []).map((step) => {
      const [mark, word] = words[step.is] || words.unknown;
      const row = el("li", { className: `ed-way-step is-${step.is}${isCut ? " is-after" : ""}` }, [
        el("span", { className: "ed-way-mark", "aria-hidden": "true" }, mark),
        el("div", { className: "ed-way-text" }, [
          el("strong", {}, t(step.label_ko, step.label_en)),
          step.names ? el("span", { "data-i18n-skip": "" }, step.names) : null,
        ].filter(Boolean)),
        el("span", { className: "ed-way-word" }, word),
      ]);
      isCut = isCut || step.is === "blocked";
      return row;
    });
    const last = end(payload.to, t("도착", "To"));
    if (isCut) last.classList.add("is-after");
    bodyWrap.append(el("ol", { className: "ed-way" }, [end(payload.from, t("출발", "From")), ...steps, last]));
  }

  const CALL_BOX = { w: 168, h: 36, gapX: 88, gapY: 20 };

  /** Each part in the column behind the parts that call it. Of calls that go round, the rarest one runs backwards. */
  function placeParts(calls) {
    const names = [...new Set(calls.flatMap((c) => [c.from, c.to]))];
    const ahead = [];
    const reaches = (from, to) => from === to || ahead.some((c) => c.from === from && reaches(c.to, to));
    [...calls].sort((a, b) => b.n - a.n).forEach((c) => { if (!reaches(c.to, c.from)) ahead.push(c); });
    const column = new Map(names.map((name) => [name, 0]));
    names.forEach(() => ahead.forEach((c) => column.set(c.to, Math.max(column.get(c.to), column.get(c.from) + 1))));
    const filled = [];
    const places = new Map(names.map((name) => {
      const x = column.get(name);
      const y = filled[x] || 0;
      filled[x] = y + 1;
      return [name, { x, y }];
    }));
    const tallest = Math.max(...filled.map((n) => n || 0));
    places.forEach((place) => { place.top = (place.y + (tallest - filled[place.x]) / 2) * (CALL_BOX.h + CALL_BOX.gapY) + 8; place.left = place.x * (CALL_BOX.w + CALL_BOX.gapX) + 2; });
    return { places, width: filled.length * (CALL_BOX.w + CALL_BOX.gapX) - CALL_BOX.gapX + 4, height: tallest * (CALL_BOX.h + CALL_BOX.gapY) - CALL_BOX.gapY + 16 };
  }

  /** Who calls whom as a drawing, and every call with its numbers below it. Trouble is told by a word and by the line. */
  function appendCallMap(bodyWrap, payload, t) {
    const calls = Array.isArray(payload.calls) ? payload.calls : [];
    const words = { failing: t("실패", "Failing"), slow: t("느림", "Slow"), fine: t("정상", "Fine") };
    const count = (n) => Number(n || 0).toLocaleString("en-US");
    const took = (ms) => (ms >= 1000 ? t(`${(ms / 1000).toFixed(1)}초`, `${(ms / 1000).toFixed(1)} s`) : `${Math.round(ms)} ms`);
    const share = (c) => { const part = c.n > 0 ? (c.failed / c.n) * 100 : 0; return `${part > 0 && part < 0.1 ? "<0.1" : part.toFixed(part < 10 && part > 0 ? 1 : 0)}%`; };
    const svg = (name, attributes, text) => {
      const node = document.createElementNS("http://www.w3.org/2000/svg", name);
      Object.entries(attributes).forEach(([key, value]) => node.setAttribute(key, String(value)));
      if (text !== undefined) node.textContent = text;
      return node;
    };
    const short = (name) => (name.length > 22 ? `${name.slice(0, 13)}…${name.slice(-8)}` : name);
    const { places, width, height } = placeParts(calls);
    const drawing = svg("svg", { class: "ed-calls-map", viewBox: `0 0 ${width} ${height}`, width, height, role: "img", "aria-label": t(`서비스 ${places.size}개 사이의 호출 ${calls.length}개. 값은 아래 목록에 있습니다.`, `${calls.length} calls between ${places.size} parts. The values are in the list below.`) });
    // A little smaller is still readable. Beyond that the frame scrolls.
    drawing.style.minWidth = `${Math.round(Math.min(width, width * 0.8))}px`;
    const labels = [];
    [...calls].reverse().forEach((c) => {
      const [a, b] = [places.get(c.from), places.get(c.to)];
      const mid = CALL_BOX.h / 2;
      const [x1, y1, x2, y2] = [a.left + CALL_BOX.w, a.top + mid, b.left, b.top + mid];
      const bend = x2 > x1 ? (x2 - x1) / 2 : 60;
      const line = svg("path", { class: `ed-calls-line is-${c.is}`, d: `M${x1},${y1} C${x1 + bend},${y1} ${x2 - bend},${y2} ${x2},${y2}`, "stroke-width": Math.min(4, 1.25 + Math.log10(1 + c.n) / 2).toFixed(2) });
      line.append(svg("title", {}, `${c.from} → ${c.to}`));
      drawing.append(line);
      if (c.is !== "fine") labels.push(svg("text", { class: "ed-calls-label", x: (x1 + x2) / 2, y: (y1 + y2) / 2 - 6, "text-anchor": "middle" }, c.is === "failing" ? t(`${share(c)} 실패`, `${share(c)} failed`) : took(c.p95)));
    });
    places.forEach((place, name) => {
      const into = calls.filter((c) => c.to === name);
      const is = into.some((c) => c.is === "failing") ? "failing" : into.some((c) => c.is === "slow") ? "slow" : "fine";
      const label = svg("text", { class: "ed-calls-name", x: place.left + CALL_BOX.w / 2, y: place.top + CALL_BOX.h / 2, "text-anchor": "middle", "dominant-baseline": "central", "data-i18n-skip": "" }, short(name));
      label.append(svg("title", {}, name));
      drawing.append(svg("rect", { class: `ed-calls-box is-${is}`, x: place.left, y: place.top, width: CALL_BOX.w, height: CALL_BOX.h, rx: 6 }), label);
    });
    drawing.append(...labels);
    const frame = el("div", { className: "ed-calls-frame", tabindex: "0", role: "group", "aria-label": t("서비스 호출 지도", "Service calls") }, [drawing]);
    const rows = calls.map((c) => el("li", { className: `ed-call is-${c.is}` }, [
      el("span", { className: "ed-call-who", "data-i18n-skip": "" }, [el("strong", {}, c.from), " → ", el("strong", {}, c.to), el("small", {}, c.kind)]),
      el("span", { className: "ed-call-facts" }, [
        t(`${count(c.n)}건`, `${count(c.n)} calls`), t(`실패 ${share(c)}`, `${share(c)} failed`),
        t(`95%가 ${took(c.p95)} 안에 끝남`, `95% within ${took(c.p95)}`) + (c.before === null || c.before === undefined ? "" : t(` (이전 ${took(c.before)})`, ` (before ${took(c.before)})`)),
      ].join(" · ")),
      el("span", { className: "ed-way-word" }, words[c.is] || words.fine),
    ]));
    bodyWrap.append(frame, el("ul", { className: "ed-calls" }, rows));
  }

  /** The steps of one request below each other, each with its place on the time line. The dark part is its own time. */
  function appendRequestFlow(bodyWrap, payload, t) {
    const steps = Array.isArray(payload.steps) ? payload.steps : [];
    const whole = Number(payload.whole) || 1;
    const took = (ms) => (ms >= 1000 ? t(`${(ms / 1000).toFixed(1)}초`, `${(ms / 1000).toFixed(1)} s`) : `${ms < 10 ? ms : Math.round(ms)} ms`);
    const share = (ms) => Math.max(0, Math.min(100, (ms / whole) * 100));
    const row = (step) => {
      const word = step.first_failed ? t("처음 실패", "Failed first") : step.failed ? t("실패", "Failed") : step.slowest ? t("가장 오래 걸림", "Took longest") : "";
      const left = Math.min(99, share(step.start));
      const bar = el("span", { className: "ed-trip-bar", style: `left:${left}%;width:${Math.max(0.6, Math.min(100 - left, share(step.ms)))}%` }, [el("span", { style: `width:${step.ms > 0 ? Math.min(100, (step.own / step.ms) * 100) : 100}%` })]);
      const own = step.own < step.ms ? t(` (자체 ${took(step.own)})`, ` (own ${took(step.own)})`) : "";
      return el("li", { className: `ed-trip-step${step.failed ? " is-failing" : step.slowest ? " is-slow" : ""}`, style: `--depth:${step.depth}` }, [
        el("span", { className: "ed-trip-what", "data-i18n-skip": "" }, [el("strong", {}, step.part || "?"), ` ${step.what}`, step.failed && step.code ? ` · ${step.code}` : ""]),
        el("span", { className: "ed-way-word" }, word),
        el("span", { className: "ed-trip-track", "aria-hidden": "true" }, [bar]),
        el("span", { className: "ed-trip-took" }, `${took(step.ms)}${own}`),
      ]);
    };
    const list = el("ol", { className: "ed-trip", tabindex: "-1" }, steps.map(row));
    bodyWrap.append(list);
    // A long request opens with its start and with every step that matters.
    const rest = steps.length > 14 ? [...list.children].filter((node, i) => i >= 10 && !steps[i].failed && !steps[i].slowest) : [];
    if (!rest.length) return;
    rest.forEach((node) => { node.hidden = true; });
    const more = el("button", { type: "button", className: "ed-agui-tool-btn ed-agui-more-btn" }, t(`${rest.length}단계 더 보기`, `Show ${rest.length} more steps`));
    more.addEventListener("click", () => { rest.forEach((node) => { node.hidden = false; }); more.remove(); list.focus(); });
    bodyWrap.append(more);
  }

  /** Each weighed cause with its verdict in words and with a sign, and the reason below it. */
  function appendCauses(bodyWrap, payload, t) {
    const words = { yes: ["✓", t("맞음", "Confirmed")], no: ["✕", t("아님", "Ruled out")], unknown: ["?", t("모름", "Not known")] };
    const rows = (payload.causes || []).map((one) => {
      const [mark, word] = words[one.verdict] || words.unknown;
      return el("li", { className: `ed-cause is-${words[one.verdict] ? one.verdict : "unknown"}` }, [
        el("span", { className: "ed-way-mark", "aria-hidden": "true" }, mark),
        el("div", { className: "ed-cause-text", "data-i18n-skip": "" }, [el("strong", {}, one.cause), el("span", {}, one.because)]),
        el("span", { className: "ed-way-word" }, word),
      ]);
    });
    bodyWrap.append(el("ul", { className: "ed-causes" }, rows));
  }

  /** Stacked columns per hour or day, then the created and deleted resources by name. */
  function appendChangeTimeline(bodyWrap, payload, t) {
    const kinds = [
      ["created", t("생성", "Created")],
      ["updated", t("수정", "Updated")],
      ["deleted", t("삭제", "Deleted")],
    ];
    const buckets = Array.isArray(payload.buckets) ? payload.buckets : [];
    const highest = Math.max(1, Number(payload.highest) || 0);
    const counts = (b) => kinds.map(([kind, label]) => `${label} ${Number(b[kind]) || 0}`).join(" · ");
    const labelEvery = Math.ceil(buckets.length / 6);
    bodyWrap.append(
      el("div", { className: "ed-agui-cidr-legend" }, kinds.map(([kind, label]) =>
        el("span", { className: "ed-agui-legend-item" }, [
          el("span", { className: `ed-agui-swatch chg-${kind}` }),
          el("span", {}, label),
        ])
      )),
      el("div", { className: "ed-agui-chg-plot" }, [
        el("span", { className: "ed-agui-chg-max" }, t(`최대 ${highest.toLocaleString("en-US")}건`, `Peak ${highest.toLocaleString("en-US")}`)),
        el("div", { className: "ed-agui-chg-cols" }, buckets.map((b, i) =>
          el("div", { className: "ed-agui-chg-col", title: `${b.label} · ${counts(b)}`, role: "img", "aria-label": `${b.label} ${counts(b)}` }, [
            el("div", { className: "ed-agui-chg-stack" }, kinds.map(([kind]) => {
              const share = ((Number(b[kind]) || 0) / highest) * 100;
              return share > 0 ? el("div", { className: `chg-${kind}`, style: `height:${share}%` }) : null;
            })),
            el("span", { className: "ed-agui-chg-lbl" }, i % labelEvery === 0 ? String(b.label || "") : "\u00a0"),
          ])
        )),
      ])
    );
    const events = Array.isArray(payload.events) ? payload.events : [];
    if (!events.length) return;
    bodyWrap.appendChild(
      el("div", { className: "ed-agui-tree" }, events.map((ev) => {
        const kind = ev.kind === "delete" ? "deleted" : "created";
        const label = kinds.find(([k]) => k === kind)[1];
        return el("div", { className: "ed-agui-chg-event" }, [
          el("span", { className: `ed-agui-swatch chg-${kind}` }),
          el("strong", {}, String(ev.name || "")),
          el("span", {}, [ev.resource_type, ev.resource_group].filter(Boolean).join(" · ")),
          el("time", {}, `${label} ${ev.at || ""}`),
        ]);
      }))
    );
  }

  function renderAgUiSurfaceDock(surfaces, opts) {
    if (!Array.isArray(surfaces) || !surfaces.length) return null;
    const dock = el("div", { className: "ed-agui-dock", "data-agui-dock": "1" });
    let count = 0;
    surfaces.forEach((s) => {
      const node = createAgUiSurfaceCard(s, opts);
      if (node) {
        dock.appendChild(node);
        count += 1;
      }
    });
    return count > 0 ? dock : null;
  }

  function mountInlineSurfaceAnchors(proseEl, surfaces, opts) {
    if (!proseEl || !Array.isArray(surfaces) || !surfaces.length) return surfaces || [];
    const byId = new Map();
    surfaces.forEach((s) => {
      if (s && s.surface_id) byId.set(String(s.surface_id), s);
    });
    const mounted = new Set();
    proseEl.querySelectorAll("p").forEach((pEl) => {
      const m = String(pEl.textContent || "").trim().match(/^\[\[surface:([a-zA-Z0-9_-]+)\]\]$/);
      if (!m) return;
      const spec = byId.get(m[1]);
      if (!spec) return;
      const card = createAgUiSurfaceCard(spec, opts);
      if (card) {
        pEl.replaceWith(card);
        mounted.add(m[1]);
      }
    });
    return surfaces.filter((s) => s && !mounted.has(String(s.surface_id || "")));
  }

  window.fdaiAgUiRenderer = {
    version: "fdai-ag-ui-v1",
    zeroExternalDeps: true,
    renderSurface: createAgUiSurfaceCard,
    renderDock: renderAgUiSurfaceDock,
    mountInlineAnchors: mountInlineSurfaceAnchors,
  };

  function focusHashedTurnIfPresent(container) {
    const m = String(window.location.hash || "").match(/^#turn-(\d+)$/);
    if (!m || !container) return;
    const node = document.getElementById("turn-" + m[1]);
    if (!node || !container.contains(node) || node.dataset.hashFocused === "1") return;
    node.dataset.hashFocused = "1";
    window.requestAnimationFrame(() => {
      node.scrollIntoView({ behavior: preferReducedMotion() ? "auto" : "smooth", block: "center" });
      node.classList.add("ed-turn-highlight");
      window.setTimeout(() => node.classList.remove("ed-turn-highlight"), 2200);
    });
  }

  /* 6. Turn scaffolding shared by stored and live turns. */
  /* State words and type names that a record keeps as Azure wrote them. */
  const RECORD_WORDS = {
    running: ["실행 중", "Running"], started: ["실행 중", "Running"], stopped: ["중지", "Stopped"],
    deallocated: ["중지(할당 해제)", "Stopped (deallocated)"], succeeded: ["배포 완료", "Provisioned"],
    failed: ["실패", "Failed"], ready: ["준비됨", "Ready"], enabled: ["사용", "Enabled"], disabled: ["사용 안 함", "Disabled"],
    creating: ["생성 중", "Creating"], updating: ["업데이트 중", "Updating"], deleting: ["삭제 중", "Deleting"],
    unknown: ["알 수 없음", "Unknown"], open: ["열림", "Open"], resolved: ["해결됨", "Resolved"], closed: ["종료", "Closed"],
    critical: ["긴급", "Critical"], high: ["높음", "High"], medium: ["보통", "Medium"], low: ["낮음", "Low"],
    "(no type)": ["유형 없음", "No type"], "(no state)": ["상태 없음", "No state"], "(none)": ["없음", "None"],
  };
  function recordWord(raw) {
    const at = uiLocale() === "en" ? 1 : 0;
    const humanize = window.fdaiV1Humanize && window.fdaiV1Humanize.resourceType;
    return String(raw == null ? "" : raw).split(/( · |, | \/ )/).map((part) => {
      const known = RECORD_WORDS[part.trim().toLowerCase().replace(/^powerstate\//, "")];
      if (known) return known[at];
      return humanize && /^[a-z]+(\.[a-z_-]+)+$/.test(part) ? humanize(part) : part;
    }).join("");
  }

  /* The scope of a lookup is stored in the words the model reads ("changes of the whole estate | last 24 hours").
     The title of the source already names the record, so a person gets the filters, the target and the period.
     A text that has none of these forms stays as it is. */
  function readablePeriod(text, isEn) {
    if (text === "whole recorded history") return isEn ? "whole recorded history" : "전체 기록 기간";
    const last = text.match(/^last (\d+) (day|hour|minute)s?$/);
    if (last) return isEn ? text : `최근 ${last[1]}${{ day: "일", hour: "시간", minute: "분" }[last[2]]}`;
    const range = text.match(/^(?:since )?(\S+?)?(?:(?: to |until )(\S+))? \(Korean time(?:, both days included)?\)$/);
    if (!range || !(range[1] || range[2])) return "";
    const span = `${range[1] || ""} ~ ${range[2] || ""}`.trim();
    return isEn ? `${span} (KST)` : `${span} (한국 시간)`;
  }

  function readableTarget(text, isEn) {
    if (text === "the whole estate") return isEn ? "all observed resources" : "전체 관측 리소스";
    return isEn ? text : text.replace(/resource group /g, "리소스 그룹 ");
  }

  /** A stored UTC instant as the time in Korea; any other text stays as it is. */
  function readableInstant(text) {
    if (!/^\d{4}-\d\d-\d\dT\d\d:\d\d(:\d\d(\.\d+)?)?(Z|[+-]\d\d:?\d\d)$/.test(text) || Number.isNaN(Date.parse(text))) return text;
    return window.fdaiTime.exact(text);
  }

  function readableRecordScope(text, isEn) {
    const pieces = text.split(" | ");
    const out = [];
    const whole = {
      "state of the FDAI agents": ["FDAI 에이전트의 상태", "State of the FDAI agents"],
      "regular jobs of FDAI": ["FDAI 정기 작업", "Regular jobs of FDAI"],
      "who has which Azure role": ["Azure 역할을 가진 사람과 앱", "Who has which Azure role"],

    }[pieces[0]];
    const open = pieces[0].match(/^open vulnerabilities of (.+), as the vulnerability screen shows them$/);
    const target = pieces[0].match(/^(?:changes|health|log error rates and failed operations|(?:open|resolved) rule findings) of (.+)$/);
    const who = pieces[0].match(/^(?:discussions between the agents with|what FDAI did, actor) (.+)$/);
    if (whole) out.push(whole[isEn ? 1 : 0]);
    else if (open) {
      const of = open[1] === "everything that was checked" ? (isEn ? open[1] : "점검한 모든 대상") : readableTarget(open[1], isEn);
      out.push(isEn ? `Open vulnerabilities of ${of}` : `${of}의 열린 취약점`);
    }
    else if (target) out.push(readableTarget(target[1], isEn));
    else if (who) out.push(who[1]);
    else if (!/^(?:incidents|approval requests|discussions between the agents|what FDAI did|Azure cost)$/.test(pieces[0])) return "";
    pieces.slice(1).forEach((piece) => out.push(readablePeriod(piece, isEn) || piece));
    return out.join(" · ");
  }

  function readableLookupScope(raw) {
    const isEn = uiLocale() === "en";
    const names = isEn
      ? { "named": "Name", "of type": "Type", "without type": "Without type", "in resource group": "Resource group", "in state": "State" }
      : { "named": "이름", "of type": "유형", "without type": "제외한 유형", "in resource group": "리소스 그룹", "in state": "상태" };
    return String(raw || "").split(" · ").map((piece) => {
      const text = piece.trim();
      if (text === "all Azure resources") return isEn ? "All Azure resources" : "Azure 리소스 전체";
      const record = readableRecordScope(text, isEn);
      if (record) return record;
      const parts = text.split(/(?:^|\s)(named|of type|without type|in resource group|in state)\s/);
      if (parts.length < 3 || parts[0]) return text;
      const out = [];
      for (let i = 1; i < parts.length; i += 2) {
        const plain = parts[i] === "named" || parts[i] === "in resource group";
        out.push(`${names[parts[i]]}: ${plain ? parts[i + 1] : recordWord(parts[i + 1])}`);
      }
      return out.join(" · ");
    }).join(" · ");
  }

  function buildUserTurn(text, timeLabel, attachments, entering) {
    const kids = [
      el("div", { className: "chat-turn-meta ed-user-meta" }, [
        el("span", null, tUi("내 질문", "You")),
        el("span", { className: "ed-time" }, timeLabel),
      ]),
    ];
    if (Array.isArray(attachments) && attachments.length) {
      kids.push(el("div", { className: "chat-turn-meta ed-attach" }, `${document.documentElement.lang === "en" ? "Attached" : "첨부"}: ${attachments.join(", ")}`));
    }
    kids.push(el("div", { className: "chat-bubble-user", "data-i18n-skip": "" }, text));
    const editBtn = el("button", { type: "button", className: "chat-ghost-action ed-edit-question" }, tUi("고쳐서 다시 묻기", "Edit and ask again"));
    editBtn.addEventListener("click", () => {
      const input = ["cdInput", "chatInput"].map((id) => document.getElementById(id)).find((node) => node && node.offsetParent);
      if (!input) return;
      input.value = text;
      input.dispatchEvent(new Event("input", { bubbles: true }));
      input.focus();
    });
    kids.push(editBtn);
    return el(
      "div",
      {
        className: `chat-turn-user ed-user${entering ? " is-entering" : ""}`,
        "data-sse-turn": "1",
        "data-fx-done": entering ? null : "true",
      },
      kids
    );
  }

