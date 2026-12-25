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
            const hint = n.lod === 1 ? "클릭 시 L2 유형으로 확대" : (n.lod === 2 ? "클릭 시 L3 개별 리소스로 확대" : "클릭 시 상·하류 계통 추적");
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
        if (targetBadge) setBadgeEl(targetBadge, "live", `계통 표시 ${totRes.toLocaleString("ko-KR")}개${capHint} · Ctrl+스크롤 확대`, true);
      }

      if (!preserveView || !document.querySelector("#linInstanceList details.lin-acc-group")) {
        renderLineageAccordionExplorer("");
      }
      wireLineageWebglInteractions();
      scheduleLineageRender();
    }

    function loadSampleLineageWebgl() {
      applyLineageGraphPayload({
        types: ["원천 수집기", "인벤토리 스냅샷", "개념 도메인", "AKS 쿠버네티스 클러스터", "네트워크 보안 그룹 (NSG)", "운영 이력 · 제어"],
        edge_kinds: ["관측 수집", "도메인 분류", "유형 세분화", "인스턴스 소속", "운영 이력 · 제어 계통"],
        concept_domain_count: 2,
        metrics: { total_resources: 42, total_nodes: 10, total_edges: 9 },
        nodes: [
          [0, "src:sample", "샘플 인벤토리 수집기", 0, 0, 120, 0.08, 0.50, "", 1, -1],
          [1, "snap:sample", "샘플 스냅샷 (활성)", 1, 1, 42, 0.25, 0.50, "", 1, -1],
          [2, "domain:compute", "컴퓨팅 · 컨테이너", 2, 2, 24, 0.48, 0.34, "", 1, 1],
          [3, "domain:network", "네트워크 · 경계 보안", 2, 2, 18, 0.48, 0.66, "", 1, 1],
          [4, "type:aks", "AKS 쿠버네티스 클러스터", 3, 2, 24, 0.60, 0.34, "", 2, 2],
          [5, "type:nsg", "네트워크 보안 그룹 (NSG)", 4, 2, 18, 0.60, 0.66, "", 2, 3],
          [6, "res:aks-01", "prod-aks-01 (샘플)", 3, 3, 1, 0.72, 0.30, "rg-prod", 3, 4],
          [7, "res:nsg-01", "nsg-edge-01 (샘플)", 4, 3, 1, 0.72, 0.66, "rg-prod", 3, 5],
          [8, "audit:ctrl", "자율 제어 · 정책 판정", 5, 4, 64, 0.88, 0.50, "", 1, -1]
        ],
        edges: [
          [0, 1, 0, 1, 120],
          [1, 2, 1, 1, 24],
          [1, 3, 1, 1, 18],
          [2, 4, 2, 2, 24],
          [3, 5, 2, 2, 18],
          [4, 6, 3, 3, 1],
          [5, 7, 3, 3, 1],
          [2, 8, 4, 1, 64],
          [3, 8, 4, 1, 64]
        ]
      });
    }

    async function loadLiveLineageGraph(mode, force) {
      if (!isGovernanceLiveMode()) {
        loadSampleLineageWebgl();
        return;
      }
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
      if (!isGovernanceLiveMode() || seq !== linGraphState.reqSeq) return;
      if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured" || !res.data.data) {
        if (badge && !linGraphState.nodes.length) setBadgeEl(badge, "sec", "미측정 · 계통 API 연결 대기", true);
        return;
      }
      linGraphState.cache.set(normMode, res.data.data);
      applyLineageGraphPayload(res.data.data, { preserveView: linGraphState.nodes.length > 0 });
    }
    function hydrateLiveScope(payload) {
      if (!isGovernanceLiveMode() || !payload) return;
      const monEntries = Array.isArray(payload.monitoring?.entries) ? payload.monitoring.entries : [];
      const actEntries = Array.isArray(payload.action?.entries) ? payload.action.entries : [];
      const obsRgs = Array.isArray(payload.observed_resource_groups) ? payload.observed_resource_groups : [];
      const obsScopes = Array.isArray(payload.observed_scopes) ? payload.observed_scopes : [];
      const primarySub = monEntries[0]?.subscription || obsScopes[0]?.scope || "";
      const primaryRg = obsRgs[0]?.resource_group || "";
      const subCount = monEntries.length || obsScopes.length;

      const topRgTxt = obsRgs.slice(0, 3)
        .map((r) => `${r.resource_group || "-"}${typeof r.resource_count === "number" ? ` (${r.resource_count})` : ""}`)
        .join(" · ") || "없음";
      const totalRgRes = obsRgs.reduce((acc, r) => acc + Number(r.resource_count || 0), 0);
      const shortSub = (raw) => window.fdaiV1Humanize?.shortSubscription?.(raw) || raw;
      const subNames = monEntries.map((m) => shortSub(m.subscription || m.address || "")).filter(Boolean).join(" · ") || "없음";
      const scopeUpdatedTxt = payload.updated_at ? hTimestamp(payload.updated_at) : "";
      const scopeTech = [
        ...monEntries.map((m, i) => `구독 ID ${i + 1}|${m.subscription || m.address || "-"}`),
        ...obsScopes.map((s, i) => `관측 범위 ID ${i + 1}|${s.scope}`)
      ].join(";");
      const actTargetsTxt = actEntries.length > 0
        ? actEntries.slice(0, 3).map((a) => a.resource_group || shortSub(a.subscription || a.address || "") || "이름 없음").join(" · ")
        : "없음";
      const scopeFacts = (list) => list.filter(([, v]) => v).map(([k, v]) => `${k}|${v}`).join(";");

      setPanelStatPillMeta(
        "scope", 0,
        `${subCount}개`,
        "관리 대상 범위",
        scopeFacts([["등록된 구독", subNames], ["관측하는 리소스 그룹", `${obsRgs.length}개`], ["변경할 수 있는 범위", actEntries.length ? `${actEntries.length}개` : "없음"], ["마지막 갱신", scopeUpdatedTxt]]),
        `구독 ${subCount}개를 등록해 관측하고 있습니다. 등록하지 않은 구독은 관측하거나 변경하지 않습니다.`,
        scopeTech,
        { href: "/governance/architecture", hrefLabel: "시스템 구성도 보기", badge: subCount > 0 ? "관측 중" : "등록 없음", tone: subCount > 0 ? "live" : "neutral" }
      );
      setPanelStatPillMeta(
        "scope", 1,
        `${obsRgs.length}개`,
        "관리 대상 범위",
        scopeFacts([["관측하는 리소스", totalRgRes > 0 ? `${totalRgRes.toLocaleString("ko-KR")}개` : ""], ["리소스가 많은 그룹", topRgTxt], ["권한", "읽기만 가능"], ["마지막 갱신", scopeUpdatedTxt]]),
        `리소스 그룹 ${obsRgs.length}개를 읽기 전용으로 관측하고 있습니다. 관측 권한만으로는 리소스를 바꿀 수 없습니다.`,
        null,
        { href: "/governance/ontology", hrefLabel: "리소스 관계 보기", badge: "읽기 전용", tone: "live" }
      );
      setPanelStatPillMeta(
        "scope", 2,
        `${actEntries.length}개`,
        "관리 대상 범위",
        scopeFacts([["변경할 수 있는 범위", actTargetsTxt], ["등록된 구독", `${subCount}개`], ["변경하려면", actEntries.length ? "사전 점검과 담당자 승인" : "범위 등록과 담당자 승인"]]),
        actEntries.length > 0
          ? `변경할 수 있는 범위가 ${actEntries.length}개 등록되어 있습니다. 사전 점검과 담당자 승인을 마쳐야 실행됩니다.`
          : "변경할 수 있는 범위가 없어 모든 구독을 조회만 합니다. 변경이 필요하면 오른쪽에서 범위 초안을 만들어 승인을 받으세요.",
        null,
        { href: "/operations/hil-queue", hrefLabel: "승인 대기열 보기", badge: actEntries.length > 0 ? "승인 필요" : "조회 전용", tone: actEntries.length > 0 ? "human" : "live" }
      );
      setPanelStatPillMeta(
        "scope", 3,
        "미측정",
        "관리 대상 범위",
        "범위를 벗어난 시도|미측정;허용 범위 밖 변경|실행 전에 차단",
        "범위를 벗어난 시도는 아직 세지 않습니다. 허용 범위 밖의 변경 요청은 실행하기 전에 막습니다.",
        null,
        { href: "/governance/change-policies", hrefLabel: "변경 승인 정책 보기", badge: "미측정", tone: "neutral" }
      );
      const renderScopeSelected = (rg) => {
        const aside = document.getElementById("scopeEffectiveSummaryCard")?.closest("aside");
        if (!aside) return;
        let card = document.getElementById("scopeSelectedCard");
        if (!card) {
          card = mkEl("div", { className: "insp-card", id: "scopeSelectedCard" });
          aside.prepend(card);
        }
        clearEl(card);
        card.hidden = !rg;
        if (!rg) return;
        const canAct = actEntries.length > 0;
        const envs = Array.isArray(rg.environments) ? rg.environments.filter(Boolean) : [];
        const top = mkEl("div", { className: "insp-title gov-res-cell", style: "text-transform:none" });
        top.appendChild(mkEl("img", { src: "/azure-icons/resource-groups.svg", width: "16", height: "16", alt: "" }));
        top.appendChild(mkEl("span", null, rg.resource_group || "-"));
        card.appendChild(top);
        card.appendChild(mkGovSummaryCard(govScopeSummaryKo({ count: rg.resource_count, canAct })));
        [
          ["환경", envs.length ? envs.join(", ") : "환경 태그 없음"],
          ["관측", "허용 (읽기)"],
          ["변경", canAct ? "승인 후 가능" : "허용 안 됨"]
        ].forEach(([k, v]) => {
          const row = mkEl("div", { className: "insp-kv" });
          row.appendChild(mkEl("span", null, k));
          row.appendChild(mkEl("strong", null, v));
          card.appendChild(row);
        });
        const link = mkEl("a", { className: "insp-action-item", href: `/overview/resources?q=${encodeURIComponent(rg.resource_group || "")}`, "data-action-surface": "navigate" });
        link.appendChild(mkEl("span", null, "이 그룹의 리소스 보기"));
        card.appendChild(link);
      };
      const sideMon = document.getElementById("scopeSideMonSummary");
      if (sideMon) sideMon.textContent = `구독 ${subCount}개 · 리소스 그룹 ${obsRgs.length}개`;
      const sideAct = document.getElementById("scopeSideActSummary");
      if (sideAct) sideAct.textContent = actEntries.length > 0 ? `${actEntries.length}개 (승인 필요)` : "없음 (조회 전용)";
      const scopeBadge = document.getElementById("scopePolicyBadge");
      if (scopeBadge) {
        clearEl(scopeBadge);
        scopeBadge.className = "cs-status-inline";
        scopeBadge.appendChild(mkStatusInline("live", actEntries.length > 0 ? `관측 ${obsRgs.length} · 조건부 조치 ${actEntries.length}` : "조회 전용 경계 정상"));
      }
      const unobsBadge = document.getElementById("scopeUnobservedBadge");
      if (unobsBadge) {
        clearEl(unobsBadge);
        unobsBadge.className = "cs-status-inline";
        const obsRgSet = new Set(obsRgs.map((r) => String(r?.resource_group || "").toLowerCase()).filter(Boolean));
        const unobsEntries = [...monEntries, ...actEntries].filter((e) => {
          const rg = String(e?.resource_group || "").toLowerCase();
          return rg && !obsRgSet.has(rg);
        });
        const unobsCount = typeof payload.unobserved_count === "number" ? payload.unobserved_count : unobsEntries.length;
        if (!obsRgs.length && !subCount) {
          unobsBadge.appendChild(mkStatusInline("neutral", "미관측 경계 · 미측정"));
        } else if (unobsCount > 0) {
          unobsBadge.appendChild(mkStatusInline("sre", `미관측 범위 ${unobsCount}건 · 수집 대기`));
        } else {
          unobsBadge.appendChild(mkStatusInline("live", "미관측 범위 없음 · 관측 검증됨"));
        }
      }

      const scopeList = [
        ...monEntries.map((e) => e.subscription || e.address),
        ...obsScopes.map((s) => s.scope)
      ].filter(Boolean);
      const subSel = document.getElementById("scopeDraftSub");
      if (scopeList.length) {
        updateHeaderSubFilterFromScopes(scopeList);
        if (subSel) {
          const uniq = [...new Set(monEntries.length ? monEntries.map((e) => e.subscription || e.address).filter(Boolean) : scopeList)];
          clearEl(subSel);
          uniq.forEach((s) => {
            const label = window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function"
              ? window.fdaiV1Humanize.shortSubscription(s)
              : s;
            subSel.appendChild(mkEl("option", { value: s, title: s }, label));
          });
          subSel.setAttribute("data-ut-title", "전체 구독 ID");
          subSel.setAttribute("data-ut-tip", uniq.join(", "));
        }
      } else if (subSel) {
        clearEl(subSel);
        subSel.appendChild(mkEl("option", { value: "" }, "등록된 구독 없음"));
      }
      const rgInp = document.getElementById("scopeDraftRg");
      if (rgInp) rgInp.value = primaryRg;
      if (scopeEntries.some((e) => e.subscription === "prod-core-kr")) {
        scopeEntries.length = 0;
        renderScopeJson();
      }

      const panel = document.querySelector('.panel-view[data-panel-id="scope"]');
      window.__govScopeLastPayload = payload;
      const tbody = panel?.querySelector("table.cs-table tbody");
      if (tbody) {
        const renderScopeRows = () => {
          const qVal = (document.getElementById("govScopeSearch")?.value || "").trim().toLowerCase();
          const actFilter = document.getElementById("govScopeActionFilter")?.value || "all";
          const unobsChip = document.getElementById("scopeUnobservedChip");
          const unobsOnly = Boolean(unobsChip && unobsChip.getAttribute("aria-pressed") === "true");
          clearEl(tbody);
          const chips = [];
          if (qVal) chips.push({ label: `검색: ${qVal}`, onRemove: () => { const i = document.getElementById("govScopeSearch"); if (i) i.value = ""; renderScopeRows(); } });
          if (actFilter !== "all") chips.push({ label: `조치 축: ${actFilter === "included" ? "포함" : "제외"}`, onRemove: () => { const s = document.getElementById("govScopeActionFilter"); if (s) s.value = "all"; renderScopeRows(); } });
          if (unobsOnly) chips.push({ label: "미관측 · 조회전용만", onRemove: () => { if (unobsChip) { unobsChip.setAttribute("aria-pressed", "false"); unobsChip.classList.remove("is-active"); } if (window.FdaiUrlState && activeGovernancePanelId() === "scope") window.FdaiUrlState.set({ unobserved: null }); renderScopeRows(); } });
          renderActiveFilterBar("scopeActiveFilters", chips, () => {
            const i = document.getElementById("govScopeSearch"); if (i) i.value = "";
            const s = document.getElementById("govScopeActionFilter"); if (s) s.value = "all";
            if (unobsChip) { unobsChip.setAttribute("aria-pressed", "false"); unobsChip.classList.remove("is-active"); }
            if (window.FdaiUrlState && activeGovernancePanelId() === "scope") window.FdaiUrlState.set({ q: null, scope_action: null, unobserved: null });
            renderScopeRows();
          });
          const hasActionAllowed = actEntries.length > 0;
          const filteredRgs = obsRgs.filter((rg) => {
            const rgName = String(rg.resource_group || "");
            if (qVal && !`${rgName} ${primarySub}`.toLowerCase().includes(qVal)) return false;
            if (actFilter === "included" && !hasActionAllowed) return false;
            if (actFilter === "excluded" && hasActionAllowed) return false;
            if (unobsOnly && hasActionAllowed && Number(rg.resource_count || 0) > 0) return false;
            return true;
          });
          const scopeFilterSig = `${qVal}|${actFilter}|${unobsOnly}`;
          if (window.__govScopeLastSig !== scopeFilterSig) {
            window.__govScopeLastSig = scopeFilterSig;
            window.__govScopePage = 1;
          }
          const scopePageSize = Number(window.__govScopePageSize || 25);
          const scopeAllBtn = document.getElementById("scopeToggleAllBtn");
          if (scopeAllBtn) scopeAllBtn.hidden = filteredRgs.length <= 25 && scopeAllBtn.getAttribute("aria-expanded") !== "true";
          const scopeTotalPages = Math.max(1, Math.ceil(filteredRgs.length / scopePageSize));
          const scopePage = Math.max(1, Math.min(scopeTotalPages, Number(window.__govScopePage || 1)));
          window.__govScopePage = scopePage;
          const scopePager = document.getElementById("scopeTablePager");
          const scopeLiveEl = document.getElementById("scopeFilterLiveStatus");
          if (scopeLiveEl) {
            if (qVal || actFilter !== "all" || unobsOnly) {
              scopeLiveEl.hidden = false;
              scopeLiveEl.textContent = `필터 결과: ${filteredRgs.length} / 전체 ${obsRgs.length}개 리소스 그룹 표시`;
            } else {
              scopeLiveEl.hidden = true;
              scopeLiveEl.textContent = "";
            }
          }
          if (filteredRgs.length > 0) {
            const scopeStart = (scopePage - 1) * scopePageSize;
            const scopeSlice = filteredRgs.slice(scopeStart, scopeStart + scopePageSize);
            const frag = document.createDocumentFragment();
            scopeSlice.forEach((rg) => {
              const rgName = rg.resource_group || "-";
              const scopeKey = `scope:${rgName}`;
              const tr = mkEl("tr", {
                className: "gov-rule-row",
                tabindex: "0",
                "data-scope-item": scopeKey
              });
              const td1 = mkEl("td", { className: "cell-strong" });
              const wrap = mkEl("span", { className: "gov-res-cell" });
              wrap.appendChild(mkEl("img", { src: "/azure-icons/resource-groups.svg", width: "16", height: "16", alt: "" }));
              const rgSpan = mkEl("span");
              govHighlightInto(rgSpan, `${rgName}`, qVal);
              wrap.appendChild(rgSpan);
              if (typeof mkGovCopyChip === "function" && rgName && rgName !== "-") {
                wrap.appendChild(mkGovCopyChip(rgName, "복사"));
              }
              if (typeof mkGovRelTime === "function" && (rg.updated_at || rg.last_observed_at)) {
                wrap.appendChild(mkGovRelTime(rg.updated_at || rg.last_observed_at));
              }
              td1.appendChild(wrap);
              tr.appendChild(td1);
              const envNames = Array.isArray(rg.environments) ? rg.environments : [];
              tr.appendChild(mkEl(
                "td",
                { className: "cell-muted" },
                `${envNames.length ? envNames.join(", ") : (isGovEnglishLocale() ? "No environment tag" : "환경 태그 없음")} · ${isGovEnglishLocale() ? "resources" : "리소스"} ${Number(rg.resource_count || 0).toLocaleString("ko-KR")}`
              ));
              const td3 = mkEl("td");
              td3.appendChild(mkStatusInline("live", "허용"));
              tr.appendChild(td3);
              const td4 = mkEl("td");
              td4.appendChild(mkStatusInline(hasActionAllowed ? "human" : "neutral", hasActionAllowed ? "조건부 허용" : "차단"));
              tr.appendChild(td4);
              tr.appendChild(mkEl("td", { className: "cell-muted" }, "운영자 명시적 승인 필수"));
              const syncDraftFromRow = () => {
                tbody.querySelectorAll("tr").forEach((r) => r.classList.toggle("gov-scope-row-selected", r === tr));
                if (activeGovernancePanelId() === "scope") selSetItem(scopeKey);
                const rgInput = document.getElementById("scopeDraftRg");
                if (rgInput) rgInput.value = rgName;
                const builderAside = panel.querySelector("aside.wb-col-inspector");
                renderScopeSelected(rg);
                shimmerBorder(builderAside, 900);
                setScopeFeedback("선택한 리소스 그룹을 초안에 넣었습니다.", false);
              };
              govRowActionMap.set(tr, syncDraftFromRow);
              frag.appendChild(tr);
            });
            tbody.appendChild(frag);
            bindDelegatedTableRowClicks(tbody);
            if (scopePager && typeof window.fdaiRenderTablePager === "function") {
              window.fdaiRenderTablePager(scopePager, {
                total: filteredRgs.length,
                page: scopePage,
                pageSize: scopePageSize,
                pageSizes: [25, 50, 100],
                itemUnit: "개 리소스 그룹",
                sticky: true,
                hideWhenSinglePage: true,
                ariaLabel: "관리 범위 리소스 그룹 페이지 이동",
                scrollTarget: () => scopePager.previousElementSibling,
                onPageChange: (nextPage) => {
                  window.__govScopePage = nextPage;
                  renderScopeRows();
                },
                onPageSizeChange: (nextSize) => {
                  window.__govScopePageSize = nextSize;
                  window.__govScopePage = 1;
                  renderScopeRows();
                }
              });
            }
          } else if (obsRgs.length > 0) {
            if (scopePager) scopePager.hidden = true;
            const tr = mkEl("tr");
            tr.appendChild(mkFilterEmptyTd(5, "검색 · 필터 조건에 일치하는 리소스 그룹이 없습니다.", () => {
              const i = document.getElementById("govScopeSearch"); if (i) i.value = "";
              const s = document.getElementById("govScopeActionFilter"); if (s) s.value = "all";
              renderScopeRows();
            }, "필터 초기화"));
            tbody.appendChild(tr);
          } else if (monEntries.length > 0) {
          const frag = document.createDocumentFragment();
          monEntries.forEach((m) => {
            const addr = m.subscription || m.address || "-";
            const tr = mkEl("tr", {
              className: "gov-rule-row",
              tabindex: "0",
              "data-scope-item": `scope:${addr}`,
              "data-drawer-title": `구독 관리 범위 · ${shortSub(addr)}`,
              "data-drawer-meta": `${hMode(m.level || "subscription")} · ${hMode(m.state || "included")}`,
              "data-drawer-facts": `관측|${hMode(m.state || "included")};변경|${actEntries.length > 0 ? "승인 후 가능" : "허용 안 됨"}`,
              "data-drawer-body": actEntries.length > 0 ? "이 구독을 관측합니다. 승인을 받은 조치만 리소스를 바꿀 수 있습니다." : "이 구독을 관측만 합니다. 변경은 허용되지 않습니다.",
              "data-drawer-tech": `구독 식별자|${addr};원본 상태|${m.state || "included"}`
            });
            tr.appendChild(mkEl("td", { className: "cell-strong" }, addr));
            tr.appendChild(mkEl("td", { className: "cell-muted" }, hMode(m.level || "subscription")));
            const td3 = mkEl("td");
            td3.appendChild(mkEl("span", { className: "cs-badge tone-live" }, hMode(m.state || "included")));
            tr.appendChild(td3);
            const td4 = mkEl("td");
            td4.appendChild(mkEl("span", { className: "cs-badge tone-sec" }, actEntries.length > 0 ? "조건부 포함" : "제외 (조회 전용)"));
            tr.appendChild(td4);
            tr.appendChild(mkEl("td", { className: "cell-muted" }, "운영자 명시적 승인 필수"));
            frag.appendChild(tr);
          });
          tbody.appendChild(frag);
        } else {
          const tr = mkEl("tr");
          tr.appendChild(mkEl("td", { colspan: "5", style: "text-align:center;color:var(--cs-text-soft);padding:16px" }, "수집된 관리 대상 범위가 없습니다."));
          tbody.appendChild(tr);
        }
        };
        if (panel && !panel.dataset.scopeFiltersWired) {
          panel.dataset.scopeFiltersWired = "1";
          document.getElementById("govScopeSearch")?.addEventListener("input", govDebounce(() => {
            window.__govScopeLimit = 12;
            const qv = (document.getElementById("govScopeSearch")?.value || "").trim();
            if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "scope") {
              window.FdaiUrlState.set({ q: qv || null });
            }
            window.__govRenderScopeRows?.();
          }, 220));
          document.getElementById("govScopeActionFilter")?.addEventListener("change", () => {
            window.__govScopeLimit = 12;
            const v = document.getElementById("govScopeActionFilter")?.value || "all";
            if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "scope") {
              window.FdaiUrlState.set({ scope_action: v === "all" ? null : v });
            }
            window.__govRenderScopeRows?.();
          });
          document.getElementById("scopeUnobservedChip")?.addEventListener("click", (ev) => {
            const btn = ev.currentTarget;
            if (!(btn instanceof Element)) return;
            const next = btn.getAttribute("aria-pressed") !== "true";
            btn.setAttribute("aria-pressed", String(next));
            btn.classList.toggle("is-active", next);
            window.__govScopeLimit = 12;
            if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "scope") {
              window.FdaiUrlState.set({ unobserved: next ? "1" : null }, { push: true });
            }
            window.__govRenderScopeRows?.();
          });
          document.getElementById("scopeToggleAllBtn")?.addEventListener("click", (ev) => {
            const btn = ev.currentTarget;
            if (!(btn instanceof Element)) return;
            const expanded = btn.getAttribute("aria-expanded") !== "true";
            btn.setAttribute("aria-expanded", String(expanded));
            btn.textContent = expanded ? "전체 접기" : "전체 펼치기";
            window.__govScopePageSize = expanded ? 500 : 25;
            window.__govScopePage = 1;
            window.__govRenderScopeRows?.();
            govPushActivity({ domain: "governance", panel: "scope", action: expanded ? "expand_all" : "collapse_all" });
          });
          document.getElementById("scopeChecklistBtn")?.addEventListener("click", (ev) => {
            const unobsTxt = document.getElementById("scopeUnobservedBadge")?.textContent || "미관측 경계 확인";
            govAddChecklistItem(
              `[구독 온보딩 점검] ${unobsTxt} · 읽기/조치 경계 확인`,
              { unobserved_badge: unobsTxt },
              ev.currentTarget
            );
          });
          document.getElementById("scopeCopySummaryBtn")?.addEventListener("click", (ev) => {
            const p = window.__govScopeLastPayload || {};
            govCopyJsonSafe({
              subscriptions_count: (p.monitoring?.entries?.length || p.observed_scopes?.length || 0),
              observed_resource_groups: (Array.isArray(p.observed_resource_groups) ? p.observed_resource_groups.map((r) => ({ resource_group: r.resource_group, resource_count: r.resource_count })) : []),
              action_allowed_entries: (Array.isArray(p.action?.entries) ? p.action.entries.length : 0),
              unobserved_badge: document.getElementById("scopeUnobservedBadge")?.textContent || "",
              policy_badge: document.getElementById("scopePolicyBadge")?.textContent || ""
            }, "관측 범위 요약 JSON", ev.currentTarget);
          });
          document.getElementById("scopeExportJsonlBtn")?.addEventListener("click", (ev) => {
            const p = window.__govScopeLastPayload || {};
            const rgs = Array.isArray(p.observed_resource_groups) ? p.observed_resource_groups : [];
            const hasAct = Array.isArray(p.action?.entries) && p.action.entries.length > 0;
            const recs = rgs.map((rg) => ({
              resource_group: rg.resource_group || "",
              observed_resources: rg.resource_count ?? null,
              monitoring_allowed: true,
              action_allowed: hasAct
            }));
            govExportJsonlSafe(recs.length ? recs : [{ measurement_state: "not-measured", scope_entries: 0 }], "governance-scope.jsonl", ev.currentTarget);
          });
        }
        window.__govRenderScopeRows = renderScopeRows;
        renderScopeRows();
      }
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
      const linkedNames = [...new Set(connected.map((e) => {
        const other = archNodesById.get(e.source === node.id ? e.target : e.source);
        return other ? String(other.display_name || other.name || "") : "";
      }).filter(Boolean))];
      setGovInspectorTitle(archAside, dname);
      setGovInspectorSummary(archAside, govArchSummaryKo({ links: connected.length, names: linkedNames }));
      setField("[data-ginsp-type]", rtypeKo);
      setField("[data-ginsp-status]", loc);
      setField("[data-ginsp-lineage]", /^(?:scope-|[0-9a-f]{8}-)/i.test(rg) ? "-" : rg);
      setField("#archInspLinkCount", `${connected.length}건`);
      const archNoteCard = (inspScope.querySelector("[data-ginsp-note]") || panel.querySelector("[data-ginsp-note]"))?.closest(".insp-card");
      renderInspectorTechDetails(archNoteCard, [["원본 리소스 ID", node.id]], "archTechDetails");
      const archAskBtn = inspScope.querySelector("#archAskChatBtn") || document.getElementById("archAskChatBtn");
      if (archAskBtn) {
        if (archAskBtn.__archAskHandler) archAskBtn.removeEventListener("click", archAskBtn.__archAskHandler);
        archAskBtn.__archAskHandler = (ev) => {
          ev.stopPropagation();
          const prompt = `[거버넌스 · 시스템 구성도] '${dname}' (${rtypeKo}, 위치: ${loc}, 영역: ${rg}, 연결 ${connected.length}건)의 아키텍처 의존성과 잠재적 단일 장애점·보안 경계를 분석해 주세요.`;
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
        if (connected.length > 0) {
          const centerIsSub = typeof isSubscriptionCenter === "function" && isSubscriptionCenter(node);
          const prioritizedConnected = connected.slice().sort((a, b) => {
            const aOtherId = a.source === node.id ? a.target : a.source;
            const bOtherId = b.source === node.id ? b.target : b.source;
            const aOther = archNodesById.get(aOtherId);
            const bOther = archNodesById.get(bOtherId);
            const aRt = aOther ? (aOther.resource_type || aOther.object_type || "") : "";
            const bRt = bOther ? (bOther.resource_type || bOther.object_type || "") : "";
            const aP = typeof workloadHubPriority === "function" ? workloadHubPriority(aRt, node) : 2;
            const bP = typeof workloadHubPriority === "function" ? workloadHubPriority(bRt, node) : 2;
            if (aP !== bP) return aP - bP;
            const aL = typeof ontologyLinkPriority === "function" ? ontologyLinkPriority(a.link_type, centerIsSub) : 5;
            const bL = typeof ontologyLinkPriority === "function" ? ontologyLinkPriority(b.link_type, centerIsSub) : 5;
            if (aL !== bL) return aL - bL;
            const aNm = String(aOther?.display_name || aOther?.name || shortRefName(aOtherId)).toLowerCase();
            const bNm = String(bOther?.display_name || bOther?.name || shortRefName(bOtherId)).toLowerCase();
            return aNm.localeCompare(bNm);
          });
          prioritizedConnected.slice(0, 12).forEach((e) => {
            const isOut = e.source === node.id;
            const otherId = isOut ? e.target : e.source;
            const other = archNodesById.get(otherId);
            const otherName = other ? String(other.display_name || other.name) : shortRefName(otherId);
            const arrow = isOut ? "→" : "←";
            const li = mkEl("li", { className: "gov-timeline-item" });
            const btn = mkEl("button", { type: "button", className: "gov-chip-btn", "data-arch-jump-node": otherId, style: "width:100%;justify-content:space-between" });
            btn.appendChild(mkEl("span", null, `${arrow} ${otherName}`));
            btn.appendChild(mkEl("span", { className: "cell-muted" }, hLinkType(e.link_type)));
            li.appendChild(btn);
            edgeListEl.appendChild(li);
          });
        } else {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, "현재 표시 노드 간 직접 링크 없음"));
          li.appendChild(mkEl("span", { className: "cell-muted" }, "상단 스코프 변경 또는 온톨로지 인스턴스에서 전체 이웃을 탐색할 수 있습니다."));
          edgeListEl.appendChild(li);
        }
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
        tree.appendChild(mkEl("div", { className: "tree-group-lbl" }, "일치하는 실측 리소스가 없습니다"));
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
          emptyText: "일치하는 구성도 리소스가 없습니다.",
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
        svg.appendChild(mkSvgEl("text", { x: "590", y: "140", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, "선택된 스코프에 관측된 리소스가 없습니다."));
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
            ng.appendChild(mkSvgEl("text", { x: String(textX), y: String(ny + 42), "font-size": "12", fill: "var(--cs-text-soft)" }, truncateAsciiEllipsis(`${rtypeKo} · ${loc}`, maxCharsSub)));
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
            needsRemote: false
          };
        };

        const mountArchResAc = () => {
          if (archSearchInp.dataset.csAcMountKind === "custom" || typeof window.fdaiMountResourceAutocomplete !== "function") return false;
          window.fdaiMountResourceAutocomplete({
            input: archSearchInp,
            emptyText: "일치하는 구성도 리소스가 없습니다.",
            fetchSync: (rawQ) => matchArchAcItems(rawQ),
            fetchItems: async (rawQ) => matchArchAcItems(rawQ),
            onSelect: (it) => {
              if (!it || !it.id) return;
              const nm = String(it.name || shortRefName(it.id));
              archSearchInp.value = nm;
              renderArchitectureTree(archCurrentNodes, archLastContainers, nm);
              if (archNodesById.has(it.id)) {
                selectArchNode(it.id, { updateUrl: true, openInspector: true, scrollCanvas: true, highlightFocus: true });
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

    const SAMPLE_ARCHITECTURE_PAYLOAD = {
      active_scope: "all",
      total_resources: 2213,
      total_links: 6842,
      resource_group_count: 6,
      locations: [{ location: "koreacentral", count: 2213 }],
      active_snapshot: { id: "sample-snap-4812", status: "sample" },
      summary: { vnet_count: 2, subnet_count: 4, private_endpoint_count: 3, nsg_count: 4 },
      views: [{ id: "all", label: "전체 표본 스코프 (Sample · 3 구독)" }],
      containers: [
        { id: "vnet:prod-kr", kind: "vnet", name: "vnet-prod-kr", subtitle: "prod-core-kr · 10.24.0.0/16" },
        { id: "rg:orders", kind: "resource_group", name: "rg-orders-prod", subtitle: "prod-core-kr · koreacentral" },
        { id: "rg:sec", kind: "resource_group", name: "rg-sec-vault", subtitle: "sec-shared-hub · koreacentral" }
      ],
      nodes: [
        { id: "sample:gw", display_name: "prod-gw-kr", name: "prod-gw-kr", resource_type: "Application Gateway", location: "koreacentral", revision: 12, status: "running", container_id: "vnet:prod-kr", resource_group: "rg-edge-kr", subscription: "prod-core-kr" },
        { id: "sample:aks", display_name: "prod-aks-02", name: "prod-aks-02", resource_type: "Azure Kubernetes Service", location: "koreacentral", revision: 19, status: "running", container_id: "rg:orders", resource_group: "rg-orders-prod", subscription: "prod-core-kr" },
        { id: "sample:pg", display_name: "pg-orders-kr", name: "pg-orders-kr", resource_type: "PostgreSQL Flexible", location: "koreacentral", revision: 8, status: "warning", container_id: "rg:orders", resource_group: "rg-orders-prod", subscription: "prod-core-kr" },
        { id: "sample:redis", display_name: "kr-central-redis", name: "kr-central-redis", resource_type: "Azure Cache for Redis", location: "koreacentral", revision: 6, status: "running", container_id: "rg:orders", resource_group: "rg-orders-prod", subscription: "prod-core-kr" },
        { id: "sample:kv", display_name: "kv-prod-kr", name: "kv-prod-kr", resource_type: "Key Vault", location: "koreacentral", revision: 14, status: "warning", container_id: "rg:sec", resource_group: "rg-sec-vault", subscription: "sec-shared-hub" }
      ],
      edges: [
        { source: "sample:gw", target: "sample:aks", link_type: "traffic", category: "traffic" },
        { source: "sample:aks", target: "sample:pg", link_type: "private_endpoint", category: "pe" },
        { source: "sample:aks", target: "sample:redis", link_type: "caches", category: "traffic" },
        { source: "sample:aks", target: "sample:kv", link_type: "reads_secret", category: "security" }
      ]
    };

    let lastArchSignature = "";

