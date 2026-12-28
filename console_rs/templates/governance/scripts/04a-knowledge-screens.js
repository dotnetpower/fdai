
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
    const docIsOld = (d) => d.origin === "user" && d.active !== false && docAgeDays(d) > DOC_OLD_DAYS;
    const docTargetName = (d) => (d.resourceType ? knowSay(hResourceType(d.resourceType)) : "");

    function readGovernanceDocument(raw, idx) {
      const user = raw.origin === "user";
      const ruleId = String(raw.rule_id || "");
      const refs = Array.isArray(raw.ontology_refs) ? raw.ontology_refs : [];
      const ruleName = ruleId ? window.fdaiRuleTitle?.(ruleId) : "";
      const doc = {
        id: String(raw.doc_id || raw.id || `doc-${idx}`),
        origin: user ? "user" : "catalog",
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
        updatedBy: String(raw.updated_by || ""),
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
      const open = docOpenId && docStudio?.isConnected && window.FdaiParts.drawer.isOpen() ? DOCS.find((d) => d.id === docOpenId) : null;
      if (open) openGovernanceDocument(open, null);
      window.FdaiParts.drawer.syncLink();
    }

    function hydrateLiveKnowledge(payload) {
      if (!payload) return;
      knowPayload = payload;
      renderKnowledgeScreen();
      Object.keys(REPO_SCREENS).forEach(renderRepositoryScreen);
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
      else renderRepositoryScreen(panelId);
    }

    /* ---- the two lists ---- */
    const knowInChip = (d, key) => key === "all" || (key === "user" ? d.origin === "user" : key === "active" ? d.active : key === "inactive" ? !d.active : docIsOld(d));
    const knowRetry = (panelId) => () => probeGovernanceApi(panelId, true);
    const knowCell = (ko, en, text) => mkEl("td", { "data-label": knowTx(ko, en) }, text);

    function documentRow(d, trailing) {
      const user = d.origin === "user";
      const name = mkEl("td", { className: "gk-main" });
      name.append(mkEl("strong", null, d.name), mkEl("small", null, user
        ? [knowTx("직접 올린 문서", "Your document"), d.version, d.originalFilename].filter(Boolean).join(" · ")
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
      const users = DOCS.filter((d) => d.origin === "user");
      const edges = docListInfo.distilled_ontology_summary?.active_causal_edge_count;
      const pick = (key) => () => chooseDocFilter("status", key);
      document.getElementById("govDocFigures")?.replaceChildren(...parts.figures([
        { label: knowTx("보관 문서", "Documents"), value: read ? DOCS.length : null, unit: knowTx("건", ""), note: read ? knowTx(`기본 규칙 ${DOCS.length - users.length}건 포함`, `${DOCS.length - users.length} built-in rules included`) : "", onOpen: pick("all") },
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
          knowCell("고친 시각", "Changed", d.updatedMs ? new Date(d.updatedMs).toLocaleDateString(docIsEn() ? "en-US" : "ko-KR") : knowTx("기본 제공", "Built in")),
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
        ? knowTx(`직접 올린 문서입니다. ${d.active ? "AI 채팅이 답할 때 이 문서를 찾아 근거로 씁니다." : "지금은 사용하지 않아 AI 채팅과 원인 분석에서 빠집니다."}`,
          `A document that you added. ${d.active ? "The AI chat looks it up and uses it as evidence." : "It is not in use, so the AI chat and the cause analysis leave it out."}`)
        : knowTx(`${target || "Azure 리소스"}에 적용하는 기본 운영 규칙입니다. AI 채팅이 답할 때 이 내용을 찾아 근거로 씁니다.`,
          `A built-in rule for ${target || "Azure resources"}. The AI chat looks it up and uses it as evidence.`);
      const links = [];
      if (here) links.push({ label: user ? knowTx("문서 고치기", "Edit this document") : knowTx("복제해 편집", "Copy and edit"), onClick: () => openDocEditor(d, { fork: !user }) });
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
          [knowTx("마지막으로 고친 시각", "Last changed"), d.updatedMs ? new Date(d.updatedMs).toLocaleString(docIsEn() ? "en-US" : "ko-KR") : ""],
          [knowTx("고친 사람", "Changed by"), d.updatedBy],
          [knowTx("원본 파일", "Original file"), d.originalFilename],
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
      const repo = knowledgeRepositories().find((r) => r.id === key || r.name === key);
      return repo ? openRepository(repo, null) : false;
    }

    /* ---- repositories: GitHub, GitLab and Azure DevOps share one screen ---- */
    const REPO_SCREENS = {
      github: {
        name: "GitHub", state: "github", sources: "github_sources", unit: ["저장소", "repositories"],
        brings: ["운영 절차 문서와 Terraform 같은 구성 코드", "Runbooks and configuration code such as Terraform"],
        steps: [["읽기 전용 GitHub App 연결", "Connect a read-only GitHub App"], ["가져올 저장소와 브랜치 고르기", "Choose repositories and branches"], ["문서와 커밋 버전 자동 확인", "Documents and commit versions are read"]],
      },
      gitlab: {
        name: "GitLab", state: "gitlab", sources: "gitlab_sources", unit: ["프로젝트", "projects"],
        brings: ["프로젝트의 운영 절차 문서와 구성 코드", "Runbooks and configuration code of a project"],
        steps: [["읽기 전용 토큰 등록", "Add a read-only token"], ["가져올 프로젝트와 브랜치 고르기", "Choose projects and branches"], ["문서와 커밋 버전 자동 확인", "Documents and commit versions are read"]],
      },
      "azure-devops": {
        name: "Azure DevOps", state: "azure_devops", sources: "azure_devops_sources", unit: ["프로젝트", "projects"],
        brings: ["프로젝트 Wiki와 배포 이력", "Project wikis and deployment history"],
        steps: [["조직을 읽기 전용으로 연결", "Connect the organization, read only"], ["가져올 프로젝트와 Wiki 고르기", "Choose projects and wikis"], ["Wiki와 배포 이력 자동 확인", "Wikis and deployment history are read"]],
      },
    };

    /** What is known about one repository service, or null while it is not known. */
    function repositoryService(panelId) {
      if (!knowPayload) return null;
      const s = REPO_SCREENS[panelId];
      const src = knowPayload[s.sources] || {};
      const items = (Array.isArray(src.sources) ? src.sources : Array.isArray(src.items) ? src.items : []).map((r, i) => {
        const id = String(r.source_id || r.repository || `${panelId}-${i}`);
        const name = String(r.repository || r.source_id || knowTx("이름 없는 저장소", "Unnamed repository"));
        const commit = String(r.commit_sha || "");
        return { id, name, service: panelId, branch: String(r.branch || ""), commit, revision: Number(r.revision || 0), digest: String(r.registry_digest || ""), state: String(r.status || "").toLowerCase() };
      });
      const count = Math.max(items.length, Number(src.source_count || 0));
      return { items, count, connected: count > 0 || src.connected === true };
    }
    const knowledgeRepositories = () => Object.keys(REPO_SCREENS).flatMap((id) => repositoryService(id)?.items || []);
    const REPO_STATES = {
      failed: ["sec", "읽지 못함", "Could not be read"], error: ["sec", "읽지 못함", "Could not be read"], stale: ["sre", "오래됨", "Out of date"], pending: ["neutral", "읽는 중", "Being read"], claimed: ["neutral", "읽는 중", "Being read"],
    };
    const repoState = (r) => { const s = REPO_STATES[r.state] || ["live", "연결됨", "Connected"]; return { tone: s[0], text: knowTx(s[1], s[2]), bad: s[0] === "sec" }; };

    function openRepository(r, trigger) {
      const s = REPO_SCREENS[r.service];
      const st = repoState(r);
      return window.FdaiParts.drawer.open({
        id: r.id, title: r.name, badge: st, meta: s.name,
        summary: st.bad
          ? knowTx(`${s.name}에서 이 저장소를 읽지 못했습니다. 새 문서와 변경이 반영되지 않습니다.`, `${s.name} did not let FDAI read this repository. New documents and changes are missing.`)
          : knowTx(`${s.name}에서 읽기 전용으로 연결한 저장소입니다. 문서와 코드를 근거로만 쓰고 바꾸지 않습니다.`, `A repository connected from ${s.name}, read only. Its documents and code are used as evidence and never changed.`),
        facts: [[knowTx("브랜치", "Branch"), r.branch], [knowTx("마지막으로 읽은 커밋", "Last commit read"), r.commit.slice(0, 7), knowTx("아직 읽은 커밋이 없습니다", "No commit was read yet")], [knowTx("권한", "Access"), knowTx("읽기 전용", "Read only")]],
        next: st.bad
          ? { text: knowTx("저장소 접근 권한과 이름이 맞는지 확인하세요.", "Check the repository's name and access."), links: [{ label: knowTx("외부 연동 설정 열기", "Open integrations"), href: "/settings/integrations" }] }
          : { text: knowTx("할 일은 없습니다.", "Nothing needs to be done."), links: [{ label: knowTx("지식 관리 보기", "See knowledge"), href: "/governance/knowledge" }] },
        refs: [[knowTx("커밋", "Commit"), r.commit], [knowTx("저장소 ID", "Repository ID"), r.id], [knowTx("읽은 횟수", "Revision"), r.revision || ""], [knowTx("등록 해시", "Registration hash"), r.digest]],
        context: { entity_kind: "repository", service: s.name, repository: r.name, branch: r.branch || undefined },
      }, trigger);
    }

    const repoQuery = {};
    function renderRepositoryScreen(panelId) {
      const parts = window.FdaiParts;
      const host = document.querySelector(`.panel-view[data-panel-id="${panelId}"] [data-repo-screen]`);
      if (!parts || !host) return;
      const s = REPO_SCREENS[panelId];
      const known = repositoryService(panelId);
      if (!known) return host.replaceChildren(parts.card({ title: knowTx(`${s.name} 연결`, `${s.name} connection`), body: [knowPayload === null ? parts.loading(3) : parts.failure(null, knowRetry(panelId))] }));
      if (!known.connected) return host.replaceChildren(repositoryGuide(panelId));
      const latest = known.items.filter((r) => r.commit).length;
      const input = mkEl("input", { type: "search", className: "cs-input", maxlength: "200", autocomplete: "off", spellcheck: "false", placeholder: knowTx("이름 검색", "Search by name"), "aria-label": knowTx(`${s.name} 저장소 검색`, `Search ${s.name} repositories`), "data-repo-search": panelId });
      input.value = repoQuery[panelId] || "";
      const list = mkEl("div");
      const paint = () => {
        const q = input.value.trim().toLowerCase();
        const rows = known.items.filter((r) => !q || `${r.name} ${r.branch}`.toLowerCase().includes(q));
        list.replaceChildren(parts.list(rows.map((r) => ({
          badge: parts.badge(repoState(r).text, repoState(r).tone), title: r.name,
          sub: [r.branch, r.commit ? knowTx(`커밋 ${r.commit.slice(0, 7)}`, `commit ${r.commit.slice(0, 7)}`) : ""].filter(Boolean).join(" · "),
          onOpen: (node) => openRepository(r, node),
        })), { empty: known.items.length ? knowTx("찾는 저장소가 없습니다", "Nothing matches") : knowTx("저장소 목록을 아직 받지 못했습니다", "The list has not arrived yet") }));
      };
      input.addEventListener("input", govDebounce(() => { repoQuery[panelId] = input.value; knowUrl(panelId, { q: input.value.trim() || null }); paint(); }, 220));
      const wrap = mkEl("div", { className: "search-wrap" });
      wrap.append(input);
      const tools = mkEl("div", { className: "fp-toolbar" });
      tools.append(wrap, parts.button({ label: knowTx("연결 상태 다시 확인", "Check again"), onClick: knowRetry(panelId) }), parts.button({ label: knowTx("연동 설정 열기", "Open integrations"), href: "/settings/integrations" }));
      const pad = mkEl("div", { className: "fp-card-body" });
      pad.append(tools);
      paint();
      host.replaceChildren(
        parts.figures([
          { label: knowTx(`연결된 ${s.unit[0]}`, `Connected ${s.unit[1]}`), value: known.count, unit: knowTx("개", "") },
          { label: knowTx("커밋까지 읽은 곳", "Read up to a commit"), value: known.items.length ? latest : null, unit: knowTx("개", "") },
          { label: knowTx("읽지 못한 곳", "Could not be read"), value: known.items.length ? known.items.filter((r) => repoState(r).bad).length : null, unit: knowTx("개", ""), alert: known.items.some((r) => repoState(r).bad) },
          { label: knowTx("권한", "Access"), value: knowTx("읽기 전용", "Read only"), note: knowTx("저장소를 바꾸지 않습니다", "Repositories are never changed") },
        ]),
        parts.card({ title: knowTx(`${s.name} ${s.unit[0]}`, `${s.name} ${s.unit[1]}`), count: knowTx(`${known.count}개`, String(known.count)), link: { label: knowTx("지식 관리로 이동", "Go to knowledge"), href: "/governance/knowledge" }, body: [pad, list] }));
      if (panelId === activeGovernancePanelId()) parts.drawer.syncLink();
    }

    /** Not connected: what it would bring, what works today, and the steps. */
    function repositoryGuide(panelId) {
      const parts = window.FdaiParts;
      const s = REPO_SCREENS[panelId];
      const body = mkEl("div", { className: "fp-card-body gk-guide" });
      const steps = mkEl("ol", { className: "gk-steps" });
      s.steps.forEach((step) => steps.append(mkEl("li", null, knowTx(...step))));
      const tools = mkEl("div", { className: "fp-toolbar" });
      tools.append(
        parts.button({ label: knowTx("파일로 문서 올리기", "Add documents as files"), kind: "main", href: "/governance/documents" }),
        parts.button({ label: knowTx("연동 설정 열기", "Open integrations"), href: "/settings/integrations" }),
        parts.button({ label: knowTx("연결 상태 다시 확인", "Check again"), onClick: knowRetry(panelId) }),
        parts.button({ label: knowTx("지식 관리로 이동", "Go to knowledge"), href: "/governance/knowledge" }));
      body.append(
        mkEl("p", null, knowTx(`${s.name}를 연결하면 ${s.brings[0]}을 읽어 AI 채팅의 근거로 씁니다. 읽기만 하고 바꾸지 않습니다.`, `Once ${s.name} is connected, this is read as evidence for the AI chat: ${s.brings[1].toLowerCase()}. It is read only.`)),
        mkEl("p", { className: "gk-note" }, knowTx("이 버전에는 저장소를 연결하는 설정이 아직 없습니다. 지금은 문서 파일을 직접 올려 쓸 수 있습니다.", "This version has no setting to connect a repository yet. For now, add document files yourself.")),
        mkEl("h4", null, knowTx("연결하면 이렇게 진행됩니다", "How connecting will work")), steps, tools);
      const card = parts.card({ title: knowTx(`${s.name} 연결 안 됨`, `${s.name} is not connected`), body });
      card.classList.add("gk-connector");
      return card;
    }

    /* ---- knowledge: sources and everything that can be searched ---- */
    function renderKnowledgeScreen() {
      const parts = window.FdaiParts;
      if (!parts || !document.getElementById("knowFigures")) return;
      const read = docsRead === true;
      const users = DOCS.filter((d) => d.origin === "user");
      const services = Object.keys(REPO_SCREENS).map((id) => ({ id, s: REPO_SCREENS[id], known: repositoryService(id) }));
      const joined = (read && DOCS.length ? 1 : 0) + services.filter((x) => x.known?.connected).length;
      const old = users.filter(docIsOld).length;
      document.getElementById("knowFigures").replaceChildren(...parts.figures([
        { label: knowTx("연결된 원본", "Connected sources"), value: read && knowPayload ? joined : null, unit: knowTx("/ 4곳", "of 4"), note: knowTx("문서, GitHub, GitLab, Azure DevOps", "Documents, GitHub, GitLab, Azure DevOps"), onOpen: () => document.getElementById("knowSources")?.scrollIntoView({ behavior: "smooth", block: "center" }) },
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
          { badge: read && !DOCS.length ? on(false) : on(true), title: knowTx("운영 문서", "Operational documents"), sub: knowTx("기본 운영 규칙과 직접 올린 PDF, Word, PowerPoint, Markdown 문서", "Built-in rules and the PDF, Word, PowerPoint and Markdown files you add"), end: read ? knowUnit(DOCS.length) : "", href: "/governance/documents" },
          ...services.map(({ id, s, known }) => ({ badge: on(known?.connected), title: s.name, sub: knowTx(...s.brings), end: known?.connected ? knowTx(`${known.count}개`, String(known.count)) : "", href: `/governance/${id}` })),
        ]));
      }
      const select = document.getElementById("govKnowledgeSrcFilter");
      const src = select?.value || "all";
      const q = (document.getElementById("govKnowledgeSearch")?.value || "").trim().toLowerCase();
      const all = [...DOCS, ...knowledgeRepositories()];
      const rows = all.filter((x) => (src === "all" || src === (x.service || "문서")) && (!q || (x.find || `${x.name} ${x.branch}`.toLowerCase()).includes(q)));
      paintKnowledgeList({
        prefix: "know", panelId: "knowledge", all, rows, page: knowPage,
        onPage: (p) => { knowPage = p; renderKnowledgeScreen(); },
        onReset: () => { select.value = "all"; document.getElementById("govKnowledgeSearch").value = ""; knowUrl("knowledge", { q: null, k_src: null }); renderKnowledgeScreen(); },
        empty: { title: knowTx("검색할 문서가 없습니다", "Nothing to search yet"), text: knowTx("운영 문서 화면에서 문서를 올리세요.", "Add documents on the operational documents screen.") },
        row: (x) => (x.service ? repositoryRow(x) : documentRow(x, (d) => [
          knowCell("원본", "Source", knowTx("운영 문서", "Operational documents")),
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
    document.getElementById("govKnowledgeSrcFilter")?.addEventListener("change", (e) => {
      knowUrl("knowledge", { k_src: e.target.value === "all" ? null : e.target.value }, { push: true });
      knowPage = 1;
      renderKnowledgeScreen();
    });
    document.addEventListener("DOMContentLoaded", () => {
      renderDocsTable();
      renderKnowledgeScreen();
      Object.keys(REPO_SCREENS).forEach(renderRepositoryScreen);
      ["knowledge", "documents", ...Object.keys(REPO_SCREENS)].forEach((id) => window.FdaiParts.drawer.onLink(id, openGovernanceDocumentLink));
    });
