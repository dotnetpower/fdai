// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ── 7a. Knowledge, operational documents and repositories ──
       Both document lists read the same documents (`DOCS`). A click opens the common drawer; on the document
       screen the drawer also holds the editor's tools, which live in #govDocDetail while no document is open. */
    const KNOW_PAGE = 15;
    const DOC_OLD_DAYS = 90;
    const knowTx = (ko, en) => window.FdaiParts.tx(ko, en);
    /** English for a name that the Korean word lists give. */
    const knowSay = (ko) => (docIsEn() ? window.fdaiV1I18n?.translate?.(String(ko || "")) || ko : ko);
    const knowCount = (n) => Number(n || 0).toLocaleString();
    const knowUnit = (n) => knowTx(`${knowCount(n)}건`, knowCount(n));

    const DOC_KINDS = {
      all: ["전체 종류", "All kinds"], rules: ["기본 운영 규칙", "Built-in rules"], "sre-runbooks": ["장애 대응 절차", "Runbooks"], "arch-guides": ["구성 기준", "Configuration standards"], handover: ["인수인계", "Handover"],
    };
    const DOC_STATES = {
      all: ["전체", "All"], user: ["직접 올린 문서", "Your documents"], active: ["사용 중", "In use"], inactive: ["사용 안 함", "Not in use"], old: ["오래된 문서", "Old documents"],
    };
    const knowKind = (key) => knowTx(...(DOC_KINDS[key] || ["기타", "Other"]));

    // null while the first answer is on its way, false when it could not be read.
    let docsRead = null;
    let docListInfo = {};
    let knowPayload = null;
    let docPage = 1;
    let knowPage = 1;
    let docOpenId = "";
    const docStudio = document.getElementById("govDocDetail");
    const docStudioHome = docStudio?.parentElement || null;

    const docAgeDays = (d) => (d.updatedMs ? Math.floor((Date.now() - d.updatedMs) / 86400000) : 0);
    const docIsOld = (d) => d.origin === "user" && !d.fromRepo && d.active !== false && docAgeDays(d) > DOC_OLD_DAYS;
    const docTargetName = (d) => (d.resourceType ? knowSay(hResourceType(d.resourceType)) : "");

    function readGovernanceDocument(raw, idx) {
      const user = raw.origin === "user";
      const ruleId = String(raw.rule_id || "");
      const refs = Array.isArray(raw.ontology_refs) ? raw.ontology_refs : [];
      const ruleName = ruleId ? window.fdaiRuleTitle?.(ruleId) : "";
      const doc = {
        id: String(raw.doc_id || raw.id || `doc-${idx}`),
        origin: user ? "user" : "catalog",
        fromRepo: user && raw.editable === false, // read from a connected repository or another place
        ruleId,
        resourceType: user ? "" : String(raw.resource_type || ""),
        category: String(raw.category || ""),
        severity: String(raw.severity || ""),
        rawTitle: String(raw.raw_title || raw.title || ""),
        rawExcerpt: String(raw.excerpt || ""),
        active: raw.active !== false,
        currentVersion: Number(raw.current_version || 1),
        versions: Array.isArray(raw.versions) ? raw.versions : [],
        blocks: Array.isArray(raw.blocks) ? raw.blocks : [],
        markdown: String(raw.markdown || ""),
        distillation: user ? raw.distillation || { entities: [], causal_edges: [], entity_count: 0, causal_edge_count: 0 } : undefined,
        originalFilename: String(raw.original_filename || ""),
        updatedMs: Date.parse(raw.updated_at || "") || 0,
        updatedBy: String(raw.updated_by_name || window.fdaiV1Humanize?.account?.(raw.updated_by) || raw.updated_by || ""),
        name: (user ? String(raw.title || "") : ruleName || (docIsEn() ? String(raw.raw_title || "") : hInlineMachineText(raw.title || ""))) || knowTx("이름 없는 문서", "Unnamed document"),
        collection: user ? String(raw.collection || "sre-runbooks") : "rules",
        chunksCount: Number(raw.chunk_count || (Array.isArray(raw.chunks) ? raw.chunks.length : 1) || 1),
        hash: raw.content_hash ? `sha256:${String(raw.content_hash).slice(0, 16)}` : "",
        onto: refs,
        chunks: Array.isArray(raw.chunks) && raw.chunks.length ? raw.chunks : [{ text: String(raw.excerpt || raw.markdown || "") }],
      };
      doc.version = `v${doc.currentVersion}`;
      doc.find = [doc.id, doc.name, doc.rawTitle, doc.rawExcerpt, doc.markdown, doc.originalFilename, docTargetName(doc), knowKind(doc.collection), ...refs].join(" ").toLowerCase();
      return doc;
    }

    function hydrateLiveDocuments(payload) {
      if (!payload) return;
      docListInfo = payload;
      docsRead = true;
      DOCS.splice(0, DOCS.length, ...(payload.documents || payload.items || []).map(readGovernanceDocument));
      if (!DOCS.some((d) => d.id === selectedDocId)) selectedDocId = DOCS[0]?.id || "";
      renderDocsTable();
      renderKnowledgeScreen();
      // Only the document that the drawer shows now: another drawer may be open since.
      const shown = new URLSearchParams(window.location.search).get("item") === docOpenId;
      const open = docOpenId && shown && docStudio?.isConnected && window.FdaiParts.drawer.isOpen() ? DOCS.find((d) => d.id === docOpenId) : null;
      if (open) openGovernanceDocument(open, null);
      window.FdaiParts.drawer.syncLink();
    }

    function hydrateLiveKnowledge(payload) {
      if (!payload) return;
      knowPayload = payload;
      renderKnowledgeScreen();
      renderRepositoryScreen();
      if (activeGovernancePanelId() === "knowledge") void loadKnowledgeDocuments();
      window.FdaiParts.drawer.syncLink();
    }

    /** The knowledge screen lists every document, so it reads the documents next to its own answer. */
    async function loadKnowledgeDocuments() {
      try {
        const body = await window.FdaiParts.fetchJson("/api/v1/governance/documents");
        if (!body?.data?.documents) throw new Error("no documents");
        hydrateLiveDocuments(body.data);
      } catch (_e) {
        if (docsRead !== true) docsRead = false;
        renderKnowledgeScreen();
      }
    }

    function clearKnowledgeScreen(panelId, failed) {
      const state = failed ? false : null;
      if (panelId === "documents" || panelId === "knowledge") {
        DOCS.length = 0;
        docsRead = state;
      }
      if (panelId !== "documents") knowPayload = state;
      if (panelId === "documents") renderDocsTable();
      else if (panelId === "knowledge") renderKnowledgeScreen();
      else renderRepositoryScreen();
    }

    /* ---- the two lists ---- */
    const knowInChip = (d, key) => key === "all" || (key === "user" ? d.origin === "user" && !d.fromRepo : key === "active" ? d.active : key === "inactive" ? !d.active : docIsOld(d));
    const knowRetry = (panelId) => () => probeGovernanceApi(panelId, true);
    const knowCell = (ko, en, text) => mkEl("td", { "data-label": knowTx(ko, en) }, text);

    function documentRow(d, trailing) {
      const user = d.origin === "user";
      const name = mkEl("td", { className: "gk-main" });
      name.append(mkEl("strong", null, d.name), mkEl("small", null, user
        ? [isOutsideDoc(d) ? knowTx("연결해서 가져온 문서", "From a connected place") : d.fromRepo ? knowTx("저장소에서 가져온 문서", "From a repository") : knowTx("직접 올린 문서", "Your document"), d.version, d.originalFilename].filter(Boolean).join(" · ")
        : [knowTx("FDAI 기본 운영 규칙", "Built-in FDAI rule"), d.category ? knowSay(hCategory(d.category)) : ""].filter(Boolean).join(" · ")));
      const status = knowCell("상태", "State");
      status.append(d.active
        ? window.FdaiParts.badge(docIsOld(d) ? knowTx("오래됨", "Old") : knowTx("사용 중", "In use"), docIsOld(d) ? "sre" : "live")
        : window.FdaiParts.badge(knowTx("사용 안 함", "Not in use"), "neutral"));
      const tr = mkEl("tr", { "data-select-doc": d.id });
      tr.append(name, ...trailing(d), status);
      return window.FdaiParts.drawer.bindRow(tr, (node) => openGovernanceDocument(d, node));
    }

    /** Fills one list: loading, not read, nothing there, nothing found, or a page of rows. */
    function paintKnowledgeList({ prefix, panelId, all, rows, row, page, onPage, onReset, empty }) {
      const parts = window.FdaiParts;
      const at = (name) => document.getElementById(prefix + name);
      const wrap = at("Wrap");
      if (!wrap) return;
      const blank = (node) => {
        wrap.hidden = true;
        at("Pager").hidden = true;
        at("Count").textContent = "";
        at("State").replaceChildren(node);
      };
      if (docsRead === null) return blank(parts.loading(4));
      if (docsRead === false) return blank(parts.failure(null, knowRetry(panelId)));
      if (!all.length) return blank(parts.state("empty", empty));
      if (!rows.length) {
        const none = parts.state("empty", { title: knowTx("조건에 맞는 문서가 없습니다", "Nothing matches") });
        none.append(parts.button({ label: knowTx("필터 초기화", "Reset filters"), onClick: onReset }));
        return blank(none);
      }
      at("State").replaceChildren();
      at("Count").textContent = rows.length === all.length ? knowUnit(all.length) : knowTx(`${all.length}건 중 ${rows.length}건`, `${rows.length} of ${all.length}`);
      const last = Math.ceil(rows.length / KNOW_PAGE);
      const now = Math.min(Math.max(1, page), last);
      wrap.hidden = false;
      wrap.querySelector("tbody").replaceChildren(...rows.slice((now - 1) * KNOW_PAGE, now * KNOW_PAGE).map(row));
      at("Pager").hidden = last < 2;
      if (last > 1) window.fdaiRenderTablePager?.(at("Pager"), { total: rows.length, page: now, pageSize: KNOW_PAGE, hideWhenSinglePage: true, ariaLabel: knowTx("문서 목록 페이지 이동", "Pages of the document list"), onPageChange: onPage });
    }

    const knowUrl = (panelId, patch, opts) => {
      if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === panelId) window.FdaiUrlState.set(patch, opts);
    };

    /* ---- operational documents ---- */
    function renderDocsTable() {
      const parts = window.FdaiParts;
      if (!parts || !document.getElementById("govDocWorkbench")) return;
      const q = (document.getElementById("govDocSearch")?.value || "").trim().toLowerCase();
      const read = docsRead === true;
      const rows = DOCS.filter((d) => (activeDocCol === "all" || d.collection === activeDocCol) && knowInChip(d, activeDocStatusFilter) && (!q || d.find.includes(q)));
      const users = DOCS.filter((d) => d.origin === "user" && !d.fromRepo);
      const edges = docListInfo.distilled_ontology_summary?.active_causal_edge_count;
      const pick = (key) => () => chooseDocFilter("status", key);
      document.getElementById("govDocFigures")?.replaceChildren(...parts.figures([
        { label: knowTx("보관 문서", "Documents"), value: read ? DOCS.length : null, unit: knowTx("건", ""), note: read ? knowTx(`기본 규칙 ${DOCS.filter((d) => d.origin !== "user").length}건 포함`, `${DOCS.filter((d) => d.origin !== "user").length} built-in rules included`) : "", onOpen: pick("all") },
        { label: knowTx("직접 올린 문서", "Your documents"), value: read ? users.length : null, unit: knowTx("건", ""), note: read && !users.length ? knowTx("아직 올린 문서가 없습니다", "None added yet") : "", onOpen: pick("user") },
        { label: knowTx("원인과 결과 관계", "Causes and effects"), value: read && Number.isFinite(edges) ? edges : null, unit: knowTx("건", ""), note: knowTx("직접 올린 문서에서 찾은 관계", "Found in your documents"), href: "/governance/ontology" },
        { label: knowTx("오래된 문서", "Old documents"), value: read ? users.filter(docIsOld).length : null, unit: knowTx("건", ""), note: knowTx(`${DOC_OLD_DAYS}일 넘게 고치지 않은 문서`, `Not changed for ${DOC_OLD_DAYS} days`), alert: users.some(docIsOld), onOpen: pick("old") },
      ]).children);
      const paint = (id, words, active, attr, count) => document.getElementById(id)?.replaceChildren(...Object.entries(words).map(([key, name]) => {
        const chip = mkEl("button", { type: "button", className: `fp-chip${key === active ? " is-active" : ""}`, "aria-pressed": String(key === active), [attr]: key }, knowTx(...name));
        if (read) chip.append(mkEl("span", null, knowCount(count(key))));
        return chip;
      }));
      paint("govDocStatusChips", DOC_STATES, activeDocStatusFilter, "data-doc-status-filter", (key) => DOCS.filter((d) => knowInChip(d, key)).length);
      paint("govDocColChips", DOC_KINDS, activeDocCol, "data-doc-col", (key) => DOCS.filter((d) => key === "all" || d.collection === key).length);
      paintKnowledgeList({
        prefix: "govDoc", panelId: "documents", all: DOCS, rows, page: docPage,
        onPage: (p) => { docPage = p; renderDocsTable(); },
        onReset: () => { document.getElementById("govDocSearch").value = ""; knowUrl("documents", { q: null }); activeDocCol = "all"; chooseDocFilter("status", "all"); },
        empty: { title: knowTx("보관 중인 문서가 없습니다", "No documents yet"), text: knowTx("새 문서를 작성하거나 파일을 올리세요.", "Write a new document or add a file.") },
        row: (d) => documentRow(d, () => [
          knowCell("종류", "Kind", knowKind(d.collection)),
          knowCell("연결된 대상", "Applies to", docTargetName(d) || d.onto.slice(0, 2).join(", ") || knowTx("없음", "None")),
          knowCell("고친 시각", "Changed", d.updatedMs ? window.fdaiTime.day(d.updatedMs) : knowTx("기본 제공", "Built in")),
        ]),
      });
    }

    function chooseDocFilter(what, key) {
      if (what === "col") activeDocCol = DOC_KINDS[key] ? key : "all";
      else activeDocStatusFilter = DOC_STATES[key] ? key : "all";
      docPage = 1;
      knowUrl("documents", { col: activeDocCol === "all" ? null : activeDocCol, doc_status: activeDocStatusFilter === "all" ? null : activeDocStatusFilter }, { push: true });
      renderDocsTable();
    }
    function restoreDocFilters(params) {
      activeDocCol = DOC_KINDS[params.col] ? params.col : "all";
      activeDocStatusFilter = DOC_STATES[params.doc_status] ? params.doc_status : "all";
      renderDocsTable();
    }

    document.getElementById("govDocWorkbench")?.addEventListener("click", (e) => {
      const chip = e.target instanceof Element ? e.target.closest("[data-doc-col], [data-doc-status-filter]") : null;
      if (!chip) return;
      if (chip.hasAttribute("data-doc-col")) chooseDocFilter("col", chip.getAttribute("data-doc-col"));
      else chooseDocFilter("status", chip.getAttribute("data-doc-status-filter"));
    });
    document.getElementById("govDocSearch")?.addEventListener("input", govDebounce(() => {
      knowUrl("documents", { q: (document.getElementById("govDocSearch")?.value || "").trim() || null });
      docPage = 1;
      renderDocsTable();
    }, 220));

    /* ---- one document ---- */
    /** The stored text. Markdown is drawn; a rule is stored in English and says so. */
    function documentText(d) {
      const box = mkEl("div", { className: "gk-text" });
      const parts = d.origin === "user" ? null : govDocParts(d.rawExcerpt);
      const texts = parts && (parts.rule || parts.actionText) ? [parts.rule, parts.actionText].filter(Boolean) : d.chunks.map((c) => String(c.text || "").trim()).filter(Boolean);
      const codeApi = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      texts.forEach((text) => {
        const rich = /(?:```|~~~|^#{1,4}\s|\*\*[^*\n]+\*\*|^\s*[-*]\s+)/m.test(text) ? codeApi?.renderRichContent?.(text, { compact: true, codeMaxHeight: "260px" }) : null;
        if (rich) box.append(rich);
        else text.split(/\n{2,}/).forEach((p) => box.append(mkEl("p", { "data-i18n-skip": "" }, p)));
      });
      if (!texts.length) box.append(mkEl("p", { className: "cell-muted" }, knowTx("저장된 본문이 없습니다.", "No text is stored.")));
      return box;
    }

    /** The text of a built-in rule. It is stored in English, so in Korean it stays folded. */
    function ruleOriginal(d) {
      if (docIsEn()) return documentText(d);
      const fold = mkEl("details", { className: "cs-disclosure" });
      fold.append(mkEl("summary", {}, "영어 원문 보기"), documentText(d));
      return fold;
    }

    function openGovernanceDocument(d, trigger) {
      const parts = window.FdaiParts;
      const user = d.origin === "user";
      const here = activeGovernancePanelId() === "documents" && docStudio;
      const info = user ? null : govDocParts(d.rawExcerpt);
      const action = info?.action ? knowSay(hAction(info.action)) : "";
      const target = docTargetName(d);
      const old = docIsOld(d);
      selectedDocId = d.id;
      docOpenId = d.id;
      if (docStudio && docStudio.parentElement !== docStudioHome) docStudioHome.append(docStudio);
      const summary = user
        ? knowTx(`${d.fromRepo && isOutsideDoc(d) ? "연결해서 가져온 문서입니다. 고치려면 원본에서 고치세요." : d.fromRepo ? "연결된 저장소에서 가져온 문서입니다. 고치려면 저장소에서 고치세요." : "직접 올린 문서입니다."} ${d.active ? "AI 채팅이 답할 때 이 문서를 찾아 근거로 씁니다." : "지금은 사용하지 않아 AI 채팅과 원인 분석에서 빠집니다."}`,
          `${d.fromRepo && isOutsideDoc(d) ? "A document of a connected place. Change the original." : d.fromRepo ? "A document of a connected repository. Change it in the repository." : "A document that you added."} ${d.active ? "The AI chat looks it up and uses it as evidence." : "It is not in use, so the AI chat and the cause analysis leave it out."}`)
        : knowTx(`${target || "Azure 리소스"}에 적용하는 기본 운영 규칙입니다. AI 채팅이 답할 때 이 내용을 찾아 근거로 씁니다.`,
          `A built-in rule for ${target || "Azure resources"}. The AI chat looks it up and uses it as evidence.`);
      const original = d.fromRepo && isOutsideDoc(d) ? outsideLink(d) : "";
      const links = [];
      if (here) links.push({ label: user && !d.fromRepo ? knowTx("문서 고치기", "Edit this document") : knowTx("복제해 편집", "Copy and edit"), onClick: () => openDocEditor(d, { fork: !user || d.fromRepo }) });
      if (original) links.push({ label: knowTx("원본 열기", "Open the original"), href: original, side: true });
      if (d.fromRepo && isOutsideDoc(d)) links.push({ label: knowTx("연결 보기", "See the connection"), href: selBuildUrl("knowledge", outsideOf(d)?.id || "") });
      else if (d.fromRepo) links.push({ label: knowTx("코드 저장소 보기", "See the code repositories"), href: "/governance/repositories" });
      else links.push({ label: knowTx("운영 문서에서 열기", "Open in operational documents"), href: selBuildUrl("documents", d.id) });
      if (d.ruleId) links.push({ label: knowTx("이 규칙의 점검 결과 보기", "See what this rule found"), href: `/governance/rules?tab=rules&item=${encodeURIComponent(d.ruleId)}` });
      links.push({ label: knowTx("이 문서를 근거로 질문하기", "Ask about this document"), onClick: () => document.getElementById("fdaiDrawerAskChat")?.click() });
      links.push({ label: knowTx("연결된 리소스 보기", "See related resources"), href: "/governance/ontology" });
      const opened = parts.drawer.open({
        id: d.id,
        title: d.name,
        badge: d.active ? { text: old ? knowTx("오래됨", "Old") : knowTx("사용 중", "In use"), tone: old ? "sre" : "live" } : { text: knowTx("사용 안 함", "Not in use"), tone: "neutral" },
        meta: knowKind(d.collection),
        summary,
        facts: user ? [
          [knowTx("버전", "Version"), d.version],
          [knowTx("마지막으로 고친 시각", "Last changed"), d.updatedMs ? window.fdaiTime.exact(d.updatedMs) : ""],
          [knowTx("고친 사람", "Changed by"), d.updatedBy],
          [d.fromRepo && isOutsideDoc(d) ? knowTx("원본", "Original") : knowTx("원본 파일", "Original file"), original || d.originalFilename],
          [knowTx("찾은 관계", "Relationships found"), knowUnit(d.distillation?.causal_edge_count)],
        ] : [
          [knowTx("적용 대상", "Applies to"), target],
          [knowTx("영역", "Area"), knowSay(hCategory(d.category))],
          [knowTx("심각도", "Severity"), d.severity ? knowSay(hSeverity(d.severity)) : ""],
          [knowTx("어길 때 제안하는 조치", "Suggested fix"), action],
        ],
        sections: [
          here ? { title: knowTx("문서 내용과 기록", "Text and history"), node: docStudio }
            : { title: knowTx("원문", "Original text"), node: user ? documentText(d) : ruleOriginal(d) },
        ],
        next: {
          text: old ? knowTx(`${docAgeDays(d)}일 동안 고치지 않았습니다. 지금도 맞는 내용인지 확인하세요.`, `Not changed for ${docAgeDays(d)} days. Check that it is still correct.`)
            : !d.active ? knowTx("답변 근거로 다시 쓰려면 활성화하세요.", "Activate it to use it as evidence again.")
              : knowTx("할 일은 없습니다.", "Nothing needs to be done."),
          links,
        },
        refs: [
          [knowTx("문서 ID", "Document ID"), d.id],
          [knowTx("규칙 ID", "Rule ID"), d.ruleId],
          [knowTx("영어 이름", "English name"), user ? "" : d.rawTitle],
          [knowTx("조치 ID", "Action ID"), info?.action],
          [knowTx("점검 속성", "Checked properties"), info?.signals.join(", ")],
          [knowTx("본문 해시", "Text hash"), d.hash],
        ],
        context: { entity_kind: "document", document_id: d.id, rule_id: d.ruleId || undefined, resource_type: d.resourceType || undefined },
      }, trigger);
      if (opened && here) {
        document.getElementById("docPrevChunks")?.replaceChildren(user ? documentText(d) : ruleOriginal(d));
        syncDocStudioInspector(d);
        switchDocInspectorTab(window.FdaiUrlState?.get()?.doc_tab || "preview");
      }
      return opened;
    }

    /** Opens the document that an address names: its id, its rule, or its name. */
    function openGovernanceDocumentLink(id) {
      if (window.FdaiUrlState?.get()?.doc_mode) return true; // the editor is open for this document
      const key = String(id).replace(/^knowledge:/, "");
      const hit = DOCS.find((d) => d.id === key || d.id === `doc:${key}` || d.name === key || d.onto.includes(key));
      if (hit) return openGovernanceDocument(hit, null);
      const source = (outsideSources() || []).find((s) => s.id === key);
      if (source) return openOutsideSource(source, null);
      const repo = knowledgeRepositories().find((r) => r.id === key || r.name === key);
      return repo ? openRepository(repo, null) : false;
    }

    /* ---- knowledge: sources and everything that can be searched ---- */
    function renderKnowledgeScreen() {
      const parts = window.FdaiParts;
      if (!parts || !document.getElementById("knowFigures")) return;
      const read = docsRead === true;
      const users = DOCS.filter((d) => d.origin === "user" && !d.fromRepo);
      const services = Object.keys(REPO_SCREENS).map((id) => ({ id, s: REPO_SCREENS[id], known: repositoryService(id) }));
      const joined = (read && DOCS.length ? 1 : 0) + services.filter((x) => x.known?.connected).length + new Set((outsideSources() || []).map((s) => s.kind)).size;
      const possible = 1 + services.length + Object.keys(OUTSIDE).length;
      const old = users.filter(docIsOld).length;
      document.getElementById("knowFigures").replaceChildren(...parts.figures([
        { label: knowTx("연결된 원본", "Connected sources"), value: read && knowPayload ? joined : null, unit: knowTx(`/ ${possible}종류`, `of ${possible}`), note: knowTx("올린 문서, 코드 저장소, 웹 페이지, 사내 문서 서비스", "Files, code repositories, web pages, document services"), onOpen: () => document.getElementById("knowSources")?.scrollIntoView({ behavior: "smooth", block: "center" }) },
        { label: knowTx("검색되는 문서", "Searchable documents"), value: read ? DOCS.filter((d) => d.active).length : null, unit: knowTx("건", ""), note: knowTx("AI 채팅이 근거로 찾아 씁니다", "The AI chat uses them as evidence"), href: "/governance/documents?doc_status=active" },
        { label: knowTx("직접 올린 문서", "Your documents"), value: read ? users.length : null, unit: knowTx("건", ""), note: read && !users.length ? knowTx("올리면 바로 검색됩니다", "Searchable as soon as you add one") : "", href: "/governance/documents?doc_status=user" },
        { label: knowTx("오래된 문서", "Old documents"), value: read ? old : null, unit: knowTx("건", ""), note: knowTx(`${DOC_OLD_DAYS}일 넘게 고치지 않은 문서`, `Not changed for ${DOC_OLD_DAYS} days`), alert: old > 0, href: "/governance/documents?doc_status=old" },
      ]).children);
      const on = (yes) => (yes ? parts.badge(knowTx("연결됨", "Connected"), "live") : parts.badge(knowTx("연결 안 됨", "Not connected"), "neutral"));
      const sources = document.getElementById("knowSources");
      if (knowPayload === null) sources.replaceChildren(parts.loading(4));
      else if (!knowPayload) sources.replaceChildren(parts.failure(null, knowRetry("knowledge")));
      else {
        sources.replaceChildren(parts.list([
          { badge: read && !DOCS.length ? on(false) : on(true), title: knowTx("운영 문서", "Operational documents"), sub: knowTx("기본 운영 규칙과 직접 올린 PDF, Word, PowerPoint, Markdown 문서", "Built-in rules and the PDF, Word, PowerPoint and Markdown files you add"), end: read ? knowUnit(DOCS.filter((d) => !d.fromRepo).length) : "", href: "/governance/documents" },
          ...services.map(({ id, s, known }) => ({ badge: on(known?.connected), title: s.name, sub: knowTx("저장소의 운영 절차 문서", "Runbooks of a repository"), end: known?.connected ? knowTx(`${known.count}개`, String(known.count)) : "", href: `/governance/repositories?repo_service=${id}` })),
          ...outsideRows(),
        ]));
      }
      const select = document.getElementById("govKnowledgeSrcFilter");
      const src = select?.value || "all";
      const q = (document.getElementById("govKnowledgeSearch")?.value || "").trim().toLowerCase();
      const all = [...DOCS, ...knowledgeRepositories()];
      const rows = all.filter((x) => (src === "all" || src === (x.service || outsideOf(x)?.kind || "문서")) && (!q || (x.find || `${x.name} ${x.branch}`.toLowerCase()).includes(q)));
      paintKnowledgeList({
        prefix: "know", panelId: "knowledge", all, rows, page: knowPage,
        onPage: (p) => { knowPage = p; renderKnowledgeScreen(); },
        onReset: () => { select.value = "all"; document.getElementById("govKnowledgeSearch").value = ""; knowUrl("knowledge", { q: null, k_src: null }); renderKnowledgeScreen(); },
        empty: { title: knowTx("검색할 문서가 없습니다", "Nothing to search yet"), text: knowTx("운영 문서 화면에서 문서를 올리세요.", "Add documents on the operational documents screen.") },
        row: (x) => (x.service ? repositoryRow(x) : documentRow(x, (d) => [
          knowCell("원본", "Source", OUTSIDE[outsideOf(d)?.kind]?.name() || knowTx("운영 문서", "Operational documents")),
          knowCell("연결된 대상", "Applies to", docTargetName(d) || d.onto.slice(0, 2).join(", ") || knowTx("없음", "None")),
        ])),
      });
    }

    function repositoryRow(r) {
      const name = mkEl("td", { className: "gk-main" });
      name.append(mkEl("strong", null, r.name), mkEl("small", null, [r.branch, r.commit.slice(0, 7)].filter(Boolean).join(" · ")));
      const status = knowCell("상태", "State");
      status.append(window.FdaiParts.badge(repoState(r).text, repoState(r).tone));
      const tr = mkEl("tr", { "data-select-doc": r.id });
      tr.append(name, knowCell("원본", "Source", REPO_SCREENS[r.service].name), knowCell("연결된 대상", "Applies to", knowTx("없음", "None")), status);
      return window.FdaiParts.drawer.bindRow(tr, (node) => openRepository(r, node));
    }

    document.getElementById("govKnowledgeSearch")?.addEventListener("input", govDebounce(() => {
      knowUrl("knowledge", { q: (document.getElementById("govKnowledgeSearch")?.value || "").trim() || null });
      knowPage = 1;
      renderKnowledgeScreen();
    }, 220));
    document.getElementById("knowConnect")?.addEventListener("click", (e) => openOutsideForm("web", e.currentTarget));
    document.getElementById("govKnowledgeSrcFilter")?.addEventListener("change", (e) => {
      knowUrl("knowledge", { k_src: e.target.value === "all" ? null : e.target.value }, { push: true });
      knowPage = 1;
      renderKnowledgeScreen();
    });
    document.addEventListener("DOMContentLoaded", () => {
      renderDocsTable();
      renderKnowledgeScreen();
      renderRepositoryScreen();
      ["knowledge", "documents", "repositories"].forEach((id) => window.FdaiParts.drawer.onLink(id, openGovernanceDocumentLink));
    });
