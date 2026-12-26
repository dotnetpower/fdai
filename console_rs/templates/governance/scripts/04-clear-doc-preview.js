    function clearDocPreview(titleText, metaText) {
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      set("docPrevMeta", metaText || "-");
      set("docPrevTitle", titleText || "선택된 문서 없음");
      clearEl(document.getElementById("docPrevSummary"));
      clearEl(document.getElementById("docPrevFacts"));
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
      const isUserDoc = doc.origin === "user";
      set("docPrevMeta", isUserDoc ? `${hCollection(doc.collection)} · ${doc.version}` : hCollection(doc.collection));
      set("docPrevTitle", doc.name);
      const inspAside = document.getElementById("docPrevTitle")?.closest("aside");
      if (inspAside) setGovInspectorTitle(inspAside, doc.name);
      const parts = isUserDoc ? null : govDocParts(doc.rawExcerpt);
      const actionKo = parts && parts.action ? hAction(parts.action) : "";
      const sumEl = document.getElementById("docPrevSummary");
      if (sumEl) {
        fillGovSummary(sumEl, govDocSummaryKo({
          user: isUserDoc,
          version: doc.currentVersion,
          active: doc.active,
          resource: isUserDoc ? "" : hResourceType(doc.rawOnto?.[0]),
          action: actionKo
        }).join(" "));
      }
      const factsEl = document.getElementById("docPrevFacts");
      if (factsEl) {
        clearEl(factsEl);
        const facts = isUserDoc
          ? [
            ["상태", doc.status],
            ["문서 단락", `${doc.chunksCount}개`],
            ["원본 파일", doc.originalFilename]
          ]
          : [
            ["대상 리소스", hResourceType(doc.rawOnto?.[0])],
            ["관련 조치", actionKo],
            ["분류", doc.categoryLabel],
            ["심각도", doc.severityLabel],
            ["문서 단락", `${doc.chunksCount}개`]
          ];
        facts.push(["24시간 답변 인용", doc.cites24h == null ? "미측정" : `${doc.cites24h}회`]);
        facts.filter(([, v]) => v).forEach(([k, v]) => {
          const row = mkEl("div", { className: "insp-kv" });
          row.appendChild(mkEl("span", null, k));
          row.appendChild(mkEl("strong", null, v));
          factsEl.appendChild(row);
        });
      }
      const chunksEl = document.getElementById("docPrevChunks");
      if (chunksEl) {
        clearEl(chunksEl);
        const shownChunks = parts && (parts.rule || parts.actionText)
          ? [
            parts.rule ? { loc: "규칙 내용", text: parts.rule } : null,
            parts.actionText ? { loc: "조치 설명", text: parts.actionText } : null
          ].filter(Boolean)
          : (doc.chunks || []);
        shownChunks.forEach((c) => {
          const box = mkEl("div", { className: "gov-chunk-box" });
          box.appendChild(mkEl("span", { className: "gov-chunk-loc" }, c.loc));
          const rawTxt = String(c.text || "").trim();
          const codeApi = window.FdaiCodeBlock || window.fdaiCodeHighlight;
          const looksRich = /(?:```|~~~|^#{1,4}\s|\*\*[^*\n]+\*\*|^\s*[-*]\s+)/m.test(rawTxt);
          if (looksRich && codeApi && typeof codeApi.renderRichContent === "function") {
            const richNode = codeApi.renderRichContent(rawTxt, { compact: true, codeMaxHeight: "260px" });
            if (richNode) {
              box.appendChild(richNode);
            } else {
              box.appendChild(mkEl("p", { className: "gov-chunk-para" }, rawTxt));
            }
          } else {
            const paras = rawTxt.replace(/`([^`\n]+)`/g, "$1").split(/\n{2,}|(?<=[.!?다요]\s)(?=.{80,})/).map((p) => p.trim()).filter(Boolean);
            if (paras.length) {
              paras.forEach((p) => box.appendChild(mkEl("p", { className: "gov-chunk-para" }, p)));
            } else {
              box.appendChild(mkEl("p", { className: "gov-chunk-para" }, rawTxt));
            }
          }
          chunksEl.appendChild(box);
        });
      }
      renderInspectorTechDetails(document.getElementById("docPrevActions"), [
        ["문서 ID", doc.id],
        ["규칙 ID", isUserDoc ? "" : doc.rawOnto?.[1]],
        ["조치 ID", parts?.action],
        ["점검 속성 ID", parts?.signals.join(" · ")],
        ["본문 해시", doc.hash]
      ], "docTechDetails");
      const docPanel = document.querySelector('.panel-view[data-panel-id="documents"]');
      const docOntoLink = docPanel?.querySelector('a[href*="/governance/ontology"]');
      if (docOntoLink && doc.onto && doc.onto[0]) {
        docOntoLink.setAttribute("href", selBuildUrl("ontology", doc.onto[0]));
      }
      if (typeof syncDocStudioInspector === "function") {
        syncDocStudioInspector(doc);
      }
    }
    let docVisibleLimit = 25;
    let docPage = 1;
    let docLastFilterSig = "";
    function renderDocsTable() {
      const tbody = document.getElementById("govDocTbody");
      if (!tbody) return;
      const q = (document.getElementById("govDocSearch")?.value || "").trim().toLowerCase();
      const stFilter = typeof activeDocStatusFilter === "string" ? activeDocStatusFilter : "all";
      const filterSig = `${activeDocCol}|${stFilter}|${q}`;
      if (docLastFilterSig !== filterSig) {
        docLastFilterSig = filterSig;
        docPage = 1;
      }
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
      if (q) chips.push({ label: `검색: ${q}`, onRemove: () => { const i = document.getElementById("govDocSearch"); if (i) i.value = ""; docPage = 1; renderDocsTable(); } });
      renderActiveFilterBar("govDocActiveFilters", chips, () => {
        const i = document.getElementById("govDocSearch"); if (i) i.value = "";
        docPage = 1;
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
          docPage = 1;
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
      const docTotalPages = Math.max(1, Math.ceil(rows.length / docVisibleLimit));
      docPage = Math.max(1, Math.min(docTotalPages, docPage));
      const docStart = (docPage - 1) * docVisibleLimit;
      const pageSlice = rows.slice(docStart, docStart + docVisibleLimit);
      if (!pageSlice.some((d) => d.id === selectedDocId) && pageSlice.length) selectedDocId = pageSlice[0].id;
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
      if (pager && typeof window.fdaiRenderTablePager === "function") {
        window.fdaiRenderTablePager(pager, {
          total: rows.length,
          page: docPage,
          pageSize: docVisibleLimit,
          pageSizes: [25, 50, 100],
          sticky: true,
          hideWhenSinglePage: true,
          ariaLabel: "운영 문서 목록 페이지 이동",
          scrollTarget: "#tbl-documents",
          onPageChange: (nextPage) => {
            docPage = nextPage;
            renderDocsTable();
          },
          onPageSizeChange: (nextSize) => {
            docVisibleLimit = nextSize;
            docPage = 1;
            renderDocsTable();
          }
        });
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

    /* ── 9. Pure-Rust Live API Hydration Bridge (/api/v1/governance/*) ────── */
    const PANEL_API_MAP = {
      "rules": "/api/v1/governance/rules",
      "trust-routing": "/api/v1/governance/trust-routing",
      "ontology": "/api/v1/governance/ontology/instances",
      "scope": "/api/v1/governance/scope",
      "architecture": "/api/v1/governance/architecture",
      "blast-radius": "/api/v1/governance/blast-radius",
      "promotion-gates": "/api/v1/governance/promotion-gates",
      "change-policies": "/api/v1/changes/policies",
      "workflow-builder": "/api/v1/governance/workflows",
      "automation-blueprints": "/api/v1/operations/automation-blueprints",
      "knowledge": "/api/v1/governance/knowledge",
      "github": "/api/v1/governance/knowledge/github",
      "gitlab": "/api/v1/governance/knowledge/gitlab",
      "azure-devops": "/api/v1/governance/knowledge/azure-devops",
      "documents": "/api/v1/governance/documents"
    };
    let lastLivePulse = null;
    let lastPulseTickHandled = -1;
    let livePulseRefreshing = false;

    function isGovernanceLiveMode() {
      const live = window.fdaiV1Live;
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
      // A measured value replaces the waiting badge that setNeutralStatPills left on the pill.
      if (!opts?.badge && /^(?:불러오는 중|연결 대기)$/.test(pill.getAttribute("data-drawer-badge") || "")) {
        pill.removeAttribute("data-drawer-badge");
        pill.removeAttribute("data-drawer-tone");
      }
    }

    // The head of an inline inspector is written once from its aria-label. Name the open item instead.
    function setGovInspectorTitle(aside, title) {
      const text = String(title || "").trim();
      const head = aside?.querySelector(".cs-float-inline-title");
      if (head && text) head.textContent = text;
    }

    // First card of an inline inspector: what the open item is, in one or two sentences.
    function setGovInspectorSummary(aside, text) {
      if (!aside) return;
      let card = aside.querySelector(":scope > .drawer-summary-card[data-gov-summary]");
      if (!card) {
        card = mkGovSummaryCard("");
        card.setAttribute("data-gov-summary", "1");
        const head = aside.querySelector(":scope > .cs-float-inline-head");
        if (head) head.after(card);
        else aside.prepend(card);
      }
      fillGovSummary(card, text);
      card.hidden = !card.textContent;
    }

    // One element per sentence, so the English catalog translates each sentence on its own.
    function fillGovSummary(card, text) {
      clearEl(card);
      String(text || "").split(/(?<=[.])\s+/).filter(Boolean).forEach((sentence, idx) => {
        if (idx) card.appendChild(document.createTextNode(" "));
        card.appendChild(mkEl("span", null, sentence));
      });
    }

    function mkGovSummaryCard(text) {
      const card = mkEl("div", { className: "drawer-summary-card" });
      fillGovSummary(card, text);
      return card;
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
        const resCnt = lastLivePulse.azure_resources_total;
        const resText = typeof resCnt === "number" ? `리소스 ${resCnt.toLocaleString("ko-KR")}개` : "리소스 수 미측정";
        const lat = lastLivePulse.db_latency_ms != null ? `${lastLivePulse.db_latency_ms}ms` : "-";
        const ll = lastLivePulse.latest_lineage || null;
        const latestShort = ll && ll.subject_ref ? shortRefName(ll.subject_ref) : "";
        const mutKo = ll && ll.mutation_kind ? hMode(ll.mutation_kind) : "";
        setBadgeEl(
          badge,
          "live",
          `실시간 연결 · ${resText} · ${lat}`,
          true
        );
        badge.setAttribute(
          "data-ut-tip",
          latestShort
            ? `실시간 원장 동기화 정상 · 최근 대상: ${latestShort}${mutKo ? ` (${mutKo})` : ""} · DB 응답 ${lat}`
            : `실시간 원장 동기화 정상 · 관측 ${resText} · DB 응답 ${lat}`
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
      unique.forEach((s) => {
        const shortLbl = window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function"
          ? window.fdaiV1Humanize.shortSubscription(s)
          : s;
        const optLbl = /^구독\b/.test(shortLbl) ? shortLbl : `구독: ${shortLbl}`;
        sel.appendChild(mkEl("option", { value: s, title: s }, optLbl));
      });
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
      // A link straight to a rule skips the overview, which otherwise fills the monitoring tab name and count.
      window.__govMandatoryMonitoring?.loadCount();
      const list = Array.isArray(payload?.rules) ? payload.rules : (Array.isArray(payload?.items) ? payload.items : []);
      rulesSourceMode = "live";
      rulesLiveStatusText = "";
      const mapped = list.map((raw) => {
        const id = String(raw.id || raw.rule_id || "RULE-UNKNOWN");
        const sev = normalizeSeverityLabel(raw.severity || "medium");
        const evaluatorAvailable = raw.evaluator_available !== false;
        const mandatory = evaluatorAvailable && (Boolean(raw.mandatory_active) || isMandatorySeverity(sev));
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
        const measuredFindings = govRuleViolations(raw, summaryCnt);
        return normalizeRuleActivation({
          id,
          title: titleKo,
          titleKo,
          titleEn,
          aliases: [raw.rule_id, raw.name, ...(Array.isArray(raw.aliases) ? raw.aliases : [])].filter((v) => typeof v === "string"),
          descriptionKo: descKo,
          descriptionEn: String(raw.description_en || ""),
          origin: enabled ? "active" : "collected",
          catalogOrigin: String(raw.catalog_origin || raw.raw_origin || raw.origin || (enabled ? "active" : "collected")).toLowerCase(),
          enabled,
          mandatoryActive: mandatory,
          evaluatorAvailable,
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
          currentStateEn: String(raw.current_state_en || ""),
          recommendedConfigEn: String(raw.recommended_config_en || ""),
          benefitEn: String(raw.benefit_en || ""),
          verifyEn: String(raw.verify_en || ""),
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
      rulesLiveNoEvaluatorTotal = typeof sum.no_evaluator_count === "number" ? sum.no_evaluator_count : null;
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
      if (activeRail === "rules-overview") window.__refreshGovRulesOverview?.();
      if (!window.__govRuleFindingsFetching && !window.__govRuleFindingsCounts) {
        window.__govRuleFindingsFetching = true;
        fetch("/api/v1/governance/rules/findings-summary", { credentials: "same-origin" })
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

    // The list query the filters on screen ask for, without the page position.
    function buildLiveRulesQuery(opts = {}) {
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
        view: "summary"
      });
      if (q) qs.set("search", q);
      if (originVal) qs.set("origin", originVal);
      if (catVal) qs.set("category", catVal);
      if (sevVal) qs.set("severity", sevVal);
      if (fwVal) qs.set("framework", fwVal);
      if (domMode !== "all") qs.set("mode", domMode);
      if (actVal !== "all") qs.set("activation_state", actVal);
      return qs;
    }

    // Loads the list again when the filters on screen differ from the ones it was loaded with.
    function ensureLiveRulesQuery() {
      const wanted = buildLiveRulesQuery().toString();
      const current = rulesInfLoading ? rulesRequestedQuery : rulesLoadedQuery;
      if (isGovernanceLiveMode() && current !== wanted) fetchLiveRulesPage({ reset: true });
    }

    async function fetchLiveRulesPage(opts = {}) {
      if (!isGovernanceLiveMode()) return;
      const live = window.fdaiV1Live;
      if (!live || typeof live.fetchJson !== "function") return;
      const reset = opts.reset !== false;
      if (!reset && (rulesInfLoading || !rulesHasMore)) return;
      const nextOffset = reset ? 0 : (rulesLiveOffset + RULES_PAGE_SIZE);
      const qs = buildLiveRulesQuery(opts);
      const queryKey = qs.toString();
      if (reset) rulesRequestedQuery = queryKey;
      qs.set("offset", String(nextOffset));

      const cacheMap = (window.__govRulesPageCache ||= new Map());
      const pageCacheKey = `${governanceDataEpoch}:${qs.toString()}`;
      if (reset && !opts.bypassCache) {
        const hit = cacheMap.get(pageCacheKey);
        if (hit && (Date.now() - hit.ts) < 20000) {
          rulesReqSeq += 1;
          rulesInfLoading = false;
          rulesLoadedRail = activeRail;
          rulesLoadedQuery = queryKey;
          hydrateLiveRulesFromApi(hit.data, false);
          if (activeGovernancePanelId() === "rules") await applyUrlStateToActivePanel(window.FdaiUrlState?.get() || {}, true, { fromRulesPage: true });
          return;
        }
      }

      const seq = ++rulesReqSeq;
      const reqRail = activeRail;
      rulesInfLoading = true;
      updateRulesInfiniteBar();
      const res = await govFetchAbortable("rules:page", `/api/v1/governance/rules?${qs.toString()}`);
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
        rulesLoadedQuery = queryKey;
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
      const res = await govFetchAbortable("rules:detail", `/api/v1/governance/rules/${encodeURIComponent(rule.id)}`);
      if (!isGovernanceLiveMode() || res?.aborted || !res || !res.ok || !res.data?.data?.rule) return;
      const raw = res.data.data.rule;
      const patch = {
        descriptionKo: String(raw.description_ko || raw.summary || rule.descriptionKo || ""),
        summary: String(raw.description_ko || raw.summary || rule.summary || ""),
        descriptionEn: String(raw.description_en || rule.descriptionEn || ""),
        currentStateKo: String(raw.current_state_ko || ""),
        recommendedConfigKo: String(raw.recommended_config_ko || ""),
        benefitKo: String(raw.benefit_ko || ""),
        verifyKo: String(raw.verify_ko || ""),
        currentStateEn: String(raw.current_state_en || ""),
        recommendedConfigEn: String(raw.recommended_config_en || ""),
        benefitEn: String(raw.benefit_en || ""),
        verifyEn: String(raw.verify_en || ""),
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
      const live = window.fdaiV1Live;
      if (!live || typeof live.fetchJson !== "function") return;
      const apiKey = fwKey.replace(/^fw-/, "");
      if (!countsOnly && loadedLiveFrameworks.has(fwKey)) {
        renderFrameworkMatrix(fwKey);
        return;
      }
      const lim = countsOnly ? 1 : GOV_FW_PAGE_LIMIT;
      const pageUrl = (offset) => `/api/v1/governance/frameworks?framework=${encodeURIComponent(apiKey)}&limit=${lim}${offset ? `&offset=${offset}` : ""}`;
      const pageData = (r) => (r?.ok && r.data?.measurement_state === "measured" ? r.data.data : null);
      const res = await live.fetchJson(pageUrl(0));
      const first = pageData(res);
      const offsets = countsOnly || !first ? [] : govFrameworkOffsets(govFrameworkTotal(first, apiKey) || 0, (first.controls || []).length);
      const rest = await Promise.all(offsets.map((at) => live.fetchJson(pageUrl(at)).catch(() => null)));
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
      const merged = govMergeFrameworkPages([first, ...rest.map(pageData)], apiKey);
      const d = merged.data;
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

      const fmtRevDate = window.fdaiFormatRevisionDate || ((v) => String(v || ""));
      const msrcRevRaw = d.msrc_summary?.source_revision || "";
      const metaMap = {
        "fw-mcsb": {
          title: `보안 벤치마크 (MCSB · ${c.mcsb ?? 0}건)`,
          desc: "Microsoft 클라우드 보안 기준(MCSB) 통제 항목",
          metaStrip: {
            items: [
              { label: "기준", value: "MCSB", tone: "live", dot: true },
              { label: "버전", value: d.framework_version || "v1" },
              { label: "통제", value: `${Number(c.mcsb ?? 0).toLocaleString("ko-KR")}건` }
            ],
            details: [
              ["표준 프레임워크", "Microsoft Cloud Security Benchmark (MCSB)"],
              ["공식 버전", d.framework_version || "v1", true],
              ["평가 범위", `실측 ${Number(c.mcsb ?? 0).toLocaleString("ko-KR")}건`]
            ]
          }
        },
        "fw-caf": {
          title: `클라우드 도입 기준 (CAF · ${c.caf ?? 0}건)`,
          desc: "Azure 클라우드 도입 프레임워크(CAF) 거버넌스 기준",
          metaStrip: {
            items: [
              { label: "기준", value: "CAF", tone: "live", dot: true },
              { label: "버전", value: d.framework_version || "v1" },
              { label: "통제", value: `${Number(c.caf ?? 0).toLocaleString("ko-KR")}건` }
            ],
            details: [
              ["표준 프레임워크", "Cloud Adoption Framework (CAF)"],
              ["공식 버전", d.framework_version || "v1", true]
            ]
          }
        },
        "fw-wara": {
          title: `신뢰성 평가 (WARA · ${c.wara ?? 0}건)`,
          desc: "Well-Architected 신뢰성·복원력 아키텍처 권고안",
          metaStrip: {
            items: [
              { label: "기준", value: "WARA", tone: "live", dot: true },
              { label: "권고", value: `${Number(c.wara ?? 0).toLocaleString("ko-KR")}건` }
            ]
          }
        },
        "fw-waf": {
          title: `권장 모범 사례 (WAF · ${c.waf ?? 0}건)`,
          desc: "Well-Architected Framework 아키텍처 모범 사례 기준",
          metaStrip: {
            items: [
              { label: "기준", value: "WAF", tone: "live", dot: true },
              { label: "버전", value: d.framework_version || "v1" },
              { label: "항목", value: `${Number(c.waf ?? 0).toLocaleString("ko-KR")}건` }
            ],
            details: [
              ["표준 프레임워크", "Azure Well-Architected Framework"],
              ["공식 버전", d.framework_version || "v1", true]
            ]
          }
        },
        "fw-msrc": {
          title: `보안 권고 (MSRC 긴급 · ${Number(c.msrc ?? 0).toLocaleString("ko-KR")}건)`,
          desc: "실제 악용(KEV)·미패치 공개·내 환경 런타임 탐지 핵심 권고만 선별 표시",
          metaStrip: {
            items: [
              { value: "긴급 핵심 선별", tone: "sec", dot: true },
              ...(msrcRevRaw ? [{ label: "기준", value: fmtRevDate(msrcRevRaw) }] : []),
              { label: "KEV", value: `${Number(d.msrc_summary?.exploited_count || 0).toLocaleString("ko-KR")}건` },
              { label: "미패치", value: `${Number(d.msrc_summary?.publicly_disclosed_count || 0).toLocaleString("ko-KR")}건` },
              { label: "내 환경", value: `${Number(d.msrc_summary?.runtime_detected_cves || 0).toLocaleString("ko-KR")}건` },
              ...(Number(d.msrc_summary?.total_cves || 0) > 0
                ? [{
                    value: `전체 ${Number(d.msrc_summary.total_cves).toLocaleString("ko-KR")} CVE 보기 →`,
                    onClick: () => {
                      if (typeof activateRulesRail === "function") activateRulesRail("sec-cves", { resetFilters: true });
                    }
                  }]
                : [])
            ],
            details: [
              ["카탈로그 리비전", msrcRevRaw || "카탈로그 기본", true],
              ["실제 악용 확인 (KEV)", `${Number(d.msrc_summary?.exploited_count || 0).toLocaleString("ko-KR")}건`],
              ["미패치 공개 CVE", `${Number(d.msrc_summary?.publicly_disclosed_count || 0).toLocaleString("ko-KR")}건`],
              ["내 환경 런타임 탐지", `${Number(d.msrc_summary?.runtime_detected_cves || 0).toLocaleString("ko-KR")}건`],
              ["전체 CVE 카탈로그", `${Number(d.msrc_summary?.total_cves || 0).toLocaleString("ko-KR")}건`]
            ]
          }
        }
      };
      if (isCsaAssessment) {
        metaMap[fwKey] = {
          title: `${d.title_ko || d.title_en || fwKey} · ${Number(csaSum?.total || 0)}문항`,
          desc: d.description_ko || "공식 아키텍처 성숙도 평가 기준",
          metaStrip: {
            lead: d.description_ko || "",
            items: [
              { label: "버전", value: d.framework_version || "pinned" },
              ...(d.duration_label ? [{ label: "예상 소요", value: d.duration_label }] : [])
            ],
            details: [
              ["평가 기준", d.title_ko || d.title_en || fwKey],
              ["공식 버전", d.framework_version || "pinned", true],
              ["예상 소요", d.duration_label || "-"]
            ]
          }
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
        const guidanceKo = String(ctrl.rationale_ko || `${domainKo} 영역의 통제 기준입니다. 기준 원문에 설명이 없어 공식 문서에서 조치 방법을 확인하세요.`);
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
      const msrcSum = d.msrc_summary || null;
      const summaryItems = isCsaAssessment && csaSum
        ? [
            { label: "자동 관측", value: `${csaSum.automated}`, tone: "live" },
            { label: "반자동", value: `${csaSum.semi_automated}` },
            { label: "수동 증적", value: `${csaSum.manual_evidence}` },
            { label: "인터뷰 완료", value: `${csaSum.interviewed}`, tone: "live" },
            { label: "인터뷰 필요", value: `${csaSum.interview_required}`, tone: csaSum.interview_required > 0 ? "human" : "neutral" },
            ...(csaSum.not_in_scope_count > 0 ? [{ label: "미사용", value: `${csaSum.not_in_scope_count}` }] : [])
          ]
        : (fwKey === "fw-msrc" && msrcSum
          ? [
              { label: "런타임 탐지", value: `${Number(msrcSum.runtime_violated_count ?? 0).toLocaleString("ko-KR")}건`, tone: Number(msrcSum.runtime_violated_count || 0) > 0 ? "sec" : "neutral" },
              { label: "확인 필요", value: `${Number(iqSum?.open_high_impact_count || 0).toLocaleString("ko-KR")}건`, tone: "human" },
              { label: "인터뷰 완료", value: `${Number(iqSum?.answered_count || 0).toLocaleString("ko-KR")}건`, tone: "live" },
              ...(Number(iqSum?.not_in_scope_count || 0) > 0 ? [{ label: "미사용", value: `${Number(iqSum.not_in_scope_count).toLocaleString("ko-KR")}건` }] : [])
            ]
          : [
              { label: "자동 관측", value: `${Number(iqSum?.auto_observed_count || 0).toLocaleString("ko-KR")}건`, tone: "live" },
              { label: "확인 필요", value: `${Number(iqSum?.open_high_impact_count || 0).toLocaleString("ko-KR")}건`, tone: Number(iqSum?.open_high_impact_count || 0) > 0 ? "human" : "neutral" },
              ...(Number(iqSum?.answered_count || 0) > 0 ? [{ label: "인터뷰 완료", value: `${Number(iqSum.answered_count).toLocaleString("ko-KR")}건`, tone: "live" }] : []),
              ...(Number(iqSum?.not_in_scope_count || 0) > 0 ? [{ label: "구독 미사용", value: `${Number(iqSum.not_in_scope_count).toLocaleString("ko-KR")}건` }] : [])
            ]);
      const summaryText = summaryItems.map((it) => `${it.label} ${it.value}`).join(" · ");
      FRAMEWORKS[fwKey] = {
        title: meta.title,
        desc: meta.desc,
        metaStrip: meta.metaStrip || null,
        summaryItems,
        isCsaAssessment,
        csaSummary: csaSum,
        summaryText,
        emptyMessage: "해당 프레임워크에 수집된 통제 기준이 없습니다.",
        availableTotal: merged.total,
        partial: !countsOnly && !merged.complete,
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

