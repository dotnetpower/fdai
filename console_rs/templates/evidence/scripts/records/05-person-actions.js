// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---- what people did in this Console, next to the audit log on the same screen ---- */
    const PA_AREAS = {
      alerts: ["알림", "Alerts"], approvals: ["승인", "Approvals"], changes: ["변경 관리", "Changes"], rules: ["규칙", "Rules"], settings: ["설정", "Settings"],
      access: ["권한", "Access"], security: ["보안", "Security"], knowledge: ["문서와 지식", "Documents and knowledge"], agents: ["에이전트", "Agents"],
    };
    const PA_WINDOWS = { all: ["전체 기간", "Any time"], "24h": ["최근 24시간", "Last 24 hours"], "7d": ["최근 7일", "Last 7 days"], "30d": ["최근 30일", "Last 30 days"], "90d": ["최근 90일", "Last 90 days"] };
    const PA_EXPORT_MOST = 20000;
    const pa = { on: false, q: "", win: "all", area: "all", person: "all", data: null, rows: [], next: null, error: null, busy: false, list: null, asked: 0, at: 0 };
    const PA_NEWS_EVERY = 30000;

    const paUrl = (more) => {
      const p = new URLSearchParams();
      if (pa.q.trim()) p.set("q", pa.q.trim());
      if (pa.win !== "all") p.set("window", pa.win);
      if (pa.area !== "all") p.set("area", pa.area);
      if (pa.person !== "all") p.set("person", pa.person);
      Object.entries(more || {}).forEach(([k, v]) => p.set(k, v));
      return `/api/v1/evidence/person-actions?${p}`;
    };
    async function paRead(slot, more) {
      const res = await gcPage.fetch(slot, paUrl(more));
      if (res?.aborted) return null;
      const data = res?.ok && res.data?.data;
      if (!data || !Array.isArray(data.rows)) throw Object.assign(new Error("unread"), { status: Number(res?.status) || 0 });
      return data;
    }

    /** Who acted. An older record names only the program that saved it. */
    function paWho(row) {
      if (row.actor_name) return row.actor_name;
      if (!row.is_named) return gcTx("콘솔 사용자(이름 기록 없음)", "Console user (name not recorded)");
      const account = String(row.actor || "").replace(/^local-azure-cli:/i, "");
      return /^[0-9a-f-]{36}$/i.test(account) ? gcTx(`계정 ${account.slice(0, 8)}`, `Account ${account.slice(0, 8)}`) : account;
    }
    const paShort = (ref) => String(ref || "").split("/").filter(Boolean).pop() || "";
    const paWhat = (act) => gcT([act.what?.ko, act.what?.en]) || paShort(act.resource);
    function paTarget(row) {
      const names = [...new Set((row.acts || []).map(paWhat).filter(Boolean))];
      if (!names.length) return row.count > 1 ? gcTx(`${gcNum(row.count)}건`, `${gcNum(row.count)} records`) : "";
      return row.count > 1 ? gcTx(`${names[0]} 등 ${gcNum(row.count)}건`, `${names[0]} and more, ${gcNum(row.count)} records`) : names[0];
    }
    const paGuard = (row) => (row.is_chained ? { text: gcTx("위변조 방지", "Tamper evident"), tone: "live" } : { text: gcTx("일반 기록", "Ordinary record"), tone: "neutral" });
    const PA_GUARD_NOTE = {
      true: ["기록마다 앞 기록의 확인 값을 담아, 나중에 바뀌면 드러납니다.", "Each entry holds the check value of the one before it, so a later change shows."],
      false: ["콘솔 데이터베이스에 남은 기록입니다. 나중에 바뀌었는지 확인할 값은 없습니다.", "This record is in the database of the Console. It holds no value that would show a later change."],
    };

    function paOpen(row, trigger) {
      const one = row.acts?.[0] || {};
      const act = (a) => [paWhat(a), a.reason_hidden ? gcTx("이유는 비밀 값처럼 보여 숨김", "The reason looks like a secret and is hidden") : a.reason].filter(Boolean).join(" · ");
      const refs = [...new Set((row.acts || []).map((a) => a.resource).filter((r) => /^\/subscriptions\//i.test(r || "")))];
      const seqs = (row.acts || []).filter((a) => a.seq);
      evOpenDrawer("people", {
        id: `person-action:${row.id}`,
        title: gcT([row.title.ko, row.title.en]),
        badge: paGuard(row),
        meta: gcWhen(row.at_ms),
        summary: row.count > 1
          ? gcTx(`${paWho(row)} 님이 같은 작업을 ${gcNum(row.count)}건 했습니다.`, `${paWho(row)} did this ${gcNum(row.count)} times in a row.`)
          : gcTx(`${paWho(row)} 님이 한 작업입니다.`, `Done by ${paWho(row)}.`),
        targets: refs.slice(0, 6).map((ref) => ({ name: paShort(ref), ref, type: (ref.match(/\/providers\/([^/]+\/[^/]+)\//i) || [])[1] || "" })),
        facts: [
          [gcTx("누가", "Who"), paWho(row)],
          [gcTx("언제", "When"), row.count > 1 && row.from_ms < row.at_ms ? `${gcWhen(row.from_ms)} ~ ${gcWhen(row.at_ms)}` : gcWhen(row.at_ms)],
          [gcTx("분야", "Area"), gcT(PA_AREAS[row.area])],
          [gcTx("대상", "On"), row.count > 1 ? paTarget(row) : paWhat(one), gcTx("한 곳을 고르는 작업이 아닙니다", "This is not about one item")],
          [gcTx("남긴 이유", "Reason"), row.count > 1 ? "" : one.reason_hidden ? gcTx("비밀 값처럼 보여 숨김", "Hidden, because it looks like a secret") : one.reason, gcTx("이유를 적지 않았습니다", "No reason was given")],
          [gcTx("기록 보호", "Protection"), gcT(PA_GUARD_NOTE[Boolean(row.is_chained)])],
        ],
        sections: row.count > 1 ? [{
          title: gcTx("하나씩 보기", "One by one"),
          count: row.count > row.acts.length ? gcTx(`최근 ${gcNum(row.acts.length)}건`, `Latest ${gcNum(row.acts.length)}`) : gcTx(`${gcNum(row.count)}건`, gcNum(row.count)),
          list: row.acts.map((a) => ({ name: act(a) || gcTx("대상 기록 없음", "No target recorded"), sub: gcShort(a.at_ms), onOpen: a.seq ? (node) => openAuditSeq(a.seq, node) : undefined })),
        }] : [],
        next: { text: gcTx("할 일은 없습니다.", "Nothing needs to be done."), links: seqs.length === 1 ? [{ label: gcTx(`감사 기록 #${seqs[0].seq} 보기`, `Open audit record #${seqs[0].seq}`), onClick: () => openAuditSeq(seqs[0].seq, true) }] : [] },
        refs: [[gcTx("계정", "Account"), row.is_named ? row.actor : ""], [gcTx("기록 종류", "Record kind"), row.kind], [gcTx("기록 위치", "Stored as"), one.id], [gcTx("감사 기록 번호", "Audit record number"), seqs.map((a) => `#${a.seq}`).join(", ")], [gcTx("대상 원본", "Resource reference"), row.count > 1 ? "" : one.resource]],
        context: { entity_kind: "audit_event", event_type: row.kind, actor: paWho(row), observed_at: new Date(row.at_ms).toISOString() },
        ask: gcTx(`${gcWhen(row.at_ms)}에 ${paWho(row)} 님이 한 "${row.title.ko}" 작업을 쉽게 설명해 줘. 대상: ${paTarget(row) || "없음"}.`, `Explain in simple words what "${row.title.en}" by ${paWho(row)} at ${gcWhen(row.at_ms)} means. On: ${paTarget(row) || "none"}.`),
      }, trigger);
    }

    async function paLoad(more) {
      const turn = ++pa.asked;
      pa.at = Date.now();
      pa.busy = true;
      if (!more) pa.error = null;
      try {
        const data = await paRead("person-actions", more ? { before: pa.next } : null);
        if (!data || turn !== pa.asked) return;
        pa.rows = more ? pa.rows.concat(data.rows) : data.rows;
        pa.next = data.next;
        pa.data = data;
      } catch (err) {
        if (turn !== pa.asked) return;
        if (more || pa.data) showToast(gcTx("기록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.", "The records could not be loaded. Please try again in a moment."));
        else pa.error = err;
      } finally {
        if (turn === pa.asked) { pa.busy = false; paDraw(); }
      }
    }

    /** Every act of the current filters, page by page. */
    async function paExport(kind, btn) {
      btn.disabled = true;
      try {
        const rows = [];
        let next = null;
        do {
          const data = await paRead("person-actions:export", { each: "1", limit: "500", ...(next ? { before: next } : {}) });
          if (!data) return;
          rows.push(...data.rows);
          next = data.next;
        } while (next && rows.length < PA_EXPORT_MOST);
        if (!rows.length) { showToast(gcTx("내보낼 기록이 없습니다.", "There is nothing to export.")); return; }
        const flat = rows.map((r) => {
          const a = r.acts?.[0] || {};
          return { time: new Date(r.at_ms).toISOString(), person: paWho(r), account: r.is_named ? r.actor : "", area: gcT(PA_AREAS[r.area]), action: gcT([r.title.ko, r.title.en]), target: paWhat(a), resource: a.resource || "", reason: a.reason || "", protection: paGuard(r).text, audit_seq: a.seq || "", kind: r.kind, record: a.id || "" };
        });
        const cut = next ? gcTx(" (최근 기록만, 기간을 나누어 더 받으세요)", " (the latest only, choose a shorter time for the rest)") : "";
        const told = gcTx(`${gcNum(flat.length)}건을 내려받았습니다${cut}.`, `${gcNum(flat.length)} records downloaded${cut}.`);
        const name = `person-actions-${new Date().toISOString().slice(0, 10)}`;
        if (kind === "csv") safeExportCsvRows(Object.keys(flat[0]), flat.map((r) => Object.values(r)), `${name}.csv`, told, btn);
        else safeExportJsonl(flat, `${name}.jsonl`, told, btn);
        if (next) showToast(told);
      } catch (_err) {
        showToast(gcTx("기록을 다 읽지 못해 내려받지 않았습니다. 잠시 후 다시 시도해 주세요.", "Not all records could be read, so nothing was downloaded. Please try again in a moment."));
      } finally { btn.disabled = false; }
    }

    function paAddress(push) {
      const set = (v) => (v === "all" ? null : v);
      window.FdaiUrlState?.set({ records: pa.on ? "people" : null, q: (pa.on ? pa.q : auditState.q).trim() || null, window: set(pa.on ? pa.win : auditState.win), area: pa.on ? set(pa.area) : null, person: pa.on ? set(pa.person) : null }, { push });
    }
    function paChoose(patch) {
      Object.assign(pa, patch);
      paAddress(false);
      paLoad();
    }

    function paDraw() {
      paTabs();
      const host = document.getElementById("evPeopleHost");
      if (!pa.on || !host || !window.FdaiParts) return;
      const parts = window.FdaiParts;
      if (!pa.data) {
        host.replaceChildren(pa.error ? parts.failure(pa.error, () => { pa.error = null; paDraw(); paLoad(); }) : parts.loading(6));
        return;
      }
      if (pa.list?.lang === gcPage.en() && host.contains(pa.list.card)) { paPeople(); pa.list.refresh(); return; }
      const list = rcListCard({
        title: gcTx("사람이 한 작업", "What people did"),
        end: gcMore([
          { id: "evPeopleCsv", label: gcTx("표 (CSV) 내려받기", "Download as CSV"), surface: "download", run: (btn) => paExport("csv", btn) },
          { id: "evPeopleJsonl", label: gcTx("기록별 한 줄 (JSONL) 내려받기", "Download as JSONL"), surface: "download", run: (btn) => paExport("jsonl", btn) },
        ]),
        tools: [
          gcSearch({ id: "evPeopleSearch", label: gcTx("사람이 한 작업 검색", "Search what people did"), placeholder: gcTx("작업, 사람, 대상 검색", "Search action, person or target"), value: pa.q, onInput: (q) => paChoose({ q }) }),
          gcSelect({ id: "evPeopleWindow", label: gcTx("기간", "Time"), value: pa.win, options: Object.entries(PA_WINDOWS).map(([k, v]) => [k, gcT(v)]), onChange: (win) => paChoose({ win }) }),
          gcSelect({ id: "evPeoplePerson", label: gcTx("사람", "Person"), value: "all", options: [["all", gcTx("모든 사람", "Everyone")]], onChange: (person) => paChoose({ person }) }),
          gcButton(gcTx("새로고침", "Refresh"), () => paLoad(), { id: "evPeopleRefresh", "data-panel-refresh": "" }),
        ],
        chips: () => {
          const areas = pa.data.areas || {};
          const all = Object.values(areas).reduce((a, b) => a + b, 0);
          return [parts.chips({ label: gcTx("분야", "Area"), active: pa.area, onChange: (area) => paChoose({ area }), items: [{ key: "all", label: gcTx("전체", "All"), count: all }, ...Object.entries(PA_AREAS).filter(([key]) => areas[key] || key === pa.area).map(([key, name]) => ({ key, label: gcT(name), count: areas[key] || 0 }))] })];
        },
        draw() {
          const total = Number(pa.data.total) || 0;
          const count = gcTx(`${gcNum(total)}건`, gcNum(total));
          if (!pa.rows.length) {
            const filtered = pa.q.trim() || pa.win !== "all" || pa.area !== "all" || pa.person !== "all";
            return { count, body: [filtered
              ? rcNothing(gcTx("조건에 맞는 작업이 없습니다", "Nothing matches"), () => { document.getElementById("evPeopleSearch").value = ""; document.getElementById("evPeopleWindow").value = "all"; paChoose({ q: "", win: "all", area: "all", person: "all" }); })
              : parts.state("empty", { title: gcTx("사람이 한 작업이 아직 없습니다", "Nobody has done anything yet"), text: gcTx("알림을 확인하거나 설정을 바꾸면 여기에 남습니다.", "Checking an alert or changing a setting is recorded here.") })] };
          }
          const table = gcTable({
            id: "evPeopleTable",
            label: gcTx("사람이 한 작업 목록", "What people did"),
            columns: [gcTx("작업", "Action"), gcTx("대상", "On"), gcTx("누가", "Who"), gcTx("언제", "When"), gcTx("기록 보호", "Protection")],
            rows: pa.rows.map((r) => ({
              id: r.id,
              open: (node) => paOpen(r, node),
              cells: [gcNameCell(gcT([r.title.ko, r.title.en]), gcT(PA_AREAS[r.area])), paTarget(r) || "-", paWho(r), gcEl("time", null, gcShort(r.at_ms)), parts.badge(paGuard(r).text, paGuard(r).tone)],
            })),
          });
          const more = pa.next ? gcEl("button", { type: "button", className: "fp-more", id: "evPeopleMore", "data-action-surface": "none", on: { click: (ev) => { ev.currentTarget.disabled = true; paLoad(true); } } }, gcTx("이전 작업 더 보기", "Show earlier ones")) : null;
          return { count, body: [table, more].filter(Boolean) };
        },
        note: gcTx("같은 사람이 이어서 한 같은 작업은 한 줄로 묶습니다. 내려받은 파일에는 하나씩 들어갑니다. 설정한 값과 비밀 값은 보이지 않습니다.", "The same action done several times in a row is one line. A downloaded file lists each one. The values of settings and secrets are never shown."),
      });
      pa.list = { ...list, lang: gcPage.en() };
      host.replaceChildren(list.card);
      paPeople();
    }
    /** The people of the filter, with how much each did. The choice stays while the others change. */
    function paPeople() {
      const sel = document.getElementById("evPeoplePerson");
      if (!sel) return;
      // One person can have signed in in more than one way, and nobody can tell apart those without a name.
      const people = new Map();
      for (const p of pa.data.people || []) {
        const known = people.get(paWho(p)) || { accounts: [], count: 0 };
        people.set(paWho(p), { accounts: [...known.accounts, p.actor], count: known.count + Number(p.count || 0) });
      }
      const options = [["all", gcTx("모든 사람", "Everyone")]];
      for (const [name, { accounts, count }] of people) options.push([accounts.sort().join(","), `${name} (${gcNum(count)})`]);
      const chosen = pa.person.split(",");
      const same = options.find(([value]) => value.split(",").some((account) => chosen.includes(account)));
      if (same) pa.person = same[0];
      else options.push([pa.person, paWho({ actor: chosen[0], is_named: true })]);
      sel.replaceChildren(...options.map(([v, t]) => gcEl("option", { value: v }, t)));
      sel.value = pa.person;
    }

    function paTabs() {
      const box = document.getElementById("evRecordTabs");
      if (!box) return;
      const total = pa.data ? ` ${gcNum(pa.data.total)}` : "";
      const tab = (people, label) => gcEl("button", { type: "button", role: "tab", className: `seg-btn${pa.on === people ? " is-active" : ""}`, "aria-selected": String(pa.on === people), "data-records": people ? "people" : "log", "data-action-surface": "none", on: { click: () => paShow(people) } }, label);
      const held = box.contains(document.activeElement) ? document.activeElement.dataset.records : "";
      box.replaceChildren(tab(false, gcTx("감사 기록", "Audit log")), tab(true, gcTx("사람이 한 작업", "What people did") + total));
      if (held) box.querySelector(`[data-records="${held}"]`)?.focus();
      document.getElementById("evAuditLog").hidden = pa.on;
      document.getElementById("evPeopleHost").hidden = !pa.on;
    }
    /** The search and the period go along to the other list. */
    function paShow(people) {
      if (pa.on === people) return;
      pa.on = people;
      if (people) {
        const same = pa.q === auditState.q && pa.win === auditState.win;
        Object.assign(pa, { q: auditState.q, win: PA_WINDOWS[auditState.win] ? auditState.win : "all", list: null });
        if (!same) pa.data = null;
        paAddress(true);
        paDraw();
        if (!same || !pa.data) paLoad();
        return;
      }
      const same = pa.q === auditState.q && pa.win === auditState.win;
      auditState.q = pa.q;
      if (pa.win !== "90d") auditState.win = pa.win;
      document.getElementById("evAuditSearch").value = auditState.q;
      document.getElementById("evAuditWindow").value = auditState.win;
      paAddress(true);
      paTabs();
      if (!same) { renderAuditList(); fetchLiveAudit({ append: false }); }
    }

    function paRestore() {
      pa.on = rcParam("records") === "people";
      pa.q = rcParam("q");
      rcPick(pa, "win", Object.keys(PA_WINDOWS), "window");
      rcPick(pa, "area", Object.keys(PA_AREAS));
      pa.person = rcParam("person") || "all";
      if (!pa.on) Object.assign(pa, { area: "all", person: "all" });
    }
    /** Runs whenever the audit screen reads its records: on opening it, on going back, and with each new record. */
    async function paFollow(isNews) {
      await gcPartsReady();
      if (isNews) {
        // A reader who went further back, or who reads a record, is not moved.
        if (!pa.busy && Date.now() - pa.at > PA_NEWS_EVERY && pa.rows.length <= 50 && !window.FdaiParts.drawer.isOpen()) paLoad();
        return;
      }
      const before = paUrl();
      paRestore();
      if (paUrl() !== before) { pa.data = null; pa.rows = []; }
      pa.list = null;
      paDraw();
      paLoad();
    }
    // The number on the tab follows the search and the period of the audit log.
    document.getElementById("evAuditSearch").addEventListener("input", debounce(() => { if (!pa.on) { pa.q = auditState.q; paLoad(); } }, 400));
    document.getElementById("evAuditWindow").addEventListener("change", (ev) => { if (!pa.on) { pa.win = ev.target.value; paLoad(); } });
    document.getElementById("evAuditReset").addEventListener("click", () => { Object.assign(pa, { q: "", win: "all" }); paLoad(); });
    ["fdai:locale-change", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, paDraw));
    [window, document].forEach((target) => target.addEventListener("fdai:i18n-ready", () => { pa.list = null; paDraw(); }));
