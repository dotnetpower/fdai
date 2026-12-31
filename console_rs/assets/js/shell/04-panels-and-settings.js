// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // Convert all 25 Group A (21) + Group B (4) panels to Full-Width Default + Right Floating Slide-Over Drawer
  function initFloatingInspectors() {
    const GROUP_A = new Set([
      "rules", "ontology", "architecture", "workflow-builder", "documents", "promotion-gates",
      "resources", "gpu", "change-history", "code-security", "vulnerability-risk", "configuration-baselines", "detection-readiness", "processes", "scheduler-runs",
      "agents", "pantheon", "agent-activity", "skills", "capabilities", "conversation-assurance", "rca"
    ]);
    const GROUP_B = new Set(["hil-queue", "incidents"]);
    const LEFT_COL_BY_CLASS = {
      "wb-3pane": "296px",
      "ag-act-3pane": "268px",
      "ag-const-grid": "248px",
      "graph-grid": "232px",
      "ag-catalog-wb": "230px",
      "gov-doc-3pane": "230px",
      "ops-facet-3col": "216px"
    };
    const ITEM_TRIGGER_SELECTOR = [
      "tbody tr",
      ".wb-item",
      ".graph-node",
      ".tree-node-btn",
      ".kanban-card",
      ".gov-rule-row",
      ".gov-ctrl-row",
      ".gov-doc-row",
      ".gov-gate-row",
      ".ag-card",
      ".ag-roster-row",
      ".ag-node",
      ".ag-tree-node",
      ".ag-org-node",
      ".ag-swim-chip",
      ".ag-ev-row",
      ".ag-cat-item",
      ".ov-res-chip",
      ".ov-res-row",
      ".ov-res-tile",
      ".gpu-node-card",
      ".ops-gpu-card",
      ".ops-cve-row",
      ".ops-drift-row",
      ".ops-det-cell",
      ".det-cell",
      ".ops-proc-row",
      ".ops-run-row",
      ".sl-eval-row",
      "[data-gnode-name]",
      "[data-rule-id]",
      "[data-ctrl-id]",
      "[data-control-id]",
      "[data-agent-id]",
      "[data-skill-id]",
      "[data-cap-id]",
      "[data-doc-id]",
      "[data-gate-id]",
      "[data-gpu-id]",
      "[data-cve-id]",
      "[data-drift-id]",
      "[data-proc-id]",
      "[data-run-id]",
      "[data-case-id]",
      "[data-eval-id]",
      "[data-res-id]",
      "[data-rca-node]",
      ".ops-slot-pill",
      "[data-sched-id]",
      ".ag-list-btn",
      ".ag-cnode",
      "[data-ag-pick]",
      "[data-org-node]"
    ].join(", ");

    document.querySelectorAll(".panel-view[data-panel-id]").forEach((panel) => {
      const pid = panel.getAttribute("data-panel-id") || "";
      const isA = GROUP_A.has(pid);
      const isB = GROUP_B.has(pid);
      if (!isA && !isB) return;

      const panelTitle = panel.getAttribute("data-panel-title") || pid;
      const candidates = Array.from(panel.querySelectorAll("aside, .ov-inspector-card, .gov-inspector")).filter((el) => {
        if (el.classList.contains("graph-tree") || el.classList.contains("facet-rail") || el.classList.contains("ops-facet-rail") || el.classList.contains("ag-left-rail") || el.classList.contains("settings-nav")) return false;
        const p = el.parentElement;
        if (!p) return false;
        const kids = Array.from(p.children).filter((c) => c.tagName !== "SCRIPT");
        return kids.length >= 2 && kids[kids.length - 1] === el;
      });

      candidates.forEach((aside) => {
        if (aside.classList.contains("lin-inspector") || aside.classList.contains("lin-explorer")) return;
        if (aside.getAttribute("data-float-inspector") === "panel") return;
        aside.setAttribute("data-float-inspector", "panel");
        const parent = aside.parentElement;
        if (parent) {
          const kids = Array.from(parent.children).filter((c) => c.tagName !== "SCRIPT");
          if (kids.length === 2) {
            parent.setAttribute("data-float-grid", "1col");
            parent.style.gridTemplateColumns = "minmax(0, 1fr)";
          } else if (kids.length >= 3) {
            parent.setAttribute("data-float-grid", "2col");
            let leftW = "240px";
            for (const [cls, w] of Object.entries(LEFT_COL_BY_CLASS)) {
              if (parent.classList.contains(cls)) { leftW = w; break; }
            }
            parent.style.gridTemplateColumns = `${leftW} minmax(0, 1fr)`;
          }
        }
        // Inject sticky floating header with pin + close button
        if (!aside.querySelector(".cs-float-inline-head")) {
          const head = document.createElement("div");
          head.className = "cs-float-inline-head";
          const label = aside.getAttribute("aria-label") || `${panelTitle} 상세`;
          head.innerHTML = `<span class="cs-float-inline-title">${escapeShellHtml(label)}</span><div class="cs-float-inline-actions"><button type="button" class="cs-btn cs-btn-sm cs-pin-btn" data-float-pin aria-pressed="false">핀 고정</button><button type="button" class="icon-btn" data-float-close aria-label="상세 패널 닫기">${ICONS.close}</button></div>`;
          head.querySelector("[data-float-pin]")?.addEventListener("click", toggleInspectorPin);
          head.querySelector("[data-float-close]")?.addEventListener("click", () => closeFloatingDrawer(false, { viaUi: true }));
          aside.prepend(head);
        }
        // Inject reopen toggle button in toolbar/center header (prefer .toolbar-inline inside .card-head to avoid orphan rows)
        const rawReopenHost = isB
          ? parent?.querySelector(".wb-center-head")
          : (parent?.closest(".graph-wb")?.querySelector(".graph-toolbar") || parent?.querySelector(".card-head, .wb-center-head, .ag-toolbar, .ov-res-bar") || panel.querySelector(".card-head, .graph-toolbar, .stat-strip"));
        const reopenHost = (rawReopenHost && rawReopenHost.classList.contains("card-head") && rawReopenHost.querySelector(":scope > .toolbar-inline")) || rawReopenHost;
        if (reopenHost && !reopenHost.querySelector(`[data-float-open-target="${pid}"]`)) {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "cs-btn cs-btn-sm cs-float-reopen-btn";
          btn.setAttribute("data-float-open-target", pid);
          btn.textContent = isB ? "AI 요약 · 상세" : "상세 패널 열기";
          btn.addEventListener("click", (e) => {
            e.stopPropagation();
            const liveAside = Array.from(panel.querySelectorAll('[data-float-inspector="panel"]')).find((a) => !a.closest("[hidden]")) || aside;
            openInlineInspector(liveAside, btn);
          });
          reopenHost.appendChild(btn);
        }
        // Group A: clicking any item/row/node/card opens this panel's floating right inspector
        if (isA && parent) {
          parent.addEventListener("click", (e) => {
            const target = e.target;
            if (!(target instanceof Element)) return;
            if (target.closest('[data-float-inspector="panel"]')) return;
            if (target.closest("[data-no-float-open]")) return;
            if (target.closest(".graph-toolbar, .svg-graph-controls, .onto-kg-toolbar, .seg-group, .search-wrap, [data-float-open-target], .gov-rail, .gov-rail-btn, [data-rule-rail], .cs-rail-collapse-btn, [data-rail-collapse], [data-cs-sev], [data-cs-lang], [data-cs-filter], [data-vr-sev], [data-bl-cat], [data-filter], select, input, a[href]")) return;
            if (target.closest(".wb-filter-chips") && !target.closest("[data-proc-id]")) return;
            if (target.closest(".wb-col-rail") && !target.closest("[data-node-id], [data-select-rule], [data-select-item], [data-res-id]")) return;
            // Inside Ontology KG canvas, pointerup handles node clicks cleanly (skip generic canvas click)
            if (target.tagName === "CANVAS") return;
            const hit = target.closest(ITEM_TRIGGER_SELECTOR);
            if (!hit) return;
            // Let the domain script update the inspector first (synchronous), then open floating drawer
            window.requestAnimationFrame(() => openInlineInspector(aside, hit));
          });
        }
      });
    });
  }
  let activeFloatItemId = null;

  // <fdai-float-actions>
  // Pure planner for the floating drawer's "next actions" block: the first valid link is the single
  // primary action, the rest stay as secondary links. Nothing valid is dropped; empty, duplicate
  // and script-scheme links are rejected.
  function planFloatDrawerActions(opts) {
    const o = opts && typeof opts === "object" ? opts : {};
    const src = Array.isArray(o.footerLinks) && o.footerLinks.length
      ? o.footerLinks
      : (o.href ? [{ href: o.href, label: o.hrefLabel || "관련 화면 열기 →" }] : []);
    const seen = new Set();
    const out = [];
    src.forEach((l) => {
      if (!l || typeof l !== "object") return;
      const href = String(l.href == null ? "" : l.href).trim();
      const label = String(l.label == null ? "" : l.label).trim();
      if (!href || !label) return;
      if (/^(javascript|data|vbscript):/i.test(href.replace(/\s+/g, ""))) return;
      const key = href + "|" + label;
      if (seen.has(key)) return;
      seen.add(key);
      out.push({ href, label, primary: out.length === 0 });
    });
    return out;
  }
  // </fdai-float-actions>

  function openFloatingDrawer(opts = {}) {
    const userGesture = isRecentUserGesture(opts);
    const suppressKey = currentDeepLinkSuppressKey();
    if (!userGesture) {
      if (isShellChatOpen()) return false;
      if (suppressKey && dismissedDeepLinkInspectorKeys.has(suppressKey)) return false;
    } else if (suppressKey) {
      dismissedDeepLinkInspectorKeys.delete(suppressKey);
    }
    if (chatOpen) toggleChatSidebar(false);
    yieldPinnedDrawer();
    const existingFloat = document.getElementById("fdaiFloatDrawer");
    const floatWasOpen = Boolean(existingFloat && !existingFloat.hidden);
    const prevFloatItemId = activeFloatItemId;
    if (!floatWasOpen || !lastFloatDrawerTrigger) lastFloatDrawerTrigger = captureFocusReturn(opts.triggerEl);
    if (opts.itemId) {
      activeFloatItemId = String(opts.itemId).trim();
      const wantPush = floatHistory.shouldPush(userGesture, floatWasOpen);
      const urlChanged = setSelectedItemInUrl(activeFloatItemId, { push: wantPush });
      floatHistory.recordOpen(wantPush && urlChanged === true, floatWasOpen);
    } else {
      activeFloatItemId = null;
      floatHistory.reset();
    }
    const { scrim, drawer } = ensureFloatDrawer();
    const t = document.getElementById("fdaiFloatDrawerTitle");
    const s = document.getElementById("fdaiFloatDrawerSub");
    const b = document.getElementById("fdaiFloatDrawerBadge");
    const bodyEl = document.getElementById("fdaiFloatDrawerBody");
    const footEl = document.getElementById("fdaiFloatDrawerFoot");
    const floatTitle = detailProse(opts.title || "상세 정보");
    const floatSub = detailProse(opts.subtitle || opts.meta || "");
    if (t) t.textContent = floatTitle;
    if (s) s.textContent = floatSub === floatTitle ? "" : floatSub;
    if (b) {
      if (opts.badgeText) {
        b.className = `cs-badge tone-${opts.badgeTone || "live"}`;
        b.innerHTML = `<span class="cs-dot"></span>${escapeShellHtml(detailCodeLabel(opts.badgeText, false))}`;
        b.hidden = false;
      } else b.hidden = true;
    }
    if (bodyEl) {
      if (opts.bodyHtml) {
        // fdai-ignore: fdai.js.inner-html reason=the only caller, buildSettingsDrawerBody, escapes every value
        bodyEl.innerHTML = opts.bodyHtml;
      } else {
        const escD = escapeShellHtml;
        const prose = detailProse(opts.body || "");
        const proseHtml = prose && prose !== floatTitle ? `<div class="drawer-summary-card">${escD(prose)}</div>` : "";
        const plan = planDetailFacts(opts.facts, {
          title: floatTitle,
          isEn: (document.documentElement.lang || "").toLowerCase().startsWith("en"),
        });
        const factsHtml = plan.facts.length
          ? `<div class="drawer-kv-grid">${plan.facts.map(([k, v]) => `<div class="drawer-kv-cell${v.length >= 26 ? " is-full" : ""}"><dt>${escD(k)}</dt><dd>${escD(v)}</dd></div>`).join("")}</div>`
          : "";
        const validTechFacts = (Array.isArray(opts.techFacts) ? opts.techFacts : [])
          .filter(([k, v]) => Boolean(String(k || "").trim()) && !detailIsEmpty(v))
          .concat(plan.tech);
        const techHtml = validTechFacts.length
          ? `<details class="drawer-tech-details"><summary><span>추적 참조 ID (${validTechFacts.length}건)</span><span class="drawer-tech-hint">펼쳐서 확인</span></summary><div class="drawer-tech-list">${validTechFacts.map(([k, v]) => `<div class="drawer-tech-row"><span>${escD(k)}</span><code class="cell-mono">${escD(v)}</code></div>`).join("")}</div></details>`
          : "";
        bodyEl.innerHTML = `${proseHtml}${factsHtml}${techHtml}`;
      }
    }
    const floatActions = planFloatDrawerActions(opts);
    const actionsEl = document.getElementById("fdaiFloatDrawerActions");
    if (actionsEl) {
      actionsEl.innerHTML = floatActions.length
        ? `<h4 class="drawer-block-title" id="fdaiFloatDrawerActionsTitle">다음 행동</h4><div class="drawer-next-list">${floatActions.map((l) => `<a class="cs-btn cs-btn-sm${l.primary ? " cs-btn-accent" : ""}" href="${escapeShellHtml(l.href)}">${escapeShellHtml(l.label)}</a>`).join("")}</div>`
        : "";
      actionsEl.hidden = floatActions.length === 0;
    }
    const floatCopyBtn = document.getElementById("fdaiFloatDrawerCopyLink");
    if (floatCopyBtn) floatCopyBtn.hidden = !activeFloatItemId;
    if (footEl) {
      // Footer anatomy matches the shared drawer: ask in chat + close. Links live in the actions block,
      // copy-link is a head tool, so there is one accent action at a time.
      const askPrompt = opts.askChatPrompt || (opts.title ? tUi(`${opts.title} 항목의 원인 자료와 권장 조치를 설명해 줘.`, `Explain the cause of ${opts.title} and what to do.`) : "");
      const ask = askPrompt ? `<button type="button" class="cs-btn cs-btn-sm${floatActions.length ? "" : " cs-btn-accent"}" id="fdaiFloatDrawerAsk">이 항목 채팅으로 질문</button>` : "";
      footEl.innerHTML = `<div class="toolbar-inline">${ask}<button type="button" class="cs-btn cs-btn-sm" id="fdaiFloatDrawerDismiss">닫기</button></div>`;
      document.getElementById("fdaiFloatDrawerDismiss")?.addEventListener("click", () => closeFloatingDrawer(false, { viaUi: true }));
      document.getElementById("fdaiFloatDrawerAsk")?.addEventListener("click", () => {
        const focusContext = opts.focusContext && typeof opts.focusContext === "object"
          ? opts.focusContext
          : {
              source_domain: activeDomain || "",
              source_panel: currentPanelId || "",
              entity_kind: inferFocusEntityKind(currentPanelId, opts.title, activeFloatItemId),
              entity_id: activeFloatItemId || "",
              display_title: opts.title || "",
              raw_reason: opts.rawReason || "",
            };
        window.fdaiOpenChatWithPrompt(askPrompt, { focusContext });
      });
    }
    scrim.hidden = false;
    drawer.hidden = false;
    syncInspectorPinState();
    if (bodyEl && (!floatWasOpen || prevFloatItemId !== activeFloatItemId)) bodyEl.scrollTop = 0;
    if (!floatWasOpen || !drawer.contains(document.activeElement)) {
      document.getElementById("fdaiFloatDrawerClose")?.focus();
    }
  }
  function setInlineInspectorContent(asideEl, nodes) {
    if (!asideEl) return;
    const head = asideEl.querySelector(":scope > .cs-float-inline-head");
    const items = Array.isArray(nodes) ? nodes.filter(Boolean) : (nodes ? [nodes] : []);
    if (head) {
      // Taking the header out for a moment drops its focus, so a refresh gives it back.
      const focused = head.contains(document.activeElement) ? document.activeElement : null;
      asideEl.replaceChildren(head, ...items);
      if (focused) focused.focus({ preventScroll: true });
    } else {
      asideEl.replaceChildren(...items);
    }
  }
  window.fdaiSetInlineInspectorContent = setInlineInspectorContent;
  window.fdaiAskChatWithContext = (promptOrOpts, focusContextArg) => {
    let promptText = "";
    let focusContext = focusContextArg;
    if (promptOrOpts && typeof promptOrOpts === "object") {
      const o = promptOrOpts;
      promptText = String(o.prompt || o.message || (o.title ? tUi(`'${o.title}' 항목의 현재 상태와 실측 근거를 분석해 줘.`, `Explain the current state of '${o.title}' and the evidence for it.`) : "")).trim();
      const baseFc = o.focusContext && typeof o.focusContext === "object" ? o.focusContext : {};
      const srcPanel = o.source_panel || baseFc.source_panel || currentPanelId || "";
      const dispTitle = o.title || o.display_title || baseFc.display_title || "";
      const entId = o.entity_id || baseFc.entity_id || "";
      focusContext = {
        source_domain: o.source_domain || baseFc.source_domain || activeDomain || "",
        source_panel: srcPanel,
        entity_kind: o.entity_kind || baseFc.entity_kind || inferFocusEntityKind(srcPanel, dispTitle, entId),
        entity_id: entId,
        audit_seq: o.audit_seq || baseFc.audit_seq || null,
        event_type: o.event_type || baseFc.event_type || "",
        actor: o.actor || baseFc.actor || "",
        display_title: dispTitle,
        observed_at: o.observed_at || baseFc.observed_at || "",
        raw_reason: o.reason || o.raw_reason || baseFc.raw_reason || "",
      };
    } else {
      promptText = String(promptOrOpts || "").trim();
    }
    if (!promptText) return;
    // Ask buttons only draft the question: sending costs a model call and saves a conversation, so the
    // operator reviews the text and presses send.
    window.fdaiOpenChatWithPrompt(promptText, { focusContext });
  };

  // Shared Table Sorting & Formula-Safe UTF-8 BOM CSV Export
  function csvSafeCell(raw) {
    let s = String(raw == null ? "" : raw).replace(/\r?\n/g, " ").trim();
    if (/^[=+\-@\t\r]/.test(s)) s = "'" + s;
    if (/[",]/.test(s)) return `"${s.replace(/"/g, '""')}"`;
    return s;
  }

  function parseSortableValue(cell) {
    if (!cell) return { num: NaN, str: "" };
    const explicit = cell.getAttribute("data-sort-val");
    const raw = explicit != null ? explicit : (cell.textContent || "").trim();
    const cleaned = raw.replace(/[₩$,%건회초분ms,]/g, "").trim();
    if (cleaned !== "" && /^-?\d+(\.\d+)?$/.test(cleaned)) {
      return { num: Number(cleaned), str: raw };
    }
    return { num: NaN, str: raw.toLowerCase() };
  }

  function initSortableTable(tableEl) {
    if (!tableEl || tableEl.dataset.fdaiSortBound === "1") return;
    tableEl.dataset.fdaiSortBound = "1";
    const headers = Array.from(tableEl.querySelectorAll("thead th[data-sort-key]"));
    headers.forEach((th) => {
      th.setAttribute("tabindex", "0");
      const runSort = () => {
        const tbody = tableEl.tBodies && tableEl.tBodies[0];
        if (!tbody) return;
        const colIdx = th.cellIndex;
        const cur = th.getAttribute("aria-sort");
        const nextDir = cur === "ascending" ? "descending" : "ascending";
        headers.forEach((h) => h.removeAttribute("aria-sort"));
        th.setAttribute("aria-sort", nextDir);
        // A table that shows one page of a longer list handles this event and sorts the whole list.
        const sortEvent = new CustomEvent("fdai:sort", {
          cancelable: true,
          detail: { key: th.getAttribute("data-sort-key"), dir: nextDir },
        });
        if (!tableEl.dispatchEvent(sortEvent)) return;
        const rows = Array.from(tbody.rows);
        rows.sort((ra, rb) => {
          const a = parseSortableValue(ra.cells[colIdx]);
          const b = parseSortableValue(rb.cells[colIdx]);
          let cmp = 0;
          const activeLocale = document.documentElement.lang === "en" ? "en" : "ko";
          if (!Number.isNaN(a.num) && !Number.isNaN(b.num)) cmp = a.num - b.num;
          else cmp = a.str.localeCompare(b.str, activeLocale);
          return nextDir === "ascending" ? cmp : -cmp;
        });
        rows.forEach((r) => tbody.appendChild(r));
      };
      th.addEventListener("click", runSort);
      th.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); runSort(); }
      });
    });
  }

  function exportTableCsv(tableEl, filename) {
    if (!tableEl) return;
    const headers = Array.from(tableEl.querySelectorAll("thead th")).map((th) => csvSafeCell(th.textContent || ""));
    const tbody = tableEl.tBodies && tableEl.tBodies[0];
    const rows = tbody ? Array.from(tbody.rows).filter((r) => !r.hidden && r.style.display !== "none") : [];
    const lines = [headers.join(",")];
    rows.forEach((r) => {
      const vals = Array.from(r.cells).map((td) => csvSafeCell(td.textContent || ""));
      lines.push(vals.join(","));
    });
    const blob = new Blob(["\uFEFF" + lines.join("\n")], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename || `fdai-export-${new Date().toISOString().slice(0, 10)}.csv`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    showToast(`표 데이터 ${rows.length}건을 CSV로 내보냈습니다.`);
  }

  document.addEventListener("click", (ev) => {
    const btn = ev.target && ev.target.closest ? ev.target.closest("button[data-csv-table]") : null;
    if (!btn) return;
    const sel = btn.getAttribute("data-csv-table");
    const tbl = sel ? document.querySelector(sel) : null;
    if (tbl) exportTableCsv(tbl, btn.getAttribute("data-csv-name") || undefined);
  });

  window.fdaiV1Table = {
    initSortable: initSortableTable,
    initAll: () => document.querySelectorAll("table[data-sortable]").forEach(initSortableTable),
    exportCsv: exportTableCsv,
    csvSafeCell,
  };
  window.fdaiShowToast = showToast;
  window.fdaiOpenFloatingDrawer = openFloatingDrawer;
  window.fdaiCloseFloatingDrawer = closeFloatingDrawer;

  // Phase 2: Collapsible Left Tree / Facet Rail ([◀ 접기] / [▶ 탐색 패널])
  function initCollapsibleLeftRails() {
    const RAIL_SELECTOR = ".graph-tree, .wb-col-list, .ops-facet-rail, .ag-left-rail, .facet-rail";
    document.querySelectorAll(".panel-view[data-panel-id]").forEach((panel) => {
      const pid = panel.getAttribute("data-panel-id") || "";
      const rails = Array.from(panel.querySelectorAll(RAIL_SELECTOR));
      rails.forEach((rail, idx) => {
        if (rail.hasAttribute("data-collapsible-left-rail")) return;
        const grid = rail.parentElement;
        if (!grid) return;
        const visibleKids = Array.from(grid.children).filter((c) => c.tagName !== "SCRIPT" && c.getAttribute("data-float-inspector") !== "panel");
        if (visibleKids.length < 2 || visibleKids[0] !== rail) return;
        rail.setAttribute("data-collapsible-left-rail", "true");
        const storeKey = `fdai-left-rail-collapsed:${pid}:${idx}`;
        const label = rail.getAttribute("aria-label") || rail.querySelector("strong")?.textContent?.trim() || "탐색 · 필터";
        const bar = document.createElement("div");
        bar.className = "cs-rail-collapse-bar";
        bar.innerHTML = `<span>${escapeShellHtml(label)}</span><button type="button" class="cs-rail-collapse-btn" data-rail-collapse aria-label="좌측 탐색 패널 접기">◀ 접기</button>`;
        rail.prepend(bar);

        const host = grid.closest(".graph-wb")?.querySelector(".graph-toolbar")
          || grid.querySelector(".ag-toolbar, .card-head")
          || panel.querySelector(".graph-toolbar, .stat-strip");
        let restoreBtn = null;
        let restoreBar = null;
        if (host) {
          restoreBtn = document.createElement("button");
          restoreBtn.type = "button";
          restoreBtn.className = "cs-btn cs-btn-sm cs-rail-restore-btn";
          restoreBtn.setAttribute("data-rail-restore", `${pid}:${idx}`);
          restoreBtn.textContent = `▶ ${label} 펼치기`;
          restoreBtn.hidden = true;
          host.prepend(restoreBtn);
        } else {
          // Dynamic workbenches (e.g. incidents, hil-queue) replace center pane children on render,
          // so mount a persistent slim restore bar directly before the grid.
          restoreBar = document.createElement("div");
          restoreBar.className = "cs-rail-restore-bar";
          restoreBar.setAttribute("data-rail-restore-bar", `${pid}:${idx}`);
          restoreBar.hidden = true;
          restoreBtn = document.createElement("button");
          restoreBtn.type = "button";
          restoreBtn.className = "cs-btn cs-btn-sm cs-rail-restore-btn";
          restoreBtn.setAttribute("data-rail-restore", `${pid}:${idx}`);
          restoreBtn.setAttribute("aria-label", `${label} 패널 펼치기`);
          restoreBtn.textContent = `▶ ${label} 펼치기`;
          const restoreHint = document.createElement("span");
          restoreHint.className = "cs-rail-restore-hint";
          restoreHint.textContent = "좌측 목록이 접혀 있습니다 · 클릭하여 다시 펼치기";
          restoreBar.append(restoreBtn, restoreHint);
          grid.before(restoreBar);
        }
        const applyCollapsed = (collapsed) => {
          if (collapsed) {
            if (!grid.dataset.prevGridCols && grid.style.gridTemplateColumns && grid.style.gridTemplateColumns !== "minmax(0, 1fr)") {
              grid.dataset.prevGridCols = grid.style.gridTemplateColumns;
            }
            grid.setAttribute("data-left-rail-collapsed", "true");
            grid.style.gridTemplateColumns = "minmax(0, 1fr)";
          } else {
            grid.setAttribute("data-left-rail-collapsed", "false");
            if (grid.dataset.prevGridCols) {
              grid.style.gridTemplateColumns = grid.dataset.prevGridCols;
            } else if (grid.style.gridTemplateColumns === "minmax(0, 1fr)" && grid.getAttribute("data-float-grid") === "2col") {
              grid.style.gridTemplateColumns = "";
            }
          }
          if (restoreBar) restoreBar.hidden = !collapsed;
          if (restoreBtn) restoreBtn.hidden = !collapsed;
          try { window.localStorage.setItem(storeKey, collapsed ? "1" : "0"); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
          window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
        };
        bar.querySelector("[data-rail-collapse]")?.addEventListener("click", () => applyCollapsed(true));
        restoreBtn?.addEventListener("click", () => applyCollapsed(false));
        try {
          if (window.localStorage.getItem(storeKey) === "1") applyCollapsed(true);
        } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      });
    });
  }

  // =========================================================================
  // Global Fullscreen Settings Navigation (/settings/* Single Source of Truth)
  // Records the last non-settings URL so the top-right Close (× ESC) button
  // always returns cleanly to the caller view without duplicate overlay state.
  // =========================================================================
  const SETTINGS_RETURN_URL_KEY = "fdai-last-non-settings-url";

  function recordReturnUrlBeforeSettings() {
    try {
      const cleanPath = (location.pathname || "/").replace(/\/+$/, "") || "/";
      if (cleanPath !== "/settings" && !cleanPath.startsWith("/settings/")) {
        sessionStorage.setItem(
          SETTINGS_RETURN_URL_KEY,
          `${location.pathname}${location.search}${location.hash}`
        );
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
  }

  document.addEventListener("click", (ev) => {
    const link = ev.target?.closest?.("a[href]");
    if (!link) return;
    const rawHref = link.getAttribute("href") || "";
    if (rawHref === "/settings" || rawHref.startsWith("/settings/") || rawHref.startsWith("/settings?")) {
      recordReturnUrlBeforeSettings();
    }
  }, true);

  function openSettingsOverlay(panelId, _triggerEl) {
    closeFloatingDrawer();
    const explorer = document.getElementById("fdaiExplorer");
    if (explorer && !explorerPinned) explorer.hidden = true;
    const targetPanel = (panelId && String(panelId).startsWith("settings-"))
      ? String(panelId)
      : "settings-general";
    const cleanPath = (location.pathname || "/").replace(/\/+$/, "") || "/";
    if (cleanPath === "/settings" || cleanPath.startsWith("/settings/")) {
      const navBtn = document.querySelector(`#slUnifiedNav [data-sl-nav="${targetPanel}"], .settings-nav [data-sl-nav="${targetPanel}"]`);
      if (navBtn) {
        navBtn.click();
      }
      return;
    }
    recordReturnUrlBeforeSettings();
    window.location.assign(panelUrl(targetPanel));
  }

  function closeSettingsOverlay(_force) {
    const closeBtn = document.getElementById("slCloseSettingsBtn");
    if (closeBtn) {
      closeBtn.click();
    }
  }

  window.fdaiOpenSettingsOverlay = openSettingsOverlay;
  window.fdaiCloseSettingsOverlay = closeSettingsOverlay;


  window.addEventListener("popstate", () => {
    dismissedDeepLinkInspectorKeys.clear();
    // Back/Forward is the source of truth: close a shared drawer whose item left the URL, without rewriting history.
    const popBd = document.getElementById("fdaiDrawerBackdrop");
    if (popBd && !popBd.hidden && (getSelectedItemFromUrl() || "") !== (activeDrawerItemId || "")) {
      closeDrawer({ fromHistory: true });
    }
    closeFloatingDrawer();
    const pid = panelFromLocation();
    if (pid && document.querySelector(`.panel-view[data-panel-id="${pid}"]`)) {
      activatePanel(pid);
      window.dispatchEvent(new CustomEvent("fdai:panelchange", { detail: { panelId: pid, url: location.pathname } }));
    }
    window.dispatchEvent(new CustomEvent("fdai:urlstatechange", {
      detail: { params: FdaiUrlState.get(), url: `${location.pathname}${location.search}${location.hash}`, source: "popstate" }
    }));
    window.dispatchEvent(new CustomEvent("fdai:selectionchange", {
      detail: { itemId: getSelectedItemFromUrl() || null, panelId: pid || currentPanelId, url: location.href, source: "popstate" }
    }));
  });
  window.addEventListener("hashchange", () => {
    closeFloatingDrawer();
    const m = location.hash.match(/tab=([a-z0-9-]+)/i);
    if (m) navigatePanel(m[1], true);
  });
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      openCommandPalette();
    } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "j") {
      e.preventDefault();
      toggleChatSidebar();
    } else if ((e.ctrlKey || e.metaKey) && e.key === ",") {
      e.preventDefault();
      const closeBtn = document.getElementById("slCloseSettingsBtn");
      if (closeBtn) closeBtn.click();
      else openSettingsOverlay("settings-general");
    } else if (e.key === "Tab") {
      // Modal detail panels keep keyboard focus inside; docked (non-modal) panels do not trap.
      const trapRoot = activeModalDetailRoot();
      const beside = trapRoot && trapRoot.getAttribute("data-detail-mode") === "docked";
      if (trapRoot && !beside && !isOtherDialogFocused(trapRoot)) {
        FdaiDetailPanelKit.trapTabKey(e, trapRoot, document.activeElement);
      }
    } else if (e.key === "Escape") {
      // One layer per Escape: skip when another handler already consumed this key press.
      if (e.defaultPrevented) return;
      const openAcMenu = document.querySelector(".cs-ac-menu:not([hidden])");
      if (openAcMenu) {
        if (typeof window.fdaiCloseAllResourceAutocompletes === "function") {
          window.fdaiCloseAllResourceAutocompletes();
        } else {
          openAcMenu.hidden = true;
        }
        e.preventDefault();
        return;
      }
      const cmd = document.getElementById("fdaiCmdBackdrop");
      if (cmd && !cmd.hidden) {
        cmd.hidden = true;
        document.getElementById("fdaiQuickJumpBtn")?.focus?.();
        e.preventDefault();
        return;
      }
      const helpPop = document.getElementById("fdaiPageHelpPop");
      if (helpPop && !helpPop.hidden) {
        helpPop.hidden = true;
        document.getElementById("fdaiPageHelpBtn")?.setAttribute("aria-expanded", "false");
        e.preventDefault();
        return;
      }
      // A dialog stacked above the detail panel owns this Escape through its own handler.
      if (isDetailLayerOpen() && isOtherDialogFocused(activeModalDetailRoot())) return;
      const fd = document.getElementById("fdaiFloatDrawer");
      if ((fd && !fd.hidden) || activeInlineInspector) { closeFloatingDrawer(false, { viaUi: true }); e.preventDefault(); return; }
      const bd = document.getElementById("fdaiDrawerBackdrop");
      if (bd && !bd.hidden) { closeDrawer({ viaUi: true }); e.preventDefault(); return; }
      if (chatOpen && !chatFullscreen && dockHistoryOpen) { dockHistoryOpen = false; syncChatVisibility(); e.preventDefault(); return; }
      if (chatFullscreen) { setChatFullscreen(false); e.preventDefault(); return; }
      if (chatOpen) { toggleChatSidebar(false); e.preventDefault(); }
    }
  });

  // Component-First Crisp 1:1 SVG Chart Reflow & Max-Font Scale Guard
  // Guarantees 12px <= rendered SVG text <= 16px across 1280px, 1440px, 1920px, 2560px & 390px
  function mapSvgPathD(d, mx, my) {
    const tokens = d.match(/[a-zA-Z]|[-+]?(?:\d*\.\d+|\d+)(?:[eE][-+]?\d+)?/g);
    if (!tokens) return d;
    let out = [];
    let cmd = "";
    let i = 0;
    const isCmd = (t) => /^[a-zA-Z]$/.test(t);
    while (i < tokens.length) {
      if (isCmd(tokens[i])) {
        cmd = tokens[i++];
        out.push(cmd);
        continue;
      }
      if (cmd === "M" || cmd === "L" || cmd === "T") {
        const x = parseFloat(tokens[i++]), y = parseFloat(tokens[i++]);
        out.push(`${mx(x).toFixed(1)},${my(y).toFixed(1)}`);
      } else if (cmd === "H") {
        out.push(mx(parseFloat(tokens[i++])).toFixed(1));
      } else if (cmd === "V") {
        out.push(my(parseFloat(tokens[i++])).toFixed(1));
      } else if (cmd === "Q" || cmd === "S") {
        const x1 = parseFloat(tokens[i++]), y1 = parseFloat(tokens[i++]);
        const x2 = parseFloat(tokens[i++]), y2 = parseFloat(tokens[i++]);
        out.push(`${mx(x1).toFixed(1)},${my(y1).toFixed(1)} ${mx(x2).toFixed(1)},${my(y2).toFixed(1)}`);
      } else if (cmd === "C") {
        const x1 = parseFloat(tokens[i++]), y1 = parseFloat(tokens[i++]);
        const x2 = parseFloat(tokens[i++]), y2 = parseFloat(tokens[i++]);
        const x3 = parseFloat(tokens[i++]), y3 = parseFloat(tokens[i++]);
        out.push(`${mx(x1).toFixed(1)},${my(y1).toFixed(1)} ${mx(x2).toFixed(1)},${my(y2).toFixed(1)} ${mx(x3).toFixed(1)},${my(y3).toFixed(1)}`);
      } else {
        out.push(tokens[i++]);
      }
    }
    return out.join(" ");
  }

  function snapshotChartSvgBase(svg) {
    if (!svg.hasAttribute("data-orig-vb")) {
      const vb = (svg.getAttribute("viewBox") || "").trim();
      const parts = vb.split(/[\s,]+/).map(Number);
      if (parts.length !== 4 || !parts[2] || !parts[3]) return false;
      svg.setAttribute("data-orig-vb", vb);
      svg.setAttribute("data-orig-vbw", String(parts[2]));
      svg.setAttribute("data-orig-vbh", String(parts[3]));
    }
    svg.querySelectorAll("g.forecast-marker").forEach((g) => {
      if (!g.hasAttribute("data-fg-cx")) {
        const c = g.querySelector("circle");
        if (c) {
          g.setAttribute("data-fg-cx", c.getAttribute("cx") || "0");
          g.setAttribute("data-fg-cy", c.getAttribute("cy") || "0");
        }
      }
    });
    svg.querySelectorAll("line, rect, circle, text, polyline, polygon, path").forEach((el) => {
      if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
      ["x", "y", "x1", "y1", "x2", "y2", "cx", "cy", "width", "height", "points", "d"].forEach((attr) => {
        const key = `data-o-${attr}`;
        if (!el.hasAttribute(key) && el.hasAttribute(attr)) {
          el.setAttribute(key, el.getAttribute(attr));
        }
      });
    });
    return true;
  }

  function reflowChartSvg1to1(svg) {
    if (svg._reflowing) return;
    if (!snapshotChartSvgBase(svg)) return;
    const vbW = parseFloat(svg.getAttribute("data-orig-vbw") || "0");
    const vbH = parseFloat(svg.getAttribute("data-orig-vbh") || "0");
    if (vbW < 300 || vbH < 100) return;
    const host = svg.parentElement;
    if (!host) return;
    const hcs = window.getComputedStyle(host);
    const padX = (parseFloat(hcs.paddingLeft) || 0) + (parseFloat(hcs.paddingRight) || 0)
      + (parseFloat(hcs.borderLeftWidth) || 0) + (parseFloat(hcs.borderRightWidth) || 0);
    const availW = Math.floor(host.getBoundingClientRect().width - padX);
    if (availW < 240) return;

    svg._reflowing = true;
    try {
      const targetW = availW > vbW * 1.01 ? availW : vbW;
      const targetH = availW > vbW * 1.01
        ? Math.round(vbH * Math.min(1.22, 1 + (availW - vbW) / 4200))
        : vbH;
      const padL = vbW <= 600 ? 54 : 46;
      const padR = 20;
      const kx = targetW > vbW ? (targetW - padL - padR) / Math.max(1, vbW - padL - padR) : 1;
      const ky = targetH / vbH;
      const mx = (x) => (x <= padL ? x : padL + (x - padL) * kx);
      const my = (y) => y * ky;

      svg.setAttribute("viewBox", `0 0 ${targetW} ${targetH}`);
      svg.style.width = "100%";
      svg.style.maxWidth = "none";
      svg.style.height = availW > vbW * 1.01 ? `${targetH}px` : "auto";
      svg.style.maxHeight = `${Math.round(targetH * 1.08)}px`;

      svg.querySelectorAll("g.forecast-marker").forEach((g) => {
        const ax = parseFloat(g.getAttribute("data-fg-cx") || "0");
        const ay = parseFloat(g.getAttribute("data-fg-cy") || "0");
        const dx = mx(ax) - ax;
        const dy = my(ay) - ay;
        g.setAttribute("transform", Math.abs(dx) < 0.2 && Math.abs(dy) < 0.2 ? "" : `translate(${dx.toFixed(1)}, ${dy.toFixed(1)})`);
      });

      svg.querySelectorAll("line").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const x1 = el.getAttribute("data-o-x1"), x2 = el.getAttribute("data-o-x2");
        const y1 = el.getAttribute("data-o-y1"), y2 = el.getAttribute("data-o-y2");
        if (x1 !== null) el.setAttribute("x1", mx(parseFloat(x1)).toFixed(1));
        if (x2 !== null) el.setAttribute("x2", mx(parseFloat(x2)).toFixed(1));
        if (y1 !== null) el.setAttribute("y1", my(parseFloat(y1)).toFixed(1));
        if (y2 !== null) el.setAttribute("y2", my(parseFloat(y2)).toFixed(1));
      });

      svg.querySelectorAll("circle").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const cx = el.getAttribute("data-o-cx"), cy = el.getAttribute("data-o-cy");
        if (cx !== null) el.setAttribute("cx", mx(parseFloat(cx)).toFixed(1));
        if (cy !== null) el.setAttribute("cy", my(parseFloat(cy)).toFixed(1));
      });

      svg.querySelectorAll("rect").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const ox = el.getAttribute("data-o-x"), oy = el.getAttribute("data-o-y");
        const ow = el.getAttribute("data-o-width"), oh = el.getAttribute("data-o-height");
        if (ox === null || ow === null) return;
        const x = parseFloat(ox), w = parseFloat(ow);
        if (w > vbW * 0.14) {
          const nx = mx(x);
          const nw = Math.max(1, mx(x + w) - nx);
          el.setAttribute("x", nx.toFixed(1));
          el.setAttribute("width", nw.toFixed(1));
        } else {
          const nw = targetW > vbW ? Math.min(Math.round(w * Math.min(1.45, Math.sqrt(kx))), 68) : w;
          const center = mx(x + w / 2);
          el.setAttribute("x", (center - nw / 2).toFixed(1));
          el.setAttribute("width", nw.toFixed(1));
        }
        if (oy !== null) el.setAttribute("y", my(parseFloat(oy)).toFixed(1));
        if (oh !== null) el.setAttribute("height", (parseFloat(oh) * ky).toFixed(1));
      });

      svg.querySelectorAll("text").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const ox = el.getAttribute("data-o-x"), oy = el.getAttribute("data-o-y");
        if (ox !== null) {
          const x = parseFloat(ox);
          const anchor = el.getAttribute("text-anchor") || "";
          const nx = (anchor === "end" && x <= padL) ? x : mx(x);
          el.setAttribute("x", nx.toFixed(1));
        }
        if (oy !== null) el.setAttribute("y", my(parseFloat(oy)).toFixed(1));
      });

      svg.querySelectorAll("polyline, polygon").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const op = el.getAttribute("data-o-points");
        if (!op) return;
        const mapped = op.trim().split(/\s+/).map((pair) => {
          const [px, py] = pair.split(",").map(Number);
          if (Number.isNaN(px) || Number.isNaN(py)) return pair;
          return `${mx(px).toFixed(1)},${my(py).toFixed(1)}`;
        }).join(" ");
        el.setAttribute("points", mapped);
      });

      svg.querySelectorAll("path").forEach((el) => {
        if (el.closest("defs") || el.closest("g.forecast-marker") || el.hasAttribute("data-ut-overlay")) return;
        const od = el.getAttribute("data-o-d");
        if (!od) return;
        el.setAttribute("d", mapSvgPathD(od, mx, my));
      });
    } finally {
      svg._reflowing = false;
    }
  }

  function capDiagramSvgScale(svg) {
    // The chat graph sets its own size for its zoom buttons.
    if (svg.classList.contains("ed-agui-svg")) return;
    const vb = (svg.getAttribute("viewBox") || "").trim().split(/[\s,]+/).map(Number);
    if (vb.length !== 4 || vb[2] < 300 || vb[3] < 100) return;
    if (!svg.hasAttribute("data-orig-vbw")) {
      svg.setAttribute("data-orig-vbw", String(vb[2]));
      svg.setAttribute("data-orig-vbh", String(vb[3]));
    }
    const vbW = parseFloat(svg.getAttribute("data-orig-vbw"));
    const vbH = parseFloat(svg.getAttribute("data-orig-vbh"));
    const zoom = parseFloat(svg.getAttribute("data-zoom") || "1");
    const baseCap = window.innerWidth >= 1680 ? 1.15 : 1.10;
    const cap = baseCap * zoom;
    svg.style.flex = "0 0 auto";
    svg.style.maxWidth = `${Math.round(vbW * cap)}px`;
    svg.style.maxHeight = `${Math.round(vbH * cap)}px`;
    svg.style.minHeight = `${Math.round(vbH * Math.min(1, zoom))}px`;
    svg.style.height = "auto";
    svg.style.margin = "0 auto";
    svg.style.display = "block";
    if (zoom <= 1) svg.style.width = "100%";
  }

  function isReflowableChartSvg(svg) {
    if (svg.classList.contains("main-chart-svg") || svg.classList.contains("sl-cal-svg")) return true;
    const aria = svg.getAttribute("aria-label") || "";
    return aria.includes("추이 차트") || aria.includes("누적 막대") || aria.includes("보정 곡선");
  }

