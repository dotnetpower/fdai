    function clearDocPreview(titleText, metaText) {
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      set("docPrevMeta", metaText || "-");
      set("docPrevTitle", titleText || "선택된 문서 없음");
      const cp = document.getElementById("docPrevCopyBtn");
      if (cp) { cp.setAttribute("data-copy-text", ""); cp.hidden = true; }
      set("docPrevCiteCount", "미측정");
      set("docPrevExtract", "-");
      clearEl(document.getElementById("docPrevOntoBadges"));
      const chunksEl = document.getElementById("docPrevChunks");
      if (chunksEl) {
        clearEl(chunksEl);
        chunksEl.appendChild(mkEl("div", { className: "gov-chunk-box" }, metaText || "표시할 문서 근거 청크가 없습니다."));
      }
    }
    function renderDocPreview(doc) {
      if (!doc) {
        clearDocPreview("선택된 문서 없음", docsLiveStatusText || "표시할 문서가 없습니다.");
        return;
      }
      selectedDocId = doc.id;
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      const scanLbl = doc.scanLabel || "ClamAV 통과";
      set("docPrevMeta", `${hCollection(doc.collection)} · ${doc.version} · ${scanLbl}`);
      set("docPrevTitle", doc.name);
      const cp = document.getElementById("docPrevCopyBtn");
      if (cp) {
        cp.setAttribute("data-copy-text", doc.hash || "");
        cp.hidden = !doc.hash;
      }
      set("docPrevCiteCount", doc.cites24h == null ? "미측정" : `${doc.cites24h}회`);
      set("docPrevExtract", doc.extract || "-");
      const ontoEl = document.getElementById("docPrevOntoBadges");
      if (ontoEl) {
        clearEl(ontoEl);
        (doc.onto || []).forEach((o) => {
          ontoEl.appendChild(mkEl("span", { className: "cs-badge tone-neutral" }, hResourceType(o)));
        });
      }
      const chunksEl = document.getElementById("docPrevChunks");
      if (chunksEl) {
        clearEl(chunksEl);
        (doc.chunks || []).forEach((c) => {
          const box = mkEl("div", { className: "gov-chunk-box" });
          box.appendChild(mkEl("span", { className: "gov-chunk-loc" }, c.loc));
          const rawTxt = String(c.text || "").trim();
          const codeApi = window.FdaiCodeBlock || window.fdaiCodeHighlight;
          const looksRich = /(?:```|~~~|^#{1,4}\s|\*\*[^*\n]+\*\*|`[^`\n]+`|^\s*[-*]\s+)/m.test(rawTxt);
          if (looksRich && codeApi && typeof codeApi.renderRichContent === "function") {
            const richNode = codeApi.renderRichContent(rawTxt, { compact: true, codeMaxHeight: "260px" });
            if (richNode) {
              box.appendChild(richNode);
            } else {
              box.appendChild(mkEl("p", { className: "gov-chunk-para" }, rawTxt));
            }
          } else {
            const paras = rawTxt.split(/\n{2,}|(?<=[.!?다요]\s)(?=.{80,})/).map((p) => p.trim()).filter(Boolean);
            if (paras.length) {
              paras.forEach((p) => box.appendChild(mkEl("p", { className: "gov-chunk-para" }, p)));
            } else {
              box.appendChild(mkEl("p", { className: "gov-chunk-para" }, rawTxt));
            }
          }
          chunksEl.appendChild(box);
        });
      }
      const docMetaCard = document.getElementById("docPrevCiteCount")?.closest(".insp-card");
      renderInspectorTechDetails(docMetaCard, [["문서 ID", doc.id]], "docTechDetails");
      const docPanel = document.querySelector('.panel-view[data-panel-id="documents"]');
      const docOntoLink = docPanel?.querySelector('a[href*="/governance/ontology"]');
      if (docOntoLink && doc.onto && doc.onto[0]) {
        docOntoLink.setAttribute("href", selBuildUrl("ontology", doc.onto[0]));
      }
      if (typeof syncDocStudioInspector === "function") {
        syncDocStudioInspector(doc);
      }
    }
    let docVisibleLimit = 15;
    function renderDocsTable() {
      const tbody = document.getElementById("govDocTbody");
      if (!tbody) return;
      const q = (document.getElementById("govDocSearch")?.value || "").trim().toLowerCase();
      const stFilter = typeof activeDocStatusFilter === "string" ? activeDocStatusFilter : "all";
      const rows = DOCS.filter((d) => {
        if (activeDocCol !== "all" && d.collection !== activeDocCol) return false;
        if (stFilter === "user" && d.origin !== "user") return false;
        if (stFilter === "active" && d.active === false) return false;
        if (stFilter === "inactive" && d.active !== false) return false;
        if (q && !(d.name + " " + d.collection + " " + hCollection(d.collection) + " " + (d.onto || []).join(" ")).toLowerCase().includes(q)) return false;
        return true;
      });
      const chips = [];
      if (activeDocCol !== "all") chips.push({ label: `컬렉션: ${hCollection(activeDocCol)}`, onRemove: () => { document.querySelector('#govDocWorkbench [data-doc-col="all"]')?.click(); } });
      if (q) chips.push({ label: `검색: ${q}`, onRemove: () => { const i = document.getElementById("govDocSearch"); if (i) i.value = ""; docVisibleLimit = 25; renderDocsTable(); } });
      renderActiveFilterBar("govDocActiveFilters", chips, () => {
        const i = document.getElementById("govDocSearch"); if (i) i.value = "";
        docVisibleLimit = 25;
        document.querySelector('#govDocWorkbench [data-doc-col="all"]')?.click();
      });
      clearEl(tbody);
      if (!rows.length) {
        const isEmptyDataset = isGovernanceLiveMode() && !DOCS.length;
        const msg = isEmptyDataset
          ? (docsLiveStatusText || "수집된 운영 문서가 없습니다.")
          : "검색 · 컬렉션 필터 조건에 일치하는 문서가 없습니다.";
        const tr = mkEl("tr");
        const resetDocs = isEmptyDataset ? null : () => {
          const i = document.getElementById("govDocSearch"); if (i) i.value = "";
          docVisibleLimit = 25;
          if (window.FdaiUrlState && activeGovernancePanelId() === "documents") {
            window.FdaiUrlState.set({ q: null, col: null });
          }
          window.fdaiAnnounce?.("문서 검색 필터가 초기화되었습니다.");
          document.querySelector('#govDocWorkbench [data-doc-col="all"]')?.click();
        };
        tr.appendChild(mkFilterEmptyTd(6, msg, resetDocs, "필터 초기화"));
        tbody.appendChild(tr);
        const pager = document.getElementById("govDocPager");
        if (pager) pager.hidden = true;
        if (isEmptyDataset) clearDocPreview("선택된 문서 없음", msg);
        return;
      }
      if (!rows.some((d) => d.id === selectedDocId)) selectedDocId = rows[0].id;
      const pageSlice = rows.slice(0, docVisibleLimit);
      const frag = document.createDocumentFragment();
      pageSlice.forEach((d) => {
        const tr = mkEl("tr", {
          className: `gov-rule-row${d.id === selectedDocId ? " is-selected" : ""}`,
          "data-select-doc": d.id,
          tabindex: "0"
        });
        const td1 = mkEl("td");
        const cleanDocName = String(d.name || "")
          .replace(/\bnetwork\.vnet\b/gi, "가상 네트워크 (VNet)")
          .replace(/\bcompute\.vm-scale-set\b/gi, "가상 머신 확장 집합 (VMSS)")
          .replace(/\bcompute\.container-app-job\b/gi, "컨테이너 앱 작업")
          .replace(/\bnetwork\.load-balancer\b/gi, "부하 분산 장치");
        td1.appendChild(mkEl("span", { className: "gov-rule-title" }, cleanDocName));
        const originTag = d.origin === "user" ? " · 사용자" : "";
        const subMetaWrap = mkEl("span", { className: "gov-rule-id", style: "display:inline-flex;align-items:center;gap:6px;flex-wrap:wrap" });
        subMetaWrap.appendChild(mkEl("span", null, `${d.version}${originTag}`));
        if (typeof mkGovCopyChip === "function" && d.id) subMetaWrap.appendChild(mkGovCopyChip(d.id, d.id));
        if (typeof mkGovRelTime === "function" && (d.updatedAt || d.updated_at)) subMetaWrap.appendChild(mkGovRelTime(d.updatedAt || d.updated_at));
        td1.appendChild(subMetaWrap);
        tr.appendChild(td1);
        tr.appendChild(mkEl("td", { className: "cell-muted" }, hCollection(d.collection)));
        tr.appendChild(mkEl("td", { className: "cell-num", "data-sort-val": String(d.chunksCount) }, String(d.chunksCount)));
        const edgeCnt = Number(d.distillation?.causal_edge_count || 0);
        const citeOrEdgeTxt = edgeCnt > 0
          ? `인과 ${edgeCnt}건`
          : (d.cites24h == null ? "미측정" : `${d.cites24h}회`);
        tr.appendChild(mkEl("td", { className: "cell-num" }, citeOrEdgeTxt));
        const ontoTxt = (d.onto || []).slice(0, 2).map((o) => hResourceType(o)).join(" · ") || "-";
        tr.appendChild(mkEl("td", { className: "cell-muted" }, ontoTxt));
        const td6 = mkEl("td");
        td6.appendChild(mkStatusInline(d.tone || "neutral", d.status));
        tr.appendChild(td6);
        frag.appendChild(tr);
      });
      tbody.appendChild(frag);
      const pager = document.getElementById("govDocPager");
      if (pager) {
        clearEl(pager);
        if (rows.length > pageSlice.length) {
          pager.appendChild(mkEl("span", null, `표시 ${pageSlice.length} / ${rows.length}건`));
          const moreBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, `+25건 더 보기 (남은 ${rows.length - pageSlice.length}건)`);
          moreBtn.addEventListener("click", () => {
            docVisibleLimit += 25;
            renderDocsTable();
          });
          pager.appendChild(moreBtn);
          pager.hidden = false;
        } else {
          pager.hidden = true;
        }
      }
      renderDocPreview(rows.find((d) => d.id === selectedDocId) || rows[0]);
    }
    document.getElementById("govDocWorkbench")?.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const btn = e.target.closest("[data-doc-col]");
      if (!btn) return;
      activeDocCol = btn.getAttribute("data-doc-col") || "all";
      document.querySelectorAll("#govDocWorkbench [data-doc-col]").forEach((b) => {
        const on = b === btn;
        b.classList.toggle("is-active", on);
        if (on) b.setAttribute("aria-current", "page"); else b.removeAttribute("aria-current");
      });
      if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "documents") {
        window.FdaiUrlState.set({ col: activeDocCol === "all" ? null : activeDocCol }, { push: true });
      }
      renderDocsTable();
    });
    document.getElementById("govDocSearch")?.addEventListener("input", govDebounce(() => {
      if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "documents") {
        const qv = (document.getElementById("govDocSearch")?.value || "").trim();
        window.FdaiUrlState.set({ q: qv || null });
      }
      renderDocsTable();
    }, 220));
    document.getElementById("govDocTbody")?.addEventListener("click", (e) => {
      const target = e.target;
      if (!(target instanceof Element)) return;
      const row = target.closest("[data-select-doc]");
      if (!row) return;
      const doc = DOCS.find((d) => d.id === row.getAttribute("data-select-doc"));
      if (doc) {
        document.querySelectorAll("#govDocTbody tr").forEach((tr) => tr.classList.toggle("is-selected", tr === row));
        renderDocPreview(doc);
        if (activeGovernancePanelId() === "documents") selSetItem(doc.id);
      }
    });
    bindRowKeyboardActivation("govDocTbody", "[data-select-doc]");
    renderDocsTable();

    /* ── 7b. Ontology Canvas Keyboard Zoom Shortcuts (+ / - / 0 / f) ───────── */
    function triggerActiveOntologyZoomFit() {
      const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
      if (!panel || panel.hidden) return false;
      const activeView = panel.getAttribute("data-active-graph-view") || "instance";
      let targetBtn = null;
      if (activeView === "knowledge") targetBtn = document.getElementById("fdaiOntologyKgFit");
      else if (activeView === "lineage") targetBtn = document.getElementById("linZoomFitBtn");
      else if (activeView === "semantic") targetBtn = document.getElementById("ontoSemanticZoomFit");
      else {
        const pane = panel.querySelector(`[data-graph-view-pane="${CSS.escape(activeView)}"]`);
        targetBtn = pane?.querySelector('[data-svg-zoom="reset"]') || null;
      }
      if (targetBtn) {
        targetBtn.click();
        return true;
      }
      return false;
    }
    document.getElementById("fdaiOntologyKgCanvas")?.addEventListener("keydown", (e) => {
      if (e.key === "+" || e.key === "=") {
        e.preventDefault();
        document.getElementById("fdaiOntologyKgZoomIn")?.click();
      } else if (e.key === "-") {
        e.preventDefault();
        document.getElementById("fdaiOntologyKgZoomOut")?.click();
      } else if (e.key === "0" || e.key === "f" || e.key === "F") {
        e.preventDefault();
        document.getElementById("fdaiOntologyKgFit")?.click();
      }
    });
    document.addEventListener("keydown", (e) => {
      if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey) return;
      if (activeGovernancePanelId() !== "ontology") return;
      const t = e.target;
      if (t instanceof Element && (t.closest("input, textarea, select, [contenteditable='true']") || t.isContentEditable)) return;
      if (e.key === "0" || e.key === "f" || e.key === "F") {
        if (triggerActiveOntologyZoomFit()) e.preventDefault();
      }
    });

    /* ── 8. Cross-panel Jump Buttons & GitHub Workbench Item Delegation ───── */
    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const jumpBtn = e.target.closest("[data-jump-panel]");
      if (jumpBtn) {
        const pid = jumpBtn.getAttribute("data-jump-panel");
        if (pid) {
          if (window.fdaiNavigatePanel) window.fdaiNavigatePanel(pid);
          else location.hash = `tab=${pid}`;
        }
        return;
      }
      const wbItem = e.target.closest('.panel-view[data-panel-id="github"] [data-wb-item]');
      if (wbItem) {
        const gPanel = document.querySelector('.panel-view[data-panel-id="github"]');
        if (!gPanel) return;
        gPanel.querySelectorAll("[data-wb-item]").forEach((it) => it.classList.toggle("is-active", it === wbItem));
        const dTitle = gPanel.querySelector("[data-wb-detail-title]");
        const dSub = gPanel.querySelector("[data-wb-detail-sub]");
        const dBody = gPanel.querySelector("[data-wb-detail-body]");
        const dBadge = gPanel.querySelector("[data-wb-detail-badge]");
        if (dTitle) dTitle.textContent = wbItem.getAttribute("data-wb-title") || "";
        if (dSub) dSub.textContent = wbItem.getAttribute("data-wb-sub") || "";
        if (dBody) dBody.textContent = wbItem.getAttribute("data-wb-body") || "";
        setBadgeEl(dBadge, wbItem.getAttribute("data-wb-tone") || "live", wbItem.getAttribute("data-wb-status") || "동기화됨", true);
        const sha = wbItem.getAttribute("data-wb-sha") || "";
        const copyBtn = document.getElementById("githubCopyShaBtn");
        if (copyBtn) {
          copyBtn.setAttribute("data-copy-text", sha);
          copyBtn.hidden = !sha;
        }
        const digEl = document.getElementById("githubReadmeDigest");
        if (digEl) digEl.textContent = wbItem.getAttribute("data-wb-digest") || "미수집 (-)";
        const srcId = wbItem.getAttribute("data-wb-source-id") || wbItem.getAttribute("data-wb-title") || "";
        if (srcId && activeGovernancePanelId() === "github") selSetItem(`github:${srcId}`);
      }
      const trustRow = e.target.closest("[data-trust-item]");
      if (trustRow) {
        const tid = trustRow.getAttribute("data-trust-item") || "";
        trustRow.closest("tbody")?.querySelectorAll("tr").forEach((tr) => tr.classList.toggle("is-selected", tr === trustRow));
        if (tid && activeGovernancePanelId() === "trust-routing") selSetItem(tid);
        return;
      }
      const scopeRow = e.target.closest("[data-scope-item]");
      if (scopeRow) {
        const sid = scopeRow.getAttribute("data-scope-item") || "";
        scopeRow.closest("tbody")?.querySelectorAll("tr").forEach((tr) => tr.classList.toggle("is-selected", tr === scopeRow));
        if (sid && activeGovernancePanelId() === "scope") selSetItem(sid);
        return;
      }
      const blastAffRow = e.target.closest("[data-blast-aff-item]");
      if (blastAffRow) {
        const bid = blastAffRow.getAttribute("data-blast-aff-item") || "";
        blastAffRow.closest("tbody")?.querySelectorAll("tr").forEach((tr) => tr.classList.toggle("is-selected", tr === blastAffRow));
        if (bid && activeGovernancePanelId() === "blast-radius") selSetItem(bid);
        return;
      }
      const knowRow = e.target.closest("[data-knowledge-item]");
      if (knowRow) {
        const kid = knowRow.getAttribute("data-knowledge-item") || "";
        knowRow.closest("tbody")?.querySelectorAll("tr").forEach((tr) => tr.classList.toggle("is-selected", tr === knowRow));
        if (kid && activeGovernancePanelId() === "knowledge") selSetItem(kid);
      }
    });

    /* ── 9. Pure-Rust Live API Hydration Bridge (/api/v4/governance/*) ────── */
    const PANEL_API_MAP = {
      "rules": "/api/v4/governance/rules",
      "trust-routing": "/api/v4/governance/trust-routing",
      "ontology": "/api/v4/governance/ontology/instances",
      "scope": "/api/v4/governance/scope",
      "architecture": "/api/v4/governance/architecture",
      "blast-radius": "/api/v4/governance/blast-radius",
      "promotion-gates": "/api/v4/governance/promotion-gates",
      "change-policies": "/api/v4/changes/policies",
      "workflow-builder": "/api/v4/governance/workflows",
      "automation-blueprints": "/api/v4/operations/automation-blueprints",
      "knowledge": "/api/v4/governance/knowledge",
      "github": "/api/v4/governance/knowledge/github",
      "gitlab": "/api/v4/governance/knowledge/gitlab",
      "azure-devops": "/api/v4/governance/knowledge/azure-devops",
      "documents": "/api/v4/governance/documents"
    };
    let lastLivePulse = null;
    let lastPulseTickHandled = -1;
    let livePulseRefreshing = false;

    function isGovernanceLiveMode() {
      const live = window.fdaiV4Live;
      return !live || typeof live.isLiveMode !== "function" ? true : live.isLiveMode();
    }

    function shortRefName(ref) {
      const s = String(ref || "").trim();
      if (!s) return "";
      const parts = s.split("/").filter(Boolean);
      return parts.length ? parts[parts.length - 1] : s;
    }

    function setPanelStatPillMeta(panelId, idx, val, meta, facts, body, tech, opts) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      const pill = panel.querySelectorAll(".stat-strip .stat-pill")[idx];
      if (!pill) return;
      const vEl = pill.querySelector(".stat-pill-v");
      if (vEl && val != null) vEl.textContent = String(val);
      if (meta != null) pill.setAttribute("data-drawer-meta", String(meta));
      if (facts != null) pill.setAttribute("data-drawer-facts", String(facts));
      if (body != null) pill.setAttribute("data-drawer-body", String(body));
      if (tech != null && String(tech).trim()) pill.setAttribute("data-drawer-tech", String(tech));
      else pill.removeAttribute("data-drawer-tech");
      if (opts && typeof opts === "object") {
        if (opts.href) pill.setAttribute("data-drawer-href", String(opts.href));
        else if (opts.href === "") pill.removeAttribute("data-drawer-href");
        if (opts.hrefLabel) pill.setAttribute("data-drawer-href-label", String(opts.hrefLabel));
        else if (opts.href === "") pill.removeAttribute("data-drawer-href-label");
        if (opts.badge) pill.setAttribute("data-drawer-badge", String(opts.badge));
        else if (opts.badge === "") pill.removeAttribute("data-drawer-badge");
        if (opts.tone) pill.setAttribute("data-drawer-tone", String(opts.tone));
        else if (opts.tone === "") pill.removeAttribute("data-drawer-tone");
      }
    }

    function renderLiveBadgeWithPulse(panelId, state, source) {
      const badge = document.getElementById("govLiveStatusBadge");
      if (!badge) return;
      if (!isGovernanceLiveMode() || source === "sample") {
        setBadgeEl(badge, "human", "Sample 모드 (표본 데이터)", true);
        badge.setAttribute("data-ut-tip", "시뮬레이션 표본 데이터를 표시 중입니다. Live 버튼을 선택하면 실측 DB/API 데이터로 전환됩니다.");
        return;
      }
      if (lastLivePulse && lastLivePulse.measurement_status === "measured") {
        const resCnt = Number(lastLivePulse.ontology_resources_total ?? lastLivePulse.azure_resources_total ?? 0);
        const lat = lastLivePulse.db_latency_ms != null ? `${lastLivePulse.db_latency_ms}ms` : "-";
        const ll = lastLivePulse.latest_lineage || null;
        const latestShort = ll && ll.subject_ref ? shortRefName(ll.subject_ref) : "";
        const mutKo = ll && ll.mutation_kind ? hMode(ll.mutation_kind) : "";
        const latestPart = latestShort ? ` · 최근 갱신: ${truncateAsciiEllipsis(latestShort, 20)}` : "";
        setBadgeEl(
          badge,
          "live",
          `실시간 연결 · 리소스 ${resCnt.toLocaleString("ko-KR")}개 · 응답 ${lat}${latestPart}`,
          true
        );
        badge.setAttribute(
          "data-ut-tip",
          latestShort
            ? `실시간 원장 동기화 정상 · 최근 대상: ${latestShort}${mutKo ? ` (${mutKo})` : ""} · DB 응답 ${lat}`
            : `실시간 원장 동기화 정상 · 관측 리소스 ${resCnt.toLocaleString("ko-KR")}개 · DB 응답 ${lat}`
        );
        return;
      }
      const srcSuffix = source === "postgres-direct" ? " · 실DB" : (source === "operator-service" ? " · 운영 API" : "");
      if (state === "measured") {
        setBadgeEl(badge, "live", `Live 실측 연결${srcSuffix}`, true);
      } else if (state === "partial") {
        setBadgeEl(badge, "sre", `부분 실측${srcSuffix}`, true);
      } else if (state === "loading") {
        setBadgeEl(badge, "neutral", "Live 실측 확인 중...", true);
      } else {
        setBadgeEl(badge, "neutral", "미측정 · 연결 대기", true);
      }
    }

    function updateLiveStatusBadge(panelId, state, source) {
      renderLiveBadgeWithPulse(panelId, state, source);
    }

    function updateHeaderSubFilterFromScopes(scopes) {
      if (!isGovernanceLiveMode()) return;
      const sel = document.querySelector("select[data-sub-filter]");
      if (!sel || !Array.isArray(scopes) || !scopes.length) return;
      const unique = [...new Set(scopes.filter(Boolean).map(String))];
      if (!unique.length) return;
      const prev = sel.value;
      clearEl(sel);
      sel.appendChild(mkEl("option", { value: "all" }, `구독: 전체 실측 스코프 (${unique.length})`));
      unique.forEach((s) => sel.appendChild(mkEl("option", { value: s }, `구독: ${s}`)));
      sel.value = unique.includes(prev) ? prev : "all";
    }

    function bindLiveGraphTreeClicks(panelEl) {
      if (!panelEl) return;
      panelEl.querySelectorAll(".graph-tree .tree-node-btn").forEach((btn) => {
        btn.addEventListener("click", () => {
          panelEl.querySelectorAll(".graph-tree .tree-node-btn").forEach((b) => b.classList.toggle("is-active", b === btn));
          const isOntoScope = panelEl.getAttribute("data-panel-id") === "ontology"
            || panelEl.hasAttribute("data-onto-grid")
            || Boolean(panelEl.closest && panelEl.closest('[data-panel-id="ontology"]'));
          const inspScope = (isOntoScope && typeof getOntologyInspectorAside === "function"
            ? getOntologyInspectorAside()
            : null) || panelEl;
          const setField = (sel, attr) => {
            const el = inspScope.querySelector(sel) || panelEl.querySelector(sel);
            const v = btn.getAttribute(attr);
            if (el && v) el.textContent = v;
          };
          setField("[data-ginsp-name]", "data-gnode-name");
          setField("[data-ginsp-type]", "data-gnode-type");
          setField("[data-ginsp-status]", "data-gnode-status");
          setField("[data-ginsp-lineage]", "data-gnode-lineage");
          setField("[data-ginsp-note]", "data-gnode-note");
        });
      });
    }
    function setPanelStatPillValues(panelId, values) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      const pills = panel.querySelectorAll(".stat-strip .stat-pill .stat-pill-v");
      values.forEach((val, idx) => {
        if (val != null && pills[idx]) {
          pills[idx].textContent = String(val);
        }
      });
    }
    function iconForResourceType(resType) {
      if (typeof window.fdaiResolveAzureIcon === "function") {
        return window.fdaiResolveAzureIcon(resType, "");
      }
      const t = String(resType || "").toLowerCase();
      if (t.includes("resource-group") || t.includes("resourcegroup")) return "/azure-icons/resource-groups.svg";
      if (t.includes("subscription")) return "/azure-icons/subscriptions.svg";
      if (t.includes("kubernetes") || t.includes("managedcluster")) return "/azure-icons/kubernetes-services.svg";
      if (t.includes("containerapp") || t.includes("container-app")) return "/azure-icons/container-apps.svg";
      if (t.includes("postgres")) return "/azure-icons/postgresql.svg";
      if (t.includes("cosmos")) return "/azure-icons/cosmos-db.svg";
      if (t.includes("mysql")) return "/azure-icons/mysql-server.svg";
      if (t.includes("sql")) return "/azure-icons/sql-database.svg";
      if (t.includes("keyvault") || t.includes("key-vault") || t.includes("secret-store") || t.includes("vault")) return "/azure-icons/key-vault.svg";
      if (t.includes("redis") || t.includes("cache")) return "/azure-icons/cache-redis.svg";
      if (t.includes("disk")) return "/azure-icons/disks.svg";
      if (t.includes("storage") || t.includes("blob")) return "/azure-icons/storage-account.svg";
      if (t.includes("servicebus") || t.includes("service-bus")) return "/azure-icons/service-bus.svg";
      if (t.includes("eventhub") || t.includes("event-hub")) return "/azure-icons/event-hubs.svg";
      if (t.includes("waf")) return "/azure-icons/waf-policy.svg";
      if (t.includes("firewall")) return "/azure-icons/firewall.svg";
      if (t.includes("load-balancer") || t.includes("loadbalancer")) return "/azure-icons/load-balancer.svg";
      if (t.includes("apim") || t.includes("apimanagement") || t.includes("api-gateway")) return "/azure-icons/api-management-services.svg";
      if (t.includes("gateway")) return "/azure-icons/application-gateway.svg";
      if (t.includes("registry") || t.includes("acr")) return "/azure-icons/container-registry.svg";
      if (t.includes("vmss") || t.includes("scaleset") || t.includes("scale-set")) return "/azure-icons/vm-scale-sets.svg";
      if (t.includes("virtualmachine") || t.includes("virtual-machine") || t.includes("compute.vm")) return "/azure-icons/virtual-machine.svg";
      if (t.includes("roleassignment") || t.includes("role-assignment") || t.includes("rbac")) return "/azure-icons/users.svg";
      if (t.includes("managed-identity") || t.includes("managedidentity") || t.includes("userassignedidentit")) return "/azure-icons/managed-identity.svg";
      if (t.includes("log workspace") || t.includes("log-workspace") || t.includes("operationalinsights") || t.includes("loganalytics") || t.includes("monitor") || t.includes("insights")) return "/azure-icons/monitor.svg";
      if (t.includes("subnet")) return "/azure-icons/subnet.svg";
      if (t.includes("private-endpoint") || t.includes("privateendpoint")) return "/azure-icons/private-endpoint.svg";
      if (t.includes("public-ip") || t.includes("publicip")) return "/azure-icons/public-ip.svg";
      if (t.includes("nsg") || t.includes("securitygroup")) return "/azure-icons/network-security-group.svg";
      if (t.includes("networkinterface") || t.includes("network.interface")) return "/azure-icons/network-interface.svg";
      if (t.includes("dns")) return "/azure-icons/dns-zones.svg";
      if (t.includes("network") || t.includes("vnet")) return "/azure-icons/virtual-network.svg";
      return "/azure-icons/resource-graph.svg";
    }
    function normalizeRuleCategory(rawCat) {
      const c = String(rawCat || "").trim().toLowerCase();
      if (c === "security" || c === "보안") return "보안";
      if (c === "compliance" || c === "규정 준수" || c === "규정준수") return "규정 준수";
      if (c === "cost" || c === "finops" || c === "비용") return "비용";
      if (c === "config_drift" || c === "change_safety" || c === "governance" || c === "변경안전" || c === "변경 안전") return "변경안전";
      if (c === "reliability" || c === "resilience" || c === "operations" || c === "availability" || c === "sre") return "SRE";
      return rawCat ? String(rawCat) : "SRE";
    }
    function normalizeRuleSource(rawSrc) {
      const s = String(rawSrc || "").trim().toLowerCase();
      if (s.includes("mcsb")) return "MCSB";
      if (s.includes("wara")) return "WARA";
      if (s.includes("caf")) return "CAF";
      if (s.includes("waf") || s.includes("best")) return "WAF";
      if (s.includes("azure_policy") || s.includes("azure-policy")) return "Azure Policy";
      if (s.includes("kube_bench") || s.includes("kube-bench")) return "kube-bench";
      if (s === "cis") return "CIS";
      if (s.includes("subscription-shield") || s.includes("subscription_shield")) return "Subscription Shield";
      if (s.includes("aks_baseline") || s.includes("aks-baseline")) return "AKS Baseline";
      if (s.includes("custom")) return "Custom";
      if (s.includes("atomic") || s.includes("fdai")) return "Atomic";
      return rawSrc ? String(rawSrc).toUpperCase() : "Catalog";
    }
    function hydrateLiveRulesFromApi(payload, appendMode) {
      if (!isGovernanceLiveMode()) return;
      const list = Array.isArray(payload?.rules) ? payload.rules : (Array.isArray(payload?.items) ? payload.items : []);
      rulesSourceMode = "live";
      rulesLiveStatusText = "";
      const mapped = list.map((raw) => {
        const id = String(raw.id || raw.rule_id || "RULE-UNKNOWN");
        const sev = normalizeSeverityLabel(raw.severity || "medium");
        const mandatory = Boolean(raw.mandatory_active) || isMandatorySeverity(sev);
        const enabled = mandatory ? true : Boolean(raw.enabled ?? (raw.origin === "active"));
        const resType = String(raw.resource_type || "azure.resource");
        const mode = String(raw.mode || (enabled ? "Enforce" : "Disabled"));
        const titleKo = String(raw.title_ko || raw.title || id);
        const titleEn = String(raw.title_en || "");
        const descKo = String(raw.description_ko || raw.summary || `${hResourceType(resType)} 대상 자동 점검 규칙입니다.`);
        const bo = raw.baseline_outcomes || null;
        const summaryCnt = window.__govRuleFindingsCounts && typeof window.__govRuleFindingsCounts[id] === "number"
          ? window.__govRuleFindingsCounts[id]
          : null;
        const measuredFindings = typeof raw.findings_24h === "number"
          ? raw.findings_24h
          : (summaryCnt !== null
            ? summaryCnt
            : (bo && bo.evaluated && typeof bo.violated === "number" ? bo.violated : null));
        return normalizeRuleActivation({
          id,
          title: titleKo,
          titleKo,
          titleEn,
          aliases: [raw.rule_id, raw.name, ...(Array.isArray(raw.aliases) ? raw.aliases : [])].filter((v) => typeof v === "string"),
          descriptionKo: descKo,
          origin: enabled ? "active" : "collected",
          catalogOrigin: String(raw.catalog_origin || raw.raw_origin || raw.origin || (enabled ? "active" : "collected")).toLowerCase(),
          enabled,
          mandatoryActive: mandatory,
          lockedMandatory: Boolean(raw.locked_mandatory) || String(raw.activation_policy || "") === "locked_constitutional_floor",
          exemptionAllowed: Boolean(raw.exemption_allowed),
          activationPolicy: String(raw.activation_policy || ""),
          signatureId: String(raw.signature_id || ""),
          category: normalizeRuleCategory(raw.category),
          severity: sev,
          source: normalizeRuleSource(raw.source),
          mode,
          findings24h: measuredFindings,
          icon: iconForResourceType(resType),
          resLabel: resType,
          objType: `Resource / ${resType}`,
          beforeAfter: String(raw.remediation_action || raw.remediates || "정책 기준 준수"),
          remediationAction: String(raw.remediation_action || raw.remediates || ""),
          remediationTemplateRef: String(raw.remediation_template_ref || ""),
          evaluatedProperties: String(raw.evaluated_properties || ""),
          triggerSignals: String(raw.trigger_signals || ""),
          sourceUrl: String(raw.source_url || ""),
          currentStateKo: String(raw.current_state_ko || ""),
          recommendedConfigKo: String(raw.recommended_config_ko || ""),
          benefitKo: String(raw.benefit_ko || ""),
          verifyKo: String(raw.verify_ko || ""),
          baselineOutcomes: bo,
          observationEvidence: raw.observation_evidence || null,
          summary: descKo,
          condition: String(raw.check_logic_body || raw.condition || raw.expression || `rule_id: ${id}\nseverity: ${sev}\nmandatory_active: ${mandatory}`),
          actState: "",
          actActors: String(raw.activation_updated_by || "system-policy"),
          actAt: raw.activation_updated_at ? hTimestamp(raw.activation_updated_at) : "실시간 동기화",
          history: [
            {
              title: mandatory ? "긴급·높음 필수 활성화 자동 적용" : (enabled ? "운영 활성 규칙 로드" : "운영 비활성 규칙 로드"),
              meta: String(raw.activation_reason || "운영 기준 실시간 동기화")
            }
          ],
          citations: [],
          findings: [],
          detailLoaded: raw.detail_loaded !== false
        });
      });
      if (appendMode) {
        const seenIds = new Set(RULES.map((r) => r.id));
        mapped.forEach((item) => {
          if (!seenIds.has(item.id)) RULES.push(item);
        });
      } else {
        RULES.length = 0;
        mapped.forEach((item) => RULES.push(item));
      }
      const sum = payload.summary || {};
      rulesLiveTotal = typeof payload.total === "number" ? payload.total : (typeof sum.total === "number" ? sum.total : mapped.length);
      rulesLiveFilteredTotal = typeof payload.filtered_total === "number" ? payload.filtered_total : rulesLiveTotal;
      rulesLiveOffset = typeof payload.offset === "number" ? payload.offset : 0;
      rulesHasMore = typeof payload.has_more === "boolean"
        ? payload.has_more
        : (RULES.length < rulesLiveFilteredTotal);
      const byOrigin = payload.facets?.by_origin || {};
      const byCategory = payload.facets?.by_category || {};
      const bySeverity = payload.facets?.by_severity || null;
      if (bySeverity && typeof bySeverity === "object") {
        rulesLiveSeverityFacets = {
          critical: Number(bySeverity.critical || 0),
          high: Number(bySeverity.high || 0),
          medium: Number(bySeverity.medium || 0),
          low: Number(bySeverity.low || 0)
        };
      }
      if (typeof sum.mandatory_count === "number") {
        rulesLiveMandatoryTotal = sum.mandatory_count;
      } else if (rulesLiveSeverityFacets) {
        rulesLiveMandatoryTotal = rulesLiveSeverityFacets.critical + rulesLiveSeverityFacets.high;
      }
      if (typeof sum.enabled_count === "number") {
        rulesLiveEnabledTotal = sum.enabled_count;
      } else if (typeof byOrigin.active === "number" && rulesLiveMandatoryTotal != null) {
        rulesLiveEnabledTotal = Math.max(byOrigin.active, rulesLiveMandatoryTotal);
      }
      if (typeof sum.disabled_count === "number") {
        rulesLiveDisabledTotal = sum.disabled_count;
      } else if (rulesLiveTotal != null && rulesLiveEnabledTotal != null) {
        rulesLiveDisabledTotal = Math.max(0, rulesLiveTotal - rulesLiveEnabledTotal);
      }
      if (typeof byOrigin.active === "number") rulesLiveActive = byOrigin.active;
      else if (typeof sum.enabled_count === "number") rulesLiveActive = sum.enabled_count;
      else if (rulesLiveActive == null) rulesLiveActive = mapped.filter((r) => r.enabled).length;
      if (typeof byOrigin.collected === "number") rulesLiveCollected = byOrigin.collected;
      else if (typeof sum.disabled_count === "number") rulesLiveCollected = sum.disabled_count;
      else if (rulesLiveCollected == null) rulesLiveCollected = mapped.filter((r) => !r.enabled).length;
      if (typeof byCategory.security === "number") rulesLiveSecurity = byCategory.security;
      else if (activeRail === "rules-security" && typeof payload.filtered_total === "number") rulesLiveSecurity = payload.filtered_total;
      if (typeof sum.subscription_shield_total === "number") rulesLiveSubShield = sum.subscription_shield_total;
      else if (activeRail === "rules-subscription-shield" && typeof payload.filtered_total === "number") rulesLiveSubShield = payload.filtered_total;
      if (typeof sum.locked_mandatory_count === "number") rulesLiveLockedMandatory = sum.locked_mandatory_count;
      const linkedRule = findRuleByDeepLink(selGetItem());
      if (linkedRule) selectedRuleId = linkedRule.id;
      else if (!RULES.some((r) => r.id === selectedRuleId)) selectedRuleId = RULES.length ? RULES[0].id : "";
      renderRulesTable();
      updateRulesInfiniteBar();
      if (!window.__govRuleFindingsFetching && !window.__govRuleFindingsCounts) {
        window.__govRuleFindingsFetching = true;
        fetch("/api/v4/governance/rules/findings-summary", { credentials: "same-origin" })
          .then((r) => (r.ok ? r.json() : null))
          .then((j) => {
            const counts = j && j.data && j.data.counts && typeof j.data.counts === "object" ? j.data.counts : null;
            if (counts) {
              window.__govRuleFindingsCounts = counts;
              let changed = false;
              RULES.forEach((rule) => {
                if (rule.findings24h == null && typeof counts[rule.id] === "number") {
                  rule.findings24h = counts[rule.id];
                  changed = true;
                }
              });
              if (changed) renderRulesTable();
            }
          })
          .catch(() => {})
          .finally(() => { window.__govRuleFindingsFetching = false; });
      }
      const badge = document.getElementById("govRulePolicySummaryBadge");
      if (badge && typeof sum.mandatory_count === "number") {
        const effEnabled = rulesLiveEnabledTotal != null ? rulesLiveEnabledTotal : sum.mandatory_count;
        const optEnabled = Math.max(0, effEnabled - sum.mandatory_count);
        const effDisabled = rulesLiveDisabledTotal != null
          ? rulesLiveDisabledTotal
          : Math.max(0, (rulesLiveTotal || 0) - effEnabled);
        setBadgeEl(
          badge,
          "live",
          `필수 잠금 ${Number(sum.mandatory_count).toLocaleString("ko-KR")} · 선택 활성 ${Number(optEnabled).toLocaleString("ko-KR")} · 비활성 ${Number(effDisabled).toLocaleString("ko-KR")}`,
          true
        );
      }
      if (!appendMode) {
        if (!loadedLiveFrameworks.size) loadLiveFramework("fw-mcsb", true);
        if (!secPostureCache && typeof loadLiveSecurityPosture === "function") {
          loadLiveSecurityPosture();
        }
      }
    }

    function updateRulesInfiniteBar() {
      const bar = document.getElementById("govRulesInfiniteBar");
      const info = document.getElementById("govRulesInfiniteInfo");
      const btn = document.getElementById("govRulesLoadMoreBtn");
      if (!bar) return;
      if (!isGovernanceLiveMode() || activeRail.startsWith("fw-") || activeRail.startsWith("sec-") || activeRail === "adv-waf") {
        bar.hidden = true;
        return;
      }
      bar.hidden = false;
      if (info) {
        info.textContent = rulesInfLoading
          ? `규칙 추가 불러오는 중… (현재 ${RULES.length.toLocaleString("ko-KR")} / ${rulesLiveFilteredTotal.toLocaleString("ko-KR")}건)`
          : `로드됨 ${RULES.length.toLocaleString("ko-KR")} / 전체 ${rulesLiveFilteredTotal.toLocaleString("ko-KR")}건${rulesHasMore ? " · 스크롤하면 자동으로 이어서 로드됩니다" : " · 모두 표시됨"}`;
      }
      if (btn) {
        btn.hidden = !rulesHasMore;
        btn.disabled = rulesInfLoading;
        btn.textContent = rulesInfLoading ? "불러오는 중…" : `${RULES_PAGE_SIZE}건 더 보기`;
      }
    }

    async function fetchLiveRulesPage(opts = {}) {
      if (!isGovernanceLiveMode()) return;
      const live = window.fdaiV4Live;
      if (!live || typeof live.fetchJson !== "function") return;
      const reset = opts.reset !== false;
      if (!reset && (rulesInfLoading || !rulesHasMore)) return;
      const nextOffset = reset ? 0 : (rulesLiveOffset + RULES_PAGE_SIZE);
      const q = (opts.search !== undefined ? opts.search : (document.getElementById("govRuleSearch")?.value || "")).trim();
      const originVal = opts.origin !== undefined
        ? opts.origin
        : (activeRail === "rules-active" ? "active" : (activeRail === "rules-collected" ? "collected" : ""));
      const domCat = document.getElementById("govRuleCat")?.value || "all";
      const catApiMap = { "보안": "security", "규정 준수": "compliance", "SRE": "reliability", "변경안전": "config_drift", "비용": "cost" };
      const catVal = opts.category !== undefined
        ? opts.category
        : (domCat !== "all"
          ? (catApiMap[domCat] || domCat)
          : ((activeRail === "rules-security" || activeRail === "rules-subscription-shield") ? "security" : ""));
      const domSev = document.getElementById("govRuleSev")?.value || "all";
      const sevApiMap = { "긴급": "critical", "높음": "high", "보통": "medium", "낮음": "low" };
      const sevVal = opts.severity !== undefined
        ? opts.severity
        : (domSev !== "all" ? (sevApiMap[domSev] || domSev) : "");
      const domSrc = document.getElementById("govRuleSrc")?.value || "all";
      const srcApiMap = {
        "Subscription Shield": "subscription-shield",
        "Azure Policy": "azure_policy",
        "kube-bench": "kube_bench",
        "AKS Baseline": "aks_baseline"
      };
      const fwVal = opts.framework !== undefined
        ? opts.framework
        : (activeRail === "rules-subscription-shield"
          ? "subscription-shield"
          : (domSrc !== "all" ? (srcApiMap[domSrc] || domSrc.toLowerCase()) : ""));
      const domMode = document.getElementById("govRuleMode")?.value || "all";
      const actVal = document.getElementById("govRuleActState")?.value || "all";
      const qs = new URLSearchParams({
        limit: String(RULES_PAGE_SIZE),
        offset: String(nextOffset),
        view: "summary"
      });
      if (q) qs.set("search", q);
      if (originVal) qs.set("origin", originVal);
      if (catVal) qs.set("category", catVal);
      if (sevVal) qs.set("severity", sevVal);
      if (fwVal) qs.set("framework", fwVal);
      if (domMode !== "all") qs.set("mode", domMode);
      if (actVal !== "all") qs.set("activation_state", actVal);

      const cacheMap = (window.__govRulesPageCache ||= new Map());
      const pageCacheKey = `${governanceDataEpoch}:${qs.toString()}`;
      if (reset && !opts.bypassCache) {
        const hit = cacheMap.get(pageCacheKey);
        if (hit && (Date.now() - hit.ts) < 20000) {
          rulesReqSeq += 1;
          rulesInfLoading = false;
          rulesLoadedRail = activeRail;
          hydrateLiveRulesFromApi(hit.data, false);
          if (activeGovernancePanelId() === "rules") await applyUrlStateToActivePanel(window.FdaiUrlState?.get() || {}, true, { fromRulesPage: true });
          return;
        }
      }

      const seq = ++rulesReqSeq;
      const reqRail = activeRail;
      rulesInfLoading = true;
      updateRulesInfiniteBar();
      const res = await govFetchAbortable("rules:page", `/api/v4/governance/rules?${qs.toString()}`);
      if (seq !== rulesReqSeq || res?.aborted || !isGovernanceLiveMode()) {
        if (seq === rulesReqSeq) {
          rulesInfLoading = false;
          updateRulesInfiniteBar();
        }
        return;
      }
      rulesInfLoading = false;
      if (res && res.ok && res.data && res.data.measurement_state === "measured" && res.data.data) {
        if (reset) {
          if (cacheMap.size >= 24) {
            const oldestKey = cacheMap.keys().next().value;
            if (oldestKey !== undefined) cacheMap.delete(oldestKey);
          }
          cacheMap.set(pageCacheKey, { ts: Date.now(), data: res.data.data });
        }
        rulesLoadedRail = reqRail;
        hydrateLiveRulesFromApi(res.data.data, !reset);
        if (activeGovernancePanelId() === "rules") await applyUrlStateToActivePanel(window.FdaiUrlState?.get() || {}, true, { fromRulesPage: true });
      } else {
        updateRulesInfiniteBar();
      }
    }

    async function fetchLazyRuleDetail(rule) {
      if (!rule || !rule.id || rule.detailLoaded) return;
      if (ruleDetailCache.has(rule.id)) {
        Object.assign(rule, ruleDetailCache.get(rule.id), { detailLoaded: true });
        if (selectedRuleId === rule.id) renderInspectorRule(rule);
        return;
      }
      const res = await govFetchAbortable("rules:detail", `/api/v4/governance/rules/${encodeURIComponent(rule.id)}`);
      if (!isGovernanceLiveMode() || res?.aborted || !res || !res.ok || !res.data?.data?.rule) return;
      const raw = res.data.data.rule;
      const patch = {
        descriptionKo: String(raw.description_ko || raw.summary || rule.descriptionKo || ""),
        summary: String(raw.description_ko || raw.summary || rule.summary || ""),
        currentStateKo: String(raw.current_state_ko || ""),
        recommendedConfigKo: String(raw.recommended_config_ko || ""),
        benefitKo: String(raw.benefit_ko || ""),
        verifyKo: String(raw.verify_ko || ""),
        remediationTemplateRef: String(raw.remediation_template_ref || ""),
        evaluatedProperties: String(raw.evaluated_properties || ""),
        triggerSignals: String(raw.trigger_signals || ""),
        sourceUrl: String(raw.source_url || ""),
        baselineOutcomes: raw.baseline_outcomes || null,
        observationEvidence: raw.observation_evidence || rule.observationEvidence || null,
        condition: String(raw.check_logic_body || raw.condition || rule.condition || ""),
        actActors: String(raw.activation_updated_by || "system-policy"),
        actAt: raw.activation_updated_at ? hTimestamp(raw.activation_updated_at) : "실시간 동기화",
        detailLoaded: true
      };
      ruleDetailCache.set(rule.id, patch);
      Object.assign(rule, patch);
      if (selectedRuleId === rule.id) renderInspectorRule(rule);
    }

    document.getElementById("govRulesLoadMoreBtn")?.addEventListener("click", () => {
      fetchLiveRulesPage({ reset: false });
    });
    if (typeof IntersectionObserver === "function") {
      const sentinel = document.getElementById("govRulesInfiniteSentinel");
      if (sentinel) {
        const obs = new IntersectionObserver((entries) => {
          if (entries.some((e) => e.isIntersecting)) {
            if (isGovernanceLiveMode() && activeGovernancePanelId() === "rules" && !activeRail.startsWith("fw-") && !activeRail.startsWith("sec-") && activeRail !== "adv-waf" && rulesHasMore && !rulesInfLoading) {
              fetchLiveRulesPage({ reset: false });
            }
          }
        }, { rootMargin: "240px 0px" });
        obs.observe(sentinel);
      }
    }

    let liveRuleSearchTimer = 0;
    document.getElementById("govRuleSearch")?.addEventListener("input", () => {
      if (!isGovernanceLiveMode()) return;
      const q = (document.getElementById("govRuleSearch")?.value || "").trim();
      if (window.FdaiUrlState && activeGovernancePanelId() === "rules") {
        window.FdaiUrlState.set({ q: q || null });
      }
      window.clearTimeout(liveRuleSearchTimer);
      liveRuleSearchTimer = window.setTimeout(() => {
        fetchLiveRulesPage({ reset: true, search: q });
      }, 240);
    });

    function loadLiveFramework(fwKey, countsOnly) {
      const key = `${governanceDataEpoch}:${fwKey}:${Boolean(countsOnly)}`;
      if (pendingLiveFrameworks.has(key)) return pendingLiveFrameworks.get(key);
      const request = fetchLiveFramework(fwKey, countsOnly).finally(() => pendingLiveFrameworks.delete(key));
      pendingLiveFrameworks.set(key, request);
      return request;
    }

    async function fetchLiveFramework(fwKey, countsOnly) {
      if (!isGovernanceLiveMode()) return;
      const epoch = governanceDataEpoch;
      const live = window.fdaiV4Live;
      if (!live || typeof live.fetchJson !== "function") return;
      const apiKey = fwKey.replace(/^fw-/, "");
      if (!countsOnly && loadedLiveFrameworks.has(fwKey)) {
        renderFrameworkMatrix(fwKey);
        return;
      }
      const lim = countsOnly ? 1 : 100;
      const res = await live.fetchJson(`/api/v4/governance/frameworks?framework=${encodeURIComponent(apiKey)}&limit=${lim}`);
      if (!isGovernanceLiveMode() || epoch !== governanceDataEpoch) return;
      if (countsOnly && loadedLiveFrameworks.has(fwKey)) return;
      if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured" || !res.data.data) {
        ["govFwCountMcsb", "govFwCountCaf", "govFwCountWara", "govFwCountMsrc", "govFwCountWaf"].forEach((id) => {
          const el = document.getElementById(id);
          if (el && !loadedLiveFrameworks.size) el.textContent = "-";
        });
        FRAMEWORKS[fwKey] = {
          title: `${fwKey.toUpperCase()} 기준 평가 (미측정)`,
          desc: "프레임워크 기준 데이터를 불러오지 못해 미측정 상태로 표시합니다.",
          summaryText: "미측정 · 프레임워크 기준 연결 대기",
          notMeasured: true,
          emptyMessage: "미측정 · 프레임워크 기준 데이터를 불러올 수 없습니다.",
          items: []
        };
        if (!countsOnly) loadedLiveFrameworks.add(fwKey);
        if (activeRail === fwKey) renderFrameworkMatrix(fwKey);
        return;
      }
      const d = res.data.data;
      const c = d.counts || {};
      const setCnt = (id, v) => {
        const el = document.getElementById(id);
        if (el) el.textContent = typeof v === "number" ? Number(v).toLocaleString("ko-KR") : "-";
      };
      setCnt("govFwCountMcsb", c.mcsb);
      setCnt("govFwCountCaf", c.caf);
      setCnt("govFwCountWara", c.wara);
      setCnt("govFwCountMsrc", c.msrc);
      setCnt("govFwCountWaf", c.waf);
      if (typeof c.casa === "number") setCnt("govFwCountCasa", c.casa);
      if (typeof c.alz_review === "number") setCnt("govFwCountAlzReview", c.alz_review);
      if (typeof c.golive === "number") setCnt("govFwCountGolive", c.golive);
      if (typeof c.mission_critical === "number") setCnt("govFwCountMissionCritical", c.mission_critical);
      if (typeof c.waf_maturity === "number") setCnt("govFwCountWafMaturity", c.waf_maturity);
      if (typeof c.finops === "number") setCnt("govFwCountFinops", c.finops);
      if (typeof c.devops === "number") setCnt("govFwCountDevops", c.devops);

      const isCsaAssessment = Boolean(d.is_csa_assessment);
      const csaSum = d.csa_summary || null;

      const metaMap = {
        "fw-mcsb": {
          title: `보안 벤치마크 (MCSB · 실측 ${c.mcsb ?? 0}건)`,
          desc: `MCSB 공식 보안 벤치마크 (${d.framework_version || "v1"}) 실측 통제항목`
        },
        "fw-caf": {
          title: `클라우드 도입 프레임워크 (CAF · 실측 ${c.caf ?? 0}건)`,
          desc: `CAF 클라우드 도입 기준 (${d.framework_version || "v1"}) 실측 통제항목`
        },
        "fw-wara": {
          title: `신뢰성 평가 (WARA · 실측 ${c.wara ?? 0}건)`,
          desc: `WARA 신뢰성·복원력 아키텍처 실측 권고안`
        },
        "fw-waf": {
          title: `권장 모범 사례 (WAF · 실측 ${c.waf ?? 0}건)`,
          desc: `WAF 아키텍처 모범 사례 (${d.framework_version || "v1"}) 실측 기준`
        },
        "fw-msrc": {
          title: `보안 권고 (MSRC CSAF 긴급 · ${Number(c.msrc ?? 0).toLocaleString("ko-KR")}건)`,
          desc: `MSRC CSAF ${d.msrc_summary?.source_revision || "카탈로그"} 기준 실제 악용(KEV ${Number(d.msrc_summary?.exploited_count || 0).toLocaleString("ko-KR")}) · 미패치 공개 CVE(${Number(d.msrc_summary?.publicly_disclosed_count || 0).toLocaleString("ko-KR")}) · 런타임 탐지(${Number(d.msrc_summary?.runtime_detected_cves || 0).toLocaleString("ko-KR")}) 핵심 권고만 선별 표시 · 전체 ${Number(d.msrc_summary?.total_cves || 0).toLocaleString("ko-KR")} CVE는 '3. CVE 취약점 · 사전 보안 점검 → 전체 CVE · 크로스워크'에서 조회`
        }
      };
      if (isCsaAssessment) {
        metaMap[fwKey] = {
          title: `${d.title_ko || d.title_en || fwKey} · ${Number(csaSum?.total || 0)}문항`,
          desc: `${d.description_ko || ""} (공식 버전 ${d.framework_version || "pinned"} · 예상 소요 ${d.duration_label || "-"})`
        };
      }

      const rawControls = Array.isArray(d.controls) ? d.controls : [];
      const mappedItems = rawControls.map((ctrl) => {
        const sev = normalizeSeverityLabel(ctrl.severity || "medium");
        const sat = String(ctrl.satisfaction || "unknown").toLowerCase();
        const enabledMode = ctrl.enablement?.mode || "shadow";
        const enabledModeKo = hMode(enabledMode);
        const aState = String(ctrl.assessment_state || "");
        const aTier = String(ctrl.automation_tier || "");
        let tone = sat === "satisfied" || sat === "active" || sat === "compliant"
          ? "live"
          : (sat === "violated" || sat === "failed" ? "sec" : (sev === "긴급" || sev === "높음" ? "sre" : "neutral"));
        let statusLabel = sat === "unknown"
          ? `기준 등록 (${enabledModeKo})`
          : `${hMode(sat)} (${enabledModeKo})`;
        let covLabel = (Array.isArray(ctrl.rule_ids) && ctrl.rule_ids.length) ? `규칙 ${ctrl.rule_ids.length}건 연계` : "수동/증적 점검";
        if (isCsaAssessment) {
          const tierKo = aTier === "automated" ? "자동 관측" : (aTier === "semi_automated" ? "반자동 관측" : "수동 증적");
          covLabel = ctrl.in_scope === false
            ? `구독 미사용 (${ctrl.azure_service || "서비스"})`
            : `${tierKo} · 선택지 ${(ctrl.choices || []).length}개`;
          if (aState === "operator_interviewed") {
            tone = "live";
            statusLabel = "인터뷰 응답 완료";
          } else if (aState === "auto_violated") {
            tone = "sec";
            statusLabel = `자동 관측 · 개선 필요 (${ctrl.auto_prefill?.violated || 0}건)`;
          } else if (aState === "auto_compliant") {
            tone = "live";
            statusLabel = `자동 관측 · 준수 (${ctrl.auto_prefill?.compliant || 0}건)`;
          } else if (aState === "not_in_scope") {
            tone = "neutral";
            statusLabel = "해당 없음 (미사용 서비스)";
          } else if (aState === "interview_required") {
            tone = "human";
            statusLabel = "인터뷰 필요 (미식별)";
          } else {
            tone = "sre";
            statusLabel = "관측 대기 · 인터뷰 보완";
          }
        } else if (ctrl.observation_evidence || ctrl.interview_request || fwKey === "fw-msrc") {
          const isMsrc = fwKey === "fw-msrc";
          const matchedCnt = Number(ctrl.observation_evidence?.summary?.matched_total || 0);
          const rtDetected = Boolean(ctrl.cve_detail?.runtime_detected || Number(ctrl.auto_prefill?.violated || 0) > 0);
          if (isMsrc) {
            if (rtDetected) {
              covLabel = "런타임 실측 탐지";
            } else if (matchedCnt > 0) {
              covLabel = `후보 리소스 ${matchedCnt}개`;
            } else if (aState === "not_in_scope") {
              covLabel = "구독 미사용";
            } else {
              covLabel = "카탈로그 권고 · 수동 확인";
            }
          } else if (matchedCnt > 0) {
            covLabel = `관측 리소스 ${matchedCnt}개`;
          }
          if (aState === "operator_interviewed") {
            if (sat === "not_applicable") {
              tone = "neutral";
              statusLabel = "비영향 확인 (인터뷰)";
            } else if (sat === "unverified") {
              tone = "sre";
              statusLabel = "패치 일정 수립 (인터뷰)";
            } else if (sat === "mitigated") {
              tone = "live";
              statusLabel = "완화 적용 확인 (인터뷰)";
            } else {
              tone = "live";
              statusLabel = "인터뷰 응답 완료";
            }
          } else if (aState === "auto_violated") {
            tone = "sec";
            statusLabel = isMsrc
              ? "실측 탐지 · 조치 필요"
              : `자동 관측 · 개선 필요 (${ctrl.auto_prefill?.violated || 0}건)`;
          } else if (aState === "auto_compliant") {
            tone = "live";
            statusLabel = `자동 관측 · 준수 (${ctrl.auto_prefill?.compliant || 0}건)`;
          } else if (aState === "not_in_scope") {
            tone = "neutral";
            statusLabel = "해당 없음 (구독 미사용)";
          } else if (aState === "interview_required") {
            tone = "human";
            statusLabel = isMsrc
              ? (matchedCnt > 0 ? "후보 리소스 식별 · 확인 필요" : "관측 대기 · 적용 여부 확인")
              : "최소 확인 인터뷰 요청 (High)";
          } else if (aState === "awaiting_evidence" && isMsrc) {
            tone = "neutral";
            statusLabel = "관측 대기 · 증적 보완";
          }
        }
        const linked = Array.isArray(ctrl.rule_ids) ? ctrl.rule_ids.slice() : [];
        const titleKo = String(ctrl.title_ko || ctrl.title || ctrl.control_id || "-");
        const titleEn = String(ctrl.title || ctrl.title_ko || ctrl.control_id || "-");
        const domainKo = String(ctrl.area_ko || ctrl.area || "일반 기준");
        const domainEn = String(ctrl.area || ctrl.area_ko || "General");
        const guidanceKo = String(ctrl.rationale_ko || `${domainKo} 통제 기준(${ctrl.control_id || ""})에 대한 실DB 평가 항목입니다.`);
        const guidanceEn = String(ctrl.rationale || guidanceKo);
        return {
          id: String(ctrl.control_id || ctrl.id || "-"),
          code: String(ctrl.code || ctrl.control_id || ""),
          title: isGovEnglishLocale() ? titleEn : titleKo,
          titleKo,
          titleEn,
          domain: isGovEnglishLocale() ? domainEn : domainKo,
          domainKo,
          domainEn,
          cov: covLabel,
          status: statusLabel,
          tone,
          citing: linked,
          sourceUrl: String(ctrl.source_url || ""),
          guidance: isGovEnglishLocale() ? guidanceEn : guidanceKo,
          guidanceKo,
          guidanceEn,
          isCsaAssessment,
          assessmentKey: String(ctrl.framework || apiKey),
          automationTier: aTier,
          assessmentState: aState,
          questionType: String(ctrl.question_type || "multiSelect"),
          ownerSlot: String(ctrl.owner_slot || "governance-owner"),
          cadenceDays: Number(ctrl.cadence_days || 90),
          azureService: String(ctrl.azure_service || ""),
          inScope: ctrl.in_scope !== undefined ? ctrl.in_scope : null,
          choices: Array.isArray(ctrl.choices) ? ctrl.choices : [],
          interview: ctrl.interview || null,
          interviewRequest: ctrl.interview_request || null,
          observationEvidence: ctrl.observation_evidence || null,
          autoPrefill: ctrl.auto_prefill || null,
          cveDetail: ctrl.cve_detail || null
        };
      });

      const meta = metaMap[fwKey] || { title: fwKey, desc: "실측 프레임워크 기준" };
      const iqSum = d.interview_queue_summary || null;
      const iqSuffix = iqSum && !isCsaAssessment
        ? ` · 자동 관측 ${Number(iqSum.auto_observed_count || 0)}건 · 최소 확인 인터뷰 요청(High) ${Number(iqSum.open_high_impact_count || 0)}건`
        : "";
      const msrcSum = d.msrc_summary || null;
      const summaryText = isCsaAssessment && csaSum
        ? `자동 관측 ${csaSum.automated} · 반자동 ${csaSum.semi_automated} · 조직/수동 ${csaSum.manual_evidence} | 인터뷰 완료 ${csaSum.interviewed} · 미식별(인터뷰 필요) ${csaSum.interview_required}${csaSum.not_in_scope_count > 0 ? ` · 미사용 서비스 ${csaSum.not_in_scope_count}` : ""}`
        : (fwKey === "fw-msrc" && msrcSum
          ? `런타임 실측 탐지 ${Number(msrcSum.runtime_violated_count ?? 0).toLocaleString("ko-KR")}건 · 확인 필요(인터뷰) ${Number(iqSum?.open_high_impact_count || 0).toLocaleString("ko-KR")}건 · 인터뷰 완료 ${Number(iqSum?.answered_count || 0).toLocaleString("ko-KR")}건${Number(iqSum?.not_in_scope_count || 0) > 0 ? ` · 구독 미사용 ${Number(iqSum.not_in_scope_count).toLocaleString("ko-KR")}건` : ""}`
          : `전체 5개 프레임워크 실측 합계 ${Number(d.total_frameworks_controls || 0).toLocaleString("ko-KR")}건 (MCSB ${c.mcsb ?? "-"} · CAF ${c.caf ?? "-"} · WARA ${c.wara ?? "-"} · WAF ${c.waf ?? "-"} · MSRC ${c.msrc ?? "-"})${iqSuffix}`);
      FRAMEWORKS[fwKey] = {
        title: meta.title,
        desc: meta.desc,
        isCsaAssessment,
        csaSummary: csaSum,
        summaryText,
        emptyMessage: "해당 프레임워크에 수집된 통제 기준이 없습니다.",
        items: mappedItems
      };
      if (!countsOnly) {
        loadedLiveFrameworks.add(fwKey);
      }

      const domSel = document.getElementById("govFwDomainFilter");
      if (domSel && (domSel.getAttribute("data-fw-loaded") || "").startsWith(fwKey)) {
        domSel.removeAttribute("data-fw-loaded");
      }
      if (activeRail === fwKey) {
        renderFrameworkMatrix(fwKey);
      }
    }

    /* ── 9b-sec. Security Governance (MSRC 9,058 CVEs · 10 Unknown-Vuln LLM Lenses · Policies) ── */
    function fmtNumKo(v) {
      return typeof v === "number" && Number.isFinite(v) ? Number(v).toLocaleString("ko-KR") : "미측정";
    }

    function setSecPaneBusy(isBusy) {
      const pane = document.getElementById("govSecurityVulnPane");
      if (pane) pane.setAttribute("aria-busy", isBusy ? "true" : "false");
    }

    function bindSecRowKeyboard(el, onActivate) {
      if (!el || typeof onActivate !== "function") return;
      el.setAttribute("tabindex", "0");
      el.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          onActivate();
        }
      });
    }

    function renderSecErrorState(title, message) {
      const statusBadge = document.getElementById("govSecStatusBadge");
      const titleEl = document.getElementById("govSecTitle");
      const bannerEl = document.getElementById("govSecBannerText");
      const thead = document.getElementById("govSecThead");
      const tbody = document.getElementById("govSecTbody");
      const extraCards = document.getElementById("govSecExtraCards");
      const ladderGrid = document.getElementById("govSecLadderGrid");
      setSecPaneBusy(false);
      if (titleEl && title) titleEl.textContent = title;
      if (bannerEl && message) bannerEl.textContent = message;
      setBadgeEl(statusBadge, "sec", "미측정 · 응답 오류", true);
      if (thead) clearEl(thead);
      if (tbody) {
        clearEl(tbody);
        const tr = mkEl("tr");
        tr.appendChild(mkEl("td", { colSpan: "5", className: "cell-muted" }, message || "미측정 · 보안 거버넌스 데이터를 불러오지 못했습니다."));
        tbody.appendChild(tr);
      }
      if (extraCards) clearEl(extraCards);
      if (ladderGrid) clearEl(ladderGrid);
    }

    function renderSecKpiCards(cards) {
      const grid = document.getElementById("govSecKpiGrid");
      if (!grid) return;
      clearEl(grid);
      cards.forEach((c) => {
        const interactive = typeof c.onClick === "function";
        const box = mkEl(interactive ? "button" : "div", {
          ...(interactive ? { type: "button", "aria-pressed": String(Boolean(c.active)) } : {}),
          className: `gov-sec-kpi${interactive ? " is-clickable" : ""}${c.active ? " is-active" : ""}`,
          ...(c.sub ? { title: c.sub } : {})
        });
        const top = mkEl("div", { className: "gov-sec-kpi-head" });
        top.appendChild(mkEl("span", { className: "gov-sec-kpi-label" }, c.label));
        top.appendChild(mkEl("strong", { className: "gov-sec-kpi-val" }, c.value));
        box.appendChild(top);
        if (c.sub) box.appendChild(mkEl("span", { className: "gov-sec-kpi-sub" }, c.sub));
        if (interactive) box.addEventListener("click", c.onClick);
        grid.appendChild(box);
      });
    }

    function renderSecurityInspectorDetail(item) {
      if (!item) return;
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      set("inspRuleId", item.id || "-");
      set("inspRuleTitle", item.title || "-");
      const titleEnEl = document.getElementById("inspRuleTitleEn");
      if (titleEnEl) {
        const rawSub = String(item.subtitle || "").trim();
        const hideEnglishInKo = !isGovEnglishLocale() && /[A-Za-z]{2,}\s+[A-Za-z]{2,}/.test(rawSub) && !/[가-힣]/.test(rawSub);
        if (rawSub && !hideEnglishInKo) {
          titleEnEl.textContent = rawSub;
          titleEnEl.hidden = false;
        } else {
          titleEnEl.textContent = "";
          titleEnEl.hidden = true;
        }
      }
      const copyBtn = document.getElementById("inspRuleCopyBtn");
      if (copyBtn) copyBtn.setAttribute("data-copy-text", item.id || "");
      const badges = document.getElementById("inspRuleBadges");
      if (badges) {
        clearEl(badges);
        (item.badges || []).forEach((b) => {
          const sp = mkEl("span", { className: `cs-badge tone-${b.tone || "neutral"}` });
          sp.appendChild(mkEl("span", { className: "cs-dot" }));
          sp.appendChild(document.createTextNode(b.label));
          badges.appendChild(sp);
        });
      }
      set("inspRuleSummary", item.summary || "-");
      set("inspRuleObjType", item.target || "-");
      const resEl = document.getElementById("inspRuleResource");
      if (resEl) {
        clearEl(resEl);
        resEl.appendChild(document.createTextNode(item.scope || "-"));
      }
      set("inspRuleBeforeAfter", item.action || "-");
      const srcRow = document.getElementById("inspRuleSourceRow");
      const srcLink = document.getElementById("inspRuleSourceLink");
      if (srcRow && srcLink) {
        if (item.sourceUrl && /^https?:\/\//i.test(item.sourceUrl)) {
          srcLink.setAttribute("href", item.sourceUrl);
          srcLink.setAttribute("data-action-surface", "external");
          delete srcLink.dataset.csActDecorated;
          srcLink.textContent = String(item.sourceLabel || "공식 권고/출처 열기").replace(/\s*[↗→]+$/g, "");
          window.fdaiActionAffordance?.enhance(srcRow);
          srcRow.hidden = false;
        } else {
          srcRow.hidden = true;
        }
      }
      const staleTech = document.getElementById("inspRuleTechDetails");
      if (staleTech) staleTech.remove();
      const citEl = document.getElementById("inspRuleCitations");
      if (citEl) clearEl(citEl);
      const actBlock = document.getElementById("inspActivationBlock");
      if (actBlock) actBlock.hidden = true;
      const guideCard = document.getElementById("inspRuleGuidanceCard");
      if (guideCard) guideCard.hidden = false;
      set("inspRuleGuidanceTitle", item.guidanceTitle || "2. 위반 사유 · 수정 방향 (Before → After)");
      set("inspRuleCurrentStateLabel", item.currentStateLabel || "현재 상태 (위반 조건 · 운영 평가)");
      set("inspRuleRecommendedLabel", item.recommendedLabel || "권장 설정 (목표 구성 · 교정 템플릿)");
      set("inspRuleCurrentState", item.currentState || "-");
      set("inspRuleRecommended", item.recommended || "-");
      const remRefEl = document.getElementById("inspRuleRemediationRef");
      if (remRefEl) {
        const refText = String(item.remediationRef || "").trim();
        remRefEl.textContent = refText;
        remRefEl.hidden = !refText;
      }
      const evalPropsEl = document.getElementById("inspRuleEvalProps");
      if (evalPropsEl) {
        const evalText = String(item.evalProps || "").trim();
        evalPropsEl.textContent = evalText;
        evalPropsEl.hidden = !evalText;
      }
      const benCard = document.getElementById("inspRuleBenefitCard");
      if (benCard) {
        const hasBenefit = Boolean(String(item.benefit || "").trim() || String(item.verify || "").trim());
        benCard.hidden = !hasBenefit;
        if (hasBenefit) {
          set("inspRuleBenefit", item.benefit || "-");
          set("inspRuleVerify", item.verify || "-");
        }
      }
      const baseBadge = document.getElementById("inspRuleBaselineBadge");
      if (baseBadge) setBadgeEl(baseBadge, item.baseTone || "neutral", item.baseLabel || "기준 평가", false);
      const remBadge = document.getElementById("inspRuleRemBadge");
      if (remBadge) setBadgeEl(remBadge, item.remTone || "live", item.remLabel || "권장 조치", false);
      const condEl = document.getElementById("inspRuleCondition");
      if (condEl) {
        const condCard = condEl.closest(".insp-card");
        if (item.codeCondition) {
          if (condCard) condCard.hidden = false;
          renderGovCodeHost(condEl, item.codeCondition, item.codeLang || "auto", item.codeTitle || "평가 조건");
        } else {
          clearEl(condEl);
        }
        if (condEl.parentElement) {
          const rows = Array.isArray(item.techRows) && item.techRows.length
            ? item.techRows.slice(0, 2)
            : (item.id && item.id !== "-" ? [["식별자 ID", item.id]] : []);
          renderInspectorTechDetails(condEl.parentElement, rows, "secInspectorTechDetails");
          if (condCard) condCard.hidden = !item.codeCondition && rows.length === 0;
        }
      }
      const actState = document.getElementById("inspActState");
      if (actState) actState.textContent = item.gateState || "Shadow · 검증 게이트 적용";
      const actActors = document.getElementById("inspActActors");
      if (actActors) actActors.textContent = item.actors || "보안 거버넌스 정책";
      const actAt = document.getElementById("inspActAt");
      if (actAt) actAt.textContent = item.updatedAt || "카탈로그 · 실DB 동기화";

      const findEl = document.getElementById("inspRuleFindings");
      if (findEl) {
        clearEl(findEl);
        if (item.observationEvidence && typeof renderObservationEvidenceList === "function") {
          renderObservationEvidenceList(findEl, item.observationEvidence, null);
        } else {
          const emptyLi = mkEl("li", { className: "gov-timeline-item" });
          emptyLi.appendChild(mkEl("strong", null, "자동 매칭 리소스 없음 · 카탈로그/정책 기준"));
          emptyLi.appendChild(mkEl("span", { className: "cell-muted" }, "구독 리소스 스냅샷과 직접 매칭되지 않은 보안 카탈로그 항목입니다."));
          findEl.appendChild(emptyLi);
        }
      }
      const ivCard = document.getElementById("inspAssessmentInterviewCard");
      if (ivCard) {
        const ivReq = item.interviewRequest || null;
        const choices = Array.isArray(ivReq?.choices) ? ivReq.choices : [];
        const showIv = Boolean((ivReq || item.interview) && choices.length);
        ivCard.hidden = !showIv;
        if (showIv) {
          const isEn = isGovEnglishLocale();
          const ivBadge = document.getElementById("inspInterviewStatusBadge");
          const ivGuide = document.getElementById("inspInterviewGuide");
          const ivChoicesEl = document.getElementById("inspInterviewChoices");
          const ivNote = document.getElementById("inspInterviewNote");
          const ivSaveBtn = document.getElementById("inspInterviewSaveBtn");
          const ivAskBtn = document.getElementById("inspInterviewAskAgentBtn");
          const ivFb = document.getElementById("inspInterviewFeedback");
          const savedChoices = new Set(Array.isArray(item.interview?.selected_choices) ? item.interview.selected_choices : []);
          setBadgeEl(ivBadge, item.interview ? "live" : "human", item.interview ? "인터뷰 응답 저장됨" : "보안 확인 인터뷰 요청", true);
          if (ivGuide) {
            ivGuide.textContent = `${ivReq?.reason_unobservable_ko || ""} ${ivReq?.question_ko || ""}`.trim();
          }
          if (ivChoicesEl) {
            clearEl(ivChoicesEl);
            const groupName = `sec_iv_${String(item.id || "").replace(/[^a-zA-Z0-9_-]/g, "_")}`;
            choices.forEach((ch) => {
              const lbl = mkEl("label", {
                style: "display:flex;align-items:flex-start;gap:8px;padding:6px 8px;border:1px solid var(--cs-hairline);border-radius:3px;background:var(--cs-bg);font-size:12.5px;line-height:1.45;cursor:pointer"
              });
              const choiceLabel = isEn ? (ch.title_en || ch.title_ko || ch.code) : (ch.title_ko || ch.title_en || ch.code);
              const inp = mkEl("input", {
                type: "radio",
                name: groupName,
                value: String(ch.code || ""),
                "aria-label": String(choiceLabel || ch.code || ""),
                style: "margin-top:3px;flex:0 0 auto"
              });
              if (savedChoices.has(String(ch.code || ""))) inp.checked = true;
              lbl.appendChild(inp);
              lbl.appendChild(mkEl("span", null, choiceLabel));
              ivChoicesEl.appendChild(lbl);
            });
          }
          if (ivNote) ivNote.value = String(item.interview?.note || "");
          if (ivFb) { ivFb.hidden = true; ivFb.textContent = ""; }
          if (ivSaveBtn) {
            if (ivSaveBtn.__fdaiClickHandler) ivSaveBtn.removeEventListener("click", ivSaveBtn.__fdaiClickHandler);
            ivSaveBtn.__fdaiClickHandler = async () => {
              const selected = [];
              ivChoicesEl?.querySelectorAll("input:checked").forEach((el) => {
                if (el.value) selected.push(el.value);
              });
              const noteVal = (ivNote?.value || "").trim();
              if (!selected.length && !noteVal) {
                if (ivFb) {
                  ivFb.style.color = "var(--sig-sec-text)";
                  ivFb.textContent = "최소 1개 선택지를 체크하거나 확인 메모를 입력해 주세요.";
                  ivFb.hidden = false;
                }
                return;
              }
              ivSaveBtn.disabled = true;
              try {
                const ak = item.interviewAssessmentKey || ivReq?.assessment_key || "msrc";
                const cid = ivReq?.control_id || String(item.id || "").replace(/^lens:/, "");
                const headers = {
                  "Content-Type": "application/json",
                  "Idempotency-Key": `gov-sec-iv-${ak}-${cid.replace(/[^a-zA-Z0-9_-]/g, "")}-${Date.now()}`
                };
                if (window.fdaiV4Live && typeof window.fdaiV4Live.getAuthHeaders === "function") {
                  Object.assign(headers, window.fdaiV4Live.getAuthHeaders() || {});
                }
                const resp = await fetch("/api/v4/governance/assessments/interviews", {
                  method: "POST",
                  credentials: "same-origin",
                  headers,
                  body: JSON.stringify({
                    assessment_key: ak,
                    control_id: cid,
                    selected_choices: selected,
                    note: noteVal,
                    responder: "console-operator"
                  })
                });
                const body = await resp.json().catch(() => ({}));
                if (resp.ok && body.persisted) {
                  item.interview = body.data?.response || { selected_choices: selected, note: noteVal };
                  if (item.interviewRequest) item.interviewRequest.status = "answered";
                  setBadgeEl(ivBadge, "live", "인터뷰 응답 저장됨", true);
                  if (ivFb) {
                    ivFb.style.color = "var(--sig-live-text)";
                    ivFb.textContent = "보안 확인 인터뷰 응답이 운영 이력에 저장되었습니다 (실행 권한 부여 없음).";
                    ivFb.hidden = false;
                  }
                } else if (ivFb) {
                  ivFb.style.color = "var(--sig-sec-text)";
                  ivFb.textContent = body?.error?.message || "인터뷰 응답을 저장하지 못했습니다.";
                  ivFb.hidden = false;
                }
              } catch (_err) {
                if (ivFb) {
                  ivFb.style.color = "var(--sig-sec-text)";
                  ivFb.textContent = "네트워크 오류로 저장하지 못했습니다.";
                  ivFb.hidden = false;
                }
              } finally {
                ivSaveBtn.disabled = false;
              }
            };
            ivSaveBtn.addEventListener("click", ivSaveBtn.__fdaiClickHandler);
          }
          if (ivAskBtn) {
            if (ivAskBtn.__fdaiClickHandler) ivAskBtn.removeEventListener("click", ivAskBtn.__fdaiClickHandler);
            ivAskBtn.__fdaiClickHandler = () => {
              const optLines = choices.map((ch, idx) => `${idx + 1}. [${ch.code}] ${ch.title_ko || ch.title_en}`);
              const prompt = [
                `[보안 취약점 확인 에이전트 인터뷰: ${item.id}]`,
                `제목: ${item.title}`,
                `관측 한계: ${ivReq?.reason_unobservable_ko || "내부 패치·구성 자동 관측 불가"}`,
                `선택지:`,
                ...optLines,
                `현재 구독 인벤토리에서 확인된 사실과 추가 확인이 필요한 핵심 질문 2가지를 안내해 주세요.`
              ].join("\n");
              if (typeof window.fdaiOpenChatWithPrompt === "function") {
                window.fdaiOpenChatWithPrompt(prompt);
              }
            };
            ivAskBtn.addEventListener("click", ivAskBtn.__fdaiClickHandler);
          }
        }
      }
    }

    async function loadLiveSecurityPosture() {
      if (!isGovernanceLiveMode()) return null;
      if (secPostureCache) return secPostureCache;
      if (pendingSecPostureReq) return pendingSecPostureReq;
      const live = window.fdaiV4Live;
      if (!live || typeof live.fetchJson !== "function") return null;
      pendingSecPostureReq = (async () => {
        const res = await live.fetchJson("/api/v4/governance/security/posture");
        if (!isGovernanceLiveMode()) return null;
        if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured" || !res.data.data) {
          return null;
        }
        const d = res.data.data;
        secPostureCache = d;
        const setTxt = (id, txt) => { const el = document.getElementById(id); if (el) el.textContent = txt; };
        if (rulesLiveSecurity == null) {
          setTxt("govRailCountSecurity", fmtNumKo(d.security_rules?.security_rules_total));
        }
        setTxt("govSecCountCves", fmtNumKo(d.msrc_csaf?.total_cves));
        const tabSec = document.getElementById("govTabCountSecurity");
        if (tabSec && typeof d.msrc_csaf?.total_cves === "number") {
          tabSec.textContent = `${fmtNumKo(d.msrc_csaf.total_cves)} CVE`;
          tabSec.hidden = false;
        }
        setTxt("govSecCountUnknown", `${fmtNumKo(d.unknown_vulnerability_governance?.summary?.lens_count)}종`);
        setTxt("govSecCountPolicies", `${fmtNumKo(d.msrc_csaf?.runtime_detected_unique_cves)} CVE`);
        if (typeof d.msrc_csaf?.urgent_advisories_count === "number") {
          setTxt("govFwCountMsrc", fmtNumKo(d.msrc_csaf.urgent_advisories_count));
        }
        return d;
      })().finally(() => { pendingSecPostureReq = null; });
      return pendingSecPostureReq;
    }

    async function loadAndRenderSecurityCves(resetOffset) {
      if (resetOffset) secCveOffset = 0;
      const statusBadge = document.getElementById("govSecStatusBadge");
      const titleEl = document.getElementById("govSecTitle");
      const descEl = document.getElementById("govSecDesc");
      const bannerEl = document.getElementById("govSecBannerText");
      const toolbar = document.getElementById("govSecCveToolbar");
      const ladderWrap = document.getElementById("govSecLadderWrap");
      const extraCards = document.getElementById("govSecExtraCards");
      const pager = document.getElementById("govSecPager");
      if (toolbar) toolbar.hidden = false;
      if (ladderWrap) ladderWrap.hidden = true;
      if (extraCards) extraCards.hidden = true;
      if (pager) pager.hidden = false;

      if (!isGovernanceLiveMode()) {
        if (titleEl) titleEl.textContent = "전체 CVE · 크로스워크 (샘플 미리보기)";
        if (descEl) descEl.textContent = "Sample 모드 예시입니다. Live 모드에서 MSRC CSAF 9,058개 CVE와 실시간 탐지 79개 CVE 교차 결과를 조회합니다.";
        setBadgeEl(statusBadge, "human", "Sample 모드", true);
        renderSecKpiCards([
          { label: "MSRC CSAF CVE", value: "예시 2건", sub: "Live 모드에서 9,058건 실측" },
          { label: "실제 악용 확인 (KEV)", value: "예시 1건", sub: "24시간 긴급 조치 기준" },
          { label: "미패치 공개 CVE (긴급)", value: "예시 1건", sub: "72시간 우선 조치 기준" },
          { label: "런타임 실측 탐지 CVE", value: "예시 1건", sub: "저장소·인프라 교차매칭" }
        ]);
        const sampleRows = [
          {
            cve_id: "CVE-2026-20001",
            title: "AKS 노드 이미지 권한 상승 취약점 (샘플)",
            severity: "high",
            severity_ko: "높음",
            cvss_base_score: 8.8,
            exploit_status: "exploited",
            exploit_status_ko: "실제 악용 확인 (KEV)",
            priority_tier: "P0",
            kev_sla_ko: "24시간 긴급 조치 (KEV)",
            primary_product_name: "Azure Kubernetes Service 1.28",
            runtime_detected: true,
            remediation_summary: "AKS Kubernetes 버전을 1.28.9 이상으로 업그레이드하고 공용 네트워크 접근을 비활성화합니다.",
            source_url: "https://msrc.microsoft.com/update-guide/vulnerability/CVE-2026-20001",
            cvss_vector: "CVSS:3.1/AV:N/AC:L/PR:L/UI:N/S:U/C:H/I:H/A:H"
          },
          {
            cve_id: "CVE-2026-20002",
            title: "Azure Storage 레거시 TLS 다운그레이드 (샘플)",
            severity: "critical",
            severity_ko: "긴급",
            cvss_base_score: 9.1,
            exploit_status: "exploitation_more_likely",
            exploit_status_ko: "악용 가능성 높음",
            priority_tier: "P1",
            kev_sla_ko: "72시간 우선 조치",
            primary_product_name: "Azure Storage Account",
            runtime_detected: false,
            remediation_summary: "스토리지 계정의 최소 TLS 버전을 1.2 이상으로 강제합니다.",
            source_url: "https://msrc.microsoft.com/update-guide/vulnerability/CVE-2026-20002",
            cvss_vector: "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:N"
          }
        ];
        renderSecCveRows(sampleRows, sampleRows.length, 0, SEC_CVE_LIMIT);
        return;
      }

      const live = window.fdaiV4Live;
      if (!live || typeof live.fetchJson !== "function") return;
      const q = (document.getElementById("govSecCveSearch")?.value || "").trim();
      const sev = document.getElementById("govSecCveSev")?.value || "all";
      const exp = document.getElementById("govSecCveExploit")?.value || "all";
      const pri = document.getElementById("govSecCvePriority")?.value || "ALL";
      const rtOnly = Boolean(document.getElementById("govSecCveRuntimeOnly")?.checked);

      const qs = new URLSearchParams();
      if (q) qs.set("search", q);
      if (sev !== "all") qs.set("severity", sev);
      if (exp !== "all") qs.set("exploit", exp);
      if (pri !== "ALL") qs.set("priority", pri);
      if (rtOnly) qs.set("runtime_only", "1");
      qs.set("limit", String(SEC_CVE_LIMIT));
      qs.set("offset", String(secCveOffset));

      if (window.FdaiUrlState && activeGovernancePanelId() === "rules") {
        window.FdaiUrlState.set({
          sec_q: q || null,
          sec_sev: sev !== "all" ? sev : null,
          sec_exp: exp !== "all" ? exp : null,
          sec_pri: pri !== "ALL" ? pri : null,
          sec_rt: rtOnly ? "1" : null
        });
      }

      const mySeq = ++secCveReqSeq;
      const secCache = (window.__govSecCveCache ||= new Map());
      const secCacheKey = `${governanceDataEpoch}:${qs.toString()}`;
      const secHit = secCache.get(secCacheKey);
      let d = null;
      if (secHit && (Date.now() - secHit.ts) < 30000) {
        setSecPaneBusy(false);
        d = secHit.data;
      } else {
        setSecPaneBusy(true);
        setBadgeEl(statusBadge, "neutral", "CVE 조회 중…", true);
        const res = await live.fetchJson(`/api/v4/governance/security/cves?${qs.toString()}`);
        if (!isGovernanceLiveMode() || activeRail !== "sec-cves" || mySeq !== secCveReqSeq) return;
        setSecPaneBusy(false);
        if (!res || !res.ok || !res.data || !res.data.data) {
          renderSecErrorState("전체 CVE · 크로스워크 (미측정)", "보안 CVE 카탈로그 API 응답을 불러오지 못했습니다. 잠시 후 다시 시도하세요.");
          return;
        }
        d = res.data.data;
        if (secCache.size >= 16) {
          const oldestKey = secCache.keys().next().value;
          if (oldestKey !== undefined) secCache.delete(oldestKey);
        }
        secCache.set(secCacheKey, { ts: Date.now(), data: d });
      }
      secCvePageCache = d;
      const tblSec = document.getElementById("tbl-gov-security");
      if (tblSec) tblSec.classList.remove("is-unknown-grid");
      const s = d.summary || {};
      const lf = d.live_feed_sync || {};
      const dbMeasured = d.db_measurement_status !== "not-measured";
      const isAllCveActive = !q && sev === "all" && exp === "all" && pri === "ALL" && !rtOnly;
      const liveFeedSummary = lf.synced_at_unix
        ? ` · 실시간 피드(MSRC Delta ${fmtNumKo(lf.msrc_delta_count || 0)}건 · CISA KEV ${fmtNumKo(lf.cisa_kev_count || 0)}건${lf.cisa_kev_catalog_version ? ` v${lf.cisa_kev_catalog_version}` : ""})`
        : " · 실시간 피드 미동기화 (로컬 기준 스냅샷)";
      if (titleEl) titleEl.textContent = `전체 CVE · MSRC CSAF · CISA KEV 크로스워크 (${fmtNumKo(s.msrc_total_cves)}건)`;
      if (descEl) descEl.textContent = `MSRC CSAF ${d.source_revision || ""} (${d.evaluation_source || "catalog"})${liveFeedSummary} · 제품 매핑 ${fmtNumKo(s.product_mapping_count)}개 · 내 환경 런타임 탐지 고유 CVE ${dbMeasured ? `${fmtNumKo(s.runtime_detected_unique_cves)}건` : "미측정"} 교차 조회`;
      if (bannerEl) bannerEl.textContent = `확인된 공식 취약점(카탈로그 ${fmtNumKo(s.msrc_total_cves)}건 · 내 환경 런타임 ${dbMeasured ? `${fmtNumKo(s.runtime_detected_unique_cves)}건` : "미측정"})은 AI 사전 점검 신호(검토 필요)와 분리 집계됩니다.`;
      setBadgeEl(
        statusBadge,
        "live",
        isAllCveActive
          ? `카탈로그 ${fmtNumKo(s.msrc_total_cves)} · 내 환경 ${dbMeasured ? fmtNumKo(s.runtime_detected_unique_cves) : "미측정"}`
          : `조건 일치 ${fmtNumKo(s.filtered_total)}건`,
        true
      );

      const applyCveQuickFilter = (patch) => {
        const sEl = document.getElementById("govSecCveSearch");
        const expEl = document.getElementById("govSecCveExploit");
        const rtEl = document.getElementById("govSecCveRuntimeOnly");
        const sevEl = document.getElementById("govSecCveSev");
        const priEl = document.getElementById("govSecCvePriority");
        if (patch.resetAll) {
          if (sEl) sEl.value = "";
          if (sevEl) sevEl.value = "all";
          if (expEl) expEl.value = "all";
          if (priEl) priEl.value = "ALL";
          if (rtEl) rtEl.checked = false;
        } else {
          const wasRt = Boolean(rtEl?.checked);
          if (patch.severity !== undefined && sevEl) {
            sevEl.value = sevEl.value === patch.severity ? "all" : patch.severity;
          }
          if (patch.exploit !== undefined && expEl) {
            const clearingRuntime = patch.runtimeOnly === false && wasRt;
            expEl.value = (!clearingRuntime && expEl.value === patch.exploit) ? "all" : patch.exploit;
            if (priEl) priEl.value = "ALL";
            if (clearingRuntime) {
              if (sEl) sEl.value = "";
              if (sevEl) sevEl.value = "all";
            }
          }
          if (patch.runtimeOnly !== undefined && rtEl) {
            const nextRt = patch.runtimeOnly === "toggle" ? !rtEl.checked : Boolean(patch.runtimeOnly);
            rtEl.checked = nextRt;
            if (nextRt && patch.clearConflictsOnEnable) {
              if (sEl) sEl.value = "";
              if (sevEl) sevEl.value = "all";
              if (expEl) expEl.value = "all";
              if (priEl) priEl.value = "ALL";
            }
          }
        }
        if (typeof window.fdaiRefreshGovRulesSideRail === "function") window.fdaiRefreshGovRulesSideRail();
        loadAndRenderSecurityCves(true);
      };
      renderSecKpiCards([
        {
          label: "공식 카탈로그 CVE",
          value: fmtNumKo(s.msrc_total_cves),
          sub: `기준 ${fmtNumKo(s.baseline_msrc_cves || s.msrc_total_cves)} · Delta +${fmtNumKo(s.live_msrc_delta_cves || 0)}`,
          active: isAllCveActive,
          onClick: () => applyCveQuickFilter({ resetAll: true })
        },
        {
          label: "실제 악용 (KEV)",
          value: fmtNumKo(s.exploited_count),
          sub: lf.cisa_kev_catalog_version ? `KEV ${lf.cisa_kev_catalog_version} · P0` : "P0 · 24시간 긴급",
          active: exp === "exploited" && !rtOnly,
          onClick: () => applyCveQuickFilter({ exploit: "exploited", runtimeOnly: false })
        },
        {
          label: "미패치 공개 CVE",
          value: fmtNumKo(s.publicly_disclosed_count),
          sub: "P1 · 72시간 우선 조치",
          active: exp === "publicly_disclosed" && !rtOnly,
          onClick: () => applyCveQuickFilter({ exploit: "publicly_disclosed", runtimeOnly: false })
        },
        {
          label: "내 환경 런타임 탐지",
          value: dbMeasured ? `${fmtNumKo(s.runtime_detected_unique_cves)}건` : "미측정",
          sub: dbMeasured ? `MSRC 교차 ${fmtNumKo(s.runtime_msrc_crosswalk_matched)}건` : "실시간 연결 대기",
          active: rtOnly,
          onClick: () => applyCveQuickFilter({ runtimeOnly: "toggle", clearConflictsOnEnable: true })
        }
      ]);

      renderSecCveVisualSummary(d, { q, sev, exp, pri, rtOnly }, applyCveQuickFilter);
      if (!secPostureCache) {
        loadLiveSecurityPosture().then(() => {
          if (activeRail === "sec-cves" && secCvePageCache === d) {
            renderSecCveVisualSummary(d, { q, sev, exp, pri, rtOnly }, applyCveQuickFilter);
          }
        });
      }
      if (typeof window.fdaiRefreshGovRulesSideRail === "function") window.fdaiRefreshGovRulesSideRail();
      renderSecCveRows(Array.isArray(d.cves) ? d.cves : [], Number(s.filtered_total || 0), Number(d.offset || 0), Number(d.limit || SEC_CVE_LIMIT));
    }

    function renderSecCveVisualSummary(d, filters, applyQuickFilter) {
      const host = document.getElementById("govSecVisualSummary");
      if (!host) return;
      const s = d?.summary || {};
      const lf = d?.live_feed_sync || {};
      const mc = secPostureCache?.msrc_csaf || {};
      const totalCves = Number(s.msrc_total_cves || mc.total_cves || 0);
      if (!totalCves) {
        host.hidden = true;
        return;
      }
      host.hidden = false;
      const collapsed = Boolean(window.__govSecVisualCollapsed);
      host.setAttribute("data-collapsed", collapsed ? "true" : "false");
      clearEl(host);

      const critCnt = Number(mc.critical_count || 0);
      const highCnt = Number(mc.high_count || 0);
      const otherCnt = Math.max(0, totalCves - critCnt - highCnt);
      const sevBase = Math.max(1, totalCves);
      const expKev = Number(s.exploited_count || mc.exploited_count || 0);
      const expPub = Number(s.publicly_disclosed_count || 0);
      const rtCnt = Number(s.runtime_detected_unique_cves || mc.runtime_detected_unique_cves || 0);
      const actMax = Math.max(1, expKev, expPub, rtCnt);

      const baseFeed = Number(lf.baseline_cve_count || s.baseline_msrc_cves || 0);
      const deltaFeed = Number(lf.msrc_delta_count || s.live_msrc_delta_cves || 0);
      const kevFeed = Number(lf.cisa_kev_count || 0);
      const feedSum = Math.max(1, baseFeed + deltaFeed + kevFeed);

      const head = mkEl("div", { className: "gov-visual-summary-head" });
      const meta = mkEl("div", { className: "gov-visual-summary-meta" });
      meta.appendChild(mkEl("span", null, `공식 카탈로그 ${fmtNumKo(totalCves)}건`));
      meta.appendChild(mkEl("span", null, `내 환경 탐지 ${fmtNumKo(rtCnt)}건`));
      meta.appendChild(mkEl("span", null, `현재 표시 조건 ${fmtNumKo(s.filtered_total)}건`));
      head.appendChild(meta);
      const toggleBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "none" }, collapsed ? "요약 펼치기" : "요약 접기");
      toggleBtn.addEventListener("click", () => {
        window.__govSecVisualCollapsed = !window.__govSecVisualCollapsed;
        host.setAttribute("data-collapsed", window.__govSecVisualCollapsed ? "true" : "false");
        toggleBtn.textContent = window.__govSecVisualCollapsed ? "요약 펼치기" : "요약 접기";
      });
      head.appendChild(toggleBtn);
      host.appendChild(head);

      const grid = mkEl("div", { className: "gov-visual-summary-grid" });

      // Col 1: Severity distribution
      const col1 = mkEl("div", { className: "gov-vsum-col" });
      col1.appendChild(mkEl("div", { className: "gov-vsum-col-title" }, "1. 심각도 분포 (클릭 필터)"));
      const sevList = mkEl("div", { className: "cs-bar-list" });
      [
        { key: "critical", label: "긴급 (Critical)", cnt: critCnt, cls: "is-violated" },
        { key: "high", label: "높음 (High)", cnt: highCnt, cls: "is-pending" },
        { key: "medium", label: "보통 · 낮음", cnt: otherCnt, cls: "is-inactive" }
      ].forEach((row) => {
        const isAct = filters.sev === row.key;
        const btn = mkEl("button", { type: "button", className: `cs-bar-btn${isAct ? " is-active" : ""}`, "aria-pressed": String(isAct) });
        btn.appendChild(mkEl("span", { className: "cs-bar-label" }, row.label));
        const trk = mkEl("span", { className: "cs-bar-track" });
        const fill = mkEl("span", { className: `cs-bar-fill ${row.cls}` });
        fill.style.width = `${Math.max(row.cnt > 0 ? 4 : 0, Math.round((row.cnt / sevBase) * 100))}%`;
        trk.appendChild(fill);
        btn.appendChild(trk);
        btn.appendChild(mkEl("span", { className: "cs-bar-num" }, fmtNumKo(row.cnt)));
        btn.addEventListener("click", () => applyQuickFilter({ severity: row.key }));
        sevList.appendChild(btn);
      });
      col1.appendChild(sevList);
      grid.appendChild(col1);

      // Col 2: Exploit & Runtime priority
      const col2 = mkEl("div", { className: "gov-vsum-col" });
      col2.appendChild(mkEl("div", { className: "gov-vsum-col-title" }, "2. 악용 · 우선 조치 (클릭 필터)"));
      const expList = mkEl("div", { className: "cs-bar-list" });
      [
        { label: "실제 악용 (KEV · P0)", cnt: expKev, cls: "is-violated", active: filters.exp === "exploited" && !filters.rtOnly, onClick: () => applyQuickFilter({ exploit: "exploited", runtimeOnly: false }) },
        { label: "미패치 공개 (P1)", cnt: expPub, cls: "is-pending", active: filters.exp === "publicly_disclosed" && !filters.rtOnly, onClick: () => applyQuickFilter({ exploit: "publicly_disclosed", runtimeOnly: false }) },
        { label: "내 환경 런타임 탐지", cnt: rtCnt, cls: "is-compliant", active: Boolean(filters.rtOnly), onClick: () => applyQuickFilter({ runtimeOnly: "toggle", clearConflictsOnEnable: true }) }
      ].forEach((row) => {
        const btn = mkEl("button", { type: "button", className: `cs-bar-btn${row.active ? " is-active" : ""}`, "aria-pressed": String(row.active) });
        btn.appendChild(mkEl("span", { className: "cs-bar-label" }, row.label));
        const trk = mkEl("span", { className: "cs-bar-track" });
        const fill = mkEl("span", { className: `cs-bar-fill ${row.cls}` });
        fill.style.width = `${Math.max(row.cnt > 0 ? 5 : 0, Math.round((row.cnt / actMax) * 100))}%`;
        trk.appendChild(fill);
        btn.appendChild(trk);
        btn.appendChild(mkEl("span", { className: "cs-bar-num" }, fmtNumKo(row.cnt)));
        btn.addEventListener("click", row.onClick);
        expList.appendChild(btn);
      });
      col2.appendChild(expList);
      grid.appendChild(col2);

      // Col 3: Feed provenance & quick runtime action
      const col3 = mkEl("div", { className: "gov-vsum-col" });
      col3.appendChild(mkEl("div", { className: "gov-vsum-col-title" }, "3. 피드 출처 · 빠른 전환"));
      const stack = mkEl("div", { className: "cs-stack-bar is-compact", role: "img", "aria-label": `기준 ${baseFeed}건, MSRC Delta ${deltaFeed}건, CISA KEV ${kevFeed}건` });
      [
        { cls: "is-inactive", w: (baseFeed / feedSum) * 100 },
        { cls: "is-compliant", w: (deltaFeed / feedSum) * 100 },
        { cls: "is-violated", w: (kevFeed / feedSum) * 100 }
      ].forEach((seg) => {
        const sp = mkEl("span", { className: `cs-stack-seg ${seg.cls}` });
        sp.style.width = `${seg.w.toFixed(1)}%`;
        stack.appendChild(sp);
      });
      col3.appendChild(stack);
      const kvs = mkEl("div", { className: "gov-vsum-kv-list" });
      [
        ["기준 스냅샷", `${fmtNumKo(baseFeed)}건`],
        ["MSRC 실시간 Delta", `+${fmtNumKo(deltaFeed)}건`],
        ["CISA KEV 피드", `${fmtNumKo(kevFeed)}건`]
      ].forEach(([k, v]) => {
        const kv = mkEl("div", { className: "gov-vsum-kv" });
        kv.appendChild(mkEl("span", null, k));
        kv.appendChild(mkEl("strong", null, v));
        kvs.appendChild(kv);
      });
      col3.appendChild(kvs);
      const acts = mkEl("div", { className: "gov-vsum-actions" });
      const rtBtn = mkEl("button", { type: "button", className: `cs-btn cs-btn-sm${filters.rtOnly ? " cs-btn-accent" : ""}`, "data-action-surface": "none" }, filters.rtOnly ? "전체 카탈로그 보기" : `내 환경 ${fmtNumKo(rtCnt)}건만 보기`);
      rtBtn.addEventListener("click", () => applyQuickFilter(filters.rtOnly ? { resetAll: true } : { runtimeOnly: true, clearConflictsOnEnable: true }));
      acts.appendChild(rtBtn);
      col3.appendChild(acts);
      grid.appendChild(col3);

      host.appendChild(grid);
    }

    function renderSecCveRows(rows, totalFiltered, offset, limit) {
      const thead = document.getElementById("govSecThead");
      const tbody = document.getElementById("govSecTbody");
      const pagerInfo = document.getElementById("govSecPagerInfo");
      const prevBtn = document.getElementById("govSecPrevBtn");
      const nextBtn = document.getElementById("govSecNextBtn");
      if (!thead || !tbody) return;
      clearEl(thead);
      clearEl(tbody);

      const htr = mkEl("tr");
      ["CVE ID · 취약점명", "심각도 · CVSS", "악용 상태 · SLA", "대상 제품", "런타임 매칭"].forEach((lbl) => {
        htr.appendChild(mkEl("th", { scope: "col" }, lbl));
      });
      thead.appendChild(htr);

      if (!rows.length) {
        const emptyTr = mkEl("tr");
        const td = mkEl("td", { colSpan: "5", className: "cell-muted" }, "조건에 일치하는 CVE 항목이 없습니다.");
        emptyTr.appendChild(td);
        tbody.appendChild(emptyTr);
      } else {
        const frag = document.createDocumentFragment();
        rows.forEach((c, idx) => {
          const tr = mkEl("tr", {
            className: idx === 0 ? "gov-rule-row is-selected" : "gov-rule-row",
            "data-sec-cve-id": c.cve_id || ""
          });
          const td1 = mkEl("td");
          const cveTitle = (c.title_ko || c.title || "").trim();
          const displayTitle = (!cveTitle || /^CVE-\d{4}-\d+$/i.test(cveTitle))
            ? `${c.primary_product_name || "보안 패키지"} 취약점`
            : cveTitle;
          td1.appendChild(mkEl("span", { className: "gov-rule-title" }, displayTitle));
          td1.appendChild(mkEl("span", { className: "gov-rule-id" }, c.cve_id || "-"));
          tr.appendChild(td1);

          const td2 = mkEl("td");
          const sevTone = c.severity === "critical" || c.severity === "high" ? "sec" : (c.severity === "medium" ? "sre" : "neutral");
          td2.appendChild(mkStatusInline(sevTone, `${c.severity_ko || c.severity || "-"} · CVSS ${Number(c.cvss_base_score || 0).toFixed(1)}`));
          tr.appendChild(td2);

          const td3 = mkEl("td");
          const expTone = c.exploit_status === "exploited" ? "sec" : (c.publicly_disclosed ? "human" : "neutral");
          const eb = mkStatusInline(expTone, `${c.priority_tier || "P2"} · ${c.exploit_status_ko || c.exploit_status || "미확인"}`);
          if (c.kev_watermark_alert) {
            eb.setAttribute("data-ut-tip", `KEV 워터마크 경보: CVSS ${Number(c.cvss_base_score || 0).toFixed(1)} · ${c.kev_sla_ko || "24시간 긴급 조치"} 기준 적용`);
          }
          td3.appendChild(eb);
          tr.appendChild(td3);

          tr.appendChild(mkEl("td", { className: "cell-muted" }, c.primary_product_name || "MSRC CSAF 제품"));

          const td5 = mkEl("td");
          const cveObs = c.observation_evidence || null;
          const cveNotInScope = c.assessment_state === "not_in_scope" || cveObs?.observability_tier === "not_in_scope";
          const cveCandCount = Number(cveObs?.summary?.matched_total || 0);
          if (c.runtime_detected) {
            td5.appendChild(mkStatusInline("sec", "실측 탐지됨"));
          } else if (cveNotInScope) {
            td5.appendChild(mkStatusInline("live", "구독 해당 없음"));
          } else if (cveCandCount > 0) {
            td5.appendChild(mkStatusInline("human", `확인 후보 ${cveCandCount}건`));
          } else {
            td5.appendChild(mkEl("span", { className: "cell-muted" }, "카탈로그 기준"));
          }
          tr.appendChild(td5);

          const selectCve = () => {
            tbody.querySelectorAll("tr").forEach((r) => r.classList.toggle("is-selected", r === tr));
            inspectCveItem(c);
            if (activeGovernancePanelId() === "rules" && c.cve_id) selSetItem(c.cve_id);
          };
          tr.addEventListener("click", selectCve);
          bindSecRowKeyboard(tr, selectCve);
          frag.appendChild(tr);
        });
        tbody.appendChild(frag);
        inspectCveItem(rows[0]);
      }

      if (pagerInfo) {
        const start = totalFiltered === 0 ? 0 : offset + 1;
        const end = Math.min(totalFiltered, offset + rows.length);
        pagerInfo.textContent = `표시 ${fmtNumKo(start)}–${fmtNumKo(end)} / 전체 ${fmtNumKo(totalFiltered)}건`;
      }
      if (prevBtn) { prevBtn.hidden = false; prevBtn.disabled = offset <= 0; }
      if (nextBtn) {
        nextBtn.hidden = false;
        if (nextBtn.__fdaiClickHandler) {
          nextBtn.removeEventListener("click", nextBtn.__fdaiClickHandler);
          nextBtn.__fdaiClickHandler = null;
        }
        nextBtn.textContent = "다음 →";
        nextBtn.disabled = offset + limit >= totalFiltered;
      }
    }

