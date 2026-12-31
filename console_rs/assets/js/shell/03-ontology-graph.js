// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  function wirePageInteractions() {
    // Every domain template ships its own drawer markup; one name for the close control everywhere.
    document.querySelectorAll("#fdaiDrawerClose, #fdaiFloatDrawerClose").forEach((b) => b.setAttribute("aria-label", DETAIL_CLOSE_LABEL));
    document.querySelectorAll("[data-toggle-explorer]").forEach((b) => b.addEventListener("click", toggleExplorer));
    document.querySelectorAll("[data-jump-panel]").forEach((b) => {
      b.addEventListener("click", () => {
        const pid = b.getAttribute("data-jump-panel");
        if (pid) navigatePanel(pid, false);
      });
    });
    document.querySelectorAll("[data-hub-trigger]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const hub = btn.getAttribute("data-hub-trigger");
        if (hub) navigatePanel(hub, false);
      });
    });
    document.querySelectorAll("[data-panel-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const pid = btn.getAttribute("data-panel-tab");
        if (pid) navigatePanel(pid, false);
      });
    });
    // Chart modes, time window, pause, series filters, hover tips
    document.querySelectorAll("[data-chart-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const card = btn.closest(".chart-panel");
        const mode = btn.getAttribute("data-chart-mode");
        if (!card || !mode) return;
        card.querySelectorAll("[data-chart-mode]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        card.querySelectorAll("[data-chart-view]").forEach((box) => {
          box.hidden = box.getAttribute("data-chart-view") !== mode;
        });
      });
    });
    document.querySelectorAll("[data-chart-pause]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const paused = btn.getAttribute("aria-pressed") === "true";
        const next = !paused;
        btn.setAttribute("aria-pressed", String(next));
        btn.textContent = next ? "재개" : "일시정지";
        const badge = btn.closest(".chart-panel")?.querySelector("[data-stream-badge]");
        if (badge) {
          badge.className = `cs-badge ${next ? "tone-sre" : "tone-live"}`;
          badge.innerHTML = `<span class="cs-dot"></span>${next ? "일시정지" : "LIVE"}`;
        }
      });
    });
    document.querySelectorAll("[data-series-toggle]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const next = btn.getAttribute("aria-pressed") !== "true";
        btn.setAttribute("aria-pressed", String(next));
        const key = btn.getAttribute("data-series-toggle");
        const grp = btn.closest(".chart-panel")?.querySelector(`[data-series-group="${key}"]`);
        if (grp) grp.style.display = next ? "" : "none";
      });
    });
    document.querySelectorAll("[data-tip-text]").forEach((pt) => {
      const show = () => {
        const tip = pt.closest(".chart-box")?.querySelector("[data-chart-tip]");
        if (tip) tip.textContent = pt.getAttribute("data-tip-text") || "";
      };
      pt.addEventListener("mouseenter", show);
      pt.addEventListener("focus", show);
    });
    // Subscription filter + table search/clear/status + empty state
    document.querySelectorAll("[data-sub-filter]").forEach((sel) => {
      sel.addEventListener("change", () => {
        const val = sel.value;
        const badge = document.getElementById("chatCtxBadge");
        const baseCtx = currentPanelTitle === menuDomainLabel() ? currentPanelTitle : `${menuDomainLabel()} / ${currentPanelTitle}`;
        if (badge) badge.textContent = val === "all" ? baseCtx : `${baseCtx} · ${val}`;
      });
    });
    document.querySelectorAll("[data-table-search], [data-table-status]").forEach((ctrl) => {
      const applyFilter = () => {
        const tblId = ctrl.getAttribute("data-table-search") || ctrl.getAttribute("data-table-status");
        const tbl = document.getElementById(tblId);
        if (!tbl) return;
        const inp = document.querySelector(`[data-table-search="${tblId}"]`);
        const clr = document.querySelector(`[data-clear-search="${tblId}"]`);
        const q = (inp?.value || "").trim().toLowerCase();
        if (clr) clr.hidden = !q;
        const st = document.querySelector(`[data-table-status="${tblId}"]`)?.value || "all";
        let visible = 0;
        tbl.querySelectorAll("tbody tr:not(.empty-row)").forEach((tr) => {
          const ok = (!q || (tr.textContent || "").toLowerCase().includes(q))
            && (st === "all" || tr.getAttribute("data-row-tone") === st);
          tr.hidden = !ok;
          if (ok) visible += 1;
        });
        const emptyRow = tbl.querySelector(`[data-empty-row="${tblId}"]`);
        if (emptyRow) emptyRow.hidden = visible > 0;
      };
      ctrl.addEventListener("input", applyFilter);
      ctrl.addEventListener("change", applyFilter);
    });
    document.querySelectorAll("[data-clear-search]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const tblId = btn.getAttribute("data-clear-search");
        const inp = document.querySelector(`[data-table-search="${tblId}"]`);
        if (inp) { inp.value = ""; inp.dispatchEvent(new Event("input")); inp.focus(); }
      });
    });
    // Settings switches + dirty bar, hop depth, copy button
    document.querySelectorAll("[data-switch-toggle]").forEach((sw) => {
      sw.addEventListener("click", () => {
        const on = sw.getAttribute("aria-checked") === "true";
        sw.setAttribute("aria-checked", String(!on));
        const bar = sw.closest(".surface-card")?.querySelector("[data-dirty-bar]");
        if (bar) bar.hidden = false;
      });
    });
    document.querySelectorAll("[data-setting-control]").forEach((el) => {
      el.addEventListener("change", () => {
        const bar = el.closest(".surface-card")?.querySelector("[data-dirty-bar]");
        if (bar) bar.hidden = false;
      });
    });
    document.querySelectorAll("[data-dirty-reset], [data-dirty-save]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const bar = btn.closest("[data-dirty-bar]");
        if (bar) bar.hidden = true;
      });
    });
    document.querySelectorAll("[data-hop-depth]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const grp = btn.closest(".seg-group");
        grp?.querySelectorAll("[data-hop-depth]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
      });
    });
    document.querySelectorAll("[data-copy-text]").forEach((btn) => {
      btn.addEventListener("click", () => {
        navigator.clipboard?.writeText(btn.getAttribute("data-copy-text") || "").catch(() => {});
        const orig = btn.textContent;
        btn.textContent = "복사됨";
        window.setTimeout(() => { btn.textContent = orig; }, 1200);
      });
    });
    // Detail drawer (delegated click + Enter/Space keyboard access — supports dynamic tables & cards)
    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const el = e.target.closest("[data-drawer-title]");
      if (!el) return;
      openDrawerFrom(el, { userGesture: isUserOpenEvent(e) });
    });
    document.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" && e.key !== " ") return;
      if (!(e.target instanceof Element)) return;
      const el = e.target.closest("[data-drawer-title]");
      if (!el || el.tagName === "BUTTON" || el.tagName === "A") return;
      e.preventDefault();
      openDrawerFrom(el, { userGesture: isUserOpenEvent(e) });
    });
    // Some screens fill and show the shared panel themselves, so note the opener whenever it appears.
    const drawerBackdrop = document.getElementById("fdaiDrawerBackdrop");
    if (drawerBackdrop) {
      new MutationObserver(() => {
        if (!drawerBackdrop.hidden && !lastDrawerTrigger) lastDrawerTrigger = captureFocusReturn(null);
      }).observe(drawerBackdrop, { attributes: true, attributeFilter: ["hidden"] });
    }
    document.getElementById("fdaiDrawerClose")?.addEventListener("click", () => closeDrawer({ viaUi: true }));
    document.getElementById("fdaiDrawerDismiss")?.addEventListener("click", () => closeDrawer({ viaUi: true }));
    document.getElementById("fdaiDrawerBackdrop")?.addEventListener("click", (e) => {
      if (e.target === e.currentTarget) closeDrawer({ viaUi: true });
    });
    document.getElementById("fdaiDrawerAskChat")?.addEventListener("click", (ev) => {
      ev.preventDefault();
      const askBtn = ev.currentTarget;
      const customPrompt = askBtn instanceof HTMLElement ? String(askBtn.dataset.askPrompt || "").trim() : "";
      const t = document.getElementById("fdaiDrawerTitle")?.textContent?.trim() || currentPanelTitle;
      const meta = document.getElementById("fdaiDrawerMeta")?.textContent?.trim() || "";
      const factPairs = Array.from(document.querySelectorAll("#fdaiDrawerFacts .kv-row, #fdaiDrawerFacts .drawer-kv-row, #fdaiDrawerFacts .ov-dr-stat, #fdaiDrawerFacts li"))
        .slice(0, 4)
        .map((el) => (el.matches(".ov-dr-stat") ? Array.from(el.children, (c) => c.textContent).join(": ") : el.textContent || "").replace(/\s+/g, " ").trim())
        .filter(Boolean);
      let given = null; // what the screen knows about the item (FdaiParts.drawer `context`)
      try { given = JSON.parse((askBtn instanceof HTMLElement && askBtn.dataset.askContext) || "null"); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      const structuredReason = [meta, factPairs.join(" · ")].filter(Boolean).join(" | ").slice(0, 260);
      const prompt = customPrompt || tUi(`'${t}' 항목의 현재 상태, 실측 근거, 권장 조치를 분석해 줘.`, `Explain the current state of '${t}', the evidence for it, and what to do.`);
      const focusContext = {
        source_domain: activeDomain || "",
        source_panel: currentPanelId || "",
        entity_kind: inferFocusEntityKind(currentPanelId, t, activeDrawerItemId || ""),
        entity_id: activeDrawerItemId || "",
        display_title: t,
        raw_reason: structuredReason,
        ...(given || {}),
      };
      // Closes the drawer without history.back() and drafts the question; the operator sends it.
      window.fdaiOpenChatWithPrompt(prompt, { focusContext });
    });
    document.querySelectorAll("[data-open-chat-context]").forEach((b) => b.addEventListener("click", (ev) => {
      const wasSidebarClosed = !chatOpen;
      toggleChatSidebar(true);
      if (ev.defaultPrevented) return;
      const isHeaderAsk = (b.textContent || "").includes("이 화면 질문하기") || (b.textContent || "").includes("Ask about this view");
      if (!isHeaderAsk) return;
      const screenPrompt = tUi(`'${currentPanelTitle || activeDomainLabel}' 화면의 현재 운영 상태와 우선 확인 항목을 요약해 줘.`, `Summarize the current state on the '${currentPanelTitle || activeDomainLabel}' screen and what to check first.`);
      const screenFc = {
        source_domain: activeDomain || "",
        source_panel: currentPanelId || "",
        entity_kind: inferFocusEntityKind(currentPanelId, currentPanelTitle || "", ""),
        entity_id: currentPanelId || "",
        display_title: currentPanelTitle || activeDomainLabel || "",
        raw_reason: `${activeDomainLabel || ""} · ${currentPanelTitle || ""}`,
      };
      window.fdaiScreenText.keep(true);
      window.__fdaiPendingPrefillFocus = screenFc;
      window.__fdaiPendingPrefillText = screenPrompt;
      if (typeof setChatFocusIndicator === "function") setChatFocusIndicator(screenFc);
      window.setTimeout(() => {
        const inp = document.getElementById("chatInput");
        if (inp && !String(inp.value || "").trim()) {
          inp.value = screenPrompt;
          inp.dispatchEvent(new Event("input", { bubbles: true }));
          inp.focus();
        }
      }, wasSidebarClosed ? 80 : 20);
    }));
    document.querySelectorAll("[data-open-chat-dock]").forEach((b) => b.addEventListener("click", () => setChatFullscreen(false)));
    document.querySelectorAll("[data-open-chat-fullscreen]").forEach((b) => b.addEventListener("click", () => setChatFullscreen(true)));

    // v3 Luxury Workbench Interactions
    // 1) 3-Pane Master-Detail selection & combined AND search + filter chips + approval validation
    document.querySelectorAll("[data-wb-root]").forEach((wb) => {
      const items = Array.from(wb.querySelectorAll("[data-wb-item]"));
      let curFilter = "all";
      const applyWbFilter = () => {
        const q = (wb.querySelector("[data-wb-search]")?.value || "").trim().toLowerCase();
        let vis = 0;
        items.forEach((it) => {
          const ok = (curFilter === "all" || it.getAttribute("data-wb-tone") === curFilter)
            && (!q || (it.textContent || "").toLowerCase().includes(q));
          it.hidden = !ok;
          if (ok) vis += 1;
        });
        const empty = wb.querySelector("[data-wb-empty]");
        if (empty) empty.hidden = vis > 0;
      };
      items.forEach((btn) => {
        btn.addEventListener("click", () => {
          items.forEach((x) => x.classList.toggle("is-active", x === btn));
          const t = wb.querySelector("[data-wb-detail-title]");
          const sub = wb.querySelector("[data-wb-detail-sub]");
          const bodyEl = wb.querySelector("[data-wb-detail-body]");
          const badge = wb.querySelector("[data-wb-detail-badge]");
          const aiSum = wb.querySelector("[data-wb-ai-summary]");
          const kvTarget = wb.querySelector("[data-wb-kv-target]");
          const kvTime = wb.querySelector("[data-wb-kv-time]");
          const diffDel = wb.querySelector("[data-wb-diff-before]");
          const diffAdd = wb.querySelector("[data-wb-diff-after]");
          const tlEl = wb.querySelector("[data-wb-timeline]");
          const trEl = wb.querySelector("[data-wb-transcript]");
          const name = btn.getAttribute("data-wb-title") || "";
          const detail = btn.getAttribute("data-wb-body") || "";
          const ts = btn.getAttribute("data-wb-time") || "";
          if (t) t.textContent = name;
          if (sub) sub.textContent = btn.getAttribute("data-wb-sub") || "";
          if (bodyEl) bodyEl.textContent = detail;
          if (badge) {
            badge.className = `cs-badge tone-${btn.getAttribute("data-wb-tone") || "live"}`;
            badge.innerHTML = `<span class="cs-dot"></span>${escapeShellHtml(btn.getAttribute("data-wb-status") || "")}`;
          }
          if (aiSum) aiSum.textContent = btn.getAttribute("data-wb-ai") || "";
          if (kvTarget) kvTarget.textContent = name;
          if (kvTime) kvTime.textContent = ts;
          if (diffDel) diffDel.textContent = `- 대상: ${name} (현재 운영 기준)`;
          if (diffAdd) diffAdd.textContent = `+ 제안: ${detail}`;
          if (tlEl) tlEl.innerHTML = `<div class="insp-kv"><span>${escapeShellHtml(ts)} · Heimdall</span><strong>${escapeShellHtml(name)} 이상 신호 감지 및 근거 수집</strong></div><div class="insp-kv"><span>${escapeShellHtml(ts)} · Forseti</span><strong>${escapeShellHtml(detail)}</strong></div>`;
          if (trEl) trEl.innerHTML = `<div class="chat-turn-user"><div class="chat-bubble-user">${escapeShellHtml(name)} 관련 상세 근거와 처리 상태를 알려줘.</div></div><div class="chat-turn-agent" style="margin-top:8px"><div class="agent-prose"><p><mark>${escapeShellHtml(name)}</mark> 분석 결과: ${escapeShellHtml(detail)}. 운영 이력 대조 및 정책 위반 0건 확인 완료.</p></div></div>`;
        });
        btn.addEventListener("keydown", (e) => {
          if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
          e.preventDefault();
          const vis = items.filter((x) => !x.hidden);
          const idx = vis.indexOf(btn);
          const next = vis[e.key === "ArrowDown" ? Math.min(vis.length - 1, idx + 1) : Math.max(0, idx - 1)];
          if (next) { next.focus(); next.click(); }
        });
      });
      wb.querySelectorAll("[data-wb-filter]").forEach((chip) => {
        chip.addEventListener("click", () => {
          curFilter = chip.getAttribute("data-wb-filter") || "all";
          wb.querySelectorAll("[data-wb-filter]").forEach((c) => c.classList.toggle("is-active", c === chip));
          applyWbFilter();
        });
      });
      wb.querySelector("[data-wb-search]")?.addEventListener("input", applyWbFilter);
      wb.querySelector("[data-wb-reset]")?.addEventListener("click", () => {
        curFilter = "all";
        const inp = wb.querySelector("[data-wb-search]");
        if (inp) inp.value = "";
        wb.querySelectorAll("[data-wb-filter]").forEach((c) => c.classList.toggle("is-active", c.getAttribute("data-wb-filter") === "all"));
        applyWbFilter();
      });
      // Approval/Reject reason validation + live char count
      const reasonEl = wb.querySelector("[data-approval-reason]");
      const countEl = wb.querySelector("[data-approval-count]");
      reasonEl?.addEventListener("input", () => {
        if (countEl) countEl.textContent = `${reasonEl.value.length} / 2000`;
      });
      wb.querySelectorAll("[data-approval-action]").forEach((ab) => {
        ab.addEventListener("click", () => {
          const act = ab.getAttribute("data-approval-action");
          const txt = (reasonEl?.value || "").trim();
          if (!txt) {
            showToast("사유를 1자 이상 입력해야 기록할 수 있습니다 (미입력 시 자동 거부).");
            reasonEl?.focus();
            return;
          }
          showToast(`${act === "approve" ? "승인" : "거절"} 사유 검증 완료 (시안 모드 · 실제 Azure 변경 미실행)`);
        });
      });
    });

    // 2) Interactive Graph & Ontology 4-View switcher + node inspector
    document.querySelectorAll("[data-graph-wb]").forEach((gwb) => {
      gwb.querySelectorAll("[data-graph-view-btn]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const v = btn.getAttribute("data-graph-view-btn");
          gwb.querySelectorAll("[data-graph-view-btn]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
          });
          const ontoGrid = gwb.querySelector("[data-onto-grid]");
          if (ontoGrid) ontoGrid.hidden = (v === "knowledge" || v === "lineage");
          gwb.querySelectorAll("[data-tree-mode]").forEach((tm) => {
            const want = v === "lineage" ? "lineage" : "instance";
            tm.hidden = tm.getAttribute("data-tree-mode") !== want;
          });
          gwb.querySelectorAll("[data-graph-view-pane]").forEach((p) => {
            p.hidden = p.getAttribute("data-graph-view-pane") !== v;
          });
        });
      });
      // Live 1-Hop / 2-Hop / 3-Hop selector for Blast Radius
      gwb.querySelectorAll("[data-hop-btn]").forEach((hb) => {
        hb.addEventListener("click", () => {
          const hop = parseInt(hb.getAttribute("data-hop-btn") || "1", 10);
          gwb.querySelectorAll("[data-hop-btn]").forEach((b) => {
            const on = b === hb;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          gwb.querySelectorAll("[data-hop-ring]").forEach((el) => {
            const r = parseInt(el.getAttribute("data-hop-ring") || "1", 10);
            el.style.opacity = r <= hop ? "1" : "0.22";
          });
          showToast(`${hop}단계까지의 영향 범위를 표시합니다.`);
        });
      });
      const selectNode = (el) => {
        gwb.querySelectorAll("[data-gnode-name]").forEach((n) => n.classList.toggle("is-selected", n === el));
        gwb.querySelectorAll(".tree-node-btn").forEach((n) => n.classList.toggle("is-active", n === el));
        const nameEl = gwb.querySelector("[data-ginsp-name]");
        const typeEl = gwb.querySelector("[data-ginsp-type]");
        const statusEl = gwb.querySelector("[data-ginsp-status]");
        const lineageEl = gwb.querySelector("[data-ginsp-lineage]");
        const noteEl = gwb.querySelector("[data-ginsp-note]");
        if (nameEl) nameEl.textContent = el.getAttribute("data-gnode-name") || "";
        if (typeEl) typeEl.textContent = el.getAttribute("data-gnode-type") || "";
        if (statusEl) statusEl.textContent = el.getAttribute("data-gnode-status") || "";
        if (lineageEl) lineageEl.textContent = el.getAttribute("data-gnode-lineage") || "";
        if (noteEl) noteEl.textContent = el.getAttribute("data-gnode-note") || "";
        const cSum = document.getElementById("chatInspSummary");
        if (cSum) cSum.textContent = `선택 리소스(${el.getAttribute("data-gnode-name") || ""}): ${el.getAttribute("data-gnode-note") || ""}`;
        // Highlight connected SVG edges when clicking a resource node with data-gnode-id
        const nid = el.getAttribute("data-gnode-id");
        const stage = el.closest(".svg-graph-stage");
        if (nid && stage) {
          stage.classList.add("has-focus");
          const connectedIds = new Set([nid]);
          stage.querySelectorAll(".svg-edge-group").forEach((eg) => {
            const s = eg.getAttribute("data-edge-src");
            const t = eg.getAttribute("data-edge-dst");
            const hit = s === nid || t === nid;
            eg.classList.toggle("is-connected", hit);
            if (hit) { if (s) connectedIds.add(s); if (t) connectedIds.add(t); }
          });
          stage.querySelectorAll(".graph-node[data-gnode-id]").forEach((gn) => {
            gn.classList.toggle("is-connected", connectedIds.has(gn.getAttribute("data-gnode-id")));
          });
        }
      };
      gwb.addEventListener("click", (e) => {
        const target = e.target && e.target.closest ? e.target.closest(".graph-node[data-gnode-name], .tree-node-btn[data-gnode-name]") : null;
        if (target && gwb.contains(target)) {
          selectNode(target);
          gwb.dispatchEvent(new CustomEvent("fdai:graph-node-select", {
            bubbles: true,
            detail: {
              id: target.getAttribute("data-gnode-id") || "",
              name: target.getAttribute("data-gnode-name") || "",
              type: target.getAttribute("data-gnode-type") || "",
              element: target
            }
          }));
        }
      });
      gwb.addEventListener("keydown", (e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        const target = e.target && e.target.closest ? e.target.closest(".graph-node[data-gnode-name], .tree-node-btn[data-gnode-name]") : null;
        if (target && gwb.contains(target)) {
          e.preventDefault();
          selectNode(target);
          gwb.dispatchEvent(new CustomEvent("fdai:graph-node-select", {
            bubbles: true,
            detail: {
              id: target.getAttribute("data-gnode-id") || "",
              name: target.getAttribute("data-gnode-name") || "",
              type: target.getAttribute("data-gnode-type") || "",
              element: target
            }
          }));
        }
      });
      // Live SVG edge-kind filter checkboxes & Zoom controls
      gwb.querySelectorAll("[data-svg-edge-filter]").forEach((cb) => {
        cb.addEventListener("change", () => {
          const k = cb.getAttribute("data-svg-edge-filter");
          gwb.querySelectorAll(`.svg-edge-group[data-edge-kind="${k}"]`).forEach((eg) => {
            eg.style.display = cb.checked ? "" : "none";
          });
        });
      });
      gwb.querySelectorAll("[data-svg-zoom]").forEach((zbtn) => {
        zbtn.addEventListener("click", () => {
          const stage = zbtn.closest("[data-graph-view-pane]")?.querySelector(".svg-graph-stage") || gwb.querySelector(".svg-graph-stage");
          const svg = stage?.querySelector("svg");
          if (!svg) return;
          const act = zbtn.getAttribute("data-svg-zoom");
          let cur = parseFloat(svg.getAttribute("data-zoom") || "1");
          if (act === "in") cur = Math.min(1.6, cur + 0.15);
          else if (act === "out") cur = Math.max(0.75, cur - 0.15);
          else {
            cur = 1;
            stage.classList.remove("has-focus");
          }
          svg.setAttribute("data-zoom", cur.toFixed(2));
          const vbW = parseFloat(svg.getAttribute("data-orig-vbw") || "920");
          const vbH = parseFloat(svg.getAttribute("data-orig-vbh") || "440");
          const cap = 1.10 * cur;
          svg.style.maxWidth = `${Math.round(vbW * cap)}px`;
          svg.style.maxHeight = `${Math.round(vbH * cap)}px`;
          svg.style.width = cur > 1 ? `${Math.round(vbW * cap)}px` : "100%";
        });
      });
    });

    // 3) Waterfall span selection <-> bidirectional Data Lineage highlight
    document.querySelectorAll("[data-wf-root]").forEach((wfr) => {
      const highlightStep = (step) => {
        wfr.querySelectorAll("[data-lineage-step]").forEach((el) => {
          el.classList.toggle("is-active", el.getAttribute("data-lineage-step") === step);
        });
      };
      wfr.querySelectorAll("[data-wf-span]").forEach((row) => {
        row.addEventListener("click", () => {
          wfr.querySelectorAll("[data-wf-span]").forEach((r) => r.classList.toggle("is-active", r === row));
          const title = wfr.querySelector("[data-wf-sel-title]");
          const meta = wfr.querySelector("[data-wf-sel-meta]");
          const bodyEl = wfr.querySelector("[data-wf-sel-body]");
          if (title) title.textContent = row.getAttribute("data-wf-title") || "";
          if (meta) meta.textContent = row.getAttribute("data-wf-meta") || "";
          if (bodyEl) bodyEl.textContent = row.getAttribute("data-wf-body") || "";
          highlightStep(row.getAttribute("data-wf-step") || "");
        });
      });
      wfr.querySelectorAll("[data-lineage-step]").forEach((ls) => {
        ls.addEventListener("click", () => {
          const step = ls.getAttribute("data-lineage-step") || "";
          const match = wfr.querySelector(`[data-wf-step="${step}"]`);
          if (match) match.click();
        });
      });
    });

    // 3b) Interactive Handover Checkboxes, Heatmap cell readout, Export/Copy toast, Settings snapshot restore
    document.querySelectorAll("[data-handover-check]").forEach((cb) => {
      cb.addEventListener("change", () => {
        cb.closest(".check-row")?.classList.toggle("is-done", cb.checked);
        const root = cb.closest("[data-handover-list]");
        if (!root) return;
        const all = root.querySelectorAll("[data-handover-check]");
        const done = Array.from(all).filter((x) => x.checked).length;
        const prog = root.querySelector("[data-handover-progress]");
        if (prog) prog.textContent = `${done} / ${all.length} 완료`;
        showToast(`인수인계 체크리스트를 저장했습니다. (${done}/${all.length} 완료)`);
      });
    });
    document.querySelectorAll(".hm-cell[data-hm-info]").forEach((cell) => {
      const show = () => {
        const out = cell.closest(".surface-card")?.querySelector("[data-hm-readout]");
        if (out) out.textContent = cell.getAttribute("data-hm-info") || "";
      };
      cell.addEventListener("mouseenter", show);
      cell.addEventListener("click", show);
    });
    document.querySelectorAll("[data-toast-msg]").forEach((btn) => {
      btn.addEventListener("click", () => showToast(btn.getAttribute("data-toast-msg") || "완료되었습니다."));
    });
    document.querySelectorAll("[data-setting-control]").forEach((ctrl) => {
      if (!ctrl.hasAttribute("data-initial-val")) ctrl.setAttribute("data-initial-val", ctrl.value);
      ctrl.addEventListener("change", () => {
        const bar = ctrl.closest(".settings-body")?.querySelector("[data-dirty-bar]");
        if (bar) bar.hidden = false;
      });
    });
    document.querySelectorAll("[data-dirty-reset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const body = btn.closest(".settings-body");
        body?.querySelectorAll("[data-setting-control]").forEach((c) => {
          c.value = c.getAttribute("data-initial-val") || c.value;
        });
        body?.querySelectorAll("[data-switch-toggle]").forEach((sw) => {
          const orig = sw.getAttribute("data-initial-checked") || "true";
          sw.setAttribute("aria-checked", orig);
        });
        const bar = body?.querySelector("[data-dirty-bar]");
        if (bar) bar.hidden = true;
        showToast("변경 사항을 원래 설정으로 되돌렸습니다.");
      });
    });
    document.querySelectorAll("[data-dirty-save]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const bar = btn.closest("[data-dirty-bar]");
        if (bar) bar.hidden = true;
        showToast("설정 변경 사항이 저장되었습니다 (시안 모드 · 실제 운영 미반영).");
      });
    });

    // 4) Faceted rail table filtering
    document.querySelectorAll("[data-facet-root]").forEach((fr) => {
      fr.querySelectorAll("[data-facet-tone]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const tone = btn.getAttribute("data-facet-tone") || "all";
          fr.querySelectorAll("[data-facet-tone]").forEach((b) => b.classList.toggle("is-active", b === btn));
          fr.querySelectorAll("tbody tr:not(.empty-row)").forEach((tr) => {
            tr.hidden = tone !== "all" && tr.getAttribute("data-row-tone") !== tone;
          });
        });
      });
    });

    // 5) Kanban / Schedule view switcher & Chaos trigger feedback
    document.querySelectorAll("[data-mode-switch-btn]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const grp = btn.closest("[data-mode-switch-root]");
        const key = btn.getAttribute("data-mode-switch-btn");
        if (!grp) return;
        grp.querySelectorAll("[data-mode-switch-btn]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        grp.querySelectorAll("[data-mode-switch-pane]").forEach((p) => {
          p.hidden = p.getAttribute("data-mode-switch-pane") !== key;
        });
      });
    });
    document.querySelectorAll("[data-chaos-btn]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const out = btn.closest(".surface-card")?.querySelector("[data-chaos-status]");
        if (out) out.textContent = `시뮬레이션 실행됨: ${btn.getAttribute("data-chaos-btn")} (개발 전용 격리 범위 · 운영 무영향)`;
        showToast(btn.getAttribute("data-chaos-btn") || "시뮬레이션 실행 완료");
      });
    });
    document.querySelectorAll("[data-rca-toggle-excluded]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const grp = btn.closest(".surface-card")?.querySelector("[data-rca-excluded-group]");
        if (!grp) return;
        const nextHidden = !grp.hidden;
        grp.hidden = nextHidden;
        btn.textContent = nextHidden ? "원인 제외 이벤트 펼치기 (2)" : "원인 제외 이벤트 접기";
      });
    });
    document.querySelectorAll("[data-yaml-toggle]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const box = btn.closest(".graph-wb")?.querySelector("[data-yaml-preview]");
        if (box) box.hidden = !box.hidden;
      });
    });
    document.querySelectorAll("[data-settings-scope]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const sc = btn.getAttribute("data-settings-scope");
        document.querySelectorAll("[data-settings-scope]").forEach((b) => b.classList.toggle("is-active", b === btn));
        const targetId = sc === "labs" ? "labs" : "settings-general";
        navigatePanel(targetId, false);
      });
    });
  }

  let lastFloatDrawerTrigger = null;
  let drawerPinPref = null;
  try { drawerPinPref = window.localStorage.getItem("fdai-drawer-pinned"); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
  let drawerPinned = drawerPinPref === "1";
  function canDockInspector() {
    return window.innerWidth >= 1100;
  }
  function ensureFloatDrawer() {
    let scrim = document.getElementById("fdaiFloatDrawerScrim");
    let drawer = document.getElementById("fdaiFloatDrawer");
    if (!scrim) {
      scrim = document.createElement("div");
      scrim.id = "fdaiFloatDrawerScrim";
      scrim.className = "cs-float-drawer-scrim";
      scrim.hidden = true;
      scrim.addEventListener("click", () => closeFloatingDrawer(false, { viaUi: true }));
      document.body.appendChild(scrim);
    }
    if (!drawer) {
      drawer = document.createElement("aside");
      drawer.id = "fdaiFloatDrawer";
      drawer.className = "cs-float-drawer";
      drawer.setAttribute("role", "dialog");
      drawer.setAttribute("aria-modal", "true");
      drawer.setAttribute("aria-labelledby", "fdaiFloatDrawerTitle");
      drawer.hidden = true;
      drawer.innerHTML = `
        <div class="cs-float-drawer-head">
          <div>
            <h3 class="cs-float-drawer-title" id="fdaiFloatDrawerTitle">상세 정보</h3>
            <p class="cs-float-drawer-sub" id="fdaiFloatDrawerSub"></p>
          </div>
          <div class="cs-float-inline-actions">
            <span class="cs-badge tone-live" id="fdaiFloatDrawerBadge" hidden></span>
            <button type="button" class="icon-btn drawer-copy-btn" id="fdaiFloatDrawerCopyLink" aria-label="현재 항목 링크 복사" hidden><svg width="14" height="14" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8.5 11.5a3.5 3.5 0 005 0l2.5-2.5a3.5 3.5 0 00-5-5L10 5"/><path d="M11.5 8.5a3.5 3.5 0 00-5 0L4 11a3.5 3.5 0 005 5l1-1"/></svg></button>
            <button type="button" class="cs-btn cs-btn-sm cs-pin-btn" data-float-pin aria-pressed="false">핀 고정</button>
            <button type="button" class="icon-btn" id="fdaiFloatDrawerClose" aria-label="상세 패널 닫기">${ICONS.close}</button>
          </div>
        </div>
        <div class="cs-float-drawer-body" id="fdaiFloatDrawerBody"></div>
        <section class="drawer-next-actions" id="fdaiFloatDrawerActions" data-drawer-block="actions" aria-labelledby="fdaiFloatDrawerActionsTitle" hidden></section>
        <div class="cs-float-drawer-foot" id="fdaiFloatDrawerFoot"></div>
      `;
      document.body.appendChild(drawer);
      document.getElementById("fdaiFloatDrawerCopyLink")?.addEventListener("click", () => {
        if (navigator.clipboard?.writeText) navigator.clipboard.writeText(location.href).catch(() => {});
        showToast("현재 항목의 고유 URL을 복사했습니다.");
      });
      document.getElementById("fdaiFloatDrawerClose")?.addEventListener("click", () => closeFloatingDrawer(false, { viaUi: true }));
      drawer.querySelector("[data-float-pin]")?.addEventListener("click", () => toggleInspectorPin());
    }
    return { scrim, drawer };
  }
  let activeInlineInspector = null;
  let lastInspectorDockedState = null;
  let lastInspectorOpenState = null;
  let dispatchingInspectorResize = false;
  function syncInspectorPinState(fromResize = false) {
    const scrim = document.getElementById("fdaiFloatDrawerScrim");
    const drawer = document.getElementById("fdaiFloatDrawer");
    const hasOpenGeneric = !!(drawer && !drawer.hidden);
    const hasOpenInline = !!activeInlineInspector;
    const anyOpen = hasOpenGeneric || hasOpenInline;
    const inlinePrefersDock = !!(
      hasOpenInline
      && !hasOpenGeneric
      && activeInlineInspector.getAttribute("data-float-scrim") === "none"
      && drawerPinPref !== "0"
    );
    const effectivePin = drawerPinned || inlinePrefersDock;
    const docked = anyOpen && effectivePin && canDockInspector();
    const noScrim = !!(hasOpenInline && !hasOpenGeneric && activeInlineInspector.getAttribute("data-float-scrim") === "none" && docked);
    document.body.classList.toggle("has-docked-inspector", docked);
    if (scrim) scrim.hidden = !anyOpen || docked || noScrim;
    if (drawer) drawer.classList.toggle("is-pin-docked", docked && hasOpenGeneric);
    if (activeInlineInspector) activeInlineInspector.classList.toggle("is-pin-docked", docked && hasOpenInline);
    // Mode contract: overlay/sheet are modal; a pin-docked panel sits beside the canvas and is non-modal.
    if (drawer) {
      const mode = applyDetailMode(drawer, docked && hasOpenGeneric);
      drawer.setAttribute("aria-modal", FdaiDetailPanelKit.isModalMode(mode) ? "true" : "false");
    }
    if (activeInlineInspector) applyDetailMode(activeInlineInspector, docked && hasOpenInline);
    const isEn = (document.documentElement.lang || "").toLowerCase().startsWith("en");
    document.querySelectorAll("[data-float-pin]").forEach((btn) => {
      const on = effectivePin && canDockInspector();
      btn.classList.toggle("is-pinned", on);
      btn.setAttribute("aria-pressed", String(on));
      const desired = on ? (isEn ? "Unpin" : "핀 해제") : (isEn ? "Pin" : "핀 고정");
      if (btn.textContent !== desired) {
        btn.textContent = desired;
      }
    });
    const layoutChanged = (lastInspectorDockedState !== docked) || (lastInspectorOpenState !== anyOpen);
    lastInspectorDockedState = docked;
    lastInspectorOpenState = anyOpen;
    if (!fromResize && anyOpen && layoutChanged && !dispatchingInspectorResize) {
      window.requestAnimationFrame(() => {
        dispatchingInspectorResize = true;
        try {
          window.dispatchEvent(new Event("resize"));
        } finally {
          dispatchingInspectorResize = false;
        }
      });
    }
  }
  function toggleInspectorPin() {
    const inlinePrefersDock = !!(
      activeInlineInspector
      && activeInlineInspector.getAttribute("data-float-scrim") === "none"
      && drawerPinPref !== "0"
    );
    const currentlyDocked = (drawerPinned || inlinePrefersDock) && canDockInspector();
    if (!currentlyDocked && !canDockInspector()) {
      showToast("1100px 미만 화면에서는 중앙 캔버스 확보를 위해 플로팅 모드로 유지됩니다.");
      return;
    }
    drawerPinned = !currentlyDocked;
    drawerPinPref = drawerPinned ? "1" : "0";
    try { window.localStorage.setItem("fdai-drawer-pinned", drawerPinPref); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
    syncInspectorPinState();
    showToast(drawerPinned ? "우측 상세 패널을 화면에 고정했습니다 (Esc로 닫기)." : "우측 상세 패널을 플로팅 모드로 전환했습니다.");
  }
  const inlineInspectorAnchors = new WeakMap();

  function portalInlineInspectorToBody(asideEl) {
    if (!asideEl || asideEl.parentElement === document.body) return;
    const parent = asideEl.parentElement;
    if (!parent) return;
    if (!asideEl.hasAttribute("data-float-scrim")) {
      const hostNoScrim = asideEl.closest("[data-float-scrim='none']");
      if (hostNoScrim) asideEl.setAttribute("data-float-scrim", "none");
    }
    const anchor = document.createComment("fdai-float-inspector-anchor");
    parent.insertBefore(anchor, asideEl);
    inlineInspectorAnchors.set(asideEl, anchor);
    document.body.appendChild(asideEl);
    asideEl.setAttribute("data-float-portaled", "1");
  }

  function restoreInlineInspectorOrigin(asideEl) {
    if (!asideEl) return;
    const anchor = inlineInspectorAnchors.get(asideEl);
    if (anchor && anchor.parentNode) {
      anchor.parentNode.insertBefore(asideEl, anchor);
      anchor.parentNode.removeChild(anchor);
    }
    inlineInspectorAnchors.delete(asideEl);
    asideEl.removeAttribute("data-float-portaled");
  }

  function isShellChatOpen() {
    if (activeDomain === "chat") return true;
    const sb = document.getElementById("fdaiChatSidebar");
    return Boolean(chatOpen || (sb && !sb.hidden));
  }
  window.fdaiIsChatOpen = isShellChatOpen;

  let lastShellUserGestureAt = 0;
  document.addEventListener("pointerdown", (e) => {
    lastShellUserGestureAt = Date.now();
    rememberGestureFocusReturn(e.target);
  }, true);
  // True only while a trusted Enter/Space keydown is being dispatched. Row and card handlers turn
  // that key into a synthetic click on their detail button; such a click is still a user open.
  let shellKeyActivationInFlight = false;
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" && e.key !== " ") return;
    lastShellUserGestureAt = Date.now();
    rememberGestureFocusReturn(e.target);
    if (e.isTrusted !== true) return;
    shellKeyActivationInFlight = true;
    window.setTimeout(() => { shellKeyActivationInFlight = false; }, 0);
  }, true);
  function isUserOpenEvent(e) {
    return Boolean(e && (e.isTrusted === true || shellKeyActivationInFlight)) && isRecentUserGesture();
  }
  const dismissedDeepLinkInspectorKeys = new Set();
  function currentDeepLinkSuppressKey() {
    const pid = panelFromLocation() || currentPanelId || "";
    const item = getSelectedItemFromUrl() || "";
    return pid && item ? `${pid}::${item}` : "";
  }
  function isRecentUserGesture(opts) {
    if (opts && opts.userGesture === true) return true;
    if (opts && (opts.auto === true || opts.source === "background" || opts.source === "deeplink" || opts.fromPulse === true)) {
      return false;
    }
    return Date.now() - lastShellUserGestureAt < 800;
  }
  window.fdaiIsDeepLinkInspectorSuppressed = (panelId, itemId) => {
    if (isShellChatOpen()) return true;
    const pid = panelId || panelFromLocation() || currentPanelId || "";
    const item = itemId != null ? String(itemId).trim() : (getSelectedItemFromUrl() || "");
    if (!pid || !item) return false;
    return dismissedDeepLinkInspectorKeys.has(`${pid}::${item}`);
  };
  window.fdaiMarkDeepLinkInspectorDismissed = (panelId, itemId) => {
    const pid = panelId || panelFromLocation() || currentPanelId || "";
    const item = itemId != null ? String(itemId).trim() : (getSelectedItemFromUrl() || "");
    if (pid && item) dismissedDeepLinkInspectorKeys.add(`${pid}::${item}`);
  };

  function closeFloatingDrawer(skipRelease, closeOpts) {
    const scrim = document.getElementById("fdaiFloatDrawerScrim");
    const drawer = document.getElementById("fdaiFloatDrawer");
    const wasOpen = Boolean((drawer && !drawer.hidden) || activeInlineInspector);
    if (wasOpen) {
      const suppressKey = currentDeepLinkSuppressKey();
      if (suppressKey) dismissedDeepLinkInspectorKeys.add(suppressKey);
    }
    if (activeFloatItemId) {
      activeFloatItemId = null;
      if (closeOpts && closeOpts.viaUi === true && floatHistory.takeBack()) {
        // The panel owns the current history entry: closing equals Back.
        history.back();
      } else {
        floatHistory.reset();
        setSelectedItemInUrl(null, { clearCompat: false });
      }
    } else {
      floatHistory.reset();
    }
    if (scrim) scrim.hidden = true;
    if (drawer) {
      drawer.hidden = true;
      drawer.classList.remove("is-pin-docked");
    }
    if (activeInlineInspector) {
      activeInlineInspector.classList.remove("is-float-open");
      activeInlineInspector.classList.remove("is-pin-docked");
      restoreInlineInspectorOrigin(activeInlineInspector);
      activeInlineInspector = null;
    }
    document.body.classList.remove("has-docked-inspector");
    if (wasOpen && skipRelease !== true && typeof releaseDiagramSelection === "function") {
      const activePanel = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      if (activePanel) releaseDiagramSelection(activePanel, true);
    }
    window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
    const returnMemo = lastFloatDrawerTrigger;
    lastFloatDrawerTrigger = null;
    if (wasOpen) returnFocusTo(returnMemo);
  }
  // The shared drawer and the floating panel are pinned to the same place, so the older one closes.
  // The address already names the new item then; only the closed item's own address is cleared.
  function yieldPinnedDrawer() {
    if (!document.body.classList.contains("has-docked-drawer")) return;
    closeDrawer({ fromHistory: (getSelectedItemFromUrl() || "") !== (activeDrawerItemId || "") });
  }
  function openInlineInspector(asideEl, triggerEl, opts) {
    if (!asideEl) return false;
    const userGesture = isRecentUserGesture(opts);
    const suppressKey = currentDeepLinkSuppressKey();
    // Never let background hydration, SSE live-pulse, or deep-link auto-open steal focus from an open chat sidebar
    // or reopen an inspector the operator already dismissed.
    if (!userGesture) {
      if (isShellChatOpen()) return false;
      if (suppressKey && dismissedDeepLinkInspectorKeys.has(suppressKey)) return false;
    } else if (suppressKey) {
      dismissedDeepLinkInspectorKeys.delete(suppressKey);
    }
    if (chatOpen) toggleChatSidebar(false);
    yieldPinnedDrawer();
    if (activeInlineInspector && activeInlineInspector !== asideEl) {
      activeInlineInspector.classList.remove("is-float-open");
      activeInlineInspector.classList.remove("is-pin-docked");
      restoreInlineInspectorOrigin(activeInlineInspector);
    }
    ensureFloatDrawer();
    if (asideEl.getAttribute("data-float-inspector") !== "panel") {
      asideEl.setAttribute("data-float-inspector", "panel");
    }
    portalInlineInspectorToBody(asideEl);
    const inlineWasActive = activeInlineInspector === asideEl && asideEl.classList.contains("is-float-open");
    // Never record the panel itself as the element to return focus to.
    if (!inlineWasActive || !lastFloatDrawerTrigger || (triggerEl && !asideEl.contains(triggerEl))) {
      const memo = asideEl.contains(document.activeElement) && !triggerEl ? null : captureFocusReturn(triggerEl);
      if (memo) lastFloatDrawerTrigger = memo;
    }
    activeInlineInspector = asideEl;
    asideEl.classList.add("is-float-open");
    asideEl.scrollTop = 0;
    // An open side panel is a landmark, so a screen reader can name it and jump to it.
    if (!asideEl.hasAttribute("role")) asideEl.setAttribute("role", "complementary");
    if (!asideEl.hasAttribute("aria-label") && !asideEl.hasAttribute("aria-labelledby")) {
      const heading = asideEl.querySelector(".cs-float-inline-title");
      if (heading) {
        if (!heading.id) heading.id = `${asideEl.id || "fdaiInlineInspector"}Heading`;
        asideEl.setAttribute("aria-labelledby", heading.id);
      }
    }
    syncInspectorPinState();
    // Same focus contract as the shared drawer: an explicit user open moves focus to the panel's
    // close control; background refresh and deep-link opens never steal focus.
    if (userGesture && !inlineWasActive) {
      const focusTarget = asideEl.querySelector(".cs-float-inline-head [data-float-close]");
      if (focusTarget && typeof focusTarget.focus === "function") {
        try { focusTarget.focus({ preventScroll: true }); } catch (_e) { focusTarget.focus(); }
      }
    }
    return true;
  }
  window.fdaiOpenInlineInspector = openInlineInspector;
  window.fdaiToggleInspectorPin = toggleInspectorPin;
  let inspResizeRaf = 0;
  window.addEventListener("resize", () => {
    if (dispatchingInspectorResize || inspResizeRaf) return;
    inspResizeRaf = window.requestAnimationFrame(() => {
      inspResizeRaf = 0;
      if (activeInlineInspector || (document.getElementById("fdaiFloatDrawer") && !document.getElementById("fdaiFloatDrawer").hidden)) {
        syncInspectorPinState(true);
      }
    });
  }, { passive: true });

