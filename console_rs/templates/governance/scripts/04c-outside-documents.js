// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ── 7c. Documents of other places: web pages, Notion, Confluence and SharePoint ──
       An owner connects a place on the knowledge screen. FDAI reads its documents a few times a day and never
       changes them there. SharePoint is read with the identity of the Console, the others with a saved sign-in. */
    const OUTSIDE = {
      web: { name: () => knowTx("웹 페이지", "Web page"), sub: () => knowTx("로그인 없이 열리는 사내 위키나 공개 안내 페이지", "A company wiki or a public guide that opens without a sign-in") },
      notion: { name: () => "Notion", sub: () => knowTx("FDAI와 공유한 페이지", "Pages that were shared with FDAI") },
      confluence: { name: () => "Confluence", sub: () => knowTx("한 스페이스의 페이지", "The pages of one space") },
      sharepoint: { name: () => "SharePoint", sub: () => knowTx("사이트의 Word, PowerPoint, PDF, Markdown 파일", "The Word, PowerPoint, PDF and Markdown files of a site") },
    };
    const OUTSIDE_PROBLEMS = {
      source_address_invalid: ["주소를 읽을 수 없습니다. https://로 시작하는 주소를 브라우저에서 그대로 복사하세요.", "The address cannot be used. Copy it from the browser. It starts with https://."],
      source_address_has_key: ["이 주소에는 문서를 여는 열쇠로 보이는 값이 들어 있어 연결하지 않았습니다. 물음표(?) 뒤를 뺀 주소로 열리는지 확인하거나 문서를 파일로 올리세요.", "This address holds something that looks like a key to the document, so it was not connected. Check that it opens without the part after the question mark, or add the document as a file."],
      source_space_invalid: ["Confluence 스페이스 주소가 아닙니다. 예: https://example.atlassian.net/wiki/spaces/OPS", "This is no address of a Confluence space. Example: https://example.atlassian.net/wiki/spaces/OPS"],
      source_site_invalid: ["SharePoint 사이트 주소가 아닙니다. 예: https://example.sharepoint.com/sites/Ops", "This is no address of a SharePoint site. Example: https://example.sharepoint.com/sites/Ops"],
      source_folder_invalid: ["폴더 이름이 맞지 않습니다.", "The folder name is not valid."],
      source_sign_in_invalid: ["로그인 정보를 빈칸 없이 모두 넣으세요.", "Enter all of the sign-in, without spaces."],
      source_sign_in_missing: ["이 주소에 쓸 로그인 정보가 없습니다. 위 안내에 따라 넣으세요.", "There is no sign-in for this address. Enter one as described above."],
      source_sign_in_refused: ["로그인 정보를 받아들이지 않습니다. 만료되지 않았는지 확인하고 다시 넣으세요.", "The sign-in was refused. Check that it has not expired, and enter it again."],
      source_sign_in_locked: ["로그인 정보를 설치할 때 정해 두어서 여기서 바꿀 수 없습니다.", "The sign-in was set by the installation and cannot be changed here."],
      source_azure_sign_in_failed: ["FDAI가 Azure에 로그인하지 못했습니다. 시스템 상태에서 Azure 연결을 확인하세요.", "FDAI could not sign in to Azure. Check the connection to Azure in the system health."],
      source_no_access: ["읽을 권한이 없습니다.", "FDAI has no right to read it."],
      source_not_found: ["이 주소에 문서가 없습니다. 주소를 확인하세요.", "There is no document at this address. Check it."],
      source_moved: ["다른 곳으로 옮겨진 주소입니다. 옮겨진 주소를 넣으세요.", "The address leads to another place. Enter that address."],
      source_needs_sign_in: ["로그인해야 열리는 페이지입니다. 로그인 없이 열리는 페이지만 등록할 수 있습니다.", "This page needs a sign-in. Only a page that opens without one can be added."],
      source_empty: ["읽을 글이 없습니다. 화면을 스크립트로 그리는 페이지는 읽지 못합니다.", "There is no text to read. A page that a script draws cannot be read."],
      source_nothing_shared: ["FDAI와 공유한 Notion 페이지가 없습니다. Notion 페이지의 ••• 메뉴 > 연결에서 만든 통합을 추가하세요.", "No Notion page is shared with FDAI. Add the integration under ••• > Connections on a Notion page."],
      source_space_unknown: ["스페이스를 찾지 못했습니다. 이 계정으로 그 스페이스가 열리는지 확인하세요.", "The space was not found. Check that this account can open it."],
      source_folder_unknown: ["폴더를 찾지 못했습니다. 문서 라이브러리 안의 폴더 이름을 넣으세요.", "The folder was not found. Enter a folder inside the document library."],
      source_unreachable: ["연결하지 못했습니다. 콘솔에서 나가는 네트워크가 막혀 있는지 확인하세요.", "It did not answer. Check that the console's outbound network is open."],
      source_busy: ["조회 한도에 닿았습니다. FDAI가 나중에 다시 읽습니다.", "The request limit was reached. FDAI reads it again later."],
      source_too_large: ["문서가 너무 큽니다.", "The document is too large."],
      source_too_slow: ["읽는 데 너무 오래 걸려 멈췄습니다. 더 작은 범위를 연결하세요.", "Reading took too long and was stopped. Connect a smaller part."],
      source_unreadable: ["받은 답을 읽지 못했습니다. 글이 있는 페이지나 문서 주소인지 확인하세요.", "The answer could not be read. Check that the address shows a page or a document with text."],
      source_limit: ["12곳까지 연결할 수 있습니다.", "Up to 12 places can be connected."],
      source_document_limit: ["보관할 수 있는 문서 256건을 넘었습니다. 쓰지 않는 문서를 지우거나 더 작은 범위를 연결하세요.", "More than 256 documents would be stored. Delete documents that you do not use, or connect a smaller part."],
      source_unknown: ["이미 연결이 해제되었습니다.", "It is no longer connected."],
      owner_role_required: ["소유자만 바꿀 수 있습니다.", "Only an owner can change this."],
      insufficient_operator_role: ["소유자만 바꿀 수 있습니다.", "Only an owner can change this."],
      operator_authentication_required: ["로그인이 만료되었습니다. 다시 로그인하세요.", "Your sign-in has ended. Sign in again."],
      console_may_not_write: ["이 콘솔은 읽기 전용이라 저장할 수 없습니다.", "This console is read only, so nothing was saved."],
    };
    const outsideProblem = (code) => knowTx(...(OUTSIDE_PROBLEMS[code] || ["저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "Not saved. Try again in a moment."]));
    const isOutsideDoc = (d) => String(d.id).startsWith("src-");

    /** The connected places, or null while they are not known. */
    function outsideSources() {
      if (!knowPayload) return null;
      const listed = knowPayload.document_sources?.sources;
      if (listed === null) return null;
      return (listed || []).filter((s) => OUTSIDE[s.kind]).map((s) => ({
        id: String(s.id), kind: s.kind, name: String(s.name || s.address), address: String(s.address || ""), folder: String(s.folder || ""), below: s.below === true,
        documents: Array.isArray(s.documents) ? s.documents : [], leftOut: Number(s.left_out || 0), more: s.more === true, readMs: Number(s.read_at_ms || 0), failure: String(s.failure || ""), by: String(s.connected_by || ""),
      }));
    }
    const outsideOf = (d) => (isOutsideDoc(d) ? (outsideSources() || []).find((s) => s.documents.some((x) => x.doc_id === d.id)) : null);
    /** Where the original of a document opens. The file name holds it too, but may be cut off. */
    function outsideLink(d) {
      const known = outsideOf(d)?.documents.find((x) => x.doc_id === d.id)?.link || (d.originalFilename.length < 200 ? d.originalFilename : "");
      return /^https:\/\//.test(known) ? known : "";
    }
    const outsideState = (s) => (s.failure === "source_no_access" ? { tone: "sre", text: knowTx("권한 부족", "Permission missing") } : s.failure ? { tone: "sec", text: knowTx("읽지 못함", "Could not be read") } : { tone: "live", text: knowTx("연결됨", "Connected") });

    /** Sends a change. Answers the saved data, or throws the words to show. */
    async function outsideRequest(path, method, body) {
      const headers = { ...(window.fdaiV1Live?.getAuthHeaders?.() || {}), "Content-Type": "application/json" };
      const res = await fetch(`/api/v1/governance/document-sources${path}`, { method, credentials: "same-origin", headers, body: JSON.stringify(body || {}) }).catch(() => null);
      const data = await res?.json().catch(() => null);
      if (!res?.ok || !data?.saved) {
        const code = String(data?.error?.code || data?.error || "");
        throw Object.assign(new Error(outsideProblem(code)), { code, identity: String(data?.identity || "") });
      }
      return data.data;
    }

    /** How an administrator lets the identity of the Console read one site. Nothing else becomes readable. */
    function sharePointRight(address, identity) {
      const site = String(address).match(/^https:\/\/([a-z0-9-]+\.sharepoint\.com)(\/(?:sites|teams)\/[A-Za-z0-9._%-]+)/i);
      if (!site || !/^[0-9a-f-]{36}$/i.test(identity || "")) return null;
      const text = [
        "Connect-MgGraph -Scopes 'Application.Read.All','AppRoleAssignment.ReadWrite.All','Sites.FullControl.All'",
        `$fdai = Get-MgServicePrincipal -ServicePrincipalId '${identity}'`,
        "$graph = Get-MgServicePrincipal -Filter \"displayName eq 'Microsoft Graph'\" | Where-Object { $_.AppRoles.Value -contains 'Sites.Selected' }",
        "$role = $graph.AppRoles | Where-Object { $_.Value -eq 'Sites.Selected' -and $_.AllowedMemberTypes -contains 'Application' }",
        "New-MgServicePrincipalAppRoleAssignment -ServicePrincipalId $fdai.Id -PrincipalId $fdai.Id -ResourceId $graph.Id -AppRoleId $role.Id",
        `$site = Invoke-MgGraphRequest -Method GET -Uri 'https://graph.microsoft.com/v1.0/sites/${site[1]}:${site[2]}'`,
        "$read = @{ roles = @('read'); grantedToIdentities = @(@{ application = @{ id = $fdai.AppId; displayName = $fdai.DisplayName } }) } | ConvertTo-Json -Depth 5",
        "Invoke-MgGraphRequest -Method POST -Uri \"https://graph.microsoft.com/v1.0/sites/$($site.id)/permissions\" -Body $read",
      ].join("\n");
      const box = mkEl("div", { className: "gk-note" });
      box.append(
        mkEl("p", null, knowTx("Microsoft 365 관리자가 PowerShell에서 한 번 실행하면 FDAI가 이 사이트만 읽을 수 있습니다. 다른 사이트와 파일 수정은 허용하지 않습니다. 권한이 반영되기까지 몇 시간 걸릴 수 있습니다.", "A Microsoft 365 administrator runs this once in PowerShell. FDAI can then read this site only. Other sites and changes of files stay closed. It can take some hours until the right works.")),
        mkEl("pre", { className: "fp-copy-text" }, text)); // the shell adds the button to copy it
      return box;
    }

    function openOutsideSource(s, trigger, identity) {
      const parts = window.FdaiParts;
      const kind = OUTSIDE[s.kind].name();
      const st = outsideState(s);
      const said = mkEl("p", { className: "gk-said", role: "status" });
      const tools = mkEl("div", { className: "fp-toolbar" });
      const renew = (who) => { const now = (outsideSources() || []).find((x) => x.id === s.id); if (now) openOutsideSource(now, null, who); };
      const act = (path, method, done) => async (e) => {
        const button = e?.currentTarget;
        said.textContent = "";
        if (button) button.disabled = true;
        try { const saved = await outsideRequest(path, method); await repositoriesChanged("knowledge"); done(saved); } catch (err) { said.textContent = err.message; if (button) button.disabled = false; }
      };
      const askEnd = () => {
        const yes = parts.button({ label: knowTx("연결 해제하고 문서 빼기", "Disconnect and remove the documents"), kind: "danger", onClick: act(`/${encodeURIComponent(s.id)}`, "DELETE", () => { parts.drawer.close(); window.fdaiToast?.(knowTx("연결을 해제했습니다.", "Disconnected.")); }) });
        said.textContent = knowTx(`여기서 가져온 문서 ${s.documents.length}건이 AI 채팅의 근거에서 빠집니다. 원본은 그대로입니다.`, `The AI chat no longer uses what came from here (${s.documents.length}). The originals stay as they are.`);
        tools.replaceChildren(yes, parts.button({ label: knowTx("취소", "Cancel"), onClick: showTools }));
        yes.focus();
      };
      function showTools() {
        said.textContent = "";
        tools.replaceChildren(
          parts.button({ label: knowTx("지금 다시 읽기", "Read again now"), onClick: act(`/${encodeURIComponent(s.id)}/read`, "POST", (saved) => renew(saved.identity)) }),
          ...(s.kind === "notion" || s.kind === "confluence" ? [parts.button({ label: knowTx("로그인 정보 바꾸기", "Change the sign-in"), onClick: () => openOutsideForm(s.kind, null, s) })] : []),
          parts.button({ label: knowTx("연결 해제", "Disconnect"), onClick: askEnd }));
      }
      showTools();
      const box = mkEl("div");
      box.append(tools, said);
      const right = s.failure === "source_no_access" && s.kind === "sharepoint" ? sharePointRight(s.address, identity) : null;
      const left = s.leftOut || s.more ? knowTx(
        `${s.leftOut ? `${s.leftOut}건은 너무 크거나 읽을 글이 없어 가져오지 않았습니다. ` : ""}${s.more ? "한 곳에서 40건까지 가져옵니다. 더 작은 범위를 여러 곳으로 나눠 연결하세요." : ""}`,
        `${s.leftOut ? `${s.leftOut} more were left out, because they are too large or have no text. ` : ""}${s.more ? "One place brings up to 40 documents. Connect smaller parts as several places." : ""}`).trim() : "";
      return parts.drawer.open({
        id: s.id, title: s.name, badge: st, meta: kind,
        summary: s.failure
          ? `${outsideProblem(s.failure)} ${s.documents.length ? knowTx(`전에 읽은 문서 ${s.documents.length}건은 그대로 씁니다.`, `What was read before stays in use (${s.documents.length}).`) : ""}`.trim()
          : knowTx(`${kind}에서 읽기 전용으로 연결했습니다. AI 채팅이 답할 때 이 문서를 찾아 쓰고, 원문 링크를 함께 보여 줍니다.`, `Connected from ${kind}, read only. The AI chat looks these documents up and shows a link to the original.`),
        facts: [
          [knowTx("가져온 문서", "Documents read"), knowUnit(s.documents.length)],
          [knowTx("마지막으로 읽은 시각", "Last read"), repoTime(s.readMs)],
          ...(s.kind === "sharepoint" ? [[knowTx("폴더", "Folder"), s.folder || knowTx("전체", "All")]] : []),
          ...(s.kind === "web" ? [[knowTx("범위", "Scope"), s.below ? knowTx("이 페이지와 그 아래 페이지", "This page and the pages below it") : knowTx("이 페이지만", "This page only")]] : []),
          [knowTx("로그인", "Sign-in"), { web: knowTx("필요 없음", "Not needed"), sharepoint: knowTx("FDAI 콘솔의 Azure ID", "The Azure identity of the FDAI Console") }[s.kind] || knowTx("저장된 로그인 정보", "Saved sign-in")],
          [knowTx("연결한 사람", "Connected by"), s.by],
        ],
        sections: [
          right ? { title: knowTx("권한 주기", "Give the right"), node: right } : null,
          s.documents.length ? {
            title: knowTx("가져온 문서", "Documents read"), count: String(s.documents.length), text: left,
            list: s.documents.map((d) => ({ name: String(d.title || d.link), onOpen: () => { location.href = selBuildUrl("documents", d.doc_id); } })),
          } : null,
          { title: knowTx("연결 관리", "Manage the connection"), node: box },
        ].filter(Boolean),
        next: {
          text: s.failure === "source_no_access" && s.kind === "sharepoint" && !right ? knowTx("'지금 다시 읽기'를 누르면 권한을 주는 명령이 나옵니다.", "Press \"Read again now\" to see the commands that give the right.")
            : s.failure ? knowTx("원인을 해결한 뒤 '지금 다시 읽기'를 누르세요. 그대로 두어도 6시간마다 다시 읽습니다.", "Solve it and press \"Read again now\". It is also read again every 6 hours by itself.")
              : knowTx("할 일은 없습니다. 6시간마다 다시 읽습니다.", "Nothing needs to be done. It is read again every 6 hours."),
          links: [{ label: knowTx("원본 열기", "Open the original"), href: s.address, side: true }],
        },
        refs: [[knowTx("주소", "Address"), s.address], [knowTx("연결 ID", "Connection ID"), s.id]],
        context: { entity_kind: "document_source", service: kind },
      }, trigger);
    }

    /* ---- connecting one ---- */
    const OUTSIDE_STEPS = {
      notion: [
        ["Notion의 설정 > 통합에서 내부 통합을 만들고, 권한은 '콘텐츠 읽기'만 남기세요.", "In the settings of Notion, create an internal integration under Integrations, and leave only the right to read content."],
        ["읽게 할 페이지에서 ••• > 연결을 누르고 만든 통합을 추가하세요. 그 아래 페이지도 함께 읽습니다.", "On a page that FDAI may read, open ••• > Connections and add the integration. The pages below it are read too."],
        ["통합 화면의 토큰을 복사해 아래에 넣으세요.", "Copy the token of the integration and enter it below."],
      ],
      confluence: [
        ["스페이스를 읽을 수 있는 계정으로 Atlassian 계정 관리 > 보안 > API 토큰을 여세요.", "With an account that can read the space, open the Atlassian account settings > Security > API tokens."],
        ["'API 토큰 만들기'로 토큰을 만드세요. 범위를 고르는 토큰은 쓸 수 없습니다.", "Create a token with \"Create API token\". A token with scopes cannot be used."],
        ["그 계정의 메일 주소와 토큰을 아래에 넣으세요.", "Enter the mail address of that account and the token below."],
      ],
    };

    function openOutsideForm(kindId, trigger, known) {
      const parts = window.FdaiParts;
      const saved = knowPayload?.document_sources?.saved || {};
      const form = mkEl("form", { className: "gk-form" });
      const field = (label, control, hint) => {
        const box = mkEl("label");
        box.append(mkEl("span", null, label), control);
        if (hint) box.append(mkEl("small", null, hint));
        form.append(box);
        return control;
      };
      const input = (name, max, type) => mkEl("input", { type: type || "text", className: "cs-input", name, maxlength: String(max), autocomplete: type === "password" ? "new-password" : "off", spellcheck: "false" });
      const kind = mkEl("select", { className: "cs-select", name: "kind" });
      Object.entries(OUTSIDE).forEach(([id, k]) => kind.append(mkEl("option", { value: id }, k.name())));
      kind.value = OUTSIDE[kindId] ? kindId : "web";
      kind.disabled = Boolean(known);
      field(knowTx("종류", "Kind"), kind);
      const steps = mkEl("ol", { className: "gk-steps" });
      form.append(steps);
      const address = field(knowTx("주소", "Address"), input("address", 1000, "url"));
      const addressHint = mkEl("small");
      address.parentElement.append(addressHint);
      address.value = known?.address || "";
      address.readOnly = Boolean(known);
      const folder = field(knowTx("폴더 (선택)", "Folder (optional)"), input("folder", 300), knowTx("비워 두면 문서 라이브러리 전체에서 최대 40건 읽습니다.", "Leave empty to read up to 40 files of the whole document library."));
      folder.placeholder = "Runbooks/Network";
      folder.value = known?.folder || "";
      const mail = field(knowTx("계정 메일 주소", "Mail address of the account"), input("mail", 200, "email"));
      const token = field(knowTx("토큰", "Token"), input("token", 800, "password"));
      const below = mkEl("input", { type: "checkbox", name: "below" });
      const belowBox = mkEl("label", { className: "gk-form-check" });
      belowBox.append(below, mkEl("span", null, knowTx("이 주소 아래에 있는 페이지도 읽습니다 (최대 40건)", "Also read the pages below this address (up to 40)")));
      const note = mkEl("p", { className: "gk-note" });
      const said = mkEl("p", { className: "gk-said", role: "alert" });
      const right = mkEl("div");
      const sendText = () => knowTx("읽어 보고 연결", "Read and connect");
      const send = mkEl("button", { type: "submit", className: "cs-btn cs-btn-accent", "data-action-surface": "none" }, sendText());
      const show = (control, yes) => { control.closest("label").hidden = !yes; };
      const isSaved = () => (kind.value === "notion" ? saved.notion === true : kind.value === "confluence" && Boolean(saved.confluence) && address.value.toLowerCase().startsWith(String(saved.confluence).toLowerCase()));
      const paint = () => {
        const id = kind.value;
        show(address, id !== "notion");
        show(folder, id === "sharepoint");
        show(mail, id === "confluence");
        show(token, id === "notion" || id === "confluence");
        belowBox.hidden = id !== "web";
        address.placeholder = { web: "https://wiki.example.com/runbooks", confluence: "https://example.atlassian.net/wiki/spaces/OPS", sharepoint: "https://example.sharepoint.com/sites/Ops" }[id] || "";
        addressHint.textContent = {
          web: knowTx("로그인 없이 열리는 페이지나 PDF 주소를 넣으세요.", "Enter a page or a PDF that opens without a sign-in."),
          confluence: knowTx("스페이스를 열고 브라우저 주소를 복사하세요.", "Open the space and copy the address from the browser."),
          sharepoint: knowTx("사이트를 열고 브라우저 주소를 복사하세요.", "Open the site and copy the address from the browser."),
        }[id] || "";
        steps.hidden = !OUTSIDE_STEPS[id];
        steps.replaceChildren(...(OUTSIDE_STEPS[id] || []).map((step) => mkEl("li", null, knowTx(...step))));
        token.placeholder = isSaved() ? knowTx("저장됨. 바꿀 때만 넣으세요", "Saved. Enter one only to replace it") : "";
        note.hidden = id === "web";
        note.textContent = id === "sharepoint"
          ? knowTx("비밀번호 없이 FDAI 콘솔의 Azure ID로 읽습니다. 권한이 없으면 이 사이트만 읽게 하는 명령을 여기에 보여 줍니다.", "It is read with the Azure identity of the FDAI Console, without a password. When the right is missing, the commands that allow only this site appear here.")
          : knowTx("토큰은 암호화해 저장하고 화면에 다시 보여 주지 않습니다.", "The token is stored encrypted and never shown again.");
      };
      kind.addEventListener("change", () => { said.textContent = ""; right.replaceChildren(); paint(); });
      address.addEventListener("input", paint);
      const readers = mkEl("p", { className: "gk-note" }, knowTx("이 콘솔을 쓰는 모든 사람이 이 문서를 볼 수 있습니다. 모두가 봐도 되는 문서만 연결하세요.", "Everybody who uses this Console can see these documents. Connect only what all of them may see."));
      form.append(belowBox, note, readers, said, right, send);
      form.addEventListener("submit", async (e) => {
        e.preventDefault();
        if (send.disabled) return;
        said.textContent = "";
        right.replaceChildren();
        const id = kind.value;
        if (id !== "notion" && !address.value.trim()) { said.textContent = knowTx("주소를 넣으세요.", "Enter the address."); return void address.focus(); }
        const secret = token.value.trim();
        if (id === "confluence" && Boolean(secret) !== Boolean(mail.value.trim())) { said.textContent = knowTx("메일 주소와 토큰을 함께 넣으세요.", "Enter the mail address and the token together."); return void (secret ? mail : token).focus(); }
        send.disabled = true;
        send.textContent = knowTx("문서를 읽는 중입니다", "Reading the documents");
        try {
          const made = await outsideRequest("", "POST", { kind: id, address: id === "notion" ? "" : address.value, folder: id === "sharepoint" ? folder.value : "", below: id === "web" && below.checked, sign_in: id === "notion" ? secret : id === "confluence" && secret ? `${mail.value.trim()}:${secret}` : "" });
          token.value = "";
          await repositoriesChanged("knowledge");
          const now = (outsideSources() || []).find((x) => x.id === made.id);
          if (now) openOutsideSource(now, null); else parts.drawer.close();
          window.fdaiToast?.(knowTx(`연결하고 문서 ${made.documents.length}건을 가져왔습니다.`, `Connected. Documents read: ${made.documents.length}.`));
        } catch (err) {
          said.textContent = err.message;
          const way = err.code === "source_no_access" && id === "sharepoint" ? sharePointRight(address.value.trim(), err.identity) : null;
          if (way) right.append(way);
        } finally {
          send.disabled = false;
          send.textContent = sendText();
        }
      });
      paint();
      parts.drawer.open({
        id: known?.id,
        title: known ? knowTx(`${OUTSIDE[known.kind].name()} 로그인 정보 바꾸기`, `Change the sign-in of ${OUTSIDE[known.kind].name()}`) : knowTx("문서 연결", "Connect documents"),
        summary: knowTx("먼저 읽어 보고, 읽히면 연결합니다. 읽기만 하고 원본은 바꾸지 않습니다. 글에 적힌 비밀번호와 키는 가리고 저장합니다.", "FDAI reads it first and connects it when that works. It only reads and never changes the originals. Passwords and keys in the text are hidden before they are stored."),
        sections: [{ title: knowTx("연결할 곳", "What to connect"), node: form }],
      }, trigger);
      (kind.disabled ? (known.kind === "confluence" ? mail : token) : kind).focus();
    }

    /** The rows of the source list: every connected place, and each kind that is not connected yet. */
    function outsideRows() {
      const parts = window.FdaiParts;
      const all = outsideSources();
      if (!all) return [];
      return [
        ...all.map((s) => ({ badge: parts.badge(outsideState(s).text, outsideState(s).tone), title: s.name, sub: [OUTSIDE[s.kind].name(), s.folder].filter(Boolean).join(" · "), end: knowUnit(s.documents.length), onOpen: (node) => openOutsideSource(s, node) })),
        ...Object.entries(OUTSIDE).filter(([id]) => !all.some((s) => s.kind === id)).map(([id, k]) => ({ badge: parts.badge(knowTx("연결 안 됨", "Not connected"), "neutral"), title: k.name(), sub: k.sub(), onOpen: (node) => openOutsideForm(id, node) })),
      ];
    }
