// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- 6b. REGISTERING CHANGE REQUESTS AND CALENDAR ENTRIES ----------------
       A person enters what is planned, another person approves it, and every step is recorded with a
       name and a time. Registering or approving never changes a resource: people do that themselves. */
    const CHG_REFUSALS = {
      summary_length: ["무엇을 바꾸는지 5자 이상 적어 주세요.", "Say in at least 5 characters what changes."],
      way_back_length: ["문제가 생기면 어떻게 되돌릴지 5자 이상 적어 주세요.", "Say in at least 5 characters how to undo it."],
      title_length: ["일정 이름을 2자 이상 적어 주세요.", "Enter a name of at least 2 characters."],
      reason_length: ["이유를 2자 이상 적어 주세요.", "Enter a reason of at least 2 characters."],
      ticket_length: ["외부 티켓 번호가 너무 깁니다.", "The outside ticket number is too long."],
      secret_in_text: ["비밀번호나 키처럼 보이는 값이 있습니다. 지우고 다시 등록하세요.", "The text seems to hold a password or a key. Remove it and try again."],
      target_unknown: ["대상을 목록에서 골라 주세요. FDAI가 아는 리소스만 등록할 수 있습니다.", "Pick the target from the list. Only resources that FDAI knows can be used."],
      inventory_not_read: ["리소스 목록을 읽지 못해 대상을 확인하지 못했습니다. 잠시 후 다시 시도해 주세요.", "The resource list could not be read, so the target was not checked. Try again in a moment."],
      calendar_not_read: ["변경 캘린더를 읽지 못해 진행하지 않았습니다. 잠시 후 다시 시도해 주세요.", "The change calendar could not be read, so nothing was done. Try again in a moment."],
      end_before_start: ["끝나는 시각이 시작 시각보다 늦어야 합니다.", "The end must be after the start."],
      period_is_over: ["이미 지난 시간입니다. 앞으로의 시간으로 정하세요.", "This time is already over. Choose a time ahead."],
      period_too_long: ["기간이 너무 깁니다. 변경은 30일, 일정은 1년까지 정할 수 있습니다.", "The period is too long. A change may take 30 days, a calendar entry a year."],
      procedure_unknown: ["미리 정한 절차를 골라 주세요.", "Choose a prepared procedure."],
      risk_above_procedure: ["이 절차로 하기에는 위험도가 높습니다. 일반 변경으로 등록하세요.", "The risk is too high for this procedure. Register it as a normal change."],
      form_already_used: ["같은 등록이 이미 처리되었습니다. 화면을 새로 열고 다시 시도하세요.", "This form was already used. Open the screen again and retry."],
      own_request: ["내가 등록한 요청은 내가 승인할 수 없습니다. 다른 승인자에게 부탁하세요.", "You cannot approve your own request. Ask another approver."],
      already_approved_by_you: ["이미 승인했습니다. 다른 승인자가 한 명 더 필요합니다.", "You already approved it. One more approver is needed."],
      not_your_request: ["요청을 등록한 사람만 취소할 수 있습니다.", "Only the person who registered it can withdraw it."],
      freeze_needs_owner: ["동결 기간과 겹칩니다. 소유자 한 명이 승인해야 합니다.", "It runs into a freeze. One owner has to approve it."],
      freeze_off_needs_owner: ["동결 일정은 소유자만 끌 수 있습니다.", "Only an owner can switch a freeze off."],
      freeze_in_the_way: ["승인한 뒤에 등록된 동결 기간과 겹칩니다. 요청을 취소하고 다시 등록해 소유자 승인을 받으세요.", "It runs into a freeze that was registered after the approval. Withdraw it and register it again, so that an owner can approve it."],
      other_change_in_the_way: ["같은 시간에 같은 대상을 바꾸는 승인된 요청이 있습니다.", "Another approved request changes the same target at the same time."],
      too_early: ["아직 예정 시각이 되지 않았습니다.", "The planned time has not come yet."],
      state_moved_on: ["그 사이 상태가 바뀌었습니다. 지금 상태를 확인하고 다시 시도하세요.", "The state has changed in the meantime. Check it and try again."],
      window_already_over: ["이미 끝났거나 꺼진 일정입니다.", "This entry is already over or switched off."],
      console_may_not_write: ["이 콘솔은 읽기 전용이라 저장할 수 없습니다.", "This Console is read-only, so nothing can be saved."],
    };
    const CHG_PROCEDURES = {
      "std.tls-cert-rotation": ["TLS 인증서 교체", "Replace a TLS certificate"],
      "std.nonprod-autoscale-tuning": ["개발 환경의 자동 확장 기준 조정", "Adjust autoscaling outside production"],
      "std.change-summary-publish": ["변경 요약 게시", "Publish a change summary"],
    };
    const CHG_DID = {
      register: ["등록", "Registered"], approve: ["승인", "Approved"], reject: ["거절", "Rejected"], withdraw: ["요청 취소", "Withdrawn"],
      start: ["변경 시작", "Change started"], finish: ["변경 마침", "Change made"], confirm: ["이상 없음 확인", "Confirmed as good"], undo: ["원래대로 되돌림", "Undone"], switch_off: ["일정 끄기", "Switched off"],
    };
    /** What a person can do in each state. `reason` marks a step that must say why. */
    const CHG_STEPS = {
      pending_approval: [{ id: "approve", kind: "main", label: ["승인", "Approve"] }, { id: "reject", reason: true, label: ["거절", "Reject"] }, { id: "withdraw", label: ["내 요청 취소", "Withdraw my request"] }],
      approved: [{ id: "start", kind: "main", label: ["변경 시작 기록", "Record the start"] }, { id: "withdraw", label: ["내 요청 취소", "Withdraw my request"] }],
      implementing: [{ id: "finish", kind: "main", label: ["변경 마침 기록", "Record the end"] }, { id: "undo", reason: true, label: ["되돌렸음 기록", "Record that it was undone"] }],
      verifying: [{ id: "confirm", kind: "main", label: ["이상 없음", "All good"] }, { id: "undo", reason: true, label: ["되돌렸음 기록", "Record that it was undone"] }],
    };
    const CHG_STEP_HINT = {
      pending_approval: ["승인자나 소유자가 승인합니다. 등록한 사람은 자기 요청을 승인할 수 없습니다.", "An approver or an owner decides. Nobody can approve their own request."],
      approved: ["예정 시각에 담당자가 직접 바꾸고, 시작할 때 기록하세요. 작업 시간에는 소유자가 승인해야만 FDAI가 이 대상을 바꿉니다.", "The person in charge makes the change at the planned time and records the start. During the work, FDAI changes this target only when an owner approves it."],
      implementing: ["변경을 마쳤거나 원래대로 되돌렸으면 기록하세요. 그때까지는 소유자가 승인해야만 FDAI가 이 대상을 바꿉니다.", "Record it when the change is made or undone. Until then, FDAI changes this target only when an owner approves it."],
      verifying: ["대상이 정상인지 확인한 뒤 기록하세요.", "Check that the target works, then record it."],
    };
    /** The open form of each kind, kept so that a language change does not lose what was typed. */
    const chgForms = { request: null, window: null };
    let chgProcedures = null;

    /** The moment of a clock time like "2026-12-29T09:00" in the time zone of the page. */
    function chgZoneMs(local) {
      const wanted = Date.parse(`${local}:00Z`);
      if (!local || !Number.isFinite(wanted)) return 0; // some browsers read ":00Z" as the year 2000
      let ms = wanted;
      // The second round is for a time close to a change of the clock.
      for (let i = 0; i < 2; i += 1) ms += wanted - Date.parse(`${chgLocal(ms)}:00Z`);
      return ms;
    }
    function chgLocal(ms) {
      const p = Object.fromEntries(new Intl.DateTimeFormat("en-US", { timeZone: chgZone(), year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).formatToParts(new Date(ms)).map((x) => [x.type, x.value]));
      return `${p.year}-${p.month}-${p.day}T${p.hour}:${p.minute}`;
    }
    function chgRefusal(status, code) {
      if (CHG_REFUSALS[code]) return opsTx(...CHG_REFUSALS[code]);
      if (status === 401) return opsTx("로그인한 사람을 확인하지 못했습니다. 다시 로그인하세요.", "Your sign-in could not be confirmed. Sign in again.");
      if (status === 403) return opsTx("이 작업을 할 권한이 없습니다. 승인자나 소유자만 할 수 있습니다.", "You are not allowed to do this. Only an approver or an owner can.");
      return opsTx("저장하지 못했습니다. 잠시 후 다시 시도해 주세요.", "It was not saved. Try again in a moment.");
    }
    /** Sends one step. Returns the answer, or throws an error that a person can read. */
    async function chgSend(path, body) {
      let res;
      try {
        res = await fetch(path, { method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json" }, body: JSON.stringify(body) });
      } catch (_) {
        throw new Error(opsTx("콘솔에 연결하지 못했습니다. 저장되었는지 목록에서 확인하세요.", "The Console did not answer. Check in the list whether it was saved."));
      }
      const data = await res.json().catch(() => ({}));
      if (!res.ok || data.saved !== true) throw new Error(chgRefusal(res.status, String(data.error || "")));
      return data.data || {};
    }
    async function chgReload() {
      if (chgReading) await chgReading;
      await loadChangeScreens(true);
    }

    function chgBlankForm(kind) {
      const start = (Math.floor(Date.now() / 3600000) + 1) * 3600000;
      return {
        form_id: window.crypto?.randomUUID?.() || `form-${Date.now()}-${Math.random().toString(36).slice(2)}`,
        text: "", target: "", targetId: "", start: chgLocal(start), end: chgLocal(start + (kind === "window" ? 86400000 : 3600000)),
        type: "normal", risk: "A2", template: "", back: "", ticket: "", kind: "freeze", emergency: true, said: "",
      };
    }

    function chgField(label, input, note) {
      return domEl("label", null, domEl("span", { text: label }), input, note ? domEl("small", { text: note }) : null);
    }
    function chgInput(form, key, attrs, tag = "input") {
      const node = domEl(tag, { className: tag === "textarea" ? "chat-textarea" : "cs-input", attrs });
      node.value = form[key];
      node.addEventListener("input", () => { form[key] = node.value; });
      return node;
    }
    function chgSelect(form, key, options, onChange) {
      const node = domEl("select", { className: "cs-select" }, ...options.map(([value, text]) => domEl("option", { attrs: { value }, text })));
      node.value = form[key];
      node.addEventListener("change", () => { form[key] = node.value; onChange?.(); });
      return node;
    }
    /** The search field for a target. Only a picked resource has the ID that the server knows. */
    function chgTargetInput(form, placeholder, onChange) {
      const node = chgInput(form, "target", { type: "text", maxlength: "500", placeholder, "data-resource-autocomplete": "1", "data-ac-value": "name", autocomplete: "off", spellcheck: "false" });
      node.addEventListener("fdai:ac-select", (ev) => {
        const item = ev.detail?.item || {};
        Object.assign(form, { targetId: String(item.id || ""), target: node.value });
      });
      node.addEventListener("input", () => {
        if (form.targetId && node.value !== form.picked) form.targetId = form.picked === undefined ? form.targetId : "";
        form.picked = form.targetId ? node.value : undefined;
        onChange?.();
      });
      return node;
    }

    function chgPeriodFields(form, onChange) {
      const time = (key, name) => {
        const node = chgInput(form, key, { type: "datetime-local", required: "required" });
        node.addEventListener("input", onChange);
        return chgField(name, node);
      };
      return domEl("div", { className: "chg-form-row" }, time("start", opsTx("시작", "Start")), time("end", opsTx("끝", "End")));
    }

    function chgDrawForm(name) {
      const host = document.getElementById(name === "request" ? "chgRequestForm" : "chgWindowForm");
      const toggle = document.getElementById(name === "request" ? "chgRequestFormBtn" : "chgWindowFormBtn");
      const form = chgForms[name];
      if (!host) return;
      host.hidden = !form;
      toggle?.setAttribute("aria-expanded", String(Boolean(form)));
      if (!form) return host.replaceChildren();
      const parts = window.FdaiParts;
      const said = domEl("p", { className: "chg-form-said", attrs: { role: "alert" }, text: form.said });
      said.hidden = !form.said;
      const warn = domEl("p", { className: "hil-warn", attrs: { role: "status" } });
      const say = (text) => { form.said = text; said.textContent = text; said.hidden = !text; };
      const zone = domEl("p", { className: "chg-note", text: opsTx(`시각은 ${chgZone()} 기준입니다.`, `Times are in ${chgZone()}.`) });
      const build = name === "request" ? chgRequestFields : chgWindowFields;
      const { fields, check, send } = build(form, () => chgDrawForm(name));
      const recheck = () => { const text = check(); warn.textContent = text; warn.hidden = !text; };
      const node = domEl("form", { className: "bg-form chg-form", attrs: { novalidate: "novalidate" } }, ...fields(recheck), zone, warn, said,
        domEl("div", { className: "fp-toolbar" },
          parts.button({ label: name === "request" ? opsTx("변경 요청 등록", "Register the request") : opsTx("일정 등록", "Register the entry"), kind: "main", onClick: async () => {
            say("");
            try {
              const saved = await send();
              chgForms[name] = null;
              chgDrawForm(name);
              await chgReload();
              toggle?.focus();
              openChangeLink(saved.id);
            } catch (err) { say(err.message); }
          } }),
          parts.button({ label: opsTx("닫기", "Close"), kind: "quiet", onClick: () => { chgForms[name] = null; chgDrawForm(name); toggle?.focus(); } })));
      node.addEventListener("submit", (ev) => ev.preventDefault());
      host.replaceChildren(node);
      recheck();
      window.fdaiMountAllResourceAutocompletes?.(host);
    }

    function chgRequestFields(form, redraw) {
      const standard = form.type === "standard";
      const procedure = (chgProcedures || []).find((t) => t.template_id === form.template);
      const draft = () => ({ target_scope: form.targetId || form.target, startMs: chgZoneMs(form.start), endMs: chgZoneMs(form.end), type: form.type, stateView: CHG_STATES.pending_approval });
      return {
        fields: (recheck) => [
          chgField(opsTx("무엇을 바꾸나요", "What changes"), chgInput(form, "text", { type: "text", maxlength: "300", placeholder: opsTx("예: 주문 DB를 한 단계 큰 크기로 변경", "Example: move the order database to the next size"), required: "required" })),
          chgField(opsTx("대상 리소스", "Target resource"), chgTargetInput(form, opsTx("이름으로 검색해 고르세요", "Search by name and pick one"), recheck), opsTx("리소스 그룹을 고르면 그 안의 리소스가 모두 대상입니다.", "A resource group includes everything in it.")),
          domEl("div", { className: "chg-form-row" },
            chgField(opsTx("변경 유형", "Type"), chgSelect(form, "type", ["normal", "standard", "emergency"].map((k) => [k, opsTx(...CHG_TYPE_TEXT[k])]), redraw),
              form.type === "emergency" ? opsTx("장애를 고치기 위한 변경입니다. 승인자 두 명이 필요하고, 동결 기간에는 소유자 한 명이면 됩니다.", "To fix an incident. Two approvers are needed, or one owner during a freeze.") : opsTx(...CHG_TYPE_SAY[form.type])),
            chgField(opsTx("위험도", "Risk"), chgSelect(form, "risk", ["A1", "A2", "A3"].map((k) => [k, opsTx(...CHG_RISK_TEXT[k])])), opsTx("A4 등급은 항상 거부되므로 등록할 수 없습니다.", "A4 is always denied, so it cannot be registered."))),
          standard ? chgField(opsTx("미리 정한 절차", "Prepared procedure"),
            chgSelect(form, "template", [["", opsTx("절차를 고르세요", "Choose a procedure")], ...(chgProcedures || []).map((t) => [t.template_id, CHG_PROCEDURES[t.template_id] ? opsTx(...CHG_PROCEDURES[t.template_id]) : t.title || t.template_id])], redraw),
            chgProcedures === false ? opsTx("절차 목록을 불러오지 못했습니다. 잠시 후 다시 여세요.", "The procedures could not be read. Open the form again in a moment.")
              : procedure ? opsTx(`위험도 ${procedure.max_risk_tier}까지 할 수 있고, 되돌리는 방법도 절차에 있습니다.`, `Up to risk ${procedure.max_risk_tier}. The procedure also says how to undo it.`) : "") : null,
          chgPeriodFields(form, recheck),
          standard ? null : chgField(opsTx("문제가 생기면 되돌리는 방법", "How to undo it"), chgInput(form, "back", { rows: "2", maxlength: "500", placeholder: opsTx("예: 이전 크기로 다시 바꾸고 접속을 확인", "Example: set the old size again and check the connection"), required: "required" }, "textarea")),
          chgField(opsTx("외부 티켓 번호 (선택)", "Outside ticket (optional)"), chgInput(form, "ticket", { type: "text", maxlength: "120" })),
          chgData.requests?.ok && !chgRows("requests").length
            ? domEl("p", { className: "chg-note", text: opsTx("첫 요청입니다. 등록하면 FDAI가 Azure에서 바뀐 것을 변경 요청과 맞춰 보기 시작하고, 맞는 요청이 없으면 알립니다.", "This is the first request. Once it is registered, FDAI compares the changes in Azure with the requests and reports those without one.") }) : null,
        ].filter(Boolean),
        check: () => {
          const hit = chgBlocks(draft(), chgRows("windows"))[0];
          return hit ? opsTx(`"${hit.title || hit.id}" 기간과 겹칩니다. 등록은 되지만 승인할 수 없습니다.`, `This runs into "${hit.title || hit.id}". It can be registered but not approved.`) : "";
        },
        send: () => chgSend("/api/v1/changes/requests/register", {
          form_id: form.form_id, change_model: form.type, risk_tier: form.risk, target_scope: form.targetId || form.target, summary: form.text,
          start_ms: chgZoneMs(form.start), end_ms: chgZoneMs(form.end), way_back: standard ? "" : form.back, template_id: standard ? form.template : "", ticket: form.ticket,
        }),
      };
    }

    function chgWindowFields(form, redraw) {
      const kind = CHG_WINDOW_KINDS[form.kind];
      const allow = domEl("input", { attrs: { type: "checkbox" } });
      allow.checked = form.emergency;
      allow.addEventListener("change", () => { form.emergency = allow.checked; });
      return {
        fields: (recheck) => [
          chgField(opsTx("일정 이름", "Name"), chgInput(form, "text", { type: "text", maxlength: "120", placeholder: opsTx("예: 연말 변경 동결", "Example: year-end freeze"), required: "required" })),
          chgField(opsTx("종류", "Kind"), chgSelect(form, "kind", Object.entries(CHG_WINDOW_KINDS).map(([k, v]) => [k, opsTx(...v.label)]), () => { form.emergency = form.kind !== "blackout"; redraw(); }), opsTx(...kind.say)),
          chgField(opsTx("대상", "Target"), chgTargetInput(form, opsTx("비워 두면 모든 대상", "Leave empty for every target"), recheck), opsTx("리소스 그룹을 고르면 그 안의 리소스에도 적용됩니다.", "A resource group includes everything in it.")),
          chgPeriodFields(form, recheck),
          kind.blocks ? domEl("label", { className: "chg-form-check" }, allow, domEl("span", { text: opsTx("긴급 변경은 승인자 두 명으로도 진행", "Two approvers can also pass an emergency change") })) : null,
        ].filter(Boolean),
        check: () => {
          const pattern = form.targetId || form.target ? `${form.targetId || form.target}/*` : "*";
          const w = { active: true, kindView: kind, scope_pattern: pattern, startMs: chgZoneMs(form.start), endMs: chgZoneMs(form.end), emergency_override_allowed: form.emergency };
          const hit = chgRows("requests").filter((r) => chgBlocks(r, [w]).length);
          return hit.length ? opsTx(`이미 등록된 변경 요청 ${hit.length}건이 이 기간에 걸립니다: ${chgTitle(hit[0])}`, `${hit.length} registered change ${hit.length === 1 ? "request falls" : "requests fall"} into this time: ${chgTitle(hit[0])}`) : "";
        },
        send: () => chgSend("/api/v1/changes/windows/register", {
          form_id: form.form_id, window_kind: form.kind, title: form.text, target_scope: form.targetId || form.target,
          start_ms: chgZoneMs(form.start), end_ms: chgZoneMs(form.end), timezone: chgZone(), emergency_allowed: kind.blocks ? form.emergency : true,
        }),
      };
    }

    async function chgToggleForm(name) {
      chgForms[name] = chgForms[name] ? null : chgBlankForm(name);
      chgDrawForm(name);
      const host = document.getElementById(name === "request" ? "chgRequestForm" : "chgWindowForm");
      if (chgForms[name]) host?.querySelector("input")?.focus();
      if (name !== "request" || !chgForms.request || chgProcedures) return;
      try {
        const res = await fetch("/api/v1/changes/policies", { headers: { Accept: "application/json" } });
        const data = res.ok ? await res.json() : null;
        chgProcedures = Array.isArray(data?.standard_templates) ? data.standard_templates : false;
      } catch (_) { chgProcedures = false; }
      if (chgForms.request?.type === "standard") chgDrawForm("request");
    }

    /** Who did what and when, as the steps of a drawer. */
    function chgHistory(item) {
      const all = Array.isArray(item.records) ? item.records : [];
      return all.map((r, i) => ({
        title: `${r.let_through?.length ? opsTx("동결 기간 통과 ", "Through the freeze: ") : ""}${CHG_DID[r.action] ? opsTx(...CHG_DID[r.action]) : r.action} · ${personName(r) || opsTx("이름 없음", "No name")}`,
        text: r.reason || "",
        time: r.at_ms ? formatEventClockWithDate(Number(r.at_ms)) : "",
        current: i === all.length - 1,
      }));
    }

    /** The buttons of a drawer, with one field for the reason. `after` draws the item again. */
    function chgActs(steps, path, hint, after) {
      const note = domEl("textarea", { className: "chat-textarea", attrs: { rows: "2", maxlength: "300", "aria-label": opsTx("이유나 메모", "Reason or note"), placeholder: steps.some((s) => s.reason) ? opsTx(`이유 (${steps.filter((s) => s.reason).map((s) => opsTx(...s.label)).join(", ")} 때는 꼭 필요)`, `Reason (needed for: ${steps.filter((s) => s.reason).map((s) => opsTx(...s.label)).join(", ")})`) : opsTx("메모 (선택)", "Note (optional)") } });
      const said = domEl("p", { className: "chg-form-said", attrs: { role: "alert" } });
      said.hidden = true;
      const say = (text) => { said.textContent = text; said.hidden = !text; };
      return domEl("div", { className: "hil-form" }, domEl("p", { className: "chg-note", text: hint }), note, said,
        domEl("div", { className: "fp-toolbar" }, ...steps.map((s) => window.FdaiParts.button({
          label: opsTx(...s.label), kind: s.kind || "normal", onClick: async () => {
            say("");
            if (s.reason && note.value.trim().length < 2) {
              say(opsTx(...CHG_REFUSALS.reason_length));
              return note.focus();
            }
            try {
              await chgSend(path(s.id), { reason: note.value });
            } catch (err) { return say(err.message); }
            await chgReload();
            after();
          },
        }))));
    }
    function chgRequestActs(r) {
      const steps = CHG_STEPS[r.state];
      if (!steps) return null;
      const held = r.state === "pending_approval" && chgBlocks(r, chgRows("windows")).length;
      return { title: opsTx("처리하기", "Next step"), node: chgActs(steps, (step) => `/api/v1/changes/requests/${encodeURIComponent(r.id)}/${step}`, held ? opsTx("동결 기간과 겹쳐 소유자 한 명이 승인해야 합니다. 등록한 사람은 자기 요청을 승인할 수 없습니다.", "It runs into a freeze, so one owner has to approve it. Nobody can approve their own request.") : opsTx(...CHG_STEP_HINT[r.state]), () => openChangeLink(r.id)) };
    }
    function chgWindowActs(w) {
      if (!["now", "next"].includes(chgWindowPhase(w))) return null;
      const hint = w.kindView.blocks ? opsTx("일정을 끄면 막혀 있던 변경을 다시 할 수 있습니다. 소유자만 끌 수 있습니다.", "Switching it off allows the blocked changes again. Only an owner can do this.") : opsTx("필요 없어진 일정이면 끄세요. 기록은 남습니다.", "Switch it off if it is no longer needed. The record stays.");
      return { title: opsTx("처리하기", "Next step"), node: chgActs([{ id: "switch-off", reason: true, label: ["이 일정 끄기", "Switch this off"] }], () => `/api/v1/changes/windows/${encodeURIComponent(w.id)}/switch-off`, hint, () => openChangeLink(w.id)) };
    }

    document.getElementById("chgRequestFormBtn")?.addEventListener("click", () => chgToggleForm("request"));
    document.getElementById("chgWindowFormBtn")?.addEventListener("click", () => chgToggleForm("window"));
    ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, () => { chgDrawForm("request"); chgDrawForm("window"); }));

    /* ---- messages about changes without a request ----
       Only the messages change. Every change is found and listed whatever is chosen. */
    const CHG_ALERT_MODES = {
      hourly: ["1시간마다 묶어서", "Together, once an hour"], daily: ["하루에 한 번", "Together, once a day"],
      instant: ["바로 받기", "Right away"], off: ["알림 끄기", "Off"],
    };
    let chgAlertSaid = "";
    let chgAlertSaving = false;
    function chgAlertText(alerts) {
      const text = {
        hourly: opsTx("바뀐 리소스가 여러 개여도 1시간에 한 번만, 한 건으로 묶어 알립니다.", "However many resources change, one message leaves at most once an hour."),
        daily: opsTx("하루 동안 바뀐 리소스를 한 건으로 묶어 알립니다.", "One message a day covers all changed resources."),
        instant: opsTx("바뀐 리소스마다 바로 알립니다. 한꺼번에 4개 이상 바뀌면 한 건으로 묶습니다.", "Each changed resource sends a message. More than three at once leave as one."),
        off: opsTx("알림이 꺼져 있습니다. 바뀐 리소스는 계속 찾아서 아래에 기록합니다.", "Messages are off. Changed resources are still found and listed below."),
      }[alerts.mode];
      const who = alerts.by && alerts.at_ms ? opsTx(`정한 사람 ${personName(alerts, "by")}, ${chgShort(alerts.at_ms)}.`, `Chosen by ${personName(alerts, "by")}, ${chgShort(alerts.at_ms)}.`) : opsTx("기본값입니다.", "This is the default.");
      const last = alerts.mode !== "off" && Date.parse(alerts.last_sent_at || "") ? opsTx(`마지막 알림 ${chgShort(Date.parse(alerts.last_sent_at))}.`, `Last message ${chgShort(Date.parse(alerts.last_sent_at))}.`) : "";
      return [text, who, last].filter(Boolean).join(" ");
    }
    function chgDrawAlertChoice() {
      const host = document.getElementById("chgAlertChoice");
      if (!host) return;
      host.hidden = !chgAlerts;
      if (!chgAlerts) return;
      const held = host.contains(document.activeElement) ? document.activeElement.getAttribute("data-chg-alerts") : "";
      const said = domEl("p", { className: "chg-form-said", attrs: { role: "alert" }, text: chgAlertSaid });
      said.hidden = !chgAlertSaid;
      host.classList.toggle("is-muted", chgAlerts.mode === "off");
      host.replaceChildren(
        domEl("strong", { text: opsTx("알림 받는 방법", "How to be told") }),
        domEl("div", { className: "fp-chips", attrs: { role: "group", "aria-label": opsTx("알림 받는 방법", "How to be told") } }, ...Object.entries(CHG_ALERT_MODES).map(([mode, text]) => {
          const chip = domEl("button", { className: "fp-chip", attrs: { type: "button", "aria-pressed": String(chgAlerts.mode === mode), "data-chg-alerts": mode, "data-action-surface": "none" }, text: opsTx(...text) });
          chip.addEventListener("click", () => chgChooseAlerts(mode));
          return chip;
        })),
        domEl("p", { className: "chg-alert-note", attrs: { role: "status" }, text: chgAlertText(chgAlerts) }),
        domEl("p", { className: "chg-alert-note", text: opsTx("보안 위험이 큰 변경 알림은 따로 오며, 여기서 바꿔도 그대로입니다.", "Alerts about changes that are a security risk are separate and stay as they are.") }),
        said
      );
      if (held) host.querySelector(`[data-chg-alerts="${held}"]`)?.focus();
    }
    async function chgChooseAlerts(mode) {
      if (chgAlertSaving || chgAlerts?.mode === mode) return;
      const before = chgAlerts;
      chgAlertSaving = true;
      chgAlertSaid = "";
      chgAlerts = { ...before, mode, by: "", by_name: "", at_ms: 0 };
      renderChangeCalendar();
      try {
        chgAlerts = { ...before, ...(await chgSend("/api/v1/changes/alerts", { mode })) };
      } catch (err) {
        chgAlerts = before;
        chgAlertSaid = err.message;
      }
      chgAlertSaving = false;
      renderChangeCalendar();
    }
