    function applyLiveNeutralState(panelId, isNotMeasured) {
      const val = isNotMeasured ? "미측정" : "-";
      const meta = isNotMeasured ? "운영 집계 · 연결 대기" : "운영 집계 · 실시간 불러오는 중";
      const body = isNotMeasured
        ? "실시간 운영 데이터를 불러오지 못해 미측정 상태로 표시합니다. 연결 상태를 확인하거나 잠시 후 다시 시도하세요."
        : "최신 운영 현황 데이터를 불러오고 있습니다.";
      const msg = isNotMeasured
        ? "미측정 · 실시간 데이터를 불러올 수 없습니다."
        : "실측 데이터를 불러오는 중...";

      if (panelId === "rules") {
        RULES.length = 0;
        rulesSourceMode = "live";
        rulesLiveTotal = null;
        rulesLiveActive = null;
        rulesLiveCollected = null;
        rulesLiveSecurity = null;
        rulesLiveSubShield = null;
        rulesLiveLockedMandatory = null;
        rulesLiveMandatoryTotal = null;
        rulesLiveEnabledTotal = null;
        rulesLiveDisabledTotal = null;
        rulesLiveStatusText = isNotMeasured ? "미측정 · 운영 규칙 원장 연결 대기" : "실측 운영 규칙 불러오는 중...";
        selectedRuleId = "";
        const tabSecEl = document.getElementById("govTabCountSecurity");
        if (tabSecEl) { tabSecEl.textContent = "-"; tabSecEl.hidden = true; }
        ["govFwCountMcsb", "govFwCountCaf", "govFwCountWara", "govFwCountMsrc", "govFwCountWaf"].forEach((id) => {
          const el = document.getElementById(id);
          if (el) el.textContent = "-";
        });
        renderRulesTable();
        if (activeRail.startsWith("fw-")) {
          loadedLiveFrameworks.delete(activeRail);
          renderFrameworkMatrix(activeRail);
        }
        return;
      }

      if (panelId === "trust-routing") {
        setNeutralStatPills("trust-routing", val, meta, body);
        const panel = document.querySelector('.panel-view[data-panel-id="trust-routing"]');
        if (!panel) return;
        panel.setAttribute("aria-busy", String(!isNotMeasured));
        const title = panel.querySelector(".card-title");
        if (title) title.textContent = isNotMeasured ? "T0 · T1 · T2 통합 처리 비율 (미측정)" : "T0 · T1 · T2 통합 처리 비율 (실측 불러오는 중...)";
        const desc = document.getElementById("trustCardDesc");
        if (desc) desc.textContent = msg;
        setBadgeEl(panel.querySelector(".card-head .cs-badge"), "neutral", val, true);
        const bar = panel.querySelector(".gov-stack-bar");
        if (bar) {
          bar.setAttribute("aria-label", msg);
          bar.querySelectorAll(".gov-stack-seg").forEach((seg) => {
            seg.style.width = "0%";
            seg.setAttribute("data-ut-tip", msg);
          });
        }
        const leg = document.getElementById("trustStackLegend");
        if (leg) { clearEl(leg); leg.appendChild(mkEl("span", { className: "cell-muted" }, msg)); }
        const domBox = document.getElementById("trustDomainBreakdown");
        if (domBox) {
          clearEl(domBox);
          domBox.appendChild(mkEl("div", { className: "insp-title" }, "운영 대상 · 도메인별 T0 / T1 / T2 실측 분해"));
          domBox.appendChild(mkEl("p", { className: "insp-summary", style: "margin:0" }, msg));
        }
        const tbody = panel.querySelector("table.cs-table tbody");
        if (tbody) {
          clearEl(tbody);
          const tr = mkEl("tr");
          tr.appendChild(mkEl("td", { colspan: "5", style: "text-align:center;color:var(--cs-text-soft);padding:16px" }, msg));
          tbody.appendChild(tr);
        }
        panel.querySelectorAll("aside.wb-col-inspector .insp-kv strong").forEach((s) => { s.textContent = val; });
        const askSpan = document.querySelector("#trustAskAbstainBtn span");
        if (askSpan) askSpan.textContent = "라우팅 판단 이력 질의";
        return;
      }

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

      if (panelId === "blast-radius") {
        lastBlastPayload = null;
        setNeutralStatPills("blast-radius", val, meta, body);
        const panel = document.querySelector('.panel-view[data-panel-id="blast-radius"]');
        if (!panel) return;
        setBadgeEl(document.getElementById("blastToolbarBadge"), "neutral", isNotMeasured ? "미측정 · 7대 안전장치 대기" : "실측 영향 반경 분석 중...", true);
        const b1 = panel.querySelector('[data-hop-btn="1"]');
        const b2 = panel.querySelector('[data-hop-btn="2"]');
        const b3 = panel.querySelector('[data-hop-btn="3"]');
        if (b1) b1.textContent = `1-Hop (${val})`;
        if (b2) b2.textContent = `2-Hop (${val})`;
        if (b3) b3.textContent = `3-Hop (${val})`;
        const foot = document.getElementById("blastCanvasFoot");
        if (foot) foot.textContent = "7대 안전장치: 중지 조건 · 검증된 롤백 · 영향 반경 한도 · 사전 점검 · 잠금 · 멱등키 · 2단계 운영 기록";
        const listHost = panel.querySelector("#blastTargetListHost") || panel.querySelector(".graph-tree");
        if (listHost) { clearEl(listHost); listHost.appendChild(mkEl("div", { className: "tree-group-lbl" }, msg)); }
        const svg = panel.querySelector("svg.graph-canvas-svg");
        if (svg) {
          clearEl(svg);
          svg.appendChild(mkSvgEl("text", { x: "380", y: "170", "text-anchor": "middle", "font-size": "13", fill: "var(--cs-text-soft)" }, msg));
        }
        ["[data-ginsp-name]", "[data-ginsp-type]", "[data-ginsp-status]", "[data-ginsp-lineage]"].forEach((s) => {
          const el = panel.querySelector(s);
          if (el) el.textContent = val;
        });
        const noteEl = panel.querySelector("[data-ginsp-note]");
        if (noteEl) noteEl.textContent = msg;
        const hilLink = panel.querySelector('a[href="/operations/hil-queue"] span');
        if (hilLink) hilLink.textContent = "관련 승인 대기열 보기";
        const lbl = document.getElementById("govBlastListLabel");
        if (lbl) lbl.textContent = val;
        const cnt = document.getElementById("govBlastListCount");
        if (cnt) cnt.textContent = val;
        const tbody = document.querySelector("#tbl-blast-affected tbody");
        if (tbody) {
          clearEl(tbody);
          const tr = mkEl("tr", { "data-blast-hop": "1" });
          tr.appendChild(mkEl("td", { colspan: "5", style: "text-align:center;color:var(--cs-text-soft);padding:16px" }, msg));
          tbody.appendChild(tr);
        }
        return;
      }

      if (panelId === "promotion-gates") {
        setNeutralStatPills("promotion-gates", val, meta, body);
        Object.keys(PROMOS).forEach((k) => { delete PROMOS[k]; });
        const allBtn = document.querySelector('[data-promo-filter="all"]');
        if (allBtn) allBtn.textContent = `전체 (${val})`;
        const listEl = document.getElementById("govPromoList");
        if (listEl) { clearEl(listEl); listEl.appendChild(mkEl("div", { className: "insp-card" }, msg)); }
        const n = document.getElementById("promoDetailName");
        if (n) n.textContent = isNotMeasured ? "승격 심사 미측정" : "승격 심사 불러오는 중...";
        setBadgeEl(document.getElementById("promoDetailBadge"), "neutral", val, true);
        clearEl(document.getElementById("promoChecklist"));
        setGovInspectorTitle(n?.closest("aside"), n?.textContent);
        setGovInspectorSummary(n?.closest("aside"), msg);
        const hist = document.getElementById("promoAuditHistory");
        if (hist) {
          clearEl(hist);
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, isNotMeasured ? "감사 이력 미측정" : "감사 이력 불러오는 중..."));
          li.appendChild(mkEl("span", { className: "cell-muted" }, msg));
          hist.appendChild(li);
        }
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
      if (!panelId || !isGovernanceLiveMode() || neutralizedLivePanels.has(panelId) || panelStates.has(panelId)) return;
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

    function applyAllLiveNeutralStates() {
      neutralizedLivePanels.clear();
      applyActiveLiveNeutralState();
    }

    function restoreAllSampleStates() {
      // 1. Header subscription filter
      const subSel = document.querySelector("select[data-sub-filter]");
      if (subSel && SAMPLE_SUB_OPTIONS.length) {
        clearEl(subSel);
        SAMPLE_SUB_OPTIONS.forEach((o) => subSel.appendChild(mkEl("option", { value: o.value }, o.text)));
      }

      // 2. Restore static Sample DOM snapshots
      const restoreSel = (key, selector) => {
        if (!Object.prototype.hasOwnProperty.call(SAMPLE_DOM_SNAPSHOTS, key)) return;
        const node = document.querySelector(selector);
        if (node && Array.isArray(SAMPLE_DOM_SNAPSHOTS[key])) {
          node.replaceChildren(...SAMPLE_DOM_SNAPSHOTS[key].map((c) => c.cloneNode(true)));
        }
      };
      const restoreAttr = (key, selector) => {
        const bag = SAMPLE_DOM_SNAPSHOTS[key];
        const node = document.querySelector(selector);
        if (!bag || !node) return;
        Object.keys(bag).forEach((a) => {
          if (bag[a] != null) node.setAttribute(a, bag[a]);
        });
      };
      [
        "trust-routing", "ontology", "scope", "blast-radius", "promotion-gates",
        "knowledge", "github", "gitlab", "azure-devops", "documents"
      ].forEach((pid) => {
        restoreSel(`stat:${pid}`, `.panel-view[data-panel-id="${pid}"] .stat-strip`);
      });
      const ghEmptyEl = document.getElementById("githubEmptyOnboarding");
      const ghWbEl = document.getElementById("githubConnectedWorkbench");
      const ghStatEl = document.getElementById("githubStatStrip");
      const glStatEl = document.getElementById("gitlabStatStrip");
      const adoStatEl = document.getElementById("adoStatStrip");
      if (ghEmptyEl) ghEmptyEl.hidden = true;
      if (ghWbEl) ghWbEl.hidden = false;
      if (ghStatEl) ghStatEl.hidden = false;
      if (glStatEl) glStatEl.hidden = false;
      if (adoStatEl) adoStatEl.hidden = false;
      restoreSel("trust:card", '.panel-view[data-panel-id="trust-routing"] .surface-card');
      restoreSel("trust:aside", '.panel-view[data-panel-id="trust-routing"] aside.wb-col-inspector');
      restoreSel("onto:badge", "#govOntologyIntegrityBadge");
      restoreSel("onto:instTree", '.panel-view[data-panel-id="ontology"] [data-tree-mode="instance"]');
      restoreSel("onto:linTree", '.panel-view[data-panel-id="ontology"] [data-tree-mode="lineage"]');
      restoreSel("onto:schemaPane", '.panel-view[data-panel-id="ontology"] [data-graph-view-pane="schema"]');
      restoreSel("onto:instCoverage", "#ontoInstCoverage");
      restoreSel("onto:inst3ZoneHead", "#ontoInst3ZoneHead");
      restoreSel("onto:instSvg", '.panel-view[data-panel-id="ontology"] [data-graph-view-pane="instance"] svg.graph-canvas-svg');
      restoreSel("onto:instTimeline", '.panel-view[data-panel-id="ontology"] .inst-timeline');
      restoreSel("onto:semantic", '.panel-view[data-panel-id="ontology"] [data-graph-view-pane="semantic"] .semantic-bands');
      restoreSel("onto:foot", '.panel-view[data-panel-id="ontology"] .graph-canvas-foot');
      restoreSel("onto:aside", "#ontoDetailInspector");
      restoreSel("scope:tbody", '.panel-view[data-panel-id="scope"] table.cs-table tbody');
      restoreSel("scope:policyBadge", "#scopePolicyBadge");
      restoreSel("scope:subSel", "#scopeDraftSub");
      restoreSel("blast:hopGroup", '.panel-view[data-panel-id="blast-radius"] [role="group"][aria-label="영향 반경 깊이"]');
      restoreSel("blast:toolbarBadge", "#blastToolbarBadge");
      restoreSel("blast:tree", "#blastTargetListHost");
      restoreSel("blast:svg", '.panel-view[data-panel-id="blast-radius"] svg.graph-canvas-svg');
      restoreSel("blast:foot", "#blastCanvasFoot");
      restoreSel("blast:aside", '.panel-view[data-panel-id="blast-radius"] aside.wb-col-inspector');
      restoreSel("promo:filters", '.panel-view[data-panel-id="promotion-gates"] [role="group"][aria-label="심사 상태 필터"]');
      restoreSel("promo:list", "#govPromoList");
      restoreSel("promo:history", "#promoAuditHistory");
      restoreSel("wf:select", "#wfTemplateSelect");
      restoreAttr("wf:dryRunBtn", "#wfDryRunBtn");
      restoreAttr("wf:prGuideBtn", "#wfPrGuideBtn");
      if (typeof applyWfTemplate === "function") {
        applyWfTemplate(document.getElementById("wfTemplateSelect")?.value || "pg-pool");
      }
      restoreSel("knowledge:sourceGrid", '.panel-view[data-panel-id="knowledge"] .gov-source-grid');
      restoreSel("knowledge:tbody", '.panel-view[data-panel-id="knowledge"] table.cs-table tbody');
      restoreSel("github:listHead", '.panel-view[data-panel-id="github"] .wb-list-head strong');
      restoreSel("github:listBody", '.panel-view[data-panel-id="github"] .wb-list-body');
      restoreSel("github:centerHead", '.panel-view[data-panel-id="github"] .wb-center-head');
      restoreSel("github:centerBody", '.panel-view[data-panel-id="github"] .wb-center-body');
      restoreSel("gitlab:card", '.panel-view[data-panel-id="gitlab"] section.surface-card');
      restoreSel("ado:card", '.panel-view[data-panel-id="azure-devops"] section.surface-card');
      restoreSel("docs:rail", '.panel-view[data-panel-id="documents"] .gov-rail-group');

      // 3. Restore JS Sample datasets
      RULES.length = 0;
      deepClone(SAMPLE_RULES).forEach((r) => RULES.push(r));
      Object.keys(FRAMEWORKS).forEach((k) => { delete FRAMEWORKS[k]; });
      const fwCopy = deepClone(SAMPLE_FRAMEWORKS);
      Object.keys(fwCopy).forEach((k) => { FRAMEWORKS[k] = fwCopy[k]; });
      loadedLiveFrameworks.clear();
      rulesSourceMode = "sample";
      rulesLiveTotal = null;
      rulesLiveActive = null;
      rulesLiveCollected = null;
      rulesLiveSecurity = null;
      rulesLiveSubShield = null;
      rulesLiveLockedMandatory = null;
      rulesLiveMandatoryTotal = null;
      rulesLiveEnabledTotal = null;
      rulesLiveDisabledTotal = null;
      rulesLiveStatusText = "";
      selectedRuleId = RULES[0].id;
      const sampleFwCounts = { govFwCountMcsb: "58", govFwCountCaf: "42", govFwCountWara: "64", govFwCountMsrc: "18", govFwCountWaf: "54" };
      Object.keys(sampleFwCounts).forEach((id) => { const el = document.getElementById(id); if (el) el.textContent = sampleFwCounts[id]; });
      renderRulesTable();
      if (activeRail.startsWith("fw-")) renderFrameworkMatrix(activeRail);

      // Scope
      scopeEntries.length = 0;
      deepClone(SAMPLE_SCOPE_ENTRIES).forEach((e) => scopeEntries.push(e));
      const rgInp = document.getElementById("scopeDraftRg");
      if (rgInp) rgInp.value = "rg-orders-staging";
      renderScopeJson();

      // Ontology Knowledge Canvas + Lineage Sample
      const kgCanvas = document.getElementById("fdaiOntologyKgCanvas");
      const kgLiveSvg = document.getElementById("fdaiOntologyKgLiveSvg");
      if (kgCanvas) kgCanvas.hidden = false;
      if (kgLiveSvg) kgLiveSvg.hidden = true;
      const ontoGrid = document.querySelector('.panel-view[data-panel-id="ontology"] [data-onto-grid]');
      if (ontoGrid) bindLiveGraphTreeClicks(ontoGrid);
      liveLineageSelectedId = "__all__";
      liveLineageTargetDetail = null;
      liveLineagePayload = SAMPLE_LINEAGE_DATA;
      renderLineageExplorerList(SAMPLE_LINEAGE_ITEMS, 2213, 6842, true);
      renderLineageInspectorTab();
      const linMeta = document.getElementById("linSourceModeMeta");
      if (linMeta) linMeta.textContent = "전체 Azure 온톨로지 (Sample)";
      const linAllBtn = document.getElementById("linShowAllFleetBtn");
      if (linAllBtn) linAllBtn.textContent = "전체 2,213개 통합";
      setBadgeEl(document.getElementById("linActiveTargetBadge"), "live", "전체 2,213개 리소스 (Sample)", true);
      const linTitle = document.getElementById("linInspTitle");
      if (linTitle) linTitle.textContent = "prod-aks-02";
      const linSub = document.getElementById("linInspSub");
      if (linSub) linSub.textContent = "Resource / kubernetes-cluster · prod-core-kr / rg-orders-prod";
      setBadgeEl(document.getElementById("linInspBadge"), "sec", "stopped · rev #19", true);

      // Architecture Sample topology
      selectedArchNodeId = null;
      hydrateLiveArchitecture(SAMPLE_ARCHITECTURE_PAYLOAD, { isSample: true });

      // Blast Radius Sample affected rows
      lastBlastPayload = null;
      const blastTbody = document.querySelector("#tbl-blast-affected tbody");
      if (blastTbody) {
        clearEl(blastTbody);
        [
          ["orders-api", 1, "depends_on", "표본 시뮬레이션", "Container Workload · 재연결 2초", "/azure-icons/container-apps.svg", "sre"],
          ["billing-api", 1, "depends_on", "표본 시뮬레이션", "Container Workload · 읽기 복제본 분리", "/azure-icons/container-apps.svg", "sre"],
          ["prod-gw-kr", 2, "routes_to", "표본 시뮬레이션", "Application Gateway · 5xx 위험 낮음", "/azure-icons/application-gateway.svg", "human"],
          ["law-monitor", 2, "emits_logs", "표본 시뮬레이션", "Azure Monitor · 독립 검증 지표 수집", "/azure-icons/monitor.svg", "human"]
        ].forEach(([nm, hp, rel, st, desc, ico, tone]) => {
          const tr = mkEl("tr", { "data-blast-hop": String(hp), hidden: hp > 1 });
          const td1 = mkEl("td", { className: "cell-strong" });
          const wrap = mkEl("span", { className: "gov-res-cell" });
          wrap.appendChild(mkEl("img", { src: ico, width: "16", height: "16", alt: "" }));
          wrap.appendChild(document.createTextNode(nm));
          td1.appendChild(wrap);
          tr.appendChild(td1);
          const td2 = mkEl("td");
          td2.appendChild(mkEl("span", { className: `cs-badge tone-${tone}` }, `${hp}-Hop`));
          tr.appendChild(td2);
          tr.appendChild(mkEl("td", { className: "cell-mono" }, rel));
          const td4 = mkEl("td");
          td4.appendChild(mkEl("span", { className: "cs-badge tone-human" }, st));
          tr.appendChild(td4);
          tr.appendChild(mkEl("td", { className: "cell-muted" }, desc));
          blastTbody.appendChild(tr);
        });
      }
      applyBlastHopSelection(1);
      bindLiveGraphTreeClicks(document.querySelector('.panel-view[data-panel-id="blast-radius"]'));

      // Promotion Gates
      Object.keys(PROMOS).forEach((k) => { delete PROMOS[k]; });
      const promoCopy = deepClone(SAMPLE_PROMOS);
      Object.keys(promoCopy).forEach((k) => { PROMOS[k] = promoCopy[k]; });
      renderPromoDetail("aks-scale");

      // Workflow Builder
      setBadgeEl(document.getElementById("wfModeBadge"), "human", "관찰 전용 잠금", true);
      setBadgeEl(document.getElementById("wfDryRunBadge"), "neutral", "Sample · Dry-Run 미실행", true);
      applyWfTemplate("pg-pool");
      bindLiveGraphTreeClicks(document.querySelector('.panel-view[data-panel-id="workflow-builder"]'));

      // Automation Blueprints
      if (typeof restoreGovBlueprintsSample === "function") {
        restoreGovBlueprintsSample();
      }

      // Documents
      DOCS.length = 0;
      deepClone(SAMPLE_DOCS).forEach((d) => DOCS.push(d));
      activeDocCol = "all";
      activeDocStatusFilter = "all";
      document.querySelectorAll("#govDocWorkbench [data-doc-status-filter]").forEach((b) => {
        b.classList.toggle("is-active", b.getAttribute("data-doc-status-filter") === "all");
      });
      if (typeof closeDocEditor === "function") closeDocEditor();
      const upBox = document.getElementById("govDocUploadLineageBox");
      if (upBox) upBox.hidden = true;
      const listPane = document.getElementById("govDocListPane");
      if (listPane) listPane.hidden = false;
      selectedDocId = DOCS[0].id;
      docsLiveStatusText = "";
      renderDocsTable();

      // Change Policies badge restore
      setBadgeEl(document.getElementById("govChgPolicyStatusBadge"), "neutral", "카탈로그 기본값", true);

      shimmerStream(document.getElementById("govLiveStatusBadge"), false);
      ["govOntologyIntegrityBadge", "archSummaryBadge", "blastToolbarBadge", "govRulePolicySummaryBadge", "scopePolicyBadge"].forEach((id) => {
        shimmerStream(document.getElementById(id), false);
      });
      secPostureCache = null;
      secCvePageCache = null;
      secUnknownCache = null;
      const setSampleCnt = (id, txt) => { const el = document.getElementById(id); if (el) el.textContent = txt; };
      setSampleCnt("govSecCountCves", "2");
      const tabSecSample = document.getElementById("govTabCountSecurity");
      if (tabSecSample) { tabSecSample.textContent = "2 CVE"; tabSecSample.hidden = false; }
      setSampleCnt("govSecCountUnknown", "10종");
      setSampleCnt("govSecCountPolicies", "4 정책");
      if (activeRail.startsWith("sec-")) {
        renderSecurityGovernanceView(activeRail);
      }
      linGraphState.cache.clear();
      if (typeof loadSampleLineageWebgl === "function") loadSampleLineageWebgl();
      renderLiveBadgeWithPulse(activeGovernancePanelId(), "not-measured", "sample");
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

    function findRuleByDeepLink(rawItemId) {
      const key = String(rawItemId || "").trim().toLowerCase();
      if (!key) return null;
      const exact = RULES.find((r) => String(r.id).toLowerCase() === key);
      if (exact) return exact;
      const normalize = (v) => String(v || "").trim().toLowerCase().replace(/^rule[.:]/, "").replace(/[._:-]+/g, ".");
      const normalized = normalize(key);
      const matches = RULES.filter((r) => [r.id, r.title, r.titleKo, r.titleEn, ...(r.aliases || [])].some((v) => normalize(v) === normalized));
      return matches.length === 1 ? matches[0] : null;
    }

    async function applyDeepLinkSelection(panelId, explicitItemId, opts) {
      const options = opts && typeof opts === "object" ? opts : {};
      if (options.fromPulse) return;
      const seq = ++governanceSelectionSeq;
      const epoch = governanceDataEpoch;
      const itemId = explicitItemId != null ? String(explicitItemId).trim() : selGetItem();
      if (!itemId) return;
      const pid = panelId || activeGovernancePanelId();
      const allowAutoOpen = canAutoOpenDeepLinkInspector(pid, itemId, options);

      if (pid === "rules") {
        if (/^CVE-\d{4}-\d+/i.test(itemId)) {
          const upperId = itemId.toUpperCase();
          const existingRow = activeRail === "sec-cves"
            ? document.querySelector(`#govSecTbody [data-sec-cve-id="${CSS.escape(upperId)}"]`)
            : null;
          if (existingRow) {
            selFocusEl(existingRow);
            return;
          }
          const searchEl = document.getElementById("govSecCveSearch");
          if (searchEl) searchEl.value = upperId;
          activateRulesRail("sec-cves");
          await loadAndRenderSecurityCves(true, { preserveItem: true });
          const row = document.querySelector(`#govSecTbody [data-sec-cve-id="${CSS.escape(upperId)}"]`);
          if (row) selFocusEl(row);
          return;
        }
        if (itemId.startsWith("lens:")) {
          activateRulesRail("sec-unknown");
          await loadAndRenderUnknownVulns();
          const row = document.querySelector(`#govSecTbody [data-sec-lens-id="${CSS.escape(itemId)}"]`);
          if (row) {
            selFocusEl(row);
            if (allowAutoOpen) {
              markDeepLinkAutoOpened(pid, itemId);
              row.click();
            }
          }
          return;
        }
        if (itemId.startsWith("sec-policy:")) {
          activateRulesRail("sec-policies");
          await loadAndRenderSecurityPolicies();
          return;
        }
        if (itemId.startsWith("fw-") && itemId.includes(":")) {
          const idx = itemId.indexOf(":");
          const fk = governanceRulesRailKey(itemId.slice(0, idx));
          const cid = itemId.slice(idx + 1);
          activateRulesRail(fk);
          if (isGovernanceLiveMode() && !loadedLiveFrameworks.has(fk)) {
            await loadLiveFramework(fk, false);
          }
          if (seq !== governanceSelectionSeq || epoch !== governanceDataEpoch || pid !== activeGovernancePanelId()) return;
          const fw = FRAMEWORKS[fk];
          const ctrl = fw?.items?.find((it) => it.id === cid);
          if (ctrl) {
            const search = document.getElementById("govFwSearch");
            const domain = document.getElementById("govFwDomainFilter");
            if (search) search.value = "";
            if (domain) domain.value = "all";
            renderFrameworkMatrix(fk);
            window.__govFwLimit = Math.max(window.__govFwLimit || 15, fw.items.indexOf(ctrl) + 1);
            renderFrameworkMatrix(fk);
            renderInspectorControl(fk, ctrl);
            const row = document.querySelector(`#govFwTbody [data-select-fw-ctrl="${CSS.escape(cid)}"]`);
            if (row) {
              document.querySelectorAll("#govFwTbody tr").forEach((tr) => {
                tr.classList.toggle("is-selected", tr === row);
                tr.setAttribute("aria-selected", String(tr === row));
              });
              selFocusEl(row);
              if (allowAutoOpen) {
                markDeepLinkAutoOpened(pid, itemId);
                openStructuredDrawer(row);
              }
            }
          }
          return;
        }
        let rule = findRuleByDeepLink(itemId);
        const isSubShieldId = /^sub-shield\./i.test(itemId);
        if (!rule && isGovernanceLiveMode() && window.fdaiV1Live?.fetchJson) {
          const search = itemId.replace(/^rule[.:]/i, "");
          const fwQ = isSubShieldId ? "&framework=subscription-shield" : "";
          const resp = await window.fdaiV1Live.fetchJson(`/api/v1/governance/rules?limit=200${fwQ}&search=${encodeURIComponent(search)}`);
          const curSel = selGetItem();
          if (seq !== governanceSelectionSeq || epoch !== governanceDataEpoch || pid !== activeGovernancePanelId() || (curSel && curSel !== itemId) || !isGovernanceLiveMode()) return;
          const found = resp?.data?.data?.rules || resp?.data?.data?.items || [];
          if (resp && resp.ok && resp.data?.measurement_state === "measured" && found.length) {
            hydrateLiveRulesFromApi(resp.data.data);
            rule = findRuleByDeepLink(itemId);
          }
          if (!rule) {
            const detailResp = await window.fdaiV1Live.fetchJson(`/api/v1/governance/rules/${encodeURIComponent(search)}`);
            const curSel2 = selGetItem();
            if (seq !== governanceSelectionSeq || epoch !== governanceDataEpoch || pid !== activeGovernancePanelId() || (curSel2 && curSel2 !== itemId) || !isGovernanceLiveMode()) return;
            const finding = detailResp?.ok && !detailResp.data?.data?.rule ? detailResp.data?.data?.uncatalogued_finding : null;
            if (finding?.rule_id) {
              showUncataloguedFinding(finding, { pid, itemId, allowAutoOpen });
              return;
            }
            const dObj = detailResp?.ok ? (detailResp.data?.data?.rule || detailResp.data?.data) : null;
            if (dObj && (dObj.rule_id || dObj.id)) {
              const synth = {
                id: String(dObj.rule_id || dObj.id),
                title: String(dObj.title_ko || dObj.title || dObj.rule_id || itemId),
                titleKo: String(dObj.title_ko || dObj.title || dObj.rule_id || itemId),
                titleEn: String(dObj.title_en || dObj.title || dObj.rule_id || itemId),
                category: hCategory(dObj.category || "security"),
                severity: normalizeSeverityLabel(dObj.severity || "high"),
                source: isSubShieldId ? "Subscription Shield" : String(dObj.source || dObj.framework || "Catalog"),
                resLabel: String(dObj.resource_type || "Azure Resource"),
                enabled: dObj.enabled !== false,
                mode: hMode(dObj.mode || "shadow"),
                mandatoryActive: Boolean(dObj.mandatory_active || dObj.locked_mandatory),
                lockedMandatory: Boolean(dObj.locked_mandatory),
                activationPolicy: String(dObj.activation_policy || ""),
                summary: String(dObj.summary_ko || dObj.description_ko || dObj.description || ""),
                findings24h: govRuleViolations(dObj, null),
                observationEvidence: dObj.observation_evidence || null,
                interviewRequest: dObj.interview_request || null
              };
              if (!RULES.some((r) => String(r.id).toLowerCase() === synth.id.toLowerCase())) {
                RULES.unshift(synth);
              }
              rule = synth;
            }
          }
        }
        if (rule) {
          setGovPanelInlineNotice("rules", "clear");
          const input = document.getElementById("govRuleSearch");
          const q = (input?.value || "").trim().toLowerCase();
          const text = [rule.id, rule.title, rule.resLabel, rule.category, rule.source].join(" ").toLowerCase();
          if (q && !text.includes(q)) {
            if (input) input.value = "";
            window.FdaiUrlState?.set({ q: null });
          }
          ["govRuleCat", "govRuleSev", "govRuleSrc", "govRuleMode", "govRuleActState"].forEach((id) => {
            const el = document.getElementById(id);
            if (el) el.value = "all";
          });
          selectedRuleId = rule.id;
          const desiredRail = isSubShieldId ? "rules-subscription-shield" : "rules-all";
          if (activeRail !== desiredRail) {
            activeRail = desiredRail;
            document.querySelectorAll("[data-rule-rail]").forEach((b) => {
              const on = b.getAttribute("data-rule-rail") === desiredRail;
              b.classList.toggle("is-active", on);
              if (on) b.setAttribute("aria-current", "page");
              else b.removeAttribute("aria-current");
            });
            if (typeof window.__syncGovSubShieldHostVisibility === "function") {
              window.__syncGovSubShieldHostVisibility(desiredRail);
            }
          }
          renderRulesTable();
          renderInspectorRule(rule);
          const row = document.querySelector(`#govRulesTbody [data-select-rule="${CSS.escape(rule.id)}"]`);
          if (row) {
            row.closest("tbody")?.querySelectorAll("tr").forEach((tr) => {
              tr.classList.toggle("is-selected", tr === row);
              tr.setAttribute("aria-selected", String(tr === row));
            });
            selFocusEl(row);
          }
          const insp = document.getElementById("govRuleInspector");
          if (allowAutoOpen && insp && typeof window.fdaiOpenInlineInspector === "function") {
            markDeepLinkAutoOpened(pid, itemId);
            window.fdaiOpenInlineInspector(insp, row || null, { source: "deeplink" });
          }
        } else {
          setGovPanelInlineNotice(
            "rules",
            "notfound",
            isGovEnglishLocale() ? "No rule or finding matches this link" : "이 링크에 맞는 규칙이나 탐지 결과가 없습니다",
            isGovEnglishLocale()
              ? `${itemId} is not in the catalog and has no stored finding. The full rule list is shown.`
              : `${itemId}은(는) 규칙 카탈로그에도, 저장된 탐지 결과에도 없습니다. 전체 규칙 목록을 표시합니다.`
          );
        }
        return;
      }

      if (pid === "trust-routing") {
        const row = document.querySelector(`.panel-view[data-panel-id="trust-routing"] [data-trust-item="${CSS.escape(itemId)}"]`)
          || document.querySelector(`.panel-view[data-panel-id="trust-routing"] [data-trust-item="${CSS.escape(`trust:${itemId}`)}"]`);
        if (row) {
          row.closest("tbody")?.querySelectorAll("tr").forEach((tr) => tr.classList.toggle("is-selected", tr === row));
          selFocusEl(row);
          if (allowAutoOpen) {
            markDeepLinkAutoOpened(pid, itemId);
            openStructuredDrawer(row);
          }
        }
        return;
      }

      if (pid === "ontology") {
        const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
        if (itemId.startsWith("kg:")) {
          const nid = itemId.slice(3);
          panel?.querySelector('[data-graph-view-btn="knowledge"]')?.click();
          if (isGovernanceLiveMode()) {
            if (!liveOntologyGraphData) await probeLiveOntologyGraph();
            if (liveOntologyGraphData) {
              liveKgSelectedId = nid;
              renderLiveOntologyKnowledgeGraph(liveOntologyGraphData);
              const g = document.querySelector(`#fdaiOntologyKgLiveSvg [data-kg-live-node="${CSS.escape(nid)}"]`);
              if (g) selFocusEl(g);
            }
          }
          return;
        }
        if (itemId.startsWith("lin:")) {
          const rid = itemId.slice(4);
          panel?.querySelector('[data-graph-view-btn="lineage"]')?.click();
          if (isGovernanceLiveMode()) await ensureOntologyTabHydrated("lineage");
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
          if (isGovernanceLiveMode()) {
            await ensureOntologyTabHydrated("schema");
            if (liveOntologyGraphData) renderLiveOntologySchemaSvg(liveOntologyGraphData);
          }
          return;
        }
        if (isGovernanceLiveMode()) {
          const curRootId = String(window.__ontoExploreLatest?.root?.id || "");
          const instSvg = panel?.querySelector('[data-graph-view-pane="instance"] svg.graph-canvas-svg');
          const alreadyRenderedTarget = curRootId && (curRootId === itemId || curRootId.endsWith(`/${itemId}`)) && instSvg && instSvg.childElementCount > 1;
          if (!alreadyRenderedTarget) {
            await loadLiveOntologyExplore(itemId);
          }
          const treeBtn = panel?.querySelector(`[data-tree-mode="instance"] [data-gnode-id="${CSS.escape(itemId)}"]`);
          if (treeBtn) selFocusEl(treeBtn);
        } else {
          const node = panel?.querySelector(`[data-graph-view-pane="instance"] g.graph-node[data-gnode-id="${CSS.escape(itemId)}"], [data-graph-view-pane="instance"] g.graph-node[data-gnode-name="${CSS.escape(itemId)}"]`);
          if (node) {
            selFocusEl(node);
            if (allowAutoOpen) {
              markDeepLinkAutoOpened(pid, itemId);
              node.dispatchEvent(new MouseEvent("click", { bubbles: true }));
            }
          }
        }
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
        if (!matchedId && isGovernanceLiveMode() && window.__archLastFetchedItem !== itemId) {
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

      if (pid === "blast-radius") {
        if (itemId.startsWith("blast-aff:")) {
          const targetAffId = itemId.slice("blast-aff:".length);
          const allAff = Array.isArray(window.__govBlastAffectedAll) ? window.__govBlastAffectedAll : [];
          const matchedAff = allAff.find((a) => String(a.id || a.display_name || a.name || "") === targetAffId);
          if (matchedAff) {
            const mHop = Number(matchedAff.hop || 1);
            applyBlastHopSelection(mHop);
            if (typeof window.__govRenderBlastSvg === "function") {
              window.__govRenderBlastSvg(mHop, targetAffId);
            }
          }
          let row = document.querySelector(`#tbl-blast-affected [data-blast-aff-item="${CSS.escape(itemId)}"]`);
          if (!row && typeof window.__govRenderBlastAffectedRows === "function") {
            window.__govBlastVisibleLimit = 200;
            window.__govRenderBlastAffectedRows();
            row = document.querySelector(`#tbl-blast-affected [data-blast-aff-item="${CSS.escape(itemId)}"]`);
          }
          if (row) {
            const hop = Number(row.getAttribute("data-blast-hop") || "1");
            applyBlastHopSelection(hop);
            if (typeof window.__govRenderBlastSvg === "function") {
              window.__govRenderBlastSvg(hop, targetAffId);
            }
            row.closest("tbody")?.querySelectorAll("tr").forEach((tr) => tr.classList.toggle("is-selected", tr === row));
            const matchSvg = document.querySelector(`.panel-view[data-panel-id="blast-radius"] svg.graph-canvas-svg g.graph-node[data-resource-id="${CSS.escape(targetAffId)}"]`);
            if (matchSvg) {
              document.querySelectorAll('.panel-view[data-panel-id="blast-radius"] svg.graph-canvas-svg g.graph-node').forEach((el) => el.classList.toggle("is-selected", el === matchSvg));
            }
            selFocusEl(row);
            if (allowAutoOpen) {
              markDeepLinkAutoOpened(pid, itemId);
              row.click();
            } else if (typeof govRowActionMap !== "undefined" && typeof govRowActionMap.get === "function") {
              const action = govRowActionMap.get(row);
              if (typeof action === "function") action();
            }
          }
          return;
        }
        if (isGovernanceLiveMode() && lastBlastPayload?.target_id !== itemId && window.fdaiV1Live?.fetchJson) {
          const resp = await window.fdaiV1Live.fetchJson(`/api/v1/governance/blast-radius?target=${encodeURIComponent(itemId)}&hop=3`);
          if (isGovernanceLiveMode() && resp && resp.ok && resp.data?.data) {
            hydrateLiveBlastRadius(resp.data.data);
          }
        }
        const candBtn = document.querySelector(`.panel-view[data-panel-id="blast-radius"] .graph-tree [data-blast-target-id="${CSS.escape(itemId)}"]`);
        if (candBtn) selFocusEl(candBtn);
        return;
      }

      if (pid === "promotion-gates") {
        let card = document.querySelector(`#govPromoList [data-promo-id="${CSS.escape(itemId)}"]`);
        if (!card && typeof window.__govRenderPromoRows === "function") {
          const search = document.getElementById("govPromoSearch");
          const previousSearch = search?.value || "";
          if (search) search.value = "";
          window.__govPromoLimit = 200;
          window.__govRenderPromoRows();
          card = document.querySelector(`#govPromoList [data-promo-id="${CSS.escape(itemId)}"]`);
          if (card) window.FdaiUrlState?.set({ q: null });
          else {
            if (search) search.value = previousSearch;
            window.__govRenderPromoRows();
          }
        }
        if (card) {
          document.querySelectorAll("#govPromoList [data-promo-id]").forEach((b) => b.classList.toggle("is-active", b === card));
          renderPromoDetail(itemId);
          selFocusEl(card);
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
          if (allowAutoOpen) {
            markDeepLinkAutoOpened(pid, itemId);
            openStructuredDrawer(row);
          }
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

    function resetGovernanceVolatileState() {
      if (cancelGovernanceConfirmation) cancelGovernanceConfirmation();
      promoRecallArmKey = "";
      localWorkflowDraftActive = false;
      governanceDataEpoch += 1;
      governanceSelectionSeq += 1;
      window.__govRenderKnowledgeRows = null;
      // Wave 8 (R075): 100% isolate & wipe all 5-tab caches, center stacks, pulse state & inline notices across mode transitions
      lastArchSignature = "";
      lastOnto3ZoneSig = "";
      lastOntoKgSig = "";
      lastOntoSchemaSig = "";
      lastPulseSigHandled = "";
      lastPulseTickHandled = -1;
      lastLivePulse = null;
      govPulseReceivedAt = 0;
      if (Array.isArray(window.__ontoCenterHist)) window.__ontoCenterHist.length = 0;
      const ontoBackBtn = document.getElementById("ontoInstBackCenter");
      if (ontoBackBtn) ontoBackBtn.hidden = true;
      liveSchemaHistory.length = 0;
      liveOntologyItems = [];
      liveOntologyGraphData = null;
      liveOntologySelectedNodeId = null;
      liveLineagePayload = null;
      liveLineageTargetDetail = null;
      liveLineageSelectedId = "__all__";
      if (typeof linGraphState === "object" && linGraphState) {
        linGraphState.loaded = false;
        linGraphState.selectedIdx = -1;
        linGraphState.layoutCacheKey = "";
        linGraphState.layoutCardIndices = [];
      }
      secPostureCache = null;
      secCvePageCache = null;
      secUnknownCache = null;
      govShieldLiveCache = null;
      ruleDetailCache.clear();
      activeDocStatusFilter = "all";
      docUploadAnalysis = null;
      docUploadTargetId = null;
      if (typeof closeDocEditor === "function") closeDocEditor();
      const uploadBox = document.getElementById("govDocUploadLineageBox");
      if (uploadBox) uploadBox.hidden = true;
      const docListPane = document.getElementById("govDocListPane");
      if (docListPane) docListPane.hidden = false;
      panelStates.clear();
      panelSources.clear();
      panelLastFetchedAt.clear();
      panelPayloadSig.clear();
      govAppliedDeepLinkKeys.clear();
      govDismissedDeepLinkKeys.clear();
      neutralizedLivePanels.clear();
      loadedLiveFrameworks.clear();
      bgPrehydrateStarted = false;
      document.querySelectorAll(".panel-view .gov-inline-notice").forEach((n) => n.remove());
      document.querySelectorAll('.panel-view[aria-busy="true"], [data-graph-view-pane][aria-busy="true"]').forEach((el) => {
        el.setAttribute("aria-busy", "false");
      });
    }

    function setGovernanceDataMode(mode) {
      resetGovernanceVolatileState();
      if (mode === "sample") {
        restoreAllSampleStates();
        applyDeepLinkSelection(activeGovernancePanelId());
      } else {
        applyAllLiveNeutralStates();
        const pid = activeGovernancePanelId();
        if (pid) probeGovernanceApi(pid, true);
      }
    }

    function renderChangePolicyTemplates(templates) {
      const listEl = document.getElementById("govStdTemplateList");
      if (!listEl) return;
      const modeFilter = (document.getElementById("govChgModeFilter")?.value || "all").toLowerCase();
      const source = Array.isArray(templates) ? templates : (Array.isArray(window.__govChgPolicyTemplates) ? window.__govChgPolicyTemplates : []);
      if (!source.length) {
        listEl.querySelectorAll(".insp-kv").forEach((row) => {
          const txt = (row.textContent || "").toLowerCase();
          row.hidden = modeFilter !== "all" && !txt.includes(modeFilter);
        });
        return;
      }
      const filtered = source.filter((tpl) => {
        if (modeFilter === "all") return true;
        const m = String(tpl.autonomy_mode || tpl.mode || "shadow").toLowerCase();
        return m.includes(modeFilter);
      });
      clearEl(listEl);
      const card = mkEl("div", { className: "insp-card" });
      if (!filtered.length) {
        window.fdaiAnnounce?.("선택한 모드 조건에 일치하는 표준 변경 템플릿이 없습니다.");
        const emptyEl = mkEl("div", { className: "fdai-empty-elegant" });
        emptyEl.appendChild(mkEl("p", { className: "cell-muted", style: "margin:0;font-size:12.5px" }, "선택한 모드 조건에 일치하는 표준 변경 템플릿이 없습니다."));
        const rst = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, "필터 초기화");
        rst.addEventListener("click", () => {
          const sel = document.getElementById("govChgModeFilter");
          if (sel) sel.value = "all";
          if (window.FdaiUrlState && activeGovernancePanelId() === "change-policies") {
            window.FdaiUrlState.set({ mode: null }, { push: true });
          }
          window.fdaiAnnounce?.("변경 정책 필터가 초기화되었습니다.");
          renderChangePolicyTemplates();
        });
        emptyEl.appendChild(rst);
        card.appendChild(emptyEl);
      } else {
        filtered.forEach((tpl) => {
          const row = mkEl("div", { className: "insp-kv", "data-fdai-nav-row": "1", tabindex: "0" });
          const idTxt = String(tpl.template_id || tpl.id || tpl.name || "std.template");
          const risk = String(tpl.risk_class || "A2");
          const mode = String(tpl.autonomy_mode || tpl.mode || "Shadow");
          const score = tpl.min_success_score != null
            ? `Score ≥ ${Math.round(Number(tpl.min_success_score) * (Number(tpl.min_success_score) <= 1 ? 100 : 1))}%`
            : "";
          row.appendChild(mkEl("strong", {}, idTxt));
          const badgeTxt = [risk, mode, score].filter(Boolean).join(" · ");
          row.appendChild(mkEl("span", { className: "cs-badge tone-human" }, badgeTxt));
          card.appendChild(row);
        });
      }
      listEl.appendChild(card);
    }

    document.getElementById("govChgModeFilter")?.addEventListener("change", () => {
      const mv = document.getElementById("govChgModeFilter")?.value || "all";
      if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "change-policies") {
        window.FdaiUrlState.set({ mode: mv === "all" ? null : mv }, { push: true });
      }
      renderChangePolicyTemplates();
    });
    document.getElementById("govChgResetBtn")?.addEventListener("click", () => {
      const sel = document.getElementById("govChgModeFilter");
      if (sel) sel.value = "all";
      if (window.FdaiUrlState && activeGovernancePanelId() === "change-policies") {
        window.FdaiUrlState.set({ mode: null }, { push: true });
      }
      renderChangePolicyTemplates();
    });
    document.getElementById("govChgExportJsonlBtn")?.addEventListener("click", (ev) => {
      const source = Array.isArray(window.__govChgPolicyTemplates) && window.__govChgPolicyTemplates.length
        ? window.__govChgPolicyTemplates
        : Array.from(document.querySelectorAll("#govStdTemplateList .insp-kv"))
            .filter((r) => !r.hidden)
            .map((r) => ({
              template_id: r.querySelector("strong")?.textContent || "",
              policy: r.querySelector(".cs-badge")?.textContent || ""
            }));
      govExportJsonlSafe(source, "governance-change-policies.jsonl", ev.currentTarget);
    });
    document.getElementById("govChgCopyMdBtn")?.addEventListener("click", (ev) => {
      const status = document.getElementById("govChgPolicyStatusBadge")?.textContent || "카탈로그 기본값";
      const modeVal = document.getElementById("govChgModeFilter")?.value || "all";
      const rows = Array.from(document.querySelectorAll("#govStdTemplateList .insp-kv"))
        .filter((r) => !r.hidden)
        .map((r) => `- \`${r.querySelector("strong")?.textContent || ""}\`: ${r.querySelector(".cs-badge")?.textContent || ""}`);
      const md = [
        "## 변경 정책 · 표준 카탈로그 요약",
        `- 원장 상태: ${status} (모드 필터: ${modeVal})`,
        "- 필수 불변식: 7대 안전장치 충족 · 관찰 전용 → 자동 적용 승격 필수",
        ...rows
      ].join("\n");
      govCopyMarkdownSafe(md, "변경 정책 마크다운 요약", ev.currentTarget);
    });
    document.getElementById("govChgCopySummaryBtn")?.addEventListener("click", (ev) => {
      const modeVal = document.getElementById("govChgModeFilter")?.value || "all";
      const visibleRows = Array.from(document.querySelectorAll("#govStdTemplateList .insp-kv"))
        .filter((r) => !r.hidden)
        .map((r) => ({
          template: r.querySelector("strong")?.textContent || "",
          policy: r.querySelector(".cs-badge")?.textContent || ""
        }));
      govCopyJsonSafe({
        status: document.getElementById("govChgPolicyStatusBadge")?.textContent || "",
        mode_filter: modeVal,
        safeguards_required: 7,
        standard_templates: visibleRows
      }, "변경 정책 요약 JSON", ev.currentTarget);
    });
    document.getElementById("govChgChecklistBtn")?.addEventListener("click", (ev) => {
      const modeVal = document.getElementById("govChgModeFilter")?.value || "all";
      const cnt = Array.from(document.querySelectorAll("#govStdTemplateList .insp-kv")).filter((r) => !r.hidden).length;
      govAddChecklistItem(
        `[변경 정책 심사 점검] 표준 변경 카탈로그 ${govFormatNumber(cnt)}건 (모드: ${modeVal}) 7대 안전장치 확인`,
        { mode: modeVal, visible_templates: cnt },
        ev.currentTarget
      );
    });

    function hydrateLiveChangePolicies(payload) {
      if (!isGovernanceLiveMode() || !payload) return;
      window.__govChgPolicyLastPayload = payload;
      const badge = document.getElementById("govChgPolicyStatusBadge");
      const statusRaw = String(payload.measurement_status || "catalog_defaults_only");
      const syncTs = payload.updated_at || payload.evaluated_at ? hTimestamp(payload.updated_at || payload.evaluated_at) : "";
      if (badge) {
        setBadgeEl(
          badge,
          statusRaw === "measured" ? "live" : "neutral",
          statusRaw === "measured" ? (syncTs ? `실시간 기준 · ${syncTs}` : "실시간 기준") : "카탈로그 기본값",
          true
        );
      }
      const templates = Array.isArray(payload.standard_templates) ? payload.standard_templates : [];
      if (templates.length) {
        window.__govChgPolicyTemplates = templates;
        renderChangePolicyTemplates(templates);
        const enfCnt = templates.filter((t) => String(t.promotion_mode || "shadow").toLowerCase() === "enforce").length;
        const shdCnt = templates.length - enfCnt;
        const maxBlast = templates.reduce((m, t) => Math.max(m, Number(t.max_blast_radius_resources || 0)), 0);
        const minScore = templates.reduce((m, t) => Math.min(m, Number(t.min_success_score_pct || 100)), 100);
        const setSide = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = v; };
        setSide("chgPolicySideModeSummary", `자동 적용 ${enfCnt}건 · 관찰 전용 ${shdCnt}건`);
        setSide("chgPolicySideBlastSummary", maxBlast > 0 ? `최대 ${maxBlast}개 리소스` : "미측정");
        setSide("chgPolicySideScoreSummary", minScore <= 100 ? `${minScore}% 이상 · 사전 검증 필수` : "미측정");
      }
    }

    async function probeGovernanceApi(panelId, forceRefresh, opts) {
      const fromPulse = Boolean(opts && opts.fromPulse);
      const live = window.fdaiV1Live;
      const isLive = isGovernanceLiveMode();
      const reqSeq = (govPanelProbeSeq.get(panelId) || 0) + 1;
      govPanelProbeSeq.set(panelId, reqSeq);
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      let url = PANEL_API_MAP[panelId];
      let rulesProbeQuery = "";
      if (panelId === "rules") {
        const qParam = window.FdaiUrlState ? window.FdaiUrlState.getParam("q", "") : "";
        // The filters on screen apply here too, so a refresh keeps the filtered list.
        const rulesQs = buildLiveRulesQuery(qParam ? { search: qParam } : {});
        rulesProbeQuery = rulesQs.toString();
        rulesQs.set("offset", "0");
        url = `/api/v1/governance/rules?${rulesQs.toString()}`;
      } else if (panelId === "architecture") {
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
      if (!isLive) {
        setGovPanelInlineNotice(panelId, "clear");
        updateLiveStatusBadge(panelId, "not-measured", "sample");
        return;
      }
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
        if (res?.aborted || reqSeq !== govPanelProbeSeq.get(panelId) || !isGovernanceLiveMode()) return;
        const rawBody = res && res.ok && res.data ? res.data : null;
        const isChangePoliciesDirect = panelId === "change-policies" && rawBody && !rawBody.data && Array.isArray(rawBody.standard_templates);
        const state = isChangePoliciesDirect
          ? (rawBody.measurement_status === "measured" ? "measured" : "partial")
          : (rawBody && rawBody.measurement_state ? rawBody.measurement_state : "not-measured");
        const src = isChangePoliciesDirect
          ? (rawBody.measurement_status === "measured" ? "postgres-direct" : "change-policy-catalog")
          : (rawBody && rawBody.source ? rawBody.source : "");
        const effectivePayload = isChangePoliciesDirect ? rawBody : (rawBody && rawBody.data ? rawBody.data : null);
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
          if (panelId === "rules") {
            rulesLoadedQuery = rulesProbeQuery;
            hydrateLiveRulesFromApi(payload);
            if (typeof activeRail === "string" && activeRail === "rules-overview" && typeof window.__loadAndRenderGovRulesOverview === "function") {
              window.__loadAndRenderGovRulesOverview(false);
            }
          }
          else if (panelId === "trust-routing") hydrateLiveTrustRouting(payload);
          else if (panelId === "ontology") {
            hydrateLiveOntology(payload);
            if (panel) panel.setAttribute("aria-busy", "false");
            const activeOntoTab = panel?.getAttribute("data-active-graph-view") || "instance";
            void Promise.all([
              probeLiveOntologyStates(),
              probeLiveLineageSummary(),
              (activeOntoTab !== "instance" ? ensureOntologyTabHydrated(activeOntoTab) : Promise.resolve())
            ]).catch(() => {});
            if (!isGovernanceLiveMode()) return;
          }
          else if (panelId === "scope") hydrateLiveScope(payload);
          else if (panelId === "architecture") hydrateLiveArchitecture(payload);
          else if (panelId === "blast-radius") hydrateLiveBlastRadius(payload);
          else if (panelId === "promotion-gates") hydrateLivePromotionGates(payload);
          else if (panelId === "change-policies") hydrateLiveChangePolicies(payload);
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
        if (reqSeq !== govPanelProbeSeq.get(panelId) || !isGovernanceLiveMode()) return;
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
      if (!isGovernanceLiveMode()) {
        updateLiveStatusBadge(activeGovernancePanelId(), "not-measured", "sample");
        return;
      }
      const pid = activeGovernancePanelId();
      if (pid) probeGovernanceApi(pid, Boolean(forceRefresh));
    }

    /* ── 10. Real-Time Live Pulse Subscription (/api/v1/live/pulse SSE, Stabilized, Watchdog & Background-Aware) ─ */
