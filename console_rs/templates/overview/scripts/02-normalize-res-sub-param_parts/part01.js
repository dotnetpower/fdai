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
            keepPending: true,
          });
          if (!appliedImmediately && typeof clearResourceInspector === "function") {
            clearResourceInspector("선택한 리소스의 6축 상태를 불러오는 중입니다...");
            resState.selectedId = targetItem;
          }
        }
        triggerLiveResourceRefresh(true);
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
        if (resolveActivePanelId() === "resources") {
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
        if (resPagingBusy || liveResState.offset <= 0) return;
        resPagingBusy = true;
        liveResState.offset = Math.max(0, liveResState.offset - liveResState.limit);
        syncResFiltersToUrl();
        try { await hydrateActivePanel("resources", { force: true }); } finally { resPagingBusy = false; }
      });
      document.getElementById("ovResNextBtn")?.addEventListener("click", async () => {
        if (resPagingBusy) return;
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
          mode: "live",
          filters: { sub: resState.sub, type: resState.type, status: resState.status, lens: resState.lens, query: resState.query || "" },
          shown_count: items.length,
          total_count: liveResState.totalCount || 0,
          sample_resources: items.slice(0, 10).map((r) => ({ name: r.name || r.id, type: r.resource_type || r.type, sub: r.sub, status: r.statusLabel })),
        }, "리소스 현황 요약 JSON");
      });

      /* W2-024: operating-outcomes snapshot JSON copy & period comparison badge */
      document.getElementById("ovOutCopyJsonBtn")?.addEventListener("click", () => {
        const getTxt = (id) => (document.getElementById(id)?.textContent || "").trim() || "미측정";
        ovCopyJsonSafe({
          panel: "operating-outcomes",
          mode: "live",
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
            setBadgeWithDot(b, "cs-badge tone-neutral", `${pKo} 기준 · 실제 데이터 조회 중...`);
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
      let outPeriod = "30d";
      let outDomain = "all";
      let outSearch = "";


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
          hydrateActivePanel("operating-outcomes", { force: true });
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
          if (liveOutData) {
            applyLiveOutcomes(liveOutData);
            if (wasSameAll) hydrateActivePanel("operating-outcomes");
          } else {
            hydrateActivePanel("operating-outcomes");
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
        if (liveOutData) applyLiveOutcomes(liveOutData);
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
          if (liveOutData) applyLiveOutcomes(liveOutData);
        }
      });
      document.getElementById("ovOutSearchClear")?.addEventListener("click", () => {
        const inp = document.getElementById("ovOutcomeRuleSearch");
        if (inp) { inp.value = ""; inp.focus(); }
        outSearch = "";
        updateOutcomeFilterChrome();
        syncOutcomeFiltersToUrl(false);
        if (liveOutData) applyLiveOutcomes(liveOutData);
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
        hydrateActivePanel("operating-outcomes", { force: true });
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
        const d = (liveVertDetails && liveVertDetails[activeVerticalKey]) || {
              title: `${shortLabel} · 실측 데이터 미측정`,
              desc: "Live 모드에서 아직 해당 영역의 실측 집계 응답을 받지 못했습니다. 예제 수치나 0으로 대체하지 않습니다.",
              link: "/overview/verticals",
              linkText: "실측 새로고침",
              metrics: [
                ["관측 이벤트", "미측정"],
                ["규칙 준수", "미측정"],
                ["기준선 위반", "미측정"],
