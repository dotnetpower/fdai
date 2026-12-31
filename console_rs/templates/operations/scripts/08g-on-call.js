// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- WHO IS ON CALL ---------------- */
    // The whole schedule is one form. What is typed stays until it is saved or taken back.
    const AQ_CALL_URL = "/api/v1/operations/on-call";
    const AQ_CALL_ERRORS = {
      invalid_people: ["이름과 메일이 있는 사람을 한 명 이상 넣으세요.", "Add at least one person with a name and an email."],
      person_twice: ["같은 사람이 두 번 있습니다.", "The same person is in the list twice."],
      invalid_mail: ["메일 주소의 형식이 맞지 않습니다.", "An email address has a wrong form."],
      invalid_turn: ["첫 교대 시각을 다시 확인하세요.", "Check when the first turn starts."],
      invalid_stand_in: ["대신 맡는 기간의 시작과 끝을 확인하세요.", "Check the start and the end of a stand-in."],
      changed_meanwhile: ["그사이 다른 사람이 당번표를 바꿨습니다. 새로 읽은 뒤 다시 바꾸세요.", "Somebody else changed the schedule. Read it again, then change it."],
    };
    let aqCall = null;
    let aqCallFailed = null;
    let aqCallDraft = null;
    let aqCallDirty = false;
    let aqCallPainted = null;
    let aqCallNote = "";

    const aqCallTime = (s) => { const at = aqClock(Number(s) * 1000); return `${at.day} ${at.time}`; };

    function aqCallTake(got) {
      const saved = got.schedule;
      aqCall = got;
      aqCallDirty = false;
      aqCallNote = "";
      aqCallDraft = {
        people: aqList(saved?.people).map((p) => ({ ...p })),
        every: String(saved?.every_days || 7),
        start: chgLocal(saved ? saved.start * 1000 : chgZoneMs(`${chgLocal(Date.now()).slice(0, 10)}T09:00`)),
        standIns: aqList(saved?.stand_ins).filter((s) => s.until * 1000 > Date.now()).map((s) => ({ ...s })),
      };
    }

    async function readOnCall() {
      let got = null;
      let failed = null;
      try {
        got = await window.FdaiParts.fetchJson(AQ_CALL_URL);
        if (got?.measurement_status !== "measured") failed = new Error(got?.reason || "not measured");
      } catch (err) {
        failed = err;
      }
      if (aqCallDirty) return; // what is typed stays
      aqCallFailed = failed;
      if (!failed) aqCallTake(got);
      aqCallPainted = null;
      if (aqListView === "oncall") renderOpsAlerts();
    }

    /** "Kim (kim@example.com)" or an address alone. */
    function aqCallPerson(text) {
      const raw = String(text || "").trim();
      const both = raw.match(/^(.+?)\s*\(([^()\s]+@[^()\s]+\.[^()\s]+)\)$/);
      if (both) return { name: both[1], mail: both[2] };
      return /^[^\s@,;()]+@[^\s@,;()]+\.[^\s@,;()]+$/.test(raw) ? { name: raw.split("@")[0], mail: raw } : null;
    }

    function aqCallChanged(focusId) {
      aqCallDirty = true;
      aqCallNote = "";
      aqCallPainted = null;
      renderOpsAlerts();
      if (focusId) document.getElementById(focusId)?.focus({ preventScroll: true });
    }

    function aqCallSay(text) {
      aqCallNote = text;
      const note = document.getElementById("aqCallNote");
      if (note) note.textContent = text;
    }

    async function saveOnCall(button) {
      const d = aqCallDraft;
      const start = Math.round(chgZoneMs(d.start) / 1000);
      if (document.getElementById("aqCallAdd")?.value.trim() || document.getElementById("aqCallStand")?.value.trim()) {
        return aqCallSay(opsTx("입력한 사람을 추가하거나 지운 뒤 저장하세요.", "Add or clear the person that you typed, then save."));
      }
      if (d.people.length && !start) return aqCallSay(opsTx(...AQ_CALL_ERRORS.invalid_turn));
      button.disabled = true;
      const schedule = d.people.length ? { people: d.people, every_days: Number(d.every), start, stand_ins: d.standIns } : null;
      let answer = {};
      let status = 0;
      try {
        const resp = await fetch(AQ_CALL_URL, { method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json" }, body: JSON.stringify({ schedule, revision: aqCall.revision }) });
        status = resp.status;
        answer = await resp.json().catch(() => ({}));
      } catch (_err) {
        answer = {};
      }
      button.disabled = false;
      if (!answer.saved) return aqCallSay(AQ_CALL_ERRORS[answer.error] ? opsTx(...AQ_CALL_ERRORS[answer.error]) : chgRefusal(status, answer.error));
      aqCallTake(answer.on_call);
      aqCallPainted = null;
      renderOpsAlerts();
      return window.fdaiShowToast(schedule ? opsTx("당번표를 저장했습니다.", "The schedule is saved.") : opsTx("당번을 없앴습니다. 알림은 채널로만 갑니다.", "Nobody is on call. Alerts go to the channels only."));
    }

    function aqCallNow() {
      const now = aqCall.now;
      const next = aqList(aqCall.turns).filter((t) => !now || t.from >= now.until);
      const alone = aqList(aqCall.schedule?.people).length === 1 && !aqList(aqCall.schedule?.stand_ins).length;
      const until = !now || alone ? "" : opsTx(`${aqCallTime(now.until)}까지`, `until ${aqCallTime(now.until)}`);
      const stands = (t) => (t.stands_in ? opsTx(" · 대신 맡음", " · stands in") : "");
      return domEl("div", { className: "aqc-now" },
        domEl("span", { text: opsTx("지금 당번", "On call now") }),
        domEl("strong", { text: now ? now.person.name : opsTx("없음", "Nobody") }),
        domEl("p", { text: now ? `${[now.person.mail, until].filter(Boolean).join(" · ")}${stands(now)}`
          : aqCall.schedule ? opsTx("첫 교대 시각이 아직 되지 않았습니다.", "The first turn has not started.")
            : opsTx("당번을 정하면 한 시간 넘게 아무도 확인하지 않은 긴급 알림을 그 사람에게 메일로도 보냅니다.", "Once somebody is on call, critical alerts that nobody answers for an hour also go to this person by mail.") }),
        next.length && !alone
          ? domEl("ol", { className: "aqc-next", attrs: { "aria-label": opsTx("다음 당번", "Next") } }, ...next.map((t) => domEl("li", null, domEl("span", { text: aqCallTime(t.from) }), domEl("b", { text: `${t.person.name}${stands(t)}` }))))
          : null);
    }

    function aqCallAddRow(id, label, after, extra = []) {
      const input = domEl("input", { type: "text", className: "cs-input", id, attrs: { maxlength: "340", "data-person-search": "label", "data-person-kind": "person", "aria-label": label, placeholder: opsTx("이름 또는 메일", "Name or email") } });
      const add = () => {
        const person = aqCallPerson(input.value);
        if (!person) return aqCallSay(opsTx("목록에서 사람을 고르거나 메일 주소를 입력하세요.", "Choose a person from the list or type an email address."));
        return after(person);
      };
      input.addEventListener("keydown", (ev) => { if (ev.key === "Enter" && aqCallPerson(input.value)) { ev.preventDefault(); add(); } });
      return domEl("div", { className: "aqc-add" }, input, ...extra, domEl("button", { type: "button", className: "cs-btn", text: opsTx("추가", "Add"), attrs: { "data-aqc": id }, on: { click: add } }));
    }

    function aqCallForm() {
      const d = aqCallDraft;
      const icon = (text, label, off, click) => domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text, attrs: { disabled: off ? "" : null, "aria-label": label, title: label }, on: { click } });
      const swap = (i, j) => { [d.people[i], d.people[j]] = [d.people[j], d.people[i]]; aqCallChanged(); };
      const people = d.people.map((p, i) => domEl("li", { attrs: { "data-aqc-person": p.mail } },
        domEl("span", null, domEl("b", { text: p.name }), domEl("small", { text: p.mail })),
        domEl("div", { className: "aqw-btns" },
          icon("↑", opsTx(`${p.name} 위로`, `Move ${p.name} up`), i === 0, () => swap(i, i - 1)),
          icon("↓", opsTx(`${p.name} 아래로`, `Move ${p.name} down`), i === d.people.length - 1, () => swap(i, i + 1)),
          icon(opsTx("빼기", "Remove"), opsTx(`${p.name} 빼기`, `Remove ${p.name}`), false, () => { d.people.splice(i, 1); aqCallChanged("aqCallAdd"); }))));
      const every = domEl("select", { className: "cs-select", id: "aqCallEvery", on: { change: (ev) => { d.every = ev.target.value; aqCallChanged("aqCallEvery"); } } },
        ...[["7", "일주일마다", "Every week"], ["1", "하루마다", "Every day"]].map(([value, ko, en]) => domEl("option", { value, text: opsTx(ko, en) })));
      every.value = d.every;
      const time = (id, value, label) => domEl("input", { type: "datetime-local", className: "cs-input", id, value, attrs: { "aria-label": label } });
      const start = time("aqCallStart", d.start, opsTx("첫 교대 시각", "First turn starts"));
      start.addEventListener("change", () => { d.start = start.value; aqCallChanged("aqCallStart"); });
      const from = time("aqCallFrom", chgLocal(Date.now()), opsTx("대신 맡기 시작", "Stands in from"));
      const until = time("aqCallUntil", chgLocal(aqCall.now ? aqCall.now.until * 1000 : Date.now() + 86_400_000), opsTx("대신 맡기 끝", "Stands in until"));
      const standIns = d.standIns.map((s, i) => domEl("li", null,
        domEl("span", null, domEl("b", { text: s.person.name }), domEl("small", { text: `${aqCallTime(s.from)} ~ ${aqCallTime(s.until)}` })),
        icon(opsTx("빼기", "Remove"), opsTx(`${s.person.name} 대신 맡기 빼기`, `Remove the stand-in of ${s.person.name}`), false, () => { d.standIns.splice(i, 1); aqCallChanged("aqCallStand"); })));
      const field = (name, ...parts) => domEl("div", { className: "aqm-field" }, domEl("b", { text: name }), domEl("div", null, ...parts));
      const save = domEl("button", { type: "button", className: "cs-btn cs-btn-accent", id: "aqCallSave", text: d.people.length || !aqCall.schedule ? opsTx("저장", "Save") : opsTx("당번 없이 저장", "Save without anybody"), attrs: { disabled: aqCallDirty ? null : "" }, on: { click: () => saveOnCall(save) } });
      const form = domEl("fieldset", { className: "aqc-form", attrs: { disabled: aqCall.may_change ? null : "", "aria-label": opsTx("당번표 편집", "Edit the schedule") } },
        field(opsTx("순서", "Order"), people.length ? domEl("ol", { className: "aqc-people" }, ...people) : null,
          aqCallAddRow("aqCallAdd", opsTx("당번에 넣을 사람", "Person to add"), (person) => {
            if (d.people.some((p) => p.mail.toLowerCase() === person.mail.toLowerCase())) return aqCallSay(opsTx(...AQ_CALL_ERRORS.person_twice));
            d.people.push(person);
            return aqCallChanged("aqCallAdd");
          })),
        field(opsTx("교대", "Turns"), domEl("div", { className: "aqc-add" }, every, domEl("label", { attrs: { for: "aqCallStart" }, text: opsTx("첫 사람의 시작", "First person starts") }), start)),
        field(opsTx("대신 맡기", "Stand-ins"), standIns.length ? domEl("ul", { className: "aqc-people" }, ...standIns) : null,
          aqCallAddRow("aqCallStand", opsTx("대신 맡을 사람", "Person who stands in"), (person) => {
            const span = { from: Math.round(chgZoneMs(from.value) / 1000), until: Math.round(chgZoneMs(until.value) / 1000) };
            if (!(span.from > 0 && span.from < span.until)) return aqCallSay(opsTx(...AQ_CALL_ERRORS.invalid_stand_in));
            d.standIns.push({ ...span, person });
            return aqCallChanged("aqCallStand");
          }, [from, domEl("span", { text: "~" }), until])),
        domEl("p", { className: "aqm-no", text: opsTx(`시각은 ${chgZone()} 기준입니다. 메일이 연결되어 있지 않으면 채널 메시지에 당번 이름만 넣습니다.`, `Times are in ${chgZone()}. Without a mail connection, the channels only name the person.`) }));
      const foot = aqCall.may_change
        ? domEl("div", { className: "aqc-foot" }, domEl("span", { id: "aqCallNote", attrs: { role: "status" }, text: aqCallNote || (aqCallDirty ? opsTx("저장하지 않은 변경이 있습니다.", "There are unsaved changes.") : "") }),
          aqCallDirty ? domEl("button", { type: "button", className: "cs-btn", id: "aqCallBack", text: opsTx("되돌리기", "Take back"), on: { click: () => { aqCallDirty = false; readOnCall(); } } }) : null, save)
        : domEl("p", { className: "aqm-no", text: opsTx("승인자와 소유자만 바꿀 수 있습니다.", "Only an approver or an owner can change this.") });
      return [form, foot];
    }

    /** Draws the schedule and returns the text beside the title. */
    function renderOnCall(host) {
      const said = aqCall?.saved_at ? opsTx(`${aqCallTime(aqCall.saved_at)}에 ${aqCall.saved_by_name || "담당자"} 님이 저장`, `Saved by ${aqCall.saved_by_name || "an operator"} at ${aqCallTime(aqCall.saved_at)}`) : "";
      // The page is drawn again every minute. A field that somebody uses must not be replaced.
      const lang = opsTx("ko", "en");
      if (aqCallPainted === lang && host.dataset.shows === "oncall") return said;
      host.dataset.shows = "oncall";
      if (aqCallFailed) host.replaceChildren(window.FdaiParts.failure(aqCallFailed, readOnCall));
      else if (!aqCall) host.replaceChildren(window.FdaiParts.loading(4, opsTx("당번표를 읽는 중", "Reading the schedule")));
      else host.replaceChildren(aqCallNow(), ...aqCallForm());
      aqCallPainted = lang;
      return said;
    }
    window.addEventListener("beforeunload", (ev) => { if (aqCallDirty) ev.preventDefault(); });
