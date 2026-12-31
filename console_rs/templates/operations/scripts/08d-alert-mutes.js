// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- MUTING ALERT MESSAGES FOR A WHILE ---------------- */
    // The form opens under a piece of work and counts, from the alerts of the last seven days, what would
    // have been kept back. The server decides which kinds nobody may mute and which places are production.
    const AQ_MUTES_URL = "/api/v1/operations/alert-mutes";
    const AQ_HOUR = 3600000;
    /** A mute that takes longer leaves out critical alerts, and none takes longer than a week. */
    const AQ_MUTE_CRITICAL_MS = 24 * AQ_HOUR;
    /** Core looks at the mutes about once a minute. */
    const AQ_MUTE_LATE_MS = 5 * 60000;
    let aqMutes = null;
    let aqMutesFailed = null;
    let aqMutesRead = false;
    let aqMutesAsked = 0;
    let aqMuteForm = null;

    async function readAlertMutes() {
      const asked = ++aqMutesAsked;
      aqMutesRead = true;
      let got = null;
      let failed = null;
      try {
        got = await window.FdaiParts.fetchJson(AQ_MUTES_URL);
        if (got?.measurement_status !== "measured") failed = new Error(got?.reason || "not measured");
      } catch (err) {
        failed = err;
      }
      if (asked !== aqMutesAsked) return;
      aqMutesFailed = failed;
      aqMutes = failed ? null : aqList(got.mutes);
      // A form with unsaved choices stays as it is.
      if (!aqMuteForm || aqListView === "muted") renderOpsAlerts();
      // The confirmed installations stand below the mutes. Without them the mutes stay readable.
      const had = JSON.stringify(aqOther);
      await readOtherInstallations().catch(() => null);
      if (aqListView === "muted" && JSON.stringify(aqOther) !== had) renderOpsAlerts();
    }

    const aqMuteIsOn = (m) => m.is_on && Number(m.until) * 1000 > Date.now();
    const aqMutesOn = () => aqMutes?.filter(aqMuteIsOn);
    const aqMuteHolds = (m, a) => (m.name_start ? a.group.startsWith(m.name_start) : aqList(m.places).includes(a.place));
    /** How much of what may be muted in this work is muted: "all", "some", or nothing. */
    function aqMuteOf(w) {
      const on = aqMutesOn()?.filter((m) => m.account === w.account_key) || [];
      const open = w.items.filter((a) => a.canMute);
      const off = open.filter((a) => on.some((m) => aqList(m.kinds).includes(a.kind) && aqMuteHolds(m, a)));
      return off.length ? (off.length === open.length ? "all" : "some") : "";
    }

    function aqShowMuted() {
      aqListView = "muted";
      aqListChosen = true;
      renderOpsAlerts();
      document.querySelector('[data-aq-list="muted"]')?.focus();
    }

    function aqMuteControl(w) {
      if (!w.items.some((a) => a.canMute)) {
        return w.items.some((a) => a.muteBlocked === "production")
          ? [domEl("small", { className: "aqm-no", attrs: { "data-aq-mute-blocked": w.id }, text: opsTx("운영 그룹의 알림은 끌 수 없음", "Alerts of production cannot be muted") })] : [];
      }
      const muted = aqMuteOf(w);
      const badge = muted ? [aqWorkButton(muted === "all" ? opsTx("꺼 둠", "Muted") : opsTx("일부 꺼 둠", "Partly muted"), "quiet", { "data-aq-muted": w.id }, aqShowMuted)] : [];
      if (muted === "all") return badge;
      const isOpen = aqMuteForm?.work === w.id;
      return [...badge, aqWorkButton(muted ? opsTx("더 끄기", "Mute more") : opsTx("잠시 끄기", "Mute for now"), "quiet", { "aria-expanded": String(isOpen), "data-aq-mute": w.id }, () => (isOpen ? closeMuteForm(w.id) : openMuteForm(w)))];
    }

    function closeMuteForm(id) {
      aqMuteForm = null;
      renderOpsAlerts();
      document.querySelector(`[data-aq-mute="${CSS.escape(id)}"]`)?.focus();
    }

    /** `start` holds what a suggestion proposes: a start of names, or one kind. The person can change it. */
    async function openMuteForm(w, start = {}) {
      const f = { work: w.id, w, out: new Set(), place: "these", until: "am", data: null, failed: null };
      aqMuteForm = f;
      renderOpsAlerts();
      try {
        f.data = await window.FdaiParts.fetchJson(`${AQ_MUTES_URL}/preview?alert=${encodeURIComponent(w.items.find((a) => a.canMute).id)}`);
        f.places = aqMutePlaces(f, start.place);
        if (f.places.some((p) => p.key === start.place)) f.place = start.place;
        if (start.kind) f.data.rows.filter((r) => r.kind !== start.kind).forEach((r) => f.out.add(r.kind));
      } catch (err) {
        f.failed = err;
      }
      if (aqMuteForm !== f) return;
      renderOpsAlerts();
      const form = document.querySelector(".aqm-form");
      form?.scrollIntoView({ block: "nearest", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
      form?.querySelector("button, input")?.focus({ preventScroll: true });
    }

    /** The places of this work, and starts of names that also cover the next test. */
    function aqMutePlaces(f, wanted) {
      const mine = new Set(f.w.items.filter((a) => a.canMute).map((a) => a.place));
      const open = f.data.rows.filter((r) => r.can_mute && mine.has(r.place));
      const these = new Set(open.map((r) => r.place));
      const groups = new Set(f.w.items.map((a) => a.group).filter(Boolean));
      const starts = [];
      aqList(f.data.name_starts).filter((s) => Array.from(groups).some((g) => g.startsWith(s.start))).forEach((s) => {
        if (starts.length < 2 && (s.start === wanted || !starts.some((x) => x.groups === s.groups))) starts.push(s);
      });
      const n = these.size;
      const hasGroups = open.some((r) => r.group);
      return [
        { key: "these", label: hasGroups ? opsTx(`이 작업의 ${n.toLocaleString()}곳만`, n === 1 ? "Only the place of this work" : `Only the ${n.toLocaleString()} places of this work`) : opsTx("이 알림의 리소스만", "Only these resources"), holds: (r) => mine.has(r.place), body: { places: Array.from(these) } },
        ...starts.map((s) => ({ key: s.start, label: opsTx(`이름이 ${s.start}로 시작하는 곳`, `Names that start with ${s.start}`), holds: (r) => r.group.startsWith(s.start), body: { name_start: s.start } })),
      ];
    }

    function aqMuteTimes() {
      const now = Date.now();
      const nine = chgZoneMs(`${chgLocal(now).slice(0, 10)}T09:00`);
      const isToday = nine - now > 2 * 60000;
      return [
        { key: "3h", label: opsTx("3시간", "3 hours"), act: opsTx("3시간 동안 끄기", "Mute for 3 hours"), at: now + 3 * AQ_HOUR },
        isToday ? { key: "am", label: opsTx("오늘 09:00까지", "Until 09:00 today"), act: opsTx("오늘 09:00까지 끄기", "Mute until 09:00 today"), at: nine }
          : { key: "am", label: opsTx("내일 09:00까지", "Until 09:00 tomorrow"), act: opsTx("내일 09:00까지 끄기", "Mute until 09:00 tomorrow"), at: chgZoneMs(`${chgLocal(now + 24 * AQ_HOUR).slice(0, 10)}T09:00`) },
        { key: "7d", label: opsTx("7일", "7 days"), act: opsTx("7일 동안 끄기", "Mute for 7 days"), at: now + 7 * 24 * AQ_HOUR },
      ];
    }

    const aqSum = (rows) => rows.reduce((n, r) => n + r.n, 0);

    /** Rows of the preview by kind, the largest first. */
    function aqMuteKinds(rows) {
      const kinds = new Map();
      rows.forEach((r) => kinds.set(r.kind, [...(kinds.get(r.kind) || []), r]));
      return Array.from(kinds, ([kind, own]) => ({ kind, name: aqKindName(kind), rows: own, n: aqSum(own) })).sort((x, y) => y.n - x.n || x.name.localeCompare(y.name));
    }

    function aqMuteReach(f, place, long) {
      const hit = f.data.rows.filter(place.holds);
      const isOff = (r) => r.can_mute && !f.out.has(r.kind) && !(long && r.severity === "critical");
      return { all: aqSum(f.data.rows), hit, off: hit.filter(isOff), told: hit.filter((r) => !isOff(r)), open: hit.filter((r) => r.can_mute) };
    }

    const aqFold = (f, key, text, rows) => {
      const box = domEl("details", { className: "aqm-cover" }, domEl("summary", { text }), domEl("ul", null, ...rows));
      if (f) {
        box.open = Boolean(f[key]);
        box.addEventListener("toggle", () => { f[key] = box.open; });
      }
      return box;
    };

    /** The name and icon of a resource group, a subscription, or a resource outside a group. */
    function aqMutePlace(path) {
      const name = path.split("/").pop();
      if (/^scope-[^/]+\/resource-group\/[^/]+$/.test(path)) return aqPlace(AQ_PLACE.group, name);
      if (/^scope-[^/]+$/.test(path)) return aqPlace(AQ_PLACE.sub, window.fdaiSubscriptionName?.(path) || opsTx("이름 확인 안 된 구독", "Subscription without a known name"));
      return window.FdaiParts.resource({ name, icon: iconForResourceType(path), ref: path });
    }

    /** The places in reach, with the production ones that are left out. */
    function aqMuteCover(f, hit) {
      const places = new Map();
      hit.filter((r) => r.place && (r.can_mute || r.production)).forEach((r) => {
        const g = places.get(r.place) || { path: r.place, group: r.group, out: r.production, n: 0 };
        g.n += r.n;
        places.set(r.place, g);
      });
      if (!places.size) return null;
      const rows = Array.from(places.values()).sort((x, y) => x.out - y.out || Boolean(y.group) - Boolean(x.group) || y.n - x.n);
      const out = rows.filter((g) => g.out).length;
      const n = rows.filter((g) => g.group && !g.out).length;
      const other = rows.length - out - n;
      return aqFold(f, "cover", [
        n ? opsTx(`리소스 그룹 ${n.toLocaleString()}곳`, `${n.toLocaleString()} resource ${n === 1 ? "group" : "groups"}`) : "",
        other ? opsTx(`그 밖의 대상 ${other.toLocaleString()}곳`, `${other.toLocaleString()} other ${other === 1 ? "target" : "targets"}`) : "",
        out ? opsTx(`운영 ${out.toLocaleString()}곳은 뺌`, `${out.toLocaleString()} production left out`) : "",
      ].filter(Boolean).join(" · "),
        rows.map((g) => domEl("li", { className: g.out ? "is-out" : "" }, aqMutePlace(g.path), g.out ? window.FdaiParts.badge(opsTx("운영이라 뺌", "Production, left out"), "sre") : domEl("span", { text: aqItems(g.n) }))));
    }

    /** Draws the form again and puts the focus back on the control that was used. */
    function aqMuteChange(f, change) {
      change();
      const used = document.activeElement;
      const key = used?.dataset?.aqmKey || used?.textContent;
      renderOpsAlerts();
      const again = Array.from(document.querySelectorAll(".aqm-form button, .aqm-form input")).find((x) => (x.dataset.aqmKey || x.textContent) === key);
      again?.focus({ preventScroll: true });
    }

    function aqMuteFormFor(w) {
      const f = aqMuteForm;
      if (f?.work !== w.id) return null;
      const box = (...kids) => domEl("div", { className: "aqm-form", attrs: { role: "group", "aria-label": opsTx("알림 잠시 끄기", "Mute alerts for a while") } }, ...kids);
      const cancel = aqWorkButton(opsTx("취소", "Cancel"), "quiet", {}, () => closeMuteForm(w.id));
      if (f.failed) {
        const uncertain = f.failed.status === 409;
        return box(domEl("div", { className: "aqm-wide" }, uncertain
          ? window.FdaiParts.state("empty", { title: opsTx("이 작업은 끌 수 없습니다", "This work cannot be muted"), text: opsTx("누가 한 일인지 확실하지 않아 계속 알립니다.", "It is not certain who did this, so it is still told.") })
          : window.FdaiParts.failure(f.failed, () => openMuteForm(w)), cancel));
      }
      if (!f.data) return box(domEl("div", { className: "aqm-wide" }, window.FdaiParts.loading(4, opsTx("지난 7일의 알림을 세는 중", "Counting the alerts of the last 7 days"))));
      const place = f.places.find((p) => p.key === f.place) || f.places[0];
      const times = aqMuteTimes();
      const time = times.find((t) => t.key === f.until) || times[0];
      const long = time.at - Date.now() > AQ_MUTE_CRITICAL_MS;
      const reach = aqMuteReach(f, place, long);
      const kinds = aqMuteKinds(reach.open);
      const field = (name, ...kids) => domEl("div", { className: "aqm-field" }, domEl("b", { text: name }), domEl("div", null, ...kids));
      const pick = (label, items, active, on) => window.FdaiParts.chips({ label, active, items: items.map(({ key, label: text }) => ({ key, label: text })), onChange: (key) => aqMuteChange(f, () => on(key)) });
      const shown = f.all || kinds.length <= 7 ? kinds : kinds.slice(0, 6);
      const checks = shown.map((k) => {
        const held = k.rows.filter((r) => !(long && r.severity === "critical"));
        const over = !held.length;
        const check = domEl("input", { type: "checkbox", attrs: { "data-aqm-key": k.kind }, on: { change: () => aqMuteChange(f, () => (check.checked ? f.out.delete(k.kind) : f.out.add(k.kind))) } });
        check.checked = !over && !f.out.has(k.kind);
        check.disabled = over;
        return domEl("label", { className: over ? "is-over" : "" }, check, domEl("span", { text: k.name }), domEl("span", { text: over ? opsTx("긴급은 하루까지", "Critical: one day at most") : aqItems(aqSum(held)) }));
      });
      const hidden = kinds.slice(shown.length);
      const more = hidden.length ? aqWorkButton(opsTx(`나머지 ${hidden.length}종류 보기 (${aqItems(aqSum(hidden))})`, `Show ${hidden.length} more kinds (${aqItems(aqSum(hidden))})`), "quiet", {}, () => { f.all = true; renderOpsAlerts(); }) : null;
      const after = reach.all - aqSum(reach.off);
      const bar = (cls, name, n) => domEl("div", { className: `aqm-cmp ${cls}` }, domEl("span", { text: name }), domEl("span", null, domEl("i", { style: `width:${reach.all ? Math.round((n / reach.all) * 100) : 0}%` })), domEl("b", { text: n.toLocaleString() }));
      const told = aqMuteKinds(reach.told);
      const name = aqAccountName(f.data);
      const save = aqWorkButton(time.act, "main", { "data-aq-mute-save": w.id }, (ev) => saveAlertMute(f, { kinds: Array.from(new Set(reach.off.map((r) => r.kind))), until: Math.floor(time.at / 1000), ...place.body }, time.at, ev.currentTarget));
      save.disabled = !reach.off.length;
      return box(
        domEl("div", null,
          field(opsTx("누가", "Who"), domEl("p", { text: w.by === "system" ? aqKindName(w.category) : opsTx(`${name} 계정이 한 일만`, `Only what ${name} does`) }),
            domEl("p", { className: "is-soft", text: w.by === "system" ? opsTx("시스템이 찾은 이 종류의 문제만 끕니다.", "Only this kind of problem found by the system is muted.") : opsTx("다른 사람이 같은 일을 하면 그대로 알립니다.", "The same act by anybody else is still told.") })),
          field(opsTx("어디서", "Where"), pick(opsTx("범위", "Range"), f.places, place.key, (key) => { f.place = key; f.out.clear(); }), aqMuteCover(f, reach.hit)),
          field(opsTx("언제까지", "Until"), pick(opsTx("기간", "Time"), times, time.key, (key) => { f.until = key; })),
          field(opsTx("끌 알림", "Mute"), kinds.length ? domEl("div", { className: "aqm-checks" }, ...checks, more) : domEl("p", { text: opsTx("지난 7일 동안 이 범위에서 끌 수 있는 알림이 없었습니다.", "In the last 7 days nothing here could be muted.") }))),
        domEl("aside", { className: "aqm-pre" },
          domEl("h4", { text: opsTx("지난 7일 동안 꺼 두었다면", "If it had been on for the last 7 days") }),
          bar("", opsTx("지금", "Now"), reach.all), bar("is-after", opsTx("끈 뒤", "After"), after),
          domEl("h4", { className: "is-next", text: opsTx(`이 범위에서 계속 알리는 것 ${aqItems(aqSum(reach.told))}`, `Still told in this range: ${aqItems(aqSum(reach.told))}`) }),
          told.length ? domEl("ul", { className: "aqm-keep" }, ...told.slice(0, told.length > 5 ? 4 : 5).map((k) => domEl("li", null, domEl("span", { text: k.name }), domEl("span", { text: aqItems(k.n) }))),
            told.length > 5 ? domEl("li", null, domEl("span", { text: opsTx(`그 밖의 ${told.length - 4}종류`, `${told.length - 4} more kinds`) }), domEl("span", { text: aqItems(told.slice(4).reduce((n, k) => n + k.n, 0)) })) : null) : null,
          domEl("p", { text: opsTx("끄는 동안에도 탐지와 기록은 계속합니다. 끝나면 한 번 알리고, 열린 포트처럼 남아 있는 위험은 따로 알립니다.", "Detection and records go on. You are told once when it ends, and also about a risk that is still there, such as an open port.") }),
          domEl("div", { className: "aqm-go" }, save, cancel)));
    }

    const aqAccountName = (who) => (who.account_named ? who.account : `ID ${who.account}`);

    const AQ_MUTE_ERRORS = {
      db_writes_disabled: ["이 콘솔은 읽기 전용이라 바꾸지 못했습니다. 관리자에게 쓰기 설정을 요청하세요.", "Not changed, because this Console is read-only. Ask an administrator to allow writes."],
      operator_authentication_required: ["로그인이 필요합니다. 다시 로그인한 뒤 시도하세요.", "Sign in again, then try once more."],
      too_many_mutes: ["꺼 둔 알림이 50개라 더 끌 수 없습니다. 먼저 다른 것을 다시 켜세요.", "50 mutes are on already. End another one first."],
      kind_must_be_told: ["끌 수 없는 알림이 들어 있어 저장하지 않았습니다.", "Not saved, because one of the alerts must always be told."],
      mute_already_over: ["이미 다시 켜진 알림입니다.", "These alerts are on again already."],
      signed_in_person_required: ["누가 확인했는지 남겨야 하므로 내 계정으로 로그인한 뒤 시도하세요.", "Sign in with your own account first, because the record names who confirmed it."],
      owner_role_required: ["소유자만 바꿀 수 있습니다.", "Only an Owner can change this."],
      installation_not_seen: ["이 설치의 기록이 더 이상 없어 확인하지 못했습니다.", "Not confirmed, because there is no record of this installation any more."],
      confirmation_already_over: ["이미 취소되었거나 끝난 확인입니다.", "This confirmation is over already."],
      network: ["연결 문제로 저장하지 못했습니다. 다시 시도하세요.", "Not saved, because the connection failed. Try again."],
    };
    const AQ_MUTE_CHANGED = ["그 사이 기록이나 리소스가 바뀌어 저장하지 않았습니다. 창을 닫고 다시 열어 확인하세요.", "Not saved, because the records changed in the meantime. Close the form and open it again."];

    /** Sends one change. The answer, or `null` after the person was told why it failed. */
    async function aqMuteSend(url, body) {
      let answer = null;
      let status = 0;
      try {
        const resp = await fetch(url, { method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json" }, body: JSON.stringify(body) });
        status = resp.status;
        answer = await resp.json().catch(() => ({}));
        if (resp.ok && answer.saved) return answer;
      } catch (_err) {
        answer = { error: "network" };
      }
      const known = AQ_MUTE_ERRORS[answer.error] || (status === 409 || status === 400 ? AQ_MUTE_CHANGED : null);
      window.fdaiShowToast(known ? opsTx(...known) : opsTx(`바꾸지 못했습니다: ${answer.error || status}`, `Not changed: ${answer.error || status}`));
      return null;
    }

    async function saveAlertMute(f, what, until, button) {
      button.disabled = true;
      const saved = await aqMuteSend(AQ_MUTES_URL, { alert_id: f.w.items.find((a) => a.canMute).id, ...what });
      if (!saved) {
        button.disabled = false;
        return;
      }
      aqMuteForm = null;
      const at = aqClock(until);
      offerUndo(opsTx(`${at.day} ${at.time}까지 알림을 껐습니다.`, `Muted until ${at.day} ${at.time}.`), (undo) => endAlertMute(saved.mute.id, undo));
      readAlertEffect();
      await readAlertMutes();
      document.querySelector(`[data-aq-muted="${CSS.escape(f.work)}"]`)?.focus({ preventScroll: true });
    }

    async function endAlertMute(id, button) {
      button.disabled = true;
      const done = await aqMuteSend(`${AQ_MUTES_URL}/end`, { id });
      if (!done) button.disabled = false;
      else window.fdaiShowToast(opsTx("알림을 다시 켰습니다.", "Alerts are on again."));
      readAlertEffect();
      await readAlertMutes();
    }

    /** The name of a person. An ID that nobody can read is not shown as if it were a name. */
    function aqMutePerson(m, field) {
      const who = String(m[`${field}_name`] || m[field] || "").replace(/^local-azure-cli:/, "").split("@")[0];
      return !who || /^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(who) ? opsTx("이름 확인 안 된 계정", "Account without a known name") : who;
    }

    /** One mute with who, where, until when, and what was recorded in the meantime. */
    function aqMuteCard(m) {
      const isOn = aqMuteIsOn(m);
      const line = (name, ...value) => domEl("div", { className: "aqm-line" }, domEl("span", { text: name }), domEl("div", null, ...value));
      const when = (s) => { const at = aqClock(Number(s) * 1000); return `${at.day} ${at.time}`; };
      const places = aqList(m.places).map(aqMutePlace);
      const kinds = aqList(m.kinds);
      const isLate = isOn && !m.told_at && Date.now() - Number(m.from) * 1000 > AQ_MUTE_LATE_MS;
      const ended = Math.min(Number(m.ended_at || m.until), Number(m.until));
      const problems = aqList(m.exception?.problems);
      return domEl("div", { className: "aqm-off", attrs: { "data-aq-mute-id": m.id } },
        domEl("div", null,
          domEl("strong", { text: problems.length ? opsTx(`장애 예외 · ${aqKindName(problems[0].kind)}`, `Incident exception · ${aqKindName(problems[0].kind)}`) : m.by === "system" ? aqKindName(kinds[0]) : opsTx(`${m.account_label} 계정의 작업`, `Work of ${m.account_label}`) }),
          isLate ? domEl("p", { className: "aqm-late" }, window.FdaiParts.badge(opsTx("적용 확인 안 됨", "Not confirmed"), "sre"), domEl("span", { text: opsTx("탐지 서비스(Core)가 이 설정을 아직 읽지 않아 알림이 계속 올 수 있습니다. Core가 콘솔과 같은 버전인지 확인하세요.", "The detection service (Core) has not read this yet, so messages may still come. Check that Core has the version of the Console.") })) : null,
          domEl("div", { className: "aqm-facts" },
          problems.length ? line(opsTx("무엇을", "What"), ...problems.slice(0, 5).map((p) => domEl("div", { text: p.title })), problems.length > 5 ? domEl("div", { text: opsTx(`외 ${problems.length - 5}건`, `and ${problems.length - 5} more`) }) : null) : null,
          problems.length ? line(opsTx("어디서", "Where"), ...Array.from(new Set(problems.map((p) => p.path))).slice(0, 5).map((path) => window.FdaiParts.resource({ name: path.split("/").pop(), icon: iconForResourceType(path), ref: path }))) : null,
          problems.length && m.exception.incident ? line(opsTx("장애", "Incident"), window.FdaiParts.link(opsTx("장애 보기", "Open the incident"), buildPanelItemUrl("incidents", m.exception.incident))) : null,
          problems.length ? null : line(opsTx("어디서", "Where"), m.name_start ? aqPlace(AQ_PLACE.group, opsTx(`이름이 ${m.name_start}로 시작하는 곳`, `Names that start with ${m.name_start}`))
            : places.length === 1 ? places[0] : aqFold(null, "", opsTx(`${places.length.toLocaleString()}곳`, `${places.length.toLocaleString()} places`), places.map((p) => domEl("li", null, p)))),
          isOn ? line(opsTx("언제까지", "Until"), when(m.until)) : line(opsTx("꺼 둔 때", "Muted"), `${when(m.from)} ~ ${when(ended)}`),
          line(opsTx("끈 사람", "Muted by"), aqMutePerson(m, "muted_by")),
          !isOn && m.ended_by ? line(opsTx("다시 켠 사람", "Ended by"), aqMutePerson(m, "ended_by")) : null,
          line(opsTx("기록된 알림", "Recorded"), aqItems(Number(m.recorded) || 0)),
          !isOn && Number(m.left) ? line(opsTx("끝날 때 남은 문제", "Left at the end"), aqItems(Number(m.left))) : null),
          !problems.length && (kinds.length > 1 || m.by !== "system") ? aqFold(null, "", opsTx(`끈 알림 ${kinds.length}종류`, `${kinds.length} ${kinds.length === 1 ? "kind" : "kinds"} muted`), kinds.map((k) => domEl("li", { text: aqKindName(k) }))) : null),
        isOn ? domEl("div", { className: "aqw-btns" }, aqWorkButton(opsTx("다시 켜기", "Turn on again"), "normal", { "data-aq-unmute": m.id }, (ev) => endAlertMute(m.id, ev.currentTarget))) : null);
    }

    /** Draws what is muted now and what was muted before. Returns what the head of the card says. */
    function renderAlertMutes(host) {
      if (aqMutesFailed) {
        host.replaceChildren(window.FdaiParts.failure(aqMutesFailed, readAlertMutes));
        return "";
      }
      if (!aqMutes) {
        host.replaceChildren(window.FdaiParts.loading(3, opsTx("꺼 둔 알림을 읽는 중", "Reading what is muted")));
        return "";
      }
      const on = aqMutesOn();
      // A mute that was taken back within a minute never kept anything back. The audit log has it.
      const over = aqMutes.filter((m) => !aqMuteIsOn(m) && !(m.ended_at && Number(m.ended_at) - Number(m.from) < 60 && !Number(m.recorded)));
      host.replaceChildren(
        ...(on.length ? on.map(aqMuteCard) : [window.FdaiParts.state("empty", { title: opsTx("꺼 둔 알림이 없습니다", "Nothing is muted"), text: opsTx("작업별 목록에서 잠시 끄기를 누르면 여기에 나옵니다.", "Press Mute for now in the list by work.") })]),
        ...aqOtherCards(renderOpsAlerts),
        ...(over.length ? [domEl("h4", { className: "aqm-past", text: opsTx("지난 기록", "Before") }), aqGrow(domEl("div"), over.map((m) => () => aqMuteCard(m)), 5, 20, (left) => opsTx(`${left.toLocaleString()}개 더 보기`, `Show ${left.toLocaleString()} more`))] : []));
      return on.length ? opsTx(`${on.length.toLocaleString()}개 꺼 둠`, `${on.length.toLocaleString()} muted`) : "";
    }
