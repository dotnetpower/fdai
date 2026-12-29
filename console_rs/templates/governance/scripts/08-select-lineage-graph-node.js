    function selectLineageGraphNode(idx, opts = {}) {
      linGraphState.selectedIdx = idx;
      computeLineageHighlightSet();
      const targetBadge = document.getElementById("linActiveTargetBadge");
      if (idx < 0 || idx >= linGraphState.nodes.length) {
        scheduleLineageRender();
        if (targetBadge) {
          setBadgeEl(targetBadge, "live", `전체 ${Number(linGraphState.data?.metrics?.total_resources || linGraphState.nodes.length).toLocaleString("ko-KR")}개 리소스`, true);
        }
        return;
      }
      const n = linGraphState.nodes[idx];
      const stageNames = ["① 원천 수집기", "② 수집 스냅샷", "③ 개념 도메인 · 유형", "④ 온톨로지 인스턴스", "⑤ 감사 · 제어 원장"];
      const lodNames = { 1: "L1 개념 노드", 2: "L2 리소스 유형", 3: "L3 개별 인스턴스" };
      const typeName = linGraphState.types[n.typeIdx] || "온톨로지 노드";

      if (opts.flyTo) {
        const desiredZoom = opts.zoom || (n.lod === 1 ? 1.95 : (n.lod === 2 ? 3.30 : Math.max(linGraphState.zoom, 3.60)));
        animateLineageCamera(n.x, n.y, desiredZoom, 300);
      } else if (!opts.keepCamera) {
        scheduleLineageRender();
      }

      if (targetBadge) {
        setBadgeEl(targetBadge, "live", `${truncateAsciiEllipsis(n.label, 24)} · ${lodNames[n.lod] || ""}`, true);
      }
      if (opts.updateUrl !== false && activeGovernancePanelId() === "ontology") {
        selSetItem(`lin:${n.id}`);
      }

      // Populate right forensic inspector (Body-Portal scrollable)
      const setT = (id, txt) => { const el = document.getElementById(id); if (el) el.textContent = txt; };
      setT("linInspTitle", n.label);
      const badge = document.getElementById("linInspBadge");
      if (badge) setBadgeEl(badge, "live", stageNames[n.stage] || "계통", true);
      setT("linInspSub", `${typeName}${n.rg ? ` · 리소스 그룹: ${n.rg}` : ""}${n.count > 1 ? ` · 포함 ${Number(n.count).toLocaleString("ko-KR")}건` : ""}`);

      const body = document.getElementById("linInspBody");
      if (body) {
        clearEl(body);
        // The body below describes the item itself, so the first tab is the open one.
        liveLineageActiveTab = "transform";
        document.querySelectorAll(".lin-tab-btn[data-lin-tab]").forEach((b) => {
          const on = b.getAttribute("data-lin-tab") === "transform";
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        const inList = (linGraphState.inAdj[idx] || []).map((e) => ({ node: linGraphState.nodes[e.nodeIdx], kind: linGraphState.edgeKinds[e.kindIdx] || "연결" }));
        const outList = (linGraphState.outAdj[idx] || []).map((e) => ({ node: linGraphState.nodes[e.nodeIdx], kind: linGraphState.edgeKinds[e.kindIdx] || "연결" }));
        const kids = linGraphState.childrenByParent.get(idx) || [];

        const summary = mkGovSummaryCard(govLineageSummaryKo({ name: n.label, group: n.lod < 3, children: kids.length, from: inList.length, to: outList.length }));
        body.appendChild(summary);

        if (kids.length) {
          const kidCard = mkEl("div", { className: "insp-card" });
          kidCard.appendChild(mkEl("div", { className: "insp-title" }, `포함된 항목 (${kids.length.toLocaleString("ko-KR")}개)`));
          const wrap = mkEl("div", { className: "gov-chip-wrap" });
          kids.slice(0, 28).forEach((kIdx) => {
            const kn = linGraphState.nodes[kIdx];
            if (!kn) return;
            const btn = mkEl("button", { type: "button", className: "gov-chip-btn" }, `${truncateAsciiEllipsis(kn.label, 30)}${kn.count > 1 ? ` (${kn.count})` : ""}`);
            btn.addEventListener("click", () => selectLineageGraphNode(kn.idx, { flyTo: true }));
            wrap.appendChild(btn);
          });
          if (kids.length > 28) wrap.appendChild(mkEl("span", { className: "cell-muted" }, `외 ${(kids.length - 28).toLocaleString("ko-KR")}개`));
          kidCard.appendChild(wrap);
          body.appendChild(kidCard);
        }

        const mkNeighborCard = (title, items) => {
          const card = mkEl("div", { className: "insp-card" });
          card.appendChild(mkEl("div", { className: "insp-title" }, `${title} (${items.length}건)`));
          if (!items.length) {
            card.appendChild(mkEl("p", { className: "cell-muted" }, "이어진 항목이 없습니다."));
          } else {
            const wrap = mkEl("div", { className: "gov-chip-wrap" });
            items.slice(0, 20).forEach((it) => {
              const btn = mkEl("button", { type: "button", className: "gov-chip-btn" }, `${truncateAsciiEllipsis(it.node.label, 30)} (${it.kind})`);
              btn.addEventListener("click", () => selectLineageGraphNode(it.node.idx, { flyTo: true }));
              wrap.appendChild(btn);
            });
            if (items.length > 20) wrap.appendChild(mkEl("span", { className: "cell-muted" }, `외 ${items.length - 20}건`));
            card.appendChild(wrap);
          }
          return card;
        };
        body.appendChild(mkNeighborCard("◀ 데이터가 들어온 곳", inList));
        body.appendChild(mkNeighborCard("데이터가 이어지는 곳 ▶", outList));
        renderInspectorTechDetails(body, [["노드 ID", n.id]], "linWebglTechDetails");
      }
      if (opts.openDrawer === true) {
        const aside = document.querySelector('.panel-view[data-panel-id="ontology"] .lin-inspector, body > .lin-inspector.is-float-open');
        if (aside && typeof window.fdaiOpenInlineInspector === "function") {
          window.fdaiOpenInlineInspector(aside, opts.triggerEl || document.getElementById("linWebglCanvas"));
        }
      }
    }

    function renderLineageAccordionExplorer(searchQuery) {
      const listEl = document.getElementById("linInstanceList");
      if (!listEl) return;
      clearEl(listEl);
      const q = String(searchQuery || "").trim().toLowerCase();
      const frag = document.createDocumentFragment();

      if (q) {
        // Flat filtered search results across all 2,213+ nodes with 1-click Fly-To
        const matches = linGraphState.nodes.filter((n) => {
          const tLbl = (linGraphState.types[n.typeIdx] || "").toLowerCase();
          return n.label.toLowerCase().includes(q) || n.id.toLowerCase().includes(q) || n.rg.toLowerCase().includes(q) || tLbl.includes(q);
        });
        if (!matches.length) {
          const box = mkEl("div", { className: "gov-filter-empty-box" });
          box.appendChild(mkEl("span", null, `'${searchQuery}'에 일치하는 계통 노드가 없습니다.`));
          const clrBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-no-float-open": "1" }, "필터 초기화");
          clrBtn.addEventListener("click", () => {
            const si = document.getElementById("linResSearch");
            if (si) si.value = "";
            linGraphState.searchMatches.clear();
            renderLineageAccordionExplorer("");
            scheduleLineageRender();
          });
          box.appendChild(clrBtn);
          listEl.appendChild(box);
          return;
        }
        matches.slice(0, 60).forEach((n) => {
          const btn = mkEl("button", { type: "button", className: "gov-rail-btn", "data-no-float-open": "1", "data-lin-node-idx": String(n.idx), "data-ut-tip": `${n.label} (L${n.lod})` });
          btn.appendChild(mkEl("span", {}, truncateAsciiEllipsis(n.label, 24)));
          btn.appendChild(mkEl("span", { className: "gov-rail-count" }, `L${n.lod}`));
          btn.addEventListener("click", () => selectLineageGraphNode(n.idx, { flyTo: true }));
          frag.appendChild(btn);
        });
        listEl.appendChild(frag);
        return;
      }

      // Clean 3-level collapsible accordion tree: L1 Concept Domain > L2 Resource Type > L3 Lazy Instances
      const l1Domains = linGraphState.nodes.filter((n) => n.lod === 1 && n.stage === 2);
      l1Domains.forEach((domNode) => {
        const det = mkEl("details", { className: "lin-acc-group" });
        det.addEventListener("toggle", () => {
          if (det.open) {
            selectLineageGraphNode(domNode.idx, { flyTo: true, zoom: 1.85, openDrawer: false });
          }
        });
        const sum = mkEl("summary");
        sum.appendChild(mkEl("span", {}, domNode.label));
        sum.appendChild(mkEl("span", { className: "gov-rail-count" }, Number(domNode.count).toLocaleString("ko-KR")));
        det.appendChild(sum);

        const body = mkEl("div", { className: "lin-acc-body" });
        const focusDomBtn = mkEl("button", { type: "button", className: "gov-rail-btn", "data-no-float-open": "1", "data-lin-node-idx": String(domNode.idx) });
        focusDomBtn.appendChild(mkEl("span", {}, "이 도메인으로 확대 이동 →"));
        focusDomBtn.appendChild(mkEl("span", { className: "gov-rail-count" }, "L2"));
        focusDomBtn.addEventListener("click", () => selectLineageGraphNode(domNode.idx, { flyTo: true, zoom: 1.95 }));
        body.appendChild(focusDomBtn);

        const l2Children = (linGraphState.childrenByParent.get(domNode.idx) || []).map((i) => linGraphState.nodes[i]).filter(Boolean);
        l2Children.forEach((typeNode) => {
          const sub = mkEl("details", { className: "lin-acc-sub" });
          const subSum = mkEl("summary", { "data-ut-tip": `${typeNode.label} (${Number(typeNode.count || 0).toLocaleString("ko-KR")}건)` });
          subSum.appendChild(mkEl("span", {}, truncateAsciiEllipsis(typeNode.label, 20)));
          subSum.appendChild(mkEl("span", { className: "gov-rail-count" }, Number(typeNode.count).toLocaleString("ko-KR")));
          sub.appendChild(subSum);

          const leaves = mkEl("div", { className: "lin-acc-leaves" });
          sub.appendChild(leaves);
          sub.addEventListener("toggle", () => {
            if (!sub.open || sub.dataset.rendered === "1") return;
            sub.dataset.rendered = "1";
            const focusTypeBtn = mkEl("button", { type: "button", className: "gov-rail-btn", "data-no-float-open": "1", "data-lin-node-idx": String(typeNode.idx) });
            focusTypeBtn.appendChild(mkEl("span", {}, "유형 전체 확대 보기 →"));
            focusTypeBtn.appendChild(mkEl("span", { className: "gov-rail-count" }, "L3"));
            focusTypeBtn.addEventListener("click", () => selectLineageGraphNode(typeNode.idx, { flyTo: true, zoom: 3.30 }));
            leaves.appendChild(focusTypeBtn);

            const l3Kids = (linGraphState.childrenByParent.get(typeNode.idx) || []).map((i) => linGraphState.nodes[i]).filter(Boolean);
            const appendL3Batch = (sliceArr) => {
              sliceArr.forEach((resNode) => {
                const rBtn = mkEl("button", { type: "button", className: "gov-rail-btn", "data-no-float-open": "1", "data-lin-node-idx": String(resNode.idx) });
                rBtn.appendChild(mkEl("span", {}, truncateAsciiEllipsis(resNode.label, 22)));
                rBtn.appendChild(mkEl("span", { className: "gov-rail-count" }, resNode.rg ? truncateAsciiEllipsis(resNode.rg, 8) : "L3"));
                rBtn.addEventListener("click", () => selectLineageGraphNode(resNode.idx, { flyTo: true, zoom: 3.80 }));
                leaves.appendChild(rBtn);
              });
            };
            appendL3Batch(l3Kids.slice(0, 35));
            if (l3Kids.length > 35) {
              const moreBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm linShowAllL3Btn", "data-no-float-open": "1", style: "margin:4px 8px;font-size:12px" }, `나머지 ${(l3Kids.length - 35).toLocaleString("ko-KR")}개 모두 보기`);
              moreBtn.addEventListener("click", () => {
                moreBtn.remove();
                appendL3Batch(l3Kids.slice(35));
              });
              leaves.appendChild(moreBtn);
            }
          });
          body.appendChild(sub);
        });
        det.appendChild(body);
        frag.appendChild(det);
      });
      listEl.appendChild(frag);
    }

    function wireLineageWebglInteractions() {
      if (linGraphState.wired) return;
      linGraphState.wired = true;
      const host = document.getElementById("linWebglHost");
      const canvas = document.getElementById("linWebglCanvas");
      const tip = document.getElementById("linWebglTip");
      if (!host || !canvas) return;

      canvas.addEventListener("pointerdown", (e) => {
        if (linGraphState.animRaf) { window.cancelAnimationFrame(linGraphState.animRaf); linGraphState.animRaf = 0; }
        const rect = host.getBoundingClientRect();
        linGraphState.dragging = true;
        linGraphState.dragMoved = false;
        linGraphState.hoveredIdx = -1;
        linGraphState.dragStartX = e.clientX;
        linGraphState.dragStartY = e.clientY;
        linGraphState.dragCamX = linGraphState.camX;
        linGraphState.dragCamY = linGraphState.camY;
        linGraphState.dragW = Math.max(320, host.clientWidth || Math.round(rect.width || 960));
        linGraphState.dragH = Math.max(400, host.clientHeight || Math.round(rect.height || 580));
        host.classList.add("is-dragging");
        canvas.setPointerCapture?.(e.pointerId);
      });
      let linMoveRaf = 0;
      let linLastPtrEvent = null;
      const processLineagePointerMove = () => {
        linMoveRaf = 0;
        const e = linLastPtrEvent;
        if (!e || document.hidden) return;
        const rect = host.getBoundingClientRect();
        const cssW = Math.max(320, host.clientWidth || Math.round(rect.width || 960));
        const cssH = Math.max(400, host.clientHeight || Math.round(rect.height || 580));
        const sx = e.clientX - rect.left;
        const sy = e.clientY - rect.top;
        if (linGraphState.dragging) {
          const dx = e.clientX - linGraphState.dragStartX;
          const dy = e.clientY - linGraphState.dragStartY;
          if (Math.abs(dx) > 3 || Math.abs(dy) > 3) linGraphState.dragMoved = true;
          linGraphState.camX = linGraphState.dragCamX - dx / (Math.max(1, linGraphState.dragW) * linGraphState.zoom);
          linGraphState.camY = linGraphState.dragCamY - dy / (Math.max(1, linGraphState.dragH) * linGraphState.zoom);
          if (tip) tip.hidden = true;
          scheduleLineageRender();
          return;
        }
        const hit = pickLineageNodeAt(sx, sy, cssW, cssH);
        canvas.style.cursor = hit >= 0 ? "pointer" : "grab";
        if (hit !== linGraphState.hoveredIdx) {
          linGraphState.hoveredIdx = hit;
          scheduleLineageRender();
        }
        if (tip) {
          const hintVisible = Boolean(host.querySelector(".cs-zoom-hint-layer.is-visible"));
          if (hit >= 0 && !hintVisible) {
            const n = linGraphState.nodes[hit];
            const tLbl = linGraphState.types[n.typeIdx] || "";
            const hint = n.lod === 1 ? "누르면 유형별로 확대합니다" : (n.lod === 2 ? "누르면 리소스별로 확대합니다" : "누르면 앞뒤 흐름을 보여 줍니다");
            tip.textContent = `${n.label}${n.count > 1 ? ` (${Number(n.count).toLocaleString("ko-KR")}건)` : ""} · ${tLbl}: ${hint}`;
            tip.style.left = `${Math.min(rect.width - 280, Math.max(8, sx + 12))}px`;
            tip.style.top = `${Math.min(rect.height - 52, Math.max(8, sy + 12))}px`;
            tip.hidden = false;
          } else {
            tip.hidden = true;
          }
        }
      };
      canvas.addEventListener("pointermove", (e) => {
        linLastPtrEvent = e;
        if (!linMoveRaf) linMoveRaf = window.requestAnimationFrame(processLineagePointerMove);
      }, { passive: true });
      const endDrag = (e) => {
        if (!linGraphState.dragging) return;
        const wasMoved = linGraphState.dragMoved;
        linGraphState.dragging = false;
        host.classList.remove("is-dragging");
        if (!wasMoved) {
          const rect = host.getBoundingClientRect();
          const cssW = Math.max(320, host.clientWidth || Math.round(rect.width || 960));
          const cssH = Math.max(400, host.clientHeight || Math.round(rect.height || 580));
          const hit = pickLineageNodeAt(e.clientX - rect.left, e.clientY - rect.top, cssW, cssH);
          if (hit >= 0) {
            const n = linGraphState.nodes[hit];
            selectLineageGraphNode(hit, { flyTo: n.lod < 3, openDrawer: true });
          } else {
            selectLineageGraphNode(-1, { openDrawer: false, updateUrl: false });
            if (typeof window.fdaiCloseFloatingDrawer === "function" && !document.body.classList.contains("has-docked-inspector")) {
              window.fdaiCloseFloatingDrawer(true);
            }
          }
        }
      };
      canvas.addEventListener("pointerup", endDrag, { passive: true });
      canvas.addEventListener("pointercancel", endDrag, { passive: true });

      // Standard Ctrl+Scroll zoom policy: plain wheel scrolls page cleanly and flashes non-blocking Ctrl+Scroll hint!
      canvas.addEventListener("wheel", (e) => {
        if (!e.ctrlKey && !e.metaKey) {
          flashLineageWheelToast();
          return;
        }
        e.preventDefault();
        if (linGraphState.animRaf) { window.cancelAnimationFrame(linGraphState.animRaf); linGraphState.animRaf = 0; }
        const rect = host.getBoundingClientRect();
        const cssW = Math.max(320, host.clientWidth || Math.round(rect.width || 960));
        const cssH = Math.max(400, host.clientHeight || Math.round(rect.height || 580));
        const sx = e.clientX - rect.left;
        const sy = e.clientY - rect.top;
        const [wx0, wy0] = linScreenToWorld(sx, sy, cssW, cssH);
        const factor = e.deltaY < 0 ? 1.22 : 0.82;
        linGraphState.zoom = Math.max(0.70, Math.min(14.0, linGraphState.zoom * factor));
        const [wx1, wy1] = linScreenToWorld(sx, sy, cssW, cssH);
        linGraphState.camX += (wx0 - wx1);
        linGraphState.camY += (wy0 - wy1);
        scheduleLineageRender();
      }, { passive: false });

      // Quick LOD level jump buttons (L1 Concept / L2 Type / L3 Detail)
      document.querySelectorAll("[data-lin-lod]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const lod = Number(btn.getAttribute("data-lin-lod") || "1");
          if (lod === 1) {
            animateLineageCamera(0.5, 0.5, 1.0, 260);
          } else if (lod === 2) {
            animateLineageCamera(0.58, 0.50, 1.85, 280);
          } else {
            animateLineageCamera(0.64, 0.50, 3.10, 300);
          }
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "ontology") {
            window.FdaiUrlState.set({ lin_lod: lod === 1 ? null : String(lod) }, { push: true });
          }
        });
      });
      document.getElementById("linZoomInBtn")?.addEventListener("click", () => {
        animateLineageCamera(linGraphState.camX, linGraphState.camY, Math.min(14.0, linGraphState.zoom * 1.42), 200);
      });
      document.getElementById("linZoomOutBtn")?.addEventListener("click", () => {
        animateLineageCamera(linGraphState.camX, linGraphState.camY, Math.max(0.70, linGraphState.zoom * 0.70), 200);
      });
      const resetView = () => {
        selectLineageGraphNode(-1, { openDrawer: false, updateUrl: false });
        animateLineageCamera(0.5, 0.5, 1.0, 260);
      };
      document.getElementById("linZoomFitBtn")?.addEventListener("click", resetView);
      document.getElementById("linShowAllFleetBtn")?.addEventListener("click", resetView);
      document.getElementById("linOpenInspBtn")?.addEventListener("click", (ev) => {
        ev.stopPropagation();
        if (linGraphState.selectedIdx >= 0 && linGraphState.selectedIdx < linGraphState.nodes.length) {
          selectLineageGraphNode(linGraphState.selectedIdx, { openDrawer: true, triggerEl: ev.currentTarget });
        } else {
          const aside = document.querySelector('.panel-view[data-panel-id="ontology"] .lin-inspector, body > .lin-inspector.is-float-open');
          if (aside && typeof window.fdaiOpenInlineInspector === "function") {
            window.fdaiOpenInlineInspector(aside, ev.currentTarget);
          }
        }
      });
      document.getElementById("linInspCloseBtn")?.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const aside = ev.currentTarget.closest(".lin-inspector")
          || document.querySelector('.panel-view[data-panel-id="ontology"] .lin-inspector, body > .lin-inspector.is-float-open');
        if (!aside) return;
        if (typeof window.fdaiCloseInlineInspector === "function") {
          window.fdaiCloseInlineInspector(aside);
        } else {
          aside.classList.remove("is-float-open");
        }
      });
      document.getElementById("linToggleAncestors")?.addEventListener("click", (e) => {
        linGraphState.showAncestors = !linGraphState.showAncestors;
        e.currentTarget?.setAttribute("aria-pressed", linGraphState.showAncestors ? "true" : "false");
        computeLineageHighlightSet();
        scheduleLineageRender();
      });
      document.getElementById("linToggleDescendants")?.addEventListener("click", (e) => {
        linGraphState.showDescendants = !linGraphState.showDescendants;
        e.currentTarget?.setAttribute("aria-pressed", linGraphState.showDescendants ? "true" : "false");
        computeLineageHighlightSet();
        scheduleLineageRender();
      });
      const linSearchInp = document.getElementById("linResSearch");
      linSearchInp?.addEventListener("input", govDebounce((e) => {
        const q = String(e.target?.value || "").trim().toLowerCase();
        linGraphState.searchMatches.clear();
        if (q) {
          linGraphState.nodes.forEach((n, idx) => {
            const tLbl = (linGraphState.types[n.typeIdx] || "").toLowerCase();
            if (n.label.toLowerCase().includes(q) || n.id.toLowerCase().includes(q) || n.rg.toLowerCase().includes(q) || tLbl.includes(q)) {
              linGraphState.searchMatches.add(idx);
            }
          });
        }
        renderLineageAccordionExplorer(q);
        scheduleLineageRender();
      }, 220));
      linSearchInp?.addEventListener("fdai:ac-select", (ev) => {
        const it = ev?.detail?.item;
        if (!it) return;
        const pickedId = String(it.id || "").trim().toLowerCase();
        const pickedNm = String(it.name || "").trim();
        const q = pickedNm.toLowerCase();
        if (linGraphState.nodes.length > 0) {
          linGraphState.searchMatches.clear();
          let bestIdx = -1;
          linGraphState.nodes.forEach((n, idx) => {
            const nid = String(n.id || "").toLowerCase();
            const nlbl = String(n.label || "").toLowerCase();
            const tLbl = (linGraphState.types[n.typeIdx] || "").toLowerCase();
            if (q && (nlbl.includes(q) || nid.includes(q) || n.rg.toLowerCase().includes(q) || tLbl.includes(q))) {
              linGraphState.searchMatches.add(idx);
            }
            if (pickedId && nid === pickedId) {
              bestIdx = idx;
            } else if (bestIdx < 0 && q && nlbl === q) {
              bestIdx = idx;
            } else if (bestIdx < 0 && q && (nlbl.includes(q) || nid.includes(q))) {
              bestIdx = idx;
            }
          });
          renderLineageAccordionExplorer(pickedNm);
          if (bestIdx >= 0) {
            selectLineageGraphNode(bestIdx, { flyTo: true });
          } else {
            scheduleLineageRender();
          }
        } else {
          window.setTimeout(() => {
            const list = document.getElementById("linInstanceList");
            if (!list) return;
            const pickBtns = Array.from(list.querySelectorAll("[data-lin-live-pick]"));
            const match = pickBtns.find((b) => String(b.getAttribute("data-lin-live-pick") || "").toLowerCase() === pickedId)
              || pickBtns.find((b) => String(b.getAttribute("data-lin-live-name") || "").toLowerCase() === q);
            if (match) match.click();
          }, 0);
        }
      });
      window.addEventListener("resize", () => {
        if (!host.hidden && !document.hidden) scheduleLineageRender();
      }, { passive: true });
    }

    function applyLineageGraphPayload(d, opts = {}) {
      const preserveView = Boolean(opts && opts.preserveView && linGraphState.nodes.length > 0);
      const prevSelectedId = preserveView && linGraphState.selectedIdx >= 0
        ? (linGraphState.nodes[linGraphState.selectedIdx]?.id || "")
        : "";
      const prevCamX = linGraphState.camX;
      const prevCamY = linGraphState.camY;
      const prevZoom = linGraphState.zoom;

      linGraphState.data = d;
      linGraphState.types = Array.isArray(d.types) ? d.types : [];
      linGraphState.edgeKinds = Array.isArray(d.edge_kinds) ? d.edge_kinds : [];
      const rawNodes = Array.isArray(d.nodes) ? d.nodes : [];
      const rawEdges = Array.isArray(d.edges) ? d.edges : [];
      linGraphState.childrenByParent = new Map();
      linGraphState.nodes = rawNodes.map((r) => {
        const idx = Number(r[0]);
        const pIdx = r.length > 10 ? Number(r[10]) : -1;
        if (pIdx >= 0) {
          if (!linGraphState.childrenByParent.has(pIdx)) linGraphState.childrenByParent.set(pIdx, []);
          linGraphState.childrenByParent.get(pIdx).push(idx);
        }
        return {
          idx,
          id: String(r[1] || ""),
          label: String(r[2] || ""),
          typeIdx: Number(r[3] || 0),
          stage: Number(r[4] || 3),
          count: Number(r[5] || 1),
          x: Number(r[6] || 0.5),
          y: Number(r[7] || 0.5),
          rg: String(r[8] || ""),
          lod: r.length > 9 ? Number(r[9] || 3) : 3,
          parentIdx: pIdx
        };
      });
      linGraphState.edges = rawEdges;
      linGraphState.outAdj = Array.from({ length: linGraphState.nodes.length }, () => []);
      linGraphState.inAdj = Array.from({ length: linGraphState.nodes.length }, () => []);
      rawEdges.forEach((e, eIdx) => {
        const s = Number(e[0]), t = Number(e[1]), k = Number(e[2] || 0);
        if (linGraphState.outAdj[s]) linGraphState.outAdj[s].push({ nodeIdx: t, edgeIdx: eIdx, kindIdx: k });
        if (linGraphState.inAdj[t]) linGraphState.inAdj[t].push({ nodeIdx: s, edgeIdx: eIdx, kindIdx: k });
      });
      linGraphState.hoveredIdx = -1;
      linGraphState.layoutCacheKey = "";
      linGraphState.layoutCardIndices = [];
      if (preserveView) {
        linGraphState.camX = prevCamX;
        linGraphState.camY = prevCamY;
        linGraphState.zoom = prevZoom;
        const restoredIdx = prevSelectedId
          ? linGraphState.nodes.findIndex((n) => n && n.id === prevSelectedId)
          : -1;
        linGraphState.selectedIdx = restoredIdx;
        computeLineageHighlightSet();
      } else {
        linGraphState.selectedIdx = -1;
        linGraphState.highlightNodes.clear();
        linGraphState.highlightEdges.clear();
        linGraphState.camX = 0.5;
        linGraphState.camY = 0.5;
        linGraphState.zoom = 1.0;
      }

      const host = document.getElementById("linWebglHost");
      if (host) host.hidden = false;
      const totRes = Number(d.metrics?.total_resources || linGraphState.nodes.length);
      const cntEl = document.getElementById("linInstanceCount");
      if (cntEl) cntEl.textContent = `${totRes.toLocaleString("ko-KR")}개 · ${Number(d.concept_domain_count || 7)}개 개념 도메인`;
      if (!preserveView || linGraphState.selectedIdx < 0) {
        const targetBadge = document.getElementById("linActiveTargetBadge");
        const fullTotal = typeof liveOntologyTotalRes === "number" && liveOntologyTotalRes > totRes ? liveOntologyTotalRes : totRes;
        const capHint = fullTotal > totRes ? ` (전체 ${fullTotal.toLocaleString("ko-KR")}건 중)` : "";
        if (targetBadge) setBadgeEl(targetBadge, "live", `${totRes.toLocaleString("ko-KR")}개 연결됨${capHint}`, true);
      }

      if (!preserveView || !document.querySelector("#linInstanceList details.lin-acc-group")) {
        renderLineageAccordionExplorer("");
      }
      wireLineageWebglInteractions();
      scheduleLineageRender();
    }


    async function loadLiveLineageGraph(mode, force) {
      const live = window.fdaiV1Live;
      if (!live || typeof live.fetchJson !== "function") return;
      const normMode = "full";
      linGraphState.mode = normMode;
      if (!force && linGraphState.cache.has(normMode)) {
        // Already loaded & hydrated: NEVER reset user zoom/pan/selection on repeated tab/pulse calls!
        if (linGraphState.nodes.length > 0 && linGraphState.data === linGraphState.cache.get(normMode)) {
          wireLineageWebglInteractions();
          scheduleLineageRender();
          return;
        }
        applyLineageGraphPayload(linGraphState.cache.get(normMode), { preserveView: linGraphState.nodes.length > 0 });
        return;
      }
      const seq = ++linGraphState.reqSeq;
      const badge = document.getElementById("linWebglStatsBadge");
      if (badge && !linGraphState.nodes.length) setBadgeEl(badge, "neutral", "개념·상세 계통 로딩 중…", true);
      const res = await live.fetchJson("/api/v1/governance/ontology/lineage/graph?mode=full");
      if (seq !== linGraphState.reqSeq) return;
      if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured" || !res.data.data) {
        if (badge && !linGraphState.nodes.length) setBadgeEl(badge, "sec", "미측정 · 계통 API 연결 대기", true);
        return;
      }
      linGraphState.cache.set(normMode, res.data.data);
      applyLineageGraphPayload(res.data.data, { preserveView: linGraphState.nodes.length > 0 });
    }
    function iconForContainerKind(kind) {
      if (kind === "vnet") return "/azure-icons/virtual-network.svg";
      if (kind === "subnet") return "/azure-icons/subnet.svg";
      return "/azure-icons/resource-groups.svg";
    }

    function applyArchEdgeFilters() {
      const svg = document.getElementById("archDynamicSvg");
      if (!svg) return;
      svg.querySelectorAll("g.svg-edge-group[data-edge-kind]").forEach((eg) => {
        const kind = eg.getAttribute("data-edge-kind") || "traffic";
        eg.style.display = archActiveEdgeFilters.has(kind) ? "" : "none";
      });
    }

    function normalizeArchRefPath(raw) {
      const low = String(raw || "").trim().replace(/\/+$/, "").toLowerCase();
      if (!low) return "";
      const rgIdx = low.indexOf("/resource-group/");
      if (rgIdx >= 0) return low.slice(rgIdx);
      const rgsIdx = low.indexOf("/resourcegroups/");
      if (rgsIdx >= 0) return `/resource-group/${low.slice(rgsIdx + "/resourcegroups/".length)}`;
      return low;
    }

    function extractArchRgNameFromRef(raw) {
      const trimmed = String(raw || "").trim().replace(/\/+$/, "");
      if (!trimmed) return "";
      if (/^rg:/i.test(trimmed)) return trimmed.slice(3).trim();
      const m = trimmed.match(/\/(?:resource-group|resourcegroups)\/([^/]+)/i);
      return m && m[1] ? m[1].trim() : "";
    }

    function resolveArchTargetNodeId(rawItem, payload) {
      const raw = String(rawItem || "").trim();
      if (!raw || !archNodesById.size) return "";
      if (archNodesById.has(raw)) return raw;
      const focused = payload && typeof payload.focused_item === "string" ? payload.focused_item : "";
      if (focused && archNodesById.has(focused)) {
        const reqItem = payload && typeof payload.requested_item === "string" ? payload.requested_item : "";
        if (!reqItem || reqItem.toLowerCase() === raw.toLowerCase() || normalizeArchRefPath(reqItem) === normalizeArchRefPath(raw)) {
          return focused;
        }
      }
      const rawLow = raw.toLowerCase();
      const rawNorm = normalizeArchRefPath(raw);
      const all = Array.from(archNodesById.values());
      const byExactLow = all.find((n) => String(n.id || "").toLowerCase() === rawLow);
      if (byExactLow) return byExactLow.id;
      const byNorm = all.find((n) => normalizeArchRefPath(n.id) === rawNorm);
      if (byNorm) return byNorm.id;
      const byName = all.find((n) => {
        const dn = String(n.display_name || n.name || "").toLowerCase();
        return dn && dn === rawLow;
      });
      if (byName) return byName.id;
      const rgRef = extractArchRgNameFromRef(raw) || raw;
      const rgLow = rgRef.toLowerCase();
      const byRg = all.find((n) => String(n.resource_group || "").toLowerCase() === rgLow || String(n.container_id || "").toLowerCase() === `rg:${rgLow}`);
      return byRg ? byRg.id : "";
    }

    // What the other resource is to the open one, in plain words.
    function archLinkWord(kind, direction) {
      const out = direction === "out";
      switch (String(kind || "")) {
        case "contains": return out ? "안에 있음" : "이 안에 속함";
        case "attached_to": return out ? "여기에 연결됨" : "이 리소스에 연결됨";
        case "depends_on": return out ? "이 리소스가 사용함" : "이 리소스를 사용함";
        case "peered_with": return "네트워크 피어링";
        case "routes_to": return out ? "트래픽을 보냄" : "트래픽을 받음";
        case "emits_to": return out ? "로그를 보냄" : "로그를 받음";
        default: return hLinkType(kind);
      }
    }

    function selectArchNode(nodeId, opts) {
      const updateUrl = opts && typeof opts.updateUrl === "boolean" ? opts.updateUrl : true;
      const node = archNodesById.get(nodeId);
      const panel = document.querySelector('.panel-view[data-panel-id="architecture"]');
      if (!node || !panel) return;

      selectedArchNodeId = node.id;
      const dname = String(node.display_name || node.name || shortRefName(node.id));
      const rtype = String(node.resource_type || "Resource");
      const loc = String(node.location || "global");
      const rg = String(node.resource_group || node.subscription || "-");
      const connected = archCurrentEdges.filter((e) => e.source === node.id || e.target === node.id);
      const connectedIds = new Set([node.id]);
      connected.forEach((e) => {
        connectedIds.add(e.source);
        connectedIds.add(e.target);
      });

      const highlightFocus = Boolean(opts && opts.highlightFocus);
      const focusContainerId = String((opts && opts.focusContainerId) || "");
      const svg = document.getElementById("archDynamicSvg");
      if (svg) {
        if (opts && opts.scrollCanvas && node.container_id && !svg.querySelector(`g.graph-node[data-gnode-id="${CSS.escape(node.id)}"]`)) {
          archExpandedContainers.add(node.container_id);
          if (archLastPayload) renderArchitectureDynamicSvg(archLastPayload);
        }
        svg.querySelectorAll("g.arch-container-box[data-arch-container-id]").forEach((cg) => {
          const cid = cg.getAttribute("data-arch-container-id") || "";
          const hitC = Boolean(focusContainerId && cid.toLowerCase() === focusContainerId.toLowerCase());
          cg.classList.toggle("is-search-match", hitC);
          const crect = cg.querySelector("rect");
          if (crect) {
            crect.setAttribute("stroke", hitC ? "var(--sig-live)" : "var(--cs-hairline-soft)");
            crect.setAttribute("stroke-width", hitC ? "1.6" : "1");
          }
        });
        let matchedG = null;
        svg.querySelectorAll("g.graph-node[data-gnode-id]").forEach((g) => {
          const gid = g.getAttribute("data-gnode-id") || "";
          const isSel = gid === node.id;
          if (isSel) matchedG = g;
          g.classList.toggle("is-selected", isSel);
          g.classList.toggle("is-search-match", isSel && highlightFocus);
          g.classList.toggle("is-connected", connectedIds.has(gid));
          const rect = g.querySelector("rect.arch-card-bg");
          if (rect) {
            rect.setAttribute("stroke", isSel ? "var(--sig-live)" : "var(--cs-hairline)");
            rect.setAttribute("stroke-width", isSel ? "1.8" : "1");
          }
        });
        svg.querySelectorAll("g.svg-edge-group").forEach((eg) => {
          const s = eg.getAttribute("data-edge-src") || "";
          const t = eg.getAttribute("data-edge-dst") || "";
          const hit = s === node.id || t === node.id;
          eg.classList.toggle("is-connected", hit);
          eg.style.opacity = connected.length === 0 ? "0.75" : (hit ? "1" : "0.22");
        });
        if (opts && opts.scrollCanvas && matchedG && typeof matchedG.scrollIntoView === "function") {
          window.requestAnimationFrame(() => {
            try { matchedG.scrollIntoView({ block: "center", inline: "center", behavior: "smooth" }); } catch (_e) {}
          });
        }
      }

      const tree = document.getElementById("archGraphTree");
      if (tree) {
        let activeBtn = null;
        tree.querySelectorAll(".tree-node-btn[data-gnode-id]").forEach((btn) => {
          const on = btn.getAttribute("data-gnode-id") === node.id;
          if (on) activeBtn = btn;
          btn.classList.toggle("is-active", on);
          btn.setAttribute("aria-pressed", String(on));
        });
        if (opts && opts.scrollCanvas && activeBtn && typeof activeBtn.scrollIntoView === "function") {
          window.requestAnimationFrame(() => {
            try { activeBtn.scrollIntoView({ block: "nearest", inline: "nearest" }); } catch (_e) {}
          });
        }
      }

      const archAside = document.getElementById("archDetailInspector")
        || panel.querySelector("aside.wb-col-inspector")
        || document.querySelector('body > aside.wb-col-inspector[data-arch-inspector="1"]')
        || document.querySelector("body > aside.wb-col-inspector.is-float-open");
      const inspScope = archAside || panel;
      const setField = (sel, val) => {
        const el = inspScope.querySelector(sel) || panel.querySelector(sel);
        if (el) el.textContent = String(val);
      };
      const rtypeKo = hResourceType(rtype);
      // All real links of this resource. The drawing shows only a part of them.
      const direct = Array.isArray(node.direct_links) ? node.direct_links : null;
      const directByOther = new Map();
      (direct || []).forEach((l) => {
        const seen = directByOther.get(l.id);
        if (seen) seen.kinds.add(l.link_type);
        else directByOther.set(l.id, { ...l, kinds: new Set([l.link_type]) });
      });
      const others = [...directByOther.values()];
      const linkedNames = others.map((l) => String(l.name || "")).filter(Boolean);
      setGovInspectorTitle(archAside, dname);
      setGovInspectorSummary(archAside, direct ? govArchSummaryKo({ links: others.length, names: linkedNames }) : "연결된 리소스를 읽지 못했습니다. 화면을 새로고침해 주세요.");
      setField("[data-ginsp-type]", rtypeKo);
      setField("[data-ginsp-status]", loc === "global" ? "지역 구분 없음" : loc);
      setGovInspectorSubscription(archAside || inspScope, node.id);
      setField("[data-ginsp-lineage]", /^(?:scope-|[0-9a-f]{8}-)/i.test(rg) || rg === "-" ? "기록 없음" : rg);
      setField("#archInspLinkCount", direct ? `${others.length}개` : "읽지 못함");
      const archNoteCard = (inspScope.querySelector("[data-ginsp-note]") || panel.querySelector("[data-ginsp-note]"))?.closest(".insp-card");
      renderInspectorTechDetails(archNoteCard, [["원본 리소스 ID", node.id]], "archTechDetails");
      const archAskBtn = inspScope.querySelector("#archAskChatBtn") || document.getElementById("archAskChatBtn");
      if (archAskBtn) {
        if (archAskBtn.__archAskHandler) archAskBtn.removeEventListener("click", archAskBtn.__archAskHandler);
        archAskBtn.__archAskHandler = (ev) => {
          ev.stopPropagation();
          const prompt = `[거버넌스 · 시스템 구성도] '${dname}' (${rtypeKo}, 위치: ${loc}, 영역: ${rg}, 연결 ${others.length}개)의 아키텍처 의존성과 잠재적 단일 장애점·보안 경계를 분석해 주세요.`;
          if (typeof window.fdaiAskChatWithContext === "function") {
            window.fdaiAskChatWithContext(prompt, {
              domain: "governance",
              panel: "architecture",
              entity_id: node.id,
              entity_name: dname,
              resource_type: rtype
            });
          } else {
            document.getElementById("fdaiChatTrigger")?.click();
          }
        };
        archAskBtn.addEventListener("click", archAskBtn.__archAskHandler);
      }
      if (opts && opts.openInspector && archAside) {
        if (typeof window.fdaiOpenInlineInspector === "function") {
          window.fdaiOpenInlineInspector(archAside, opts.triggerEl || null, { userGesture: true });
        } else {
          const inspTrigger = panel.querySelector("[data-float-open-inspector]");
          if (inspTrigger && !archAside.classList.contains("is-float-open")) {
            inspTrigger.click();
          } else {
            archAside.classList.add("is-float-open");
            archAside.hidden = false;
          }
        }
      }

      const edgeListEl = document.getElementById("archInspEdges");
      if (edgeListEl) {
        clearEl(edgeListEl);
        const LIMIT = 12;
        const renderEdges = (all) => {
          clearEl(edgeListEl);
          (all ? others : others.slice(0, LIMIT)).forEach((l) => {
            const li = mkEl("li", { className: "arch-link-row" });
            // Inside the drawing the button selects it; outside it opens the drawing of that resource.
            const drawn = archNodesById.has(l.id);
            const row = drawn
              ? mkEl("button", { type: "button", className: "arch-link-btn", "data-arch-jump-node": l.id })
              : mkEl("a", { href: selBuildUrl("architecture", l.id), className: "arch-link-btn" });
            row.appendChild(mkEl("img", { src: safeAssetPath(iconForResourceType(l.resource_type)), width: "20", height: "20", alt: "" }));
            const txt = mkEl("span", { className: "arch-link-text" });
            txt.appendChild(mkEl("strong", null, String(l.name || shortRefName(l.id))));
            txt.appendChild(mkEl("span", { className: "cell-muted" }, `${hResourceType(l.resource_type)} · ${[...l.kinds].map((k) => archLinkWord(k, l.direction)).join(", ")}`));
            row.appendChild(txt);
            li.appendChild(row);
            edgeListEl.appendChild(li);
          });
          if (others.length > LIMIT) {
            const li = mkEl("li", { className: "arch-link-row" });
            const more = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, all ? "접기" : `${others.length - LIMIT}개 더 보기`);
            more.addEventListener("click", () => renderEdges(!all));
            li.appendChild(more);
            edgeListEl.appendChild(li);
          }
        };
        if (others.length) renderEdges(false);
        else edgeListEl.appendChild(mkEl("li", { className: "cell-muted" }, direct ? "연결된 리소스가 없습니다." : "연결된 리소스를 읽지 못했습니다."));
      }

      panel.querySelectorAll('a[href*="/governance/ontology"]').forEach((ontoLink) => {
        ontoLink.setAttribute("href", selBuildUrl("ontology", node.id));
      });
      const blastLink = panel.querySelector('a[href*="/governance/blast-radius"]');
      if (blastLink) blastLink.setAttribute("href", selBuildUrl("blast-radius", node.id));

      if (updateUrl && activeGovernancePanelId() === "architecture") {
        selSetItem(node.id);
        if (window.FdaiUrlState) window.FdaiUrlState.set({ node: null });
      }
    }

    const archExpandedContainers = new Set();
    let archLastPayload = null;

    function renderArchitectureTree(nodes, containers, query) {
      const tree = document.getElementById("archTreeListHost") || document.getElementById("archGraphTree");
      if (!tree) return;
      const q = String(query || "").trim().toLowerCase();
      const filtered = q
        ? nodes.filter((n) => [n.display_name, n.name, n.resource_type, hResourceType(n.resource_type), n.resource_group, n.location, n.id].join(" ").toLowerCase().includes(q))
        : nodes;
      const countBadge = document.getElementById("archResSearchCount");
      if (countBadge) {
        if (q) {
          countBadge.hidden = false;
          countBadge.textContent = `검색 ${filtered.length} / ${nodes.length}건`;
        } else {
          countBadge.hidden = true;
        }
      }
      clearEl(tree);
      if (!filtered.length) {
        tree.appendChild(mkEl("div", { className: "tree-group-lbl" }, "일치하는 리소스가 없습니다"));
        return;
      }
      const cNameMap = new Map();
      containers.forEach((c) => cNameMap.set(c.id, c.name || c.id));
      const grouped = new Map();
      filtered.forEach((n) => {
        const cid = n.container_id || n.resource_group || "default";
        if (!grouped.has(cid)) grouped.set(cid, []);
        grouped.get(cid).push(n);
      });
      const frag = document.createDocumentFragment();
      grouped.forEach((list, cid) => {
        const label = cNameMap.get(cid) || cid.replace(/^rg:/, "");
        frag.appendChild(mkEl("div", { className: "tree-group-lbl" }, `${truncateAsciiEllipsis(label, 28)} (${list.length})`));
        list.forEach((n) => {
          const dname = String(n.display_name || n.name || shortRefName(n.id));
          const rtype = String(n.resource_type || "Resource");
          const rtypeKo = hResourceType(rtype);
          const isSel = n.id === selectedArchNodeId;
          const archIco = typeof window.fdaiResolveAzureIcon === "function"
            ? window.fdaiResolveAzureIcon(rtype, dname)
            : safeAssetPath(iconForResourceType(rtype));
          const btn = mkEl("button", {
            type: "button",
            className: `tree-node-btn${isSel ? " is-active" : ""}`,
            "aria-pressed": String(isSel),
            "aria-label": `${dname} · ${rtypeKo} (${n.resource_group || n.location || shortRefName(n.id)})`,
            "data-ut-tip": `${dname} · ${rtypeKo} (${n.location || "global"}) · ${n.id}`,
            "data-gnode-id": n.id,
            "data-gnode-name": dname,
            "data-gnode-type": rtypeKo,
            "data-gnode-status": `${n.location || "global"} · Rev #${String(n.revision ?? 1)}`,
            "data-gnode-lineage": n.resource_group || n.subscription || "-",
            "data-gnode-note": `${dname} · ${rtypeKo}`
          });
          const left = mkEl("span", { className: "tree-node-label-wrap", title: dname });
          left.appendChild(mkEl("img", { src: archIco, width: "18", height: "18", alt: "" }));
          left.appendChild(mkEl("span", { title: dname, "data-ut-tip": `${dname} · ${rtypeKo}` }, dname));
          btn.appendChild(left);
          btn.appendChild(mkEl("span", { className: "cs-dot", style: "background:var(--sig-live)" }));
          frag.appendChild(btn);
        });
      });
      tree.appendChild(frag);
      const archTreeSearch = document.getElementById("archTreeSearch");
      if (archTreeSearch && typeof window.fdaiMountResourceAutocomplete === "function" && archTreeSearch.dataset.csAcMountKind !== "custom") {
        window.fdaiMountResourceAutocomplete({
          input: archTreeSearch,
          emptyText: "일치하는 리소스가 없습니다.",
          fetchItems: async (rawQ) => {
            const qTxt = String(rawQ || "").trim();
            const normQ = typeof window.fdaiNormalizeResourceSearchQuery === "function"
              ? window.fdaiNormalizeResourceSearchQuery(qTxt).toLowerCase()
              : qTxt.toLowerCase();
            const qLow = qTxt.toLowerCase();
            const allNodes = Array.from(archNodesById.values());
            const matched = !qTxt
              ? allNodes.slice(0, 16)
              : allNodes.filter((n) => {
                  const blob = `${n.display_name || ""} ${n.name || ""} ${n.resource_type || ""} ${hResourceType(n.resource_type || "Resource")} ${n.resource_group || ""} ${n.id || ""}`.toLowerCase();
                  return blob.includes(qLow) || (normQ && blob.includes(normQ));
                }).slice(0, 20);
            return matched.map((n) => {
              const nm = String(n.display_name || n.name || shortRefName(n.id));
              const rt = String(n.resource_type || "Resource");
              return {
                id: String(n.id || nm),
                name: nm,
                rawType: rt,
                typeLabel: hResourceType(rt),
                resourceGroup: String(n.resource_group || ""),
                subHint: String(n.location || "global"),
                icon: typeof window.fdaiResolveAzureIcon === "function"
                  ? window.fdaiResolveAzureIcon(rt, nm)
                  : safeAssetPath(iconForResourceType(rt))
              };
            });
          },
          onSelect: (it) => {
            if (it && it.id && archNodesById.has(it.id)) {
              selectArchNode(it.id, { updateUrl: true, openInspector: true });
            }
          }
        });
      }
    }

    function renderArchitectureDynamicSvg(payload) {
      const svg = document.getElementById("archDynamicSvg");
      if (!svg) return;
      archLastPayload = payload;
      clearEl(svg);
      const nodes = Array.isArray(payload.nodes) ? payload.nodes : [];
      const edges = Array.isArray(payload.edges) ? payload.edges : [];
      const containersRaw = Array.isArray(payload.containers) ? payload.containers : [];

      if (!nodes.length) {
        svg.setAttribute("viewBox", "0 0 1180 280");
        svg.appendChild(mkSvgEl("text", { x: "590", y: "140", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, "고른 범위에 리소스가 없습니다."));
        return;
      }

      const seenNodeIds = new Set();
      const byContainer = new Map();
      nodes.forEach((n) => {
        if (!n || !n.id || seenNodeIds.has(n.id)) return;
        seenNodeIds.add(n.id);
        const cid = n.container_id || `rg:${n.resource_group || "default"}`;
        if (!byContainer.has(cid)) byContainer.set(cid, []);
        byContainer.get(cid).push(n);
      });
      const containerMeta = new Map();
      containersRaw.forEach((c) => containerMeta.set(c.id, c));
      const activeContainers = Array.from(byContainer.keys()).map((cid) => {
        const meta = containerMeta.get(cid);
        return {
          id: cid,
          kind: meta?.kind || "resource_group",
          name: meta?.name || cid.replace(/^rg:/, ""),
          subtitle: meta?.subtitle || "",
          nodes: byContainer.get(cid) || []
        };
      });

      const MAX_COMPACT = 6;
      const SVG_W = 1260;
      const COLS = Math.min(4, Math.max(1, activeContainers.length));
      const PAD_X = 20;
      const GAP_X = 48;
      const GAP_Y = 24;
      const COL_W = Math.floor((SVG_W - PAD_X * 2 - GAP_X * (COLS - 1)) / COLS);
      const CARD_H = 58;
      const CARD_GAP = 12;
      const BOX_HEAD_H = 52;
      const BOX_PAD_X = 12;
      const BOX_PAD_BOT = 14;
      const CARD_W = COL_W - BOX_PAD_X * 2;

      const nodePos = new Map();
      const defs = mkSvgEl("defs");
      [
        ["arch-arr-live", "var(--sig-live)"],
        ["arch-arr-sre", "var(--sig-sre)"],
        ["arch-arr-sec", "var(--sig-sec)"],
        ["arch-arr-auto", "var(--sig-auto)"]
      ].forEach(([id, fill]) => {
        const m = mkSvgEl("marker", { id, markerUnits: "userSpaceOnUse", markerWidth: "9", markerHeight: "9", refX: "7.5", refY: "4.5", orient: "auto" });
        m.appendChild(mkSvgEl("path", { d: "M0 1 L8 4.5 L0 8 L1.6 4.5 Z", fill }));
        defs.appendChild(m);
      });
      svg.appendChild(defs);

      const boxLayer = mkSvgEl("g", { class: "arch-box-layer" });
      const edgeLayer = mkSvgEl("g", { class: "arch-edge-layer" });
      const nodeLayer = mkSvgEl("g", { class: "arch-node-layer" });
      const containerObstacles = [];

      let curY = 16;
      for (let rowStart = 0; rowStart < activeContainers.length; rowStart += COLS) {
        const rowItems = activeContainers.slice(rowStart, rowStart + COLS);
        const rowVisMeta = rowItems.map((c) => {
          if (selectedArchNodeId && c.nodes.findIndex((n) => n && n.id === selectedArchNodeId) >= MAX_COMPACT) {
            archExpandedContainers.add(c.id);
          }
          const expanded = archExpandedContainers.has(c.id);
          const visNodes = expanded ? c.nodes : c.nodes.slice(0, MAX_COMPACT);
          const hiddenCount = Math.max(0, c.nodes.length - visNodes.length);
          const hasToggle = c.nodes.length > MAX_COMPACT;
          return { c, expanded, visNodes, hiddenCount, hasToggle };
        });
        const maxSlots = Math.max(...rowVisMeta.map((m) => m.visNodes.length + (m.hasToggle ? 0.65 : 0)), 1);
        const rowH = Math.round(BOX_HEAD_H + maxSlots * (CARD_H + CARD_GAP) + BOX_PAD_BOT);

        rowVisMeta.forEach(({ c, expanded, visNodes, hiddenCount, hasToggle }, colIdx) => {
          const x = PAD_X + colIdx * (COL_W + GAP_X);
          const y = curY;
          const cIcon = iconForContainerKind(c.kind);
          const cTitle = truncateAsciiEllipsis(c.name, Math.max(14, Math.floor((COL_W - 44) / 8)));
          const cSub = truncateAsciiEllipsis(c.subtitle || `${c.nodes.length}개 리소스`, Math.max(16, Math.floor((COL_W - 24) / 7)));
          const isFocusedBox = Boolean(payload.focused_container_id && String(c.id || "").toLowerCase() === String(payload.focused_container_id).toLowerCase());
          const bg = mkSvgEl("g", { class: `arch-container-box${isFocusedBox ? " is-search-match" : ""}`, "data-arch-container-id": String(c.id || "") });
          bg.appendChild(mkSvgEl("title", null, `${c.name}${c.subtitle ? ` · ${c.subtitle}` : ""} (${c.nodes.length}개 리소스)`));
          const rectAttrs = { x: String(x), y: String(y), width: String(COL_W), height: String(rowH), rx: "8", fill: "var(--cs-bg)", "fill-opacity": "0.72", stroke: isFocusedBox ? "var(--sig-live)" : "var(--cs-hairline-soft)", "stroke-width": isFocusedBox ? "1.6" : "1" };
          bg.appendChild(mkSvgEl("rect", rectAttrs));
          bg.appendChild(mkSvgEl("image", { href: safeAssetPath(cIcon), x: String(x + 10), y: String(y + 9), width: "16", height: "16" }));
          bg.appendChild(mkSvgEl("text", { x: String(x + 31), y: String(y + 21), "font-size": "12", "font-weight": "700", fill: "var(--cs-text)" }, cTitle));
          bg.appendChild(mkSvgEl("text", { x: String(x + 12), y: String(y + 38), "font-size": "12", fill: "var(--cs-text-soft)" }, cSub));
          boxLayer.appendChild(bg);
          containerObstacles.push({ x, y, w: COL_W, h: BOX_HEAD_H + 4 });

          visNodes.forEach((n, ni) => {
            const nx = x + BOX_PAD_X;
            const ny = y + BOX_HEAD_H + ni * (CARD_H + CARD_GAP);
            const textX = nx + 38;
            const textW = Math.max(40, CARD_W - 48);
            const maxCharsTitle = Math.max(8, Math.floor(textW / 8.5));
            const maxCharsSub = Math.max(10, Math.floor(textW / 8.2));
            const dname = String(n.display_name || n.name || shortRefName(n.id));
            const rtype = String(n.resource_type || "Resource");
            const rtypeKo = hResourceType(rtype);
            const loc = String(n.location || "global");
            const isSel = n.id === selectedArchNodeId;

            nodePos.set(n.id, { x: nx, y: ny, w: CARD_W, h: CARD_H, cx: nx + CARD_W / 2, cy: ny + CARD_H / 2 });

            const ng = mkSvgEl("g", {
              class: `graph-node${isSel ? " is-selected" : ""}`,
              tabindex: "0",
              role: "button",
              "aria-label": `${dname} (${rtypeKo})`,
              "data-ut-tip": `${dname} · ${rtypeKo} (${loc})${n.resource_group ? ` · RG: ${n.resource_group}` : ""}`,
              "data-resource-id": n.id,
              "data-gnode-id": n.id,
              "data-gnode-name": dname,
              "data-gnode-type": rtypeKo,
              "data-gnode-status": `${loc} · ${hMode(n.status || "observed")}`,
              "data-gnode-lineage": n.resource_group || n.subscription || "-",
              "data-gnode-note": `${dname} · ${rtypeKo}`,
              style: "cursor:pointer"
            });
            ng.appendChild(mkSvgEl("title", null, `${dname} · ${rtypeKo} (${loc})`));
            ng.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: String(nx), y: String(ny), width: String(CARD_W), height: String(CARD_H), rx: "6", fill: "transparent", "pointer-events": "all" }));
            ng.appendChild(mkSvgEl("rect", { class: "arch-card-bg", x: String(nx), y: String(ny), width: String(CARD_W), height: String(CARD_H), rx: "6", fill: "var(--cs-card)", stroke: isSel ? "var(--sig-live)" : "var(--cs-hairline)", "stroke-width": isSel ? "1.8" : "1" }));
            ng.appendChild(mkSvgEl("circle", { cx: String(nx + CARD_W - 10), cy: String(ny + 11), r: "3", fill: "var(--sig-live)" }));
            ng.appendChild(mkSvgEl("image", { href: safeAssetPath(iconForResourceType(rtype)), x: String(nx + 8), y: String(ny + 15), width: "24", height: "24" }));
            ng.appendChild(mkSvgEl("text", { x: String(textX), y: String(ny + 24), "font-size": "12", "font-weight": "700", fill: "var(--cs-text)" }, truncateAsciiEllipsis(dname, maxCharsTitle)));
            ng.appendChild(mkSvgEl("text", { x: String(textX), y: String(ny + 42), "font-size": "12", fill: "var(--cs-text-soft)" }, truncateAsciiEllipsis(rtypeKo, maxCharsSub)));
            nodeLayer.appendChild(ng);
          });

          if (hasToggle) {
            const tx = x + BOX_PAD_X;
            const ty = y + BOX_HEAD_H + visNodes.length * (CARD_H + CARD_GAP);
            const tg = mkSvgEl("g", {
              class: "arch-expand-toggle",
              tabindex: "0",
              role: "button",
              "data-arch-expand-container": c.id,
              style: "cursor:pointer"
            });
            tg.appendChild(mkSvgEl("rect", { x: String(tx), y: String(ty), width: String(CARD_W), height: "30", rx: "6", fill: "var(--cs-card)", stroke: "var(--cs-hairline)", "stroke-opacity": "0.85" }));
            tg.appendChild(mkSvgEl("text", { x: String(tx + CARD_W / 2), y: String(ty + 19), "text-anchor": "middle", "font-size": "12", "font-weight": "600", fill: "var(--sig-live-text)" }, expanded ? `접기 (상위 ${MAX_COMPACT}개만 표시)` : `+${hiddenCount}개 더 보기 (전체 ${c.nodes.length}개)`));
            tg.addEventListener("click", (ev) => {
              ev.stopPropagation();
              if (archExpandedContainers.has(c.id)) archExpandedContainers.delete(c.id);
              else archExpandedContainers.add(c.id);
              if (archLastPayload) renderArchitectureDynamicSvg(archLastPayload);
            });
            nodeLayer.appendChild(tg);
            containerObstacles.push({ x: tx, y: ty, w: CARD_W, h: 32 });
          }
        });
        curY += rowH + GAP_Y;
      }

      const strokeForCat = (cat) => cat === "pe" ? "var(--sig-sre)" : (cat === "security" ? "var(--sig-sec)" : (cat === "peering" ? "var(--sig-auto)" : "var(--sig-live)"));
      const markerForCat = (cat) => cat === "pe" ? "arch-arr-sre" : (cat === "security" ? "arch-arr-sec" : (cat === "peering" ? "arch-arr-auto" : "arch-arr-live"));
      const placedEdgeBoxes = [];
      const nodeBoxes = [...Array.from(nodePos.values()), ...containerObstacles];
      const boxIntersects = (ax0, ay0, ax1, ay1, bx0, by0, bx1, by1) => (
        ax0 < bx1 + 2 && ax1 > bx0 - 2 && ay0 < by1 + 2 && ay1 > by0 - 2
      );
      edges.forEach((e, idx) => {
        const sp = nodePos.get(e.source);
        const dp = nodePos.get(e.target);
        if (!sp || !dp) return;
        const cat = String(e.category || "traffic");
        const lt = hLinkType(e.link_type || "linked");
        let x1; let y1; let x2; let y2; let pathD; let lx; let ly;
        if (Math.abs(sp.x - dp.x) < 10) {
          x1 = sp.x + sp.w; y1 = sp.cy; x2 = dp.x + dp.w; y2 = dp.cy;
          const bulge = 18 + (idx % 3) * 8;
          pathD = `M${x1} ${y1} C${x1 + bulge} ${y1}, ${x2 + bulge} ${y2}, ${x2} ${y2}`;
          lx = x1 + bulge; ly = (y1 + y2) / 2;
        } else if (sp.cx < dp.cx) {
          x1 = sp.x + sp.w; y1 = sp.cy; x2 = dp.x; y2 = dp.cy;
          const mx = (x1 + x2) / 2;
          pathD = `M${x1} ${y1} C${mx} ${y1}, ${mx} ${y2}, ${x2} ${y2}`;
          lx = mx; ly = (y1 + y2) / 2;
        } else {
          x1 = sp.x; y1 = sp.cy; x2 = dp.x + dp.w; y2 = dp.cy;
          const mx = (x1 + x2) / 2;
          pathD = `M${x1} ${y1} C${mx} ${y1}, ${mx} ${y2}, ${x2} ${y2}`;
          lx = mx; ly = (y1 + y2) / 2;
        }
        const lblW = Math.max(58, Math.round(lt.length * 8.5) + 14);
        const lblH = 18;
        const eg = mkSvgEl("g", { class: "svg-edge-group", "pointer-events": "none", "data-edge-kind": cat, "data-edge-src": e.source, "data-edge-dst": e.target });
        const pAttrs = {
          d: pathD,
          fill: "none",
          stroke: strokeForCat(cat),
          "stroke-width": cat === "security" ? "1.35" : "1.25",
          "stroke-opacity": cat === "peering" ? "0.62" : (cat === "security" ? "0.8" : "0.72"),
          "marker-end": `url(#${markerForCat(cat)})`
        };
        eg.appendChild(mkSvgEl("path", pAttrs));

        // Collision-free edge label placement: avoid both previously placed labels AND node cards!
        let chosenY = null;
        const offsets = [0, -22, 22, -44, 44];
        for (let oi = 0; oi < offsets.length; oi += 1) {
          const candY = Math.round(ly + offsets[oi]);
          const rx0 = Math.round(lx - lblW / 2);
          const ry0 = candY - 9;
          const rx1 = rx0 + lblW;
          const ry1 = ry0 + lblH;
          if (rx0 < 8 || rx1 > SVG_W - 8 || ry0 < 12) continue;
          const hitsLabel = placedEdgeBoxes.some((b) => boxIntersects(rx0, ry0, rx1, ry1, b.x0, b.y0, b.x1, b.y1));
          if (hitsLabel) continue;
          const hitsNode = nodeBoxes.some((nb) => boxIntersects(rx0, ry0, rx1, ry1, nb.x, nb.y, nb.x + nb.w, nb.y + nb.h));
          if (hitsNode) continue;
          chosenY = candY;
          placedEdgeBoxes.push({ x0: rx0, y0: ry0, x1: rx1, y1: ry1 });
          break;
        }
        if (chosenY !== null) {
          eg.appendChild(mkSvgEl("rect", { x: String(Math.round(lx - lblW / 2)), y: String(chosenY - 9), width: String(lblW), height: String(lblH), rx: "3", class: "svg-edge-lbl-bg" }));
          eg.appendChild(mkSvgEl("text", { x: String(Math.round(lx)), y: String(chosenY + 4), "text-anchor": "middle", class: "svg-edge-lbl-txt" }, lt));
        }
        edgeLayer.appendChild(eg);
      });

      svg.appendChild(boxLayer);
      svg.appendChild(edgeLayer);
      svg.appendChild(nodeLayer);
      window.fdaiEnforceSvgEdgeBehindNode?.(svg);

      const totalH = Math.max(420, curY + 12);
      svg.setAttribute("viewBox", `0 0 ${SVG_W} ${totalH}`);
      svg.setAttribute("width", String(SVG_W));
      svg.setAttribute("height", String(totalH));
      svg.setAttribute("data-orig-vbw", String(SVG_W));
      svg.setAttribute("data-orig-vbh", String(totalH));
      svg.style.width = `${SVG_W}px`;
      svg.style.minWidth = `${SVG_W}px`;
      svg.style.height = `${totalH}px`;
      svg.style.maxWidth = "none";
      svg.style.maxHeight = "none";
      applyArchEdgeFilters();
    }

    // Delegated click & keyboard handlers for dynamic Architecture SVG, tree, neighbor chips & edge filters
    (function bindArchitectureDynamicEvents() {
      const panel = document.querySelector('.panel-view[data-panel-id="architecture"]');
      if (!panel) return;
      const gwb = panel.querySelector("[data-graph-wb]");
      const svg = document.getElementById("archDynamicSvg");
      const scrollInner = document.getElementById("archSvgScrollInner");
      const tree = document.getElementById("archGraphTree");

      scrollInner?.addEventListener("pointerdown", (e) => {
        if (e.target === scrollInner && (e.offsetX >= scrollInner.clientWidth || e.offsetY >= scrollInner.clientHeight)) {
          e.stopPropagation();
        }
      });

      const handleNodePick = (targetEl) => {
        const nid = targetEl?.getAttribute("data-gnode-id");
        if (!nid || !archNodesById.has(nid)) return;
        selectArchNode(nid, { updateUrl: true, openInspector: true, triggerEl: targetEl });
      };

      svg?.addEventListener("click", (e) => {
        if (!(e.target instanceof Element)) return;
        const g = e.target.closest(".graph-node[data-gnode-id]");
        if (g) {
          handleNodePick(g);
        }
      });
      svg?.addEventListener("keydown", (e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        if (!(e.target instanceof Element)) return;
        const g = e.target.closest(".graph-node[data-gnode-id]");
        if (g) {
          e.preventDefault();
          handleNodePick(g, e);
        }
      });
      tree?.addEventListener("click", (e) => {
        if (!(e.target instanceof Element)) return;
        const btn = e.target.closest(".tree-node-btn[data-gnode-id]");
        if (btn) handleNodePick(btn, e);
      });
      gwb?.addEventListener("fdai:graph-node-select", (e) => {
        const nid = e?.detail?.id;
        if (nid && archNodesById.has(nid)) {
          selectArchNode(nid, { updateUrl: true });
        }
      });
      document.addEventListener("fdai:graph-node-select", (e) => {
        const nid = e?.detail?.id;
        if (nid && archNodesById.has(nid) && activeGovernancePanelId() === "architecture") {
          selectArchNode(nid, { updateUrl: true });
        }
      });
      document.getElementById("archInspEdges")?.addEventListener("click", (e) => {
        if (!(e.target instanceof Element)) return;
        const jumpBtn = e.target.closest("[data-arch-jump-node]");
        if (!jumpBtn) return;
        const nid = jumpBtn.getAttribute("data-arch-jump-node");
        if (nid && archNodesById.has(nid)) {
          selectArchNode(nid, { updateUrl: true });
        }
      });
      const ALL_ARCH_LAYERS = ["traffic", "pe", "peering", "security"];
      const layerLabels = Array.from(panel.querySelectorAll('#archLayerFilterPopover [role="menuitemcheckbox"]'));
      panel.querySelectorAll("[data-svg-edge-filter]").forEach((cb) => {
        cb.addEventListener("change", () => {
          const kind = cb.getAttribute("data-svg-edge-filter") || "";
          if (cb.checked) archActiveEdgeFilters.add(kind);
          else archActiveEdgeFilters.delete(kind);
          cb.closest('[role="menuitemcheckbox"]')?.setAttribute("aria-checked", String(cb.checked));
          applyArchEdgeFilters();
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "architecture") {
            const activeList = ALL_ARCH_LAYERS.filter((k) => archActiveEdgeFilters.has(k));
            const isDefaultAll = activeList.length === ALL_ARCH_LAYERS.length;
            window.FdaiUrlState.set({ layers: isDefaultAll ? null : (activeList.length ? activeList.join(",") : "none") });
            govPushActivity({ domain: "governance", panel: "architecture", action: "toggle_layer", layer: kind, active_layers: activeList });
          }
        });
      });
      layerLabels.forEach((lbl, idx) => {
        lbl.addEventListener("keydown", (ev) => {
          if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
            ev.preventDefault();
            const next = layerLabels[(idx + (ev.key === "ArrowDown" ? 1 : -1) + layerLabels.length) % layerLabels.length];
            next?.focus();
          } else if (ev.key === " " || ev.key === "Enter") {
            if (ev.target === lbl) {
              ev.preventDefault();
              const cb = lbl.querySelector("input[type='checkbox']");
              if (cb) {
                cb.checked = !cb.checked;
                cb.dispatchEvent(new Event("change", { bubbles: true }));
              }
            }
          } else if (ev.key === "Escape") {
            const det = document.getElementById("archLayerFilterPopover");
            if (det) {
              det.open = false;
              det.querySelector("summary")?.focus();
            }
          }
        });
      });
      document.getElementById("archCopyMdBtn")?.addEventListener("click", (ev) => {
        const activeList = ALL_ARCH_LAYERS.filter((k) => archActiveEdgeFilters.has(k));
        const p = archLastPayload || {};
        const lines = [
          `## 시스템 구성도 요소 요약 (스코프: ${archCurrentScope || "all"})`,
          `- 활성 레이어: ${activeList.length ? activeList.join(", ") : "없음"}`,
          `- 표시 노드: ${archCurrentNodes.length}개 · 전체 관측 리소스: ${p.total_resources ?? "미측정"} · 링크: ${p.total_links ?? "미측정"}`,
          ...archCurrentNodes.slice(0, 40).map((n) => `- \`${n.display_name || n.name || shortRefName(n.id)}\` · ${hResourceType(n.resource_type || "Resource")} (${n.location || "global"})`)
        ];
        govCopyMarkdownSafe(lines.join("\n"), "시스템 구성도 마크다운 요약", ev.currentTarget);
      });
      document.getElementById("archChecklistBtn")?.addEventListener("click", (ev) => {
        const selNode = selectedArchNodeId ? archNodesById.get(selectedArchNodeId) : (archCurrentNodes[0] || null);
        const nm = selNode ? (selNode.display_name || selNode.name || shortRefName(selNode.id)) : "구성도 노드";
        govAddChecklistItem(
          `[구성도 경고 노드 점검] ${nm} · 스코프 ${archCurrentScope || "all"}`,
          { node_id: selNode?.id || "", scope: archCurrentScope || "all", resource_type: selNode?.resource_type || "" },
          ev.currentTarget
        );
      });
      document.getElementById("archCopySummaryJsonBtn")?.addEventListener("click", (ev) => {
        const p = archLastPayload || {};
        const selNode = selectedArchNodeId ? archNodesById.get(selectedArchNodeId) : null;
        govCopyJsonSafe({
          scope: archCurrentScope || "all",
          active_layers: ALL_ARCH_LAYERS.filter((k) => archActiveEdgeFilters.has(k)),
          total_resources: p.total_resources ?? archCurrentNodes.length,
          total_links: p.total_links ?? null,
          resource_group_count: p.resource_group_count ?? null,
          visible_nodes: archCurrentNodes.length,
          selected_node: selNode ? { id: selNode.id, name: selNode.display_name || selNode.name, resource_type: selNode.resource_type, location: selNode.location } : null
        }, "시스템 구성도 요약 JSON", ev.currentTarget);
      });
      const archSearchInp = document.getElementById("archResSearch");
      const archCountEl = document.getElementById("archResSearchCount");
      if (archSearchInp) {
        archSearchInp.dataset.searchWired = "1";
        let archTreeTimer = 0;

        const matchArchAcItems = (rawQ) => {
          const q = String(rawQ || "").trim();
          const normQ = (q && typeof window.fdaiNormalizeResourceSearchQuery === "function")
            ? window.fdaiNormalizeResourceSearchQuery(q).toLowerCase()
            : q.toLowerCase();
          const qLow = q.toLowerCase();
          const all = Array.isArray(archCurrentNodes) ? archCurrentNodes : [];
          const toks = normQ ? normQ.split(/\s+/).filter(Boolean) : [];
          const hits = !qLow
            ? all.slice(0, 16)
            : all.filter((n) => {
                const blob = `${n.display_name || ""} ${n.name || ""} ${n.resource_type || ""} ${hResourceType(n.resource_type || "Resource")} ${n.resource_group || ""} ${n.location || ""} ${n.id || ""}`.toLowerCase();
                return blob.includes(qLow) || (toks.length > 0 && toks.every((t) => blob.includes(t)));
              }).slice(0, 20);
          const items = hits.map((n) => {
            const nm = String(n.display_name || n.name || shortRefName(n.id));
            const rt = String(n.resource_type || "Resource");
            return {
              id: String(n.id || nm),
              name: nm,
              rawType: rt,
              typeLabel: hResourceType(rt),
              resourceGroup: String(n.resource_group || ""),
              subHint: String(n.location || "global"),
              icon: typeof window.fdaiResolveAzureIcon === "function"
                ? window.fdaiResolveAzureIcon(rt, nm)
                : safeAssetPath(iconForResourceType(rt))
            };
          });
          return {
            heading: q ? `구성도 리소스 검색 (${items.length}건)` : `구성도 리소스 (${items.length}건)`,
            items,
            notMeasured: false,
            // The drawing holds a part of the resources. The others come from the whole inventory.
            needsRemote: Boolean(q) && archCurrentNodes.length < Number(archLastPayload?.total_resources || 0)
          };
        };
        const searchAllResources = async (rawQ, opts) => {
          const drawn = matchArchAcItems(rawQ);
          if (!drawn.needsRemote || typeof window.fdaiFetchAutocompleteResources !== "function") return drawn;
          const all = await window.fdaiFetchAutocompleteResources(rawQ, { limit: 20, signal: opts?.signal });
          const known = new Set(drawn.items.map((i) => i.id));
          const more = (Array.isArray(all?.items) ? all.items : []).filter((i) => /^scope-/.test(String(i.id || "")) && !known.has(i.id));
          return { ...drawn, items: [...drawn.items, ...more], heading: `리소스 검색 (${drawn.items.length + more.length}건)`, needsRemote: false };
        };

        const mountArchResAc = () => {
          if (archSearchInp.dataset.csAcMountKind === "custom" || typeof window.fdaiMountResourceAutocomplete !== "function") return false;
          window.fdaiMountResourceAutocomplete({
            input: archSearchInp,
            emptyText: "일치하는 리소스가 없습니다.",
            fetchSync: (rawQ) => matchArchAcItems(rawQ),
            fetchItems: searchAllResources,
            onSelect: (it) => {
              if (!it || !it.id) return;
              const nm = String(it.name || shortRefName(it.id));
              archSearchInp.value = nm;
              renderArchitectureTree(archCurrentNodes, archLastContainers, nm);
              if (archNodesById.has(it.id)) {
                selectArchNode(it.id, { updateUrl: true, openInspector: true, scrollCanvas: true, highlightFocus: true });
              } else {
                selSetItem(it.id);
                void applyDeepLinkSelection("architecture", it.id, { userGesture: true });
              }
              if (archCountEl) {
                archCountEl.hidden = false;
                archCountEl.textContent = `포커스: ${nm}`;
              }
            },
            onClear: () => {
              renderArchitectureTree(archCurrentNodes, archLastContainers, "");
              if (archCountEl) archCountEl.hidden = true;
            }
          });
          return true;
        };

        archSearchInp.addEventListener("input", () => {
          const q = archSearchInp.value || "";
          window.clearTimeout(archTreeTimer);
          archTreeTimer = window.setTimeout(() => {
            renderArchitectureTree(archCurrentNodes, archLastContainers, q);
          }, 60);
        });

        if (!mountArchResAc()) {
          document.addEventListener("DOMContentLoaded", () => mountArchResAc(), { once: true });
          window.addEventListener("fdai:panelchange", () => mountArchResAc());
          archSearchInp.addEventListener("focus", () => {
            if (mountArchResAc()) archSearchInp.dispatchEvent(new Event("focus"));
          }, { once: true });
        }
      }
    })();

    let lastArchSignature = "";

