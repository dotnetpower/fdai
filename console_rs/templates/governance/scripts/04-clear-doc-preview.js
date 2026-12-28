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
        const isEmptyDataset = !DOCS.length;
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

