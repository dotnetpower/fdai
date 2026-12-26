    let summaryProbeSeq = 0;
    let summaryAbortCtrl = null;
    async function probeSummaryForBadges() {
      const live = window.fdaiV1Live;
      if (!live || !isLiveDataMode()) return;
      if (summaryAbortCtrl) {
        try { summaryAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
      summaryAbortCtrl = typeof AbortController === "function" ? new AbortController() : null;
      const mySeq = ++summaryProbeSeq;
      const res = await live.fetchJson("/api/v1/operations/summary", summaryAbortCtrl ? { signal: summaryAbortCtrl.signal } : undefined);
      if (mySeq !== summaryProbeSeq || !isLiveDataMode() || (res && res.aborted)) return;
      if (res.ok && res.data && (res.data.measurement_status === "measured" || res.data.measurement_status === "partial")) {
        hydrateSummaryBadges(res.data.data);
      } else {
        setHubBadge("hubBadgeIncidents", "-", "장애 대응 미측정");
        setHubBadge("hubBadgeSecurity", "-", "취약점 · 노출 위험 미측정");
        setHubBadge("hubBadgeHilQueue", "-", "승인 요청 미측정");
      }
      // Hydrate unified end-to-end observability closed-loop state (alerts, RCA, preventive gaps, unauthorized changes)
      try {
        const clRes = await live.fetchJson("/api/v1/operations/observability-closed-loop", summaryAbortCtrl ? { signal: summaryAbortCtrl.signal } : undefined);
        if (clRes && clRes.ok && clRes.data && clRes.data.measurement_status === "measured") {
          window.__fdaiObservabilityClosedLoop = clRes.data;
          const clSum = clRes.data.summary || {};
          if (typeof clSum.active_alerts === "number" && clSum.active_alerts > 0) {
            setHubBadge("hubBadgeAlertQuality", String(clSum.active_alerts), `활성 알림 ${clSum.active_alerts}건`);
          }
        }
      } catch (_clErr) {
        window.__fdaiReportDiag?.("operations-closed-loop", _clErr);
      }
    }

    window.fdaiAckOperationalAlert = async function fdaiAckOperationalAlert(alertId) {
      const cleanId = String(alertId || "").trim();
      if (!cleanId) return { ok: false, status: "invalid_alert_id" };
      const resp = await fetch("/api/v1/operations/observability-closed-loop/ack", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ alert_id: cleanId }),
      });
      const body = await resp.json().catch(() => ({}));
      if (resp.ok) { try { await probeSummaryForBadges(); } catch (_e) {} }
      return { ok: resp.ok, status: resp.status, body };
    };

    const OPS_QUERY_PANELS = new Set(["incidents", "hil-queue", "code-security", "vulnerability-risk", "configuration-baselines", "alert-quality"]);
    const opsQueryFilters = new Map();
    const opsQueryLocations = new Map();
    let opsAlertQualityRows = [];
    let opsAlertQualityData = null;

    function normalizeOpsFilter(value, kind) {
      const token = String(value || "").trim().toLowerCase().replace(/^scope:/, "");
      const aliases = kind === "severity"
        ? { "sev-1": "critical", "sev-2": "high", "sev-3": "medium", "sev-4": "low", clear: "low", "치명": "critical", "높음": "high", "보통": "medium", "낮음": "low" }
        : kind === "status"
          ? {
              active: "open",
              in_progress: "open",
              "조사 중": "open",
              "진행 중": "open",
              "대응 중": "open",
              "조사·대응 중": "open",
              "미해결": "open",
              closed: "resolved",
              "해결됨": "resolved",
              "해결 완료": "resolved",
              "승인 대기": "pending",
              "조치 대기": "pending",
              approve: "approved",
              "승인 기록됨": "approved",
              "거절/종결": "rejected",
              muted: "suppressed",
              "억제됨": "suppressed",
              "기준 이탈": "violated",
              "기준 일치": "compliant",
            }
          : {};
      return aliases[token] || token;
    }

    function matchesOpsQuery(panelId, row) {
      const filters = opsQueryFilters.get(panelId) || {};
      const facts = row.filterFacts || {};
      const values = {
        severity: facts.severity || row.rawSeverity || row.sev || row.sevCode || row.severity,
        status: facts.status || row.status || row.state || row.label,
      };
      const scopeValues = [facts.scope, row.rawSub, row.sub, row.rawResourceRef, row.rawResource, row.rawTarget, row.resource];
      if (normalizeOpsFilter(filters.scope, "scope") !== "all" && !matchesOpsScope(filters.scope, scopeValues)) return false;
      for (const key of ["severity", "status"]) {
        const wanted = normalizeOpsFilter(filters[key], key);
        if (wanted && wanted !== "all" && normalizeOpsFilter(values[key], key) !== wanted) return false;
      }
      const q = String(filters.q || "").trim().toLowerCase();
      return !q || [row.id, row.canonicalId, row.correlationId, row.rawTitle, row.title, row.humanTitle,
        row.summary, row.affectedText, row.resource, row.rawResource, row.rawResourceRef, row.repo, row.filePath, row.path,
        row.rule, row.ruleId, row.ruleLabelKo, row.reason, row.rec, row.rawRuleRef, row.rawRuleId, row.rawKey, row.rawTarget, row.action, row.sub,
        row.owner, row.linkedHil, row.status,
        row.rawAdv, row.tool, row.packageName, row.tierLabel, row.confLabel, row.severity,
        (row.agents || []).join(" "), (row.advisoryIds || []).join(" ")]
        .some((value) => String(value || "").toLowerCase().includes(q));
    }

    function renderOpsQueryPanel(panelId) {
      if (isLiveDataMode() && !hydratedPanels.has(panelId)) return;
      if (panelId === "alert-quality") {
        if (isLiveDataMode() && opsAlertQualityData) hydrateAlertQualityPanel(opsAlertQualityData);
        else if (!isLiveDataMode()) {
          document.querySelectorAll("#aqFindingsTableBody tr[data-aq-rule]").forEach((row) => {
            row.hidden = !matchesOpsQuery(panelId, { rule: row.getAttribute("data-aq-rule"), title: row.textContent });
          });
        }
      } else {
        OPS_PANEL_RENDERERS.get(panelId)?.();
      }
    }

    function writeOpsQueryFilters(panelId, changes) {
      const url = new URL(location.href);
      for (const [key, value] of Object.entries(changes)) {
        if (key === "scope") {
          url.searchParams.delete("sub");
          url.searchParams.delete("subscription");
        }
        if (value && value !== "all") url.searchParams.set(key, value);
        else url.searchParams.delete(key);
      }
      history.replaceState(history.state, "", `${url.pathname}${url.search}${url.hash}`);
      opsQueryLocations.set(panelId, `${url.pathname}${url.search}`);
      applyOpsUrlFilters(panelId);
      renderOpsQueryPanel(panelId);
    }

    const OPS_FILTER_SELECT_OPTIONS = {
      severity: [
        ["", "전체 심각도"],
        ["critical", "치명 (Critical)"],
        ["high", "높음 (High)"],
        ["medium", "보통 (Medium)"],
        ["low", "낮음 (Low)"],
      ],
      status: [
        ["", "전체 상태"],
        ["open", "진행 중 / 미해결"],
        ["pending", "조치 대기"],
        ["resolved", "해결 완료"],
        ["suppressed", "억제됨"],
      ],
    };

    /** Panels whose rows carry their own severity and status values. */
    const OPS_ROW_FILTER_LABELS = {
      severity: { critical: "치명 (Critical)", high: "높음 (High)", medium: "보통 (Medium)", low: "낮음 (Low)" },
      status: {
        violated: "기준 이탈", compliant: "기준 일치", abstained: "보류 (미확인)",
        open: "진행 중 / 미해결", pending: "조치 대기", resolved: "해결 완료", suppressed: "억제됨",
      },
    };

    /** Offers only the values the loaded rows have, and no filter at all when they have none. */
    function syncOpsRowFilterOptions(panelId, panel) {
      const rows = { "configuration-baselines": BASELINES, "alert-quality": opsAlertQualityRows }[panelId];
      if (!rows || !isLiveDataMode() || !hydratedPanels.has(panelId)) return;
      for (const key of ["severity", "status"]) {
        const select = panel.querySelector(`select[data-ops-query-key="${key}"]`);
        if (!select) continue;
        const present = opsPresentFilterOptions(rows.map((r) => normalizeOpsFilter(r.filterFacts?.[key], key)), OPS_ROW_FILTER_LABELS[key]);
        const options = [["", OPS_FILTER_SELECT_OPTIONS[key][0][1]], ...present.map(([v, label]) => [v, label === v ? hRes(v) : label])];
        if (select.dataset.opsOptions !== JSON.stringify(options)) {
          select.dataset.opsOptions = JSON.stringify(options);
          select.replaceChildren(...options.map(([val, txt]) => domEl("option", { attrs: { value: val }, text: txt })));
        }
        const field = select.closest(".cs-filter-field");
        if (field) field.style.display = present.length || opsQueryFilters.get(panelId)?.[key] ? "" : "none";
      }
    }

    function syncOpsFilterControls(panelId) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      const filters = opsQueryFilters.get(panelId) || {};
      const activeExtraCount = ["severity", "status", "scope"].filter((k) => Boolean((filters[k] || "").trim())).length;
      const activeAllFilterCount = ["severity", "status", "scope", "q"].filter((k) => Boolean((filters[k] || "").trim())).length;
      const isInboxWorkbench = panelId === "incidents" || panelId === "hil-queue";
      const isCollapsedDetails = !isInboxWorkbench;
      const collapseActiveCount = panelId === "alert-quality" ? activeAllFilterCount : activeExtraCount;
      let bar = panel.querySelector("[data-ops-query-filters]");
      if (!bar) {
        bar = domEl("div", {
          className: isInboxWorkbench ? "cs-inbox-filter-body cs-filter-row" : "cs-filter-collapse-body cs-filter-row",
          attrs: { "data-ops-query-filters": "", role: "group", "aria-label": "세부 목록 필터" },
        });
        const nativeSearchId = {
          incidents: "incSearchInput",
          "hil-queue": "hilSearchInput",
          "code-security": "csSearchInput",
          "vulnerability-risk": "vrSearchInput",
          "configuration-baselines": "blSearchInput",
        }[panelId];
        for (const [key, label] of [["severity", "심각도"], ["status", "상태"], ["scope", "범위"], ["q", "검색"]]) {
          let control = null;
          if (key === "q" && nativeSearchId) {
            control = document.getElementById(nativeSearchId);
          } else if (OPS_FILTER_SELECT_OPTIONS[key]) {
            control = domEl(
              "select",
              { className: "cs-select", attrs: { "aria-label": `${label} 필터` } },
              ...OPS_FILTER_SELECT_OPTIONS[key].map(([val, txt]) => domEl("option", { attrs: { value: val }, text: txt }))
            );
          } else {
            control = domEl("input", {
              type: "search",
              className: "cs-input",
              attrs: {
                maxlength: key === "scope" ? "120" : "160",
                "aria-label": `${label} 필터`,
                placeholder: key === "scope" ? "구독·리소스 범위..." : "키워드 검색...",
                ...(key === "scope" ? { "data-resource-autocomplete": "1" } : {}),
              },
            });
          }
          if (!control) continue;
          control.setAttribute("data-ops-query-key", key);
          const evName = control.tagName === "SELECT" ? "change" : "input";
          control.addEventListener(evName, () => writeOpsQueryFilters(panelId, { [key]: String(control.value || "").trim() }));
          if (!(key === "q" && nativeSearchId)) {
            const fieldCls = key === "scope" ? "cs-filter-field is-scope" : "cs-filter-field";
            bar.appendChild(domEl("label", { className: fieldCls }, domEl("span", { text: label }), control));
          }
        }
        const resetBtn = domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm cs-filter-reset-btn",
          text: "필터 초기화",
          attrs: { "data-ops-filter-reset": "", "data-no-float-open": "true", "data-action-surface": "none" },
          on: { click: () => writeOpsQueryFilters(panelId, { severity: "", status: "", scope: "", q: "" }) },
        });
        resetBtn.hidden = activeAllFilterCount === 0;
        bar.appendChild(resetBtn);
        const clearSearchId = { incidents: "incSearchClear", "hil-queue": "hilSearchClear", "code-security": "csSearchClear", "vulnerability-risk": "vrSearchClear", "configuration-baselines": "blSearchClear" }[panelId];
        if (clearSearchId) document.getElementById(clearSearchId)?.addEventListener("click", () => writeOpsQueryFilters(panelId, { q: "" }));
        const resetId = { "code-security": "csResetFiltersBtn", "vulnerability-risk": "vrResetFiltersBtn", "configuration-baselines": "blResetFiltersBtn" }[panelId];
        if (resetId) document.getElementById(resetId)?.addEventListener("click", () => writeOpsQueryFilters(panelId, { severity: "", status: "", scope: "", q: "" }));
        bar.appendChild(domEl("span", { className: "ops-muted", attrs: { "data-ops-filter-notice": "", role: "status" } }));
        const host = panel.querySelector(".wb-list-head") || panel;
        if (isInboxWorkbench) {
          bar.hidden = activeExtraCount === 0;
          const toggleLabel = domEl("span", { attrs: { "data-ops-filter-fold-label": "" }, text: activeExtraCount > 0 ? `세부 필터 (${activeExtraCount}개 적용)` : "세부 필터 (심각도 · 상태 · 범위)" });
          const toggleChevron = domEl("span", { attrs: { "data-ops-filter-fold-caret": "", "aria-hidden": "true" }, text: activeExtraCount > 0 ? "▴" : "▾" });
          const toggleBtn = domEl("button", {
            type: "button",
            className: "cs-inbox-filter-toggle",
            attrs: { "aria-expanded": String(activeExtraCount > 0), "data-ops-filter-fold-btn": "", "data-no-float-open": "true", "data-action-surface": "menu" },
            on: {
              click: () => {
                bar.hidden = !bar.hidden;
                const open = !bar.hidden;
                toggleBtn.setAttribute("aria-expanded", String(open));
                toggleChevron.textContent = open ? "▴" : "▾";
              },
            },
          }, toggleLabel, toggleChevron);
          const foldWrap = domEl("div", { className: "cs-inbox-filter-fold" }, toggleBtn, bar);
          host.appendChild(foldWrap);
        } else {
          const fmtSummaryTxt = (isOpen, cnt) => {
            const caret = isOpen ? "▴" : "▾";
            return cnt > 0 ? `세부 필터 (${cnt}개 적용) ${caret}` : `세부 필터 ${caret}`;
          };
          const summaryEl = domEl("summary", {
            attrs: { "data-ops-filter-collapse-summary": "", "data-no-float-open": "true", "data-action-surface": "none" },
            text: fmtSummaryTxt(collapseActiveCount > 0, collapseActiveCount),
          });
          const detailsEl = domEl("details", { className: "cs-filter-collapse", attrs: { "data-ops-filter-collapse": "" } }, summaryEl, bar);
          detailsEl.open = collapseActiveCount > 0;
          detailsEl.addEventListener("toggle", () => {
            const curFilters = opsQueryFilters.get(panelId) || {};
            const curExtra = ["severity", "status", "scope"].filter((k) => Boolean((curFilters[k] || "").trim())).length;
            const curAll = ["severity", "status", "scope", "q"].filter((k) => Boolean((curFilters[k] || "").trim())).length;
            const curCnt = panelId === "alert-quality" ? curAll : curExtra;
            summaryEl.textContent = fmtSummaryTxt(detailsEl.open, curCnt);
          });
          const aqHost = panelId === "alert-quality" ? document.getElementById("aqFilterCollapseHost") : null;
          const vrHost = panelId === "vulnerability-risk" ? document.getElementById("vrFilterCollapseHost") : null;
          const inlineHost = aqHost || vrHost;
          if (inlineHost) {
            inlineHost.replaceChildren(detailsEl);
            if (vrHost) {
              document.addEventListener("click", (ev) => {
                if (detailsEl.open && ev.target instanceof Node && !vrHost.contains(ev.target)) {
                  detailsEl.open = false;
                }
              });
              detailsEl.addEventListener("keydown", (ev) => {
                if (ev.key === "Escape" && detailsEl.open) {
                  ev.stopPropagation();
                  detailsEl.open = false;
                  summaryEl.focus();
                }
              });
            }
          } else {
            host.prepend(detailsEl);
          }
        }
      }
      const resetBtn = bar.querySelector("[data-ops-filter-reset]");
      if (resetBtn) resetBtn.hidden = activeAllFilterCount === 0;
      if (isCollapsedDetails) {
        const detailsEl = panel.querySelector("[data-ops-filter-collapse]");
        const summaryEl = panel.querySelector("[data-ops-filter-collapse-summary]");
        if (detailsEl && collapseActiveCount > 0 && !detailsEl.open && panelId !== "vulnerability-risk") {
          detailsEl.open = true;
        }
        if (summaryEl) {
          const caret = detailsEl && detailsEl.open ? "▴" : "▾";
          summaryEl.textContent = collapseActiveCount > 0 ? `세부 필터 (${collapseActiveCount}개 적용) ${caret}` : `세부 필터 ${caret}`;
        }
      }
      if (isInboxWorkbench) {
        const foldLabel = panel.querySelector("[data-ops-filter-fold-label]");
        const foldBtn = panel.querySelector("[data-ops-filter-fold-btn]");
        const foldCaret = panel.querySelector("[data-ops-filter-fold-caret]");
        if (foldLabel) {
          foldLabel.textContent = activeExtraCount > 0 ? `세부 필터 (${activeExtraCount}개 적용)` : "세부 필터 (심각도 · 상태 · 범위)";
        }
        if (activeExtraCount > 0 && bar.hidden) {
          bar.hidden = false;
          if (foldBtn) foldBtn.setAttribute("aria-expanded", "true");
          if (foldCaret) foldCaret.textContent = "▴";
        }
      }
      syncOpsRowFilterOptions(panelId, panel);
      panel.querySelectorAll("[data-ops-query-key]").forEach((input) => {
        const k = input.getAttribute("data-ops-query-key");
        const val = filters[k] || "";
        if (input.tagName === "SELECT" && val && !Array.from(input.options).some((opt) => opt.value === val)) {
          input.appendChild(domEl("option", { attrs: { value: val }, text: OPS_ROW_FILTER_LABELS[k]?.[val] || val }));
        }
        input.value = val;
      });
      if (panelId === "incidents") incQuery = filters.q || "";
      if (panelId === "hil-queue") hilQuery = filters.q || "";
      if (panelId === "code-security") csQuery = filters.q || "";
      if (panelId === "vulnerability-risk") vrQuery = filters.q || "";
      const clearId = { incidents: "incSearchClear", "hil-queue": "hilSearchClear" }[panelId];
      const clear = clearId ? document.getElementById(clearId) : null;
      if (clear) clear.hidden = !filters.q;
    }

    function applyOpsUrlFilters(panelId) {
      if (!OPS_QUERY_PANELS.has(panelId)) return;
      const params = new URLSearchParams(location.search);
      opsQueryFilters.set(panelId, {
        severity: params.get("severity") || "",
        status: params.get("status") || "",
        scope: params.get("scope") || params.get("sub") || params.get("subscription") || "",
        q: params.get("q") || "",
      });
      const route = `${location.pathname}${location.search}`;
      if (opsQueryLocations.get(panelId) !== route) {
        opsQueryLocations.set(panelId, route);
        if (panelId === "incidents") incFilter = "all";
        if (panelId === "hil-queue") hilFilter = "all";
        if (panelId === "code-security") { csSev = csLang = "all"; csPage = 1; }
        if (panelId === "vulnerability-risk") { vrTier = vrExp = vrConf = "all"; vrPage = 1; }
        if (panelId === "configuration-baselines") { blFilter = "all"; blPage = 1; }
        const scope = opsQueryFilters.get(panelId).scope;
        if (scope && normalizeOpsFilter(scope, "scope") !== normalizeOpsFilter(currentSub, "scope")) {
          currentSub = "all";
          const select = document.getElementById("opsSubFilter");
          if (select) select.value = "all";
        }
        const chipAttrs = { incidents: ["data-inc-filter"], "hil-queue": ["data-hil-filter"],
          "code-security": ["data-cs-sev", "data-cs-lang"], "vulnerability-risk": ["data-vr-tier", "data-vr-exp", "data-vr-conf"],
          "configuration-baselines": ["data-bl-filter"] }[panelId] || [];
        for (const attr of chipAttrs) {
          document.querySelectorAll(`[data-panel-id="${panelId}"] [${attr}]`).forEach((chip) => {
            const active = chip.getAttribute(attr) === "all";
            chip.classList.toggle("is-active", active);
            chip.setAttribute("aria-pressed", String(active));
          });
        }
      }
      syncOpsFilterControls(panelId);
      const notice = document.querySelector(`[data-panel-id="${panelId}"] [data-ops-filter-notice]`);
      if (notice) notice.textContent = "";
    }

    function prepareOpsDeepLink(panelId, hit) {
      if (!OPS_QUERY_PANELS.has(panelId)) return;
      if (!matchesOpsQuery(panelId, hit)) {
        opsQueryFilters.set(panelId, {});
        syncOpsFilterControls(panelId);
        const notice = document.querySelector(`[data-panel-id="${panelId}"] [data-ops-filter-notice]`);
        if (notice) notice.textContent = "선택 대상을 표시하기 위해 세부 필터를 완화했습니다. 원래 필터 조건은 유지됩니다.";
      }
      if (!matchesSub(hit.sub)) {
        currentSub = "all";
        const select = document.getElementById("opsSubFilter");
        if (select) select.value = "all";
      }
    }

    function applyDeepLinkSelection(panelId, rawItemId) {
      const targetId = String(rawItemId || "").trim();
      clearDeepLinkNotFound(panelId);
      if (!targetId) return false;
      let matched = false;
      const focusAfter = (selector) => {
        window.requestAnimationFrame(() => {
          const el = document.querySelector(selector);
          if (el) {
            Array.from(el.parentElement?.children || []).forEach((sibling) => {
              sibling.classList.remove("is-selected");
              if (sibling.hasAttribute("aria-selected")) sibling.setAttribute("aria-selected", "false");
            });
            el.classList.add("is-selected");
            el.setAttribute("aria-selected", "true");
            if (!el.hasAttribute("tabindex")) el.tabIndex = -1;
            highlightItemEl(el);
            el.scrollIntoView({ block: "center", behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
            el.focus({ preventScroll: true });
          }
        });
      };

      switch (panelId) {
        case "live": {
          const hit = LIVE_TILES.find((t) => matchesDeepLinkToken(targetId, [t.id, t.rawId, t.rawTarget, t.target, t.title]));
          if (hit) {
            matched = true;
            if (liveFilter !== "all") {
              liveFilter = "all";
              document.querySelectorAll("[data-live-filter]").forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-live-filter") === "all"));
              renderLiveTiles();
            }
            window.requestAnimationFrame(() => {
              const el = document.querySelector(`[data-tile-id="${CSS.escape(hit.id)}"]`);
              if (el) { highlightItemEl(el); el.click(); }
            });
          } else {
            const tickEls = Array.from(document.querySelectorAll("#liveTickerList li[data-ticker-id], #liveTickerList li[data-pulse-id]"));
            const tickHit = tickEls.find((li) => matchesDeepLinkToken(targetId, [li.getAttribute("data-ticker-id"), li.getAttribute("data-pulse-id"), li.getAttribute("data-audit-seq"), li.textContent]));
            if (tickHit) {
              matched = true;
              highlightItemEl(tickHit);
              tickHit.click();
            }
          }
          break;
        }
        case "gpu": {
          const hit = GPU_NODES.find((n) => matchesDeepLinkToken(targetId, [n.id, n.rawResourceRef, n.rawKey, n.model, n.sub]));
          if (hit) {
            matched = true;
            if (!matchesSub(hit.sub)) {
              currentSub = "all";
              const subSel = document.getElementById("opsSubFilter");
              if (subSel) subSel.value = "all";
            }
            selectedGpuId = hit.id;
            renderGpu();
            const sel = `[data-gpu-id="${CSS.escape(hit.id)}"]`;
            focusAfter(sel);
            openInlineInspectorPane(document.getElementById("gpuDetailPane"), document.querySelector(sel));
          }
          break;
        }
        case "incidents": {
          const hit = INCIDENTS.find((it) => {
            const histSeqs = (it.timeline || []).map((t) => t.seq).filter(Boolean);
            return matchesDeepLinkToken(targetId, [it.id, it.canonicalId, it.correlationId, it.lastSeq, it.rawResource, it.resource, it.title, ...histSeqs]);
          });
          if (hit) {
            matched = true;
            prepareOpsDeepLink(panelId, hit);
            if (!matchesSub(hit.sub)) currentSub = "all";
            incFilter = "all";
            incQuery = "";
            const inp = document.getElementById("incSearchInput");
            if (inp) inp.value = "";
            document.querySelectorAll("[data-inc-filter]").forEach((c) => {
              const on = c.getAttribute("data-inc-filter") === "all";
              c.classList.toggle("is-active", on);
              c.setAttribute("aria-pressed", String(on));
            });
            selectedIncId = hit.id;
            renderIncidents();
            const sel = `[data-inc-id="${CSS.escape(hit.id)}"]`;
            focusAfter(sel);
            openInlineInspectorPane(document.getElementById("incInspectorPane"), document.querySelector(sel));
          }
          break;
        }
        case "hil-queue": {
          const hitIdx = HIL_ITEMS.findIndex((it) => matchesDeepLinkToken(targetId, [it.id, it.rawKey, it.linkedInc, it.auditSeq, it.rawTarget, it.targetHuman, it.rawRuleId, it.title]));
          if (hitIdx >= 0) {
            const hit = HIL_ITEMS[hitIdx];
            matched = true;
            prepareOpsDeepLink(panelId, hit);
            if (!matchesSub(hit.sub)) currentSub = "all";
            hilFilter = "all";
            hilQuery = "";
            if (hitIdx >= 10) window._opsHilExpanded = true;
            const inp = document.getElementById("hilSearchInput");
            if (inp) inp.value = "";
            document.querySelectorAll("[data-hil-filter]").forEach((c) => {
              const on = c.getAttribute("data-hil-filter") === "all";
              c.classList.toggle("is-active", on);
              c.setAttribute("aria-pressed", String(on));
            });
            selectedHilId = hit.id;
            renderHilQueue();
            const sel = `[data-hil-id="${CSS.escape(hit.id)}"]`;
            focusAfter(sel);
            openInlineInspectorPane(document.getElementById("hilInspectorPane"), document.querySelector(sel));
          }
          break;
        }
        case "code-security": {
          const urlTab = String(new URLSearchParams(location.search || "").get("tab") || "").trim().toLowerCase();
          if (urlTab && urlTab !== "issues") {
            const csInsp = document.getElementById("csInspectorPane");
            if (csInsp && typeof window.fdaiCloseInlineInspector === "function") {
              window.fdaiCloseInlineInspector(csInsp);
            }
            break;
          }
          const hitIdx = CS_ISSUES.findIndex((it) => matchesDeepLinkToken(targetId, [it.id, it.rawAdv, ...(it.advisoryIds || []), it.repo, it.filePath, it.path, it.title]));
          if (hitIdx >= 0) {
            const hit = CS_ISSUES[hitIdx];
            matched = true;
            prepareOpsDeepLink(panelId, hit);
            csSev = "all";
            csLang = "all";
            csQuery = "";
            csPage = Math.floor(CS_ISSUES.filter((it) => matchesOpsQuery(panelId, it)).indexOf(hit) / CS_PAGE_SIZE) + 1;
            const csInp = document.getElementById("csSearchInput");
            if (csInp) csInp.value = "";
            document.querySelectorAll("[data-cs-sev]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-cs-sev") === "all"));
            document.querySelectorAll("[data-cs-lang]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-cs-lang") === "all"));
            selectedCsId = hit.id;
            if (typeof window.fdaiSwitchCsEntTab === "function") window.fdaiSwitchCsEntTab("issues");
            renderCodeSecurity();
            const sel = `[data-cs-id="${CSS.escape(hit.id)}"]`;
            focusAfter(sel);
            openInlineInspectorPane(document.getElementById("csInspectorPane"), document.querySelector(sel));
          }
          break;
        }
        case "vulnerability-risk": {
          const hitIdx = VR_ITEMS.findIndex((it) => matchesDeepLinkToken(targetId, [it.id, it.rawTargetId, it.resource, it.title]));
          if (hitIdx >= 0) {
            const hit = VR_ITEMS[hitIdx];
            matched = true;
            prepareOpsDeepLink(panelId, hit);
            vrTier = "all";
            vrExp = "all";
            vrConf = "all";
            vrQuery = "";
            vrPage = Math.floor(VR_ITEMS.filter((it) => matchesOpsQuery(panelId, it)).indexOf(hit) / VR_PAGE_SIZE) + 1;
            const vrInp = document.getElementById("vrSearchInput");
            if (vrInp) vrInp.value = "";
            selectedVrId = hit.id;
            renderVulnRisk();
            const sel = `[data-vr-id="${CSS.escape(hit.id)}"]`;
            focusAfter(sel);
            openInlineInspectorPane(document.getElementById("vrInspectorPane"), document.querySelector(sel));
          }
          break;
        }
        case "configuration-baselines": {
          const hitIdx = BASELINES.findIndex((b) => matchesDeepLinkToken(targetId, [b.id, b.rawRuleRef, b.rawResourceRef, b.humanTitle]));
          if (hitIdx >= 0) {
            const hit = BASELINES[hitIdx];
            matched = true;
            prepareOpsDeepLink(panelId, hit);
            blFilter = "all";
            if (blView === "baseline") document.querySelector('[data-bl-view="drift"]')?.click();
            blPage = Math.floor(Math.max(0, baselineVisibleRows().indexOf(hit)) / BL_PAGE_SIZE) + 1;
            selectedBlId = hit.id;
            renderBaselines();
            const sel = `[data-bl-id="${CSS.escape(hit.id)}"]`;
            focusAfter(sel);
            openInlineInspectorPane(document.getElementById("blInspectorPane"), document.querySelector(sel));
          }
          break;
        }
        case "alert-quality": {
          const alertRow = document.querySelector(`#aqLiveAlertsTableBody tr[data-alert-id="${CSS.escape(targetId)}"]`);
          if (alertRow) {
            matched = true;
            alertRow.click();
            focusAfter(`#aqLiveAlertsTableBody tr[data-alert-id="${CSS.escape(targetId)}"]`);
            break;
          }
          const target = opsAlertQualityRows.find((row) => matchesDeepLinkToken(targetId, [row.rule, row.pick]));
          if (target) {
            prepareOpsDeepLink(panelId, target);
            renderOpsQueryPanel(panelId);
          }
          const rows = Array.from(document.querySelectorAll("#aqFindingsTableBody tr"));
          const hit = rows.find((tr) => matchesDeepLinkToken(targetId, [tr.getAttribute("data-aq-rule"), tr.querySelector("[data-aq-pick]")?.getAttribute("data-aq-pick"), tr.textContent]));
          if (hit) {
            if (hit.hidden) {
              prepareOpsDeepLink(panelId, { rule: hit.getAttribute("data-aq-rule"), title: hit.textContent });
              renderOpsQueryPanel(panelId);
            }
            matched = true;
            highlightItemEl(hit);
            hit.click();
            focusAfter(`#aqFindingsTableBody tr[data-aq-rule="${CSS.escape(hit.getAttribute("data-aq-rule"))}"]`);
          }
          break;
        }
        case "detection-readiness": {
          const idx = DET_ROWS.findIndex((r) => matchesDeepLinkToken(targetId, [r.rawId, r.type, r.rawLimitation]));
          if (idx >= 0) {
            matched = true;
            detSel = { row: idx, col: DET_COLS[0] };
            renderDetectionMatrix();
            const sel = `#detMatrixBody tr:nth-child(${idx + 1})`;
            focusAfter(sel);
            openInlineInspectorPane(document.getElementById("detDetailPane"), document.querySelector(sel));
          }
          break;
        }
        case "workflow-apps": {
          const hitIdx = WF_CARDS.findIndex((c) => matchesDeepLinkToken(targetId, [c.id, c.rawSlug, c.title, c.meta]));
          if (hitIdx >= 0) {
            const hit = WF_CARDS[hitIdx];
            matched = true;
            wfMode = "all";
            wfStageFilter = "all";
            wfQuery = "";
            wfPage = Math.floor(hitIdx / WF_PAGE_SIZE) + 1;
            const wfInp = document.getElementById("wfSearchInput");
            if (wfInp) wfInp.value = "";
            renderWfKanban();
            const wfId = hit.id || hit.title;
            window.requestAnimationFrame(() => {
              const el = document.querySelector(`[data-wf-id="${CSS.escape(wfId)}"]`);
              if (el) { highlightItemEl(el); el.click(); }
            });
          }
          break;
        }
        case "processes": {
          const hitId = Object.keys(PROCESSES).find((pid) => {
            const p = PROCESSES[pid];
            return matchesDeepLinkToken(targetId, [pid, p.correlationId, p.target, p.workflow, p.title]);
          });
          if (hitId) {
            matched = true;
            selectedProcId = hitId;
            renderProcesses();
            const sel = `[data-proc-id="${CSS.escape(hitId)}"]`;
            focusAfter(sel);
            openInlineInspectorPane(document.getElementById("procMetaPane"), document.querySelector(sel));
          }
          break;
        }
        case "scheduler-runs": {
          let found = null;
          for (const lane of SCHED_LANES) {
            for (const slot of (lane.allSlots || lane.slots || [])) {
              if (matchesDeepLinkToken(targetId, [slot.id, slot.rawId, lane.task])) {
                found = { task: lane.task, slot };
                break;
              }
            }
            if (found) break;
          }
          if (found) {
            matched = true;
            const fEl = document.getElementById("schedTaskFilter");
            if (fEl) fEl.value = "all";
            selectedSched = found;
            renderScheduler();
            const sel = `[data-sched-id="${CSS.escape(found.slot.id)}"]`;
            focusAfter(sel);
            openInlineInspectorPane(document.getElementById("schedInspectorPane"), document.querySelector(sel));
          }
          break;
        }
        case "background-tasks": {
          const hit = BG_TASKS.find((t) => matchesDeepLinkToken(targetId, [t.id, t.summary]));
          if (hit) {
            matched = true;
            window.requestAnimationFrame(() => {
              const el = document.querySelector(`[data-bg-id="${CSS.escape(hit.id)}"]`);
              if (el) { highlightItemEl(el); el.click(); }
            });
          }
          break;
        }
        default:
          break;
      }

      if (!matched) {
        showDeepLinkNotFound(panelId, targetId);
        if (panelId === "incidents") loadLinkedIncident(targetId);
      }
      if (OPS_QUERY_PANELS.has(panelId)) syncOpsFilterControls(panelId);
      return matched;
    }

    /** Reads one incident that the list leaves out, such as a record that became a finding. */
    async function loadLinkedIncident(targetId) {
      if (!isLiveDataMode() || opsLinkedIncident.asked === targetId) return;
      opsLinkedIncident.asked = targetId;
      const res = await window.fdaiV1Live?.fetchJson?.(`/api/v1/operations/incidents?limit=5&q=${encodeURIComponent(targetId)}`);
      const payload = res?.data?.data && typeof res.data.data === "object" ? res.data.data : res?.data;
      const item = (Array.isArray(payload?.items) ? payload.items : [])
        .find((it) => matchesDeepLinkToken(targetId, [it.correlation_id, it.canonical_incident_id, it.canonical_incident_number]));
      if (!item || activePanelId() !== "incidents" || getUrlSelectedItem() !== targetId) return;
      opsLinkedIncident.item = item;
      hydrateIncidentsPanel(opsLinkedIncident.list);
      applyDeepLinkSelection("incidents", targetId);
    }

    const opsAppliedDeepLinkKeys = new Set();
    const opsPanelDataSig = new Map();
    function hydrateOperationsPanel(panelId, envelope) {
      const opts = (arguments.length > 2 && arguments[2] && typeof arguments[2] === "object") ? arguments[2] : {};
      if (!isLiveDataMode()) return;
      if (!envelope || typeof envelope !== "object") {
        if (!opts.fromPulse) clearPanelForLive(panelId, "운영 API 응답 없음 (미측정)");
        return;
      }
      const st = envelope.measurement_status || envelope.measurement_state || "not-measured";
      if (st !== "measured" && st !== "partial") {
        if (!opts.fromPulse) {
          hydratedPanels.delete(panelId);
          clearPanelForLive(panelId, "미측정 (0 대체 금지)");
        }
        return;
      }
      const d = (panelId === "change-requests" || panelId === "change-calendar")
        ? (envelope.data && typeof envelope.data === "object" ? envelope.data : envelope)
        : envelope.data;
      if (!d || typeof d !== "object") {
        hydratedPanels.delete(panelId);
        clearPanelForLive(panelId, "수집된 데이터 없음 (미측정)");
        return;
      }
      applyOpsUrlFilters(panelId);
      hydratedPanels.add(panelId);
      if (panelId === "code-security" || panelId === "vulnerability-risk") {
        hydratedPanels.add("code-security");
        hydratedPanels.add("vulnerability-risk");
      }
      switch (panelId) {
        case "live": hydrateLivePanel(d); break;
        case "gpu": hydrateGpuPanel(d); break;
        case "incidents": hydrateIncidentsPanel(d); break;
        case "hil-queue": hydrateHilPanel(d); break;
        case "code-security":
        case "vulnerability-risk": hydrateSecurityPanels(d); break;
        case "configuration-baselines": hydrateBaselinesPanel(d); break;
        case "alert-quality": hydrateAlertQualityPanel(d); break;
        case "detection-readiness": hydrateDetectionReadinessPanel(d); break;
        case "workflow-apps": hydrateWorkflowAppsPanel(d); break;
        case "processes": hydrateProcessesPanel(d); break;
        case "scheduler-runs": hydrateSchedulerPanel(d); break;
        case "background-tasks": hydrateBgTasksPanel(d); break;
        default: break;
      }
      const deepItem = getUrlSelectedItem();
      const deepKey = deepItem ? `${panelId}::${deepItem}` : "";
      const suppressDeepOpen =
        Boolean(opts && opts.fromPulse) ||
        Boolean(window.fdaiIsChatOpen && window.fdaiIsChatOpen()) ||
        Boolean(window.fdaiIsDeepLinkInspectorSuppressed && window.fdaiIsDeepLinkInspectorSuppressed(panelId, deepItem)) ||
        Boolean(deepKey && opsAppliedDeepLinkKeys.has(deepKey));
      if (deepItem && panelId === activePanelId() && !suppressDeepOpen) {
        opsAppliedDeepLinkKeys.add(deepKey);
        applyDeepLinkSelection(panelId, deepItem);
      }
      if (OPS_QUERY_PANELS.has(panelId)) syncOpsFilterControls(panelId);
      if (!opts || !opts.fromPulse) triggerActivePanelShimmer(panelId, false);
      window.fdaiTip?.enhance?.(document);
    }

    function activePanelId() {
      if (typeof window.fdaiResolvePanelFromLocation === "function") {
        const fromUrl = window.fdaiResolvePanelFromLocation();
        if (fromUrl) return fromUrl;
      }
      const visible = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      if (visible) return visible.getAttribute("data-panel-id") || "live";
      const match = location.hash.match(/tab=([a-z0-9-]+)/i);
      return (match && match[1]) || "live";
    }

    function updateLiveStreamBadge(stateLabel, text, tone) {
      const badge = document.getElementById("liveStreamStatusBadge");
      if (!badge) return;
      badge.className = `cs-badge tone-${safeTone(tone)}`;
      badge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(String(text ?? "")));
      badge.setAttribute("data-measurement-state", stateLabel);
    }

    function updateLiveMeasurementBar(stateLabel, endpoint, detailText, tone, sourceLabel, panelId, fullTip) {
      const bar = document.getElementById("opsLiveMeasurementBar");
      const badge = document.getElementById("opsLiveMeasurementBadge");
      const detail = document.getElementById("opsLiveMeasurementDetail");
      const ep = document.getElementById("opsLiveMeasurementEndpoint");
      const retryBtn = document.getElementById("opsLiveRetryBtn");
      const trySampleBtn = document.getElementById("opsTrySampleBtn");
      if (!bar) return;
      if (!isLiveDataMode()) {
        bar.hidden = true;
        if (retryBtn) retryBtn.hidden = true;
        if (trySampleBtn) trySampleBtn.hidden = true;
        return;
      }
      bar.hidden = false;
      bar.setAttribute("data-measurement-state", stateLabel);
      bar.setAttribute("data-measurement-source", sourceLabel || "");
      bar.setAttribute("data-measurement-panel", panelId || activePanelId());
      if (badge) {
        badge.className = `cs-badge tone-${safeTone(tone)}`;
        const label = stateLabel === "loading"
          ? "실제 운영 데이터 조회 중…"
          : stateLabel === "measured"
            ? "실제 운영 데이터 연결됨"
            : stateLabel === "partial"
              ? "일부 운영 데이터 연결됨"
              : stateLabel === "error"
                ? "운영 서비스 연결 오류"
                : "데이터 수집 대기 중 (0 대체 금지)";
        badge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(label));
      }
      if (detail) {
        detail.textContent = detailText;
        detail.setAttribute("data-ut-tip", fullTip || detailText || "");
      }
      if (ep) {
        ep.textContent = endpoint;
        ep.hidden = true;
      }
      if (badge && endpoint) {
        badge.setAttribute("data-ut-title", "데이터 연결 상태");
        badge.setAttribute("data-ut-meta", endpoint);
      }
      const showRecovery = stateLabel === "error" || stateLabel === "not-measured";
      if (retryBtn) retryBtn.hidden = !showRecovery;
      if (trySampleBtn) trySampleBtn.hidden = !showRecovery;
    }

    function stopLiveSse() {
      if (liveEventSource) {
        try { liveEventSource.close(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
        liveEventSource = null;
      }
      if (liveAgeTimer) {
        clearInterval(liveAgeTimer);
        liveAgeTimer = null;
      }
      setStreamingVisual(false);
    }

    function applyLiveStreamFrameToTiles(payload) {
      const defaultSub = liveKnownSubs[0] || "미지정";
      const liveIncidents = normalizeLiveIncidents(payload.incidents);
      liveActiveIncidentCount = liveIncidents.filter((inc) => {
        const st = String(inc?.state || inc?.projected_state || inc?.lifecycle_state || inc?.status || "").toLowerCase();
        return st !== "resolved" && st !== "closed";
      }).length;
      const incomingAtMs = payload.latest_event_at ? (Date.parse(payload.latest_event_at) || 0) : 0;
      const incomingSeq = typeof payload.latest_audit_seq === "number" ? payload.latest_audit_seq : 0;
      const ev1h = typeof payload.events_last_1h === "number" ? payload.events_last_1h : 0;
      const ev24h = typeof payload.events_last_24h === "number" ? payload.events_last_24h : 0;
      const hasNewerEvent = (incomingAtMs > 0 && incomingAtMs > liveLastSeenEventAtMs)
        || (incomingSeq > 0 && incomingSeq > liveLastSeenAuditSeq);
      const genuineDelta = liveSseFirstFrameApplied && !(ev1h === 0 && ev24h === 0) && hasNewerEvent;
      if (incomingAtMs > liveLastSeenEventAtMs) liveLastSeenEventAtMs = incomingAtMs;
      if (incomingSeq > liveLastSeenAuditSeq) liveLastSeenAuditSeq = incomingSeq;
      liveSseFirstFrameApplied = true;

      const nextTiles = buildLiveTilesFromPayload(payload, defaultSub);
      if (!nextTiles.length) {
        updateLiveTileSyncNotice({ deltaCount: 0, latestEventAt: payload.latest_event_at, events1h: ev1h, events24h: ev24h });
        return;
      }

      const prevById = new Map(LIVE_TILES.map((t) => [t.id, t]));
      const hadExisting = LIVE_TILES.length > 0;
      const changedIds = [];
      let structuralChange = nextTiles.length !== LIVE_TILES.length;
      nextTiles.forEach((nt, idx) => {
        const old = prevById.get(nt.id);
        if (
          !old ||
          old.status !== nt.status ||
          old.title !== nt.title ||
          old.reason !== nt.reason ||
          old.eventAt !== nt.eventAt ||
          old.stage !== nt.stage ||
          LIVE_TILES[idx]?.id !== nt.id
        ) {
          structuralChange = true;
          if (hadExisting && genuineDelta) changedIds.push(nt.id);
        }
      });

      if (structuralChange || !hadExisting) {
        replaceArray(LIVE_TILES, nextTiles);
        syncLiveTileFilterLabels();
        renderLiveTiles();
        /* Shimmer ONLY genuinely changed or newly arrived tiles (zero fake rotation shimmer!) */
        if (genuineDelta) {
          changedIds.slice(0, 6).forEach((id) => {
            const el = document.querySelector(`#liveTileWall [data-tile-id="${CSS.escape(id)}"]`);
            if (el) shimmerPulse(el, 1400);
          });
        }
      }
      updateLiveTileSyncNotice({
        deltaCount: genuineDelta ? changedIds.length : 0,
        latestEventAt: payload.latest_event_at,
        events1h: ev1h,
        events24h: ev24h,
      });
    }

    function startLiveSse() {
      stopLiveSse();
      if (livePaused) {
        updateLiveStreamBadge("paused", "자동 갱신 일시정지", "sre");
        const freshBadge = document.getElementById("liveTileFreshnessBadge");
        if (freshBadge) {
          freshBadge.className = "cs-badge tone-sre";
          freshBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("갱신 일시정지"));
        }
        return;
      }
      const live = window.fdaiV1Live;
      if (!isLiveDataMode()) {
        updateLiveStreamBadge("sample", "Sample 시연 스트림 · 46.8/s · 지연 84ms", "live");
        const freshBadge = document.getElementById("liveTileFreshnessBadge");
        if (freshBadge) {
          freshBadge.className = "cs-badge tone-neutral";
          freshBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("Sample 시연"));
        }
        return;
      }
      if (!live || document.hidden || activePanelId() !== "live") {
        return;
      }
      sseErrorCount = 0;
      if (!liveAgeTimer) {
        liveAgeTimer = setInterval(tickLiveRelativeAges, 1000);
      }
      lastLiveSseFrameSig = "";
      liveSseFirstFrameApplied = false;
      const handleFrame = (payload) => {
        if (!isLiveDataMode() || !payload || typeof payload !== "object") return;
        if (document.hidden || activePanelId() !== "live") return;
        if (sseErrorCount > 0) {
          showToast("실시간 SSE 스트림 재연결이 복구되었습니다.");
        }
        sseErrorCount = 0;
        const st = payload.measurement_status || payload.measurement_state || "not-measured";
        if (st === "measured") {
          liveSseTickCount += 1;
          lastLiveSseRxAt = Date.now();
          lastLiveSseLatencyMs = typeof payload.db_latency_ms === "number" ? payload.db_latency_ms : lastLiveSseLatencyMs;
          setStreamingVisual(true);
          const c = payload.counts;
          updateLiveStreamBadge("measured", "실시간 연결됨", "live");
          const streamBadgeEl = document.getElementById("liveStreamStatusBadge");
          if (streamBadgeEl) {
            const latDesc = typeof lastLiveSseLatencyMs === "number"
              ? ` · 응답 ${lastLiveSseLatencyMs >= 1000 ? `${(lastLiveSseLatencyMs / 1000).toFixed(1)}초` : `${Math.round(lastLiveSseLatencyMs)}ms`}`
              : "";
            streamBadgeEl.title = `실시간 데이터 연결 정상 (${liveSseTickCount}회 수신${latDesc})`;
          }

          const dropEl = document.getElementById("liveDroppedFrames");
          if (dropEl) {
            const serverDropped = typeof payload.dropped_frames === "number" ? payload.dropped_frames : 0;
            const totalDropped = serverDropped + liveSseDroppedCount;
            dropEl.textContent = totalDropped === 0
              ? `정상 (${liveSseTickCount}회 수신)`
              : `재연결 ${totalDropped}회 (${liveSseTickCount}회 수신)`;
          }

          /* Wave 4 R032: Diff-gate heavy DOM/tile/source-health updates by frame signature */
          const recent5m = Array.isArray(payload.recent_5m_buckets) ? payload.recent_5m_buckets : [];
          const normalizedSrcHealth = normalizeLiveSourceHealth(payload);
          const srcHash = normalizedSrcHealth
            .map((s) => `${s.source_id}:${s.status}:${s.coverage}:${s.updated_at}`)
            .join(",");
          const incidentCountSig = c?.incidents ?? normalizeLiveIncidents(payload.incidents).length;
          const stepMs = liveHeatmapRange === "day" ? 300000 : 1800000;
          const nowMs = payload.server_now_utc ? Date.parse(payload.server_now_utc) : Date.now();
          const curSlotMs = Math.floor((Number.isFinite(nowMs) ? nowMs : Date.now()) / stepMs) * stepMs;
          const rtHead = Array.isArray(payload.realtime_resources) && payload.realtime_resources[0]
            ? `${payload.realtime_resources[0].resource_id || ""}:${payload.realtime_resources[0].observed_at || ""}`
            : "";
          const recent5mSum = recent5m.reduce((acc, b) => acc + (Number(b?.total) || 0), 0);
          const frameSig = [
            payload.latest_audit_seq ?? "",
            payload.latest_event_at ?? "",
            payload.events_last_1h ?? 0,
            payload.events_last_24h ?? 0,
            c?.hil_pending ?? "",
            incidentCountSig,
            c?.observed_resources ?? "",
            c?.realtime_resources ?? "",
            rtHead,
            recent5m.length,
            recent5mSum,
            srcHash,
          ].join("|");
          const hasDataDelta = frameSig !== lastLiveSseFrameSig;
          const slotRolled = curSlotMs > liveHeatmapLastNowSlotMs;

          if (!hasDataDelta && !slotRolled) {
            tickLiveRelativeAges();
            const syncNoticeEl = document.getElementById("liveTileSyncNotice");
            const syncMono = syncNoticeEl?.querySelector(".ops-mono");
            if (syncMono && /연결/.test(syncMono.textContent || "")) {
              syncMono.textContent = "실시간 연결 정상";
            }
            return;
          }
          lastLiveSseFrameSig = frameSig;
          shimmerPulse(document.getElementById("liveStreamStatusBadge"), 1150);

          updateLiveDataFreshnessBadge(payload.latest_event_at, payload.events_last_1h, payload.events_last_24h);

          if (c && typeof c === "object") {
            const obsEl = document.getElementById("liveObservedCount");
            if (obsEl && typeof c.observed_resources === "number") {
              obsEl.textContent = `${c.observed_resources.toLocaleString()}개 (연결 관계 ${(c.observed_links || 0).toLocaleString()}건)`;
            }
            const rLbl = document.getElementById("liveActiveRulesLabel");
            if (rLbl) rLbl.textContent = "승인 대기";
            const rulesEl = document.getElementById("liveActiveRulesCount");
            if (rulesEl && typeof c.hil_pending === "number") {
              rulesEl.textContent = `${c.hil_pending.toLocaleString()}건`;
            }
          }

          /* Merge live 5m buckets into heatmap and keep NOW last box aligned & pulsing */
          if (liveHeatmapState.isLive) {
            let hmChanged = false;
            if (recent5m.length) {
              const dayBySlot = new Map((liveHeatmapState.dayBuckets || []).map((b) => [b.slot_utc, Object.assign({}, b)]));
              recent5m.forEach((b) => {
                if (!b || !b.slot_utc) return;
                const prev = dayBySlot.get(b.slot_utc);
                if (!prev || prev.total !== b.total || prev.hil !== b.hil || prev.deny !== b.deny) {
                  dayBySlot.set(b.slot_utc, b);
                  hmChanged = true;
                }
              });
              liveHeatmapState.dayBuckets = Array.from(dayBySlot.values());
              const weekBySlot = new Map((liveHeatmapState.weekBuckets || []).map((b) => [b.slot_utc, Object.assign({}, b)]));
              const roll30m = new Map();
              recent5m.forEach((b) => {
                const ms = Date.parse(String(b.slot_utc || ""));
                if (!Number.isFinite(ms)) return;
                const slot30 = new Date(Math.floor(ms / 1800000) * 1800000).toISOString().replace(".000Z", "Z");
                const agg = roll30m.get(slot30) || { slot_utc: slot30, total: 0, shadow: 0, hil: 0, deny: 0 };
                agg.total += Number(b.total) || 0;
                agg.shadow += Number(b.shadow) || 0;
                agg.hil += Number(b.hil) || 0;
                agg.deny += Number(b.deny) || 0;
                roll30m.set(slot30, agg);
              });
              roll30m.forEach((agg, k) => {
                const prev = weekBySlot.get(k);
                if (!prev || agg.total > prev.total) {
                  weekBySlot.set(k, agg);
                  hmChanged = true;
                }
              });
              liveHeatmapState.weekBuckets = Array.from(weekBySlot.values());
            }
            if (hmChanged || slotRolled) {
              renderLiveHeatmap(liveHeatmapState.weekBuckets || [], liveHeatmapState.topTarget, {
                dayBuckets: liveHeatmapState.dayBuckets || [],
                anchorAt: payload.server_now_utc || new Date().toISOString(),
                latestEventAt: payload.latest_event_at || liveHeatmapState.latestEventAt,
                emptyMessage: liveHeatmapState.emptyMessage,
              });
            }
            const nowCell = document.querySelector('#liveHeatmapGrid [data-hm-now="1"]');
            if (nowCell) shimmerPulse(nowCell, 950);
          }

          tickLiveRelativeAges();
          if (normalizedSrcHealth.length) {
            renderLiveSourceHealth(normalizedSrcHealth, { detectDelta: true });
          }
          applyLiveStreamFrameToTiles(payload);
        } else if (st === "partial") {
          setStreamingVisual(true);
          updateLiveStreamBadge("partial", "실시간 연결됨 · 일부 수집기 점검 필요", "sre");
        } else {
          setStreamingVisual(false);
          updateLiveStreamBadge("not-measured", "실시간 연결됨 · 데이터 대기 중", "neutral");
        }
      };
      let myEs = null;
      const safeHandleFrame = (payload) => {
        if (myEs && liveEventSource !== myEs) return;
        handleFrame(payload);
      };
      const es = live.openSse("/api/v1/operations/live/stream", safeHandleFrame, () => {
        if (myEs && liveEventSource !== myEs) return;
        sseErrorCount += 1;
        liveSseDroppedCount += 1;
        const dropEl = document.getElementById("liveDroppedFrames");
        if (dropEl) dropEl.textContent = `재연결 대기 (${liveSseDroppedCount}회)`;
        if (sseErrorCount >= 3) {
          stopLiveSse();
          updateLiveStreamBadge("not-measured", "실시간 연결 중단 · 새로고침으로 재연결", "neutral");
          return;
        }
        if (!livePaused && isLiveDataMode()) {
          updateLiveStreamBadge("not-measured", `실시간 재연결 중 (${sseErrorCount}/3)`, "sre");
        }
      });
      if (es) {
        myEs = es;
        liveEventSource = es;
        const parseAndHandle = (ev) => {
          if (liveEventSource !== myEs) return;
          try {
            handleFrame(JSON.parse(ev.data));
          } catch (_e) {
            liveSseDroppedCount += 1;
          }
        };
        es.addEventListener("snapshot", parseAndHandle);
        es.addEventListener("tick", parseAndHandle);
        es.addEventListener("heartbeat", parseAndHandle);
      }
    }

    let opsProbeSeq = 0;
    let opsActiveAbortCtrl = null;
    const opsPanelFetchedAt = new Map();
    const OPS_PANEL_TTL_MS = 4000;
    async function probeActivePanelApi(forcedPanelId, opts = {}) {
      const live = window.fdaiV1Live;
      const panelId = forcedPanelId || activePanelId();
      if (!isLiveDataMode()) {
        updateLiveMeasurementBar("sample", "", "", "neutral", "sample", panelId);
        return;
      }
      if (!live) return;
      const lastFetched = opsPanelFetchedAt.get(panelId) || 0;
      if (!opts.force && hydratedPanels.has(panelId) && Date.now() - lastFetched < OPS_PANEL_TTL_MS) {
        return;
      }
      if (opsActiveAbortCtrl) {
        try { opsActiveAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
      opsActiveAbortCtrl = typeof AbortController === "function" ? new AbortController() : null;
      const seq = ++opsProbeSeq;
      const linkedAlert = panelId === "alert-quality" ? getUrlSelectedItem() : "";
      const url = `${PANEL_API_MAP[panelId] || "/api/v1/operations/summary"}${linkedAlert ? `?alert=${encodeURIComponent(linkedAlert)}` : ""}`;
      const panelEl = document.querySelector(`.panel-view[data-panel-id="${CSS.escape(panelId)}"]`);
      if (panelEl) opsSetBusy(panelEl, true);
      if (!opts.fromPulse && (!hydratedPanels.has(panelId) || opts.force)) {
        updateLiveMeasurementBar("loading", url, "실측 운영 데이터를 조회하는 중입니다…", "neutral", "", panelId);
      }
      try {
        const request = opsActiveAbortCtrl ? { signal: opsActiveAbortCtrl.signal } : {};
        if (opts.fresh) Object.assign(request, { fresh: true, cache: "reload" });
        const res = await live.fetchJson(url, request);
        if (seq !== opsProbeSeq || !isLiveDataMode() || activePanelId() !== panelId) return;
        if (res && res.aborted) return;
        if (res && res.ok && res.data) {
          opsPanelFetchedAt.set(panelId, Date.now());
          const st = res.data.measurement_status || res.data.measurement_state || "not-measured";
          const src = res.data.source || "";
          if (opts.fromPulse && hydratedPanels.has(panelId) && (st === "measured" || st === "partial")) {
            let nextSig = "";
            try {
              const bodyPayload = res.data.data && typeof res.data.data === "object" ? res.data.data : res.data;
              nextSig = JSON.stringify([st, src, bodyPayload]);
            } catch (_e) {
              nextSig = "";
            }
            if (nextSig && opsPanelDataSig.get(panelId) === nextSig) {
              return;
            }
            if (nextSig) opsPanelDataSig.set(panelId, nextSig);
          } else if (st === "measured" || st === "partial") {
            try {
              const bodyPayload = res.data.data && typeof res.data.data === "object" ? res.data.data : res.data;
              opsPanelDataSig.set(panelId, JSON.stringify([st, src, bodyPayload]));
            } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
          }
          if (st === "measured") {
            const msg = src === "postgres-direct"
              ? "운영 데이터 정상 연결 · 미수집 항목 0 대체 금지"
              : "운영 데이터 정상 연결";
            const msgTip = src === "postgres-direct"
              ? "실제 운영 데이터 조회가 완료되었습니다. 수집되지 않은 값은 0으로 대체하지 않고 미수집으로 구분 표시합니다."
              : "실제 운영 데이터 소스에 정상 연결되었습니다.";
            hydrateOperationsPanel(panelId, res.data, { fromPulse: Boolean(opts.fromPulse) });
            if (!opts.fromPulse && typeof restoreOpsUrlStateForPanel === "function") restoreOpsUrlStateForPanel(panelId);
            updateLiveMeasurementBar("measured", url, msg, "live", src, panelId, msgTip);
            return res.data;
          } else if (st === "partial") {
            hydrateOperationsPanel(panelId, res.data, { fromPulse: Boolean(opts.fromPulse) });
            if (!opts.fromPulse && typeof restoreOpsUrlStateForPanel === "function") restoreOpsUrlStateForPanel(panelId);
            const sh = Array.isArray(res.data.source_health) ? res.data.source_health : [];
            const okSrc = sh.filter((x) => /ok|healthy|ready|measured|정상|완료/i.test(String(x?.status || x?.state || ""))).length;
            const unmSrc = Math.max(0, sh.length - okSrc);
            const partialMsg = sh.length
              ? `부분 관측 · 연결 ${okSrc} · 미수집 ${unmSrc}`
              : "일부 수집기 연결 · 미수집 0 대체 금지";
            const partialTip = sh.length
              ? `부분 관측 범위: 연결 소스 ${okSrc}개 · 지연/미수집 ${unmSrc}개 (미수집 소스는 0으로 대체하지 않습니다).`
              : "일부 수집기만 연결되어 있으며 미수집 소스는 0으로 대체하지 않습니다.";
            updateLiveMeasurementBar("partial", url, partialMsg, "sre", src, panelId, partialTip);
            return res.data;
          } else {
            hydratedPanels.delete(panelId);
            const nmReason = String(res.data.reason || "").trim().toLowerCase();
            const isChangeTableMissing = nmReason.includes("table_unavailable");
            const isDbUnconfigured = !nmReason || nmReason === "database_unconfigured" || nmReason === "postgres_unreachable";
            const clearMsg = isChangeTableMissing
              ? "변경 관리 원장 미초기화: 미측정 경계 유지 (0 대체 금지)"
              : (isDbUnconfigured
                ? "운영 제어 서비스 및 DB 미연결: 미측정 (0 대체 금지)"
                : "실측 운영 데이터 미수집: 미측정 경계 유지 (0 대체 금지)");
            const barTitle = isChangeTableMissing
              ? "변경 원장 미초기화 · 미측정 경계 유지"
              : (isDbUnconfigured
                ? "DB 미연결 · 미측정 경계 유지"
                : "미수집 · 미측정 경계 유지");
            const barTip = isChangeTableMissing
              ? "변경 관리 원장 테이블이 아직 초기화되지 않아 미측정 경계를 유지합니다 (0 대체 금지)."
              : (isDbUnconfigured
                ? "운영 제어 서비스 및 DB가 미연결 상태이며 미측정 항목을 0으로 대체하지 않습니다."
                : "아직 수집된 실측 데이터가 없으며 미측정 항목을 0으로 대체하지 않습니다.");
            clearPanelForLive(panelId, clearMsg);
            updateLiveMeasurementBar("not-measured", url, barTitle, "neutral", src, panelId, barTip);
          }
        } else {
          hydratedPanels.delete(panelId);
          const codeTxt = res && res.status ? `HTTP ${res.status}` : "네트워크 단절";
          clearPanelForLive(panelId, `운영 API 응답 오류 (${codeTxt}): 다시 시도하거나 샘플 체험으로 확인하세요.`);
          updateLiveMeasurementBar("error", url, `운영 API 응답 불가 (${codeTxt}): 안전 차단 미측정 경계 유지.`, "sec", "", panelId);
        }
      } catch (err) {
        if (seq !== opsProbeSeq || !isLiveDataMode() || activePanelId() !== panelId) return;
        console.warn("[fdai-ops] panel probe/hydrate error:", panelId, err);
        hydratedPanels.delete(panelId);
        clearPanelForLive(panelId, "운영 데이터 조회 중 일시적 오류가 발생했습니다. 안전 경계를 유지합니다.");
        updateLiveMeasurementBar("error", url, "운영 데이터 조회 중 일시적 오류: 다시 시도를 눌러 재연결하세요.", "sec", "", panelId);
      } finally {
        if (panelEl) opsSetBusy(panelEl, false);
      }
    }

    document.getElementById("opsLiveRetryBtn")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget;
      flashBtnFeedback(btn, "재조회 중…", 1200);
      opsPanelFetchedAt.delete(activePanelId());
      probeActivePanelApi(activePanelId(), { force: true });
      if (activePanelId() === "live" && !livePaused) startLiveSse();
    });
    document.getElementById("opsTrySampleBtn")?.addEventListener("click", switchToSampleMode);
    document.getElementById("liveRefreshNowBtn")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget;
      flashBtnFeedback(btn, "갱신 요청됨 ✓", 1600);
      opsPanelFetchedAt.delete("live");
      probeActivePanelApi("live", { force: true });
      if (!livePaused && isLiveDataMode()) startLiveSse();
      showToast("실시간 모니터링 현황을 새로고침했습니다.");
    });

    const pauseBtn = document.getElementById("livePauseBtn");
    if (pauseBtn) {
      pauseBtn.addEventListener("click", () => {
        livePaused = pauseBtn.getAttribute("aria-pressed") !== "true";
        pauseBtn.setAttribute("aria-pressed", String(livePaused));
        pauseBtn.textContent = livePaused ? "자동 갱신 재개" : "자동 갱신 일시정지";
        if (livePaused) {
          stopLiveSse();
          updateLiveStreamBadge("paused", "자동 갱신 일시정지", "sre");
        } else {
          startLiveSse();
        }
      });
    }

    document.querySelectorAll('[data-panel-id="alert-quality"] svg rect[data-ut-title]').forEach((rect) => {
      rect.addEventListener("focus", () => {
        if (!window.fdaiTip) return;
        const box = rect.getBoundingClientRect();
        window.fdaiTip.show({
          title: rect.getAttribute("data-ut-title") || "",
          val: rect.getAttribute("data-ut-val") || "",
          meta: rect.getAttribute("data-ut-meta") || "",
          tone: rect.getAttribute("data-ut-tone") || "auto",
          x: box.left + box.width / 2,
          y: box.top,
        });
      });
      rect.addEventListener("blur", () => window.fdaiTip?.hide?.());
    });

    const onOpsPanelChange = (ev) => {
      if (typeof window.fdaiCloseFloatingDrawer === "function") window.fdaiCloseFloatingDrawer();
      const nextPanelId = ev && ev.detail && ev.detail.panelId ? ev.detail.panelId : activePanelId();
      applyOpsUrlFilters(nextPanelId);
      if (isLiveDataMode() && !hydratedPanels.has(nextPanelId)) {
        clearPanelForLive(nextPanelId, "실측 데이터 조회 중...");
      } else {
        ensurePanelRendered(nextPanelId);
        renderOpsQueryPanel(nextPanelId);
        const deepItem = getUrlSelectedItem();
        if (deepItem) applyDeepLinkSelection(nextPanelId, deepItem);
      }
      if (nextPanelId === "live") {
        startLiveSse();
      } else {
        stopLiveSse();
        if (guestLogSource) {
          if (guestLogDialog?.open) guestLogDialog.close();
          updateGuestLogReview(null, null);
          opsPanelFetchedAt.delete("live");
        }
      }
      probeActivePanelApi(nextPanelId);
      window.fdaiTip?.enhance?.(document);
    };
    window.addEventListener("hashchange", onOpsPanelChange);
    window.addEventListener("popstate", onOpsPanelChange);
    window.addEventListener("fdai:panelchange", onOpsPanelChange);
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) stopLiveSse();
      else if (activePanelId() === "live") startLiveSse();
    });
    window.addEventListener("fdai:session-restored", () => {
      if (!document.hidden && activePanelId() === "live") startLiveSse();
    });
    let lastSyncedOpsMode = isLiveDataMode() ? "live" : "sample";
    function syncOpsDataModeChange() {
      const nextMode = isLiveDataMode() ? "live" : "sample";
      if (nextMode === lastSyncedOpsMode) return;
      lastSyncedOpsMode = nextMode;
      if (opsActiveAbortCtrl) {
        try { opsActiveAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
        opsActiveAbortCtrl = null;
      }
      opsPanelFetchedAt.clear();
      lastAqChartSig = "";
      lastProcDagSig = "";
      lastSchedSig = "";
      lastLiveSseFrameSig = "";
      opsAlertQualityData = null;
      opsAlertQualityRows = [];
      applyOpsUrlFilters(activePanelId());
      if (typeof window.fdaiCloseFloatingDrawer === "function") window.fdaiCloseFloatingDrawer(true);
      if (nextMode === "sample") {
        stopLiveSse();
        liveLastDataFreshness = { latestEventAt: "", events1h: null, events24h: null, events7d: null };
        restoreSampleDatasets();
        updateLiveStreamBadge("sample", "Sample 시연 스트림 · 46.8/s · 지연 84ms", "live");
        updateLiveDataFreshnessBadge("", null, null, null);
        updateLiveMeasurementBar("sample", "", "", "neutral", "sample", activePanelId());
      } else {
        liveLastDataFreshness = { latestEventAt: "", events1h: null, events24h: null, events7d: null };
        clearAllPanelsForLive("Live 실측 데이터 조회 중");
        probeSummaryForBadges();
        if (activePanelId() === "live") startLiveSse();
        probeActivePanelApi(activePanelId(), { force: true });
      }
    }
    window.addEventListener("fdai:data-mode-change", syncOpsDataModeChange);
    const syncOpsThemeVisuals = () => {
      document.querySelectorAll(".ops-responsive-svg").forEach((svg) => {
        if (typeof window.fdaiReflowChartSvg === "function") window.fdaiReflowChartSvg(svg);
      });
    };
    window.addEventListener("fdai:theme-change", syncOpsThemeVisuals);
    window.addEventListener("resize", opsDebounce(syncOpsThemeVisuals, 140));
    const cleanupOpsIntervalsAndStreams = () => {
      stopLiveSse();
      if (opsGlobalRefreshTimer) { clearInterval(opsGlobalRefreshTimer); opsGlobalRefreshTimer = null; }
      if (typeof opsPresentationFrame === "number" && opsPresentationFrame) {
        cancelAnimationFrame(opsPresentationFrame);
        opsPresentationFrame = 0;
      }
      if (typeof opsPresentationObserver !== "undefined" && opsPresentationObserver) {
        try { opsPresentationObserver.disconnect(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
      if (opsActiveAbortCtrl) { try { opsActiveAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); } }
      if (summaryAbortCtrl) { try { summaryAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); } }
    };
    window.addEventListener("beforeunload", cleanupOpsIntervalsAndStreams);
    window.addEventListener("pagehide", cleanupOpsIntervalsAndStreams);
    let opsGlobalRefreshTimer = null;
    window.addEventListener("fdai:refresh-interval-change", (ev) => {
      const ms = Number(ev?.detail?.intervalMs ?? ev?.detail?.ms ?? 0);
      if (opsGlobalRefreshTimer) {
        clearInterval(opsGlobalRefreshTimer);
        opsGlobalRefreshTimer = null;
      }
      if (!Number.isFinite(ms) || ms < 5000) return;
      opsGlobalRefreshTimer = setInterval(() => {
        if (!isLiveDataMode() || document.hidden) return;
        const paused = document.getElementById("livePauseBtn")?.getAttribute("aria-pressed") === "true";
        const chatActive = Boolean(window.fdaiIsChatOpen && window.fdaiIsChatOpen());
        const activeTag = (document.activeElement?.tagName || "").toUpperCase();
        if (paused || chatActive || activeTag === "INPUT" || activeTag === "TEXTAREA" || activeTag === "SELECT") return;
        probeActivePanelApi(activePanelId(), { fromPulse: true });
      }, ms);
    });
    window.addEventListener("fdai:locale-change", () => {
      lastAqChartSig = "";
      lastProcDagSig = "";
      lastSchedSig = "";
      const pid = activePanelId();
      if (!isLiveDataMode() || hydratedPanels.has(pid)) {
        renderOpsQueryPanel(pid);
      }
      syncOpsThemeVisuals();
      window.fdaiTip?.enhance?.(document);
    });
    window.addEventListener("fdai:timezone-change", () => {
      lastAqChartSig = "";
      lastProcDagSig = "";
      lastSchedSig = "";
      const pid = activePanelId();
      if (typeof updateLiveLastUpdatedKst === "function") updateLiveLastUpdatedKst();
      if (!isLiveDataMode() || hydratedPanels.has(pid)) {
        renderOpsQueryPanel(pid);
        OPS_PANEL_RENDERERS.get(pid)?.();
      }
      window.fdaiTip?.enhance?.(document);
    });
    if (typeof MutationObserver === "function") {
      new MutationObserver(syncOpsThemeVisuals).observe(document.documentElement, {
        attributes: true,
        attributeFilter: ["data-theme"],
      });
    }
    document.addEventListener("click", (ev) => {
      if (ev.target instanceof Element && ev.target.closest("[data-data-mode]")) {
        window.setTimeout(syncOpsDataModeChange, 25);
      }
    });
    let lastPulseKey = "";
    let lastDeltaRefreshAt = 0;

    function handleLivePulse(payload) {
      if (!payload || typeof payload !== "object") return;
      if (!isLiveDataMode()) return;
      const key = `${payload.tick ?? ""}:${payload.audit_latest_seq ?? ""}:${payload.journal_watermark ?? ""}`;
      if (key === lastPulseKey) return;
      lastPulseKey = key;

      const feed = document.getElementById("opsLivePulseFeed");
      const seq = payload.audit_latest_seq ?? payload.audit_total ?? "";
      const wm = payload.journal_watermark ?? "";
      const lat = typeof payload.db_latency_ms === "number" ? `${payload.db_latency_ms}ms` : "-";
      const ev = payload.latest_event && typeof payload.latest_event === "object" ? payload.latest_event : null;
      const lin = payload.latest_lineage && typeof payload.latest_lineage === "object" ? payload.latest_lineage : null;
      const evSum = ev ? hEvent(ev) : null;
      const linTargetKo = lin && lin.subject_ref ? `${hRes(lin.subject_ref)} (${shortRef(lin.subject_ref)})` : "";
      const latestLabel = evSum ? evSum.title : (linTargetKo ? `${linTargetKo} 상태 갱신` : "운영 원장 정상 감시 중");

      if (feed) {
        feed.hidden = false;
        feed.setAttribute("data-pulse-tick", String(payload.tick ?? 0));
        if (seq !== "") feed.setAttribute("data-audit-seq", String(seq));
        feed.textContent = `실시간 감지 정상 · 최신: ${latestLabel} · 응답 ${lat}`;
        shimmerBg(feed, 1100);
      }
      shimmerBorder(document.getElementById("opsLiveMeasurementBadge"), 1100);

      if (typeof payload.open_incidents === "number") {
        const prevInc = document.getElementById("hubBadgeIncidents")?.textContent;
        setHubBadge("hubBadgeIncidents", String(payload.open_incidents), `진행 중 ${payload.open_incidents}건`);
        if (prevInc !== String(payload.open_incidents)) {
          shimmerPulse(document.getElementById("hubBadgeIncidents"), 1200);
          if (activePanelId() === "incidents") shimmerPulse(document.getElementById("incListCount"), 1100);
        }
      }
      if (typeof payload.hil_pending === "number") {
        const prevHil = document.getElementById("hubBadgeHilQueue")?.textContent;
        hilTotalCountFromDb = payload.hil_pending;
        const rLbl = document.getElementById("liveActiveRulesLabel");
        if (rLbl) rLbl.textContent = "승인 대기";
        const rulesEl = document.getElementById("liveActiveRulesCount");
        if (rulesEl) rulesEl.textContent = `${payload.hil_pending.toLocaleString()}건`;
        setHubBadge("hubBadgeHilQueue", String(payload.hil_pending), `승인 대기 ${payload.hil_pending}건`);
        if (prevHil !== String(payload.hil_pending)) {
          shimmerPulse(document.getElementById("hubBadgeHilQueue"), 1200);
          if (activePanelId() === "hil-queue") shimmerPulse(document.getElementById("hilListCount"), 1100);
        }
        const hilCountEl = document.getElementById("hilListCount");
        if (hilCountEl && activePanelId() === "hil-queue") {
          const shownRows = filteredHil();
          const pendingShown = shownRows.filter((it) => it.pending && !hilDecisions[it.id]).length;
          hilCountEl.textContent = `표시 ${shownRows.length}건 · 대기 ${pendingShown}건`;
        }
      }

      const OPS_CATALOG_SLOW_PANELS = new Set([
        "code-security",
        "vulnerability-risk",
        "configuration-baselines",
        "change-calendar",
      ]);
      const curPanel = activePanelId();
      const deltaAudit = Number(payload.delta_audit) || 0;
      const deltaWm = Number(payload.delta_watermark) || 0;
      const hasDelta = deltaAudit > 0 || deltaWm > 0;
      const nowMs = Date.now();
      const activeTag = (document.activeElement?.tagName || "").toUpperCase();
      const isEditing = activeTag === "INPUT" || activeTag === "TEXTAREA" || activeTag === "SELECT";
      const chatActive = Boolean(window.fdaiIsChatOpen && window.fdaiIsChatOpen());
      const deepSuppressed = Boolean(
        window.fdaiIsDeepLinkInspectorSuppressed &&
        window.fdaiIsDeepLinkInspectorSuppressed(curPanel)
      );
      const overlayOpen = Boolean(
        (document.getElementById("incCreateModal") && !document.getElementById("incCreateModal").hidden) ||
        document.querySelector('[data-float-inspector="panel"].is-float-open') ||
        document.querySelector("#fdaiFloatDrawer:not([hidden]), #fdaiDrawerBackdrop:not([hidden])")
      );
      const hoveringChart = Boolean(document.querySelector("#liveHeatmapGrid:hover, #aqChartHost:hover"));
      const liveAutoPaused = document.getElementById("livePauseBtn")?.getAttribute("aria-pressed") === "true";
      const cooldownMs = OPS_CATALOG_SLOW_PANELS.has(curPanel) ? 60000 : 15000;
      if (hasDelta && !liveAutoPaused && !chatActive && !deepSuppressed && !overlayOpen && !isEditing && !hoveringChart && nowMs - lastDeltaRefreshAt >= cooldownMs) {
        lastDeltaRefreshAt = nowMs;
        probeActivePanelApi(curPanel, { fromPulse: true });
      }
    }

    let opsDrawerDismissedAt = 0;
    function buildActiveOpsChatContext(chatBtn) {
      const pid = activePanelId();
      const titleEl = document.getElementById("activePanelTitle");
      const panelTitle = titleEl ? titleEl.textContent.trim() : pid;
      const explicitPrompt = chatBtn instanceof HTMLElement ? String(chatBtn.dataset.askPrompt || "").trim() : "";
      const baseCtx = { source_domain: "operations", source_panel: pid, display_title: panelTitle };
      if (pid === "incidents" && selectedIncId) {
        const it = INCIDENTS.find((x) => x.id === selectedIncId);
        if (it) return {
          prompt: explicitPrompt || `[장애 대응 · ${it.id}] ${it.title} (${it.sevCode} · ${it.status})의 원인 근거와 권장 대응 절차를 설명해 줘.`,
          focusContext: { ...baseCtx, entity_id: it.id, display_title: it.title },
        };
      }
      if (pid === "hil-queue" && selectedHilId) {
        const it = HIL_ITEMS.find((x) => x.id === selectedHilId);
        if (it) return {
          prompt: explicitPrompt || `[승인 요청 · ${it.id.slice(0, 12)}] ${it.humanTitle || it.title} (${it.action})의 안전장치 검증 상태와 승인 시 영향을 요약해 줘.`,
          focusContext: { ...baseCtx, entity_id: it.id, display_title: it.humanTitle || it.title },
        };
      }
      if (pid === "code-security" && selectedCsId) {
        const it = CS_ISSUES.find((x) => x.id === selectedCsId);
        if (it) return {
          prompt: explicitPrompt || `[코드 보안 · ${it.id}] ${it.humanTitle || it.title} (${it.sevLabel} · ${it.prio}, ${it.filePath || it.path})의 실제 영향과 패치 방법을 알려줘.`,
          focusContext: { ...baseCtx, entity_id: it.id, display_title: it.humanTitle || it.title },
        };
      }
      if (pid === "vulnerability-risk" && selectedVrId) {
        const it = VR_ITEMS.find((x) => x.id === selectedVrId);
        if (it) return {
          prompt: explicitPrompt || `[취약점·노출 위험 · ${it.id}] ${it.humanTitle || it.title} (${it.tierLabel})의 영향 경로와 완화 조치를 분석해 줘.`,
          focusContext: { ...baseCtx, entity_id: it.id, display_title: it.humanTitle || it.title },
        };
      }
      if (pid === "configuration-baselines" && selectedBlId) {
        const it = BASELINES.find((x) => x.id === selectedBlId);
        if (it) return {
          prompt: explicitPrompt || `[설정 기준 관리 · ${it.id}] ${it.humanTitle || it.id} (${it.label})의 기준선 이탈 원인과 복구 방안을 설명해 줘.`,
          focusContext: { ...baseCtx, entity_id: it.id, display_title: it.humanTitle || it.id },
        };
      }
      if (pid === "detection-readiness" && Array.isArray(DET_ROWS) && DET_ROWS[detSel?.row ?? 0]) {
        const it = DET_ROWS[detSel.row] || DET_ROWS[0];
        return {
          prompt: explicitPrompt || `[탐지 커버리지 · ${it.type}] (${detSel?.col || DET_COLS[0]}) 항목의 평가율(${typeof it.pct === "number" ? `${it.pct}%` : (it.count || "미측정")})과 공백 보완 방안을 설명해 줘.`,
          focusContext: { ...baseCtx, entity_id: it.rawId || it.type, display_title: `${it.type} · ${detSel?.col || DET_COLS[0]}` },
        };
      }
      if (pid === "gpu" && selectedGpuId) {
        const it = GPU_NODES.find((x) => x.id === selectedGpuId);
        if (it) return {
          prompt: explicitPrompt || `[GPU 현황 · ${it.displayName || it.id}] ${it.model} (${it.status})의 현재 메모리·온도 추세와 점검 포인트를 요약해 줘.`,
          focusContext: { ...baseCtx, entity_id: it.id, display_title: it.displayName || it.id },
        };
      }
      if (pid === "processes" && selectedProcId && PROCESSES[selectedProcId]) {
        const it = PROCESSES[selectedProcId];
        return {
          prompt: explicitPrompt || `[실행 중인 작업 · ${selectedProcId}] ${it.humanTitle || it.title}의 현재 게이트 상태와 다음 단계를 설명해 줘.`,
          focusContext: { ...baseCtx, entity_id: selectedProcId, display_title: it.humanTitle || it.title },
        };
      }
      if (pid === "scheduler-runs" && selectedSched?.slot) {
        return {
          prompt: explicitPrompt || `[정기 작업 이력 · ${selectedSched.humanTask || selectedSched.task}] ${selectedSched.slot.t} 실행 (${selectedSched.slot.st}) 결과를 요약해 줘.`,
          focusContext: { ...baseCtx, entity_id: selectedSched.slot.rawId || selectedSched.slot.id || selectedSched.task, display_title: selectedSched.humanTask || selectedSched.task },
        };
      }
      if (pid === "live") {
        return {
          prompt: explicitPrompt || `[운영 · ${panelTitle}] 현재 화면의 핵심 이상 징후와 우선 확인해야 할 조치를 요약해 줘.`,
          focusContext: { ...baseCtx, entity_kind: "observer_source" },
        };
      }
      return {
        prompt: explicitPrompt || `[운영 · ${panelTitle}] 현재 화면의 핵심 이상 징후와 우선 확인해야 할 조치를 요약해 줘.`,
        focusContext: baseCtx,
      };
    }
    function buildActiveOpsChatContextPrompt(chatBtn) {
      return buildActiveOpsChatContext(chatBtn).prompt;
    }
    document.addEventListener("click", (ev) => {
      if (!(ev.target instanceof Element)) return;
      const chatBtn = ev.target.closest("[data-open-chat-context]");
      if (!chatBtn) return;
      const { focusContext } = buildActiveOpsChatContext(chatBtn);
      openChatWithPrompt(buildActiveOpsChatContextPrompt(chatBtn), focusContext);
    });

    window.addEventListener("fdai:selectionchange", (ev) => {
      if (!ev || !ev.detail) return;
      const pid = ev.detail.panelId || activePanelId();
      const nextId = ev.detail.itemId ? ev.detail.itemId : getUrlSelectedItem();
      if (!nextId) {
        opsDrawerDismissedAt = Date.now();
        clearDeepLinkNotFound(pid);
        if (ev.detail.source === "popstate" && typeof window.fdaiCloseFloatingDrawer === "function") {
          window.fdaiCloseFloatingDrawer(true);
        }
        return;
      }
      if (ev.detail.source !== "popstate") return;
      opsAppliedDeepLinkKeys.clear();
      ensurePanelRendered(pid);
      applyDeepLinkSelection(pid, nextId);
    });

    /* Wave 4 R040: Register lazy panel renderers & defer inactive panels until visited */
    registerPanelRenderer("live", () => { renderLiveHeatmap(null, null); renderLiveTiles(); });
    registerPanelRenderer("gpu", renderGpu);
    registerPanelRenderer("incidents", renderIncidents);
    registerPanelRenderer("hil-queue", renderHilQueue);
    registerPanelRenderer("code-security", renderCodeSecurity);
    registerPanelRenderer("vulnerability-risk", renderVulnRisk);
    registerPanelRenderer("configuration-baselines", renderBaselines);
    registerPanelRenderer("detection-readiness", renderDetectionMatrix);
    registerPanelRenderer("workflow-apps", renderWfKanban);
    registerPanelRenderer("processes", renderProcesses);
    registerPanelRenderer("scheduler-runs", renderScheduler);
    registerPanelRenderer("background-tasks", renderBgTasks);

    /* Immediately purge all sample datasets and render neutral loading state in Live mode before first paint */
    applyOpsUrlFilters(activePanelId());
    if (isLiveDataMode()) {
      clearAllPanelsForLive("실측 데이터 조회 중...");
    } else {
      ensurePanelRendered(activePanelId());
    }

    window.addEventListener("fdai:live-pulse", (ev) => {
      if (ev && ev.detail) handleLivePulse(ev.detail);
    });
    window.addEventListener("load", () => {
      if (window.fdaiV1Live && typeof window.fdaiV1Live.onPulse === "function") {
        window.fdaiV1Live.onPulse(handleLivePulse);
      }
      if (isLiveDataMode()) {
        probeSummaryForBadges();
      } else {
        restoreSampleDatasets();
      }
      startLiveSse();
      probeActivePanelApi();
      window.fdaiV1Table?.initAll?.();
      window.fdaiTip?.enhance?.(document);
    });

    /* Global subscription filter sync across all 18 operations panels */
    document.getElementById("opsSubFilter")?.addEventListener("change", (e) => {
      currentSub = e.currentTarget.value || "all";
      const curPanel = activePanelId();
      const canRender = (pid) => opsRenderedPanels.has(pid) && (!isLiveDataMode() || hydratedPanels.has(pid));
      ensurePanelRendered(curPanel);
      if (canRender("live")) renderLiveTiles();
      if (canRender("gpu")) renderGpu();
      if (canRender("incidents")) renderIncidents();
      if (canRender("hil-queue")) renderHilQueue();
      if (canRender("code-security")) renderCodeSecurity();
      if (canRender("vulnerability-risk")) renderVulnRisk();
      if (canRender("configuration-baselines")) renderBaselines();
      if (canRender("conversation-delivery")) renderDelivery();
      if (canRender("automation-blueprints")) renderBlueprints();
      const subCnt = Math.max(0, (e.currentTarget.options?.length || 1) - 1);
      showToast(currentSub === "all" ? `전체 Azure 구독(${subCnt}개)으로 필터를 복원했습니다.` : `구독 필터 적용: ${hSub(currentSub)}`);
    });
    setOpsActionHint(document.getElementById("incCreateOpenBtn"), "read", "등록 양식만 엽니다. 대상·영향 확인 후 등록 버튼에서 원장 기록을 요청합니다.");
    setOpsActionHint(document.getElementById("incCreateSubmitBtn"), "write", "대상·초기 상황 확인 후 새 인시던트를 원장에 등록합니다. 실제 리소스를 즉시 변경하지 않습니다.");
    setOpsActionHint(document.getElementById("incCreateLocalDraftBtn"), "read", "Sample 모드에서 로컬 초안을 미리봅니다. 실제 운영 원장에 기록하지 않습니다.");
    let opsPresentationFrame = 0;
    const opsPresentationRoots = new Set();
    const scheduleOpsPresentation = () => {
      if (opsPresentationFrame) return;
      opsPresentationFrame = requestAnimationFrame(() => {
        opsPresentationFrame = 0;
        for (const root of opsPresentationRoots) enhanceOpsPresentation(root);
        opsPresentationRoots.clear();
      });
    };
    const opsPresentationObserver = new MutationObserver((mutations) => {
      for (const mutation of mutations) {
        const target = mutation.target instanceof Element ? mutation.target : mutation.target.parentElement;
        const root = target?.closest(".panel-view, #fdaiDrawerPanel");
        if (root) opsPresentationRoots.add(root);
      }
      if (opsPresentationRoots.size) scheduleOpsPresentation();
    });
    document.querySelectorAll(".panel-view, #fdaiDrawerPanel").forEach((root) => {
      opsPresentationObserver.observe(root, { childList: true, subtree: true, characterData: true });
      opsPresentationRoots.add(root);
    });
    scheduleOpsPresentation();
    if (typeof restoreOpsUrlStateForPanel === "function") {
      restoreOpsUrlStateForPanel(activePanelId());
    }
  })();
