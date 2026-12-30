// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---- the operations report: choose, look at it, download three files of the same facts ---- */
    const opr = { window: "30d", from: "", to: "", subscriptions: new Set(), audience: "security", lang: "", hide: false, known: null, data: null, failed: null, busy: false, seq: 0, stop: null, note: null };
    const OPR_URL = "/api/v1/evidence/operations-report";
    const OPR_FILES = [["xlsx", "Excel"], ["pdf", "PDF"], ["pptx", "PowerPoint"]];
    const oprLang = () => opr.lang || (gcPage.en() ? "en" : "ko");
    const oprDates = () => opr.window === "days";
    const oprReady = () => !oprDates() || Boolean(opr.from && opr.to && opr.from <= opr.to);

    function oprQuery(extra) {
      const q = new URLSearchParams({ audience: opr.audience, lang: oprLang(), names: opr.hide ? "hidden" : "shown", tz: window.fdaiTimezone?.get?.() === "UTC" ? "utc" : "kst" });
      if (oprDates()) { q.set("from", opr.from); q.set("to", opr.to); } else q.set("window", opr.window);
      if (opr.subscriptions.size) q.set("subscriptions", [...opr.subscriptions].join(","));
      Object.entries(extra || {}).forEach(([k, v]) => q.set(k, v));
      return q.toString();
    }
    /** Why there is no report: a heading and what helps. */
    function oprWhy(code, status) {
      const words = {
        core_not_configured: ["FDAI Core가 연결되지 않았습니다", "FDAI Core is not connected", "이 콘솔에 Core 주소를 설정하면 보고서를 만들 수 있습니다.", "Set the address of Core for this Console to make reports."],
        core_unreachable: ["FDAI Core가 응답하지 않습니다", "FDAI Core does not answer", "Core가 켜져 있는지 확인하고 다시 시도하세요.", "Check that Core is running and try again."],
        core_refused: ["조사 자료를 읽을 권한이 없습니다", "You cannot read the investigation", "읽기 권한이 있는 계정으로 로그인하세요.", "Sign in with an account that may read it."],
        core_unsupported: ["지금 버전의 FDAI Core에는 조사 자료가 없습니다", "This version of FDAI Core has no investigation", "FDAI를 업데이트하면 보고서를 만들 수 있습니다.", "Update FDAI to make this report."],
        core_invalid_response: ["조사 자료를 해석하지 못했습니다", "The investigation could not be read", "콘솔과 Core의 버전이 같은지 확인하세요.", "Check that the Console and Core have the same version."],
        period_in_the_future: ["아직 오지 않은 기간입니다", "This period lies ahead", "오늘까지의 날짜를 고르세요.", "Choose days up to today."],
        report_busy: ["다른 보고서를 만들고 있습니다", "Another report is being made", "잠시 후 다시 시도하세요.", "Try again in a moment."],
        report_files_differ: ["파일을 내보내지 않았습니다", "The files were not released", "세 파일의 숫자가 서로 다르거나 가려야 할 이름이 남아 있어 멈췄습니다.", "The numbers of the three files differ, or a hidden name was still readable."],
        report_facts_differ: ["조사 자료끼리 서로 맞지 않습니다", "The facts contradict each other", "맞지 않는 자료로는 보고서를 만들지 않습니다.", "No report is made from facts that contradict each other."],
      }[code];
      if (words) return { title: gcTx(words[0], words[1]), text: gcTx(words[2], words[3]) };
      return status === 401 ? { title: gcTx("로그인이 끝났습니다", "Your sign-in has ended"), text: gcTx("다시 로그인해 주세요.", "Please sign in again.") } : { title: gcTx("보고서를 만들지 못했습니다", "The report could not be made"), text: gcTx("잠시 후 다시 시도하세요.", "Try again in a moment.") };
    }
    async function oprRefusal(res) {
      const body = await res.json().catch(() => ({}));
      const code = typeof body.error === "string" ? body.error : body.error?.code;
      return Object.assign(new Error(code || `HTTP ${res.status}`), { code, status: res.status });
    }

    async function oprLoad() {
      if (!oprReady()) { oprDraw(); return; }
      const mine = ++opr.seq;
      opr.stop?.abort();
      opr.stop = new AbortController();
      Object.assign(opr, { busy: true, failed: null });
      oprDraw();
      try {
        const res = await fetch(`${OPR_URL}?${oprQuery()}`, { signal: opr.stop.signal, credentials: "same-origin", headers: { accept: "application/json" } });
        if (!res.ok) throw await oprRefusal(res);
        const data = await res.json();
        if (mine === opr.seq) opr.data = data;
      } catch (err) {
        if (mine !== opr.seq) return;
        opr.data = null;
        opr.failed = err;
      }
      if (mine !== opr.seq) return;
      opr.busy = false;
      oprDraw();
      window.FdaiParts.drawer.syncLink();
    }
    const oprSoon = debounce(oprLoad, 250);
    function oprChoose(change) {
      Object.assign(opr, change, { note: null });
      oprOptions();
      oprSoon();
    }

    async function oprDownload(kind, name, btn) {
      const label = btn.textContent;
      btn.disabled = true;
      btn.setAttribute("aria-busy", "true");
      btn.textContent = gcTx(`${name} 만드는 중`, `Making ${name}`);
      try {
        const res = await fetch(`${OPR_URL}/files/${kind}?${oprQuery({ key: opr.data.key })}`, { credentials: "same-origin" });
        if (!res.ok) throw await oprRefusal(res);
        const file = /filename="([^"]+)"/.exec(res.headers.get("content-disposition") || "")?.[1] || `fdai-report.${kind}`;
        const newer = res.headers.get("x-fdai-report-id") !== opr.data.report_id;
        downloadBlob(file, await res.blob(), gcTx(`${name} 파일을 내려받았습니다.`, `${name} file downloaded.`));
        opr.note = { tone: "done", text: newer ? gcTx(`${file} 내려받음. 그사이 자료가 새로워져 새 보고서로 만들었습니다. 다른 파일도 다시 받으세요.`, `${file} downloaded. It was made anew from newer facts. Download the other files again.`) : gcTx(`${file} 내려받음`, `${file} downloaded`) };
        if (newer) { oprLoad(); return; }
      } catch (err) {
        const why = oprWhy(err.code, err.status);
        opr.note = { tone: "error", text: `${why.title}. ${why.text}` };
      } finally {
        btn.disabled = false;
        btn.removeAttribute("aria-busy");
        btn.textContent = label;
      }
      oprNote();
    }
    async function oprKeep(btn) {
      btn.disabled = true;
      try {
        const res = await fetch(`${OPR_URL}/keep`, { method: "POST", credentials: "same-origin", headers: { "content-type": "application/json" }, body: "{}" });
        if (!res.ok) throw await oprRefusal(res);
        opr.note = { tone: "done", text: gcTx("지금 상태를 저장했습니다. 다음 보고서부터 이 상태와 비교합니다.", "The state of now is kept. The next report is compared with it.") };
      } catch (err) {
        const why = err.code === "core_unsupported"
          ? { title: gcTx("저장하지 못했습니다", "Not kept"), text: gcTx("지금 버전의 FDAI Core는 비교 기준을 저장하지 못합니다.", "This version of FDAI Core cannot keep it.") }
          : err.status === 401 || err.status === 403 ? { title: gcTx("저장하지 못했습니다", "Not kept"), text: gcTx("승인자 권한이 필요합니다.", "This needs the approver role.") } : oprWhy(err.code, err.status);
        opr.note = { tone: "error", text: `${why.title}. ${why.text}` };
      }
      btn.disabled = false;
      oprNote();
    }

    /* ---- choices ---- */
    function oprField(label, node) {
      return gcEl("label", { className: "rp-field" }, gcEl("span", null, label), node);
    }
    function oprPickText() {
      if (!opr.subscriptions.size) return gcTx("전체 구독", "All subscriptions");
      const [first] = opr.subscriptions;
      const name = (opr.known || []).find((s) => s.id === first)?.name || first;
      return opr.subscriptions.size === 1 ? name : gcTx(`${name} 외 ${opr.subscriptions.size - 1}개`, `${name} and ${opr.subscriptions.size - 1} more`);
    }
    function oprPicker() {
      const list = gcEl("div", { className: "rp-pick-list" });
      const draw = (q) => {
        const want = q.trim().toLowerCase();
        const rows = (opr.known || []).filter((s) => !want || `${s.name || ""} ${s.id}`.toLowerCase().includes(want));
        list.replaceChildren(...(rows.length ? rows.map((s) => {
          const box = gcEl("input", { type: "checkbox", value: s.id, on: { change: () => {
            if (box.checked) opr.subscriptions.add(s.id); else opr.subscriptions.delete(s.id);
            head.textContent = oprPickText();
            opr.note = null;
            oprSoon();
          } } });
          box.checked = opr.subscriptions.has(s.id);
          return gcEl("label", { className: "rp-check" }, box, gcEl("span", null, s.name || s.id));
        }) : [gcEl("p", { className: "rp-note" }, opr.known ? gcTx("맞는 구독이 없습니다.", "No subscription matches.") : gcTx("구독 이름을 읽지 못했습니다.", "The subscriptions could not be read."))]));
      };
      const head = gcEl("summary", { className: "cs-select rp-pick-head", id: "evOprSubs", "aria-label": gcTx("구독 고르기", "Choose subscriptions") }, oprPickText());
      const all = gcButton(gcTx("전체 구독", "All subscriptions"), () => { opr.subscriptions.clear(); head.textContent = oprPickText(); draw(""); oprSoon(); }, { className: "cs-btn cs-btn-sm" });
      const box = gcEl("details", { className: "rp-pick", on: {
        focusout: (ev) => { if (ev.relatedTarget && !box.contains(ev.relatedTarget)) box.open = false; },
        keydown: (ev) => { if (ev.key === "Escape" && box.open) { box.open = false; head.focus(); ev.stopPropagation(); } },
      } }, head, gcEl("div", { className: "rp-pick-pop" },
        gcSearch({ id: "evOprSubSearch", label: gcTx("구독 검색", "Search subscriptions"), placeholder: gcTx("구독 검색", "Search subscriptions"), value: "", onInput: draw }), list, all));
      draw("");
      return box;
    }
    function oprOptions() {
      const host = document.getElementById("evOprOptions");
      if (!host) return;
      const day = (key, label) => {
        const input = gcEl("input", { type: "date", className: "cs-input", "aria-label": label, value: opr[key], on: { change: () => oprChoose({ [key]: input.value }) } });
        return input;
      };
      const hide = gcEl("input", { type: "checkbox", id: "evOprHide", on: { change: () => oprChoose({ hide: hide.checked }) } });
      hide.checked = opr.hide;
      const focus = host.contains(document.activeElement) ? document.activeElement.id : "";
      host.replaceChildren(...[
        oprField(gcTx("기간", "Period"), gcSelect({ id: "evOprWindow", label: gcTx("보고서 기간", "Report period"), value: opr.window, options: [["7d", gcTx("최근 7일", "Last 7 days")], ["30d", gcTx("최근 30일", "Last 30 days")], ["90d", gcTx("최근 90일", "Last 90 days")], ["days", gcTx("날짜 지정", "Choose days")]], onChange: (v) => oprChoose({ window: v }) })),
        oprDates() ? gcEl("div", { className: "rp-field" }, gcEl("span", null, gcTx("시작일과 종료일", "First and last day")), gcEl("div", { className: "rp-days" }, day("from", gcTx("시작일", "First day")), day("to", gcTx("종료일", "Last day")))) : null,
        gcEl("div", { className: "rp-field" }, gcEl("span", null, gcTx("구독", "Subscriptions")), oprPicker()),
        oprField(gcTx("읽는 사람", "Reader"), gcSelect({ id: "evOprAudience", label: gcTx("읽는 사람", "Reader"), value: opr.audience, options: [["executive", gcTx("임원", "Executive")], ["operations", gcTx("운영자", "Operator")], ["security", gcTx("보안 담당", "Security")]], onChange: (v) => oprChoose({ audience: v }) })),
        oprField(gcTx("보고서 언어", "Report language"), gcSelect({ id: "evOprLang", label: gcTx("보고서 언어", "Report language"), value: oprLang(), options: [["ko", "한국어"], ["en", "English"]], onChange: (v) => oprChoose({ lang: v }) })),
        gcEl("label", { className: "rp-check rp-hide", title: gcTx("계정, 리소스, 구독, 주소를 번호로 바꿉니다.", "Accounts, resources, subscriptions and addresses become numbers.") }, hide, gcEl("span", null, gcTx("이름 가림 (외부 공유용)", "Hide names (for sharing)"))),
      ].filter(Boolean));
      if (focus) document.getElementById(focus)?.focus();
    }

    /* ---- preview: the same data that the PDF is drawn from ---- */
    const oprSentences = (list) => list.map((s) => ({ name: s.text, sub: [s.kind, s.refs.join(", ")].filter(Boolean).join(" · ") }));
    const oprWho = (a) => (a.owner === "-" ? "" : `${opr.data.report.labels.owner}: ${a.owner}`);
    const oprDue = (a) => (a.due ? `${opr.data.report.labels.due}: ${[a.due, a.left].filter(Boolean).join(" · ")}` : a.left);
    function oprOpenFinding(f, trigger) {
      const r = opr.data.report;
      const why = r.reasons.find((x) => x.id === f.id);
      const todo = r.actions.filter((a) => a.findings.includes(f.id));
      return rpOpen({
        id: f.id, title: f.title, badge: { text: `${f.priority.code} · ${f.verdict}`, tone: f.priority.code === "P1" ? "sec" : "neutral" }, summary: f.plain,
        facts: [[gcTx("판정", "Verdict"), f.verdict], [gcTx("지난번 대비", "Change"), f.change], [gcTx("보고서", "Report"), r.report_id]],
        next: todo.length ? { text: todo[0].title, links: [] } : null,
        sections: [
          { title: gcTx("조치", "Actions"), count: gcNum(todo.length), list: todo.map((a) => ({ name: a.title, sub: [oprWho(a), oprDue(a), a.seen].filter(Boolean).join(" · "), badge: { text: a.state, tone: a.alarm || a.late ? "sec" : "neutral" } })), empty: gcTx("정해진 조치가 없습니다.", "No action is set.") },
          why ? { title: gcTx("판단 근거", "Reasons and records"), list: oprSentences(why.sentences) } : null,
        ].filter(Boolean),
        refs: [["ID", f.id]],
      }, trigger);
    }
    const oprZone = () => (window.fdaiTimezone?.get?.() === "UTC" ? "UTC" : "Asia/Seoul");
    /** Who does it until when. Core keeps it apart from what the records prove. */
    function oprEntry(a) {
      const was = opr.data.entered?.[a.id];
      if (!was || was.proven) return null;
      const said = gcEl("p", { className: "rp-note", role: "status" });
      const owner = gcEl("input", { type: "text", className: "cs-input", id: "evOprOwner", maxlength: "120", value: was.owner, placeholder: gcTx("이름 또는 이메일", "Name or email"), "data-person-search": "label", autocomplete: "off" });
      const due = gcEl("input", { type: "date", className: "cs-input", id: "evOprDue", value: was.due_ms ? new Date(was.due_ms).toLocaleDateString("sv-SE", { timeZone: oprZone() }) : "" });
      const done = gcEl("input", { type: "checkbox", id: "evOprDone" });
      done.checked = was.reported_done;
      const save = gcButton(gcTx("저장", "Save"), async () => {
        save.disabled = true;
        said.textContent = "";
        try {
          // Noon keeps the same day in both time zones of the report.
          const due_ms = due.value ? Date.parse(`${due.value}T12:00:00${oprZone() === "UTC" ? "Z" : "+09:00"}`) : null;
          const res = await fetch(`${OPR_URL}/steps`, { method: "POST", credentials: "same-origin", headers: { "content-type": "application/json" }, body: JSON.stringify({ case_id: was.case_id, step: was.step, owner: owner.value.trim(), due_ms, reported_done: done.checked }) });
          if (!res.ok) throw await oprRefusal(res);
          await oprLoad();
          const now = opr.data?.report.actions.find((x) => x.id === a.id);
          if (now && window.FdaiParts.drawer.isOpen()) oprOpenAction(now, null, gcTx("저장했습니다.", "Saved."));
        } catch (err) {
          const why = err.status === 401 || err.status === 403 ? { title: gcTx("저장할 권한이 없습니다", "You may not save this"), text: gcTx("운영자 권한이 있는 계정으로 로그인하세요.", "Sign in with an operator account.") }
            : err.code === "core_unsupported" ? { title: gcTx("저장하지 못했습니다", "Not saved"), text: gcTx("새로고침한 뒤 다시 시도하세요.", "Refresh and try again.") } : { ...oprWhy(err.code, err.status), title: gcTx("저장하지 못했습니다", "Not saved") };
          said.textContent = `${why.title}. ${why.text}`;
          save.disabled = false;
        }
      }, { className: "cs-btn cs-btn-accent", id: "evOprSave" });
      return gcEl("div", { className: "rp-entry" },
        oprField(gcTx("담당", "Owner"), owner), oprField(gcTx("기한", "Due"), due),
        gcEl("label", { className: "rp-check", title: gcTx("기록에서 확인될 때까지는 완료로 세지 않습니다.", "It counts as done once a record proves it.") }, done, gcEl("span", null, gcTx("완료했다고 보고", "Report as done"))), save, said);
    }
    function oprNext(a) {
      const was = opr.data.entered?.[a.id];
      if (!was || was.proven) return was ? null : undefined;
      return { links: [], text: was.reported_done ? gcTx("완료를 보여 주는 기록이 아직 없습니다. 조치가 끝났는지 다시 확인하세요.", "No record shows the end yet. Check again that it is done.")
        : !was.owner || !was.due_ms ? gcTx("담당과 기한을 정하세요.", "Set the owner and the due date.") : gcTx("조치를 마치면 완료했다고 보고하세요.", "Report it as done when it is finished.") };
    }
    function oprOpenAction(a, trigger, note) {
      const foot = oprEntry(a);
      if (foot && note) foot.lastChild.textContent = note;
      return rpOpen({
        foot,
        id: a.id, title: a.title, badge: { text: a.state, tone: a.alarm || a.late ? "sec" : "neutral" },
        facts: [[gcTx("담당", "Owner"), a.owner], [gcTx("기한", "Due"), [a.due, a.left].filter(Boolean).join(" · "), gcTx("기한 없음", "No due date")], [gcTx("확인 결과", "What the check saw"), a.seen, gcTx("기록 없음", "No record")]],
        sections: [{ title: gcTx("관련 위험", "Related risks"), list: opr.data.report.findings.filter((f) => a.findings.includes(f.id)).map((f) => ({ name: f.title, sub: `${f.id} · ${f.verdict}` })) }],
        next: oprNext(a), refs: [["ID", a.id], [gcTx("근거", "Records"), a.refs.join(", ")]],
      }, trigger);
    }
    function oprOpenIncident(i, trigger) {
      return rpOpen({
        title: i.title, summary: i.timing || "",
        facts: i.questions.map((q) => [q.question, q.fact]),
        flow: i.steps.map((s) => ({ title: s.title, text: [s.label, s.detail, s.refs.join(", ")].filter(Boolean).join(" · "), time: s.at })),
        sections: [{ title: gcTx("판단과 한계", "Judgement and limits"), list: i.questions.map((q) => ({ name: q.judgement, sub: q.limit })) }],
      }, trigger);
    }
    /** Opens what a shared address names. False until the report is there. */
    function oprOpenById(id) {
      const r = opr.data?.report;
      const f = r?.findings.find((x) => x.id === id);
      const a = r?.actions.find((x) => x.id === id);
      return f ? oprOpenFinding(f) : a ? oprOpenAction(a) : false;
    }
    function oprTrend(r) {
      const top = Math.max(1, ...r.trend.map((t) => t.total));
      const bars = r.trend.map((t) => gcEl("div", { className: "rp-bar" },
        gcEl("span", { className: "rp-bar-name" }, t.label),
        gcEl("span", { className: "rp-bar-line" }, t.values.map((v, i) => (v ? gcEl("i", { className: `is-p${i + 1}`, style: `width:${(v / top) * 100}%`, title: `${r.priorities[i].code} ${v}` }) : null))),
        gcEl("strong", null, gcNum(t.total))));
      return gcEl("div", { className: "rp-bars" }, bars, gcEl("p", { className: "rp-keys" }, r.priorities.map((p, i) => gcEl("span", null, gcEl("i", { className: `is-p${i + 1}`, "aria-hidden": "true" }), `${p.code} ${p.meaning}`))));
    }
    function oprPreview(r) {
      const parts = window.FdaiParts;
      const L = r.labels;
      const open = r.findings.filter((f) => f.open);
      const mark = (text, bad) => parts.badge(text, bad ? "sec" : "neutral");
      const card = (title, count, body, note) => parts.card({ title, count, body: [note ? gcEl("p", { className: "rp-note rp-pad" }, note) : null, ...[].concat(body)].filter(Boolean) });
      const pairs = (rows) => gcEl("dl", { className: "rp-pairs" }, rows.flatMap(([name, text]) => [gcEl("dt", null, name), gcEl("dd", null, text)]));
      const numbers = parts.figures(r.cards);
      return [
        r.lead ? gcEl("section", { className: "fp-card rp-lead", "aria-label": L.first }, gcEl("span", null, L.first), gcEl("p", null, r.lead)) : null,
        numbers,
        gcEl("div", { className: "rp-two" },
          card(L.lines, "", pairs(r.headlines.slice(1).map((h) => [h.title, h.text]))),
          r.trend.length ? card(L.trend, "", oprTrend(r)) : null),
        card(L.risks, gcNum(open.length), parts.list(open.map((f) => ({ badge: mark(f.priority.code, f.priority.code === "P1"), title: f.title, sub: f.plain, end: f.verdict, onOpen: (n) => oprOpenFinding(f, n) })), { empty: gcTx("남은 위험이 없습니다", "No open risk"), page: 10 })),
        r.incidents.length ? card(L.timeline, gcNum(r.incidents.length), parts.list(r.incidents.map((i) => ({ title: i.title, sub: i.steps[0] ? `${i.steps[0].at} ${i.steps[0].title}` : "", end: gcTx(`${i.steps.length}단계`, `${i.steps.length} steps`), onOpen: (n) => oprOpenIncident(i, n) })))) : null,
        card(L.actions, gcNum(r.actions.length), parts.list(r.actions.map((a) => ({ badge: mark(a.state, a.alarm || a.late), title: a.title, sub: [oprWho(a), oprDue(a)].filter(Boolean).join(" · "), onOpen: (n) => oprOpenAction(a, n) })), { empty: gcTx("정해진 조치가 없습니다", "No action is set"), page: 10 }), r.actions.length ? r.actions_note : ""),
        r.corrections.length ? card(L.corrections, gcNum(r.corrections.length), pairs(r.corrections.map((c) => [c.title, `${c.from} → ${c.to}. ${c.reasons.map((s) => s.text).join(" ")}`]))) : null,
        card(L.empty, gcNum(r.gaps.length), r.gaps.length ? pairs(r.gaps.map((g) => [g.name, g.reason])) : parts.state("empty", { title: gcTx("비어 있는 항목이 없습니다", "Nothing is empty") })),
        card(L.limits, gcNum(r.sources.filter((s) => s.gap).length), r.sources.some((s) => s.gap) ? pairs(r.sources.filter((s) => s.gap).map((s) => [`${s.name} (${s.coverage})`, s.gap])) : parts.state("empty", { title: gcTx("모든 자료를 확인했습니다", "Every source was read") })),
      ].filter(Boolean);
    }
    function oprNote() {
      const bar = document.getElementById("evOprNote");
      if (!bar) return;
      bar.hidden = !opr.note;
      bar.textContent = opr.note?.text || "";
      bar.className = `rp-status is-${opr.note?.tone || "done"}`;
    }
    function oprDraw() {
      const host = document.getElementById("evOprBody");
      const parts = window.FdaiParts;
      if (!host || !parts) return;
      const ready = Boolean(opr.data) && !opr.busy && oprReady();
      const r = opr.data?.report;
      const files = OPR_FILES.map(([kind, name]) => {
        const btn = gcButton(gcTx(`${name} 내려받기`, `Download ${name}`), (b) => oprDownload(kind, name, b), { className: "cs-btn cs-btn-accent", id: `evOpr-${kind}`, "data-action-surface": "download" });
        btn.disabled = !ready;
        return btn;
      });
      const keep = gcButton(gcTx("비교 기준으로 저장", "Keep for comparison"), oprKeep, { id: "evOprKeep", title: gcTx("다음 보고서에서 지금 상태와 달라진 점을 보여 줍니다.", "The next report shows what changed since now.") });
      keep.disabled = !ready;
      document.getElementById("evOprHead")?.replaceChildren(
        gcEl("div", { className: "rp-head-copy" }, gcEl("h2", null, r && !opr.failed ? r.title : gcTx("운영·보안 보고서", "Operations and security report")),
          gcEl("p", null, ready ? [r.report_id, r.subtitle, r.mark].filter(Boolean).join("  ·  ") : "")),
        gcEl("div", { className: "rp-head-actions", role: "toolbar", "aria-label": gcTx("보고서 내려받기", "Download the report") }, files, keep));
      oprNote();
      host.setAttribute("aria-busy", String(opr.busy));
      if (!oprReady()) host.replaceChildren(gcEl("section", { className: "fp-card" }, parts.state("empty", { title: gcTx("시작일과 종료일을 고르세요", "Choose the first and the last day") })));
      else if (opr.busy) host.replaceChildren(gcEl("section", { className: "fp-card" }, parts.loading(5, gcTx("보고서를 만들고 있습니다", "Making the report"))));
      else if (opr.failed) host.replaceChildren(gcEl("section", { className: "fp-card" }, parts.state("error", { ...oprWhy(opr.failed.code, opr.failed.status), onRetry: oprLoad })));
      else if (r) host.replaceChildren(...oprPreview(r));
    }
    async function oprStart() {
      if (opr.started || !window.FdaiParts || !document.getElementById("evOprBody")) return;
      opr.started = true;
      window.FdaiParts.drawer.onLink("reports", oprOpenById);
      oprOptions();
      oprLoad();
      try {
        const known = await window.FdaiParts.fetchJson("/api/v1/overview/subscriptions");
        opr.known = known.subscriptions.filter((s) => s.id).sort((a, b) => String(a.name || a.id).localeCompare(String(b.name || b.id)));
      } catch (err) {
        window.__fdaiReportDiag?.("operations-report-subscriptions", err);
      }
      oprOptions();
    }
    // The report is made once its tab is open, not while another panel of this page is read.
    window.addEventListener("DOMContentLoaded", () => {
      const tab = document.getElementById("evOpsReport");
      const panel = tab?.closest(".panel-view");
      const seen = () => { if (tab && !tab.hidden && !panel.hidden) oprStart(); };
      if (panel) [tab, panel].forEach((node) => new MutationObserver(seen).observe(node, { attributes: true, attributeFilter: ["hidden"] }));
      seen();
    });
    window.addEventListener("fdai:locale-change", () => { if (opr.started) { oprOptions(); if (opr.lang) oprDraw(); else oprLoad(); } });
    window.addEventListener("fdai:timezone-change", () => { if (opr.started) oprLoad(); });
