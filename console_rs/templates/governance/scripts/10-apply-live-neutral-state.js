// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    function applyLiveNeutralState(panelId, isNotMeasured) {
      const val = isNotMeasured ? "미측정" : "-";
      const meta = isNotMeasured ? "운영 집계 · 연결 대기" : "운영 집계 · 실시간 불러오는 중";
      const body = isNotMeasured
        ? "실시간 운영 데이터를 불러오지 못해 미측정 상태로 표시합니다. 연결 상태를 확인하거나 잠시 후 다시 시도하세요."
        : "최신 운영 현황 데이터를 불러오고 있습니다.";
      const msg = isNotMeasured
        ? "미측정 · 실시간 데이터를 불러올 수 없습니다."
        : "실측 데이터를 불러오는 중...";

      if (panelId === "scope") {
        resetScope(isNotMeasured);
        return;
      }

      if (panelId === "promotion-gates") {
        govActionControls.hydrate(isNotMeasured ? null : undefined);
        return;
      }

      if (panelId === "workflow-builder") {
        if (localWorkflowDraftActive) return;
        LIVE_WF_TEMPLATES = {};
        const sel = document.getElementById("wfTemplateSelect");
        if (sel) { clearEl(sel); sel.appendChild(mkEl("option", { value: "" }, isNotMeasured ? "미측정 (워크플로 없음)" : "실측 워크플로 불러오는 중...")); }
        const set = (id, t) => { const el = document.getElementById(id); if (el) el.textContent = t; };
        set("wfActiveName", isNotMeasured ? "미측정" : "실측 워크플로 불러오는 중...");
        setBadgeEl(document.getElementById("wfModeBadge"), "neutral", "관찰 전용 잠금", true);
        setBadgeEl(document.getElementById("wfDryRunBadge"), "neutral", val, true);
        renderGovCodeHost("wfYamlPreview", `# ${msg}`, "yaml", "워크플로 YAML 정의", "360px");
        showWfValidation("");
        const stepList = document.getElementById("wfStepTreeList");
        if (stepList) { clearEl(stepList); stepList.appendChild(mkEl("div", { className: "tree-group-lbl" }, msg)); }
        const wfSvg = document.getElementById("wfDynamicSvg");
        if (wfSvg) {
          clearEl(wfSvg);
          wfSvg.setAttribute("viewBox", "0 0 960 220");
          wfSvg.appendChild(mkSvgEl("text", { x: "480", y: "114", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, msg));
        }
        const panel = document.querySelector('.panel-view[data-panel-id="workflow-builder"]');
        ["[data-ginsp-name]", "[data-ginsp-type]", "[data-ginsp-status]", "[data-ginsp-lineage]"].forEach((s) => {
          const el = panel?.querySelector(s);
          if (el) el.textContent = val;
        });
        const noteEl = panel?.querySelector("[data-ginsp-note]");
        if (noteEl) noteEl.textContent = msg;
        return;
      }

      if (["knowledge", "documents", "repositories"].includes(panelId)) {
        clearKnowledgeScreen(panelId, isNotMeasured);
        return;
      }

      if (panelId === "automation-blueprints") {
        if (typeof applyGovBlueprintsNeutralState === "function") {
          applyGovBlueprintsNeutralState(isNotMeasured);
        }
        return;
      }
    }

    function ensurePanelLiveNeutralized(panelId) {
      if (!panelId || panelId === "architecture" || panelId === "ontology" || window.fdaiCriteria?.has(panelId) || neutralizedLivePanels.has(panelId) || panelStates.has(panelId)) return;
      neutralizedLivePanels.add(panelId);
      applyLiveNeutralState(panelId, false);
    }

    function applyActiveLiveNeutralState() {
      const subSel = document.querySelector("select[data-sub-filter]");
      if (subSel) {
        clearEl(subSel);
        subSel.appendChild(mkEl("option", { value: "all" }, "구독: 실측 스코프 확인 중..."));
      }
      const activePid = activeGovernancePanelId();
      ensurePanelLiveNeutralized(activePid);
      renderLiveBadgeWithPulse(activePid, "loading", "");
    }

    /* ── 9d. Universal Deep-Link Selection (?item=<id>) for All 13 Panels ──── */
    let lastPulseGraphRefreshMs = 0;
    const govAppliedDeepLinkKeys = new Set();
    const govDismissedDeepLinkKeys = new Set();
    const panelPayloadSig = new Map();

    function isGovChatActive() {
      if (typeof window.fdaiIsChatOpen === "function" && window.fdaiIsChatOpen()) return true;
      try {
        const chatParam = (new URLSearchParams(location.search || "").get("chat") || "").trim();
        if (chatParam && chatParam !== "0" && chatParam !== "false") return true;
      } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
      const sb = document.getElementById("fdaiChatSidebar");
      return Boolean(sb && !sb.hidden);
    }

    function canAutoOpenDeepLinkInspector(pid, itemId, opts) {
      if (!pid || !itemId) return false;
      if (opts && opts.fromPulse) return false;
      if (isGovChatActive() || govDrawerIsMarkedClosed()) return false;
      if (typeof window.fdaiIsDeepLinkInspectorSuppressed === "function" && window.fdaiIsDeepLinkInspectorSuppressed(pid, itemId)) {
        return false;
      }
      const key = `${pid}::${itemId}`;
      if (govDismissedDeepLinkKeys.has(key)) return false;
      if (!opts?.fromPopstate && govAppliedDeepLinkKeys.has(key)) return false;
      return true;
    }

    function markDeepLinkAutoOpened(pid, itemId) {
      if (pid && itemId) govAppliedDeepLinkKeys.add(`${pid}::${itemId}`);
    }

    function markGovDeepLinkDismissed(pid, itemId) {
      const cleanPid = String(pid || activeGovernancePanelId() || "").trim();
      const sp = (() => { try { return new URLSearchParams(location.search || ""); } catch (_e) { return null; } })();
      const cleanItem = String(itemId || selGetItem() || (sp ? (sp.get("rule") || sp.get("node") || sp.get("target") || "") : "") || "").trim();
      if (cleanPid && cleanItem) {
        govDismissedDeepLinkKeys.add(`${cleanPid}::${cleanItem}`);
        govAppliedDeepLinkKeys.add(`${cleanPid}::${cleanItem}`);
        if (typeof window.fdaiMarkDeepLinkInspectorDismissed === "function") {
          try { window.fdaiMarkDeepLinkInspectorDismissed(cleanPid, cleanItem); } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
        }
      }
    }

    function computeGovPayloadSig(payload) {
      if (!payload) return "";
      try {
        return JSON.stringify(payload);
      } catch (_e) {
        return "";
      }
    }

    async function applyDeepLinkSelection(panelId, explicitItemId, opts) {
      const options = opts && typeof opts === "object" ? opts : {};
      if (options.fromPulse) return;
      const seq = ++governanceSelectionSeq;
      const epoch = governanceDataEpoch;
      const itemId = explicitItemId != null ? String(explicitItemId).trim() : selGetItem();
      if (!itemId) return;
      const pid = panelId || activeGovernancePanelId();
      if (pid === "rules" || pid === "ontology") return; // these screens open the item of the address themselves
      const allowAutoOpen = canAutoOpenDeepLinkInspector(pid, itemId, options);

      if (pid === "scope" || pid === "architecture") return; // These screens open the linked item themselves.

      if (pid === "workflow-builder") {
        if (localWorkflowDraftActive) return;
        const sel = document.getElementById("wfTemplateSelect");
        let wfKey = itemId;
        let nodeSlug = "";
        if (itemId.startsWith("wf:")) {
          const rest = itemId.slice(3);
          const lastColon = rest.lastIndexOf(":");
          if (lastColon > 0) {
            wfKey = rest.slice(0, lastColon);
            nodeSlug = rest.slice(lastColon + 1);
          } else {
            wfKey = rest;
          }
        }
        if (sel) {
          const opt = Array.from(sel.options).find((o) => o.value === wfKey || o.value.includes(wfKey) || (o.textContent || "").includes(wfKey));
          if (opt) {
            sel.value = opt.value;
            applyWfTemplate(opt.value);
            selFocusEl(sel);
          }
        }
        const stepMatch = /^step-(\d+)$/.exec(nodeSlug);
        if (stepMatch && Number(stepMatch[1]) <= wfStudioState.steps.length) {
          wfStudioState.selectedIdx = Number(stepMatch[1]) - 1;
          syncWorkflowStudioUi(false, false);
          if (allowAutoOpen) {
            markDeepLinkAutoOpened(pid, itemId);
            govOpenAddressedDrawer("wfStepInspector");
          }
          return;
        }
        if (nodeSlug) {
          const wfPanel = document.querySelector('.panel-view[data-panel-id="workflow-builder"]');
          const matchNode = Array.from(wfPanel?.querySelectorAll("svg g.graph-node, .graph-tree .tree-node-btn") || []).find((el) => {
            const slug = (el.getAttribute("data-gnode-name") || "").replace(/[^a-zA-Z0-9가-힣]+/g, "-").replace(/^-|-$/g, "").slice(0, 32);
            return slug === nodeSlug;
          });
          if (matchNode) selFocusEl(matchNode);
        }
        return;
      }

      if (pid === "automation-blueprints") return; // 10d-automation-blueprints.js opens the linked item itself.
    }

    async function probeGovernanceApi(panelId, forceRefresh, opts) {
      if (panelId === "rules") return; // governance/scripts/rules loads its own data
      if (panelId === "ontology") return window.fdaiOntologyScreen?.refresh(forceRefresh); // governance/scripts/ontology
      if (panelId === "architecture") return window.fdaiSystemMap.refresh(forceRefresh, opts); // governance/scripts/system-map
      if (window.fdaiCriteria?.has(panelId)) return window.fdaiCriteria.refresh(panelId, forceRefresh, opts); // governance/scripts/criteria
      const fromPulse = Boolean(opts && opts.fromPulse);
      const live = window.fdaiV1Live;
      const reqSeq = (govPanelProbeSeq.get(panelId) || 0) + 1;
      govPanelProbeSeq.set(panelId, reqSeq);
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      let url = PANEL_API_MAP[panelId];
      if (panelId === "promotion-gates") govActionControls.load();
      if (!fromPulse) ensurePanelLiveNeutralized(panelId);
      if (!live || typeof live.fetchJson !== "function" || !url) {
        if (fromPulse) return;
        applyLiveNeutralState(panelId, true);
        setGovPanelInlineNotice(
          panelId,
          "degraded",
          "실측 거버넌스 API 클라이언트를 사용할 수 없습니다",
          "로컬 또는 업스트림 연결이 준비되면 다시 시도하세요."
        );
        updateLiveStatusBadge(panelId, "not-measured", "");
        return;
      }
      if (!forceRefresh && panelStates.has(panelId)) {
        updateLiveStatusBadge(panelId, panelStates.get(panelId), panelSources.get(panelId));
        checkGovSnapshotFreshness(panelId, null);
        if (panelId === activeGovernancePanelId()) {
          await applyUrlStateToActivePanel(window.FdaiUrlState?.get() || {}, !fromPulse, { fromPulse });
        }
        return;
      }
      if (panel && !fromPulse) panel.setAttribute("aria-busy", "true");
      try {
        const res = await govFetchAbortable(`panel:${panelId}`, url);
        if (res?.aborted || reqSeq !== govPanelProbeSeq.get(panelId)) return;
        const rawBody = res && res.ok && res.data ? res.data : null;
        const state = rawBody && rawBody.measurement_state ? rawBody.measurement_state : "not-measured";
        const src = rawBody && rawBody.source ? rawBody.source : "";
        const effectivePayload = rawBody && rawBody.data ? rawBody.data : null;
        if ((state === "measured" || state === "partial") && effectivePayload) {
          const nextSig = computeGovPayloadSig(effectivePayload);
          panelStates.set(panelId, state);
          panelSources.set(panelId, src);
          panelLastFetchedAt.set(panelId, Date.now());
          if (panel) {
            panel.setAttribute("data-live-measurement-state", state);
            if (src) panel.setAttribute("data-live-source", src);
          }
          if (fromPulse && nextSig && panelPayloadSig.get(panelId) === nextSig) {
            updateLiveStatusBadge(panelId, state, src);
            return;
          }
          if (nextSig) panelPayloadSig.set(panelId, nextSig);
          setGovPanelInlineNotice(panelId, "clear");
          const payload = effectivePayload;
          if (panelId === "scope") hydrateLiveScope(payload);
          else if (panelId === "promotion-gates") govActionControls.hydrate(payload);
          else if (panelId === "workflow-builder") hydrateLiveWorkflows(payload);
          else if (panelId === "automation-blueprints") {
            if (typeof hydrateLiveBlueprints === "function") hydrateLiveBlueprints(payload);
          }
          else if (panelId === "knowledge" || panelId === "repositories") {
            hydrateLiveKnowledge(payload);
          }
          else if (panelId === "documents") hydrateLiveDocuments(payload);
          checkGovSnapshotFreshness(panelId, payload);
          if (panelId === activeGovernancePanelId()) {
            await applyUrlStateToActivePanel(window.FdaiUrlState?.get() || {}, !fromPulse, { fromPulse });
          }
        } else if (!fromPulse) {
          panelStates.set(panelId, state);
          panelSources.set(panelId, src);
          if (panel) {
            panel.setAttribute("data-live-measurement-state", state);
            if (src) panel.setAttribute("data-live-source", src);
          }
          applyLiveNeutralState(panelId, true);
          const isHttpErr = !res || !res.ok;
          setGovPanelInlineNotice(
            panelId,
            isHttpErr ? "error" : "degraded",
            "저장된 자료를 읽지 못했습니다. 문제가 없다는 뜻이 아닙니다",
            govReadFailureText(res?.data?.reason || (res?.ok ? "" : res?.status === 401 || res?.status === 403 ? "authentication" : ""))
          );
        }
        updateLiveStatusBadge(panelId, state, src);
      } catch (_err) {
        if (typeof window.__fdaiReportDiag === "function") window.__fdaiReportDiag("governance", _err);
        if (reqSeq !== govPanelProbeSeq.get(panelId)) return;
        if (fromPulse) return;
        applyLiveNeutralState(panelId, true);
        setGovPanelInlineNotice(
          panelId,
          "degraded",
          "실측 데이터 조회 중 일시적인 오류가 발생했습니다",
          "네트워크 또는 데이터베이스 연결 상태를 확인한 뒤 다시 시도하세요."
        );
        updateLiveStatusBadge(panelId, "not-measured", "");
      } finally {
        if (panel && !fromPulse && reqSeq === govPanelProbeSeq.get(panelId)) {
          panel.setAttribute("aria-busy", "false");
        }
      }
    }

    function activeGovernancePanelId() {
      const active = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      return active ? active.getAttribute("data-panel-id") : "rules";
    }

    function syncActiveGovernancePanelApi(forceRefresh) {
      const pid = activeGovernancePanelId();
      if (pid) probeGovernanceApi(pid, Boolean(forceRefresh));
    }

    /* ── 10. Real-Time Live Pulse Subscription (/api/v1/live/pulse SSE, Stabilized, Watchdog & Background-Aware) ─ */
