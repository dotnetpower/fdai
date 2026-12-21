    /* ==================== 11. URL = VIEW STATE SYNC (ALL 15 OPERATIONS PANELS) ==================== */
    let opsUrlRestoring = false;

    function opsUrlGetAll() {
      if (window.FdaiUrlState && typeof window.FdaiUrlState.get === "function") {
        return window.FdaiUrlState.get();
      }
      const out = {};
      try {
        new URLSearchParams(location.search || "").forEach((v, k) => { out[k] = v; });
      } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      return out;
    }

    function opsUrlSet(patch) {
      if (opsUrlRestoring || !patch || typeof patch !== "object") return;
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set(patch);
        return;
      }
      try {
        const sp = new URLSearchParams(location.search || "");
        let changed = false;
        Object.keys(patch).forEach((k) => {
          const v = patch[k];
          const prev = sp.get(k);
          if (v === null || v === undefined || v === "") {
            if (prev !== null) { sp.delete(k); changed = true; }
          } else {
            const next = String(v);
            if (prev !== next) { sp.set(k, next); changed = true; }
          }
        });
        if (!changed) return;
        const qs = sp.toString();
        const nextUrl = qs ? `${location.pathname}?${qs}` : location.pathname;
        history.replaceState(history.state, "", nextUrl);
      } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
    }

    function opsUrlNorm(val, defVal) {
      const s = String(val ?? "").trim();
      return !s || s === defVal ? null : s;
    }

    function opsClickIfPresent(panelEl, selector) {
      if (!panelEl) return false;
      const el = panelEl.querySelector(selector);
      if (!el) return false;
      const alreadyActive = el.classList.contains("is-active")
        || el.classList.contains("is-selected")
        || el.getAttribute("aria-selected") === "true"
        || el.getAttribute("aria-checked") === "true"
        || el.getAttribute("aria-pressed") === "true";
      if (!alreadyActive) el.click();
      return true;
    }

    function opsSelectIfPresent(id, val) {
      if (!val) return false;
      const sel = document.getElementById(id);
      if (!sel || sel.tagName !== "SELECT") return false;
      const hasOpt = Array.from(sel.options || []).some((o) => o.value === val);
      if (!hasOpt) return false;
      if (sel.value !== val) {
        sel.value = val;
        sel.dispatchEvent(new Event("change", { bubbles: true }));
      }
      return true;
    }

    function restoreOpsUrlStateForPanel(panelId) {
      const pid = panelId || activePanelId();
      const panelEl = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
      const params = opsUrlGetAll();
      opsUrlRestoring = true;
      try {
        if (params.sub) {
          opsSelectIfPresent("opsSubFilter", params.sub);
        }
        if (!panelEl) return;

        switch (pid) {
          case "live": {
            if (params.range) opsClickIfPresent(panelEl, `[data-hm-range="${CSS.escape(params.range)}"]`);
            if (params.view) opsClickIfPresent(panelEl, `[data-live-view="${CSS.escape(params.view)}"]`);
            if (params.filter) opsClickIfPresent(panelEl, `[data-live-filter="${CSS.escape(params.filter)}"]`);
            if (params.health) opsClickIfPresent(panelEl, `[data-live-health="${CSS.escape(params.health)}"]`);
            break;
          }
          case "incidents": {
            if (params.filter) opsClickIfPresent(panelEl, `[data-inc-filter="${CSS.escape(params.filter)}"]`);
            if (params.severity) opsClickIfPresent(panelEl, `[data-inc-sev="${CSS.escape(params.severity)}"]`);
            break;
          }
          case "hil-queue": {
            if (params.filter) opsClickIfPresent(panelEl, `[data-hil-filter="${CSS.escape(params.filter)}"]`);
            break;
          }
          case "code-security": {
            const rawTab = String(params.tab || "").trim();
            const targetTab = rawTab === "repos" ? "repos-scans" : (rawTab === "policies" ? "governance" : (rawTab || "issues"));
            if (targetTab !== "issues") {
              const csInsp = document.getElementById("csInspectorPane");
              if (csInsp && typeof window.fdaiCloseInlineInspector === "function") {
                window.fdaiCloseInlineInspector(csInsp);
              }
              if (typeof window.fdaiSwitchCsEntTab === "function") {
                window.fdaiSwitchCsEntTab(targetTab);
              }
              if (params.sbom_q && typeof fetchAndRenderSbom === "function") {
                csEntSbomQuery = params.sbom_q;
                if (targetTab === "supply-chain" && CS_ENTERPRISE_STATE) {
                  fetchAndRenderSbom(params.sbom_q);
                }
              }
              if (params.item || params.sev || params.lang) {
                opsUrlRestoring = false;
                opsUrlSet({ item: null, sev: null, lang: null });
              }
              break;
            }
            // An exact issue deep link owns selection; stale facet parameters must not replace it.
            if (params.item && CS_ISSUES.some((issue) => issue.id === params.item)) {
              csSev = "all";
              csLang = "all";
              selectedCsId = params.item;
              opsUrlSet({ sev: null, lang: null });
              renderCodeSecurity();
            } else {
              if (params.sev) opsClickIfPresent(panelEl, `[data-cs-sev="${CSS.escape(params.sev)}"]`);
              if (params.lang) opsClickIfPresent(panelEl, `[data-cs-lang="${CSS.escape(params.lang)}"]`);
            }
            break;
          }
          case "vulnerability-risk": {
            if (params.view) opsClickIfPresent(panelEl, `[data-vr-view="${CSS.escape(params.view)}"]`);
            if (params.tier) opsClickIfPresent(panelEl, `[data-vr-tier="${CSS.escape(params.tier)}"]`);
            if (params.exp) opsClickIfPresent(panelEl, `[data-vr-exp="${CSS.escape(params.exp)}"]`);
            if (params.conf) opsClickIfPresent(panelEl, `[data-vr-conf="${CSS.escape(params.conf)}"]`);
            break;
          }
          case "configuration-baselines": {
            if (params.view) opsClickIfPresent(panelEl, `[data-bl-view="${CSS.escape(params.view)}"]`);
            if (params.filter) opsClickIfPresent(panelEl, `[data-bl-filter="${CSS.escape(params.filter)}"]`);
            break;
          }
          case "alert-quality": {
            if (params.view) opsClickIfPresent(panelEl, `[data-aq-view="${CSS.escape(params.view)}"]`);
            if (params.aq_scope) opsSelectIfPresent("aqScopeSelect", params.aq_scope);
            if (params.axis) opsSelectIfPresent("aqAxisSelect", params.axis);
            if (params.rule) opsSelectIfPresent("aqRuleSelect", params.rule);
            break;
          }
          case "workflow-apps": {
            if (params.mode) opsClickIfPresent(panelEl, `[data-wf-mode="${CSS.escape(params.mode)}"]`);
            if (params.view) opsClickIfPresent(panelEl, `[data-mode-switch-btn="${CSS.escape(params.view)}"]`);
            break;
          }
          case "processes": {
            const procTarget = params.proc || params.item;
            if (procTarget) opsClickIfPresent(panelEl, `[data-proc-id="${CSS.escape(procTarget)}"]`);
            break;
          }
          case "scheduler-runs": {
            if (params.task) opsSelectIfPresent("schedTaskFilter", params.task);
            break;
          }
          case "background-tasks": {
            if (params.filter) opsClickIfPresent(panelEl, `[data-bg-filter="${CSS.escape(params.filter)}"]`);
            if (typeof params.q === "string") {
              const bgIn = document.getElementById("bgSearchInput");
              if (bgIn && bgIn.value !== params.q) {
                bgIn.value = params.q;
                bgIn.dispatchEvent(new Event("input", { bubbles: true }));
              }
            }
            break;
          }
          case "change-requests": {
            if (params.type) opsClickIfPresent(panelEl, `[data-chg-type="${CSS.escape(params.type)}"]`);
            break;
          }
          default:
            break;
        }
      } finally {
        opsUrlRestoring = false;
      }
    }

    // Delegated click listener: sync every stateful button/tab/filter across all 15 panels into URL
    document.addEventListener("click", (ev) => {
      if (opsUrlRestoring) return;
      const target = ev.target instanceof Element ? ev.target : null;
      if (!target) return;
      const panelEl = target.closest(".panel-view[data-panel-id]");
      if (!panelEl) return;
      const pid = panelEl.getAttribute("data-panel-id") || "";

      const hmRange = target.closest("[data-hm-range]");
      if (hmRange && pid === "live") { opsUrlSet({ range: opsUrlNorm(hmRange.getAttribute("data-hm-range"), "week") }); return; }

      const liveView = target.closest("[data-live-view]");
      if (liveView && pid === "live") { opsUrlSet({ view: opsUrlNorm(liveView.getAttribute("data-live-view"), "flow") }); return; }

      const liveFilter = target.closest("[data-live-filter]");
      if (liveFilter && pid === "live") { opsUrlSet({ filter: opsUrlNorm(liveFilter.getAttribute("data-live-filter"), "all") }); return; }

      const liveHealth = target.closest("[data-live-health]");
      if (liveHealth && pid === "live") { opsUrlSet({ health: opsUrlNorm(liveHealth.getAttribute("data-live-health"), "all") }); return; }

      const incFilter = target.closest("[data-inc-filter]");
      if (incFilter && pid === "incidents") { opsUrlSet({ filter: opsUrlNorm(incFilter.getAttribute("data-inc-filter"), "all") }); return; }

      const hilFilter = target.closest("[data-hil-filter]");
      if (hilFilter && pid === "hil-queue") { opsUrlSet({ filter: opsUrlNorm(hilFilter.getAttribute("data-hil-filter"), "all") }); return; }

      const csTab = target.closest("[data-cs-ent-tab]");
      if (csTab && pid === "code-security") {
        const nextTab = opsUrlNorm(csTab.getAttribute("data-cs-ent-tab"), "issues");
        opsUrlSet(nextTab ? { tab: nextTab, item: null, sev: null, lang: null, ...(nextTab !== "supply-chain" ? { sbom_q: null } : {}) } : { tab: null, sbom_q: null });
        return;
      }

      const csSev = target.closest("[data-cs-sev]");
      if (csSev && pid === "code-security") { opsUrlSet({ sev: opsUrlNorm(csSev.getAttribute("data-cs-sev"), "all") }); return; }

      const csLang = target.closest("[data-cs-lang]");
      if (csLang && pid === "code-security") { opsUrlSet({ lang: opsUrlNorm(csLang.getAttribute("data-cs-lang"), "all") }); return; }

      if (target.closest("#csResetFiltersBtn") && pid === "code-security") { opsUrlSet({ sev: null, lang: null }); return; }

      const vrView = target.closest("[data-vr-view]");
      if (vrView && pid === "vulnerability-risk") { opsUrlSet({ view: opsUrlNorm(vrView.getAttribute("data-vr-view"), "risk") }); return; }

      const vrTier = target.closest("[data-vr-tier]");
      if (vrTier && pid === "vulnerability-risk") { opsUrlSet({ tier: opsUrlNorm(vrTier.getAttribute("data-vr-tier"), "all") }); return; }

      const vrExp = target.closest("[data-vr-exp]");
      if (vrExp && pid === "vulnerability-risk") { opsUrlSet({ exp: opsUrlNorm(vrExp.getAttribute("data-vr-exp"), "all") }); return; }

      const vrConf = target.closest("[data-vr-conf]");
      if (vrConf && pid === "vulnerability-risk") { opsUrlSet({ conf: opsUrlNorm(vrConf.getAttribute("data-vr-conf"), "all") }); return; }

      if (target.closest("#vrResetFiltersBtn") && pid === "vulnerability-risk") { opsUrlSet({ tier: null, exp: null, conf: null }); return; }

      const blView = target.closest("[data-bl-view]");
      if (blView && pid === "configuration-baselines") { opsUrlSet({ view: opsUrlNorm(blView.getAttribute("data-bl-view"), "all") }); return; }

      const blFilter = target.closest("[data-bl-filter]");
      if (blFilter && pid === "configuration-baselines") { opsUrlSet({ filter: opsUrlNorm(blFilter.getAttribute("data-bl-filter"), "all") }); return; }

      if (target.closest("#blResetFiltersBtn") && pid === "configuration-baselines") { opsUrlSet({ view: null, filter: null }); return; }

      const aqView = target.closest("[data-aq-view]");
      if (aqView && pid === "alert-quality") { opsUrlSet({ view: opsUrlNorm(aqView.getAttribute("data-aq-view"), "core") }); return; }

      const wfMode = target.closest("[data-wf-mode]");
      if (wfMode && pid === "workflow-apps") { opsUrlSet({ mode: opsUrlNorm(wfMode.getAttribute("data-wf-mode"), "all") }); return; }

      const modeSw = target.closest("[data-mode-switch-btn]");
      if (modeSw && pid === "workflow-apps") { opsUrlSet({ view: opsUrlNorm(modeSw.getAttribute("data-mode-switch-btn"), "") }); return; }

      const procBtn = target.closest("[data-proc-id]");
      if (procBtn && pid === "processes") { opsUrlSet({ proc: opsUrlNorm(procBtn.getAttribute("data-proc-id"), "") }); return; }

      const bgFilterBtn = target.closest("[data-bg-filter]");
      if (bgFilterBtn && pid === "background-tasks") { opsUrlSet({ filter: opsUrlNorm(bgFilterBtn.getAttribute("data-bg-filter"), "all") }); return; }

      if (target.closest("#bgSearchClear") && pid === "background-tasks") { opsUrlSet({ q: null }); return; }

      // Item row/card selection sync (?item=)
      const incRow = target.closest("#incListBody [data-inc-id]");
      if (incRow && pid === "incidents") { opsUrlSet({ item: opsUrlNorm(incRow.getAttribute("data-inc-id"), "") }); return; }

      const hilRow = target.closest("#hilListBody [data-hil-id]");
      if (hilRow && pid === "hil-queue") { opsUrlSet({ item: opsUrlNorm(hilRow.getAttribute("data-hil-id"), "") }); return; }

      const csRow = target.closest("#csTableBody tr[data-cs-id]");
      if (csRow && pid === "code-security") { opsUrlSet({ item: opsUrlNorm(csRow.getAttribute("data-cs-id"), "") }); return; }

      const vrRow = target.closest("#vrTableBody tr[data-vr-id]");
      if (vrRow && pid === "vulnerability-risk") { opsUrlSet({ item: opsUrlNorm(vrRow.getAttribute("data-vr-id"), "") }); return; }

      const blRow = target.closest("#blTableBody tr[data-bl-id]");
      if (blRow && pid === "configuration-baselines") { opsUrlSet({ item: opsUrlNorm(blRow.getAttribute("data-bl-id"), "") }); return; }

      const bgRow = target.closest("#bgTaskTableBody tr[data-bg-id]");
      if (bgRow && pid === "background-tasks" && !target.closest("button, a, input")) { opsUrlSet({ item: opsUrlNorm(bgRow.getAttribute("data-bg-id"), "") }); return; }

      const chgCard = target.closest("#chgReqListBody [data-chg-id]");
      if (chgCard && pid === "change-requests") { opsUrlSet({ item: opsUrlNorm(chgCard.getAttribute("data-chg-id"), "") }); return; }

      const winCard = target.closest("#chgCalWindowsBody [data-window-id]");
      if (winCard && pid === "change-calendar") { opsUrlSet({ item: opsUrlNorm(winCard.getAttribute("data-window-id"), "") }); return; }
    }, true);

    // Delegated change listener: sync select filters across panels into URL
    document.addEventListener("change", (ev) => {
      if (opsUrlRestoring) return;
      const el = ev.target instanceof HTMLSelectElement ? ev.target : null;
      if (!el || !el.id) return;
      switch (el.id) {
        case "opsSubFilter": opsUrlSet({ sub: opsUrlNorm(el.value, "all") }); break;
        case "aqScopeSelect": opsUrlSet({ aq_scope: opsUrlNorm(el.value, "all") }); break;
        case "aqAxisSelect": opsUrlSet({ axis: opsUrlNorm(el.value, "evaluation") }); break;
        case "aqRuleSelect": opsUrlSet({ rule: opsUrlNorm(el.value, "") }); break;
        case "schedTaskFilter": opsUrlSet({ task: opsUrlNorm(el.value, "all") }); break;
        default: break;
      }
    });

    window.addEventListener("popstate", () => {
      window.requestAnimationFrame(() => restoreOpsUrlStateForPanel(activePanelId()));
    });

    window.addEventListener("fdai:panelchange", (ev) => {
      const nextPid = ev?.detail?.panelId || activePanelId();
      window.requestAnimationFrame(() => restoreOpsUrlStateForPanel(nextPid));
    });

    window.fdaiRestoreOpsUrlState = restoreOpsUrlStateForPanel;
    window.fdaiOpsUrlSet = opsUrlSet;
