    const GOV_STATIC_PULSE_PANELS = new Set([
      "rules", "scope", "architecture", "blast-radius", "change-policies",
      "workflow-builder", "knowledge", "github", "gitlab", "azure-devops", "documents"
    ]);
    const govLastPanelPulseRefreshMs = new Map();

    function isGovInteractionBlockedForPulse() {
      if (isGovChatActive()) return true;
      if (document.querySelector(".is-float-open, .drawer-panel.is-open, .adv-drawer.is-open, .cs-drawer.is-open, .cs-modal.is-open, [role='dialog']:not([hidden]), .adv-inline-confirm:not([hidden])")) {
        return true;
      }
      const ae = document.activeElement;
      if (ae && (ae.tagName === "INPUT" || ae.tagName === "TEXTAREA" || ae.tagName === "SELECT" || ae.isContentEditable)) {
        return true;
      }
      if (typeof docEditorState === "object" && docEditorState && docEditorState.open) return true;
      if (typeof docUploadAnalysis !== "undefined" && docUploadAnalysis) return true;
      return false;
    }

    function handleLivePulse(detail) {
      if (!detail || !isGovernanceLiveMode() || document.hidden) return;
      govPulseReceivedAt = Date.now();
      const tick = typeof detail.tick === "number" ? detail.tick : -1;
      if (tick >= 0 && tick === lastPulseTickHandled) return;
      if (tick >= 0) lastPulseTickHandled = tick;
      lastLivePulse = detail;

      const pid = activeGovernancePanelId();
      renderLiveBadgeWithPulse(pid, panelStates.get(pid) || "measured", panelSources.get(pid) || "postgres-direct");

      // Never trigger background refresh, DOM re-render, or shimmer while chat, inspector, drawer, modal, or input is active
      if (isGovInteractionBlockedForPulse()) return;

      const deltaWm = Number(detail.delta_watermark || 0);
      const deltaAudit = Number(detail.delta_audit || 0);
      const pulseSig = `${pid}|${deltaWm}|${deltaAudit}|${detail.journal_watermark ?? 0}|${detail.resource_count ?? 0}`;
      const sigChanged = pulseSig !== lastPulseSigHandled;
      lastPulseSigHandled = pulseSig;
      if (!sigChanged || (deltaWm <= 0 && deltaAudit <= 0)) return;

      const nowMs = Date.now();
      const lastPanelRefresh = Number(govLastPanelPulseRefreshMs.get(pid) || 0);

      if (pid === "ontology") {
        // Non-destructive live-pulse refresh on Ontology Studio: NEVER reset camera zoom/pan, selected node, or open explorer
        if (deltaWm > 0 && !livePulseRefreshing && (nowMs - lastPanelRefresh) >= 60000) {
          govLastPanelPulseRefreshMs.set(pid, nowMs);
          lastPulseGraphRefreshMs = nowMs;
          livePulseRefreshing = true;
          Promise.resolve(typeof probeLiveOntologyStates === "function" ? probeLiveOntologyStates() : null)
            .then(() => (isGovernanceLiveMode() && !isGovInteractionBlockedForPulse() && typeof probeLiveLineageSummary === "function" ? probeLiveLineageSummary() : null))
            .finally(() => { livePulseRefreshing = false; });
        }
        return;
      }

      if (GOV_STATIC_PULSE_PANELS.has(pid)) {
        // Static/catalog panels ignore delta_audit and enforce a strict >=60s cooldown on real inventory watermark changes
        if (deltaWm <= 0 || livePulseRefreshing || (nowMs - lastPanelRefresh) < 60000) return;
        govLastPanelPulseRefreshMs.set(pid, nowMs);
        lastPulseGraphRefreshMs = nowMs;
        livePulseRefreshing = true;
        Promise.resolve(probeGovernanceApi(pid, true, { fromPulse: true }))
          .finally(() => { livePulseRefreshing = false; });
        return;
      }

      // Dynamic telemetry/gate panels (trust-routing, promotion-gates): minimum 30s cooldown, non-destructive fromPulse
      if (!livePulseRefreshing && (nowMs - lastPanelRefresh) >= 30000) {
        govLastPanelPulseRefreshMs.set(pid, nowMs);
        lastPulseGraphRefreshMs = nowMs;
        livePulseRefreshing = true;
        Promise.resolve(probeGovernanceApi(pid, true, { fromPulse: true }))
          .finally(() => { livePulseRefreshing = false; });
      }
    }

    const govTrackedIntervals = new Set();
    const govTrackedTimeouts = new Set();
    function registerGovTimeout(timerId) {
      if (timerId) govTrackedTimeouts.add(timerId);
      return timerId;
    }
    function registerGovInterval(timerId) {
      if (timerId) govTrackedIntervals.add(timerId);
      return timerId;
    }
    function unregisterGovInterval(timerId) {
      if (!timerId) return;
      window.clearInterval(timerId);
      govTrackedIntervals.delete(timerId);
    }
    if (!window.__govPagehideCleanupWired) {
      window.__govPagehideCleanupWired = true;
      window.addEventListener("pagehide", () => {
        govTrackedIntervals.forEach((tid) => {
          window.clearInterval(tid);
        });
        govTrackedIntervals.clear();
        govTrackedTimeouts.forEach((tid) => {
          window.clearTimeout(tid);
        });
        govTrackedTimeouts.clear();
        if (typeof liveRuleSearchTimer !== "undefined" && liveRuleSearchTimer) {
          window.clearTimeout(liveRuleSearchTimer);
          liveRuleSearchTimer = null;
        }
        if (typeof secCveSearchTimer !== "undefined" && secCveSearchTimer) {
          window.clearTimeout(secCveSearchTimer);
          secCveSearchTimer = null;
        }
        window.__govSseWatchdogTimer = 0;
      });
    }

    // Wave 10 (R092): Honest SSE delay/disconnect watchdog with 1-click manual refresh recovery
    function startGovSseWatchdog() {
      if (window.__govSseWatchdogTimer) return;
      window.__govSseWatchdogTimer = registerGovInterval(window.setInterval(() => {
        if (document.hidden || !isGovernanceLiveMode() || !govPulseReceivedAt) return;
        const gapSec = Math.floor((Date.now() - govPulseReceivedAt) / 1000);
        if (gapSec >= 45) {
          const badge = document.getElementById("govLiveStatusBadge");
          if (badge) {
            shimmerStream(badge, false);
            setBadgeEl(badge, "sre", `실시간 동기화 지연 (${gapSec}초) · 클릭해 새로고침`, true);
            badge.setAttribute("data-ut-tip", `마지막 SSE 펄스 수신 후 ${gapSec}초가 경과했습니다. 클릭하면 현재 거버넌스 화면을 수동 새로고침합니다.`);
          }
        }
      }, 30000));
    }
    startGovSseWatchdog();

    /* ── Wave 5 (R041-R050) Global Interaction Polish: CSV Export, Copy Micro-Feedback, Popover Esc/Outside-Close, Keyboard Tablist & State Persistence ── */
    (function wireWave5GovernanceInteractions() {
      const flashBtn = (btn, label, ms) => {
        if (!btn) return;
        const orig = btn.dataset.origLabel || btn.textContent || "";
        btn.dataset.origLabel = orig;
        btn.textContent = label;
        window.setTimeout(() => { btn.textContent = btn.dataset.origLabel || orig; }, ms || 1800);
      };

      const exportGovTableCsvFallback = (tbl, fname) => {
        if (!tbl) return false;
        const escCsv = (val) => {
          const s = String(val == null ? "" : val).replace(/\r?\n/g, " ").trim();
          return /[",]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
        };
        const rows = [];
        const headCells = Array.from(tbl.querySelectorAll("thead th"));
        if (headCells.length) rows.push(headCells.map((th) => escCsv(th.textContent)).join(","));
        Array.from(tbl.querySelectorAll("tbody tr")).forEach((tr) => {
          if (tr.hidden || tr.style.display === "none") return;
          const tds = Array.from(tr.querySelectorAll("td"));
          if (!tds.length || (tds.length === 1 && tds[0].hasAttribute("colspan"))) return;
          rows.push(tds.map((td) => escCsv(td.textContent)).join(","));
        });
        if (!rows.length) return false;
        try {
          const blob = new Blob([`\uFEFF${rows.join("\r\n")}`], { type: "text/csv;charset=utf-8;" });
          const url = URL.createObjectURL(blob);
          const a = document.createElement("a");
          a.href = url;
          a.download = fname || "governance-export.csv";
          document.body.appendChild(a);
          a.click();
          document.body.removeChild(a);
          window.setTimeout(() => URL.revokeObjectURL(url), 1000);
          return true;
        } catch (_e) {
          window.__fdaiReportDiag?.("governance", _e);
          return false;
        }
      };

      // 1. Delegated CSV export & Copy micro-feedback (1.8s)
      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        const expBtn = ev.target.closest("[data-gov-export-table]");
        if (expBtn) {
          const tblId = expBtn.getAttribute("data-gov-export-table") || "";
          const fname = expBtn.getAttribute("data-gov-export-name") || `${tblId || "governance"}.csv`;
          const tbl = document.getElementById(tblId);
          if (tbl) {
            if (typeof window.fdaiExportTableCsv === "function") {
              window.fdaiExportTableCsv(tbl, fname);
              flashBtn(expBtn, "내보냄 ✓", 1800);
            } else if (window.fdaiV1Table && typeof window.fdaiV1Table.exportCsv === "function") {
              window.fdaiV1Table.exportCsv(tbl, fname);
              flashBtn(expBtn, "내보냄 ✓", 1800);
            } else if (exportGovTableCsvFallback(tbl, fname)) {
              flashBtn(expBtn, "내보냄 ✓", 1800);
            }
          }
          return;
        }
        const cpBtn = ev.target.closest("[data-copy-text]");
        if (cpBtn && cpBtn.closest('.panel-view[data-panel-id]')) {
          const val = cpBtn.getAttribute("data-copy-text") || "";
          if (val) {
            try { navigator.clipboard?.writeText(val).catch((err) => window.__fdaiReportDiag?.("governance", err)); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
            flashBtn(cpBtn, "복사됨 ✓", 1800);
          }
        }
        const printBtn = ev.target.closest("[data-gov-print-view]");
        if (printBtn) {
          govPrintView(printBtn.getAttribute("data-gov-print-view") || document.title);
          return;
        }
        const focusBtn = ev.target.closest("[data-gov-focus-toggle]");
        if (focusBtn) {
          govToggleFocusMode(focusBtn);
          return;
        }
        // Close open filter popovers when clicking outside
        document.querySelectorAll("details.gov-filter-popover[open]").forEach((det) => {
          if (!det.contains(ev.target)) det.open = false;
        });
      });

      // 2. Keyboard navigation: Esc closes popovers; ArrowLeft/Right/Home/End on [role="tablist"]; ArrowUp/Down on tables/lists
      document.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape") {
          const openPops = document.querySelectorAll("details.gov-filter-popover[open]");
          if (openPops.length) {
            openPops.forEach((det) => {
              det.open = false;
              det.querySelector("summary")?.focus();
            });
          }
          return;
        }
        if (!(ev.target instanceof Element)) return;
        const tab = ev.target.closest('[role="tablist"] [role="tab"]');
        if (tab && (ev.key === "ArrowRight" || ev.key === "ArrowLeft" || ev.key === "Home" || ev.key === "End")) {
          const list = tab.closest('[role="tablist"]');
          const tabs = list ? Array.from(list.querySelectorAll('[role="tab"]:not([hidden])')) : [];
          const idx = tabs.indexOf(tab);
          if (idx >= 0 && tabs.length > 1) {
            ev.preventDefault();
            const nextIdx = ev.key === "Home" ? 0 : (ev.key === "End" ? tabs.length - 1 : (idx + (ev.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length);
            tabs[nextIdx].focus();
            tabs[nextIdx].click();
          }
          return;
        }
        if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
          const row = ev.target.closest("#govRulesTbody tr, #govDocTbody tr, #govPromoList [data-promo-id]");
          if (row && row.parentElement) {
            const sibs = Array.from(row.parentElement.children).filter((c) => !c.hidden && c.hasAttribute("tabindex") || c.tagName === "BUTTON");
            const idx = sibs.indexOf(row);
            const next = sibs[idx + (ev.key === "ArrowDown" ? 1 : -1)];
            if (next) {
              ev.preventDefault();
              next.focus();
            }
          }
        }
      });

      // 3. Persist active Ontology view tab within sessionStorage when URL has no explicit ?tab=
      document.querySelectorAll('.panel-view[data-panel-id="ontology"] [data-graph-view-btn]').forEach((btn) => {
        btn.addEventListener("click", () => {
          try {
            window.sessionStorage.setItem("fdai:gov:ontoTab", btn.getAttribute("data-graph-view-btn") || "instance");
          } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
        });
      });
      try {
        const hasUrlTab = new URLSearchParams(location.search || "").has("tab");
        const savedTab = !hasUrlTab ? window.sessionStorage.getItem("fdai:gov:ontoTab") : null;
        if (savedTab && savedTab !== "instance" && activeGovernancePanelId() === "ontology") {
          document.querySelector(`.panel-view[data-panel-id="ontology"] [data-graph-view-btn="${CSS.escape(savedTab)}"]`)?.click();
        }
      } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }

      // 4. Debounced GitHub repository workbench search input sync (C100-067)
      const ghSearch = document.querySelector('.panel-view[data-panel-id="github"] [data-wb-search]');
      if (ghSearch && !ghSearch.dataset.govDebounced) {
        ghSearch.dataset.govDebounced = "1";
        ghSearch.addEventListener("input", govDebounce(() => {
          const q = (ghSearch.value || "").trim().toLowerCase();
          document.querySelectorAll('.panel-view[data-panel-id="github"] [data-wb-item]').forEach((it) => {
            it.hidden = Boolean(q && !(it.textContent || "").toLowerCase().includes(q));
          });
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "github") {
            window.FdaiUrlState.set({ q: q || null });
          }
        }, 220));
      }
    })();

    if (!window.__govPulseWired) {
      window.__govPulseWired = true;
      window.addEventListener("fdai:live-pulse", (ev) => {
        if (ev && ev.detail) handleLivePulse(ev.detail);
      });
      let govTrustRefreshTimer = 0;
      window.addEventListener("fdai:refresh-interval-change", (ev) => {
        if (govTrustRefreshTimer) {
          unregisterGovInterval(govTrustRefreshTimer);
          govTrustRefreshTimer = 0;
        }
        const ms = Number(ev?.detail?.ms ?? ev?.detail?.intervalMs ?? 0);
        if (!Number.isFinite(ms) || ms < 5000) return;
        govTrustRefreshTimer = registerGovInterval(window.setInterval(() => {
          if (!isGovernanceLiveMode() || document.hidden) return;
          if (typeof isGovChatActive === "function" && isGovChatActive()) return;
          if (activeGovernancePanelId() === "trust-routing") {
            probeGovernanceApi("trust-routing", true, { fromPulse: true });
          }
        }, ms));
      });
      window.addEventListener("fdai:timezone-change", (ev) => {
        window.__govActiveTimezone = ev?.detail?.tz || ev?.detail?.timezone || (window.fdaiTimezone && typeof window.fdaiTimezone.get === "function" ? window.fdaiTimezone.get() : "KST") || "KST";
        const pid = activeGovernancePanelId();
        if (pid === "rules" && typeof renderRulesTable === "function") {
          renderRulesTable();
        } else if (pid === "trust-routing" && window.__govTrustLastPayload && typeof hydrateLiveTrustRouting === "function") {
          hydrateLiveTrustRouting(window.__govTrustLastPayload);
        } else if (pid === "ontology") {
          if (window.__ontoSelectedNodeObj && typeof updateOntologyInspectorForNode === "function") {
            updateOntologyInspectorForNode(window.__ontoSelectedNodeObj, { exploreData: window.__ontoExploreLatest || null, isCenter: true });
          }
          if (typeof renderLineageInspectorTab === "function") renderLineageInspectorTab();
        } else if (pid === "scope" && window.__govScopeLastPayload && typeof hydrateLiveScope === "function") {
          hydrateLiveScope(window.__govScopeLastPayload);
        } else if (pid === "architecture" && typeof archLastPayload !== "undefined" && archLastPayload && typeof hydrateLiveArchitecture === "function") {
          hydrateLiveArchitecture(archLastPayload);
        } else if (pid === "blast-radius" && typeof lastBlastPayload !== "undefined" && lastBlastPayload && typeof hydrateLiveBlastRadius === "function") {
          hydrateLiveBlastRadius(lastBlastPayload);
        } else if (pid === "promotion-gates" && typeof window.__govRenderPromoRows === "function") {
          window.__govRenderPromoRows();
        } else if (pid === "change-policies" && window.__govChgPolicyLastPayload && typeof hydrateLiveChangePolicies === "function") {
          hydrateLiveChangePolicies(window.__govChgPolicyLastPayload);
        } else if (pid === "workflow-builder" && typeof syncWorkflowStudioUi === "function") {
          syncWorkflowStudioUi(false, true);
        } else if (pid === "automation-blueprints" && typeof renderGovBlueprints === "function") {
          renderGovBlueprints();
        } else if (pid === "documents" && typeof renderDocsTable === "function") {
          renderDocsTable();
        }
      });
    }
    document.addEventListener("click", (ev) => {
      if (!(ev.target instanceof Element)) return;
      const closeHit = ev.target.closest("[data-float-close], #linInspCloseBtn, .cs-float-inline-head button[aria-label*='닫기'], .adv-drawer-close-btn, .drawer-panel button[aria-label*='닫기']");
      if (closeHit) {
        markGovDeepLinkDismissed(activeGovernancePanelId());
      }
    }, true);
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape" && document.querySelector(".is-float-open, .drawer-panel.is-open, .adv-drawer.is-open")) {
        markGovDeepLinkDismissed(activeGovernancePanelId());
      }
    }, true);
    document.addEventListener("visibilitychange", () => {
      if (!document.hidden && isGovernanceLiveMode()) {
        if (activeGovernancePanelId() === "ontology" && document.querySelector('.panel-view[data-panel-id="ontology"]')?.getAttribute("data-active-graph-view") === "lineage") {
          scheduleLineageRender();
        }
      }
    });
    // Wave 9 (R085/R088): Immediate Light ↔ Dark theme sync for WebGL/2D Canvas & SVG graphs + keyboard refresh on live badge
    if (typeof MutationObserver === "function") {
      const govThemeObserver = new MutationObserver(() => {
        lastOnto3ZoneSig = "";
        lastOntoKgSig = "";
        lastOntoSchemaSig = "";
        if (typeof scheduleLineageRender === "function") scheduleLineageRender();
        if (isGovernanceLiveMode() && activeGovernancePanelId() === "ontology" && liveOntologyGraphData) {
          const ontoPanel = document.querySelector('.panel-view[data-panel-id="ontology"]');
          const tab = ontoPanel?.getAttribute("data-active-graph-view") || "instance";
          if (tab === "knowledge") renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
          else if (tab === "schema") renderLiveOntologySchemaSvg(liveOntologyGraphData);
        } else if (activeGovernancePanelId() === "documents" && typeof renderDocOntologyTab === "function") {
          const curDoc = DOCS.find((d) => d.id === selectedDocId);
          if (curDoc) renderDocOntologyTab(curDoc);
        }
      });
      govThemeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
      const govLangObserver = new MutationObserver(() => {
        if (activeRail.startsWith("fw-")) renderFrameworkMatrix(activeRail);
        else if (activeRail === "sec-unknown" && secUnknownCache && typeof renderSecurityGovernanceView === "function") {
          renderSecurityGovernanceView("sec-unknown");
        }
      });
      govLangObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["lang"] });
    }
    document.getElementById("govLiveStatusBadge")?.addEventListener("keydown", (ev) => {
      if ((ev.key === "Enter" || ev.key === " ") && isGovernanceLiveMode()) {
        ev.preventDefault();
        const pid = activeGovernancePanelId();
        if (pid) probeGovernanceApi(pid, true);
      }
    });

    async function prehydrateRemainingLivePanels() {
      if (bgPrehydrateStarted || !isGovernanceLiveMode()) return;
      bgPrehydrateStarted = true;
      const order = ["scope", "ontology", "trust-routing", "architecture", "blast-radius", "knowledge", "github", "gitlab", "azure-devops", "promotion-gates", "workflow-builder", "documents"];
      for (const pid of order) {
        if (!isGovernanceLiveMode()) break;
        if (!panelStates.has(pid)) {
          await probeGovernanceApi(pid, false);
        }
      }
      if (!isGovernanceLiveMode()) return;
      const activePid = activeGovernancePanelId();
      renderLiveBadgeWithPulse(activePid, panelStates.get(activePid) || "measured", panelSources.get(activePid) || "postgres-direct");
    }

    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const retryPanelBtn = e.target.closest("[data-gov-retry-panel]");
      if (retryPanelBtn) {
        const targetPid = retryPanelBtn.getAttribute("data-gov-retry-panel") || activeGovernancePanelId();
        const orig = retryPanelBtn.dataset.origLabel || retryPanelBtn.textContent || "";
        retryPanelBtn.dataset.origLabel = orig;
        retryPanelBtn.disabled = true;
        retryPanelBtn.textContent = "확인 중...";
        Promise.resolve(probeGovernanceApi(targetPid, true)).finally(() => {
          retryPanelBtn.disabled = false;
          retryPanelBtn.textContent = panelStates.get(targetPid) === "measured" ? "조회 응답 확인" : "연결·측정 미확인";
          window.setTimeout(() => { retryPanelBtn.textContent = orig; }, 1600);
        });
        return;
      }
      const liveBadgeClick = e.target.closest("#govLiveStatusBadge");
      if (liveBadgeClick && isGovernanceLiveMode()) {
        const pid = activeGovernancePanelId();
        if (pid) probeGovernanceApi(pid, true);
        return;
      }
      const modeBtn = e.target.closest("[data-data-mode]");
      if (modeBtn) {
        const nextMode = modeBtn.getAttribute("data-data-mode") || "live";
        window.setTimeout(() => setGovernanceDataMode(nextMode), 30);
        return;
      }
      if (e.target.closest("[data-panel-tab], [data-hub-trigger]")) {
        window.setTimeout(() => syncActiveGovernancePanelApi(false), 40);
      }
      if (e.target.closest('[data-graph-view-btn="lineage"]')) {
        if (isGovernanceLiveMode()) window.setTimeout(probeLiveLineageSummary, 40);
      }
      if (e.target.closest('[data-graph-view-btn="knowledge"], [data-graph-view-btn="schema"], [data-graph-view-btn="semantic"]')) {
        if (isGovernanceLiveMode() && !liveOntologyGraphData) window.setTimeout(probeLiveOntologyGraph, 40);
      }
      const ontoPicked = e.target.closest('.panel-view[data-panel-id="ontology"] .graph-node[data-resource-id], .panel-view[data-panel-id="ontology"] .graph-node[data-gnode-id], .panel-view[data-panel-id="ontology"] .tree-node-btn[data-gnode-id]');
      if (ontoPicked) {
        const rid = ontoPicked.getAttribute("data-resource-id") || ontoPicked.getAttribute("data-gnode-id") || "";
        if (rid) selSetItem(rid);
      }
    });
    window.addEventListener("hashchange", () => {
      window.setTimeout(() => {
        syncActiveGovernancePanelApi(false);
        applyDeepLinkSelection(activeGovernancePanelId());
      }, 30);
    });
    /* ── Wave 6 (R051-R060): Safe Inline Inspector, Deep-Link Copy, Focus Return, AI Chat Context, Global Sub Filter & Popstate Restore ── */
    function setGovInspectorContentSafe(asideEl, nodes) {
      if (!asideEl) return;
      if (typeof window.fdaiSetInlineInspectorContent === "function") {
        window.fdaiSetInlineInspectorContent(asideEl, nodes);
        return;
      }
      const head = asideEl.querySelector(":scope > .cs-float-inline-head");
      const items = Array.isArray(nodes) ? nodes.filter(Boolean) : (nodes ? [nodes] : []);
      if (head) asideEl.replaceChildren(head, ...items);
      else asideEl.replaceChildren(...items);
    }

    // The head of an inspector names the open item once something was selected in it.
    function govInspectorTitleOf(asideId) {
      const aside = asideId ? document.getElementById(asideId) : null;
      const text = aside?.querySelector(".cs-float-inline-title")?.textContent?.trim() || "";
      return text && text !== aside.getAttribute("aria-label") ? text : "";
    }

    function buildGovernanceChatContextSummary() {
      const pid = activeGovernancePanelId();
      const mandatory = pid === "rules" && activeRail === "mandatory-monitoring";
      const mandatoryItem = mandatory ? window.__govMandatoryMonitoring?.selection() : null;
      const item = mandatory ? mandatoryItem?.id : selGetItem();
      const panel = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
      const panelTitle = panel?.getAttribute("data-panel-title") || pid;
      let selectedTitle = "";
      if (mandatory) selectedTitle = mandatoryItem?.title || "";
      else if (pid === "rules") selectedTitle = document.getElementById("inspRuleTitle")?.textContent?.trim() || "";
      else if (pid === "documents") selectedTitle = document.getElementById("docPrevTitle")?.textContent?.trim() || "";
      else if (pid === "promotion-gates") selectedTitle = document.getElementById("promoDetailName")?.textContent?.trim() || "";
      else if (pid === "blast-radius") selectedTitle = govInspectorTitleOf("blastDetailInspector");
      else if (pid === "architecture") selectedTitle = govInspectorTitleOf("archDetailInspector");
      else if (pid === "workflow-builder") selectedTitle = govInspectorTitleOf("wfStepInspector");
      else if (pid === "ontology") {
        const activeOntoAside = document.querySelector('body > aside.wb-col-inspector.is-float-open')
          || document.getElementById("ontoDetailInspector")
          || document.getElementById("ontoKgDetailInspector")
          || panel;
        selectedTitle = govInspectorTitleOf(activeOntoAside?.id);
      }
      else selectedTitle = panel?.querySelector("[data-ginsp-name]")?.textContent?.trim() || "";
      const subVal = document.querySelector("select[data-sub-filter]")?.value || "all";
      return {
        domain: "governance",
        panel: pid,
        panelTitle,
        selectedItemId: item || null,
        selectedTitle: selectedTitle || null,
        subscription: subVal,
        url: location.href
      };
    }

    function syncGovernanceChatContext() {
      const ctx = buildGovernanceChatContextSummary();
      window.__FDAI_GOV_ACTIVE_CONTEXT__ = ctx;
      const prompt = ctx.selectedTitle
        ? `[거버넌스 · ${ctx.panelTitle}] 선택 항목 '${ctx.selectedTitle}'${ctx.selectedItemId ? ` (${ctx.selectedItemId})` : ""}의 현재 상태·위험 근거·권장 조치를 설명해 주세요.`
        : `[거버넌스 · ${ctx.panelTitle}] 현재 화면의 핵심 운영 상태와 주의 항목을 요약해 주세요.`;
      document.querySelectorAll("[data-open-chat-context]").forEach((btn) => {
        btn.setAttribute("data-chat-prompt", prompt);
      });
    }

    /** The rules drawer shows a rule, an assessment question or a CVE. The shell only opens the
        chat, so this drafts a question about the item on screen; the operator sends it. */
    function draftRuleDrawerQuestion() {
      const id = document.getElementById("inspRuleId")?.textContent?.trim() || "";
      const title = document.getElementById("inspRuleTitle")?.textContent?.trim() || "";
      if (!title || !id || id === "-") return;
      window.fdaiOpenChatWithPrompt?.(
        isGovEnglishLocale()
          ? `Tell me about '${title}' (${id}) on the Rules screen. Explain what it checks, the current result for my subscriptions, and what to do next.`
          : `운영 규칙 화면의 '${title}'(${id})에 대해 알려 주세요. 무엇을 확인하는 항목인지, 내 구독의 현재 평가 결과는 어떤지, 어떤 조치가 필요한지 설명해 주세요.`,
        {
          focusContext: {
            source_domain: "governance",
            source_panel: "rules",
            entity_kind: "policy_evaluation",
            entity_id: id,
            display_title: title,
          },
        }
      );
    }

    (function wireWave6GovernanceJourneys() {
      let lastGovDrawerTrigger = null;

      // Track last clicked trigger for focus restoration on drawer/inspector close (R056)
      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        const copyLinkBtn = ev.target.closest("[data-gov-copy-deeplink]");
        if (copyLinkBtn) {
          const url = location.href;
          try { navigator.clipboard?.writeText(url).catch((err) => window.__fdaiReportDiag?.("governance", err)); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
          const orig = copyLinkBtn.dataset.origLabel || copyLinkBtn.textContent || "";
          copyLinkBtn.dataset.origLabel = orig;
          copyLinkBtn.textContent = "고유 링크 복사됨 ✓";
          window.setTimeout(() => { copyLinkBtn.textContent = copyLinkBtn.dataset.origLabel || orig; }, 1800);
          return;
        }
        const chatBtn = ev.target.closest("[data-open-chat-context]");
        if (chatBtn) {
          syncGovernanceChatContext();
          // A mandatory control in the same drawer drafts its own question.
          if (chatBtn.closest("#govRuleInspector") && !chatBtn.closest("#govMandatoryInspector")) draftRuleDrawerQuestion();
          return;
        }
        const copyChip = ev.target.closest(".fdai-copy-chip[data-copy-value]");
        if (copyChip) {
          ev.stopPropagation();
          const val = copyChip.getAttribute("data-copy-value") || "";
          if (val) {
            try { navigator.clipboard?.writeText(val).catch((err) => window.__fdaiReportDiag?.("governance", err)); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
            const orig = copyChip.dataset.origLabel || copyChip.textContent || "";
            copyChip.dataset.origLabel = orig;
            copyChip.textContent = "복사됨 ✓";
            window.fdaiAnnounce?.(`클립보드에 복사되었습니다: ${val}`);
            registerGovTimeout(window.setTimeout(() => { copyChip.textContent = copyChip.dataset.origLabel || orig; }, 1600));
          }
          return;
        }
        const closeBtn = ev.target.closest(".cs-float-inline-head button, #fdaiFloatDrawerClose, #fdaiFloatDrawerDismiss, #fdaiFloatDrawerScrim");
        if (closeBtn) {
          const trig = lastGovDrawerTrigger;
          window.fdaiAnnounce?.("상세 패널을 닫았습니다.");
          registerGovTimeout(window.setTimeout(() => {
            if (trig && trig.isConnected && typeof trig.focus === "function") {
              try { trig.focus(); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
            }
          }, 40));
          return;
        }
        const trigger = ev.target.closest("tr.gov-rule-row, g.graph-node, .gov-promo-row, .tree-node-btn, [data-fdai-nav-row='1']");
        if (trigger && trigger.closest('.panel-view[data-panel-id]')) {
          lastGovDrawerTrigger = trigger;
          registerGovTimeout(window.setTimeout(syncGovernanceChatContext, 30));
        }
      }, true);

      // W8-079: Restore focus on Escape from floating inspector / panel switch
      document.addEventListener("keydown", (ev) => {
        if (ev.key !== "Escape") return;
        const openAside = document.querySelector(".wb-col-inspector.is-float-open");
        if (openAside && lastGovDrawerTrigger && lastGovDrawerTrigger.isConnected) {
          const trig = lastGovDrawerTrigger;
          registerGovTimeout(window.setTimeout(() => {
            try { trig.focus(); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
          }, 50));
        }
      });
      window.addEventListener("fdai:panelchange", () => {
        if (lastGovDrawerTrigger && !lastGovDrawerTrigger.isConnected) {
          lastGovDrawerTrigger = null;
        }
        if (window.fdaiTableNav && typeof window.fdaiTableNav.refresh === "function") {
          try { window.fdaiTableNav.refresh(); } catch (_e) { /* noop */ }
        }
      });

      // Global subscription filter two-way synchronization across Governance panels (R058)
      const globalSubSel = document.querySelector("select[data-sub-filter]");
      globalSubSel?.addEventListener("change", () => {
        const subVal = globalSubSel.value || "all";
        const pid = activeGovernancePanelId();
        if (pid === "scope") {
          const sInp = document.getElementById("govScopeSearch");
          if (sInp) {
            sInp.value = subVal === "all" ? "" : subVal;
            if (typeof window.__govRenderScopeRows === "function") window.__govRenderScopeRows();
          }
        } else if (pid === "architecture") {
          const archSel = document.getElementById("archScopeSelect");
          if (archSel) {
            const match = Array.from(archSel.options).find((o) => o.value === subVal || (subVal !== "all" && o.value.includes(subVal)));
            if (match && archSel.value !== match.value) {
              archSel.value = match.value;
              archSel.dispatchEvent(new Event("change"));
            }
          }
        } else if (pid === "ontology") {
          const ontoInp = document.getElementById("ontoInstSearch");
          if (ontoInp && subVal !== "all") {
            ontoInp.value = subVal;
            ontoInp.dispatchEvent(new Event("input"));
          }
        }
        syncGovernanceChatContext();
      });

      syncGovernanceChatContext();
    })();

    window.addEventListener("popstate", () => {
      window.setTimeout(() => {
        const pid = activeGovernancePanelId();
        if (pid === "ontology") {
          const sp = new URLSearchParams(location.search || "");
          const tabParam = sp.get("tab") || "";
          const aliasMap = { instances: "instance", graph: "knowledge", lineage: "lineage", schema: "schema", semantic: "semantic" };
          const mappedTab = aliasMap[tabParam] || tabParam || "instance";
          const curTab = document.querySelector('.panel-view[data-panel-id="ontology"]')?.getAttribute("data-active-graph-view") || "instance";
          if (mappedTab !== curTab) {
            document.querySelector(`.panel-view[data-panel-id="ontology"] [data-graph-view-btn="${CSS.escape(mappedTab)}"]`)?.click();
          }
        }
        applyDeepLinkSelection(pid, undefined, { fromPopstate: true });
        syncGovernanceChatContext();
      }, 30);
    });
    function applyUrlStateToActivePanel(params, restoreSelection = true, opts = {}) {
      if (!params || applyingGovernanceUrlState) return Promise.resolve();
      const pid = activeGovernancePanelId();
      const selItem = selGetItem();
      applyingGovernanceUrlState = true;
      try {
        const searchId = { scope: "govScopeSearch", knowledge: "govKnowledgeSearch", documents: "govDocSearch", ontology: "ontoInstSearch", "promotion-gates": "govPromoSearch", "blast-radius": "blastAffSearch", "automation-blueprints": "govBpSearchInput" }[pid];
        const searchInput = searchId ? document.getElementById(searchId) : null;
        if (searchInput && searchInput.value !== (params.q || "")) {
          searchInput.value = params.q || "";
          searchInput.dispatchEvent(new Event("input", { bubbles: true }));
        }
        if (pid === "architecture") {
          const desiredScope = params.scope || "";
          const targetNode = selItem || params.node || "";
          const resolvedArchId = targetNode && typeof resolveArchTargetNodeId === "function"
            ? resolveArchTargetNodeId(targetNode, archLastPayload)
            : (targetNode && archNodesById.has(targetNode) ? targetNode : "");
          if (desiredScope && desiredScope !== archCurrentScope) {
            archCurrentScope = desiredScope;
            selectedArchNodeId = resolvedArchId || null;
            panelStates.delete("architecture");
            if (isGovernanceLiveMode()) probeGovernanceApi("architecture", true);
          } else if (targetNode && !resolvedArchId && isGovernanceLiveMode() && window.__archLastFetchedItem !== targetNode) {
            window.__archLastFetchedItem = targetNode;
            selectedArchNodeId = null;
            panelStates.delete("architecture");
            probeGovernanceApi("architecture", true);
          } else if (resolvedArchId && resolvedArchId !== selectedArchNodeId) {
            selectArchNode(resolvedArchId, {
              updateUrl: false,
              openInspector: true,
              scrollCanvas: true,
              highlightFocus: true,
              focusContainerId: archLastPayload?.focused_container_id || ""
            });
          }
          if (params.view === "netpath") {
            switchArchViewMode("netpath", false);
            const srcSel = document.getElementById("archPathSrc");
            const dstSel = document.getElementById("archPathDst");
            if (srcSel && params.src && archNodesById.has(params.src)) srcSel.value = params.src;
            if (dstSel && params.dst && archNodesById.has(params.dst)) dstSel.value = params.dst;
            updateArchPath(false);
          } else if (params.view === "topology" || params.view === "topo") {
            switchArchViewMode("topo", false);
          }
          const archPanel = document.querySelector('.panel-view[data-panel-id="architecture"]');
          if (archPanel && typeof archActiveEdgeFilters !== "undefined") {
            const allLayers = ["traffic", "pe", "peering", "security"];
            const rawLayers = params.layers ? String(params.layers).trim() : "";
            const nextSet = rawLayers === "none"
              ? new Set()
              : (rawLayers
                ? new Set(rawLayers.split(",").map((s) => s.trim()).filter((k) => allLayers.includes(k)))
                : new Set(allLayers));
            archActiveEdgeFilters.clear();
            nextSet.forEach((k) => archActiveEdgeFilters.add(k));
            archPanel.querySelectorAll("[data-svg-edge-filter]").forEach((cb) => {
              const kind = cb.getAttribute("data-svg-edge-filter") || "";
              cb.checked = archActiveEdgeFilters.has(kind);
            });
            if (typeof applyArchEdgeFilters === "function") applyArchEdgeFilters();
          }
        } else if (pid === "ontology") {
          const aliasMap = { instances: "instance", graph: "knowledge", lineage: "lineage", schema: "schema", semantic: "semantic" };
          const rawTab = params.tab || params.view || "";
          const mapped = aliasMap[rawTab] || rawTab || "instance";
          const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
          const btn = panel?.querySelector(`[data-graph-view-btn="${CSS.escape(mapped)}"]`);
          if (btn && panel.getAttribute("data-active-graph-view") !== mapped) btn.click();
          if (params.insp_tab && typeof activateOntoInspTab === "function") {
            activateOntoInspTab(params.insp_tab);
          }
          if (params.lin_tab) {
            const ltBtn = panel?.querySelector(`.lin-tab-btn[data-lin-tab="${CSS.escape(params.lin_tab)}"]`);
            if (ltBtn && !ltBtn.classList.contains("is-active")) ltBtn.click();
          }
          if (params.lin_lod && mapped === "lineage") {
            const lodBtn = panel?.querySelector(`[data-lin-lod="${CSS.escape(String(params.lin_lod))}"]`);
            if (lodBtn && !lodBtn.classList.contains("is-active")) lodBtn.click();
          }
          if (params.kg_focus === "ego" && mapped === "knowledge") {
            const fBtn = document.getElementById("fdaiOntologyKgFocusToggle");
            if (fBtn && fBtn.getAttribute("aria-pressed") !== "true") fBtn.click();
          }
        } else if (pid === "rules" && !opts.fromRulesPage) {
          const inp = document.getElementById("govRuleSearch");
          if (inp) inp.value = params.q || "";
          const setSel = (id, v) => {
            const el = document.getElementById(id);
            if (!el) return;
            const target = v || "all";
            if (Array.from(el.options).some((o) => o.value === target)) el.value = target;
          };
          setSel("govRuleCat", params.cat);
          setSel("govRuleSev", params.sev);
          setSel("govRuleSrc", params.src);
          setSel("govRuleMode", params.mode);
          setSel("govRuleActState", params.act);
          if (params.shield_family) {
            window.__govShieldFamilyFilter = params.shield_family;
          } else {
            window.__govShieldFamilyFilter = "all";
          }
          const fqi = document.getElementById("govFwSearch");
          if (fqi) fqi.value = params.fw_q != null ? params.fw_q : "";
          setSel("govFwDomainFilter", params.fw_domain || "all");
          setSel("govFwTierFilter", params.fw_tier || "all");
          if (params.fw_tier && params.framework) {
            window.__govFwWantedTier = { rail: governanceRulesRailKey(params.framework), tier: params.fw_tier };
          }
          const sinp = document.getElementById("govSecCveSearch");
          if (sinp) sinp.value = params.sec_q || "";
          setSel("govSecCveSev", params.sec_sev || "all");
          setSel("govSecCveExploit", params.sec_exp || "all");
          const spri = document.getElementById("govSecCvePriority");
          if (spri) spri.value = params.sec_pri || "ALL";
          const srt = document.getElementById("govSecCveRuntimeOnly");
          if (srt) srt.checked = params.sec_rt === "1" || params.sec_rt === "true";
          const slim = Number(params.sec_limit || "");
          if (SEC_CVE_LIMIT_OPTIONS.includes(slim)) {
            secCveLimit = slim;
          }
          const spg = Number(params.sec_page || "1");
          secCveOffset = Number.isFinite(spg) && spg > 1
            ? (Math.floor(spg) - 1) * secCveLimit
            : 0;
          const advisorLink = params.framework === "adv-waf" || params.adv_pillar || params.adv_rule || params.adv_viewing || params.adv_sort || params.advisor_view;
          if (!advisorLink && window.fdaiAdvisor && typeof window.fdaiAdvisor.resetRulesFilters === "function") {
            window.fdaiAdvisor.resetRulesFilters();
          }
          const hasExplicitRulesFilter = Boolean(params.cat || params.sev || params.src || params.mode || params.act || params.q || params.shield_family || params.item);
          const defaultRulesRail = hasExplicitRulesFilter ? "rules-all" : "rules-overview";
          const rail = advisorLink ? "adv-waf" : governanceRulesRailKey(params.framework || (params.view === "mandatory" ? "mandatory-monitoring" : defaultRulesRail));
          const isLegacyRulesRail = rail === "rules-active" || rail === "rules-collected";
          const button = isLegacyRulesRail ? document.querySelector('[data-rule-rail="rules-all"]') : document.querySelector(`[data-rule-rail="${CSS.escape(rail)}"]`);
          if (button) {
            if (advisorLink) {
              const advHidden = Boolean(document.getElementById("govAdvisorWafPane")?.hidden);
              if (activeRail !== "adv-waf" || advHidden) activateRulesRail("adv-waf");
            } else if (activeRail !== rail) {
              activateRulesRail(rail);
              // Re-apply explicit URL facets after activateRulesRail default resets
              if (params.cat) setSel("govRuleCat", params.cat);
              if (params.sev) setSel("govRuleSev", params.sev);
              if (params.src) setSel("govRuleSrc", params.src);
              if (params.mode) setSel("govRuleMode", params.mode);
              if (params.act) setSel("govRuleActState", params.act);
              if (rail.startsWith("rules-")) {
                renderRulesTable();
                if (rail !== "rules-overview") ensureLiveRulesQuery();
              }
            } else if (rail.startsWith("rules-")) {
              renderRulesTable();
              if (rail !== "rules-overview") ensureLiveRulesQuery();
            } else if (rail === "sec-cves") {
              loadAndRenderSecurityCves(false, { preserveItem: Boolean(selItem) });
            }
          } else {
            setGovPanelInlineNotice(
              "rules",
              "notfound",
              isGovEnglishLocale() ? "This framework is not registered" : "등록되지 않은 표준 기준입니다",
              isGovEnglishLocale() ? "Pick a framework from the menu on the left." : "왼쪽 메뉴에서 표준 기준을 선택하세요."
            );
          }
        } else if (pid === "blast-radius") {
          const hopNum = Number(params.hop || "1");
          if ([1, 2, 3].includes(hopNum) && typeof applyBlastHopSelection === "function") {
            applyBlastHopSelection(hopNum);
          }
          const ahSel = document.getElementById("blastAffHopFilter");
          const ahVal = params.aff_hop || "all";
          if (ahSel && ahSel.value !== ahVal) {
            ahSel.value = ahVal;
          }
          const hiBtn = document.getElementById("blastHighImpactChip");
          if (hiBtn) {
            const wantHi = params.high_impact === "1" || params.high_impact === "true";
            hiBtn.setAttribute("aria-pressed", String(wantHi));
            hiBtn.classList.toggle("is-active", wantHi);
          }
          if (typeof window.__govRenderBlastAffectedRows === "function") window.__govRenderBlastAffectedRows();
        } else if (pid === "change-policies") {
          const modeSel = document.getElementById("govChgModeFilter");
          const wantMode = params.mode || "all";
          if (modeSel && Array.from(modeSel.options).some((o) => o.value === wantMode)) {
            modeSel.value = wantMode;
          }
          if (typeof renderChangePolicyTemplates === "function") renderChangePolicyTemplates();
        } else if (pid === "trust-routing") {
          const tierVal = params.tier || "all";
          const tBtn = document.querySelector(`#trustTierFilterGroup [data-trust-tier="${CSS.escape(tierVal)}"]`);
          if (tBtn && !tBtn.classList.contains("is-active")) tBtn.click();
          const pSel = document.getElementById("trustPeriodSelect");
          const wantPeriod = params.period || "24h";
          if (pSel && Array.from(pSel.options).some((o) => o.value === wantPeriod) && pSel.value !== wantPeriod) {
            pSel.value = wantPeriod;
          }
        } else if (pid === "scope") {
          const saSel = document.getElementById("govScopeActionFilter");
          const saVal = params.scope_action || "all";
          if (saSel && saSel.value !== saVal) {
            saSel.value = saVal;
          }
          const unobsBtn = document.getElementById("scopeUnobservedChip");
          if (unobsBtn) {
            const wantUnobs = params.unobserved === "1" || params.unobserved === "true";
            unobsBtn.setAttribute("aria-pressed", String(wantUnobs));
            unobsBtn.classList.toggle("is-active", wantUnobs);
          }
          if (typeof window.__govRenderScopeRows === "function") window.__govRenderScopeRows();
        } else if (pid === "promotion-gates") {
          const gsVal = params.gate_state || "all";
          const gsBtn = document.querySelector(`#govPromotionWorkbench [data-promo-filter="${CSS.escape(gsVal)}"]`);
          if (gsBtn && !gsBtn.classList.contains("is-active")) gsBtn.click();
        } else if (pid === "workflow-builder") {
          const yamlEl = document.getElementById("wfYamlPreview");
          if (yamlEl) {
            const wantYaml = params.yaml === "1" || params.yaml === "true";
            if (yamlEl.hidden === wantYaml) {
              yamlEl.hidden = !wantYaml;
              if (wantYaml && typeof enhanceGovernanceCode === "function") enhanceGovernanceCode(yamlEl);
            }
          }
          if (params.step != null && params.step !== "" && typeof window.__wfStudioApplyStepFromUrl === "function") {
            window.__wfStudioApplyStepFromUrl(Number(params.step));
          }
        } else if (pid === "automation-blueprints") {
          const stSel = document.getElementById("govBpStateFilter");
          const wantSt = params.state || "all";
          if (stSel && Array.from(stSel.options).some((o) => o.value === wantSt)) {
            stSel.value = wantSt;
          }
          if (typeof renderGovBlueprints === "function") renderGovBlueprints();
        } else if (pid === "knowledge") {
          const ksSel = document.getElementById("govKnowledgeSrcFilter");
          const ksVal = params.k_src || "all";
          if (ksSel && ksSel.value !== ksVal) {
            ksSel.value = ksVal;
            if (typeof window.__govRenderKnowledgeRows === "function") window.__govRenderKnowledgeRows();
          }
        } else if (pid === "documents") {
          const colVal = params.col || "all";
          const colBtn = document.querySelector(`#govDocWorkbench [data-doc-col="${CSS.escape(colVal)}"]`);
          if (colBtn && !colBtn.classList.contains("is-active")) colBtn.click();
          const stVal = params.doc_status || "all";
          const stBtn = document.querySelector(`#govDocWorkbench [data-doc-status-filter="${CSS.escape(stVal)}"]`);
          if (stBtn && !stBtn.classList.contains("is-active")) stBtn.click();
          const tabVal = params.doc_tab || "preview";
          const tabBtn = document.querySelector(`#docInspTabs [data-doc-insp-tab="${CSS.escape(tabVal)}"]`);
          if (tabBtn && !tabBtn.classList.contains("is-active")) tabBtn.click();
          if (params.doc_mode === "new" && typeof openDocEditor === "function") {
            if (document.getElementById("govDocEditorPane")?.hidden) openDocEditor(null, { fork: false });
          } else if ((params.doc_mode === "edit" || params.doc_mode === "fork") && typeof openDocEditor === "function") {
            const targetDoc = (selItem && DOCS.find((d) => d.id === selItem)) || DOCS.find((d) => d.id === selectedDocId) || DOCS[0];
            if (targetDoc && document.getElementById("govDocEditorPane")?.hidden) {
              openDocEditor(targetDoc, { fork: params.doc_mode === "fork" || targetDoc.origin !== "user" });
            }
          } else if (!params.doc_mode && typeof closeDocEditor === "function" && document.getElementById("govDocEditorPane") && !document.getElementById("govDocEditorPane").hidden) {
            closeDocEditor();
          }
        }
      } finally {
        applyingGovernanceUrlState = false;
      }
      const targetItem = selItem || (pid === "rules" ? params.rule : (pid === "architecture" ? params.node : (pid === "blast-radius" ? params.target : ""))) || "";
      return restoreSelection && !opts?.fromPulse ? applyDeepLinkSelection(pid, targetItem, opts) : Promise.resolve();
    }

    /* Immediately neutralize active panel only in default Live mode before first paint; remaining panels neutralize lazily on visit */
    if (isGovernanceLiveMode()) {
      applyActiveLiveNeutralState();
    }

    function renderGovernanceShieldLiveData(card, data) {
      if (!card || !data || data.measurement_status !== "measured") return;
      const isEn = isGovEnglishLocale();
      const tr = (ko, en) => (isEn ? en : ko);
      const subs = Array.isArray(data.subscriptions) ? data.subscriptions : [];
      const cps = Array.isArray(data.choke_points) ? data.choke_points : [];
      const alerts = Array.isArray(data.alerts) ? data.alerts : [];
      // The lists hold the severest entries only, and the counts cover all of them.
      const cpTotal = Math.max(cps.length, Number(data.choke_point_count || 0));
      const alertTotal = Math.max(alerts.length, Number(data.alert_count || 0));
      const totalPaths = subs.reduce((acc, s) => acc + Number(s.attack_path_count || 0), 0);
      const totalRes = Number(data.total_resources || subs.reduce((acc, s) => acc + Number(s.evaluated_resources || 0), 0));
      const totalLinks = Number(data.total_links || subs.reduce((acc, s) => acc + Number(s.evaluated_edges || 0), 0));
      const minScore = subs.length
        ? Math.min(...subs.map((s) => Number(s.defense_score_100 ?? 100)))
        : null;
      const worstGrade = subs.some((s) => s.posture_grade === "ACTIVE_THREAT")
        ? "ACTIVE_THREAT"
        : subs.some((s) => s.posture_grade === "CRITICAL_EXPOSURE")
          ? "CRITICAL_EXPOSURE"
          : subs.some((s) => s.posture_grade === "ELEVATED_RISK")
            ? "ELEVATED_RISK"
            : (subs.length ? String(subs[0].posture_grade || "HARDENED") : "HARDENED");
      const gradeMeta = worstGrade === "ACTIVE_THREAT"
        ? { tone: "tone-sec", lbl: tr("능동 위협 감지", "Active Threat") }
        : worstGrade === "CRITICAL_EXPOSURE"
          ? { tone: "tone-sec", lbl: tr("치명 노출", "Critical Exposure") }
          : worstGrade === "ELEVATED_RISK"
            ? { tone: "tone-human", lbl: tr("주의 필요", "Elevated Risk") }
            : { tone: "tone-live", lbl: tr("보안 기준 충족", "Security Floor Met") };

      const headBadges = card.querySelectorAll(".fdai-shield-head .cs-badge");
      if (headBadges[0]) {
        headBadges[0].className = `cs-badge ${gradeMeta.tone}`;
        clearEl(headBadges[0]);
        headBadges[0].appendChild(mkEl("span", { className: "cs-dot" }));
        const scoreSuffix = minScore != null ? ` · ${minScore}/100` : "";
        headBadges[0].appendChild(document.createTextNode(`${gradeMeta.lbl}${scoreSuffix}`));
      }
      if (headBadges[1]) {
        clearEl(headBadges[1]);
        headBadges[1].appendChild(mkEl("span", { className: "cs-dot" }));
        headBadges[1].appendChild(document.createTextNode(tr("관찰 전용 · 승인 필수", "Shadow · Approval Required")));
      }

      // Remove stale "not-measured" status box and previous live-hydrated body
      card.querySelectorAll(':scope > .fdai-choke-point-card[role="status"], :scope > [data-gov-shield-live-body]').forEach((el) => el.remove());

      const bodyWrap = mkEl("div", { "data-gov-shield-live-body": "1", style: "display:grid;gap:12px" });
      const gradeDotColor = gradeMeta.tone === "tone-sec"
        ? "var(--sig-sec)"
        : (gradeMeta.tone === "tone-human" ? "var(--sig-human)" : "var(--sig-live)");

      // Sync single unified Subscription Guard toggle pill (#govTopShieldPill) & blast-radius summary
      const topDot = document.getElementById("govTopShieldDot");
      const topTxt = document.getElementById("govTopShieldText");
      const scoreLabel = minScore != null ? `${minScore}/100` : "-";
      if (topDot) topDot.style.background = gradeDotColor;
      if (topTxt) {
        topTxt.textContent = tr(
          `구독 보안 가드 · ${scoreLabel}`,
          `Subscription Guard · ${scoreLabel}`
        );
      }
      const blastDot = document.getElementById("blastShieldSummaryDot");
      const blastTxt = document.getElementById("blastShieldSummaryBadge");
      if (blastDot) blastDot.style.background = gradeDotColor;
      if (blastTxt) {
        blastTxt.textContent = tr(
          `${gradeMeta.lbl} (${scoreLabel}) · 리소스 ${totalRes.toLocaleString("ko-KR")}개 · 차단점 ${cpTotal}건 · 경보 ${alertTotal}건`,
          `${gradeMeta.lbl} (${scoreLabel}) · ${totalRes.toLocaleString("en-US")} resources · ${cpTotal} choke pts · ${alertTotal} alerts`
        );
      }

      // 4-Column Quantitative KPI Strip (Calm Slate, neutral 1px border, localized semantic dot only)
      const kpiGrid = mkEl("div", { className: "gov-shield-kpi-grid" });
      const addKpi = (lbl, val, sub, dotCol) => {
        const k = mkEl("div", { className: "gov-shield-kpi" });
        const head = mkEl("span", { className: "gov-shield-kpi-lbl" });
        if (dotCol) head.appendChild(mkEl("span", { className: "cs-dot", style: `background:${dotCol}` }));
        head.appendChild(document.createTextNode(lbl));
        k.appendChild(head);
        k.appendChild(mkEl("strong", { className: "gov-shield-kpi-val" }, val));
        k.appendChild(mkEl("span", { className: "gov-shield-kpi-sub" }, sub));
        kpiGrid.appendChild(k);
      };
      addKpi(
        tr("구독 방어 점수", "Subscription Defense Score"),
        minScore != null ? `${minScore} / 100` : "-",
        gradeMeta.lbl,
        gradeDotColor
      );
      addKpi(
        tr("실측 그래프 범위", "Observed Graph Scope"),
        tr(`${totalRes.toLocaleString("ko-KR")}개 리소스`, `${totalRes.toLocaleString("en-US")} resources`),
        tr(`구독 ${subs.length}개 · 연결 ${totalLinks.toLocaleString("ko-KR")}개`, `${subs.length} subs · ${totalLinks.toLocaleString("en-US")} links`),
        "var(--sig-live)"
      );
      addKpi(
        tr("핵심 차단점 (Choke Points)", "Key Choke Points"),
        tr(`${cpTotal}건`, `${cpTotal}`),
        cps.length > 0
          ? tr(`차단 가능 공격 경로 ${totalPaths}건 · 경보 ${alertTotal}건`, `Severs ${totalPaths} paths · ${alertTotal} alerts`)
          : tr("공격 경로 0건 · 경보 0건 확인", "0 attack paths · 0 alerts"),
        cps.length > 0 ? "var(--sig-sec)" : "var(--sig-live)"
      );
      addKpi(
        tr("구독 보안 가드 규칙", "Subscription Guard Rules"),
        tr("64건 적용", "64 Rules"),
        tr("절대 잠금 44종 · 기한부 예외 20종", "44 locked floor · 20 time-bound"),
        "var(--sig-sre)"
      );
      bodyWrap.appendChild(kpiGrid);

      // 5-Family One-Click Filter Bar (inside Rules Hero Dock only)
      if (card.id === "govSubShieldHost") {
        const famBar = mkEl("div", { className: "gov-shield-family-bar", role: "group", "aria-label": tr("구독 보안 가드 5대 영역 필터", "Subscription Guard 5-Family Filter") });
        const curFam = String(window.__govShieldFamilyFilter || "all");
        const families = [
          ["all", tr("전체 (60)", "All (60)")],
          ["attack_path", tr("공격 경로 (26)", "Attack Paths (26)")],
          ["entra_user_defense", tr("Entra ID (8)", "Entra ID (8)")],
          ["unknown_vuln_invariant", tr("사전 점검 기준 (16)", "Pre-Check Baselines (16)")],
          ["supply_chain", tr("공급망 (5)", "Supply Chain (5)")],
          ["ai_mcp_defense", tr("AI · MCP (5)", "AI · MCP (5)")]
        ];
        families.forEach(([fk, fl]) => {
          const on = curFam === fk;
          const b = mkEl("button", {
            type: "button",
            className: on ? "cs-btn cs-btn-sm cs-btn-accent" : "gov-chip-btn",
            "aria-pressed": String(on)
          }, fl);
          b.addEventListener("click", () => {
            window.__govShieldFamilyFilter = fk;
            famBar.querySelectorAll("button").forEach((btn, idx) => {
              const active = families[idx][0] === fk;
              btn.className = active ? "cs-btn cs-btn-sm cs-btn-accent" : "gov-chip-btn";
              btn.setAttribute("aria-pressed", String(active));
            });
            if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "rules") {
              window.FdaiUrlState.set({ shield_family: fk === "all" ? null : fk });
            }
            if (typeof renderRulesTable === "function") renderRulesTable();
          });
          famBar.appendChild(b);
        });
        bodyWrap.appendChild(famBar);
      }

      if (cps.length > 0) {
        const cpWrap = mkEl("div", { style: "display:grid;gap:8px" });
        let cpExpanded = false;
        const renderCpCards = () => {
          clearEl(cpWrap);
          const grid = mkEl("div", { className: "fdai-shield-grid" });
          const visibleCps = cpExpanded || cps.length <= 4 ? cps : cps.slice(0, 4);
          visibleCps.forEach((entry) => {
            const cp = entry.choke_point || entry;
            const tone = Number(cp.critical_paths_severed || 0) > 0 ? "tone-sec" : "tone-human";
            const art = mkEl("article", { className: "fdai-choke-point-card" });
            const r1 = mkEl("div", { className: "fdai-shield-row" });
            const resName = String(cp.resource_name || cp.node_id || "-");
            r1.appendChild(mkEl("strong", { style: "overflow-wrap:anywhere" }, resName));
            const b1 = mkEl("span", { className: `cs-badge ${tone}` });
            b1.appendChild(mkEl("span", { className: "cs-dot" }));
            b1.appendChild(document.createTextNode(tr(`경로 ${cp.paths_severed || 0}건 차단`, `Severs ${cp.paths_severed || 0} paths`)));
            r1.appendChild(b1);
            art.appendChild(r1);
            art.appendChild(mkEl("p", { className: "fdai-shield-sub" }, String(isEn ? (cp.rationale_en || cp.rationale_ko || "") : (cp.rationale_ko || cp.rationale_en || ""))));
            const r2 = mkEl("div", { className: "fdai-shield-row", style: "flex-wrap:wrap;gap:6px" });
            const rawAct = String(cp.recommended_action_type || "");
            const actHuman = rawAct ? hAction(rawAct) : "-";
            const actLabel = isEn && window.fdaiV1I18n && typeof window.fdaiV1I18n.translate === "function"
              ? window.fdaiV1I18n.translate(actHuman)
              : actHuman;
            r2.appendChild(mkEl("span", { className: "fdai-shield-code", "data-ut-tip": rawAct }, actLabel));
            const actsGrp = mkEl("div", { className: "toolbar-inline", style: "gap:6px" });
            if (cp.node_id) {
              const ontoBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, tr("온톨로지 탐색 →", "Explore in Ontology →"));
              ontoBtn.addEventListener("click", () => {
                const nid = String(cp.node_id);
                if (typeof window.fdaiOpenGovernancePanel === "function") {
                  window.fdaiOpenGovernancePanel("ontology");
                  selSetItem(nid);
                  window.FdaiUrlState?.set?.({ item: nid });
                } else {
                  window.location.href = `/governance/ontology?item=${encodeURIComponent(nid)}`;
                  return;
                }
                if (typeof loadLiveOntologyExplore === "function") {
                  window.setTimeout(() => loadLiveOntologyExplore(nid), 120);
                }
              });
              actsGrp.appendChild(ontoBtn);
            }
            if (card.id === "govSubShieldHost") {
              const filterBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, tr("관련 규칙 필터", "Filter Related Rules"));
              filterBtn.addEventListener("click", () => {
                const searchEl = document.getElementById("govRuleSearch");
                if (searchEl) {
                  searchEl.value = String(cp.resource_name || rawAct || "");
                  if (typeof renderRulesTable === "function") renderRulesTable();
                }
              });
              actsGrp.appendChild(filterBtn);
            }
            r2.appendChild(actsGrp);
            art.appendChild(r2);
            grid.appendChild(art);
          });
          cpWrap.appendChild(grid);
          if (cps.length > 4) {
            const moreCpBtn = mkEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              style: "justify-self:start"
            }, cpExpanded ? tr("차단점 접기", "Collapse choke points") : tr(`핵심 차단점 +${cps.length - 4}건 더보기 (전체 ${cpTotal}건)`, `Show +${cps.length - 4} more choke points (${cpTotal} total)`));
            moreCpBtn.addEventListener("click", () => {
              cpExpanded = !cpExpanded;
              renderCpCards();
            });
            cpWrap.appendChild(moreCpBtn);
          }
        };
        renderCpCards();
        bodyWrap.appendChild(cpWrap);
      } else {
        const cleanBox = mkEl("div", { className: "fdai-choke-point-card", style: "border:0;border-top:1px solid var(--cs-hairline-soft);border-radius:0;background:transparent;padding:8px 2px 2px" });
        const row = mkEl("div", { className: "fdai-shield-row" });
        row.appendChild(mkEl("strong", {}, tr("탐지된 핵심 차단점(Choke Point) 위험이 없습니다.", "No Choke Point risks detected.")));
        const okBadge = mkEl("span", { className: "cs-badge tone-live" });
        okBadge.appendChild(mkEl("span", { className: "cs-dot" }));
        okBadge.appendChild(document.createTextNode(tr("공격 경로 0건 확인", "0 Attack Paths Verified")));
        row.appendChild(okBadge);
        cleanBox.appendChild(row);
        bodyWrap.appendChild(cleanBox);
      }

      if (alerts.length > 0) {
        const alertWrap = mkEl("div", { style: "display:grid;gap:6px" });
        let alertExpanded = false;
        const renderAlerts = () => {
          clearEl(alertWrap);
          const list = mkEl("div", { className: "fdai-shield-list" });
          const visibleAlerts = alertExpanded || alerts.length <= 5 ? alerts : alerts.slice(0, 5);
          visibleAlerts.forEach((entry) => {
            const a = entry.alert || entry;
            const art = mkEl("article", { className: "fdai-choke-point-card" });
            const row = mkEl("div", { className: "fdai-shield-row" });
            row.appendChild(mkEl("strong", {}, String(isEn ? (a.title_en || a.title_ko || "") : (a.title_ko || a.title_en || ""))));
            const sev = String(a.severity || "medium").toLowerCase();
            const sevTone = sev === "critical" || sev === "high" ? "tone-sec" : (sev === "medium" ? "tone-human" : "tone-live");
            const sevBadge = mkEl("span", { className: `cs-badge ${sevTone}` });
            sevBadge.appendChild(mkEl("span", { className: "cs-dot" }));
            sevBadge.appendChild(document.createTextNode(hSeverity(sev)));
            row.appendChild(sevBadge);
            art.appendChild(row);
            art.appendChild(mkEl("p", { className: "fdai-shield-sub" }, String(isEn ? (a.body_en || a.body_ko || "") : (a.body_ko || a.body_en || ""))));
            list.appendChild(art);
          });
          alertWrap.appendChild(list);
          if (alerts.length > 5) {
            const moreAlBtn = mkEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              style: "justify-self:start"
            }, alertExpanded ? tr("경보 접기", "Collapse alerts") : tr(`경보 +${alerts.length - 5}건 더보기 (전체 ${alertTotal}건)`, `Show +${alerts.length - 5} more alerts (${alertTotal} total)`));
            moreAlBtn.addEventListener("click", () => {
              alertExpanded = !alertExpanded;
              renderAlerts();
            });
            alertWrap.appendChild(moreAlBtn);
          }
        };
        renderAlerts();
        bodyWrap.appendChild(alertWrap);
      }

      const catalogEl = card.querySelector(":scope > .fdai-shield-catalog");
      if (catalogEl) card.insertBefore(bodyWrap, catalogEl);
      else card.appendChild(bodyWrap);
    }

    function syncGovSubShieldHostVisibility(railKey) {
      const isShieldRail = railKey === "rules-subscription-shield";
      const host = document.getElementById("govSubShieldHost");
      const guideStrip = document.getElementById("govRulesGuideStrip");
      const topPill = document.getElementById("govTopShieldPill");
      if (host) {
        host.hidden = !isShieldRail;
        if (isShieldRail) {
          polishGovernanceShieldCards();
          if (isGovernanceLiveMode() && !govShieldLiveCache) {
            hydrateGovernanceShieldFromDb(false);
          }
        }
      }
      if (topPill) {
        topPill.classList.toggle("is-active", isShieldRail);
        topPill.setAttribute("aria-pressed", String(isShieldRail));
      }
      if (!isShieldRail) {
        window.__govShieldFamilyFilter = "all";
      }
    }
    window.__syncGovSubShieldHostVisibility = syncGovSubShieldHostVisibility;

    async function hydrateGovernanceShieldFromDb(force) {
      if (!isGovernanceLiveMode()) return;
      if (govShieldLiveInflight) return;
      if (!force && govShieldLiveCache) {
        document.querySelectorAll('.panel-view[data-panel-id="rules"] .fdai-shield-card, .panel-view[data-panel-id="blast-radius"] .fdai-shield-card')
          .forEach((c) => renderGovernanceShieldLiveData(c, govShieldLiveCache));
        return;
      }
      govShieldLiveInflight = true;
      try {
        const res = await govFetchAbortable("gov:shield-live", "/api/v1/governance/security/subscription-shield");
        if (!res || res.aborted || !res.ok || !res.data || !res.data.data) return;
        if (res.data.data.measurement_status === "measured") {
          govShieldLiveCache = res.data.data;
          polishingGovShield = true;
          try {
            document.querySelectorAll('.panel-view[data-panel-id="rules"] .fdai-shield-card, .panel-view[data-panel-id="blast-radius"] .fdai-shield-card')
              .forEach((c) => renderGovernanceShieldLiveData(c, govShieldLiveCache));
          } finally {
            polishingGovShield = false;
          }
        }
      } finally {
        govShieldLiveInflight = false;
      }
    }

    function polishGovernanceShieldCards() {
      if (polishingGovShield) return;
      polishingGovShield = true;
      let needsLiveFallback = false;
      try {
        const isEn = isGovEnglishLocale();
        const tr = (ko, en) => (isEn ? en : ko);
        const cards = document.querySelectorAll('.panel-view[data-panel-id="rules"] .fdai-shield-card, .panel-view[data-panel-id="blast-radius"] .fdai-shield-card');
        cards.forEach((card) => {
          const targetAria = tr("구독 보안 가드 공격 경로 및 핵심 차단점", "Subscription Security Guard Attack Paths & Choke Points");
          if (card.getAttribute("aria-label") !== targetAria) {
            card.setAttribute("aria-label", targetAria);
          }
          const title = card.querySelector(".fdai-shield-title");
          if (title) {
            const wantTitle = tr("구독 보안 가드 · 공격 경로 및 핵심 차단점", "Subscription Security Guard · Attack Paths & Choke Points");
            if (title.textContent !== wantTitle) title.textContent = wantTitle;
          }
          if (card.querySelector(':scope > .fdai-choke-point-card[role="status"]')) {
            needsLiveFallback = true;
          }
          const refreshBtn = card.querySelector('[data-shield-action="refresh"]');
          if (refreshBtn && !refreshBtn.dataset.govShieldRefreshBound) {
            refreshBtn.dataset.govShieldRefreshBound = "1";
            refreshBtn.addEventListener("click", () => {
              govShieldLiveCache = null;
              window.setTimeout(() => hydrateGovernanceShieldFromDb(true), 250);
            });
          }
          const replaceBadgeText = (badge, map) => {
            for (const node of Array.from(badge.childNodes)) {
              if (node.nodeType !== 3) continue;
              const raw = String(node.nodeValue || "").trim();
              if (map[raw] && node.nodeValue !== map[raw]) {
                node.nodeValue = map[raw];
              }
            }
          };
          const badgeMap = {
            "미측정 (not-measured)": tr("미측정", "Not Measured"),
            "Not measured (not-measured)": tr("미측정", "Not Measured"),
            "보안 기준 충족": tr("보안 기준 충족", "Security Floor Met"),
            [["Shadow 모드 · ", "H", "IL 승인 필수"].join("")]: tr("관찰 전용 · 승인 필수", "Shadow · Approval Required"),
            [["Shadow mode · ", "H", "IL approval required"].join("")]: tr("관찰 전용 · 승인 필수", "Shadow · Approval Required")
          };
          card.querySelectorAll(".cs-badge").forEach((b) => replaceBadgeText(b, badgeMap));
          card.querySelectorAll(".fdai-choke-point-card strong, .fdai-choke-point-card > span").forEach((el) => {
            const raw = String(el.textContent || "").trim();
            if (raw === "구독 전역 공격경로 방어 상태: 미측정 (not-measured)" || raw === "구독 공격 경로 점검 상태: 미측정" || raw === "Subscription Attack-Path Status: Not Measured") {
              const want = tr("구독 공격 경로 점검 상태: 미측정", "Subscription Attack-Path Status: Not Measured");
              if (el.textContent !== want) el.textContent = want;
            } else if (raw === "탐지된 Choke Point가 없습니다 (IRONCLAD)." || raw === "탐지된 핵심 차단점(Choke Point) 위험이 없습니다." || raw === "No Choke Point risks detected.") {
              const want = tr("탐지된 핵심 차단점(Choke Point) 위험이 없습니다.", "No Choke Point risks detected.");
              if (el.textContent !== want) el.textContent = want;
            }
          });
          card.querySelectorAll(".fdai-shield-code").forEach((codeEl) => {
            const raw = String(codeEl.getAttribute("data-raw-action") || codeEl.textContent || "").trim();
            if (!raw || !raw.startsWith("remediate.")) return;
            if (!codeEl.hasAttribute("data-raw-action")) {
              codeEl.setAttribute("data-raw-action", raw);
              codeEl.setAttribute("data-ut-tip", raw);
            }
            const human = hAction(raw);
            const display = isEn && window.fdaiV1I18n && typeof window.fdaiV1I18n.translate === "function"
              ? window.fdaiV1I18n.translate(human)
              : human;
            if (display && codeEl.textContent !== display) codeEl.textContent = display;
          });
          if (govShieldLiveCache && isGovernanceLiveMode()) {
            renderGovernanceShieldLiveData(card, govShieldLiveCache);
          }
        });
      } finally {
        polishingGovShield = false;
      }
      if (needsLiveFallback && isGovernanceLiveMode()) {
        hydrateGovernanceShieldFromDb(false);
      }
    }

    function wireGovernanceShieldPolishObserver() {
      if (window.__govShieldPolishWired || typeof MutationObserver !== "function") return;
      window.__govShieldPolishWired = true;
      let govShieldPolishRaf = 0;
      const scheduleShieldPolish = () => {
        if (govShieldPolishRaf || polishingGovShield) return;
        govShieldPolishRaf = window.requestAnimationFrame(() => {
          govShieldPolishRaf = 0;
          if (!document.querySelector('.panel-view[data-panel-id="rules"] .fdai-shield-card, .panel-view[data-panel-id="blast-radius"] .fdai-shield-card')) {
            return;
          }
          polishGovernanceShieldCards();
        });
      };
      const obs = new MutationObserver(scheduleShieldPolish);
      ['.panel-view[data-panel-id="rules"]', '.panel-view[data-panel-id="blast-radius"]'].forEach((sel) => {
        const el = document.querySelector(sel);
        if (el) obs.observe(el, { childList: true, subtree: true });
      });
      polishGovernanceShieldCards();
      const topPill = document.getElementById("govTopShieldPill");
      if (topPill && !topPill.dataset.govShieldPillWired && !topPill.closest("#govRulesQuickChips")) {
        topPill.dataset.govShieldPillWired = "1";
        topPill.addEventListener("click", () => {
          const host = document.getElementById("govSubShieldHost");
          const alreadyOn = host && !host.hidden;
          if (typeof window.fdaiActivateGovernanceRulesRail === "function") {
            window.fdaiActivateGovernanceRulesRail(alreadyOn ? "rules-all" : "rules-subscription-shield");
          }
          if (!alreadyOn && host && typeof host.scrollIntoView === "function") {
            window.requestAnimationFrame(() => host.scrollIntoView({ behavior: "smooth", block: "start" }));
          }
        });
      }
      if (isGovernanceLiveMode()) {
        hydrateGovernanceShieldFromDb(false);
      }
    }

    window.addEventListener("DOMContentLoaded", () => {
      wireGovernanceCodeHighlight();
      wireGovernanceShieldPolishObserver();
      if (typeof relocateRulesFloatReopenBtn === "function") {
        relocateRulesFloatReopenBtn();
        window.requestAnimationFrame(relocateRulesFloatReopenBtn);
        window.setTimeout(relocateRulesFloatReopenBtn, 120);
      }
      if (window.FdaiUrlState && typeof window.FdaiUrlState.onChange === "function") {
        window.FdaiUrlState.onChange((params) => {
          applyUrlStateToActivePanel(params);
        });
      }
      window.addEventListener("fdai:panelchange", (ev) => {
        const nextPid = ev?.detail?.panelId || activeGovernancePanelId();
        if (!nextPid) return;
        if (nextPid === "rules" && typeof relocateRulesFloatReopenBtn === "function") {
          window.requestAnimationFrame(relocateRulesFloatReopenBtn);
        }
        if (isGovernanceLiveMode()) ensurePanelLiveNeutralized(nextPid);
        const params = window.FdaiUrlState ? window.FdaiUrlState.get() : {};
        Promise.resolve(applyUrlStateToActivePanel(params, false)).then(async () => {
          if (isGovernanceLiveMode()) {
            await probeGovernanceApi(nextPid, false);
          }
          if (nextPid === "ontology") {
            window.requestAnimationFrame(() => {
              const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
              const activeTab = panel?.getAttribute("data-active-graph-view") || "instance";
              if (!isGovernanceLiveMode()) return;
              if (activeTab === "instance") {
                const instSvg = panel?.querySelector('[data-graph-view-pane="instance"] svg.graph-canvas-svg');
                if (liveOntologyItems.length > 0 && (!instSvg || instSvg.childElementCount <= 1) && typeof loadLiveOntologyExplore === "function") {
                  loadLiveOntologyExplore("");
                }
              } else if (activeTab === "knowledge") {
                lastOntoKgSig = "";
                if (liveOntologyGraphData && typeof renderLiveOntologyKnowledgeGraph === "function") {
                  renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
                } else if (typeof ensureOntologyTabHydrated === "function") {
                  ensureOntologyTabHydrated("knowledge");
                }
              } else if (activeTab === "schema") {
                lastOntoSchemaSig = "";
                if (liveOntologyGraphData && typeof renderLiveOntologySchemaSvg === "function") {
                  renderLiveOntologySchemaSvg(liveOntologyGraphData);
                } else if (typeof ensureOntologyTabHydrated === "function") {
                  ensureOntologyTabHydrated("schema");
                }
              } else if (activeTab === "semantic") {
                if (liveOntologyGraphData && typeof renderLiveOntologySemanticTriples === "function") {
                  renderLiveOntologySemanticTriples(liveOntologyGraphData);
                } else if (typeof ensureOntologyTabHydrated === "function") {
                  ensureOntologyTabHydrated("semantic");
                }
              } else if (activeTab === "lineage") {
                if (linGraphState?.data && typeof scheduleLineageRender === "function") {
                  scheduleLineageRender();
                } else if (typeof ensureOntologyTabHydrated === "function") {
                  ensureOntologyTabHydrated("lineage");
                }
              }
            });
          }
        });
      });
      Promise.resolve().then(async () => {
        if (!isGovernanceLiveMode()) {
          window.__ontoExploreLatest = null;
          const hubSel = document.getElementById("ontoInstHubSelect");
          if (hubSel) { clearEl(hubSel); hubSel.hidden = true; }
          restoreAllSampleStates();
          await applyUrlStateToActivePanel(window.FdaiUrlState?.get() || {});
          return;
        }
        const initParams = window.FdaiUrlState ? window.FdaiUrlState.get() : {};
        const pid = activeGovernancePanelId();
        const initItem = selGetItem();
        if (pid === "architecture" && initParams.scope) {
          archCurrentScope = initParams.scope;
        }
        if (pid === "architecture" && (initItem || initParams.node)) {
          selectedArchNodeId = initItem || initParams.node;
        }
        if (pid === "rules" && initParams.q) {
          const inp = document.getElementById("govRuleSearch");
          if (inp) inp.value = initParams.q;
        }
        await applyUrlStateToActivePanel(initParams, false);
        const probeTask = probeGovernanceApi(pid, false);
        if (pid === "rules") {
          if (!loadedLiveFrameworks.size && typeof loadLiveFramework === "function") {
            loadLiveFramework("fw-mcsb", true);
          }
          if (!secPostureCache && typeof loadLiveSecurityPosture === "function") {
            loadLiveSecurityPosture();
          }
        }
        await probeTask;
      });
      window.addEventListener("fdai:locale-change", () => {
        const pid = activeGovernancePanelId();
        if (pid === "rules") {
          if (typeof activeRail === "string" && activeRail.startsWith("fw-")) {
            if (typeof renderFrameworkMatrix === "function") renderFrameworkMatrix(activeRail);
          } else if (typeof activeRail === "string" && activeRail.startsWith("sec-")) {
            if (typeof renderSecurityGovernanceView === "function") renderSecurityGovernanceView(activeRail);
          } else if (typeof activeRail === "string" && activeRail === "adv-waf") {
            const advPane = document.getElementById("govAdvisorWafPane");
            if (advPane && window.fdaiAdvisor && typeof window.fdaiAdvisor.loadRulesPane === "function") {
              window.fdaiAdvisor.loadRulesPane(advPane);
            }
          } else if (typeof renderRulesTable === "function") {
            renderRulesTable();
          }
          if (typeof relocateRulesFloatReopenBtn === "function") relocateRulesFloatReopenBtn();
        } else if (pid === "ontology" && isGovernanceLiveMode()) {
          const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
          const activeTab = panel?.getAttribute("data-active-graph-view") || "instance";
          if (activeTab === "instance" && typeof loadLiveOntologyExplore === "function") {
            lastOnto3ZoneSig = "";
            loadLiveOntologyExplore(liveOntologySelectedNodeId || "");
          } else if (activeTab === "knowledge" && liveOntologyGraphData && typeof renderLiveOntologyKnowledgeGraph === "function") {
            lastOntoKgSig = "";
            renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
          } else if (activeTab === "schema" && liveOntologyGraphData && typeof renderLiveOntologySchemaSvg === "function") {
            lastOntoSchemaSig = "";
            renderLiveOntologySchemaSvg(liveOntologyGraphData);
          } else if (activeTab === "semantic" && liveOntologyGraphData && typeof renderLiveOntologySemanticTriples === "function") {
            renderLiveOntologySemanticTriples(liveOntologyGraphData);
          } else if (activeTab === "lineage" && linGraphState?.data && typeof scheduleLineageRender === "function") {
            scheduleLineageRender();
          }
        } else if (pid === "documents" && typeof renderDocsTable === "function") {
          renderDocsTable();
        } else if (pid === "automation-blueprints" && typeof renderGovBlueprints === "function") {
          renderGovBlueprints();
        }
        if (typeof polishGovernanceShieldCards === "function") polishGovernanceShieldCards();
      });
    });
  })();
