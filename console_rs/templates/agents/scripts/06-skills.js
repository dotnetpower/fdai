// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /** Tools and procedures by the name of the agent they are sorted under, for the drawer of an agent. */
    const SKILLS = [];
    const skillState = { measured: false };

    let pendingDeepLinkItem = "";
    let pendingDeepLinkPanel = "";
    let pendingDeepLinkOpenDrawer = false;
    let pendingDeepLinkNeedsFocus = false;

    function findAgentByToken(raw) {
      const tok = String(raw || "").trim().replace(/^agent:/i, "").toLowerCase();
      if (!tok) return null;
      return AGENTS.find((a) => a.id === tok || a.name.toLowerCase() === tok) || null;
    }

    function matchesActivityFilters(tr) {
      const status = actState.status.toLowerCase();
      if (status !== "all") {
        const steps = tr.steps || [];
        const checks = steps.some((s) => s.view) ? openChecks(steps.filter((s) => s.view)) : [];
        const waits = checks.some((s) => s.view.waits);
        const blocked = steps.some((s) => /deny|denied|fail|error|block|abstain/.test(`${s.outcome || ""} ${s.decision || ""}`.toLowerCase()));
        if (status === "ok" && (checks.length || blocked)) return false;
        if (status === "pending" && !waits) return false;
        if (status === "attention" && !blocked && !checks.some((s) => !s.view.waits)) return false;
        if (!["ok", "pending", "attention"].includes(status) && String(tr.status || "").toLowerCase() !== status) return false;
      }
      if (globalSubScope === "all") return true;
      const scope = globalSubScope.toLowerCase().replace(/\/+$/, "");
      return tr.steps.some((s) => {
        const ref = String(s.targetRef || s.target || "").toLowerCase().replace(/\/+$/, "");
        return ref === scope || ref.startsWith(`${scope}/`) || ref.startsWith(`/subscriptions/${scope}/`);
      });
    }

    function markDeepLinkSelection(selector, attribute, value) {
      let selected = null;
      document.querySelectorAll(selector).forEach((el) => {
        const on = el.getAttribute(attribute) === value;
        el.classList.toggle("is-selected", on);
        el.setAttribute("aria-selected", String(on));
        if (on && !el.closest("[hidden]")) selected = el;
      });
      return selected;
    }

    function syncAgentFilterControls() {
      const values = {
        actSearchInput: actState.q, actAgentSelect: actState.agent
      };
      Object.entries(values).forEach(([id, value]) => {
        const el = document.getElementById(id);
        if (el) el.value = value;
      });
      const clear = document.getElementById("actSearchClear");
      if (clear) clear.hidden = !actState.q;
    }

    function syncAgentFiltersToUrl(clearItem) {
      const panel = activePanelId();
      const state = {
        "agent-activity": [actState.agent, actState.q, actState.status]
      }[panel];
      if (!state) return;
      const url = new URL(location.href);
      ["agent", "q", "status"].forEach((key, i) => {
        if (state[i] && state[i] !== "all") url.searchParams.set(key, state[i]);
        else url.searchParams.delete(key);
      });
      const itemAgent = findAgentByToken(url.searchParams.get("item"));
      if (clearItem || (itemAgent && state[0] !== "all" && itemAgent.name !== state[0])) url.searchParams.delete("item");
      const preserveDelibPath = panel === "agent-activity" && (actState.view === "deliberations" || isDelibPathLocation());
      if (!preserveDelibPath) {
        url.pathname = `/agents/${panel}`;
      }
      url.hash = "";
      const nextHref = `${url.pathname}${url.search}`;
      if (nextHref !== `${location.pathname}${location.search}`) {
        history.replaceState(history.state, "", nextHref);
      }
      pendingDeepLinkItem = url.searchParams.get("item") || url.searchParams.get("agent") || "";
      pendingDeepLinkPanel = panel;
      pendingDeepLinkOpenDrawer = false;
      pendingDeepLinkNeedsFocus = false;
    }

    function renderActiveAgentPanel(panel) {
      if (panel === "agents") renderAgentsPanel();
      else if (panel === "pantheon") highlightOrgNode(orgState.selected);
      else if (panel === "agent-activity") renderActivityPanel();
    }

    function applyDeepLinkFromUrl(opts) {
      const options = opts || {};
      const panel = options.panel || activePanelId();
      if (gcScreens.has(panel)) return false;
      const rawItem = options.item != null ? String(options.item).trim() : Sel.get();
      if (!rawItem) return false;
      const fromPulse = Boolean(options.fromPulse);
      if (fromPulse) return false;
      const shouldFocus = options.focus !== false;
      const shouldOpenDrawer = Boolean(options.openDrawer);
      const dlKey = `${panel}::${rawItem.toLowerCase()}`;
      const suppressed = shouldSuppressAutoInspector(panel, rawItem, { fromPulse, auto: options.userGesture !== true, source: "deeplink" });
      const canAutoOpen = shouldFocus && !suppressed && (options.forceOpen === true || !autoOpenedDeepLinkKeys.has(dlKey));
      if (pendingDeepLinkItem !== rawItem || pendingDeepLinkPanel !== panel) pendingDeepLinkNeedsFocus = true;
      pendingDeepLinkItem = rawItem;
      pendingDeepLinkPanel = panel;
      pendingDeepLinkOpenDrawer = shouldOpenDrawer;

      if (panel === "agents") {
        const found = findAgentByToken(rawItem);
        if (!found) return false;
        agState.selected = found.name;
        renderAgentsPanel();
        markDeepLinkSelection("#agRosterList [data-ag-pick]", "data-ag-pick", found.name);
        markDeepLinkSelection("#agConstellationSvg [data-ag-node]", "data-ag-node", found.name);
        markDeepLinkSelection("#agPaneCards [data-ag-card]", "data-ag-card", found.name);
        markDeepLinkSelection("#agTableBody [data-ag-row]", "data-ag-row", found.name);
        if (shouldFocus) {
          const targetEl = document.querySelector(`#agRosterList [data-ag-pick="${CSS.escape(found.name)}"]`)
            || document.querySelector(`#agConstellationSvg [data-ag-node="${CSS.escape(found.name)}"]`)
            || document.querySelector(`#agPaneCards [data-ag-card="${CSS.escape(found.name)}"]`)
            || document.querySelector(`#agTableBody [data-ag-row="${CSS.escape(found.name)}"]`);
          Sel.focus(targetEl);
        }
        if (canAutoOpen) {
          autoOpenedDeepLinkKeys.add(dlKey);
          openSafeAgentDrawer(found, { auto: true, source: "deeplink" });
        }
        pendingDeepLinkNeedsFocus = false;
        return true;
      }

      if (panel === "pantheon") {
        const found = findAgentByToken(rawItem);
        if (!found) return false;
        orgState.selected = found.name;
        highlightOrgNode(found.name);
        if (shouldFocus) {
          const node = document.querySelector(`#agOrgSvg [data-org-node="${CSS.escape(found.name)}"]`);
          Sel.focus(node);
          if (canAutoOpen) {
            autoOpenedDeepLinkKeys.add(dlKey);
            openSafeAgentDrawer(found, { auto: true, source: "deeplink" });
          }
        }
        pendingDeepLinkNeedsFocus = false;
        return true;
      }

      if (panel === "agent-activity") {
        if (/^delib-/i.test(rawItem)) {
          actState.view = "deliberations";
          if (typeof delibState === "object" && delibState) {
            delibState.selectedId = rawItem;
          }
          renderActivityPanel();
          if (typeof loadDeliberationDetail === "function") {
            loadDeliberationDetail(rawItem);
          }
          pendingDeepLinkNeedsFocus = false;
          return true;
        }
        const agMatch = findAgentByToken(rawItem);
        if (agMatch) {
          actState.agent = agMatch.name;
          actState.view = "swimlane";
          const sel = document.getElementById("actAgentSelect");
          if (sel) sel.value = agMatch.name;
          renderActivityPanel();
          const match = TRAJECTORIES.find((tr) => tr.id === actState.selectedCorr
            && matchesActivityFilters(tr) && tr.steps.some((s) => s.agent === agMatch.name));
          if (match) {
            actState.selectedCorr = match.id;
            const step = match.steps.find((s) => s.id === actState.selectedStepId && s.agent === agMatch.name)
              || match.steps.find((s) => s.agent === agMatch.name);
            actState.selectedStepId = step.id;
          }
          renderActivityPanel();
          const selected = markDeepLinkSelection("#actSwimLanes [data-pick-step]", "data-pick-step", actState.selectedStepId);
          if (!match && canAutoOpen && new URLSearchParams(location.search).get("item")) {
            // `?agent=` is only a filter. Open the drawer for an agent that was linked as the item.
            autoOpenedDeepLinkKeys.add(dlKey);
            openSafeAgentDrawer(agMatch, { auto: true, source: "deeplink" });
          }
          if (shouldFocus) Sel.focus(selected);
          if (match) pendingDeepLinkNeedsFocus = false;
          return true;
        }
        let targetCorr = rawItem;
        let targetStep = "";
        if (rawItem.includes("::")) {
          const parts = rawItem.split("::");
          targetCorr = parts[0] || "";
          targetStep = parts.slice(1).join("::");
        }
        const baseCorr = targetCorr.replace(/@[^@]*$/, "").toLowerCase();
        let matchedTraj = TRAJECTORIES.find((tr) => tr.id.toLowerCase() === targetCorr.toLowerCase());
        if (!matchedTraj || (targetStep && !findStepByToken(matchedTraj.steps, targetStep))) {
          const sameWork = TRAJECTORIES.filter((tr) => String(tr.baseCorrelationId || tr.id).toLowerCase() === baseCorr);
          matchedTraj = sameWork.find((tr) => targetStep && findStepByToken(tr.steps, targetStep)) || (targetStep ? null : matchedTraj || sameWork[0]) || null;
        }
        if (!matchedTraj && !targetStep) {
          matchedTraj = TRAJECTORIES.find((tr) => findStepByToken(tr.steps, rawItem));
          if (matchedTraj) targetStep = rawItem;
        }
        if (!matchedTraj) {
          pendingDeepLinkItem = rawItem;
          pendingDeepLinkPanel = "agent-activity";
          pendingDeepLinkOpenDrawer = shouldOpenDrawer;
          if (actState.activityMeasured) loadLinkedWork(baseCorr === targetCorr.toLowerCase() ? targetCorr : targetCorr.replace(/@[^@]*$/, ""), rawItem);
          return false;
        }
        actState.selectedCorr = matchedTraj.id;
        if (actState.stepMode === "multi" && (!matchedTraj.steps || matchedTraj.steps.length < 2)) {
          actState.stepMode = "all";
          document.querySelectorAll("[data-act-step-mode]").forEach((b) => {
            const on = b.getAttribute("data-act-step-mode") === "all";
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
        }
        if (actState.corrFilter !== "all" && actState.corrFilter !== matchedTraj.id) actState.corrFilter = "all";
        if (actState.agent !== "all" && !matchedTraj.steps.some((s) => s.agent === actState.agent)) actState.agent = "all";
        actState.quickFilter = "all";
        actState.hmSlotFilter = null;
        actState.batchRuleFilter = null;
        const matchedStep = targetStep ? findStepByToken(matchedTraj.steps, targetStep) : null;
        actState.selectedStepId = matchedStep
          ? matchedStep.id
          : (matchedTraj.steps[0] ? matchedTraj.steps[0].id : "");
        actState.view = "swimlane";
        renderActivityPanel();
        markDeepLinkSelection("#actSwimLanes [data-pick-step]", "data-pick-step", actState.selectedStepId);
        if (shouldFocus) {
          const el = document.querySelector(`#actSwimLanes [data-pick-step="${CSS.escape(actState.selectedStepId)}"]`)
            || document.querySelector(`#actTrajList [data-pick-traj="${CSS.escape(matchedTraj.id)}"]`);
          Sel.focus(el);
          // Only open the floating step payload inspector when deep-linking directly to a specific step (cid::step)
          if (canAutoOpen && targetStep && matchedStep) {
            autoOpenedDeepLinkKeys.add(dlKey);
            openDomainInspector("actPayloadInspector", el, {
              auto: true, source: "deeplink", panel: "agent-activity", item: rawItem
            });
          }
        }
        pendingDeepLinkNeedsFocus = false;
        return true;
      }

      return false;
    }

    function tryResolvePendingDeepLink(panelId, opts) {
      if (opts && opts.fromPulse) return;
      const targetPanel = activePanelId();
      if (targetPanel !== panelId) return;
      if (pendingDeepLinkItem && pendingDeepLinkPanel === panelId && pendingDeepLinkNeedsFocus) {
        applyDeepLinkFromUrl({
          panel: panelId,
          item: pendingDeepLinkItem,
          focus: true,
          openDrawer: pendingDeepLinkOpenDrawer
        });
        return;
      }
      const currentUrlItem = Sel.get();
      if (currentUrlItem) {
        const dlKey = `${panelId}::${currentUrlItem.toLowerCase()}`;
        if (!autoOpenedDeepLinkKeys.has(dlKey) && !shouldSuppressAutoInspector(panelId, currentUrlItem, opts)) {
          applyDeepLinkFromUrl({ panel: panelId, item: currentUrlItem, focus: true, openDrawer: false });
        }
      }
    }

    function applyInitialAgentContext() {
      const searchParams = new URLSearchParams(location.search || "");
      const panel = activePanelId();
      if (gcScreens.has(panel)) {
        syncGlobalSubscriptionScope();
        return;
      }
      const rawItem = (searchParams.get("item") || searchParams.get("agent") || "").trim();
      const found = findAgentByToken(rawItem);
      const explicitAgent = findAgentByToken(searchParams.get("agent"));
      const agent = explicitAgent || found;
      const name = agent ? agent.name : "all";
      const q = searchParams.get("q") || "";
      const status = (searchParams.get("status") || "all").toLowerCase();
      const rawView = (searchParams.get("view") || searchParams.get("tab") || "").trim().toLowerCase();
      const pathDelibId = typeof parseDelibPathSessionId === "function" ? parseDelibPathSessionId() : "";
      const bootDelibId = (window.__FDAI_V1_BOOTSTRAP__
        && ((window.__FDAI_V1_BOOTSTRAP__.extra && window.__FDAI_V1_BOOTSTRAP__.extra.deliberationSessionId)
          || window.__FDAI_V1_BOOTSTRAP__.deliberationSessionId)) || "";
      const rawDelib = (pathDelibId || bootDelibId || searchParams.get("delib") || searchParams.get("session_id") || searchParams.get("session") || "").trim();
      const isDelibPath = typeof isDelibPathLocation === "function" && isDelibPathLocation();
      const rawDtab = (searchParams.get("dtab") || "").trim().toLowerCase();
      const rawCad = (searchParams.get("cad") || "").trim().toLowerCase();
      const rawCalib = searchParams.get("calib");
      const rawDq = searchParams.get("dq") || "";

      if (panel === "agents") {
        agState.view = ["constellation", "table", "cards"].includes(rawView) ? rawView : "constellation";
        agState.status = ["all", "active", "working", "watching", "idle", "stopped", "unobserved"].includes(status) ? status : "all";
        const rawLayer = (searchParams.get("layer") || "all").toLowerCase();
        agState.layer = ["all", "governance", "pipeline", "domain"].includes(rawLayer) ? rawLayer : "all";
        const rawRole = (searchParams.get("role") || "all").toLowerCase();
        agState.roleGroup = ["all", "observe", "reason", "safety", "execute", "audit"].includes(rawRole) ? rawRole : "all";
        const rawSort = (searchParams.get("sort") || "").toLowerCase();
        if (rawSort === "org" || rawSort === "activity") agState.sort = rawSort;
        agState.q = q;
        const agSearchEl = document.getElementById("agSearchInput");
        if (agSearchEl) agSearchEl.value = agState.q;
        const agClearEl = document.getElementById("agSearchClear");
        if (agClearEl) agClearEl.hidden = !agState.q;
        const agLayerEl = document.getElementById("agLayerSelect");
        if (agLayerEl) agLayerEl.value = agState.layer;
        if (typeof syncAgViewTabs === "function") syncAgViewTabs();
        if (typeof syncAgStatusButtons === "function") syncAgStatusButtons();
        if (typeof syncAgRoleGroupButtons === "function") syncAgRoleGroupButtons();
      } else if (panel === "pantheon") {
        const rawBranch = (searchParams.get("branch") || "all").toLowerCase();
        orgState.branch = ["all", "root", "forseti", "thor", "staff"].includes(rawBranch) ? rawBranch : "all";
        orgState.q = q;
        const orgSearchEl = document.getElementById("orgResourceSearch");
        if (orgSearchEl) orgSearchEl.value = orgState.q;
        const orgClearEl = document.getElementById("orgResourceClear");
        if (orgClearEl) orgClearEl.hidden = !orgState.q;
        document.querySelectorAll("[data-org-branch]").forEach((b) => {
          const on = b.getAttribute("data-org-branch") === orgState.branch;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
      } else if (panel === "agent-activity") {
        actState.agent = name;
        actState.q = q;
        actState.status = status;
        const actStatusEl = document.getElementById("actStatusSelect");
        if (actStatusEl) actStatusEl.value = ["all", "ok", "pending", "attention"].includes(actState.status) ? actState.status : "all";
        const rawCorr = (searchParams.get("corr") || "all").trim();
        actState.corrFilter = rawCorr || "all";
        const rawLane = (searchParams.get("lane") || "all").trim().toLowerCase();
        actState.logLane = rawLane || "all";
        const actSearchEl = document.getElementById("actSearchInput");
        if (actSearchEl) actSearchEl.value = actState.q;
        const actClearEl = document.getElementById("actSearchClear");
        if (actClearEl) actClearEl.hidden = !actState.q;
        document.querySelectorAll("[data-log-lane]").forEach((b) => {
          const on = (b.getAttribute("data-log-lane") || "all") === actState.logLane;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        const viewAlias = {
          swimlane: "swimlane",
          trajectory: "swimlane",
          logs: "livelog",
          log: "livelog",
          livelog: "livelog",
          heatmap: "heatmap",
          deliberations: "deliberations",
          deliberation: "deliberations"
        };
        if (isDelibPath || rawDelib || /^delib-/i.test(rawItem)) {
          actState.view = "deliberations";
          if (typeof delibState === "object" && delibState) {
            if (rawDelib || /^delib-/i.test(rawItem)) {
              delibState.selectedId = rawDelib || rawItem;
            }
            if (["all", "morning", "weekly", "monthly", "situational"].includes(rawCad)) {
              delibState.cadFilter = rawCad;
            }
            if (rawCalib === "1" || rawCalib === "true") {
              delibState.showCalibration = true;
            }
            if (rawDq) {
              delibState.searchQ = rawDq;
              const dqEl = document.getElementById("delibSearchInput");
              if (dqEl) dqEl.value = rawDq;
            }
            if (["policy", "run", "prompts", "drafts"].includes(rawDtab)) {
              delibState.pendingDtab = rawDtab;
            } else if (typeof closeDelibDrawer === "function" && delibState.drawerMode) {
              closeDelibDrawer({ skipUrlSync: true });
            }
          }
        } else if (rawView && viewAlias[rawView]) {
          actState.view = viewAlias[rawView];
          if (actState.view === "deliberations" && typeof delibState === "object" && delibState) {
            if (["all", "morning", "weekly", "monthly", "situational"].includes(rawCad)) {
              delibState.cadFilter = rawCad;
            }
            if (rawCalib === "1" || rawCalib === "true") {
              delibState.showCalibration = true;
            }
            if (rawDq) {
              delibState.searchQ = rawDq;
              const dqEl = document.getElementById("delibSearchInput");
              if (dqEl) dqEl.value = rawDq;
            }
            if (["policy", "run", "prompts", "drafts"].includes(rawDtab)) {
              delibState.pendingDtab = rawDtab;
            }
          }
        } else {
          actState.view = "swimlane";
        }
      }
      syncGlobalSubscriptionScope();
      syncAgentFilterControls();
      if (pendingDeepLinkItem !== rawItem || pendingDeepLinkPanel !== panel) pendingDeepLinkNeedsFocus = Boolean(rawItem);
      pendingDeepLinkItem = rawItem;
      pendingDeepLinkPanel = panel;
      pendingDeepLinkOpenDrawer = panel === "agents";
      if (found) {
        agState.selected = found.name;
        orgState.selected = found.name;
      }
    }

    let tipEnhanceQueued = false;
