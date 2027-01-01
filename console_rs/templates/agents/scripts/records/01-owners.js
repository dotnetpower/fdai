// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---- owners and shift handover: who is written down for each agent, and what to pass on ---- */
    const OW_STATES = {
      set: { name: ["정해짐", "Assigned"], tone: "live" },
      solo: { name: ["백업 없음", "No backup"], tone: "human" },
      none: { name: ["담당자 없음", "No owner"], tone: "sre" },
      auto: { name: ["따로 두지 않음", "None needed"], tone: "neutral" },
    };
    /** Older links used other words for the same choices. */
    const OW_OLD_FILTER = { unassigned: "none", risk: "solo", safe: "set", proposal: "none" };
    /** The three choices of the form. The stored text is Korean; any other text is shown as it was written. */
    const OW_CONTACT = {
      "15분 내 2차 호출": ["15분 안에 답이 없으면 다시 연락", "Contact again after 15 minutes without an answer"],
      "30분 내 백업 전환": ["30분 안에 답이 없으면 백업에게 연락", "Contact the backup after 30 minutes without an answer"],
      "즉시 동시 알림": ["두 사람에게 바로 함께 연락", "Contact both people at once"],
    };
    const OW_NOTES_KEY = "fdai:agents:handover:live:v1";
    const ow = { q: "", filter: "all", people: null, openOnly: false, notes: null };

    // Nothing in FDAI reads the rule to contact anyone, so every place that shows it says so.
    const OW_BY_HAND = ["사람이 따르는 기준, 자동 연락 없음", "a rule for people, nothing is sent"];
    const owContact = (text) => (OW_CONTACT[text] ? gcT(OW_CONTACT[text]) : String(text || ""));
    const owReal = (steward) => {
      const id = String(steward?.id || "").trim();
      return id && !isZeroPlaceholderPrincipal(id) ? id : "";
    };
    /** One agent with the people written down for it. */
    function owRowOf(agent, data) {
      const entry = data.map.agents.find((e) => e.name === agent.name) || {};
      const stewards = Array.isArray(entry.stewards) ? entry.stewards : [];
      const primary = owReal(stewards.find((s) => s.duty === "primary") || stewards[0]);
      const backup = owReal(stewards.find((s) => s.duty === "backup") || stewards[1]);
      const saved = data.steward_overrides?.[agent.name] || null;
      const state = primary ? (backup ? "set" : "solo") : entry.autonomous ? "auto" : "none";
      return { agent, name: agent.name, primary, backup, state, saved, contact: saved ? String(entry.escalation_sla || "") : "" };
    }
    const owRows = () => (owScreen.state.data ? AGENTS.map((a) => owRowOf(a, owScreen.state.data)) : []);
    const owShown = () => owRows().filter((r) => (ow.filter === "all" || r.state === ow.filter) && rcHas(ow.q.trim(), r.name, agentRoleText(r.agent), r.primary, r.backup, owContact(r.contact)));

    /** Whether a written name belongs to a person who can sign in. "" when the list of people could not be read. */
    function owKnown(name) {
      if (!name || !ow.people) return "";
      const key = (s) => String(s || "").toLowerCase().replace(/\s*\([^)]*\)\s*$/, "").trim();
      return ow.people.some((p) => [p.name, p.account].some((v) => v && (key(v) === key(name) || String(v).toLowerCase() === name.toLowerCase()))) ? "yes" : "no";
    }
    const owPeopleOptions = () => (ow.people || []).map((p) => gcEl("option", { value: p.name || p.account }, p.name ? p.account : ""));
    const owUnknown = (row) => [row.primary, row.backup].filter((name) => owKnown(name) === "no");
    async function owReadPeople() {
      if (ow.people || ow.askedPeople) return;
      ow.askedPeople = true;
      const res = await gcPage.fetch("handover:people", "/api/v1/settings/iam");
      const data = res.ok ? res.data?.data : null;
      ow.peopleRead = true;
      if (!data) { gcDraw(owScreen); return; }
      const list = [].concat(data.managed_users || [], data.session_principals || []);
      ow.people = list.filter((p) => !p.principal_kind || p.principal_kind === "user").map((p) => ({ name: p.display_name || p.name || "", account: p.username || p.email || p.user_principal_name || "", self: p.is_current_session === true })).filter((p) => p.name || p.account);
      document.getElementById("hoPeople")?.replaceChildren(...owPeopleOptions());
      if (owScreen.state.data) gcDraw(owScreen);
    }

    const owScreen = gcScreen({
      id: "handover",
      url: () => PANEL_API_MAP.handover,
      usable(body) {
        if (!Array.isArray(body.data?.map?.agents)) return null;
        applyLiveHandover(body);
        return body.data;
      },
      restore() {
        ow.q = rcParam("q");
        const raw = rcParam("filter") || rcParam("status");
        ow.filter = OW_STATES[raw] ? raw : OW_OLD_FILTER[raw] || "all";
        ow.openOnly = rcParam("incomplete") === "1";
      },
      draw: owDraw,
      openLinked: (id) => owOpenLinked(id),
    });
    function owChoose(filter) {
      ow.filter = filter;
      window.FdaiUrlState?.set({ filter: filter === "all" ? null : filter, status: null }, { push: true });
      gcDraw(owScreen);
    }

    /* ---- notes for the next shift, kept in this browser ---- */
    function owNotes() {
      if (!ow.notes) {
        try { ow.notes = JSON.parse(localStorage.getItem(OW_NOTES_KEY)) || {}; } catch (_e) { ow.notes = {}; }
        ["memos", "checksByAgent", "saved"].forEach((k) => { if (!ow.notes[k] || typeof ow.notes[k] !== "object") ow.notes[k] = {}; });
      }
      return ow.notes;
    }
    function owKeepNotes() {
      try {
        localStorage.setItem(OW_NOTES_KEY, JSON.stringify(ow.notes));
        return true;
      } catch (_e) {
        showLocalToast(gcTx("이 브라우저에 저장하지 못했습니다. 화면을 닫으면 사라집니다.", "This browser could not store it. It is lost when you close the page."));
        return false;
      }
    }
    function owChecks(row) {
      const kept = owNotes().checksByAgent[row.name] || [];
      const work = typeof row.agent.liveEventCount7d === "number" ? row.agent.liveEventCount7d : null;
      const fixed = row.state === "auto" || row.state === "set";
      return [
        { id: "c1", title: gcTx("주 담당자 확인", "Check the owner"), note: row.primary || gcT(OW_STATES[row.state].name), done: row.state !== "none" },
        { id: "c2", title: gcTx("백업 확인", "Check the backup"), note: row.backup || (row.state === "auto" ? gcT(OW_STATES.auto.name) : gcTx("정해지지 않음", "Not assigned")), done: fixed },
        { id: "c3", title: gcTx("최근 작업 확인", "Go through the recent work"), note: work === null ? "" : gcTx(`최근 7일 ${gcNum(work)}건`, `${gcNum(work)} in the last 7 days`), done: false },
        { id: "c4", title: gcTx("연락 기준 확인", "Check how to contact them"), note: owContact(row.contact) || gcTx("정해지지 않음", "Not set"), done: false },
      ].map((c) => ({ ...c, done: kept.find((k) => k.id === c.id)?.done ?? c.done }));
    }
    function owHandoverText(row) {
      const checks = owChecks(row);
      return [
        `## ${agentTitle(row.name)} ${gcTx("교대 인수인계", "shift handover")}`,
        `- ${gcTx("주 담당자", "Owner")}: ${row.primary || gcT(OW_STATES[row.state].name)}`,
        `- ${gcTx("백업 담당자", "Backup")}: ${row.backup || gcTx("정해지지 않음", "Not assigned")}`,
        `- ${gcTx("연락 기준", "Contact")}: ${owContact(row.contact) || gcTx("정해지지 않음", "Not set")}`,
        "", ...checks.map((c) => `- [${c.done ? "x" : " "}] ${c.title}${c.note ? ` (${c.note})` : ""}`),
        "", owNotes().memos[row.name] || gcTx("메모 없음", "No note"),
      ].join("\n");
    }
    function owHandoverSection(row) {
      const box = gcEl("div", { className: "rc-handover" });
      const draw = () => {
        const checks = owChecks(row);
        const done = checks.filter((c) => c.done).length;
        const shown = ow.openOnly ? checks.filter((c) => !c.done) : checks;
        const saved = owNotes().saved[row.name];
        const setCheck = (id, value) => {
          owNotes().checksByAgent[row.name] = checks.map((c) => ({ id: c.id, done: c.id === id ? value : c.done }));
          owKeepNotes();
          draw();
          box.querySelector(`[data-ow-check="${id}"]`)?.focus();
        };
        const memo = gcEl("textarea", { className: "cs-input", rows: "3", maxlength: "2000", "aria-label": gcTx("다음 담당자에게 남길 메모", "Note for the next person"), placeholder: gcTx("다음 담당자가 알아야 할 일을 적으세요", "What the next person should know"), on: { input: (ev) => { owNotes().memos[row.name] = ev.target.value; owKeepNotes(); } } });
        memo.value = owNotes().memos[row.name] || "";
        const open = gcButton(gcTx("미완료만 보기", "Only open items"), () => {
          ow.openOnly = !ow.openOnly;
          window.FdaiUrlState?.set({ incomplete: ow.openOnly ? "1" : null });
          draw();
        }, { id: "hoIncompleteOnlyBtn", "aria-pressed": String(ow.openOnly) });
        box.replaceChildren(...[
          gcEl("div", { className: "rc-progress", role: "img", "aria-label": gcTx(`${checks.length}개 중 ${done}개 확인`, `${done} of ${checks.length} checked`) }, gcEl("span", { style: `width:${(done / checks.length) * 100}%` })),
          gcEl("p", { className: "gc-note" }, gcTx(`${checks.length}개 중 ${done}개 확인`, `${done} of ${checks.length} checked`), saved ? gcTx(` · 마지막 확인 ${gcShort(saved)}`, ` · last checked ${gcShort(saved)}`) : ""),
          gcEl("ul", { className: "rc-checks" }, shown.map((c) => {
            const input = gcEl("input", { type: "checkbox", "data-ow-check": c.id, on: { change: (ev) => setCheck(c.id, ev.target.checked) } });
            input.checked = c.done;
            return gcEl("li", null, gcEl("label", null, input, gcEl("span", null, gcEl("strong", null, c.title), c.note ? gcEl("small", null, c.note) : null)));
          })),
          shown.length ? null : gcEl("p", { className: "gc-note" }, gcTx("모두 확인했습니다.", "Everything is checked.")),
          memo,
          gcEl("div", { className: "fp-toolbar" },
            gcButton(gcTx("확인 기록", "Record the check"), () => {
              owNotes().saved[row.name] = Date.now();
              if (owKeepNotes()) showLocalToast(gcTx(`${row.name} 인수인계 확인을 이 브라우저에 저장했습니다.`, `The handover check of ${row.name} is stored in this browser.`));
              draw();
            }, { id: "hoSaveBtn" }),
            open,
            gcButton(gcTx("내용 복사", "Copy the text"), (btn) => copyText(owHandoverText(row), gcTx("인수인계 내용", "Handover text"), btn), { id: "hoCopyMdBtn", ...gcCopyAttr })),
          gcEl("p", { className: "gc-note" }, gcTx("체크와 메모는 이 브라우저에만 남습니다. 다른 사람에게는 내용을 복사하거나 인수인계 문서를 내려받아 전하세요.", "The checks and the note stay in this browser. To pass them on, copy the text or download the handover document.")),
        ].filter(Boolean));
      };
      draw();
      return box;
    }

    /* ---- writing down an owner ---- */
    function owProblem(status, body) {
      const code = String(body?.error || "");
      if (status === 401) return gcTx("로그인한 사람을 확인할 수 없어 저장하지 않았습니다. 다시 로그인하세요.", "Nothing was saved because your sign-in could not be confirmed. Sign in again.");
      if (code === "db_writes_disabled") return gcTx("이 콘솔은 보기 전용이라 저장할 수 없습니다.", "This Console is read-only, so nothing was saved.");
      if (status === 403) return gcTx("승인 권한이 있어야 담당자를 바꿀 수 있습니다. 소유자에게 요청하세요.", "Only a person with approval rights can change an owner. Ask an owner of the Console.");
      if (code === "duplicate_primary_and_backup") return gcTx("주 담당자와 백업은 서로 달라야 합니다.", "The owner and the backup have to be different people.");
      if (code === "invalid_primary_steward") return gcTx("주 담당자 이름을 두 글자 이상 입력하세요.", "Enter an owner name of at least two characters.");
      return gcTx("저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "It could not be saved. Try again shortly.");
    }
    async function owSave(names, person, onStep) {
      for (let i = 0; i < names.length; i += 1) {
        onStep(i);
        let status = 0;
        let body = null;
        try {
          const res = await fetch("/api/v1/agents/handover/stewards", { method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json" }, body: JSON.stringify({ agent: names[i], ...person }) });
          status = res.status;
          body = await res.json().catch(() => null);
        } catch (_e) { /* the server did not answer: status stays 0 */ }
        if (status !== 200 || !body?.persisted) return { saved: i, text: owProblem(status, body) };
      }
      return { saved: names.length, text: "" };
    }
    /** The form for one agent, or for every agent without an owner. */
    function owForm(names, row, reopen) {
      const field = (label, node, hint) => gcEl("label", { className: "rc-field" }, gcEl("span", null, label), node, hint ? gcEl("small", null, hint) : null);
      const input = (id, value, placeholder) => {
        const node = gcEl("input", { id, className: "cs-input", maxlength: "80", autocomplete: "off", list: "hoPeople", placeholder });
        node.value = value;
        return node;
      };
      const self = ow.people?.find((p) => p.self);
      const primary = input("hoEditPrimary", row?.primary || "", gcTx("이름 또는 계정", "Name or account"));
      const backup = input("hoEditBackup", row?.backup || "", gcTx("이름 또는 계정", "Name or account"));
      const contact = gcSelect({ id: "hoEditSla", label: gcTx("미응답 시 연락 기준 선택", "What to do without an answer"), options: Object.keys(OW_CONTACT).map((key) => [key, owContact(key)]), value: OW_CONTACT[row?.contact] ? row.contact : Object.keys(OW_CONTACT)[0], onChange: () => {} });
      const others = row ? owRows().filter((r) => r.state === "none" && r.name !== row.name).map((r) => r.name) : [];
      const all = gcEl("input", { type: "checkbox", id: "hoEditAll" });
      const error = gcEl("p", { className: "rc-error", id: "hoEditError", role: "alert", hidden: true });
      const say = (text, node) => {
        error.textContent = text;
        error.hidden = !text;
        [primary, backup].forEach((n) => n.toggleAttribute("aria-invalid", n === node));
        node?.focus();
      };
      const person = () => ({ primary: primary.value.trim(), backup: backup.value.trim(), sla: contact.value });
      const save = window.FdaiParts.button({
        label: gcTx("담당자 저장", "Save the owner"),
        kind: "main",
        onClick: async () => {
          const next = person();
          if (next.primary.length < 2) { say(owProblem(400, { error: "invalid_primary_steward" }), primary); return; }
          if (next.backup && next.backup.toLowerCase() === next.primary.toLowerCase()) { say(owProblem(400, { error: "duplicate_primary_and_backup" }), backup); return; }
          say("");
          const targets = all.checked ? [...names, ...others] : names;
          const label = save.textContent;
          const result = await owSave(targets, next, (i) => { if (targets.length > 1) save.textContent = gcTx(`저장 중 ${i + 1}/${targets.length}`, `Saving ${i + 1} of ${targets.length}`); });
          save.textContent = label;
          if (result.saved) await gcRefresh("handover", true, { fromPulse: true });
          if (result.text) {
            say(result.saved ? gcTx(`${result.saved}개는 저장했고 나머지는 저장하지 못했습니다. ${result.text}`, `${result.saved} saved, the rest not. ${result.text}`) : result.text);
            return;
          }
          pushAgentsActivity("handover.steward.saved", targets.join(", "));
          const text = targets.length > 1 ? gcTx(`에이전트 ${targets.length}개의 담당자를 저장했습니다.`, `The owner of ${targets.length} agents is saved.`) : gcTx(`${targets[0]} 담당자를 저장했습니다.`, `The owner of ${targets[0]} is saved.`);
          showLocalToast(text);
          window.fdaiAnnounce?.(text);
          reopen();
        },
      });
      save.id = "hoEditApply";
      return gcEl("div", { className: "rc-form", id: "hoEditBox" },
        gcEl("datalist", { id: "hoPeople" }, owPeopleOptions()),
        field(gcTx("주 담당자", "Owner"), primary),
        self ? gcButton(gcTx("내 계정으로 입력", "Use my account"), () => { primary.value = self.name || self.account; primary.focus(); }, { id: "hoEditSelf", className: "cs-btn cs-btn-sm" }) : null,
        field(gcTx("백업 담당자", "Backup"), backup, gcTx("주 담당자가 자리에 없을 때 대신하는 사람입니다. 비워 둘 수 있습니다.", "Stands in when the owner is away. May stay empty.")),
        field(gcTx("답이 없을 때", "Without an answer"), contact, gcTx("사람이 따르는 기준입니다. FDAI가 자동으로 연락하지는 않습니다.", "A rule for people. FDAI does not contact anyone by itself.")),
        others.length ? gcEl("label", { className: "rc-check" }, all, gcEl("span", null, gcTx(`담당자가 없는 나머지 ${others.length}개에도 같이 저장`, `Save it for the other ${others.length} without an owner too`))) : null,
        error,
        gcEl("div", { className: "fp-toolbar" }, save,
          gcButton(gcTx("설정 형식으로 복사", "Copy as configuration"), (btn) => {
            const p = person();
            copyText(["agents:", ...names.flatMap((n) => [`  - name: ${n}`, `    primary: ${JSON.stringify(p.primary)}`, ...(p.backup ? [`    backup: ${JSON.stringify(p.backup)}`] : []), `    escalation: ${JSON.stringify(p.sla)}`])].join("\n"), gcTx("담당자 설정", "Owner configuration"), btn);
          }, { id: "hoCopyYamlBtn", ...gcCopyAttr })));
    }

    const owContext = (id) => ({ source_domain: "agents", source_panel: "handover", entity_kind: "agent", entity_id: id });
    const owSavedBy = (row) => (row.saved ? (String(row.saved.updated_by || "") === "console-operator" ? gcTx("이름이 기록되지 않은 콘솔 사용자", "A Console user, name not recorded") : personName(row.saved, "updated_by")) : "");
    function owOpen(name, trigger, edit) {
      const row = owRows().find((r) => r.name === name);
      if (!row) return false;
      const unknown = owUnknown(row), idle = !unknown.length && row.state !== "none" && row.state !== "solo";
      const say = {
        none: gcTx("맡은 사람이 없습니다.", "Nobody is responsible for it."),
        solo: gcTx(`${row.primary} 님 혼자 맡고 있습니다. 자리에 없을 때 대신할 백업이 없습니다.`, `Only ${row.primary} is responsible. Nobody stands in when they are away.`),
        set: gcTx(`${row.primary} 님이 맡고, 자리에 없으면 ${row.backup} 님이 대신합니다.`, `${row.primary} is responsible, and ${row.backup} stands in.`),
        auto: gcTx("상시 담당자를 두지 않습니다. 실험을 할 때마다 사람이 승인합니다.", "It has no standing owner. A person approves every experiment."),
      }[row.state];
      const opened = window.FdaiParts.drawer.open({
        id: row.agent.id,
        title: agentTitle(row.name),
        badge: { text: gcT(OW_STATES[row.state].name), tone: OW_STATES[row.state].tone },
        meta: agentDoes(row.agent),
        summary: [say, unknown.length ? gcTx(`${unknown.join(", ")}: 이 콘솔의 계정 목록에 없는 이름입니다. 직접 입력한 이름이라 실제 사람인지 확인이 필요합니다.`, `${unknown.join(", ")}: not in the accounts of this Console. The name was typed in, so check that it is a real person.`) : ""],
        facts: [
          [gcTx("주 담당자", "Owner"), row.primary, row.state === "auto" ? gcT(OW_STATES.auto.name) : gcTx("정해지지 않았습니다", "Not assigned")],
          [gcTx("백업 담당자", "Backup"), row.backup, row.state === "auto" ? gcT(OW_STATES.auto.name) : gcTx("정해지지 않았습니다", "Not assigned")],
          [gcTx("답이 없을 때", "Without an answer"), row.contact ? gcTx(`${owContact(row.contact)} · ${OW_BY_HAND[0]}`, `${owContact(row.contact)} · ${OW_BY_HAND[1]}`) : "", gcTx("정해지지 않았습니다", "Not set")],
          row.saved ? [gcTx("저장한 사람", "Saved by"), owSavedBy(row)] : null,
          row.saved ? [gcTx("저장한 때", "Saved at"), gcWhen(row.saved.updated_at)] : null,
        ].filter(Boolean),
        sections: [
          { title: row.primary ? gcTx("담당자 바꾸기", "Change the owner") : gcTx("담당자 정하기", "Set the owner"), node: owForm([row.name], row, () => owOpen(name)) },
          { title: gcTx("교대 인수인계", "Shift handover"), node: owHandoverSection(row) },
        ],
        next: {
          text: row.state === "none" ? gcTx("아래에서 담당자를 정하세요.", "Set the owner below.") : unknown.length ? gcTx("이름이 맞는지 확인하고, 다르면 고쳐 저장하세요.", "Check the name and correct it if it is wrong.") : row.state === "solo" ? gcTx("백업 담당자를 정하세요.", "Set a backup.") : gcTx("할 일은 없습니다.", "Nothing needs to be done."),
          links: [
            // With an owner in place there is nothing to do. The form to change it stands below.
            ...(idle ? [] : [{ label: gcTx(row.primary ? "담당자 바꾸기" : "담당자 정하기", row.primary ? "Change the owner" : "Set the owner"), onClick: () => { const box = document.getElementById("hoEditPrimary"); box?.scrollIntoView({ block: "center" }); box?.focus(); } }]),
            ...gcLinks({ panel: "agent-activity", label: gcTx("작업 이력 보기", "Show its work"), href: Sel.buildUrl("agent-activity", "", { agent: row.name }) }, { panel: "settings-iam", label: gcTx("콘솔 계정 보기", "Show the Console accounts"), href: "/settings/iam" })],
        },
        refs: [[gcTx("에이전트 이름", "Agent name"), row.name], [gcTx("담당자 기록 버전", "Version of the owner record"), owScreen.state.data.revision]],
        context: owContext(row.agent.id),
      }, trigger);
      if (opened && edit) window.setTimeout(() => document.getElementById("hoEditPrimary")?.focus(), 0);
      return opened;
    }
    function owOpenAll(trigger) {
      const names = owRows().filter((r) => r.state === "none").map((r) => r.name);
      return window.FdaiParts.drawer.open({
        id: "all-without-owner",
        title: gcTx(`담당자가 없는 에이전트 ${names.length}개`, `${names.length} agents without an owner`),
        badge: { text: gcT(OW_STATES.none.name), tone: "sre" },
        summary: [gcTx("한 사람을 한 번에 적을 수 있습니다. 나중에 에이전트마다 바꿀 수 있습니다.", "You can set one person for all of them. It can be changed for each agent later.")],
        sections: [{ title: gcTx("담당자 지정", "Set the owner"), node: owForm(names, null, () => window.FdaiParts.drawer.close()) }, { title: gcTx("저장할 에이전트", "Agents to save"), count: String(names.length), list: names.map((n) => ({ name: agentTitle(n), icon: `/agent-icons/${AGENT_MAP[n].id}.svg`, onOpen: (node) => owOpen(n, node) })) }],
        context: owContext("handover"),
      }, trigger);
    }
    function owOpenMaintainers(trigger) {
      return window.FdaiParts.drawer.open({
        id: "platform-owner",
        title: gcTx("플랫폼 관리자", "Platform owner"),
        badge: { text: gcTx("정해지지 않음", "Not assigned"), tone: "sre" },
        summary: [gcTx("에이전트 담당자가 모두 답하지 않을 때 마지막으로 찾는 사람입니다. 설치할 때 넣는 값이 아직 비어 있습니다.", "The last person to turn to when no owner of an agent answers. The value given at installation is still empty.")],
        next: { text: gcTx("배포 설정에 관리자의 Entra 사용자 ID를 넣고 다시 배포하세요.", "Put the Entra user ID of the owner into the deployment settings and deploy again."), steps: [gcTx("두 명 이상을 권장합니다.", "Two or more people are recommended.")] },
        refs: [[gcTx("배포 설정 이름", "Deployment setting"), "FDAI_MAINTAINERS"], [gcTx("설정 파일", "Configuration file"), "config/agent-stewardship.yaml"]],
        context: owContext("handover"),
      }, trigger);
    }
    function owOpenLinked(id) {
      // The names are compared with the accounts, so a link waits for them.
      if (!owScreen.state.data || !ow.peopleRead) return false;
      if (id === "all-without-owner") return owOpenAll();
      if (id === "platform-owner") return owOpenMaintainers();
      const agent = rcAgentOf(id);
      return agent ? owOpen(agent.name) : false;
    }

    const owContactLines = (rows) => rows.map((r) => `${agentTitle(r.name)} | ${gcTx("주", "Owner")}: ${r.primary || gcT(OW_STATES[r.state].name)} | ${gcTx("백업", "Backup")}: ${r.backup || gcTx("없음", "None")} | ${owContact(r.contact) || gcTx("연락 기준 없음", "No contact rule")}`).join("\n");
    function owTodo(btn) {
      const open = owRows().filter((r) => r.state === "none" || r.state === "solo");
      if (!open.length) { showLocalToast(gcTx("담당자나 백업이 없는 에이전트가 없습니다.", "Every agent has an owner and a backup.")); return; }
      open.forEach((r) => addAgentsChecklistItem(gcTx(`${r.name} ${gcT(OW_STATES[r.state].name)}`, `${r.name}: ${gcT(OW_STATES[r.state].name)}`), agentRoleText(r.agent)));
      showLocalToast(gcTx(`${open.length}건을 운영 체크리스트에 추가했습니다.`, `${open.length} items were added to the checklist.`));
      if (btn) flashButtonFeedback(btn, gcTx("추가됨", "Added"), 1800);
    }
    function owDocument(btn) {
      pushAgentsActivity("handover.shift_package.download", "all");
      if (window.fdaiShiftHandover?.download) window.fdaiShiftHandover.download();
      flashButtonFeedback(btn, gcTx("내려받음", "Downloaded"), 1800);
    }

    /** The first look at a new gap also reaches the notifications, once for each set of agents. */
    function owNotify(rows) {
      const names = rows.filter((r) => r.state === "none").map((r) => r.name);
      const sig = names.join(",");
      if (!names.length || ow.notified === sig) return;
      ow.notified = sig;
      window.fdaiNotifications?.push?.({
        id: `agents-unassigned-${sig}`,
        level: "warning",
        title: gcTx(`담당자 없는 에이전트 ${names.length}개`, `${names.length} agents without an owner`),
        body: names.join(", "),
        href: "/agents/handover?filter=none",
      });
    }

    function owDraw(st) {
      const parts = window.FdaiParts;
      const host = owScreen.host();
      const wait = gcWaiting(owScreen, st, gcTx("담당자 기록을 불러오지 못했습니다", "The owners could not be read"));
      if (wait) { host.replaceChildren(wait); return; }
      owReadPeople();
      if (!liveSummaryCache && !ow.askedWork) { ow.askedWork = true; probePanelEndpoint("agents"); }
      const all = owRows();
      const count = (state) => all.filter((r) => r.state === state).length;
      owNotify(all);

      const person = (name) => (name ? gcEl("span", { className: "rc-person" }, name, owKnown(name) === "no" ? gcEl("small", null, gcTx("계정 목록에 없는 이름", "Not in the account list")) : null) : gcEl("span", { className: "rc-none" }, gcTx("없음", "None")));
      const tableOf = (rows) => {
        const table = gcTable({
          id: "hoTable",
          label: gcTx("에이전트별 주 · 백업 담당자 현황", "Owner and backup of each agent"),
          columns: [gcTx("에이전트", "Agent"), gcTx("주 담당자", "Owner"), gcTx("백업 담당자", "Backup"), gcTx("배정 상태", "State"), gcTx("답이 없을 때", "Without an answer"), gcTx("조치", "Action")],
          rows: rows.map((r) => ({
            id: r.agent.id,
            open: (node) => owOpen(r.name, node),
            cells: [
              gcEl("div", { className: "gc-name" }, gcEl("img", { src: `/agent-icons/${r.agent.id}.svg`, alt: "" }), gcEl("div", null, gcEl("strong", null, r.name), gcEl("small", null, agentRoleText(r.agent)))),
              r.state === "auto" ? gcEl("span", { className: "rc-none" }, gcT(OW_STATES.auto.name)) : person(r.primary),
              r.state === "auto" ? "" : person(r.backup),
              parts.badge(gcT(OW_STATES[r.state].name), OW_STATES[r.state].tone),
              owContact(r.contact) || gcEl("span", { className: "rc-none" }, gcTx("정해지지 않음", "Not set")),
              gcButton(r.primary || r.state === "auto" ? gcTx("담당자 수정", "Change") : gcTx("담당자 지정", "Assign"), (btn) => owOpen(r.name, btn, true), { "data-ho-edit": r.name, className: "cs-btn cs-btn-sm" }),
            ],
          })),
        });
        return table;
      };
      const picker = gcEl("span", { id: "hoColPickerHost", className: "gc-columns" });
      const withPicker = (node) => { window.fdaiAttachColumnPicker?.(node.matches("table") ? node : node.querySelector("table"), "agents-owners", picker); return node; };
      const list = rcListCard({
        title: gcTx("에이전트별 담당자", "Owner of each agent"),
        end: gcMore([
          { id: "hoShiftPkgBtn", label: gcTx("교대 인수인계 문서 내려받기", "Download the handover document"), surface: "download", run: owDocument },
          { id: "hoExportCsvBtn", label: gcTx("담당자 목록 CSV 내려받기", "Download the owners as CSV"), surface: "download", run: () => exportCsvSafe("fdai-agents-handover.csv", [gcTx("에이전트", "Agent"), gcTx("역할", "Role"), gcTx("주 담당자", "Owner"), gcTx("백업 담당자", "Backup"), gcTx("배정 상태", "State"), gcTx("답이 없을 때", "Without an answer")], owShown().map((r) => [r.name, agentRoleText(r.agent), r.primary, r.backup, gcT(OW_STATES[r.state].name), owContact(r.contact)])) },
          { id: "hoCopyEscBtn", label: gcTx("비상 연락 요약 복사", "Copy the contact summary"), surface: "copy", run: (btn) => copyText(owContactLines(owShown()), gcTx("비상 연락 요약", "Contact summary"), btn) },
          { id: "hoBulkChecklistBtn", label: gcTx("미배정 담당자 항목을 체크리스트에 추가", "Add the open owners to the checklist"), run: () => owTodo() },
        ]),
        tools: [
          parts.chips({ label: gcTx("담당 상태 필터", "Filter by state"), active: ow.filter, onChange: owChoose, items: [{ key: "all", label: gcTx("전체", "All"), count: all.length }, ...Object.entries(OW_STATES).filter(([key]) => key !== "auto").map(([key, def]) => ({ key, label: gcT(def.name), count: count(key) }))] }),
          gcSearch({ id: "hoSearchInput", label: gcTx("담당자 매핑 검색", "Search the owners"), placeholder: gcTx("에이전트, 담당자 검색", "Search agents and owners"), value: ow.q, onInput: (q) => { ow.q = q; window.FdaiUrlState?.set({ q: q.trim() || null }); list.refresh(); } }),
          picker,
        ],
        draw() {
          const rows = owShown();
          return { count: rcCount(rows.length, all.length), body: [rows.length ? withPicker(tableOf(rows)) : rcNothing(gcTx("조건에 맞는 에이전트가 없습니다", "No agent matches"), () => { ow.q = ""; window.FdaiUrlState?.set({ q: null }); owChoose("all"); })] };
        },
        note: gcTx("담당자는 책임자를 적어 두는 기록입니다. 여기에 이름을 적어도 알림이 가거나 권한이 생기지 않습니다. \"답이 없을 때\"는 사람이 따르는 기준이며, FDAI가 대신 연락하지 않습니다.", "This is a record of who is responsible. A name here sends no notification and grants no permission. \"Without an answer\" is a rule for people; FDAI contacts nobody."),
      });

      const people = st.data.map.maintainers;
      const noOwner = Array.isArray(people) && !people.some((id) => owReal({ id: typeof id === "object" ? id?.oid : id }));
      const unknown = all.filter((r) => owUnknown(r).length);
      const todo = [
        count("none") ? { title: gcTx(`담당자가 없는 에이전트 ${count("none")}개`, `${count("none")} agents without an owner`), sub: gcTx("한 번에 정할 수 있습니다.", "You can set them all at once."), onOpen: owOpenAll } : null,
        noOwner ? { title: gcTx("플랫폼 관리자가 없습니다", "There is no platform owner"), sub: gcTx("마지막으로 찾을 사람이 없습니다.", "There is nobody to turn to last."), onOpen: owOpenMaintainers } : null,
        ...unknown.map((r) => ({ title: gcTx(`${r.name} 담당자 이름 확인`, `Check the names for ${r.name}`), sub: gcTx(`${owUnknown(r).join(", ")}: 계정 목록에 없습니다.`, `${owUnknown(r).join(", ")}: not in the account list.`), onOpen: (node) => owOpen(r.name, node) })),
        count("solo") ? { title: gcTx(`백업이 없는 에이전트 ${count("solo")}개`, `${count("solo")} agents without a backup`), sub: gcTx("담당자가 자리에 없으면 공백이 생깁니다.", "There is a gap when the owner is away."), onOpen: () => owChoose("solo") } : null,
      ].filter(Boolean);
      const side = gcCard(gcTx("확인할 것", "To check"), { count: todo.length ? rcCount(todo.length, todo.length) : "" },
        todo.length ? gcEl("ul", { className: "fp-list" }, todo.map((t) => gcEl("li", null, parts.row(t)))) : parts.state("empty", { title: gcTx("확인할 것이 없습니다", "Nothing to check") }));
      const names = all.filter((r) => owNotes().saved[r.name] || owNotes().memos[r.name]);
      const shift = gcCard(gcTx("교대 인수인계", "Shift handover"), {},
        gcEl("p", { className: "rc-text" }, gcTx("에이전트를 누르면 인수인계 항목을 확인하고 메모를 남길 수 있습니다.", "Open an agent to go through its handover items and leave a note.")),
        names.length ? gcEl("ul", { className: "fp-list" }, names.map((r) => gcEl("li", null, parts.row({ title: r.name, sub: owNotes().memos[r.name] || gcTx("확인함", "Checked"), end: owNotes().saved[r.name] ? gcWhen(owNotes().saved[r.name]) : "", onOpen: (node) => owOpen(r.name, node) })))) : null,
        gcEl("div", { className: "fp-toolbar" }, gcButton(gcTx("인수인계 문서 내려받기", "Download the handover document"), owDocument, gcFileAttr)));
      host.replaceChildren(gcEl("div", { className: "fp-split" }, gcEl("div", { className: "fp-stack" }, list.card), gcEl("div", { className: "fp-stack" }, side, shift)));
    }
