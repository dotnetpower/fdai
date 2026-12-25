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
    const WIN_SUMMARY = {
      "15m": "표본 15m: 412건 (자동 처리 330 · SRE 42 · 보안 28 · 사람 알림 12)",
      "1h": "표본 1h: 1,648건 (자동 처리 1,340 · SRE 164 · 보안 102 · 사람 알림 42)",
      "24h": "표본 24h: 38,420건 (자동 처리 37,910 · SRE 312 · 보안 146 · 사람 알림 52)"
    };
    document.querySelectorAll("[data-chart-win]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const card = btn.closest(".chart-panel");
        const win = btn.getAttribute("data-chart-win") || "15m";
        if (!card) return;
        card.querySelectorAll("[data-chart-win]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        const sum = card.querySelector("[data-chart-summary]");
        if (sum) sum.textContent = WIN_SUMMARY[win] || WIN_SUMMARY["15m"];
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
        const baseCtx = currentPanelTitle === activeDomainLabel ? currentPanelTitle : `${activeDomainLabel} / ${currentPanelTitle}`;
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
      const factPairs = Array.from(document.querySelectorAll("#fdaiDrawerFacts .kv-row, #fdaiDrawerFacts .drawer-kv-row, #fdaiDrawerFacts li"))
        .slice(0, 4)
        .map((el) => (el.textContent || "").replace(/\s+/g, " ").trim())
        .filter(Boolean);
      const structuredReason = [meta, factPairs.join(" · ")].filter(Boolean).join(" | ").slice(0, 260);
      const prompt = customPrompt || `'${t}' 항목의 현재 상태, 실측 근거, 권장 조치를 분석해 줘.`;
      const focusContext = {
        source_domain: activeDomain || "",
        source_panel: currentPanelId || "",
        entity_kind: inferFocusEntityKind(currentPanelId, t, activeDrawerItemId || ""),
        entity_id: activeDrawerItemId || "",
        display_title: t,
        raw_reason: structuredReason,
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
      const screenPrompt = `'${currentPanelTitle || activeDomainLabel}' 화면의 현재 운영 상태와 우선 확인 항목을 요약해 줘.`;
      const screenFc = {
        source_domain: activeDomain || "",
        source_panel: currentPanelId || "",
        entity_kind: inferFocusEntityKind(currentPanelId, currentPanelTitle || "", ""),
        entity_id: currentPanelId || "",
        display_title: currentPanelTitle || activeDomainLabel || "",
        raw_reason: `${activeDomainLabel || ""} · ${currentPanelTitle || ""}`,
      };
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
          showToast(`${hop}-Hop 영향 반경 시뮬레이션 표시 중`);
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
        showToast(`인수인계 체크리스트 업데이트 (${done}/${all.length} 완료)`);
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

    initOntologyKnowledgeGraph();
  }

  // Exact reusable HTML5 Canvas 2D Community Knowledge Graph engine matching Console Web (`ontology-knowledge-graph.renderer.ts`)
  function initOntologyKnowledgeGraph() {
    const canvas = document.getElementById("fdaiOntologyKgCanvas");
    const viewport = document.getElementById("fdaiOntologyKgViewport");
    if (!canvas || !viewport) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const NODE_STYLES = {
      object_type: { label: "ObjectType", fill: "#44688e" },
      interface_type: { label: "InterfaceType", fill: "#57758f" },
      function_type: { label: "FunctionType", fill: "#9b7048" },
      resource_type: { label: "ResourceType", fill: "#4f847e" },
      rule: { label: "Rule", fill: "#7b6c9c" },
      action_type: { label: "ActionType", fill: "#bc7449" },
      workflow: { label: "Workflow", fill: "#a58a4a" },
      agent: { label: "Agent", fill: "#5e8259" },
      signal_type: { label: "SignalType", fill: "#a65d67" },
      property: { label: "Property", fill: "#6e747b" }
    };
    const NODE_GLYPHS = {
      object_type: "O",
      resource_type: "R",
      agent: "A",
      rule: "G",
      action_type: "X",
      workflow: "W",
      signal_type: "S",
      function_type: "f",
      interface_type: "I",
      property: "P"
    };
    function drawCrispRoundRect(c, x, y, w, h, r) {
      const rx = Math.round(x) + 0.5;
      const ry = Math.round(y) + 0.5;
      const rw = Math.round(w);
      const rh = Math.round(h);
      const rr = Math.min(r, rw / 2, rh / 2);
      c.beginPath();
      c.moveTo(rx + rr, ry);
      c.arcTo(rx + rw, ry, rx + rw, ry + rh, rr);
      c.arcTo(rx + rw, ry + rh, rx, ry + rh, rr);
      c.arcTo(rx, ry + rh, rx, ry, rr);
      c.arcTo(rx, ry, rx + rw, ry, rr);
      c.closePath();
    }
    const EDGE_COLORS = {
      link_type: "#4f847e",
      interface: "#57758f",
      instance_of: "#a5a8ab",
      rule_dispatch: "#6f88a5",
      workflow: "#7b6c9c",
      agent: "#bc7449"
    };

    // 48 canonical FDAI Ontology nodes clustered into 5 real domain communities
    const nodes = [
      // C0: Core ObjectTypes & ResourceTypes (center-left)
      { id: "ot:Resource", label: "Resource", kind: "object_type", community: 0, x: -210, y: -30 },
      { id: "ot:BusinessService", label: "BusinessService", kind: "object_type", community: 0, x: -330, y: -115 },
      { id: "ot:Deployment", label: "Deployment", kind: "object_type", community: 0, x: -340, y: 50 },
      { id: "ot:Incident", label: "Incident", kind: "object_type", community: 0, x: -115, y: -135 },
      { id: "ot:ChangeRecord", label: "ChangeRecord", kind: "object_type", community: 0, x: -245, y: 120 },
      { id: "rt:aks", label: "kubernetes-cluster", kind: "resource_type", community: 0, x: -415, y: -35 },
      { id: "rt:postgres", label: "postgresql-flexible", kind: "resource_type", community: 0, x: -410, y: 110 },
      { id: "rt:keyvault", label: "key-vault", kind: "resource_type", community: 0, x: -310, y: 185 },
      { id: "rt:redis", label: "redis-cache", kind: "resource_type", community: 0, x: -165, y: 185 },
      { id: "if:Observable", label: "ObservableResource", kind: "interface_type", community: 0, x: -255, y: -185 },
      { id: "prop:recorded_state", label: "recorded_state", kind: "property", community: 0, x: -130, y: 75 },
      // C1: 15-Agent Pantheon & Control Loop (top-right)
      { id: "ag:Odin", label: "Odin (Orchestrator)", kind: "agent", community: 1, x: 185, y: -175 },
      { id: "ag:Heimdall", label: "Heimdall (Detect)", kind: "agent", community: 1, x: 55, y: -230 },
      { id: "ag:Forseti", label: "Forseti (Policy)", kind: "agent", community: 1, x: 195, y: -60 },
      { id: "ag:Var", label: "Var (HIL Approval)", kind: "agent", community: 1, x: 320, y: -120 },
      { id: "ag:Thor", label: "Thor (Executor)", kind: "agent", community: 1, x: 350, y: -25 },
      { id: "ag:Vidar", label: "Vidar (Verifier)", kind: "agent", community: 1, x: 265, y: 35 },
      { id: "ag:Muninn", label: "Muninn (Ontology)", kind: "agent", community: 1, x: 65, y: -120 },
      { id: "ag:Saga", label: "Saga (Audit Ledger)", kind: "agent", community: 1, x: 145, y: 20 },
      { id: "ag:Freyr", label: "Freyr (Forecast)", kind: "agent", community: 1, x: 310, y: -230 },
      { id: "ag:Njord", label: "Njord (FinOps)", kind: "agent", community: 1, x: 185, y: -265 },
      // C2: Rules, Policies & Safety Gates (bottom-right)
      { id: "rl:aks_cpu", label: "rule.aks.cpu_saturation", kind: "rule", community: 2, x: 120, y: 155 },
      { id: "rl:pg_pool", label: "rule.pg.pool_exhaustion", kind: "rule", community: 2, x: 260, y: 145 },
      { id: "rl:kv_exp", label: "rule.kv.temp_ip_expiry", kind: "rule", community: 2, x: 365, y: 125 },
      { id: "rl:policy_zero", label: "rule.policy_escape_zero", kind: "rule", community: 2, x: 215, y: 240 },
      { id: "fn:ewma", label: "fn.ewma_horizon_14d", kind: "function_type", community: 2, x: 345, y: 225 },
      { id: "fn:blast", label: "fn.blast_radius_hop", kind: "function_type", community: 2, x: 95, y: 245 },
      { id: "if:RiskGated", label: "RiskGatedAction", kind: "interface_type", community: 2, x: 20, y: 185 },
      // C3: Telemetry, Data Lineage & Signals (top-left)
      { id: "sig:cpu_p95", label: "sig.aks_cpu_p95", kind: "signal_type", community: 3, x: -75, y: -260 },
      { id: "sig:pg_conn", label: "sig.pg_active_conn", kind: "signal_type", community: 3, x: -195, y: -275 },
      { id: "sig:kv_audit", label: "sig.kv_access_drift", kind: "signal_type", community: 3, x: -325, y: -255 },
      { id: "ot:SLO", label: "SLOObjective", kind: "object_type", community: 3, x: -425, y: -175 },
      { id: "ot:Lineage", label: "orders_slo_hourly", kind: "object_type", community: 3, x: -155, y: -195 },
      { id: "prop:freshness", label: "freshness_sec", kind: "property", community: 3, x: -40, y: -195 },
      // C4: ActionTypes & Workflows (bottom-center)
      { id: "act:scale_aks", label: "aks.scale_node_pool", kind: "action_type", community: 4, x: -45, y: 105 },
      { id: "act:pg_pool", label: "pg.adjust_pool_size", kind: "action_type", community: 4, x: -115, y: 255 },
      { id: "act:kv_revoke", label: "kv.revoke_temp_ip", kind: "action_type", community: 4, x: -245, y: 265 },
      { id: "wf:sre_relief", label: "wf.pg_pool_relief", kind: "workflow", community: 4, x: -10, y: 270 },
      { id: "wf:aks_scale", label: "wf.aks_autoscale_gate", kind: "workflow", community: 4, x: -185, y: 315 },
      { id: "ot:AuditReceipt", label: "AuditReceipt (SHA-256)", kind: "object_type", community: 4, x: 45, y: 45 }
    ];

    const edges = [
      { id: "e1", source: "ot:BusinessService", target: "ot:Resource", kind: "link_type", label: "owns" },
      { id: "e2", source: "ot:Deployment", target: "ot:Resource", kind: "link_type", label: "deploys_to" },
      { id: "e3", source: "ot:Incident", target: "ot:Resource", kind: "link_type", label: "affects" },
      { id: "e4", source: "ot:ChangeRecord", target: "ot:Resource", kind: "link_type", label: "modifies" },
      { id: "e5", source: "rt:aks", target: "ot:Resource", kind: "instance_of", label: "instance_of" },
      { id: "e6", source: "rt:postgres", target: "ot:Resource", kind: "instance_of", label: "instance_of" },
      { id: "e7", source: "rt:keyvault", target: "ot:Resource", kind: "instance_of", label: "instance_of" },
      { id: "e8", source: "rt:redis", target: "ot:Resource", kind: "instance_of", label: "instance_of" },
      { id: "e9", source: "rt:aks", target: "rt:postgres", kind: "link_type", label: "depends_on" },
      { id: "e10", source: "rt:aks", target: "rt:redis", kind: "link_type", label: "caches_in" },
      { id: "e11", source: "rt:aks", target: "rt:keyvault", kind: "link_type", label: "reads_secret" },
      { id: "e12", source: "ot:Resource", target: "if:Observable", kind: "interface", label: "implements" },
      { id: "e13", source: "ot:Resource", target: "prop:recorded_state", kind: "link_type", label: "has_property" },
      { id: "e14", source: "ot:Resource", target: "ot:Resource", kind: "link_type", label: "depends_on" },
      { id: "e15", source: "ot:BusinessService", target: "ot:SLO", kind: "link_type", label: "measured_by" },
      { id: "e16", source: "sig:cpu_p95", target: "ot:Lineage", kind: "link_type", label: "feeds" },
      { id: "e17", source: "sig:pg_conn", target: "ot:Lineage", kind: "link_type", label: "feeds" },
      { id: "e18", source: "sig:kv_audit", target: "ot:Incident", kind: "link_type", label: "triggers" },
      { id: "e19", source: "ot:Lineage", target: "ot:SLO", kind: "link_type", label: "computes" },
      { id: "e20", source: "ot:Lineage", target: "prop:freshness", kind: "link_type", label: "tracks" },
      { id: "e21", source: "ag:Heimdall", target: "sig:cpu_p95", kind: "agent", label: "observes" },
      { id: "e22", source: "ag:Heimdall", target: "ot:Incident", kind: "agent", label: "detects" },
      { id: "e23", source: "ag:Muninn", target: "ot:Resource", kind: "agent", label: "snapshots" },
      { id: "e24", source: "ag:Odin", target: "ag:Heimdall", kind: "agent", label: "orchestrates" },
      { id: "e25", source: "ag:Odin", target: "ag:Forseti", kind: "agent", label: "orchestrates" },
      { id: "e26", source: "ag:Odin", target: "ag:Var", kind: "agent", label: "orchestrates" },
      { id: "e27", source: "ag:Odin", target: "ag:Freyr", kind: "agent", label: "orchestrates" },
      { id: "e28", source: "ag:Odin", target: "ag:Njord", kind: "agent", label: "orchestrates" },
      { id: "e29", source: "ag:Heimdall", target: "ag:Forseti", kind: "agent", label: "pub_sub" },
      { id: "e30", source: "ag:Forseti", target: "ag:Var", kind: "agent", label: "routes_a3" },
      { id: "e31", source: "ag:Var", target: "ag:Thor", kind: "agent", label: "approves" },
      { id: "e32", source: "ag:Thor", target: "ag:Vidar", kind: "agent", label: "verifies" },
      { id: "e33", source: "ag:Vidar", target: "ag:Saga", kind: "agent", label: "seals" },
      { id: "e34", source: "ag:Saga", target: "ot:AuditReceipt", kind: "agent", label: "appends" },
      { id: "e35", source: "ag:Freyr", target: "fn:ewma", kind: "agent", label: "evaluates" },
      { id: "e36", source: "ag:Forseti", target: "rl:aks_cpu", kind: "rule_dispatch", label: "evaluates" },
      { id: "e37", source: "ag:Forseti", target: "rl:pg_pool", kind: "rule_dispatch", label: "evaluates" },
      { id: "e38", source: "ag:Forseti", target: "rl:kv_exp", kind: "rule_dispatch", label: "evaluates" },
      { id: "e39", source: "ag:Forseti", target: "rl:policy_zero", kind: "rule_dispatch", label: "enforces" },
      { id: "e40", source: "rl:aks_cpu", target: "act:scale_aks", kind: "rule_dispatch", label: "proposes" },
      { id: "e41", source: "rl:pg_pool", target: "act:pg_pool", kind: "rule_dispatch", label: "proposes" },
      { id: "e42", source: "rl:kv_exp", target: "act:kv_revoke", kind: "rule_dispatch", label: "proposes" },
      { id: "e43", source: "rl:pg_pool", target: "fn:blast", kind: "rule_dispatch", label: "checks_hop" },
      { id: "e44", source: "act:scale_aks", target: "if:RiskGated", kind: "interface", label: "implements" },
      { id: "e45", source: "act:pg_pool", target: "if:RiskGated", kind: "interface", label: "implements" },
      { id: "e46", source: "act:kv_revoke", target: "if:RiskGated", kind: "interface", label: "implements" },
      { id: "e47", source: "wf:sre_relief", target: "act:pg_pool", kind: "workflow", label: "runs_shadow" },
      { id: "e48", source: "wf:aks_scale", target: "act:scale_aks", kind: "workflow", label: "runs_shadow" },
      { id: "e49", source: "wf:sre_relief", target: "ot:AuditReceipt", kind: "workflow", label: "records" },
      { id: "e50", source: "act:scale_aks", target: "ot:Resource", kind: "link_type", label: "targets" },
      { id: "e51", source: "act:pg_pool", target: "rt:postgres", kind: "link_type", label: "targets" },
      { id: "e52", source: "act:kv_revoke", target: "rt:keyvault", kind: "link_type", label: "targets" },
      { id: "e53", source: "ot:Lineage", target: "rl:aks_cpu", kind: "rule_dispatch", label: "inputs" },
      { id: "e54", source: "ot:AuditReceipt", target: "ot:Incident", kind: "link_type", label: "evidences" }
    ];

    const nodeById = new Map();
    const adj = new Map();
    nodes.forEach((n) => { n.degree = 0; nodeById.set(n.id, n); adj.set(n.id, []); });
    edges.forEach((e) => {
      const s = nodeById.get(e.source);
      const t = nodeById.get(e.target);
      if (s && t) {
        s.degree += 1;
        t.degree += 1;
        adj.get(e.source).push(e);
        if (e.source !== e.target) adj.get(e.target).push(e);
      }
    });

    const enabledEdges = new Set(Object.keys(EDGE_COLORS));
    let selectedId = "ot:Resource";
    let hoveredId = null;
    const camera = { x: 0, y: 0, scale: 1 };
    let gesture = null;

    function nodeRadius(n) { return Math.min(18, 6.2 + Math.sqrt(n.degree) * 2.5); }
    function worldToScreen(pt) { return { x: pt.x * camera.scale + camera.x, y: pt.y * camera.scale + camera.y }; }
    function screenToWorld(pt) { return { x: (pt.x - camera.x) / camera.scale, y: (pt.y - camera.y) / camera.scale }; }

    function convexHull(pts) {
      if (pts.length <= 2) return pts;
      const s = [...pts].sort((a, b) => a.x - b.x || a.y - b.y);
      const cross = (o, a, b) => (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
      const lo = [];
      for (const p of s) { while (lo.length >= 2 && cross(lo[lo.length - 2], lo[lo.length - 1], p) <= 0) lo.pop(); lo.push(p); }
      const hi = [];
      for (let i = s.length - 1; i >= 0; i--) { const p = s[i]; while (hi.length >= 2 && cross(hi[hi.length - 2], hi[hi.length - 1], p) <= 0) hi.pop(); hi.push(p); }
      hi.pop(); lo.pop();
      return lo.concat(hi);
    }

    function palette() {
      const dark = document.documentElement.getAttribute("data-theme") === "dark";
      return {
        bg: dark ? "#0f1114" : "#fbfaf9",
        fg: dark ? "#f0f2f4" : "#1f2937",
        muted: dark ? "#9ca3af" : "#59616a",
        selected: dark ? "#2dd4bf" : "#0f766e",
        hovered: dark ? "#c5d0da" : "#4b5563",
        labelBg: dark ? "rgba(18,20,24,.92)" : "rgba(255,255,255,.92)",
        nodeStroke: dark ? "#16191e" : "#ffffff",
        grid: dark ? "rgba(139,183,223,.075)" : "rgba(68,104,142,.06)",
        hull: dark ? "rgba(45,212,191,.04)" : "rgba(68,104,142,.03)",
        hullStroke: dark ? "rgba(139,183,223,.22)" : "rgba(68,104,142,.18)",
        selectedHull: dark ? "rgba(45,212,191,.10)" : "rgba(15,118,110,.07)"
      };
    }

    function fit() {
      const r = viewport.getBoundingClientRect();
      if (r.width < 10 || r.height < 10) return;
      let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
      nodes.forEach((n) => {
        if (n.x < minX) minX = n.x; if (n.x > maxX) maxX = n.x;
        if (n.y < minY) minY = n.y; if (n.y > maxY) maxY = n.y;
      });
      const pad = 74;
      const sx = (r.width - pad * 2) / Math.max(1, maxX - minX);
      const sy = (r.height - pad * 2) / Math.max(1, maxY - minY);
      camera.scale = Math.max(0.45, Math.min(1.25, Math.min(sx, sy)));
      camera.x = r.width / 2 - ((minX + maxX) / 2) * camera.scale;
      camera.y = r.height / 2 - ((minY + maxY) / 2) * camera.scale;
      draw();
    }

    function focusNode(id) {
      const n = nodeById.get(id);
      if (!n) return;
      selectedId = id;
      const r = viewport.getBoundingClientRect();
      camera.scale = Math.max(camera.scale, 0.95);
      camera.x = r.width / 2 - n.x * camera.scale;
      camera.y = r.height / 2 - n.y * camera.scale;
      updateInspector();
      draw();
    }

    function updateInspector() {
      const n = nodeById.get(selectedId);
      const nameEl = document.getElementById("ontoKgInspName");
      const kindEl = document.getElementById("ontoKgInspKind");
      const commEl = document.getElementById("ontoKgInspComm");
      const degEl = document.getElementById("ontoKgInspDeg");
      const relList = document.getElementById("ontoKgInspRels");
      if (!n || !nameEl) return;
      const st = NODE_STYLES[n.kind] || { label: n.kind, fill: "#44688e" };
      nameEl.textContent = n.label;
      if (kindEl) kindEl.textContent = st.label;
      if (commEl) commEl.textContent = `C${n.community} 커뮤니티`;
      if (degEl) degEl.textContent = `${n.degree}개 연결`;
      if (relList) {
        const rels = (adj.get(n.id) || []).filter((e) => enabledEdges.has(e.kind));
        relList.innerHTML = rels.map((e) => {
          const out = e.source === n.id;
          const otherId = out ? e.target : e.source;
          const other = nodeById.get(otherId);
          return `<button type="button" class="insp-action-item" data-kg-jump="${escapeShellHtml(otherId)}"><span>${out ? "→" : "←"} <strong>${escapeShellHtml(e.label)}</strong> · ${escapeShellHtml(other ? other.label : otherId)}</span><span>이동</span></button>`;
        }).join("") || `<div class="wb-item-sub">표시된 관계 필터에 해당하는 연결이 없습니다.</div>`;
        relList.querySelectorAll("[data-kg-jump]").forEach((btn) => {
          btn.addEventListener("click", () => focusNode(btn.getAttribute("data-kg-jump")));
        });
      }
    }

    function visualNodeState(n) {
      if (n.id === selectedId) return "selected";
      if (n.id === hoveredId) return "hovered";
      if (!selectedId) return "normal";
      const rels = adj.get(selectedId) || [];
      return rels.some((e) => enabledEdges.has(e.kind) && (e.source === n.id || e.target === n.id)) ? "related" : "muted";
    }

    function draw() {
      const r = viewport.getBoundingClientRect();
      if (r.width < 10 || r.height < 10) return;
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      if (canvas.width !== Math.round(r.width * dpr) || canvas.height !== Math.round(r.height * dpr)) {
        canvas.width = Math.round(r.width * dpr);
        canvas.height = Math.round(r.height * dpr);
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      const pal = palette();
      ctx.fillStyle = pal.bg;
      ctx.fillRect(0, 0, r.width, r.height);

      // 1) Precision micro-dot blueprint grid (camera-synced, zero visual clutter)
      const spacing = Math.max(20, 44 * camera.scale);
      const ox = ((camera.x % spacing) + spacing) % spacing;
      const oy = ((camera.y % spacing) + spacing) % spacing;
      ctx.fillStyle = pal.grid;
      for (let x = ox; x < r.width; x += spacing) {
        const px = Math.round(x);
        for (let y = oy; y < r.height; y += spacing) {
          ctx.fillRect(px, Math.round(y), 1.5, 1.5);
        }
      }

      // 2) Smooth quadratic-spline community contours
      const groups = new Map();
      nodes.forEach((n) => {
        const arr = groups.get(n.community) || [];
        arr.push(worldToScreen(n));
        groups.set(n.community, arr);
      });
      const selComm = selectedId ? nodeById.get(selectedId)?.community : null;
      groups.forEach((pts, c) => {
        const base = convexHull(pts);
        if (base.length < 3) return;
        const cx = base.reduce((s, p) => s + p.x, 0) / base.length;
        const cy = base.reduce((s, p) => s + p.y, 0) / base.length;
        const hull = base.map((p) => {
          const dx = p.x - cx, dy = p.y - cy, d = Math.max(1, Math.hypot(dx, dy));
          return { x: p.x + (dx / d) * 26, y: p.y + (dy / d) * 26 };
        });
        ctx.beginPath();
        const len = hull.length;
        const m0x = (hull[len - 1].x + hull[0].x) / 2;
        const m0y = (hull[len - 1].y + hull[0].y) / 2;
        ctx.moveTo(m0x, m0y);
        for (let i = 0; i < len; i++) {
          const cur = hull[i];
          const nxt = hull[(i + 1) % len];
          ctx.quadraticCurveTo(cur.x, cur.y, (cur.x + nxt.x) / 2, (cur.y + nxt.y) / 2);
        }
        ctx.closePath();
        ctx.fillStyle = c === selComm ? pal.selectedHull : pal.hull;
        ctx.fill();
        ctx.setLineDash([4, 5]);
        ctx.strokeStyle = c === selComm ? pal.selected : pal.hullStroke;
        ctx.lineWidth = c === selComm ? 1.4 : 1;
        ctx.stroke();
        ctx.setLineDash([]);
        const top = hull.reduce((a, b) => b.y < a.y ? b : a);
        const tag = `C${c} · ${pts.length}`;
        ctx.font = "600 12px 'Cascadia Code', monospace";
        const tw = ctx.measureText(tag).width + 10;
        drawCrispRoundRect(ctx, top.x - 2, top.y - 20, tw, 18, 3);
        ctx.fillStyle = pal.labelBg;
        ctx.fill();
        ctx.strokeStyle = c === selComm ? pal.selected : pal.hullStroke;
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.textAlign = "left";
        ctx.textBaseline = "middle";
        ctx.fillStyle = pal.muted;
        ctx.fillText(tag, top.x + 3, top.y - 11);
      });

      // 3) Quadratic curved directional edges with delicate micro-arrowheads & non-overlapping labels
      const edgeLabelBoxes = [];
      edges.forEach((e) => {
        if (!enabledEdges.has(e.kind)) return;
        const sn = nodeById.get(e.source), tn = nodeById.get(e.target);
        if (!sn || !tn) return;
        const sp = worldToScreen(sn), tp = worldToScreen(tn);
        const rel = !selectedId ? "normal" : (e.source === selectedId || e.target === selectedId ? "related" : "muted");
        const color = EDGE_COLORS[e.kind] || "#4f847e";
        ctx.save();
        ctx.strokeStyle = color;
        ctx.fillStyle = color;
        ctx.globalAlpha = rel === "related" ? 0.78 : rel === "muted" ? 0.04 : 0.2;
        ctx.lineWidth = rel === "related" ? 1.35 : 0.85;
        if (e.source === e.target) {
          const rad = nodeRadius(sn) * Math.min(1.15, Math.max(0.65, camera.scale)) + 10;
          ctx.beginPath();
          ctx.arc(sp.x, sp.y - rad, rad * 0.72, 0.3, Math.PI * 2 - 0.3);
          ctx.stroke();
        } else {
          const dx = tp.x - sp.x, dy = tp.y - sp.y, dist = Math.max(1, Math.hypot(dx, dy));
          const dir = (e.id.charCodeAt(e.id.length - 1) % 2) ? 1 : -1;
          const bend = Math.min(28, dist * 0.12) * dir;
          const cx = (sp.x + tp.x) / 2 - (dy / dist) * bend;
          const cy = (sp.y + tp.y) / 2 + (dx / dist) * bend;
          ctx.beginPath();
          ctx.moveTo(sp.x, sp.y);
          ctx.quadraticCurveTo(cx, cy, tp.x, tp.y);
          ctx.stroke();
          // Balanced tapered arrowhead
          const nr = nodeRadius(tn) * Math.min(1.15, Math.max(0.65, camera.scale)) + 3;
          const ang = Math.atan2(tp.y - cy, tp.x - cx);
          const tx = tp.x - Math.cos(ang) * nr;
          const ty = tp.y - Math.sin(ang) * nr;
          const al = rel === "related" ? 8.5 : 6.8;
          ctx.beginPath();
          ctx.moveTo(tx, ty);
          ctx.lineTo(tx - al * Math.cos(ang - 0.42), ty - al * Math.sin(ang - 0.42));
          ctx.lineTo(tx - al * Math.cos(ang + 0.42), ty - al * Math.sin(ang + 0.42));
          ctx.closePath();
          ctx.fill();
          if (rel === "related" && camera.scale > 0.65) {
            const mx = 0.25 * sp.x + 0.5 * cx + 0.25 * tp.x;
            const my = 0.25 * sp.y + 0.5 * cy + 0.25 * tp.y;
            ctx.globalAlpha = 1;
            ctx.font = "500 12px 'Cascadia Code', monospace";
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            const lw = Math.ceil(ctx.measureText(e.label).width) + 10;
            const lh = 17;
            const eb = { l: mx - lw / 2, r: mx + lw / 2, t: my - lh / 2, b: my + lh / 2 };
            const overlap = edgeLabelBoxes.some((o) => eb.l < o.r + 4 && eb.r > o.l - 4 && eb.t < o.b + 3 && eb.b > o.t - 3);
            if (!overlap) {
              edgeLabelBoxes.push(eb);
              drawCrispRoundRect(ctx, eb.l, eb.t, lw, lh, 3);
              ctx.fillStyle = pal.labelBg;
              ctx.fill();
              ctx.strokeStyle = pal.hullStroke;
              ctx.lineWidth = 0.8;
              ctx.stroke();
              ctx.fillStyle = pal.muted;
              ctx.fillText(e.label, Math.round(mx), Math.round(my + 0.5));
            }
          }
        }
        ctx.restore();
      });

      // 4) Ultra-crisp High-DPI degree-scaled nodes (double-ring collar + soft elevation + kind glyph)
      const isDarkMode = document.documentElement.getAttribute("data-theme") === "dark";
      const ordered = [...nodes].sort((a, b) => a.degree - b.degree);
      ordered.forEach((n) => {
        const p = worldToScreen(n);
        const st = visualNodeState(n);
        const rad = Math.max(5.5, nodeRadius(n) * Math.min(1.18, Math.max(0.68, camera.scale)));
        const fill = (NODE_STYLES[n.kind] || { fill: "#44688e" }).fill;
        ctx.save();
        ctx.globalAlpha = st === "muted" ? 0.16 : 1;
        if (st === "selected" || st === "hovered") {
          ctx.beginPath();
          ctx.arc(p.x, p.y, rad + 5, 0, Math.PI * 2);
          ctx.fillStyle = st === "selected" ? "rgba(15, 118, 110, 0.14)" : "rgba(15, 118, 110, 0.08)";
          ctx.fill();
          ctx.beginPath();
          ctx.arc(p.x, p.y, rad + 3.5, 0, Math.PI * 2);
          ctx.strokeStyle = st === "selected" ? pal.selected : pal.hovered;
          ctx.lineWidth = 2;
          ctx.stroke();
        }
        // Subtle architectural shadow
        ctx.shadowColor = isDarkMode ? "rgba(0,0,0,0.45)" : "rgba(15,23,42,0.14)";
        ctx.shadowBlur = st === "selected" ? 10 : 6;
        ctx.shadowOffsetY = 1.5;
        // Clean outer collar ring
        ctx.beginPath();
        ctx.arc(p.x, p.y, rad + 1.4, 0, Math.PI * 2);
        ctx.fillStyle = pal.nodeStroke;
        ctx.fill();
        ctx.shadowBlur = 0;
        ctx.shadowOffsetY = 0;
        // Core filled node
        ctx.beginPath();
        ctx.arc(p.x, p.y, rad, 0, Math.PI * 2);
        ctx.fillStyle = fill;
        ctx.fill();
        // Crisp inner hairline rim
        ctx.beginPath();
        ctx.arc(p.x, p.y, Math.max(2, rad - 1), 0, Math.PI * 2);
        ctx.strokeStyle = "rgba(255,255,255,0.28)";
        ctx.lineWidth = 1;
        ctx.stroke();
        // Kind monogram glyph inside node when readable
        if (rad >= 8.5) {
          const glyph = NODE_GLYPHS[n.kind] || "";
          if (glyph) {
            ctx.font = `700 ${Math.min(11, Math.round(rad * 0.92))}px 'Cascadia Code', monospace`;
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.fillStyle = "#ffffff";
            ctx.fillText(glyph, p.x, p.y + 0.5);
          }
        }
        ctx.restore();
      });

      // 5) Crisp pixel-snapped bordered label tags (non-overlapping)
      const boxes = [];
      const prio = { selected: 4, hovered: 3, related: 2, normal: 1, muted: 0 };
      const labelOrder = [...nodes].sort((a, b) => prio[visualNodeState(b)] - prio[visualNodeState(a)] || b.degree - a.degree);
      labelOrder.forEach((n) => {
        const st = visualNodeState(n);
        if (!(st === "selected" || st === "hovered" || st === "related" || n.degree >= 4 || camera.scale > 1.0)) return;
        const p = worldToScreen(n);
        const rad = Math.max(5.5, nodeRadius(n) * Math.min(1.18, Math.max(0.68, camera.scale)));
        ctx.save();
        ctx.globalAlpha = st === "muted" ? 0.2 : 1;
        ctx.font = `${st === "selected" ? "700" : "600"} 12px 'Segoe UI', sans-serif`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        const txt = n.label.length > 26 ? `${n.label.slice(0, 24)}..` : n.label;
        const w = Math.ceil(ctx.measureText(txt).width) + 12;
        const h = 19;
        const box = { l: p.x - w / 2, r: p.x + w / 2, t: p.y + rad + 5, b: p.y + rad + 5 + h };
        const hit = boxes.some((o) => box.l < o.r + 4 && box.r > o.l - 4 && box.t < o.b + 3 && box.b > o.t - 3);
        if (!hit || st === "selected" || st === "hovered") {
          boxes.push(box);
          drawCrispRoundRect(ctx, box.l, box.t, w, h, 3);
          ctx.fillStyle = pal.labelBg;
          ctx.fill();
          ctx.strokeStyle = st === "selected" ? pal.selected : pal.hullStroke;
          ctx.lineWidth = st === "selected" ? 1.4 : 1;
          ctx.stroke();
          ctx.fillStyle = pal.fg;
          ctx.fillText(txt, Math.round(p.x), Math.round(box.t + h / 2 + 0.5));
        }
        ctx.restore();
      });
    }

    function hitNode(sx, sy) {
      for (let i = nodes.length - 1; i >= 0; i--) {
        const n = nodes[i];
        const p = worldToScreen(n);
        const rad = Math.max(7, nodeRadius(n) * Math.min(1.15, Math.max(0.65, camera.scale)) + 4);
        if (Math.hypot(sx - p.x, sy - p.y) <= rad) return n;
      }
      return null;
    }

    canvas.addEventListener("pointerdown", (e) => {
      if (window.fdaiTip) window.fdaiTip.hide();
      const r = canvas.getBoundingClientRect();
      const sx = e.clientX - r.left, sy = e.clientY - r.top;
      const hit = hitNode(sx, sy);
      canvas.setPointerCapture(e.pointerId);
      viewport.classList.add("is-dragging");
      if (hit) gesture = { mode: "node", id: hit.id, sx, sy, nx: hit.x, ny: hit.y, moved: false };
      else gesture = { mode: "pan", sx, sy, cx: camera.x, cy: camera.y, moved: false };
    });
    canvas.addEventListener("pointermove", (e) => {
      const r = canvas.getBoundingClientRect();
      const sx = e.clientX - r.left, sy = e.clientY - r.top;
      if (gesture) {
        const dx = sx - gesture.sx, dy = sy - gesture.sy;
        if (Math.hypot(dx, dy) > 3) gesture.moved = true;
        if (gesture.mode === "node") {
          const n = nodeById.get(gesture.id);
          if (n) { n.x = gesture.nx + dx / camera.scale; n.y = gesture.ny + dy / camera.scale; }
        } else {
          camera.x = gesture.cx + dx;
          camera.y = gesture.cy + dy;
        }
        draw();
      } else {
        const hit = hitNode(sx, sy);
        const nid = hit ? hit.id : null;
        if (nid !== hoveredId) { hoveredId = nid; canvas.style.cursor = nid ? "pointer" : "grab"; draw(); }
        if (window.fdaiTip) {
          if (hit) {
            const commNames = [
              "핵심 ObjectType · Resource",
              "15-에이전트 판테온",
              "규칙 · 정책 · 안전 관문",
              "텔레메트리 · 데이터 계통",
              "ActionType · 워크플로"
            ];
            const styleMeta = NODE_STYLES[hit.kind] || { label: hit.kind };
            const relEdges = edges.filter((ed) => enabledEdges.has(ed.kind) && (ed.source === hit.id || ed.target === hit.id));
            const tone = hit.kind === "action_type" || hit.kind === "workflow" ? "human"
              : hit.kind === "object_type" || hit.kind === "resource_type" ? "live"
              : hit.kind === "rule" || hit.kind === "signal_type" ? "sre" : "auto";
            window.fdaiTip.show({
              title: hit.label,
              value: `차수 ${hit.degree || relEdges.length}`,
              tone,
              body: `${commNames[hit.community] || "온톨로지"} · ${styleMeta.label} · 활성 관계 ${relEdges.length}건`,
              meta: "클릭하여 우측 상세 인스펙터 열기 · 드래그 이동 · 휠 확대/축소"
            }, { x: e.clientX, y: e.clientY });
          } else {
            window.fdaiTip.hide();
          }
        }
      }
    });
    canvas.addEventListener("pointerleave", () => {
      if (hoveredId) { hoveredId = null; draw(); }
      if (window.fdaiTip) window.fdaiTip.hide();
    });
    canvas.addEventListener("pointerup", (e) => {
      if (!gesture) return;
      const g = gesture;
      gesture = null;
      viewport.classList.remove("is-dragging");
      if (!g.moved) {
        selectedId = g.mode === "node" ? g.id : null;
        updateInspector();
        draw();
        if (g.mode === "node") {
          const kgAside = viewport.parentElement?.querySelector('[data-float-inspector="panel"]');
          if (kgAside && window.fdaiOpenInlineInspector) window.fdaiOpenInlineInspector(kgAside, canvas);
        } else if (!drawerPinned) {
          closeFloatingDrawer();
        }
      }
    });
    canvas.addEventListener("wheel", (e) => {
      if (!(e.ctrlKey || e.metaKey)) {
        showCanvasZoomHint(viewport);
        return;
      }
      e.preventDefault();
      hideCanvasZoomHint(viewport);
      const r = canvas.getBoundingClientRect();
      const sx = e.clientX - r.left, sy = e.clientY - r.top;
      const before = screenToWorld({ x: sx, y: sy });
      camera.scale = Math.max(0.4, Math.min(2.6, camera.scale * (e.deltaY < 0 ? 1.12 : 0.9)));
      camera.x = sx - before.x * camera.scale;
      camera.y = sy - before.y * camera.scale;
      draw();
    }, { passive: false });
    canvas.addEventListener("keydown", (e) => {
      if (e.key === "+" || e.key === "=") { camera.scale = Math.min(2.4, camera.scale * 1.15); draw(); }
      else if (e.key === "-") { camera.scale = Math.max(0.4, camera.scale / 1.15); draw(); }
      else if (e.key === "0" || e.key === "Home") { fit(); }
      else if (e.key === "ArrowLeft") { camera.x += 36; draw(); }
      else if (e.key === "ArrowRight") { camera.x -= 36; draw(); }
      else if (e.key === "ArrowUp") { camera.y += 36; draw(); }
      else if (e.key === "ArrowDown") { camera.y -= 36; draw(); }
    });
    if (typeof window.ResizeObserver === "function") {
      let kgRaf = 0;
      const kgRo = new ResizeObserver(() => {
        if (kgRaf) cancelAnimationFrame(kgRaf);
        kgRaf = requestAnimationFrame(() => { kgRaf = 0; fit(); });
      });
      kgRo.observe(viewport);
    }

    // Wire toolbar controls
    const dl = document.getElementById("fdaiOntologyKgDatalist");
    if (dl) {
      dl.replaceChildren(...nodes.map((n) => {
        const option = document.createElement("option");
        option.value = n.label;
        return option;
      }));
    }
    const searchInp = document.getElementById("fdaiOntologyKgSearch");
    const runFind = () => {
      const q = (searchInp?.value || "").trim().toLowerCase();
      if (!q) return;
      const m = nodes.find((n) => n.label.toLowerCase() === q) || nodes.find((n) => n.label.toLowerCase().includes(q));
      if (m) focusNode(m.id);
    };
    document.getElementById("fdaiOntologyKgFind")?.addEventListener("click", runFind);
    searchInp?.addEventListener("keydown", (e) => { if (e.key === "Enter") runFind(); });
    searchInp?.addEventListener("change", runFind);
    document.getElementById("fdaiOntologyKgZoomIn")?.addEventListener("click", () => { camera.scale = Math.min(2.4, camera.scale * 1.18); draw(); });
    document.getElementById("fdaiOntologyKgZoomOut")?.addEventListener("click", () => { camera.scale = Math.max(0.4, camera.scale / 1.18); draw(); });
    document.getElementById("fdaiOntologyKgFit")?.addEventListener("click", () => { selectedId = "ot:Resource"; updateInspector(); fit(); });
    document.querySelectorAll("[data-kg-edge-filter]").forEach((cb) => {
      cb.addEventListener("change", () => {
        const k = cb.getAttribute("data-kg-edge-filter");
        if (cb.checked) enabledEdges.add(k); else enabledEdges.delete(k);
        updateInspector();
        draw();
      });
    });

    // Re-fit when tab becomes visible or window resizes or theme changes
    const ro = new ResizeObserver(() => { if (viewport.getBoundingClientRect().width > 40) fit(); });
    ro.observe(viewport);
    const mo = new MutationObserver(() => draw());
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    updateInspector();
    window.requestAnimationFrame(() => fit());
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

