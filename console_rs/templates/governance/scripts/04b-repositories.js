// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ── 7b. Code repositories: GitHub, GitLab and Azure DevOps on one screen ──
       An owner connects a repository. FDAI reads its Markdown documents, and its code when that is allowed. It makes
       new issues there only when an owner allowed it and a person sends each one, and changes nothing else. */
    const REPO_SCREENS = {
      github: { name: "GitHub", sources: "github_sources", example: "owner/repository" },
      gitlab: { name: "GitLab", sources: "gitlab_sources", example: "group/project" },
      "azure-devops": { name: "Azure DevOps", sources: "azure_devops_sources", example: "organization/project/repository" },
    };
    /* The draft on its way to the document editor. It stays in this browser tab until it is saved or closed. */
    const DOC_DRAFT = "fdai-document-draft";
    const repoProblem = (code) => knowTx(...(REPO_PROBLEMS[code] || ["저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "Not saved. Try again in a moment."]));

    /** The repositories of one service, or null while they are not known. */
    function repositoryService(serviceId) {
      const made = knowPayload?.repositories?.connections;
      if (!knowPayload || made === null) return null;
      const s = REPO_SCREENS[serviceId];
      const src = knowPayload[s.sources] || {};
      const listed = (Array.isArray(src.sources) ? src.sources : Array.isArray(src.items) ? src.items : []).map((r, i) => ({
        id: String(r.source_id || r.repository || `${serviceId}-${i}`), name: String(r.repository || r.source_id || knowTx("이름 없는 저장소", "Unnamed repository")),
        service: serviceId, branch: String(r.branch || ""), commit: String(r.commit_sha || ""), revision: Number(r.revision || 0), digest: String(r.registry_digest || ""), state: String(r.status || "").toLowerCase(),
      }));
      const own = (made || []).filter((r) => r.service === serviceId).map((r) => ({
        id: String(r.id), name: String(r.repository), service: serviceId, own: true, branch: String(r.read_branch || r.branch || ""), folder: String(r.folder || ""), commit: String(r.commit_sha || ""),
        state: r.failure ? "failed" : "", failure: String(r.failure || ""), withToken: r.with_token === true, withCode: r.with_code === true, withIssues: r.with_issues === true, files: Array.isArray(r.files) ? r.files : [], leftOut: Number(r.left_out || 0), readMs: Number(r.read_at_ms || 0), by: String(r.connected_by || ""),
      }));
      const items = [...own, ...listed];
      const count = Math.max(items.length, Number(src.source_count || 0));
      return { items, count, connected: count > 0 || src.connected === true };
    }
    const knowledgeRepositories = () => Object.keys(REPO_SCREENS).flatMap((id) => repositoryService(id)?.items || []);
    const REPO_STATES = {
      failed: ["sec", "읽지 못함", "Could not be read"], error: ["sec", "읽지 못함", "Could not be read"], stale: ["sre", "오래됨", "Out of date"], pending: ["neutral", "읽는 중", "Being read"], claimed: ["neutral", "읽는 중", "Being read"],
    };
    const repoState = (r) => { const s = REPO_STATES[r.state] || ["live", "연결됨", "Connected"]; return { tone: s[0], text: knowTx(s[1], s[2]), bad: s[0] === "sec" }; };
    const repoTime = (ms) => (ms ? window.fdaiTime.exact(ms) : "");

    /** Sends a change. Answers the saved data, or throws the words to show. */
    async function repositoryRequest(path, method, body) {
      const headers = { ...(window.fdaiV1Live?.getAuthHeaders?.() || {}), "Content-Type": "application/json" };
      const res = await fetch(`/api/v1/governance/repositories${path}`, { method, credentials: "same-origin", headers, body: JSON.stringify(body || {}) }).catch(() => null);
      const data = await res?.json().catch(() => null);
      if (!res?.ok || !data?.saved) throw new Error(repoProblem(String(data?.error?.code || data?.error || "")));
      return data.data;
    }
    async function repositoriesChanged(panelId) {
      await probeGovernanceApi(panelId || "repositories", true);
      void loadKnowledgeDocuments();
    }

    function openRepository(r, trigger) {
      const parts = window.FdaiParts;
      const s = REPO_SCREENS[r.service];
      const st = repoState(r);
      const entry = r.service === "azure-devops" ? ["작업 항목", "work items"] : ["이슈", "issues"];
      const said = mkEl("p", { className: "gk-said", role: "status" });
      const act = (path, method, done, body) => async () => {
        said.textContent = "";
        try { await repositoryRequest(path, method, body); await repositoriesChanged(); done(); } catch (err) { said.textContent = err.message; }
      };
      const tools = mkEl("div", { className: "fp-toolbar" });
      const again = () => { const now = knowledgeRepositories().find((x) => x.id === r.id); if (now) openRepository(now, null); };
      const askEnd = () => {
        const yes = parts.button({ label: knowTx("연결 해제하고 문서 빼기", "Disconnect and remove the documents"), kind: "danger", onClick: act(`/${encodeURIComponent(r.id)}`, "DELETE", () => { parts.drawer.close(); window.fdaiToast?.(knowTx("연결을 해제했습니다", "Disconnected")); }) });
        said.textContent = knowTx(`이 저장소에서 가져온 문서 ${r.files.length}건이 AI 채팅의 근거에서 빠집니다. 저장소는 그대로입니다.`, `${r.files.length} documents of this repository are no longer used by the AI chat. The repository itself stays as it is.`);
        tools.replaceChildren(yes, parts.button({ label: knowTx("취소", "Cancel"), onClick: showTools }));
        yes.focus();
      };
      const draftGuide = async () => {
        said.textContent = knowTx("저장소의 파일을 읽고 있습니다. 큰 저장소는 1분쯤 걸립니다.", "Reading the files of the repository. A large one takes about a minute.");
        draft.disabled = true;
        try {
          const made = await repositoryRequest(`/${encodeURIComponent(r.id)}/guide`, "POST", { lang: knowTx("ko", "en") });
          sessionStorage.setItem(DOC_DRAFT, JSON.stringify({ title: made.title, markdown: made.markdown }));
          location.href = selBuildUrl("documents", "", { doc_mode: "new", doc_draft: "1" });
        } catch (err) { said.textContent = err.message; draft.disabled = false; }
      };
      const draft = parts.button({ label: knowTx("안내 문서 초안 만들기", "Draft a guide"), onClick: draftGuide });
      function showTools() {
        said.textContent = "";
        tools.replaceChildren(
          draft,
          parts.button({ label: knowTx("지금 다시 읽기", "Read again now"), onClick: act(`/${encodeURIComponent(r.id)}/read`, "POST", again) }),
          parts.button({ label: r.withCode ? knowTx("코드 읽기 끄기", "Stop reading the code") : knowTx("코드 읽기 켜기", "Let the chat read the code"), onClick: act(`/${encodeURIComponent(r.id)}/code`, "POST", () => { again(); window.fdaiToast?.(r.withCode ? knowTx("코드 읽기를 껐습니다.", "The chat no longer reads the code.") : knowTx("AI 채팅이 이 저장소의 코드를 읽을 수 있습니다.", "The AI chat can read the code of this repository.")); }, { allowed: !r.withCode }) }),
          parts.button({ label: r.withIssues ? knowTx(`${entry[0]} 올리기 끄기`, `Stop posting ${entry[1]}`) : knowTx(`${entry[0]} 올리기 켜기`, `Let people post ${entry[1]}`), onClick: act(`/${encodeURIComponent(r.id)}/issues`, "POST", () => { again(); window.fdaiToast?.(r.withIssues ? knowTx(`${entry[0]} 올리기를 껐습니다.`, `Nobody can post ${entry[1]} from here now.`) : knowTx("AI 채팅 답변 아래의 '외부 서비스에 올리기'에서 이 저장소를 고를 수 있습니다.", "This repository can now be chosen under \"Post to another service\" below an answer of the AI chat.")); }, { allowed: !r.withIssues }) }),
          parts.button({ label: knowTx("연결 해제", "Disconnect"), onClick: askEnd }));
      }
      const box = mkEl("div");
      if (r.own) { showTools(); box.append(tools, said); }
      return parts.drawer.open({
        id: r.id, title: r.name, badge: st, meta: s.name,
        summary: r.failure ? repoProblem(r.failure) : st.bad
          ? knowTx(`${s.name}에서 이 저장소를 불러오지 못했습니다. 새 문서와 변경이 반영되지 않습니다.`, `${s.name} did not let FDAI read this repository. New documents and changes are missing.`)
          : knowTx(`${s.name}에서 ${r.withIssues ? "" : "읽기 전용으로 "}연결한 저장소입니다. ${r.withCode ? "문서와 코드" : "문서"}를 읽기만 하고 바꾸지 않습니다.${r.withIssues ? ` 새 ${entry[0]}만 사람이 확인하고 올립니다.` : ""}`, `A repository connected from ${s.name}${r.withIssues ? "" : ", read only"}. Its documents${r.withCode ? " and code are" : " are"} only read and never changed.${r.withIssues ? ` Only new ${entry[1]} are posted, each one by a person.` : ""}`),
        facts: [
          [knowTx("브랜치", "Branch"), r.branch],
          ...(r.own ? [[knowTx("폴더", "Folder"), r.folder || knowTx("전체", "All")], [knowTx("가져온 문서", "Documents read"), knowUnit(r.files.length)], [knowTx("코드 읽기", "Reading the code"), r.withCode ? knowTx("켜짐. 장애 원인을 물으면 관련 코드, 변경, 파이프라인 실행을 찾습니다", "On. Questions about a fault look up the code, its changes and its pipeline runs") : knowTx("꺼짐", "Off")],
            [knowTx(`${entry[0]} 올리기`, `Posting ${entry[1]}`), r.withIssues ? knowTx("켜짐. 답변을 확인하고 누를 때만 하나씩 올라갑니다", "On. One is posted each time a person checks an answer and presses the button") : knowTx("꺼짐", "Off")]] : []),
          [knowTx("마지막으로 읽은 커밋", "Last commit read"), r.commit.slice(0, 7), knowTx("아직 읽은 커밋이 없습니다", "No commit was read yet")],
          ...(r.own ? [[knowTx("마지막으로 읽은 시각", "Last read"), repoTime(r.readMs)]] : []),
          [knowTx("권한", "Access"), r.withIssues ? knowTx(`읽기, ${entry[0]} 만들기 (저장된 토큰)`, `Read, make ${entry[1]} (saved token)`) : r.withToken ? knowTx("읽기 전용 (저장된 토큰)", "Read only (saved token)") : knowTx("읽기 전용", "Read only")],
          ...(r.own ? [[knowTx("연결한 사람", "Connected by"), r.by]] : []),
        ],
        sections: r.own ? [
          r.files.length ? {
            title: knowTx("가져온 문서", "Documents read"), count: String(r.files.length),
            text: r.leftOut ? knowTx(`${r.leftOut}건은 너무 크거나 40건을 넘어 가져오지 않았습니다. 폴더를 지정하면 필요한 문서만 읽습니다.`, `${r.leftOut} more were left out, because they are too large or over the limit of 40. Choose a folder to read only what you need.`) : "",
            list: r.files.map((f) => ({ name: String(f.title || f.path), sub: String(f.path || ""), onOpen: () => { location.href = selBuildUrl("documents", f.doc_id); } })),
          } : null,
          { title: knowTx("연결 관리", "Manage the connection"), node: box },
        ].filter(Boolean) : [],
        next: st.bad
          ? { text: knowTx("저장소 이름과 읽기 권한을 확인하세요.", "Check the repository's name and access."), links: [{ label: knowTx("읽기 토큰 설정 열기", "Open the read token settings"), href: "/settings/environment" }] }
          : { text: r.own ? knowTx("할 일은 없습니다. 6시간마다 다시 읽습니다.", "Nothing needs to be done. It is read again every 6 hours.") : knowTx("할 일은 없습니다.", "Nothing needs to be done."), links: [{ label: knowTx("지식 관리 보기", "See knowledge"), href: "/governance/knowledge" }] },
        refs: [[knowTx("커밋", "Commit"), r.commit], [knowTx("저장소 ID", "Repository ID"), r.id], [knowTx("읽은 횟수", "Revision"), r.revision || ""], [knowTx("등록 해시", "Registration hash"), r.digest]],
        context: { entity_kind: "repository", service: s.name, repository: r.name, branch: r.branch || undefined },
      }, trigger);
    }

    /* ---- connecting one ---- */
    function openRepositoryForm(serviceId, trigger) {
      const parts = window.FdaiParts;
      const tokens = knowPayload?.repositories?.tokens || {};
      const form = mkEl("form", { className: "gk-form" });
      const field = (label, control, hint) => {
        const box = mkEl("label");
        box.append(mkEl("span", null, label), control);
        if (hint) box.append(hint);
        form.append(box);
        return control;
      };
      const text = (name, max) => mkEl("input", { type: "text", className: "cs-input", name, maxlength: String(max), autocomplete: "off", spellcheck: "false" });
      const service = mkEl("select", { className: "cs-select", name: "service" });
      Object.entries(REPO_SCREENS).forEach(([id, s]) => service.append(mkEl("option", { value: id }, s.name)));
      service.value = REPO_SCREENS[serviceId] ? serviceId : "github";
      field(knowTx("서비스", "Service"), service);
      const repository = field(knowTx("저장소", "Repository"), text("repository", 400), mkEl("small", null, knowTx("이름이나 브라우저 주소를 넣으세요.", "Its name, or the address from the browser.")));
      repository.required = true;
      const folder = field(knowTx("폴더 (선택)", "Folder (optional)"), text("folder", 200), mkEl("small", null, knowTx("비워 두면 저장소 전체에서 Markdown 문서를 최대 40건 읽습니다.", "Leave empty to read up to 40 Markdown documents of the whole repository.")));
      folder.placeholder = "docs/runbooks";
      const branch = field(knowTx("브랜치 (선택)", "Branch (optional)"), text("branch", 200), mkEl("small", null, knowTx("비워 두면 기본 브랜치를 읽습니다.", "Leave empty to read the default branch.")));
      const locked = mkEl("input", { type: "checkbox", name: "with_token" });
      const lock = mkEl("label", { className: "gk-form-check" });
      lock.append(locked, mkEl("span", null, knowTx("비공개 저장소입니다. 저장된 읽기 토큰을 씁니다.", "This is a private repository. Use the saved read token.")));
      const code = mkEl("input", { type: "checkbox", name: "with_code" });
      code.checked = true;
      const codeBox = mkEl("label", { className: "gk-form-check" });
      codeBox.append(code, mkEl("span", null, knowTx("코드도 읽습니다. 장애 원인을 물으면 AI 채팅이 관련 코드와 최근 변경을 찾습니다.", "Read the code too. When you ask for the cause of a fault, the AI chat looks up the code and its latest changes.")));
      const tokenHint = mkEl("p", { className: "gk-note" });
      const said = mkEl("p", { className: "gk-said", role: "alert" });
      const send = mkEl("button", { type: "submit", className: "cs-btn cs-btn-accent", "data-action-surface": "none" }, knowTx("읽어 보고 연결", "Read and connect"));
      const paint = () => {
        repository.placeholder = REPO_SCREENS[service.value].example;
        tokenHint.hidden = !locked.checked;
        const name = REPO_SCREENS[service.value].name;
        tokenHint.replaceChildren(tokens[service.value]
          ? knowTx(`저장된 ${name} 읽기 토큰을 씁니다. 토큰 값은 화면에 나오지 않습니다.`, `The saved ${name} read token is used. Its value is never shown.`)
          : knowTx(`저장된 ${name} 읽기 토큰이 없습니다. `, `No ${name} read token is saved. `));
        if (!tokens[service.value]) tokenHint.append(parts.button({ label: knowTx("실행 환경 설정에서 저장", "Save it in the environment settings"), kind: "quiet", href: "/settings/environment" }));
      };
      service.addEventListener("change", paint);
      locked.addEventListener("change", paint);
      form.append(codeBox, lock, tokenHint, said, send);
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        if (send.disabled || !repository.value.trim()) return;
        said.textContent = "";
        send.disabled = true;
        send.textContent = knowTx("저장소를 읽는 중입니다", "Reading the repository");
        try {
          const saved = await repositoryRequest("", "POST", { service: service.value, repository: repository.value, folder: folder.value, branch: branch.value, with_token: locked.checked, with_code: code.checked });
          await repositoriesChanged();
          const made = knowledgeRepositories().find((x) => x.id === saved.id);
          if (made) openRepository(made, null); else parts.drawer.close();
          window.fdaiToast?.(saved.files.length ? knowTx(`저장소를 연결하고 문서 ${saved.files.length}건을 가져왔습니다.`, `Connected, with ${saved.files.length} documents.`) : knowTx("저장소를 연결했습니다. 문서는 없고 코드만 읽습니다.", "Connected. It has no documents, so only the code is read."));
        } catch (err) {
          said.textContent = err.message;
        } finally {
          send.disabled = false;
          send.textContent = knowTx("읽어 보고 연결", "Read and connect");
        }
      });
      paint();
      parts.drawer.open({
        title: knowTx("저장소 연결", "Connect a repository"),
        summary: knowTx("저장소를 먼저 읽어 보고, 읽히면 연결합니다. 읽기만 하고 저장소는 바꾸지 않으며, 코드 보안 검사도 시작하지 않습니다. 코드에 적힌 비밀번호와 키는 가리고 읽습니다.", "FDAI reads the repository first and connects it when that works. It only reads, never changes the repository, and starts no code security scan. Passwords and keys written in the code are hidden."),
        sections: [{ title: knowTx("연결할 곳", "What to connect"), node: form }],
      }, trigger);
      repository.focus();
    }

    /* ---- the screen ---- */
    let repoQuery = "";
    let repoChosen = "all";
    function chooseRepositoryService(id, opts) {
      repoChosen = REPO_SCREENS[id] ? id : "all";
      if (!opts?.fromUrl) knowUrl("repositories", { repo_service: repoChosen === "all" ? null : repoChosen }, { push: true });
      renderRepositoryScreen();
    }

    function renderRepositoryScreen() {
      const parts = window.FdaiParts;
      const host = document.querySelector('.panel-view[data-panel-id="repositories"] [data-repo-screen]');
      if (!parts || !host) return;
      const retry = knowRetry("repositories");
      const known = Object.fromEntries(Object.keys(REPO_SCREENS).map((id) => [id, repositoryService(id)]));
      if (Object.values(known).some((x) => !x)) return host.replaceChildren(parts.card({ title: knowTx("저장소", "Repositories"), body: [knowPayload === null ? parts.loading(3) : parts.failure(null, retry)] }));
      const all = knowledgeRepositories();
      const total = Object.values(known).reduce((sum, x) => sum + x.count, 0);
      const bad = all.filter((r) => repoState(r).bad).length;
      const connect = (kind) => parts.button({ label: knowTx("저장소 연결", "Connect a repository"), kind, onClick: (e) => openRepositoryForm(repoChosen, e.currentTarget) });
      const figures = parts.figures([
        { label: knowTx("연결된 저장소", "Connected repositories"), value: total, unit: knowTx("개", ""), note: all.length ? knowTx(`커밋까지 읽은 곳 ${all.filter((r) => r.commit).length}개`, `${all.filter((r) => r.commit).length} read up to a commit`) : "" },
        { label: knowTx("가져온 문서", "Documents read"), value: all.reduce((sum, r) => sum + (r.files?.length || 0), 0), unit: knowTx("건", ""), note: knowTx("AI 채팅이 근거로 찾아 씁니다", "The AI chat uses them as evidence") },
        { label: knowTx("읽지 못한 곳", "Could not be read"), value: total && !all.length ? null : bad, unit: knowTx("개", ""), alert: bad > 0 },
        all.some((r) => r.withIssues)
          ? { label: knowTx("권한", "Access"), value: knowTx("읽기, 이슈", "Read, issues"), note: knowTx("코드와 문서는 바꾸지 않습니다", "Code and documents are never changed") }
          : { label: knowTx("권한", "Access"), value: knowTx("읽기 전용", "Read only"), note: knowTx("저장소를 바꾸지 않습니다", "Repositories are never changed") },
      ]);
      const link = { label: knowTx("지식 관리로 이동", "Go to knowledge"), href: "/governance/knowledge" };
      if (!total) {
        const body = mkEl("div", { className: "fp-card-body gk-guide" });
        const steps = mkEl("ol", { className: "gk-steps" });
        [["저장소 이름을 넣습니다. 비공개 저장소는 읽기 토큰을 먼저 저장합니다.", "Enter the repository. For a private one, save a read token first."], ["FDAI가 읽어 보고, 읽히면 연결합니다.", "FDAI reads it, and connects it when that works."], ["6시간마다 다시 읽어 바뀐 문서만 고칩니다.", "It is read again every 6 hours, and only changed documents are updated."]].forEach((step) => steps.append(mkEl("li", null, knowTx(...step))));
        const tools = mkEl("div", { className: "fp-toolbar" });
        tools.append(connect("main"), parts.button({ label: knowTx("파일로 문서 올리기", "Add documents as files"), href: "/governance/documents" }), parts.button({ label: knowTx("연결 상태 다시 확인", "Check again"), onClick: retry }), parts.button({ label: knowTx("연동 설정 열기", "Open integrations"), href: "/settings/integrations" }));
        body.append(mkEl("p", null, knowTx("GitHub, GitLab, Azure DevOps 저장소의 운영 절차 문서를 읽어 AI 채팅의 근거로 씁니다. 읽기만 하고 바꾸지 않습니다.", "FDAI reads the runbooks of GitHub, GitLab and Azure DevOps repositories as evidence for the AI chat. It never changes them.")), steps, tools);
        return host.replaceChildren(figures, parts.card({ title: knowTx("연결된 저장소가 없습니다", "No repository is connected"), link, body }));
      }
      const input = mkEl("input", { type: "search", className: "cs-input", maxlength: "200", autocomplete: "off", spellcheck: "false", placeholder: knowTx("이름 검색", "Search by name"), "aria-label": knowTx("저장소 검색", "Search repositories"), "data-repo-search": "" });
      input.value = repoQuery;
      const list = mkEl("div");
      const paint = () => {
        const q = repoQuery.trim().toLowerCase();
        const rows = all.filter((r) => (repoChosen === "all" || r.service === repoChosen) && (!q || `${r.name} ${r.branch} ${r.folder || ""}`.toLowerCase().includes(q)));
        const unlisted = repoChosen !== "all" && known[repoChosen].connected && !known[repoChosen].items.length;
        list.replaceChildren(parts.list(rows.map((r) => ({
          badge: parts.badge(repoState(r).text, repoState(r).tone), title: r.name,
          sub: [REPO_SCREENS[r.service].name, r.branch, r.commit ? knowTx(`커밋 ${r.commit.slice(0, 7)}`, `commit ${r.commit.slice(0, 7)}`) : "", r.own ? knowTx(`문서 ${r.files.length}건`, `${r.files.length} documents`) : ""].filter(Boolean).join(" · "),
          onOpen: (node) => openRepository(r, node),
        })), { empty: unlisted ? knowTx("저장소 목록을 아직 받지 못했습니다", "The list has not arrived yet") : q ? knowTx("찾는 저장소가 없습니다", "Nothing matches") : knowTx("이 서비스에 연결된 저장소가 없습니다", "No repository of this service is connected") }));
      };
      input.addEventListener("input", govDebounce(() => { repoQuery = input.value; knowUrl("repositories", { q: input.value.trim() || null }); paint(); }, 220));
      const wrap = mkEl("div", { className: "search-wrap" });
      wrap.append(input);
      const tools = mkEl("div", { className: "fp-toolbar" });
      tools.append(wrap, connect("main"), parts.button({ label: knowTx("연결 상태 다시 확인", "Check again"), onClick: retry }), parts.button({ label: knowTx("연동 설정 열기", "Open integrations"), href: "/settings/integrations" }));
      const chips = mkEl("div", { className: "fp-chips", role: "group", "aria-label": knowTx("저장소 서비스", "Repository service") });
      [["all", knowTx("전체", "All"), total], ...Object.entries(REPO_SCREENS).map(([id, s]) => [id, s.name, known[id].count])].forEach(([id, name, count]) => {
        const chip = mkEl("button", { type: "button", className: `fp-chip${id === repoChosen ? " is-active" : ""}`, "aria-pressed": String(id === repoChosen), "data-repo-service": id }, count ? name : knowTx(`${name} · 연결 안 됨`, `${name} · not connected`));
        if (count) chip.append(mkEl("span", null, knowCount(count)));
        chip.addEventListener("click", () => chooseRepositoryService(id));
        chips.append(chip);
      });
      const pad = mkEl("div", { className: "fp-card-body" });
      pad.append(tools, chips);
      paint();
      const typing = document.activeElement?.matches?.("[data-repo-search]");
      const at = typing ? document.activeElement.selectionStart : 0;
      host.replaceChildren(figures, parts.card({ title: knowTx("저장소", "Repositories"), count: knowTx(`${total}개`, String(total)), link, body: [pad, list] }));
      if (typing) { input.focus(); input.setSelectionRange(at, at); }
      if (activeGovernancePanelId() === "repositories") parts.drawer.syncLink();
    }
