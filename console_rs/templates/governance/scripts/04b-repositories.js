// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ── 7b. Code repositories: GitHub, GitLab and Azure DevOps on one screen ──
       An owner connects a repository. FDAI reads its Markdown documents and never changes it. */
    const REPO_SCREENS = {
      github: { name: "GitHub", sources: "github_sources", example: "owner/repository" },
      gitlab: { name: "GitLab", sources: "gitlab_sources", example: "group/project" },
      "azure-devops": { name: "Azure DevOps", sources: "azure_devops_sources", example: "organization/project/repository" },
    };
    const REPO_PROBLEMS = {
      repository_name_invalid: ["저장소 이름이 맞지 않습니다. 예시와 같은 형식이나 브라우저 주소를 넣으세요.", "The repository name is not valid. Use the form of the example or the address from the browser."],
      repository_branch_invalid: ["브랜치 이름이 맞지 않습니다.", "The branch name is not valid."],
      repository_folder_invalid: ["폴더 이름이 맞지 않습니다.", "The folder name is not valid."],
      repository_token_missing: ["이 서비스의 읽기 토큰이 저장되어 있지 않습니다. 실행 환경 설정에서 먼저 저장하세요.", "No read token is saved for this service. Save it in the environment settings first."],
      repository_token_invalid: ["저장된 읽기 토큰을 쓸 수 없습니다. 다시 저장하세요.", "The saved read token cannot be used. Save it again."],
      repository_not_found: ["저장소를 찾지 못했습니다. 이름을 확인하세요. 비공개 저장소라면 읽기 토큰이 필요합니다.", "The repository was not found. Check its name. A private repository needs a read token."],
      repository_no_access: ["저장소를 읽을 권한이 없습니다. 읽기 토큰의 권한과 만료일을 확인하세요.", "FDAI may not read this repository. Check the rights and the end date of the read token."],
      repository_moved: ["저장소가 다른 주소로 옮겨졌습니다. 새 이름으로 다시 연결하세요.", "The repository has moved. Connect it again with its new name."],
      repository_limit_reached: ["서비스의 조회 한도에 닿았습니다. 잠시 뒤 다시 읽습니다. 읽기 토큰을 쓰면 한도가 늘어납니다.", "The service's request limit was reached. FDAI tries again later. A read token raises the limit."],
      repository_unreachable: ["저장소 서비스에 연결하지 못했습니다. 콘솔에서 나가는 네트워크가 막혀 있는지 확인하세요.", "The repository service did not answer. Check that the console's outbound network is open."],
      repository_branch_unknown: ["브랜치를 찾지 못했습니다.", "The branch was not found."],
      repository_empty: ["저장소가 비어 있습니다.", "The repository is empty."],
      repository_no_documents: ["읽을 Markdown 문서가 없습니다. 폴더를 확인하세요.", "There is no Markdown document to read. Check the folder."],
      repository_too_large: ["파일이 너무 많아 목록을 다 읽지 못했습니다. 더 작은 저장소를 연결하세요.", "There are too many files to list. Connect a smaller repository."],
      repository_too_slow: ["읽는 데 너무 오래 걸려 멈췄습니다. 폴더를 지정해 다시 시도하세요.", "Reading took too long and was stopped. Choose a folder and try again."],
      repository_answer_unreadable: ["저장소 서비스의 답을 읽지 못했습니다.", "The answer of the repository service could not be read."],
      repository_already_connected: ["이미 연결된 저장소입니다.", "This repository is already connected."],
      repository_connection_limit: ["저장소는 12개까지 연결할 수 있습니다.", "Up to 12 repositories can be connected."],
      repository_document_limit: ["보관할 수 있는 문서 256건을 넘어 연결하지 않았습니다.", "Not connected, because more than 256 documents would be stored."],
      repository_connection_unknown: ["이미 연결이 해제된 저장소입니다.", "This repository is no longer connected."],
      owner_role_required: ["저장소 연결은 소유자만 바꿀 수 있습니다.", "Only an owner can change repository connections."],
      insufficient_operator_role: ["저장소 연결은 소유자만 바꿀 수 있습니다.", "Only an owner can change repository connections."],
      operator_authentication_required: ["로그인이 만료되었습니다. 다시 로그인하세요.", "Your sign-in has ended. Sign in again."],
      console_may_not_write: ["이 콘솔은 읽기 전용이라 저장할 수 없습니다.", "This console is read only, so nothing was saved."],
    };
    const repoProblem = (code) => knowTx(...(REPO_PROBLEMS[code] || ["저장하지 못했습니다. 잠시 뒤 다시 시도하세요.", "Not saved. Try again in a moment."]));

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
        state: r.failure ? "failed" : "", failure: String(r.failure || ""), withToken: r.with_token === true, files: Array.isArray(r.files) ? r.files : [], leftOut: Number(r.left_out || 0), readMs: Number(r.read_at_ms || 0), by: String(r.connected_by || ""),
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
    const repoTime = (ms) => (ms ? new Date(ms).toLocaleString(docIsEn() ? "en-US" : "ko-KR") : "");

    /** Sends a change. Answers the saved data, or throws the words to show. */
    async function repositoryRequest(path, method, body) {
      const headers = { ...(window.fdaiV1Live?.getAuthHeaders?.() || {}), "Content-Type": "application/json" };
      const res = await fetch(`/api/v1/governance/repositories${path}`, { method, credentials: "same-origin", headers, body: JSON.stringify(body || {}) }).catch(() => null);
      const data = await res?.json().catch(() => null);
      if (!res?.ok || !data?.saved) throw new Error(repoProblem(String(data?.error?.code || data?.error || "")));
      return data.data;
    }
    async function repositoriesChanged() {
      await probeGovernanceApi("repositories", true);
      void loadKnowledgeDocuments();
    }

    function openRepository(r, trigger) {
      const parts = window.FdaiParts;
      const s = REPO_SCREENS[r.service];
      const st = repoState(r);
      const said = mkEl("p", { className: "gk-said", role: "status" });
      const act = (path, method, done) => async () => {
        said.textContent = "";
        try { await repositoryRequest(path, method); await repositoriesChanged(); done(); } catch (err) { said.textContent = err.message; }
      };
      const tools = mkEl("div", { className: "fp-toolbar" });
      const askEnd = () => {
        const yes = parts.button({ label: knowTx("연결 해제하고 문서 빼기", "Disconnect and remove the documents"), kind: "danger", onClick: act(`/${encodeURIComponent(r.id)}`, "DELETE", () => { parts.drawer.close(); window.fdaiToast?.(knowTx("연결을 해제했습니다", "Disconnected")); }) });
        said.textContent = knowTx(`이 저장소에서 가져온 문서 ${r.files.length}건이 AI 채팅의 근거에서 빠집니다. 저장소는 그대로입니다.`, `${r.files.length} documents of this repository are no longer used by the AI chat. The repository itself stays as it is.`);
        tools.replaceChildren(yes, parts.button({ label: knowTx("취소", "Cancel"), onClick: showTools }));
        yes.focus();
      };
      function showTools() {
        said.textContent = "";
        tools.replaceChildren(
          parts.button({ label: knowTx("지금 다시 읽기", "Read again now"), onClick: act(`/${encodeURIComponent(r.id)}/read`, "POST", () => { const now = knowledgeRepositories().find((x) => x.id === r.id); if (now) openRepository(now, null); }) }),
          parts.button({ label: knowTx("연결 해제", "Disconnect"), onClick: askEnd }));
      }
      const box = mkEl("div");
      if (r.own) { showTools(); box.append(tools, said); }
      return parts.drawer.open({
        id: r.id, title: r.name, badge: st, meta: s.name,
        summary: r.failure ? repoProblem(r.failure) : st.bad
          ? knowTx(`${s.name}에서 이 저장소를 읽지 못했습니다. 새 문서와 변경이 반영되지 않습니다.`, `${s.name} did not let FDAI read this repository. New documents and changes are missing.`)
          : knowTx(`${s.name}에서 읽기 전용으로 연결한 저장소입니다. 문서를 근거로만 쓰고 바꾸지 않습니다.`, `A repository connected from ${s.name}, read only. Its documents are used as evidence and never changed.`),
        facts: [
          [knowTx("브랜치", "Branch"), r.branch],
          ...(r.own ? [[knowTx("폴더", "Folder"), r.folder || knowTx("전체", "All")], [knowTx("가져온 문서", "Documents read"), knowUnit(r.files.length)]] : []),
          [knowTx("마지막으로 읽은 커밋", "Last commit read"), r.commit.slice(0, 7), knowTx("아직 읽은 커밋이 없습니다", "No commit was read yet")],
          ...(r.own ? [[knowTx("마지막으로 읽은 시각", "Last read"), repoTime(r.readMs)]] : []),
          [knowTx("권한", "Access"), r.withToken ? knowTx("읽기 전용 (저장된 토큰)", "Read only (saved token)") : knowTx("읽기 전용", "Read only")],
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
      form.append(lock, tokenHint, said, send);
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        if (send.disabled || !repository.value.trim()) return;
        said.textContent = "";
        send.disabled = true;
        send.textContent = knowTx("저장소를 읽는 중입니다", "Reading the repository");
        try {
          const saved = await repositoryRequest("", "POST", { service: service.value, repository: repository.value, folder: folder.value, branch: branch.value, with_token: locked.checked });
          await repositoriesChanged();
          const made = knowledgeRepositories().find((x) => x.id === saved.id);
          if (made) openRepository(made, null); else parts.drawer.close();
          window.fdaiToast?.(knowTx(`저장소를 연결하고 문서 ${saved.files.length}건을 가져왔습니다`, `Connected, with ${saved.files.length} documents`));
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
        summary: knowTx("저장소를 먼저 읽어 보고, 읽히면 연결합니다. 문서만 읽고 저장소는 바꾸지 않으며, 코드 보안 검사도 시작하지 않습니다.", "FDAI reads the repository first and connects it when that works. It only reads documents, never changes the repository, and starts no code security scan."),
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
        { label: knowTx("권한", "Access"), value: knowTx("읽기 전용", "Read only"), note: knowTx("저장소를 바꾸지 않습니다", "Repositories are never changed") },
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
