    function applyLiveNeutralState(panelId, isNotMeasured) {
      const val = isNotMeasured ? "미측정" : "-";
      const meta = isNotMeasured ? "운영 집계 · 연결 대기" : "운영 집계 · 실시간 불러오는 중";
      const body = isNotMeasured
        ? "실시간 운영 데이터를 불러오지 못해 미측정 상태로 표시합니다. 연결 상태를 확인하거나 잠시 후 다시 시도하세요."
        : "최신 운영 현황 데이터를 불러오고 있습니다.";
      const msg = isNotMeasured
        ? "미측정 · 실시간 데이터를 불러올 수 없습니다."
        : "실측 데이터를 불러오는 중...";

      if (panelId === "ontology") {
        liveOntologyItems = [];
        liveOntologyTotalRes = null;
        liveOntologyLinkCnt = null;
        liveOntologyGraphData = null;
        liveLineagePayload = null;
        liveLineageTargetDetail = null;
        liveLineageSelectedId = "__all__";
        setNeutralStatPills("ontology", val, meta, body);
        setBadgeEl(document.getElementById("govOntologyIntegrityBadge"), "neutral", isNotMeasured ? "미측정 · 온톨로지 연결 대기" : "온톨로지 실시간 동기화 중...", true);
        const kgCanvas = document.getElementById("fdaiOntologyKgCanvas");
        const kgLiveSvg = document.getElementById("fdaiOntologyKgLiveSvg");
        if (kgCanvas) kgCanvas.hidden = true;
        if (kgLiveSvg) {
          kgLiveSvg.hidden = false;
          clearEl(kgLiveSvg);
          kgLiveSvg.appendChild(mkSvgEl("text", { x: "490", y: "240", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, msg));
        }
        const setT = (id, t) => { const el = document.getElementById(id); if (el) el.textContent = t; };
        setT("ontoKgInspName", val);
        setT("ontoKgInspKind", val);
        setT("ontoKgInspComm", val);
        setT("ontoKgInspDeg", val);
        clearEl(document.getElementById("ontoKgInspRels"));
        setT("ontoKgOverlayHint", msg);

        const covSum = document.getElementById("ontoInstCoverageSummary");
        if (covSum) covSum.textContent = `표시 커버리지 · ${msg}`;
        setBadgeEl(document.getElementById("ontoInstCoverageBadge"), "neutral", val, true);
        setT("ontoInstCoverageDetail", msg);
        const head = document.getElementById("ontoInst3ZoneHead");
        if (head) {
          clearEl(head);
          head.appendChild(mkEl("span", null, "유입 영역 (Incoming)"));
          head.appendChild(mkEl("span", { className: "is-center" }, "선택 중심 (실측 대기)"));
          head.appendChild(mkEl("span", null, "유출 영역 (Outgoing)"));
        }
        const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
        const instSvg = panel?.querySelector('[data-graph-view-pane="instance"] svg.graph-canvas-svg');
        if (instSvg) {
          clearEl(instSvg);
          instSvg.appendChild(mkSvgEl("text", { x: "580", y: "235", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, msg));
        }
        const schemaSvg = panel?.querySelector('[data-graph-view-pane="schema"] svg.graph-canvas-svg');
        if (schemaSvg) {
          clearEl(schemaSvg);
          schemaSvg.appendChild(mkSvgEl("text", { x: "380", y: "180", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, msg));
        }
        setT("ontoInstTimelineTitle", `시간별 상태 · 감사 타임라인 (${val})`);
        const tlEvents = panel?.querySelector(".inst-tl-events");
        if (tlEvents) {
          clearEl(tlEvents);
          tlEvents.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, msg));
        }
        const semPane = panel?.querySelector('[data-graph-view-pane="semantic"] .semantic-bands');
        if (semPane) {
          semPane.removeAttribute("data-states-loaded");
          clearEl(semPane);
          semPane.appendChild(mkEl("div", { className: "insp-card" }, msg));
        }
        const ontoGrid = panel?.querySelector("[data-onto-grid]");
        if (ontoGrid) {
          const instTree = ontoGrid.querySelector('[data-tree-mode="instance"]');
          if (instTree) { clearEl(instTree); instTree.appendChild(mkEl("div", { className: "tree-group-lbl" }, msg)); }
          const linTree = ontoGrid.querySelector('[data-tree-mode="lineage"]');
          if (linTree) { clearEl(linTree); linTree.appendChild(mkEl("div", { className: "tree-group-lbl" }, msg)); }
          const ontoInspScope = (typeof getOntologyInspectorAside === "function" ? getOntologyInspectorAside() : null) || ontoGrid;
          ["[data-ginsp-name]", "[data-ginsp-type]", "[data-ginsp-status]", "[data-ginsp-lineage]"].forEach((s) => {
            const el = ontoInspScope.querySelector(s) || ontoGrid.querySelector(s);
            if (el) el.textContent = val;
          });
          const noteEl = ontoInspScope.querySelector("[data-ginsp-note]") || ontoGrid.querySelector("[data-ginsp-note]");
          if (noteEl) noteEl.textContent = msg;
        }
        const footSpan = panel?.querySelector(".graph-canvas-foot span");
        if (footSpan) footSpan.textContent = msg;

        setT("linSourceModeMeta", msg);
        setT("linInstanceCount", val);
        setT("linShowAllFleetBtn", "전체 통합 계통");
        setBadgeEl(document.getElementById("linActiveTargetBadge"), "neutral", val, true);
        setT("linInspTitle", isNotMeasured ? "데이터 계통 미측정" : "데이터 계통 불러오는 중...");
        setT("linInspSub", msg);
        setBadgeEl(document.getElementById("linInspBadge"), "neutral", val, true);
        clearEl(document.getElementById("linInstanceList"));
        const linSvg = document.getElementById("linStageSvg");
        if (linSvg) {
          clearEl(linSvg);
          linSvg.appendChild(mkSvgEl("text", { x: "600", y: "210", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, msg));
        }
        const linBody = document.getElementById("linInspBody");
        if (linBody) { clearEl(linBody); linBody.appendChild(mkEl("p", { className: "insp-summary" }, msg)); }
        return;
      }

      if (panelId === "scope") {
        setNeutralStatPills("scope", val, meta, body);
        setBadgeEl(document.getElementById("scopePolicyBadge"), "neutral", val, true);
        const panel = document.querySelector('.panel-view[data-panel-id="scope"]');
        const tbody = panel?.querySelector("table.cs-table tbody");
        if (tbody) {
          clearEl(tbody);
          const tr = mkEl("tr");
          tr.appendChild(mkEl("td", { colspan: "5", style: "text-align:center;color:var(--cs-text-soft);padding:16px" }, msg));
          tbody.appendChild(tr);
        }
        const subSel = document.getElementById("scopeDraftSub");
        if (subSel) { clearEl(subSel); subSel.appendChild(mkEl("option", { value: "" }, isNotMeasured ? "미측정 (구독 없음)" : "실측 구독 불러오는 중...")); }
        const rgInp = document.getElementById("scopeDraftRg");
        if (rgInp) rgInp.value = "";
        scopeEntries.length = 0;
        renderScopeJson();
        return;
      }

      if (panelId === "architecture") {
        archCurrentNodes = [];
        archCurrentEdges = [];
        archNodesById = new Map();
        selectedArchNodeId = null;
        setNeutralStatPills("architecture", val, meta, body);
        setBadgeEl(document.getElementById("archSummaryBadge"), "neutral", isNotMeasured ? "미측정 (토폴로지 연결 대기)" : "실측 토폴로지 동기화 중...", true);
        const scopeSel = document.getElementById("archScopeSelect");
        if (scopeSel) { clearEl(scopeSel); scopeSel.appendChild(mkEl("option", { value: "all" }, isNotMeasured ? "미측정 (스코프 없음)" : "전체 실측 스코프 로딩 중...")); }
        const tree = document.getElementById("archTreeListHost") || document.getElementById("archGraphTree");
        if (tree) { clearEl(tree); tree.appendChild(mkEl("div", { className: "tree-group-lbl" }, msg)); }
        const svg = document.getElementById("archDynamicSvg");
        if (svg) {
          clearEl(svg);
          svg.setAttribute("viewBox", "0 0 1180 420");
          svg.appendChild(mkSvgEl("text", { x: "590", y: "210", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, msg));
        }
        const footEl = document.getElementById("archFootSummary");
        if (footEl) footEl.textContent = msg;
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

      if (panelId === "knowledge") {
        setNeutralStatPills("knowledge", val, meta, body);
        const kPanel = document.querySelector('.panel-view[data-panel-id="knowledge"]');
        if (!kPanel) return;
        kPanel.querySelectorAll(".gov-source-card").forEach((card) => {
          setBadgeEl(card.querySelector(".cs-badge"), "neutral", val, true);
          const metaSpan = card.querySelector(".wb-item-meta span");
          if (metaSpan) metaSpan.textContent = msg;
        });
        const tbody = kPanel.querySelector("table.cs-table tbody");
        if (tbody) {
          clearEl(tbody);
          const tr = mkEl("tr");
          tr.appendChild(mkEl("td", { colspan: "5", style: "text-align:center;color:var(--cs-text-soft);padding:16px" }, msg));
          tbody.appendChild(tr);
        }
        return;
      }

      if (panelId === "github") {
        setNeutralStatPills("github", val, meta, body);
        const gPanel = document.querySelector('.panel-view[data-panel-id="github"]');
        if (!gPanel) return;
        const lh = gPanel.querySelector(".wb-list-head strong");
        if (lh) lh.textContent = `연결된 GitHub 저장소 (${val})`;
        const lb = gPanel.querySelector(".wb-list-body");
        if (lb) { clearEl(lb); lb.appendChild(mkEl("div", { className: "insp-card", style: "margin:8px" }, msg)); }
        const dt = gPanel.querySelector("[data-wb-detail-title]");
        if (dt) dt.textContent = isNotMeasured ? "GitHub 연동 상태 미측정" : "GitHub 연동 상태 확인 중...";
        const ds = gPanel.querySelector("[data-wb-detail-sub]");
        if (ds) ds.textContent = msg;
        setBadgeEl(gPanel.querySelector("[data-wb-detail-badge]"), "neutral", val, true);
        const cp = document.getElementById("githubCopyShaBtn");
        if (cp) { cp.setAttribute("data-copy-text", ""); cp.hidden = true; }
        const db = gPanel.querySelector("[data-wb-detail-body]");
        if (db) db.textContent = msg;
        const tl = gPanel.querySelector(".gov-timeline-list");
        if (tl) {
          clearEl(tl);
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, val));
          li.appendChild(mkEl("span", { className: "cell-muted" }, msg));
          tl.appendChild(li);
        }
        const digEl = document.getElementById("githubReadmeDigest");
        if (digEl) digEl.textContent = val;
        const maskEl = document.getElementById("githubMaskingStatus");
        if (maskEl) maskEl.textContent = val;
        return;
      }

      if (panelId === "gitlab" || panelId === "azure-devops") {
        setNeutralStatPills(panelId, val, meta, body);
        const cardBadge = document.querySelector(`.panel-view[data-panel-id="${panelId}"] section.surface-card .card-head .cs-badge`);
        setBadgeEl(cardBadge, "neutral", isNotMeasured ? "미측정 · API 연결 대기" : "연동 상태 확인 중...", true);
        return;
      }

      if (panelId === "documents") {
        DOCS.length = 0;
        selectedDocId = "";
        docsLiveStatusText = msg;
        setNeutralStatPills("documents", val, meta, body);
        document.querySelectorAll("#govDocWorkbench [data-doc-col] .gov-rail-count").forEach((c) => { c.textContent = "-"; });
        renderDocsTable();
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
      if (!panelId || window.fdaiCriteria?.has(panelId) || neutralizedLivePanels.has(panelId) || panelStates.has(panelId)) return;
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
      if (isGovChatActive()) return false;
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
      if (pid === "rules") return;
      const allowAutoOpen = canAutoOpenDeepLinkInspector(pid, itemId, options);

      if (pid === "ontology") {
        const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
        if (itemId.startsWith("kg:")) {
          const nid = itemId.slice(3);
          panel?.querySelector('[data-graph-view-btn="knowledge"]')?.click();
          if (!liveOntologyGraphData) await probeLiveOntologyGraph();
          if (liveOntologyGraphData) {
            liveKgSelectedId = nid;
            renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
            const g = document.querySelector(`#fdaiOntologyKgLiveSvg [data-kg-live-node="${CSS.escape(nid)}"]`);
            if (g) selFocusEl(g);
          }
          return;
        }
        if (itemId.startsWith("lin:")) {
          const rid = itemId.slice(4);
          panel?.querySelector('[data-graph-view-btn="lineage"]')?.click();
          await ensureOntologyTabHydrated("lineage");
          const btn = document.querySelector(`#linInstanceList [data-lin-live-pick="${CSS.escape(rid)}"]`);
          if (btn) {
            btn.click();
            selFocusEl(btn);
          }
          return;
        }
        if (itemId.startsWith("schema:")) {
          const targetType = itemId.slice(7).trim();
          if (targetType) liveSchemaCenterId = targetType;
          panel?.querySelector('[data-graph-view-btn="schema"]')?.click();
          await ensureOntologyTabHydrated("schema");
          if (liveOntologyGraphData) renderLiveOntologySchemaSvg(liveOntologyGraphData);
          return;
        }
        const curRootId = String(window.__ontoExploreLatest?.root?.id || "");
        const instSvg = panel?.querySelector('[data-graph-view-pane="instance"] svg.graph-canvas-svg');
        const alreadyRenderedTarget = curRootId && (curRootId === itemId || curRootId.endsWith(`/${itemId}`)) && instSvg && instSvg.childElementCount > 1;
        if (!alreadyRenderedTarget) {
          await loadLiveOntologyExplore(itemId);
        }
        const treeBtn = panel?.querySelector(`[data-tree-mode="instance"] [data-gnode-id="${CSS.escape(itemId)}"]`);
        if (treeBtn) selFocusEl(treeBtn);
        return;
      }

      if (pid === "scope") {
        let row = document.querySelector(`.panel-view[data-panel-id="scope"] [data-scope-item="${CSS.escape(itemId)}"]`)
          || document.querySelector(`.panel-view[data-panel-id="scope"] [data-scope-item="${CSS.escape(`scope:${itemId}`)}"]`);
        if (!row && typeof window.__govRenderScopeRows === "function") {
          const search = document.getElementById("govScopeSearch");
          const previousSearch = search?.value || "";
          if (search) search.value = "";
          window.__govScopeLimit = 200;
          window.__govRenderScopeRows();
          row = document.querySelector(`.panel-view[data-panel-id="scope"] [data-scope-item="${CSS.escape(itemId)}"]`)
            || document.querySelector(`.panel-view[data-panel-id="scope"] [data-scope-item="${CSS.escape(`scope:${itemId}`)}"]`);
          if (row) window.FdaiUrlState?.set({ q: null });
          else {
            if (search) search.value = previousSearch;
            window.__govRenderScopeRows();
          }
        }
        if (row) {
          row.closest("tbody")?.querySelectorAll("tr").forEach((tr) => tr.classList.toggle("gov-scope-row-selected", tr === row));
          selFocusEl(row);
        }
        return;
      }

      if (pid === "architecture") {
        let matchedId = typeof resolveArchTargetNodeId === "function"
          ? resolveArchTargetNodeId(itemId, archLastPayload)
          : (archNodesById.has(itemId) ? itemId : "");
        if (!matchedId && window.__archLastFetchedItem !== itemId) {
          window.__archLastFetchedItem = itemId;
          panelStates.delete("architecture");
          await probeGovernanceApi("architecture", true);
          if (seq !== governanceSelectionSeq || epoch !== governanceDataEpoch || pid !== activeGovernancePanelId()) return;
          matchedId = typeof resolveArchTargetNodeId === "function"
            ? resolveArchTargetNodeId(itemId, archLastPayload)
            : (archNodesById.has(itemId) ? itemId : "");
        }
        if (matchedId && archNodesById.has(matchedId)) {
          if (allowAutoOpen) markDeepLinkAutoOpened(pid, itemId);
          selectArchNode(matchedId, {
            updateUrl: false,
            openInspector: allowAutoOpen,
            scrollCanvas: true,
            highlightFocus: true,
            focusContainerId: archLastPayload?.focused_container_id || ""
          });
        }
        return;
      }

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

      if (pid === "automation-blueprints") {
        if (typeof GOV_BLUEPRINTS !== "undefined" && Array.isArray(GOV_BLUEPRINTS)) {
          const norm = itemId.toLowerCase();
          const hit = GOV_BLUEPRINTS.find((b) =>
            String(b.id || "").toLowerCase() === norm
            || String(b.titleKo || "").toLowerCase().includes(norm)
            || String(b.scope || "").toLowerCase().includes(norm)
          );
          if (hit) {
            const stSel = document.getElementById("govBpStateFilter");
            if (stSel && stSel.value !== "all" && stSel.value !== hit.state) {
              stSel.value = "all";
              if (window.FdaiUrlState) window.FdaiUrlState.set({ state: null });
            }
            const qInp = document.getElementById("govBpSearchInput");
            if (qInp && qInp.value && !document.querySelector(`#govBpCardGrid [data-bp-id="${CSS.escape(hit.id)}"]`)) {
              qInp.value = "";
              if (window.FdaiUrlState) window.FdaiUrlState.set({ q: null });
            }
            selectedGovBpId = hit.id;
            if (typeof renderGovBlueprints === "function") renderGovBlueprints();
            const cardEl = document.querySelector(`#govBpCardGrid [data-bp-id="${CSS.escape(hit.id)}"]`);
            if (cardEl) {
              selFocusEl(cardEl);
              if (allowAutoOpen && typeof openGovBlueprintDrawer === "function") {
                markDeepLinkAutoOpened(pid, itemId);
                openGovBlueprintDrawer(hit, cardEl, { userGesture: false });
              }
            }
          }
        }
        return;
      }

      if (pid === "knowledge") {
        const findRow = () => document.querySelector(`.panel-view[data-panel-id="knowledge"] [data-knowledge-item="${CSS.escape(itemId)}"]`)
          || document.querySelector(`.panel-view[data-panel-id="knowledge"] [data-knowledge-item="${CSS.escape(`knowledge:${itemId}`)}"]`);
        let row = findRow();
        if (!row && typeof window.__govRenderKnowledgeRows === "function") {
          const search = document.getElementById("govKnowledgeSearch");
          const source = document.getElementById("govKnowledgeSrcFilter");
          const previousSearch = search?.value || "";
          const previousSource = source?.value || "all";
          if (search) search.value = "";
          if (source) source.value = "all";
          window.__govRenderKnowledgeRows();
          row = findRow();
          if (row) window.FdaiUrlState?.set({ q: null });
          else {
            if (search) search.value = previousSearch;
            if (source) source.value = previousSource;
            window.__govRenderKnowledgeRows();
          }
        }
        if (row) {
          row.closest("tbody")?.querySelectorAll("tr").forEach((tr) => tr.classList.toggle("is-selected", tr === row));
          selFocusEl(row);
        }
        return;
      }

      if (pid === "github") {
        const key = itemId.startsWith("github:") ? itemId.slice(7) : itemId;
        const btn = document.querySelector(`.panel-view[data-panel-id="github"] [data-wb-source-id="${CSS.escape(key)}"]`)
          || document.querySelector(`.panel-view[data-panel-id="github"] [data-wb-title="${CSS.escape(key)}"]`);
        if (btn) {
          btn.click();
          selFocusEl(btn);
        }
        return;
      }

      if (pid === "gitlab" || pid === "azure-devops") {
        const card = document.querySelector(`.panel-view[data-panel-id="${pid}"] section.surface-card`);
        if (card) selFocusEl(card);
        return;
      }

      if (pid === "documents") {
        const doc = DOCS.find((d) => d.id === itemId || (d.onto || []).includes(itemId) || d.name === itemId);
        if (doc) {
          selectedDocId = doc.id;
          activeDocCol = "all";
          const search = document.getElementById("govDocSearch");
          const q = (search?.value || "").trim().toLowerCase();
          const text = [doc.name, doc.collection, hCollection(doc.collection), ...(doc.onto || [])].join(" ").toLowerCase();
          if (q && !text.includes(q)) {
            if (search) search.value = "";
            window.FdaiUrlState?.set({ q: null });
          }
          docVisibleLimit = Math.max(docVisibleLimit, DOCS.length);
          renderDocsTable();
          const row = document.querySelector(`#govDocTbody [data-select-doc="${CSS.escape(doc.id)}"]`);
          if (row) selFocusEl(row);
        }
      }
    }

    async function probeGovernanceApi(panelId, forceRefresh, opts) {
      if (panelId === "rules") return; // governance/scripts/rules loads its own data
      if (window.fdaiCriteria?.has(panelId)) return window.fdaiCriteria.refresh(panelId, forceRefresh, opts); // governance/scripts/criteria
      const fromPulse = Boolean(opts && opts.fromPulse);
      const live = window.fdaiV1Live;
      const reqSeq = (govPanelProbeSeq.get(panelId) || 0) + 1;
      govPanelProbeSeq.set(panelId, reqSeq);
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      let url = PANEL_API_MAP[panelId];
      if (panelId === "architecture") {
        const urlScope = window.FdaiUrlState ? window.FdaiUrlState.getParam("scope", "") : "";
        const scopeParam = urlScope || (archCurrentScope && archCurrentScope !== "all" ? archCurrentScope : "all");
        archCurrentScope = scopeParam || "all";
        const itemParam = selGetItem() || (window.FdaiUrlState ? window.FdaiUrlState.getParam("node", "") : "");
        window.__archLastFetchedItem = itemParam || "";
        const qs = new URLSearchParams();
        if (archCurrentScope !== "all") qs.set("scope", archCurrentScope);
        if (itemParam) qs.set("item", itemParam);
        const qStr = qs.toString();
        url = qStr ? `/api/v1/governance/architecture?${qStr}` : "/api/v1/governance/architecture";
      }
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
        if (panelId === "ontology" && panelStates.get(panelId) === "measured") {
          const activeOntoTab = panel?.getAttribute("data-active-graph-view") || "instance";
          if (activeOntoTab !== "instance" && typeof ensureOntologyTabHydrated === "function") {
            await ensureOntologyTabHydrated(activeOntoTab);
          }
        }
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
          if (panelId === "ontology") {
            hydrateLiveOntology(payload);
            if (panel) panel.setAttribute("aria-busy", "false");
            const activeOntoTab = panel?.getAttribute("data-active-graph-view") || "instance";
            void Promise.all([
              probeLiveOntologyStates(),
              probeLiveLineageSummary(),
              (activeOntoTab !== "instance" ? ensureOntologyTabHydrated(activeOntoTab) : Promise.resolve())
            ]).catch(() => {});
          }
          else if (panelId === "scope") hydrateLiveScope(payload);
          else if (panelId === "architecture") hydrateLiveArchitecture(payload);
          else if (panelId === "promotion-gates") govActionControls.hydrate(payload);
          else if (panelId === "workflow-builder") hydrateLiveWorkflows(payload);
          else if (panelId === "automation-blueprints") {
            if (typeof hydrateLiveBlueprints === "function") hydrateLiveBlueprints(payload);
          }
          else if (panelId === "knowledge" || panelId === "github" || panelId === "gitlab" || panelId === "azure-devops") {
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
          const reasonMsg = (res?.data && (res.data.reason || res.data.error)) || (isHttpErr ? `HTTP ${res?.status || "연결 끊김"}` : "실측 원장 미연결");
          setGovPanelInlineNotice(
            panelId,
            isHttpErr ? "error" : "degraded",
            isHttpErr ? "거버넌스 실측 API 응답을 불러오지 못했습니다" : "실측 원장(DB/API) 미연결 · 안전 대기 상태",
            `원인: ${reasonMsg} · 데이터 부재 시 0이나 예제 값으로 대체하지 않습니다.`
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
