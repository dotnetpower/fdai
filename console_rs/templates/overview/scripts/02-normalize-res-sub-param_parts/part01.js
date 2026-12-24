      function normalizeResSubParam(raw) {
        const trimmed = String(raw || "").trim();
        if (!trimmed || trimmed.toLowerCase() === "all") return "all";
        const low = trimmed.toLowerCase();
        const rSel = document.getElementById("ovResSubFilter");
        if (rSel) {
          const hit = Array.from(rSel.options).find((o) => String(o.value || "").toLowerCase() === low);
          if (hit) return hit.value;
        }
        const gSel = document.getElementById("ovGlobalSubFilter");
        if (gSel) {
          const hit = Array.from(gSel.options).find((o) => String(o.value || "").toLowerCase() === low);
          if (hit) return hit.value;
        }
        return trimmed;
      }

      function normalizeResEnvParam(raw) {
        const low = String(raw || "all").trim().toLowerCase();
        if (low === "prod" || low === "production") return "prod";
        if (low === "benchmark" || low === "bench" || low === "lab" || low === "labs" || low === "sandbox") return "benchmark";
        return "all";
      }

      function ensureSelectValue(selEl, val, labelPrefix, opts) {
        if (!selEl) return;
        const rawTarget = String(val || "all").trim();
        const target = rawTarget.replace(/[\u0000-\u001f\u007f]/g, "");
        const exists = Array.from(selEl.options).some((o) => o.value === target);
        const allowCreate = !(opts && opts.strictExisting);
        if (!exists && allowCreate && target !== "all" && target.length > 0 && target.length <= 96 && /^[a-zA-Z0-9._()\-:]+$/.test(target)) {
          const opt = document.createElement("option");
          opt.value = target;
          opt.textContent = labelPrefix ? `${labelPrefix}: ${target}` : target;
          selEl.appendChild(opt);
        }
        if (Array.from(selEl.options).some((o) => o.value === target)) {
          selEl.value = target;
        } else {
          selEl.value = "all";
        }
      }

      function syncQuickStatusButtons() {
        document.querySelectorAll("[data-res-quick]").forEach((b) => {
          b.setAttribute("aria-pressed", String(b.getAttribute("data-res-quick") === resState.status));
        });
        const sel = document.getElementById("ovResStatusFilter");
        if (sel) sel.value = resState.status;
      }

      function syncResFiltersToUrl() {
        if (!window.FdaiUrlState || typeof window.FdaiUrlState.set !== "function") return;
        const activePanel = resolveActivePanelId();
        const sp = new URLSearchParams(location.search || "");
        if (activePanel !== "resources") {
          const patch = {
            sub: resState.sub && resState.sub !== "all" ? resState.sub : null,
            subscription: null,
            scope: null,
          };
          if (activePanel === "cost-governance") {
            patch.budget = activeCostBudget && activeCostBudget !== "all" ? activeCostBudget : null;
          }
          window.FdaiUrlState.set(patch);
          return;
        }
        const patch = {
          status: resState.status && resState.status !== "all" ? resState.status : null,
          sub: resState.sub && resState.sub !== "all" ? resState.sub : null,
          rg: resState.rg && resState.rg !== "all" ? resState.rg : null,
          type: resState.type && resState.type !== "all" ? resState.type : null,
          env: resState.env && resState.env !== "all" ? resState.env : null,
          q: resState.query && resState.query.trim() ? resState.query.trim() : null,
          view: resState.view && resState.view !== "cluster" ? resState.view : null,
        };
        // A different filter means a different result set, so an old page number no longer applies.
        // Without this the stale page is written back and the shorter result looks empty.
        const filterChanged = ["status", "sub", "rg", "type", "env", "q"].some((k) => (sp.get(k) || null) !== patch[k]);
        if (filterChanged) liveResState.offset = 0;
        const curPage = Math.floor(liveResState.offset / Math.max(1, liveResState.limit)) + 1;
        patch.page = curPage > 1 ? String(curPage) : null;
        if (sp.has("subscription")) patch.subscription = null;
        if (sp.has("scope")) patch.scope = null;
        if (sp.has("resource_group")) patch.resource_group = null;
        if (sp.has("resource_type")) patch.resource_type = null;
        if (sp.has("tag")) patch.tag = null;
        if (sp.has("search")) patch.search = null;
        window.FdaiUrlState.set(patch);
      }

      function syncResFiltersFromUrl(opts) {
        const o = opts || {};
        const resetMissing = Boolean(o.resetMissing);
        let sp;
        try {
          sp = new URLSearchParams(location.search || "");
        } catch (_e) {
          return { changed: false, hasUrlFilter: false };
        }

        const hasStatus = sp.has("status");
        const hasSub = sp.has("sub") || sp.has("subscription") || sp.has("scope");
        const hasRg = sp.has("rg") || sp.has("resource_group");
        const hasType = sp.has("type") || sp.has("resource_type");
        const hasEnv = sp.has("env");
        const hasQ = sp.has("q") || sp.has("search");
        const hasView = sp.has("view");
        const hasUrlFilter = hasStatus || hasSub || hasRg || hasType || hasEnv || hasQ;

        let changed = false;
        if (hasStatus) {
          const nextStatus = normalizeResStatusParam(sp.get("status"));
          if (resState.status !== nextStatus) {
            resState.status = nextStatus;
            changed = true;
          }
        } else if (resetMissing && resState.status !== "all") {
          resState.status = "all";
          changed = true;
        }

        if (hasSub) {
          const rawSub = sp.get("sub") || sp.get("subscription") || sp.get("scope") || "all";
          const nextSub = normalizeResSubParam(rawSub);
          if (resState.sub !== nextSub) {
            resState.sub = nextSub;
            changed = true;
          }
        } else if (resetMissing && resState.sub !== "all") {
          resState.sub = "all";
          changed = true;
        }

        if (hasRg) {
          const rawRg = String(sp.get("rg") || sp.get("resource_group") || "all").trim();
          const nextRg = rawRg && rawRg.toLowerCase() !== "all" ? rawRg.slice(0, 90) : "all";
          if (resState.rg !== nextRg) {
            resState.rg = nextRg;
            changed = true;
          }
        } else if (resetMissing && resState.rg !== "all") {
          resState.rg = "all";
          changed = true;
        }

        if (hasType) {
          const rawType = sp.get("type") || sp.get("resource_type") || "all";
          const nextType = normalizeResTypeParam(rawType);
          if (resState.type !== nextType) {
            resState.type = nextType;
            changed = true;
          }
        } else if (resetMissing && resState.type !== "all") {
          resState.type = "all";
          changed = true;
        }

        if (hasEnv) {
          const nextEnv = normalizeResEnvParam(sp.get("env"));
          if (resState.env !== nextEnv) {
            resState.env = nextEnv;
            changed = true;
          }
        } else if (resetMissing && resState.env !== "all") {
          resState.env = "all";
          changed = true;
        }

        if (hasQ) {
          const nextQ = String(sp.get("q") || sp.get("search") || "").trim();
          if (resState.query !== nextQ) {
            resState.query = nextQ;
            changed = true;
          }
        } else if (resetMissing && resState.query !== "") {
          resState.query = "";
          changed = true;
        }

        if (hasView) {
          const reqView = String(sp.get("view") || "").trim().toLowerCase();
          if (reqView === "cluster" || reqView === "hex" || reqView === "list") {
            resState.view = reqView;
          }
        } else if (resState.query && resState.view === "cluster") {
          resState.view = "list";
        }

        ensureSelectValue(document.getElementById("ovResSubFilter"), resState.sub, "스코프");
        ensureSelectValue(document.getElementById("ovResRgFilter"), resState.rg, "RG");
        const gSub = document.getElementById("ovGlobalSubFilter");
        if (gSub && Array.from(gSub.options).some((opt) => opt.value === resState.sub)) {
          gSub.value = resState.sub;
        }
        ensureSelectValue(document.getElementById("ovResTypeFilter"), resState.type, "유형", { strictExisting: true });
        ensureSelectValue(document.getElementById("ovResEnvFilter"), resState.env, "환경", { strictExisting: true });
        const sInp = document.getElementById("ovResSearch");
        if (sInp && sInp.value !== resState.query) sInp.value = resState.query;
        document.querySelectorAll("[data-res-view]").forEach((b) => {
          const on = b.getAttribute("data-res-view") === resState.view;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
          b.setAttribute("aria-pressed", String(on));
        });
        syncResTypeChips();
        syncQuickStatusButtons();
        updateResActiveFilterChip();
        const hasPage = sp.has("page");
        if (hasPage) {
          const parsedPage = Math.max(1, parseInt(sp.get("page") || "1", 10) || 1);
          const nextOffset = (parsedPage - 1) * liveResState.limit;
          if (liveResState.offset !== nextOffset) {
            liveResState.offset = nextOffset;
            changed = true;
          }
        } else if (changed || (resetMissing && liveResState.offset !== 0)) {
          liveResState.offset = 0;
        }
        return { changed, hasUrlFilter: hasUrlFilter || hasPage };
      }

      document.querySelectorAll("[data-res-quick]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const val = btn.getAttribute("data-res-quick") || "all";
          resState.status = resState.status === val && val !== "all" ? "all" : val;
          syncQuickStatusButtons();
          syncResFiltersToUrl();
          triggerLiveResourceRefresh(true);
        });
      });

      const globalSub = document.getElementById("ovGlobalSubFilter");
      const resSub = document.getElementById("ovResSubFilter");
      const costBudgetSel = document.getElementById("ovCostBudgetSelect");

      /* R058: Bidirectional global subscription/scope sync across all 7 overview panels */
      function applySubFilter(val, opts) {
        const nextVal = String(val || "all");
        if (globalSub && globalSub.value !== nextVal && Array.from(globalSub.options).some((o) => o.value === nextVal)) {
          globalSub.value = nextVal;
        }
        if (resSub && resSub.value !== nextVal && Array.from(resSub.options).some((o) => o.value === nextVal)) {
          resSub.value = nextVal;
        }
        if (costBudgetSel && !(opts && opts.fromCost) && Array.from(costBudgetSel.options).some((o) => o.value === nextVal)) {
          costBudgetSel.value = nextVal;
          activeCostBudget = nextVal;
        }
        resState.sub = nextVal;
        saveOvViewPrefs({ sub: nextVal });
        updateResActiveFilterChip();
        if (!(opts && opts.fromUrl)) syncResFiltersToUrl();
        if (!isLiveModeActive()) {
          const k = SUB_KPI[nextVal] || SUB_KPI.all;
          document.querySelectorAll("[data-ov-kpi]").forEach((el) => {
            const key = el.getAttribute("data-ov-kpi");
            if (key && k[key]) el.textContent = k[key];
          });
          renderResourceViews();
          if (typeof renderCostTrend === "function" && resolveActivePanelId() === "cost-governance") {
            renderCostTrend(activeCostBudget);
          }
          return;
        }
        liveResState.offset = 0;
        const active = resolveActivePanelId();
        hydrateActivePanel(active, { force: true });
      }
      globalSub?.addEventListener("change", () => applySubFilter(globalSub.value));
      resSub?.addEventListener("change", () => applySubFilter(resSub.value));

      function syncResTypeChips() {
        const cur = resState.type || "all";
        document.querySelectorAll("#ovResTypeChips [data-res-type-chip]").forEach((btn) => {
          const on = (btn.getAttribute("data-res-type-chip") || "all") === cur;
          btn.classList.toggle("is-active", on);
          btn.setAttribute("aria-pressed", String(on));
        });
      }
      document.getElementById("ovResTypeFilter")?.addEventListener("change", (ev) => {
        resState.type = ev.target.value;
        syncResTypeChips();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      document.querySelectorAll("#ovResTypeChips [data-res-type-chip]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextType = btn.getAttribute("data-res-type-chip") || "all";
          resState.type = nextType;
          const tSel = document.getElementById("ovResTypeFilter");
          if (tSel) ensureSelectValue(tSel, nextType, "유형");
          syncResTypeChips();
          updateResActiveFilterChip();
          syncResFiltersToUrl();
          triggerLiveResourceRefresh(true);
        });
      });
      document.getElementById("ovResStatusFilter")?.addEventListener("change", (ev) => {
        resState.status = normalizeResStatusParam(ev.target.value);
        syncQuickStatusButtons();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      let autoSwitchedToList = false;
      function setResViewUi(nextView) {
        resState.view = nextView;
        document.querySelectorAll("[data-res-view]").forEach((b) => {
          const on = b.getAttribute("data-res-view") === nextView;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
          b.setAttribute("aria-pressed", String(on));
        });
      }
      document.getElementById("ovResRgFilter")?.addEventListener("change", (ev) => {
        resState.rg = String(ev.target.value || "all").trim() || "all";
        if (resState.rg !== "all" && resState.view === "cluster") {
          autoSwitchedToList = true;
          setResViewUi("list");
        }
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      document.getElementById("ovResEnvFilter")?.addEventListener("change", (ev) => {
        resState.env = normalizeResEnvParam(ev.target.value);
        if (resState.env !== "all" && resState.view === "cluster") {
          autoSwitchedToList = true;
          setResViewUi("list");
        }
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      let lastJumpResourceSeq = 0;
      window.addEventListener("fdai:jump-resource", (ev) => {
        const d = (ev && ev.detail) || {};
        lastJumpResourceSeq += 1;
        const wasDashboardV2 = resolveActivePanelId() === "resources";
        if (!wasDashboardV2) {
          if (typeof window.activatePanel === "function") {
            window.activatePanel("resources");
          } else if (typeof window.fdaiV1ActivatePanel === "function") {
            window.fdaiV1ActivatePanel("resources", true);
          } else if (typeof activateOverviewPanel === "function") {
            activateOverviewPanel("resources", true);
          }
        }
        const targetQuery = String(d.q || "").trim();
        const targetItem = String(d.item || "").trim();
        const reqView = String(d.view || "").trim().toLowerCase();

        if (targetItem) {
          const hasNarrowingFilter = (resState.sub && resState.sub !== "all")
            || (resState.rg && resState.rg !== "all")
            || (resState.type && resState.type !== "all")
            || (resState.status && resState.status !== "all")
            || (resState.env && resState.env !== "all");
          if (hasNarrowingFilter) {
            const lowItem = targetItem.toLowerCase();
            const inCurrentPool = activeResourceList().some((r) => {
              const rid = String(r.id || "").toLowerCase();
              const rname = String(r.name || "").toLowerCase();
              return rid === lowItem || rname === lowItem;
            });
            if (!inCurrentPool) {
              resState.sub = "all";
              resState.rg = "all";
              resState.type = "all";
              resState.status = "all";
              resState.env = "all";
              if (globalSub) globalSub.value = "all";
              if (resSub) ensureSelectValue(resSub, "all", "스코프");
              const rgSel = document.getElementById("ovResRgFilter");
              if (rgSel) ensureSelectValue(rgSel, "all", "RG");
              const tSel = document.getElementById("ovResTypeFilter");
              if (tSel) ensureSelectValue(tSel, "all", "유형", { strictExisting: true });
              const eSel = document.getElementById("ovResEnvFilter");
              if (eSel) ensureSelectValue(eSel, "all", "환경", { strictExisting: true });
              syncResTypeChips();
              syncQuickStatusButtons();
            }
          }
        }

        resState.query = targetQuery;
        const sInp = document.getElementById("ovResSearch");
        if (sInp) sInp.value = targetQuery;

        if (targetItem) {
          const nextView = (reqView === "hex" || reqView === "list") ? reqView : "list";
          setResViewUi(nextView);
        } else if (reqView === "list" || reqView === "hex" || reqView === "cluster") {
          setResViewUi(reqView);
        } else if (targetQuery && resState.view === "cluster") {
          autoSwitchedToList = true;
          setResViewUi("list");
        }
        if (typeof updateResViewChrome === "function") updateResViewChrome();

        const isStaticMock = /\.html$/i.test(location.pathname || "");
        if (targetItem) {
          lastAppliedDeepLinkKey = "";
          if (typeof dismissedOverviewDeepLinks !== "undefined") {
            dismissedOverviewDeepLinks.delete(`resources::${targetItem}`);
          }
          pendingJumpResource = { id: targetItem, query: targetQuery, forceOpen: true, ts: Date.now() };
          resState.selectedId = targetItem;
          if (typeof ovSetSelectedItem === "function") {
            ovSetSelectedItem(targetItem, true);
          }
          if (!isStaticMock && !String(location.pathname || "").startsWith("/overview/resources")) {
            const fallbackUrl = window.fdaiV1Selection && typeof window.fdaiV1Selection.buildItemUrl === "function"
              ? window.fdaiV1Selection.buildItemUrl("resources", targetItem, {
                q: targetQuery || undefined,
                view: resState.view && resState.view !== "cluster" ? resState.view : undefined,
              })
              : `/overview/resources?item=${encodeURIComponent(targetItem)}`;
            try { history.pushState({ panelId: "resources", itemId: targetItem }, "", fallbackUrl); } catch (_e) {}
          }
        } else {
          pendingJumpResource = null;
          if (!isStaticMock && !String(location.pathname || "").startsWith("/overview/resources")) {
            try {
              history.pushState(
                { panelId: "resources" },
                "",
                `/overview/resources${location.search || ""}${location.hash || ""}`
              );
            } catch (_e) {}
          }
        }

        updateResActiveFilterChip();
        syncResFiltersToUrl();

        if (targetItem) {
          const appliedImmediately = applyDeepLinkSelection("resources", {
            fromJump: true,
            keepPending: isLiveModeActive(),
          });
          if (!appliedImmediately && isLiveModeActive() && typeof clearResourceInspector === "function") {
            clearResourceInspector("선택한 리소스의 6축 상태를 불러오는 중입니다...");
            resState.selectedId = targetItem;
          }
        }
        triggerLiveResourceRefresh(true);
        if (!isLiveModeActive() && targetItem) {
          applyDeepLinkSelection("resources", { fromJump: true });
        }
        if (typeof ev.preventDefault === "function") ev.preventDefault();
      });
      let prevResFilterSnap = null;
      let resUndoTimer = null;

      function updateResActiveFilterChip() {
        const chip = document.getElementById("ovResActiveFilterChip");
        const clr = document.getElementById("ovResSearchClear");
        if (clr) clr.hidden = !String(resState.query || "").trim();
        if (!chip) return;
        let cnt = 0;
        if (resState.sub && resState.sub !== "all") cnt += 1;
        if (resState.rg && resState.rg !== "all") cnt += 1;
        if (resState.type && resState.type !== "all") cnt += 1;
        if (resState.status && resState.status !== "all") cnt += 1;
        if (resState.env && resState.env !== "all") cnt += 1;
        if (String(resState.query || "").trim()) cnt += 1;
        chip.hidden = cnt === 0;
        if (cnt > 0) chip.textContent = `필터 ${cnt}개 적용 중 · 초기화 ×`;
      }

      function resetResourceFiltersWithUndo() {
        const hasAny = (resState.sub && resState.sub !== "all")
          || (resState.rg && resState.rg !== "all")
          || (resState.type && resState.type !== "all")
          || (resState.status && resState.status !== "all")
          || (resState.env && resState.env !== "all")
          || Boolean(String(resState.query || "").trim());
        if (hasAny) {
          prevResFilterSnap = {
            sub: resState.sub,
            rg: resState.rg,
            type: resState.type,
            status: resState.status,
            env: resState.env,
            query: resState.query,
          };
          const undoBtn = document.getElementById("ovResUndoResetBtn");
          if (undoBtn) {
            undoBtn.hidden = false;
            if (resUndoTimer) window.clearTimeout(resUndoTimer);
            resUndoTimer = window.setTimeout(() => { undoBtn.hidden = true; }, 8000);
          }
        }
        resState.sub = "all";
        resState.rg = "all";
        resState.type = "all";
        resState.status = "all";
        resState.env = "all";
        resState.query = "";
        liveResState.offset = 0;
        if (autoSwitchedToList) {
          autoSwitchedToList = false;
          setResViewUi("cluster");
        }
        if (globalSub) globalSub.value = "all";
        if (resSub) resSub.value = "all";
        const rgSel = document.getElementById("ovResRgFilter");
        if (rgSel) rgSel.value = "all";
        const tSel = document.getElementById("ovResTypeFilter");
        if (tSel) tSel.value = "all";
        const eSel = document.getElementById("ovResEnvFilter");
        if (eSel) eSel.value = "all";
        const sInp = document.getElementById("ovResSearch");
        if (sInp) sInp.value = "";
        syncResTypeChips();
        syncQuickStatusButtons();
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      }

      const restoreAutoSwitchedViewIfEmpty = () => {
        if (autoSwitchedToList && !String(resState.query || "").trim() && resState.env === "all" && resState.rg === "all") {
          autoSwitchedToList = false;
          setResViewUi("cluster");
        }
      };

      const debouncedResSearch = ovDebounce((seq) => {
        if (typeof seq === "number" && seq !== lastJumpResourceSeq) return;
        if (String(resState.query || "").trim() && resState.view === "cluster") {
          autoSwitchedToList = true;
          setResViewUi("list");
        } else {
          restoreAutoSwitchedViewIfEmpty();
        }
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        if (isLiveModeActive() && resolveActivePanelId() === "resources") {
          triggerLiveResourceRefresh(true);
        } else {
          renderResourceViews();
        }
      }, 240);
      document.getElementById("ovResSearch")?.addEventListener("input", (ev) => {
        resState.query = ev.target.value;
        updateResActiveFilterChip();
        debouncedResSearch(lastJumpResourceSeq);
      });
      document.getElementById("ovResSearch")?.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape" && ev.target.value) {
          ev.target.value = "";
          resState.query = "";
          restoreAutoSwitchedViewIfEmpty();
          updateResActiveFilterChip();
          syncResFiltersToUrl();
          triggerLiveResourceRefresh(true);
        }
      });
      document.getElementById("ovResSearchClear")?.addEventListener("click", () => {
        const sInp = document.getElementById("ovResSearch");
        if (sInp) { sInp.value = ""; sInp.focus(); }
        resState.query = "";
        restoreAutoSwitchedViewIfEmpty();
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      document.getElementById("ovResActiveFilterChip")?.addEventListener("click", resetResourceFiltersWithUndo);
      document.getElementById("ovResResetBtn")?.addEventListener("click", resetResourceFiltersWithUndo);
      document.getElementById("ovResUndoResetBtn")?.addEventListener("click", () => {
        if (!prevResFilterSnap) return;
        resState.sub = prevResFilterSnap.sub || "all";
        resState.rg = prevResFilterSnap.rg || "all";
        resState.type = prevResFilterSnap.type || "all";
        resState.status = prevResFilterSnap.status || "all";
        resState.env = prevResFilterSnap.env || "all";
        resState.query = prevResFilterSnap.query || "";
        if (globalSub) globalSub.value = resState.sub;
        if (resSub) ensureSelectValue(resSub, resState.sub, "스코프");
        const rgSel = document.getElementById("ovResRgFilter");
        if (rgSel) ensureSelectValue(rgSel, resState.rg, "RG");
        const tSel = document.getElementById("ovResTypeFilter");
        if (tSel) ensureSelectValue(tSel, resState.type, "유형", { strictExisting: true });
        const eSel = document.getElementById("ovResEnvFilter");
        if (eSel) ensureSelectValue(eSel, resState.env, "환경", { strictExisting: true });
        const sInp = document.getElementById("ovResSearch");
        if (sInp) sInp.value = resState.query;
        const undoBtn = document.getElementById("ovResUndoResetBtn");
        if (undoBtn) undoBtn.hidden = true;
        prevResFilterSnap = null;
        syncResTypeChips();
        syncQuickStatusButtons();
        updateResActiveFilterChip();
        syncResFiltersToUrl();
        triggerLiveResourceRefresh(true);
      });
      let resPagingBusy = false;
      document.getElementById("ovResPrevBtn")?.addEventListener("click", async () => {
        if (!isLiveModeActive() || resPagingBusy || liveResState.offset <= 0) return;
        resPagingBusy = true;
        liveResState.offset = Math.max(0, liveResState.offset - liveResState.limit);
        syncResFiltersToUrl();
        try { await hydrateActivePanel("resources", { force: true }); } finally { resPagingBusy = false; }
      });
      document.getElementById("ovResNextBtn")?.addEventListener("click", async () => {
        if (!isLiveModeActive() || resPagingBusy) return;
        if (liveResState.offset + liveResState.limit >= liveResState.filteredCount) return;
        resPagingBusy = true;
        liveResState.offset += liveResState.limit;
        syncResFiltersToUrl();
        try { await hydrateActivePanel("resources", { force: true }); } finally { resPagingBusy = false; }
      });
      document.getElementById("ovInspCopyLinkBtn")?.addEventListener("click", async (ev) => {
        if (!resState.selectedId) return;
        const btn = ev.currentTarget;
        const url = new URL(ovBuildItemUrl("resources", resState.selectedId), window.location.origin).toString();
        try {
          if (navigator.clipboard && navigator.clipboard.writeText) {
            await navigator.clipboard.writeText(url);
          }
          flashBtnFeedback(btn, "복사됨 ✓", 1800);
          if (window.fdaiShowToast) window.fdaiShowToast("선택 리소스 고유 링크를 복사했습니다.");
        } catch (_e) {
          flashBtnFeedback(btn, "링크 준비됨 ✓", 1800);
          if (window.fdaiShowToast) window.fdaiShowToast(`고유 링크: ${url}`);
        }
      });
      document.getElementById("ovResExpandAllBtn")?.addEventListener("click", () => {
        activeResourceList().forEach((r) => {
          const k = r.sub || r.rg || "default";
          resBandOpenState.set(k, true);
        });
        renderResourceViews();
        if (window.fdaiShowToast) window.fdaiShowToast("모든 리소스 그룹을 펼쳤습니다.");
      });
      document.getElementById("ovResCollapseAllBtn")?.addEventListener("click", () => {
        activeResourceList().forEach((r) => {
          const k = r.sub || r.rg || "default";
          resBandOpenState.set(k, false);
        });
        renderResourceViews();
        if (window.fdaiShowToast) window.fdaiShowToast("모든 리소스 그룹을 접었습니다.");
      });
      function exportOverviewResourcesCsv() {
        const filename = `fdai-resources-${resState.lens || "resource"}.csv`;
        const tbl = document.getElementById("tbl-ov-resources");
        if (tbl && typeof window.fdaiExportTableCsv === "function") {
          window.fdaiExportTableCsv(tbl, filename);
          if (window.fdaiShowToast) window.fdaiShowToast("현재 리소스 목록을 CSV로 저장했습니다.");
          return;
        }
        if (tbl && window.fdaiV1Table?.exportCsv) {
          window.fdaiV1Table.exportCsv(tbl, filename);
          if (window.fdaiShowToast) window.fdaiShowToast("현재 리소스 목록을 CSV로 저장했습니다.");
          return;
        }
        const items = activeResourceList();
        const safe = window.fdaiV1Table?.csvSafeCell || csvSafeCell;
        const lines = [["리소스", "유형", "스코프", "리소스 그룹", LENS_NAMES[resState.lens] || "리소스 종합 상태", "상태"].map(safe).join(",")];
        items.forEach((r) => {
          lines.push([
            r.name || r.id || "",
            ovHumanize.resourceType(r.resource_type || r.type || ""),
            r.sub || "",
            r.rg || "",
            humanizeResourceAxis(resState.lens, r),
            r.statusLabel || "",
          ].map(safe).join(","));
        });
        const blob = new Blob(["\uFEFF" + lines.join("\n")], { type: "text/csv;charset=utf-8;" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = filename;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(url), 1000);
        if (window.fdaiShowToast) window.fdaiShowToast(`리소스 ${items.length}건을 CSV로 내보냈습니다.`);
      }
      document.getElementById("ovResCsvBtn")?.addEventListener("click", exportOverviewResourcesCsv);
      document.getElementById("ovResCsvQuickBtn")?.addEventListener("click", exportOverviewResourcesCsv);
      document.getElementById("ovResEmptyResetBtn")?.addEventListener("click", resetResourceFiltersWithUndo);

      /* Wave 2: Shared safe JSON copy helper (fdaiCopyJson preferred, clipboard fallback) */
      function ovCopyJsonSafe(payload, label) {
        if (typeof window.fdaiCopyJson === "function") {
          window.fdaiCopyJson(payload, label);
          return;
        }
        const text = JSON.stringify(payload, null, 2);
        if (typeof window.fdaiCopyText === "function") {
          window.fdaiCopyText(text, label);
          return;
        }
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(text).then(() => {
            if (window.fdaiShowToast) window.fdaiShowToast(`${label} 복사 완료`);
          }).catch((_e) => { window.__fdaiReportDiag?.("overview", _e); });
        }
      }

      /* W2-023: resources summary JSON safe copy */
      document.getElementById("ovResCopyJsonBtn")?.addEventListener("click", () => {
        const items = activeResourceList();
        ovCopyJsonSafe({
          panel: "resources",
          mode: isLiveModeActive() ? "live" : "sample",
          filters: { sub: resState.sub, type: resState.type, status: resState.status, lens: resState.lens, query: resState.query || "" },
          shown_count: items.length,
          total_count: isLiveModeActive() ? (liveResState.totalCount || 0) : 2213,
          sample_resources: items.slice(0, 10).map((r) => ({ name: r.name || r.id, type: r.resource_type || r.type, sub: r.sub, status: r.statusLabel })),
        }, "리소스 현황 요약 JSON");
      });

      /* W2-024: operating-outcomes snapshot JSON copy & period comparison badge */
      document.getElementById("ovOutCopyJsonBtn")?.addEventListener("click", () => {
        const getTxt = (id) => (document.getElementById(id)?.textContent || "").trim() || "미측정";
        ovCopyJsonSafe({
          panel: "operating-outcomes",
          mode: isLiveModeActive() ? "live" : "sample",
          period: getTxt("ovOutKpiPeriodTag"),
          detected: getTxt("ovOutKpiDetected"),
          key_alerts: getTxt("ovOutKpiAlerts"),
          noise_suppression: getTxt("ovOutKpiSuppress"),
          precision: getTxt("ovOutKpiPrecision"),
          autonomous_resolved: getTxt("ovOutKpiAuto"),
        }, "운영 성과 스냅샷 JSON");
      });
      document.querySelectorAll("#ovOutcomePeriodGroup [data-out-period]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const p = btn.getAttribute("data-out-period") || "30d";
          const b = document.getElementById("ovOutPeriodCompareBadge");
          if (b) {
            const pKo = p === "1d" ? "1일" : p === "7d" ? "7일" : p === "90d" ? "90일" : "30일";
            if (isLiveModeActive()) {
              setBadgeWithDot(b, "cs-badge tone-neutral", `${pKo} 기준 · 실제 데이터 조회 중...`);
            } else {
              setBadgeWithDot(b, "cs-badge tone-live", `${pKo} 기준 · 불필요 알림 억제 유지`);
            }
          }
        });
      });

      /* 3. Operating Outcomes: Detection & Core-Alert-First (1d / 7d / 30d / 90d) */
      const OUTCOME_AUTH_META = {
        observe: { label: "감시 전용", tone: "neutral", tip: "변경 권한 없음: 문제 탐지·기록·핵심 알림만 수행 (Shadow)" },
        approval: { label: "승인 후 조치", tone: "human", tip: "운영자의 명시적 승인 이후에만 조치 실행" },
        auto: { label: "자동 조치", tone: "live", tip: "7대 안전장치 검증 통과 범위에서 자동 복구·조치 (Enforce)" },
      };
      const OUTCOME_DOMAIN_META = {
        sre: { label: "SRE", tone: "sre" },
        sec: { label: "보안", tone: "sec" },
        cfg: { label: "설정·변경", tone: "neutral" },
        cost: { label: "비용", tone: "live" },
      };
      const OUTCOME_RULES_BASE = [
        { id: "rule.aks.cpu_saturation", name: "AKS CPU 포화 예측", domain: "sre", auth: "observe", resource: "prod-aks-02", icon: "/azure-icons/kubernetes-services.svg", d1: 2, d7: 11, d30: 42, d90: 124, a1: 1, a7: 2, a30: 5, a90: 14, auto30: null, ch: "Teams · 확인 완료 (3분)", href: "/operations/incidents", desc: "노드 풀 CPU 사용률이 5분 내 85% 임계치에 도달할 추세를 사전 포착했습니다. 감시 전용 권한이므로 변경 없이 핵심 알림만 발송합니다." },
        { id: "rule.oom.memory_pressure", name: "컨테이너 메모리 부족 위험", domain: "sre", auth: "observe", resource: "orders-api-pod", icon: "/azure-icons/kubernetes-services.svg", d1: 1, d7: 7, d30: 24, d90: 71, a1: 1, a7: 2, a30: 4, a90: 11, auto30: null, ch: "Teams · 메모리 한도 검토", href: "/operations/incidents", desc: "컨테이너 작업 세트 메모리가 OOM 한도의 88%를 지속 초과해 재시작 위험을 사전에 감지하고 운영자에게 알렸습니다." },
        { id: "rule.kv.temp_ip_expiry", name: "Key Vault 임시 예외 만료", domain: "sec", auth: "approval", resource: "kv-prod-kr", icon: "/azure-icons/key-vault.svg", d1: 1, d7: 8, d30: 31, d90: 88, a1: 1, a7: 2, a30: 6, a90: 16, auto30: 4, ch: "담당자 승인 요청 8841 대기", href: "/operations/hil-queue", desc: "임시 허용 IP 예외 규칙이 만료 시각을 경과해 보안 노출 위험을 감지하고 승인 후 회수 초안을 생성했습니다." },
        { id: "rule.pg.pool_exhaustion", name: "PostgreSQL 연결 풀 포화", domain: "sre", auth: "approval", resource: "pg-orders-kr", icon: "/azure-icons/postgresql.svg", d1: 1, d7: 6, d30: 28, d90: 79, a1: 0, a7: 1, a30: 4, a90: 10, auto30: 8, ch: "Pager · 읽기 복제본 분산", href: "/operations/hil-queue", desc: "연결 풀 점유율 92% 급증과 p95 지연 상승을 포착하고 읽기 복제본 분산 조치를 승인 관문으로 전달했습니다." },
        { id: "rule.redis.latency_spike", name: "Redis 응답 지연 급증", domain: "sre", auth: "auto", resource: "kr-central-redis", icon: "/azure-icons/cache-redis.svg", d1: 3, d7: 14, d30: 52, d90: 158, a1: 0, a7: 0, a30: 1, a90: 3, auto30: 51, ch: "자동 회복 · 알림 억제", href: "/evidence/audit", desc: "일시적 응답 지연 급증을 자동 조치 권한으로 즉시 완화하고 반복 알림 51건을 억제했습니다." },
        { id: "rule.nsg.open_port_drift", name: "방화벽 개방 포트 변경 감지", domain: "cfg", auth: "observe", resource: "nsg-prod-edge", icon: "/azure-icons/network-security-group.svg", d1: 1, d7: 5, d30: 19, d90: 54, a1: 0, a7: 1, a30: 3, a90: 8, auto30: null, ch: "Slack · 변경 담당자 확인", href: "/operations/configuration-baselines", desc: "기준선 외 포트 개방 변경을 즉시 감지해 보안·네트워크 담당자에게 변경 이력과 함께 알렸습니다." },
        { id: "rule.finops.idle_gpu", name: "유휴 GPU 장기 미사용", domain: "cost", auth: "observe", resource: "kr-batch-gpu01", icon: "/azure-icons/virtual-machine.svg", d1: 0, d7: 4, d30: 14, d90: 41, a1: 0, a7: 1, a30: 2, a90: 5, auto30: null, ch: "Slack · 월 $1,420 절감 후보", href: "/overview/cost-governance", desc: "14일 이상 사용률 5% 미만인 유휴 GPU 노드를 식별해 비용 절감 대상 알림을 전달했습니다." },
      ];
      const OUTCOME_PERIODS = {
        "1d": { label: "1일", scale: 0.05, samples: "58건", precision: "100%", validTxt: "유효 3 / 3건 · 오탐 0건", chChat: "2건 (평균 확인 2분)", chHil: "1건 (대기 1)", chPager: "0건", labels: ["00시", "04시", "08시", "12시", "16시", "20시", "현재"], detSeries: [1, 1, 2, 1, 2, 1, 1], alertSeries: [0, 0, 1, 0, 1, 0, 1], auto: { v: "75.0%", w: 75, d: "기준 대비 +27.0%p" }, human: { v: "3.4건", w: 14, d: "-81.1% 감소" }, mttr: { v: "5m 20s", w: 21, d: "-75.8% 단축" } },
        "7d": { label: "7일", scale: 0.28, samples: "312건", precision: "96.0%", validTxt: "유효 9 / 9건 · 오탐 0건", chChat: "5건 (평균 확인 3분)", chHil: "3건 (대기 1 · 승인 2)", chPager: "1건 (확인 완료)", labels: ["6일 전", "5일 전", "4일 전", "3일 전", "2일 전", "어제", "오늘"], detSeries: [6, 8, 7, 9, 8, 9, 8], alertSeries: [1, 1, 1, 2, 1, 2, 1], auto: { v: "73.1%", w: 73, d: "기준 대비 +25.1%p" }, human: { v: "3.8건", w: 15, d: "-78.9% 감소" }, mttr: { v: "5m 48s", w: 23, d: "-73.6% 단축" } },
        "30d": { label: "30일", scale: 1.0, samples: "1,280건", precision: "94.7%", validTxt: "유효 24 / 25건 · 오탐 1건", chChat: "13건 (평균 확인 3분)", chHil: "9건 (대기 2 · 승인 7)", chPager: "3건 (전원 확인 완료)", labels: ["30일 전", "25일 전", "20일 전", "15일 전", "10일 전", "5일 전", "오늘"], detSeries: [26, 30, 29, 34, 31, 32, 28], alertSeries: [3, 4, 3, 5, 4, 3, 3], auto: { v: "72.0%", w: 72, d: "기준 대비 +24.0%p" }, human: { v: "4.2건", w: 17, d: "-76.7% 감소" }, mttr: { v: "6m 12s", w: 25, d: "-71.8% 단축" } },
        "90d": { label: "90일", scale: 2.9, samples: "3,840건", precision: "93.8%", validTxt: "유효 63 / 67건 · 오탐 4건", chChat: "36건 (평균 확인 4분)", chHil: "22건 (승인 20 · 보류 2)", chPager: "9건 (전원 확인 완료)", labels: ["90일 전", "75일 전", "60일 전", "45일 전", "30일 전", "15일 전", "오늘"], detSeries: [82, 88, 91, 96, 85, 89, 84], alertSeries: [10, 11, 9, 12, 9, 8, 8], auto: { v: "69.0%", w: 69, d: "기준 대비 +21.0%p" }, human: { v: "5.1건", w: 21, d: "-71.7% 감소" }, mttr: { v: "7m 05s", w: 29, d: "-67.8% 단축" } },
      };
      let outPeriod = "30d";
      let outDomain = "all";
      let outSearch = "";

      function ruleCountsForPeriod(r, period) {
        const det = period === "1d" ? r.d1 : period === "7d" ? r.d7 : period === "90d" ? r.d90 : r.d30;
        const alt = period === "1d" ? r.a1 : period === "7d" ? r.a7 : period === "90d" ? r.a90 : r.a30;
        const autoN = r.auto30 === null ? null : Math.max(0, Math.round(r.auto30 * (OUTCOME_PERIODS[period]?.scale || 1)));
        const suppress = det > 0 ? Math.max(0, Math.round(((det - alt) / det) * 100)) : 100;
        return { det, alt, autoN, suppress };
      }

      function renderOutcomeTrend() {
        const p = OUTCOME_PERIODS[outPeriod] || OUTCOME_PERIODS["30d"];
        const set = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = v; };
        const q = outSearch.trim().toLowerCase();
        const filtered = OUTCOME_RULES_BASE.filter((r) => {
          if (outDomain !== "all" && r.domain !== outDomain) return false;
          if (q && !(r.name.toLowerCase().includes(q) || r.id.toLowerCase().includes(q) || r.resource.toLowerCase().includes(q))) return false;
          return true;
        });

        let totDet = 0, totAlt = 0, totAuto = 0, totObsOnly = 0;
        const byDom = { sre: 0, sec: 0, cfg: 0, cost: 0 };
        filtered.forEach((r) => {
          const c = ruleCountsForPeriod(r, outPeriod);
          totDet += c.det;
          totAlt += c.alt;
          byDom[r.domain] = (byDom[r.domain] || 0) + c.det;
          if (c.autoN === null) totObsOnly += c.det;
          else totAuto += c.autoN;
        });
        const suppressPct = totDet > 0 ? (((totDet - totAlt) / totDet) * 100).toFixed(1) : "100.0";
        const obsShare = totDet > 0 ? ((totObsOnly / totDet) * 100).toFixed(1) : "0.0";

        set("ovOutKpiDetectLabel", "규칙 탐지 문제");
        set("ovOutKpiPeriodTag", p.label);
        set("ovOutKpiDetected", `${totDet.toLocaleString()}건`);
        set("ovOutKpiBreakdown", `SRE ${byDom.sre} · 보안 ${byDom.sec} · 설정 ${byDom.cfg} · 비용 ${byDom.cost}`);
        set("ovOutKpiAlertLabel", "담당자 핵심 알림");
        set("ovOutKpiAlerts", `${totAlt.toLocaleString()}건`);
        set("ovOutKpiSuppress", `불필요 알림 ${suppressPct}% 억제`);
        set("ovOutKpiAlertSplit", `중복·일시 알림 ${Math.max(0, totDet - totAlt)}건 자동 억제`);
        set("ovOutKpiPrecLabel", "핵심 알림 정밀도");
        set("ovOutKpiPrecTag", "유효 대응률");
        set("ovOutKpiPrecision", p.precision);
        set("ovOutKpiPrecMeta", p.validTxt);
        set("ovOutKpiAutoLabel", "자율 해결 (권한 범위)");
        set("ovOutKpiAuthState", "권한 부여 범위");
        set("ovOutKpiAuto", totAuto > 0 ? `${totAuto.toLocaleString()}건` : "미실행");
        set("ovOutKpiAutoMeta", `감시 전용 ${totObsOnly}건은 변경 미실행`);
        set("ovOutRuleCountBadge", `${filtered.length}개 활성 규칙`);
        set("ovOutTopAlertsTitle", "우선 확인 필요 항목");
        set("ovOutAlertSub", `${p.label} 동안 담당자에게 전달된 최우선 항목`);
        set("ovOutSummaryCardTitle", "알림 전달 채널 · 응답 요약");
        const outSec = document.querySelector('.panel-view[data-panel-id="operating-outcomes"]');
        const chLabels = outSec ? outSec.querySelectorAll("aside .ov-inspector-card:nth-child(2) .insp-kv > span") : [];
        if (chLabels[0]) chLabels[0].textContent = "Teams / Slack 핵심 알림";
        if (chLabels[1]) chLabels[1].textContent = "승인 대기함 (승인 후 조치)";
        if (chLabels[2]) chLabels[2].textContent = "긴급 호출 (온콜)";
        if (chLabels[3]) chLabels[3].textContent = "감시 전용(변경 미실행) 비중";
        set("ovOutChChat", p.chChat);
        set("ovOutChHil", p.chHil);
        set("ovOutChPager", p.chPager);
        set("ovOutChShadow", `${obsShare}% (안전 관찰 우선)`);
        set("ovOutAutoTierMeta", `권한 부여 ${totAuto}건 기준 · 감시 전용 규칙 제외 · 정책 위반 0건`);
        set("ovOutcomeTrendTitle", `${p.label} 규칙 탐지 문제 vs 담당자 핵심 알림`);
        set("ovOutcomeTrendDesc", "연한 막대는 규칙으로 포착한 전체 항목, 진한 선·점은 중복·경미 경보를 걸러 담당자에게 전달한 핵심 알림입니다.");
        set("ovOutcomeLegendBar", "규칙 탐지 문제");
        set("ovOutcomeLegendLine", "담당자 핵심 알림");
        set("ovOutColEval", "탐지");
        set("ovOutColAlert", "핵심 알림");
        set("ovOutColSuppress", "알림 억제율");
        set("ovOutColComp", "자동 조치");
        set("ovCmpLabelAuto", "1. 권한 부여 범위 자동 해결률");
        set("ovCmpLabelHuman", "2. 100건당 담당자 확인 요청 (낮을수록 좋음)");
        set("ovCmpLabelMttr", "3. 평균 복구 시간");

        set("ovCmpValAuto", p.auto.v);
        set("ovCmpDeltaAuto", p.auto.d);
        set("ovCmpValHuman", p.human.v);
        set("ovCmpDeltaHuman", p.human.d);
        set("ovCmpValMttr", p.mttr.v);
        set("ovCmpDeltaMttr", p.mttr.d);
        const barAuto = document.getElementById("ovCmpBarAuto");
        const barHuman = document.getElementById("ovCmpBarHuman");
        const barMttr = document.getElementById("ovCmpBarMttr");
        if (barAuto) barAuto.style.width = `${p.auto.w}%`;
        if (barHuman) barHuman.style.width = `${p.human.w}%`;
        if (barMttr) barMttr.style.width = `${p.mttr.w}%`;
        const metaEl = document.getElementById("ovOutcomeEvidenceMeta");
        if (metaEl) {
          const strongS = document.createElement("strong");
          strongS.textContent = String(p.samples || "");
          const monoS = document.createElement("span");
          monoS.className = "ov-num-cell";
          monoS.textContent = "샘플 운영 이력";
          metaEl.replaceChildren(
            document.createTextNode("운영 기록 "),
            strongS,
            document.createTextNode(" · 출처 "),
            monoS,
            document.createTextNode(" · 감시 전용 + 승인 후 조치 우선")
          );
        }

        // Render Rule Outcomes Table (DOM API only)
        const tbody = document.getElementById("ovOutcomeRuleTbody");
        if (tbody) {
          const frag = document.createDocumentFragment();
          if (!filtered.length) {
            const tr = createEl("tr", "empty-row");
            const td = createEl("td", "", "선택한 영역·검색 조건에 해당하는 규칙 성과가 없습니다.");
            td.colSpan = 8;
            tr.appendChild(td);
            frag.appendChild(tr);
          } else {
            filtered.forEach((r) => {
              const c = ruleCountsForPeriod(r, outPeriod);
              const auth = OUTCOME_AUTH_META[r.auth];
              const dom = OUTCOME_DOMAIN_META[r.domain];
              const facts = `규칙명|${r.name};규칙 ID|${r.id};조치 권한|${auth.label};대표 리소스|${r.resource};${p.label} 탐지|${c.det}건;사람 핵심 알림|${c.alt}건 (노이즈 ${c.suppress}% 억제);자동 조치|${c.autoN === null ? "미실행 (감시 전용)" : `${c.autoN}건`}`;
              const tr = document.createElement("tr");
              tr.setAttribute("data-rule-id", r.id);
              tr.tabIndex = 0;

              const tdName = createEl("td", "cell-strong", r.name);
              tdName.setAttribute("data-tip", `규칙 ID: ${r.id} · 대표 리소스: ${r.resource}`);
              tr.appendChild(tdName);

              const tdDom = document.createElement("td");
              tdDom.appendChild(createEl("span", `cs-badge tone-${dom.tone}`, dom.label));
              tr.appendChild(tdDom);

              const tdAuth = document.createElement("td");
              const authBadge = createEl("span", `cs-badge tone-${auth.tone}`);
              authBadge.setAttribute("data-tip", auth.tip);
              authBadge.append(createEl("span", "cs-dot"), document.createTextNode(auth.label));
              tdAuth.appendChild(authBadge);
              tr.appendChild(tdAuth);

              tr.appendChild(createEl("td", "ov-num-cell", `${c.det}건`));
              tr.appendChild(createEl("td", "ov-num-cell cell-strong", `${c.alt}건`));
              tr.appendChild(createEl("td", "ov-num-cell", `${c.suppress}%`));

              const tdAuto = document.createElement("td");
              if (c.autoN === null) {
                const muted = createEl("span", "cell-muted", "-");
                muted.setAttribute("data-tip", "감시 전용 규칙: 변경 권한 없음");
                tdAuto.appendChild(muted);
              } else {
                tdAuto.appendChild(createEl("span", "cell-strong ov-num-cell", `${c.autoN}건`));
              }
              tr.appendChild(tdAuto);

              const tdAct = document.createElement("td");
              const btn = createEl("button", "cs-btn cs-btn-sm", "규칙 상세");
              btn.type = "button";
              btn.setAttribute("data-action-surface", "sidebar");
              setDrawerAttrs(btn, {
                itemId: `rule:${r.id}`,
                title: r.name,
                meta: `${dom.label} · ${auth.label} · ${p.label}`,
                facts,
                body: r.desc,
                href: safeRouteHref(r.href),
                hrefLabel: "관련 운영 화면 열기 →",
              });
              tdAct.appendChild(btn);
              tr.appendChild(tdAct);
              frag.appendChild(tr);
            });
          }
          tbody.replaceChildren(frag);
        }

        // Render Top 5 Core Human Escalations (DOM API only)
        const topBox = document.getElementById("ovOutcomeTopAlerts");
        if (topBox) {
          const topItems = [...filtered]
            .map((r) => ({ r, c: ruleCountsForPeriod(r, outPeriod) }))
            .filter((x) => x.c.alt > 0)
            .sort((a, b) => b.c.alt - a.c.alt)
            .slice(0, 5);
          set("ovOutTopAlertCount", `${topItems.length}건`);
          const topFrag = document.createDocumentFragment();
          if (!topItems.length) {
            const empty = createEl("div", "", "선택한 조건에서 사람에게 전송된 핵심 알림이 없습니다.");
            empty.style.fontSize = "12.5px";
            empty.style.color = "var(--cs-text-soft)";
            empty.style.padding = "8px 0";
            topFrag.appendChild(empty);
          } else {
            topItems.forEach(({ r, c }) => {
              const dom = OUTCOME_DOMAIN_META[r.domain];
              const auth = OUTCOME_AUTH_META[r.auth];
              const facts = `문제 유형|${r.name};대상 리소스|${r.resource};조치 권한|${auth.label};핵심 알림|${c.alt}건 (${p.label});전달 상태|${r.ch}`;
              const btn = createEl("button", "insp-action-item");
              btn.type = "button";
              btn.setAttribute("data-action-surface", "sidebar");
              btn.style.display = "flex";
              btn.style.alignItems = "center";
              btn.style.justifyContent = "space-between";
              btn.style.gap = "8px";
              btn.style.textAlign = "left";
              btn.style.padding = "9px 10px";
              setDrawerAttrs(btn, {
                title: `${r.name} · ${r.resource}`,
                meta: `사람에게 보낸 핵심 알림 · ${p.label}`,
                facts,
                body: r.desc,
                href: safeRouteHref(r.href),
                hrefLabel: "관련 화면으로 이동 →",
              });
              const bodyWrap = createEl("span");
              bodyWrap.style.display = "grid";
              bodyWrap.style.gap = "4px";
              bodyWrap.style.minWidth = "0";
              bodyWrap.style.flex = "1 1 auto";
              const head = document.createElement("span");
              head.style.display = "flex";
              head.style.alignItems = "center";
              head.style.justifyContent = "space-between";
              head.style.gap = "6px";
              head.style.width = "100%";
              const iconRow = createEl("span", "ov-icon-row");
              const ico = createEl("img", "ov-az-ico");
              ico.src = safeRouteHref(r.icon, "/azure-icons/monitor.svg");
              ico.alt = "";
              ico.setAttribute("aria-hidden", "true");
              iconRow.append(ico, createEl("strong", "", r.name));
              head.append(iconRow, createEl("span", `cs-badge tone-${dom.tone}`, `${c.alt}건`));
              const sub = createEl("span", "", `${r.resource} · ${auth.label} · ${r.ch}`);
              sub.style.fontSize = "12px";
              sub.style.color = "var(--cs-text-soft)";
              bodyWrap.append(head, sub);
              btn.appendChild(bodyWrap);
              topFrag.appendChild(btn);
            });
          }
          topBox.replaceChildren(topFrag);
        }

        // Render Combo SVG Chart: Bars = Detected Issues, Line + Dots = Core Human Alerts
        const svg = document.getElementById("ovOutcomeTrendSvg");
        if (!svg) return;
        svg.setAttribute("viewBox", "0 0 720 190");
        svg.setAttribute("data-orig-vb", "0 0 720 190");
        svg.setAttribute("data-orig-vbw", "720");
        svg.setAttribute("data-orig-vbh", "190");
        svg.style.height = "";
        svg.style.maxHeight = "";
        const ratio = OUTCOME_RULES_BASE.length ? Math.max(0.15, filtered.length / OUTCOME_RULES_BASE.length) : 1;
        const detS = p.detSeries.map((v) => Math.max(1, Math.round(v * ratio)));
        const altS = p.alertSeries.map((v) => Math.round(v * ratio));
        const maxY = Math.max(...detS, 6) * 1.18;
        const denomX = Math.max(1, detS.length - 1);
        const xs = detS.map((_, i) => 56 + (i / denomX) * 612);
        const barW = 34;
        const altCoords = altS.map((v, i) => ({ x: xs[i], y: 152 - (v / maxY) * 124, v }));
        const lineD = altCoords.map((c, i) => `${i === 0 ? "M" : "L"}${c.x.toFixed(1)} ${c.y.toFixed(1)}`).join(" ");
        const svgNs = "http://www.w3.org/2000/svg";
        const mkSvg = (tag, attrs, text) => {
          const el = document.createElementNS(svgNs, tag);
          if (attrs) Object.keys(attrs).forEach((k) => el.setAttribute(k, String(attrs[k])));
          if (text !== undefined) el.textContent = String(text);
          return el;
        };
        const frag = document.createDocumentFragment();
        frag.appendChild(mkSvg("line", { x1: 44, y1: 152, x2: 688, y2: 152, stroke: "var(--cs-hairline)" }));
        frag.appendChild(mkSvg("line", { x1: 44, y1: 90, x2: 688, y2: 90, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
        frag.appendChild(mkSvg("line", { x1: 44, y1: 28, x2: 688, y2: 28, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
        frag.appendChild(mkSvg("text", { x: 38, y: 156, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, "0"));
        frag.appendChild(mkSvg("text", { x: 38, y: 94, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, Math.round(maxY / 2)));
        frag.appendChild(mkSvg("text", { x: 38, y: 32, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 }, Math.round(maxY)));
        detS.forEach((v, i) => {
          const h = Math.max(4, (v / maxY) * 124);
          const y = 152 - h;
          frag.appendChild(mkSvg("rect", {
            x: (xs[i] - barW / 2).toFixed(1),
            y: y.toFixed(1),
            width: barW,
            height: h.toFixed(1),
            rx: 3,
            fill: "var(--sig-auto)",
            "fill-opacity": "0.38",
            "data-ut-title": `${p.labels[i]} · 규칙 탐지 문제`,
            "data-ut-val": `${v}건`,
            "data-ut-meta": `사람 핵심 알림 ${altS[i]}건 · 억제 ${Math.max(0, v - altS[i])}건`,
            "data-ut-tone": "live",
          }));
        });
        frag.appendChild(mkSvg("path", {
          d: lineD,
          fill: "none",
          stroke: "var(--sig-human)",
          "stroke-width": "2.2",
          "stroke-linecap": "round",
          "stroke-linejoin": "round",
        }));
        altCoords.forEach((c, i) => {
          frag.appendChild(mkSvg("circle", {
            cx: c.x.toFixed(1),
            cy: c.y.toFixed(1),
            r: "4.5",
            fill: "var(--sig-human)",
            stroke: "var(--cs-card)",
            "stroke-width": "1.5",
            "data-ut-title": `${p.labels[i]} · 사람에게 보낸 핵심 알림`,
            "data-ut-val": `${c.v}건`,
            "data-ut-meta": `규칙 탐지 ${detS[i]}건 중 선별 · 기간 ${p.label}`,
            "data-ut-tone": "human",
          }));
          frag.appendChild(mkSvg("text", {
            x: c.x.toFixed(1),
            y: 174,
            "text-anchor": "middle",
            fill: "var(--cs-text-soft)",
            "font-size": 12,
          }, p.labels[i]));
        });
        svg.replaceChildren(frag);
      }

      function syncOutcomeFiltersToUrl(usePush) {
        if (!window.FdaiUrlState || typeof window.FdaiUrlState.set !== "function") return;
        if (resolveActivePanelId() !== "operating-outcomes") return;
        window.FdaiUrlState.set({
          period: outPeriod && outPeriod !== "30d" ? outPeriod : null,
          domain: outDomain && outDomain !== "all" ? outDomain : null,
          q: String(outSearch || "").trim() || null,
        }, { push: Boolean(usePush) });
      }

      document.querySelectorAll("[data-out-period]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextPeriod = btn.getAttribute("data-out-period") || "30d";
          const changed = outPeriod !== nextPeriod;
          outPeriod = nextPeriod;
          document.querySelectorAll("[data-out-period]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          syncOutcomeFiltersToUrl(changed);
          if (isLiveModeActive() && resolveActivePanelId() === "operating-outcomes") {
            hydrateActivePanel("operating-outcomes", { force: true });
          } else {
            renderOutcomeTrend();
          }
        });
      });
      let outDomainClickSeq = 0;
      const OUT_DOMAIN_LABELS = {
        all: "전체",
        sre: "SRE",
        sec: "보안",
        cfg: "설정·변경",
        cost: "비용",
      };

      document.querySelectorAll("[data-out-domain]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextDom = btn.getAttribute("data-out-domain") || "all";
          const wasSameAll = nextDom === "all" && outDomain === "all";
          outDomain = nextDom;
          outDomainClickSeq += 1;
          if (nextDom === "all") {
            outSearch = "";
            const sInp = document.getElementById("ovOutcomeRuleSearch");
            if (sInp) sInp.value = "";
          }
          const domGroup = document.getElementById("ovOutcomeDomainGroup");
          if (domGroup) {
            domGroup.setAttribute("data-active-domain", outDomain);
            domGroup.setAttribute("data-filter-seq", String(outDomainClickSeq));
          }
          document.querySelectorAll("[data-out-domain]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          saveOvViewPrefs({ outDomain });
          syncOutcomeFiltersToUrl(!wasSameAll);
          updateOutcomeFilterChrome();
          if (isLiveModeActive()) {
            if (liveOutData) {
              applyLiveOutcomes(liveOutData);
              if (wasSameAll) hydrateActivePanel("operating-outcomes");
            } else {
              hydrateActivePanel("operating-outcomes");
            }
          } else {
            renderOutcomeTrend();
          }
        });
      });
      function updateOutcomeFilterChrome() {
        const hasSearch = Boolean(String(outSearch || "").trim());
        const clr = document.getElementById("ovOutSearchClear");
        if (clr) clr.hidden = !hasSearch;
        const rst = document.getElementById("ovOutResetFilterBtn");
        if (rst) {
          const count = (outDomain !== "all" ? 1 : 0) + (hasSearch ? 1 : 0);
          rst.hidden = count === 0;
          if (count > 0) {
            rst.textContent = `필터 ${count}개 · 필터 초기화 ×`;
          }
        }
      }
      const debouncedOutcomeSearch = ovDebounce(() => {
        updateOutcomeFilterChrome();
        syncOutcomeFiltersToUrl(false);
        if (isLiveModeActive()) {
          if (liveOutData) applyLiveOutcomes(liveOutData);
        } else {
          renderOutcomeTrend();
        }
      }, 240);
      document.getElementById("ovOutcomeRuleSearch")?.addEventListener("input", (e) => {
        outSearch = e.target.value || "";
        updateOutcomeFilterChrome();
        debouncedOutcomeSearch();
      });
      document.getElementById("ovOutcomeRuleSearch")?.addEventListener("keydown", (e) => {
        if (e.key === "Escape" && e.target.value) {
          e.target.value = "";
          outSearch = "";
          updateOutcomeFilterChrome();
          syncOutcomeFiltersToUrl(false);
          if (isLiveModeActive()) {
            if (liveOutData) applyLiveOutcomes(liveOutData);
          } else {
            renderOutcomeTrend();
          }
        }
      });
      document.getElementById("ovOutSearchClear")?.addEventListener("click", () => {
        const inp = document.getElementById("ovOutcomeRuleSearch");
        if (inp) { inp.value = ""; inp.focus(); }
        outSearch = "";
        updateOutcomeFilterChrome();
        syncOutcomeFiltersToUrl(false);
        if (isLiveModeActive()) {
          if (liveOutData) applyLiveOutcomes(liveOutData);
        } else {
          renderOutcomeTrend();
        }
      });
      document.getElementById("ovOutResetFilterBtn")?.addEventListener("click", () => {
        outDomain = "all";
        outSearch = "";
        saveOvViewPrefs({ outDomain: "all" });
        const inp = document.getElementById("ovOutcomeRuleSearch");
        if (inp) inp.value = "";
        document.querySelectorAll("[data-out-domain]").forEach((b) => {
          const on = b.getAttribute("data-out-domain") === "all";
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        updateOutcomeFilterChrome();
        syncOutcomeFiltersToUrl(false);
        if (typeof window.fdaiAnnounce === "function") {
          window.fdaiAnnounce("운영 성과 필터를 초기화했습니다.");
        }
        if (isLiveModeActive()) hydrateActivePanel("operating-outcomes", { force: true });
        else renderOutcomeTrend();
      });
      document.getElementById("ovOutcomeRuleTbody")?.addEventListener("click", (e) => {
        if (!(e.target instanceof Element)) return;
        if (e.target.closest("button")) return;
        const tr = e.target.closest("tr[data-rule-id]");
        tr?.querySelector("button[data-drawer-title]")?.click();
      });
      document.getElementById("ovOutcomeRuleTbody")?.addEventListener("keydown", (e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        if (!(e.target instanceof Element)) return;
        if (e.target.closest("button, a")) return;
        const tr = e.target.closest("tr[data-rule-id]");
        if (!tr) return;
        e.preventDefault();
        tr.querySelector("button[data-drawer-title]")?.click();
      });

      /* 4. Verticals: Interactive 3-Axis Scorecard Selection */
      const VERTICAL_DETAILS = {
        resilience: {
          title: "복원력 (Resilience) · 세부 성과 및 추이",
          desc: "SRE 장애 감지, 자동 복구, 카오스 롤백 검증 결과를 기준선과 대조합니다.",
          link: "/operations/incidents",
          linkText: "장애 대응 열기 →",
          metrics: [["관측 이벤트", "480건"], ["자동 해결", "358건 (74.6%)"], ["평균 복구(MTTR)", "5m 40s (-62%)"], ["미해결 리스크", "2건"]],
        },
        "change-safety": {
          title: "변경 안전 (Change Safety) · 세부 성과 및 추이",
          desc: "배포 변경 사전 모의검증, 안전 정책 위반 0건, 승인 기반 실행 결과를 비교합니다.",
          link: "/governance/promotion-gates",
          linkText: "자동화 적용 심사 열기 →",
          metrics: [["관측 이벤트", "510건"], ["자동 해결", "372건 (72.9%)"], ["변경 실패율", "0.8% (기준 4.5%)"], ["정책 위반", "0건"]],
        },
        "cost-governance": {
          title: "비용 거버넌스 (FinOps) · 세부 성과 및 추이",
          desc: "유휴 리소스 절감 후보($4,820/월)와 청구 검증 절감액($2,140/월)을 구분 추적합니다.",
          link: "/overview/cost-governance",
          linkText: "비용 거버넌스 열기 →",
          metrics: [["관측 이벤트", "254건"], ["절감 후보 (추정)", "$4,820 / 월"], ["청구 검증 (확정)", "$2,140 / 월"], ["유휴 리소스", "11개"]],
        },
      };
      let activeVerticalKey = "resilience";
      let vertSelectSeq = 0;
      const VERT_SHORT_LABELS = {
        resilience: "복원력",
        "change-safety": "변경 안전",
        "cost-governance": "비용 거버넌스",
      };

      function renderVerticalDetail(key, fromUserClick) {
        activeVerticalKey = key || "resilience";
        const shortLabel = VERT_SHORT_LABELS[activeVerticalKey] || activeVerticalKey;
        const d = isLiveModeActive()
          ? (liveVertDetails && liveVertDetails[activeVerticalKey]) || {
              title: `${shortLabel} · 실측 데이터 미측정`,
              desc: "Live 모드에서 아직 해당 영역의 실측 집계 응답을 받지 못했습니다. 예제 수치나 0으로 대체하지 않습니다.",
              link: "/overview/verticals",
              linkText: "실측 새로고침",
              metrics: [
                ["관측 이벤트", "미측정"],
                ["규칙 준수", "미측정"],
                ["기준선 위반", "미측정"],
