// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- 6. CHANGE REQUESTS AND CHANGE CALENDAR ----------------
       Both screens read the same three lists, so a request can name the freeze it runs into.
       A list that could not be read is never shown as an empty one. */
    const CHG_PAGE_SIZE = 12;
    const CHG_PANELS = ["change-requests", "change-calendar"];
    /** Each list: null = not read yet, { ok: false } = could not be read, { ok: true, rows } = read. */
    const chgData = { requests: null, windows: null, unauthorized: null };
    /** How people are told about changes without a request, as the server answered. */
    let chgAlerts = null;
    let chgType = "all";
    let chgStage = "all";
    let chgQuery = "";
    let chgPage = 1;
    let chgWindowView = "open";
    let chgMonth = ""; // "2026-12"; empty means the month of today
    let chgReadAt = 0;
    let chgReading = null;
    let chgSampleText = "";
    let chgSampleView = null;

    const CHG_TYPE_TEXT = {
      all: ["전체", "All"], standard: ["표준", "Standard"], normal: ["일반", "Normal"], emergency: ["긴급", "Emergency"], unauthorized: ["요청 없이 바뀜", "Without a request"],
    };
    const CHG_TYPE_SAY = {
      standard: ["미리 정해 둔 방법으로 하는 익숙한 변경입니다.", "A familiar change that follows a prepared procedure."],
      normal: ["점검과 승인을 거치는 변경입니다.", "A change that needs the checks and an approval."],
      emergency: ["장애를 고치기 위해 서두르는 변경입니다.", "An urgent change to fix an incident."],
      unauthorized: ["승인된 요청 없이 먼저 바뀐 것입니다.", "Something changed before a request was approved."],
    };
    const CHG_STAGE_TEXT = { all: ["모든 단계", "All stages"], open: ["진행 전", "Not started"], run: ["진행 중", "Running"], done: ["끝남", "Ended"] };
    /** State of a request: its stage, tone, name, what it means and what a person does next. */
    const CHG_STATES = {
      draft: { stage: "open", tone: "neutral", label: ["작성 중", "Draft"], say: ["아직 작성 중입니다. 바뀐 것은 없습니다.", "It is still being written. Nothing has changed."], next: ["요청한 사람이 내용을 채우면 안전 점검이 시작됩니다.", "The safety checks start when the requester has filled it in."] },
      assessed: { stage: "open", tone: "neutral", label: ["점검 마침", "Checked"], say: ["안전 점검을 마쳤습니다. 바뀐 것은 없습니다.", "The safety checks are done. Nothing has changed."], next: ["일정을 정하거나 승인을 요청하세요.", "Set a time or ask for the approval."] },
      scheduled: { stage: "open", tone: "neutral", label: ["예정", "Planned"], say: ["정해진 시각에 바꿀 예정입니다. 아직 바뀐 것은 없습니다.", "It will run at the planned time. Nothing has changed yet."], next: ["시작 전에 동결 기간과 겹치지 않는지 확인하세요.", "Before it starts, check that it does not run into a freeze."] },
      pending_approval: { stage: "open", tone: "human", label: ["승인 대기", "Waits for approval"], say: ["사람의 승인을 기다립니다. 승인 전에는 바뀌지 않습니다.", "It waits for a person. Nothing changes before the approval."], next: ["내용과 되돌리는 방법을 확인한 뒤 아래에서 승인하거나 거절하세요.", "Check the content and the way back, then approve or reject it below."] },
      approved: { stage: "run", tone: "live", label: ["승인됨", "Approved"], say: ["승인되었습니다. 예정 시각에 담당자가 바꿉니다.", "It is approved. The person in charge makes the change at the planned time."], next: ["예정 시각에 바꾸고, 시작과 끝을 아래에서 기록하세요.", "Make the change at the planned time and record its start and end below."] },
      implementing: { stage: "run", tone: "sre", label: ["변경 중", "Changing"], say: ["지금 바꾸고 있습니다.", "It is being changed now."], next: ["끝날 때까지 같은 대상에 다른 변경을 하지 마세요.", "Do not change the same target until it ends."] },
      verifying: { stage: "run", tone: "sre", label: ["결과 확인 중", "Checking"], say: ["바꾼 뒤 상태가 나빠지지 않았는지 확인하고 있습니다.", "The change is done, and its effect is being checked."], next: ["대상이 정상인지 확인하세요. 나빠졌으면 되돌리고 기록하세요.", "Check that the target works. If it got worse, undo the change and record it."] },
      closed: { stage: "done", tone: "live", label: ["완료", "Done"], say: ["변경을 마쳤습니다.", "The change is complete."] },
      rolled_back: { stage: "done", tone: "sec", label: ["되돌림", "Undone"], say: ["바꾼 뒤 문제가 있어 원래대로 되돌렸습니다.", "The change caused a problem and was undone."], next: ["되돌린 이유를 확인한 뒤 다시 요청하세요.", "Read why it was undone before you ask again."], audit: true },
      rejected: { stage: "done", tone: "neutral", label: ["거절됨", "Rejected"], say: ["거절되어 바뀐 것은 없습니다.", "It was rejected, so nothing changed."] },
    };
    const CHG_WITHDRAWN = { stage: "done", tone: "neutral", label: ["취소됨", "Withdrawn"], say: ["요청한 사람이 취소했습니다. 바뀐 것은 없습니다.", "The requester withdrew it, so nothing changed."] };
    const CHG_RISK_TEXT = {
      A0: ["A0 · 읽기만 함", "A0 · read only"], A1: ["A1 · 낮음", "A1 · low"], A2: ["A2 · 보통", "A2 · medium"], A3: ["A3 · 높음", "A3 · high"], A4: ["A4 · 항상 거부", "A4 · always denied"],
    };
    const CHG_WINDOW_KINDS = {
      maintenance: { tone: "live", blocks: false, label: ["점검 기간", "Maintenance"], say: ["이 시간에 변경하도록 정해 둔 기간입니다. 이때 온 알림과 장애에는 점검 기간이었다고 표시합니다. 알림을 막지는 않습니다.", "Changes are meant to happen in this time. Alerts and incidents of this time say so. No alert is held back."] },
      freeze: { tone: "sre", blocks: true, label: ["동결", "Freeze"], say: ["변경 요청과 FDAI 조치 모두 소유자 한 명이 승인해야 진행됩니다.", "A change request and what FDAI does itself both wait until one owner approves."] },
      blackout: { tone: "sec", blocks: true, label: ["차단", "Blackout"], say: ["변경 요청과 FDAI 조치 모두 소유자 한 명이 승인해야 진행됩니다.", "A change request and what FDAI does itself both wait until one owner approves."] },
    };
    const CHG_WINDOW_VIEW_TEXT = { open: ["지금 · 예정", "Now and next"], past: ["지난 일정", "Past"], all: ["전체", "All"] };
    /** The five checks before a change, in the order the server runs them. */
    const CHG_GATES = {
      policy_what_if: [["정책 위반", "Policies"], ["미리 실행해 보고 정책을 어기지 않는지 봅니다.", "A dry run shows whether the change breaks a policy."]],
      baseline_drift: [["지금 설정", "Current settings"], ["정해 둔 설정과 다르게 바뀐 곳이 없는지 봅니다.", "Nothing may differ from the agreed settings."]],
      ontology_blast_radius: [["영향 범위", "Reach"], ["함께 영향받는 리소스 수가 한도 안인지 봅니다.", "The number of affected resources must stay within the limit."]],
      calendar_freeze_conflict: [["일정", "Calendar"], ["동결 기간이나 다른 변경과 겹치지 않는지 봅니다.", "It must not run into a freeze or another change."]],
      active_incident_hold: [["진행 중인 장애", "Open incidents"], ["큰 장애가 있으면 끝날 때까지 미룹니다.", "A major incident puts the change on hold."]],
    };
    const CHG_GATE_STATES = {
      pass: ["통과", "Passed", "live"], hold: ["보류", "On hold", "sre"], fail: ["막힘", "Blocked", "sec"], stale: ["점검 결과가 오래됨", "Result too old", "sre"], not_measured: ["확인 못 함", "Not checked", "neutral"],
    };
    const CHG_OUTCOMES = {
      auto: ["모두 통과해 바로 실행할 수 있습니다.", "All checks passed, so it can run right away."],
      approved_for_thor: ["점검과 승인을 모두 통과해 실행할 수 있습니다.", "The checks and the approval are done, so it can run."],
      hil: ["점검은 통과했고 사람의 승인이 필요합니다.", "The checks passed. A person must approve it."],
      shadow: ["점검은 통과했고 연습으로만 실행합니다. 리소스는 바뀌지 않습니다.", "The checks passed, and it runs as practice only. No resource changes."],
      hold: ["점검에서 걸려 실행을 미룹니다.", "A check put it on hold."],
      deny: ["허용되지 않는 변경이라 거부합니다.", "This change is not allowed."],
    };

    /** The database writes "2026-12-29 01:00:00+00", which not every browser reads. */
    function chgMs(raw) {
      const text = String(raw || "").trim();
      if (!text) return 0;
      return Date.parse(text.replace(" ", "T").replace(/([+-]\d{2})$/, "$1:00")) || 0;
    }
    const chgZone = () => window.fdaiTimezone?.get?.() || "Asia/Seoul";
    /** Calendar day of a moment in the time zone of the page, as "2026-12-29". */
    function chgDay(ms) {
      const p = Object.fromEntries(new Intl.DateTimeFormat("en-US", { timeZone: chgZone(), year: "numeric", month: "2-digit", day: "2-digit" }).formatToParts(new Date(ms)).map((x) => [x.type, x.value]));
      return `${p.year}-${p.month}-${p.day}`;
    }
    /** Moves a calendar day by a number of days. */
    const chgDayPlus = (day, n) => new Date(Date.parse(`${day}T00:00:00Z`) + n * 86400000).toISOString().slice(0, 10);
    function chgMonthPlus(month, n) {
      const [y, m] = month.split("-").map(Number);
      return new Date(Date.UTC(y, m - 1 + n, 1)).toISOString().slice(0, 7);
    }
    /** Six weeks at most that hold every day of a month, from Sunday to Saturday. */
    function chgMonthDays(month) {
      const first = `${month}-01`;
      const start = chgDayPlus(first, -new Date(`${first}T00:00:00Z`).getUTCDay());
      const days = [];
      for (let day = start; days.length < 42 && (days.length % 7 || day.slice(0, 7) <= month); day = chgDayPlus(day, 1)) days.push(day);
      return days;
    }
    const chgScopeKey = (raw) => String(raw || "").trim().toLowerCase().replace(/^\/+|\/+$/g, "");
    /** Same rule as the server: "*", a prefix with "*" at its end, or the exact scope. "x/*" includes x
        itself, and a change of a whole group also touches a freeze of one resource in it. */
    function chgScopeMatches(scope, pattern) {
      const p = chgScopeKey(pattern);
      const s = chgScopeKey(scope);
      return p === "*" || p === `${s}/*` || Boolean(s && p.startsWith(`${s}/`)) || (p.endsWith("*") ? chgScopeKey(scope).startsWith(p.slice(0, -1)) : chgScopeKey(scope) === p);
    }
    /** Where a window stands now. A window that was switched off, or whose end is over, blocks nothing. */
    function chgWindowPhase(w, now = Date.now()) {
      if (!w.active) return "off";
      return now >= w.endMs ? "past" : now >= w.startMs ? "now" : "next";
    }
    const chgPlanned = (r) => r.startMs > 0 && r.endMs > 0;
    /** Freezes that an owner let this request through. */
    const chgLetThrough = (r) => (r.records || []).flatMap((x) => (x.action === "approve" && Array.isArray(x.let_through) ? x.let_through : []));
    /** Freezes that hold a request. An emergency passes a freeze that allows it, and an owner can let any request through. */
    function chgBlocks(request, windows) {
      if (!chgPlanned(request) || request.stateView.stage === "done") return [];
      const passed = chgLetThrough(request);
      return windows.filter((w) => w.active && w.kindView.blocks && !passed.includes(w.id) && chgScopeMatches(request.target_scope, w.scope_pattern)
        && request.startMs < w.endMs && w.startMs < request.endMs
        && !(request.type === "emergency" && w.emergency_override_allowed));
    }
    function chgReadRequest(r) {
      const type = CHG_TYPE_TEXT[String(r.change_model || "").toLowerCase()] ? String(r.change_model).toLowerCase() : "normal";
      const code = String(r.state || "").toLowerCase();
      const withdrawn = code === "rejected" && r.records?.[r.records.length - 1]?.action === "withdraw";
      const stateView = (withdrawn ? CHG_WITHDRAWN : CHG_STATES[code]) || { stage: "open", tone: "neutral", label: ["상태 기록 없음", "State not recorded"], say: ["지금 상태가 기록되지 않았습니다.", "The current state is not recorded."] };
      return { ...r, id: String(r.change_id || ""), type, stateView, startMs: chgMs(r.planned_start_utc), endMs: chgMs(r.planned_end_utc) };
    }
    function chgReadWindow(w) {
      const kindView = CHG_WINDOW_KINDS[String(w.window_kind || "").toLowerCase()] || CHG_WINDOW_KINDS.maintenance;
      return { ...w, id: String(w.window_id || ""), kindView, startMs: chgMs(w.start_utc), endMs: chgMs(w.end_utc) };
    }

    const chgRows = (name) => (chgData[name]?.ok ? chgData[name].rows : []);
    const chgLeaf = (raw) => opsPlaceName(String(raw || "").split("/").filter(Boolean).pop() || "");
    const chgScopeText = (raw) => (chgScopeKey(raw) === "*" ? opsTx("모든 대상", "Every target") : String(raw || "").endsWith("/*") ? opsTx(`${chgLeaf(raw.slice(0, -2))} · 안의 리소스 모두 포함`, `${chgLeaf(raw.slice(0, -2))} with everything in it`) : String(raw || "").endsWith("*") ? opsTx(`${raw} 아래 전체`, `Everything under ${raw}`) : chgLeaf(raw) || opsTx("기록 없음", "Not recorded"));
    const chgTitle = (r) => String(r.summary || "").trim() || chgLeaf(r.target_scope) || r.id;
    const chgRange = (a, b) => (a && b ? `${formatEventClockWithDate(a)} – ${formatEventClockWithDate(b)}` : "");
    /** Short day and time for a table cell. */
    function chgShort(ms) {
      if (!ms) return "";
      return new Intl.DateTimeFormat(opsTx("ko-KR", "en-US"), { timeZone: chgZone(), month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false }).format(new Date(ms));
    }
    const chgIcon = (raw) => mkIcon(safeIcon(iconForResourceType(liveRefType(`${raw || ""}/`) || String(raw || "")), "/azure-icons/resource-graph.svg"), "ops-ico-sm");
    const chgUnread = (name) => (chgData[name] === null
      ? window.FdaiParts.loading(4)
      : window.FdaiParts.state("unavailable", {
        title: { requests: opsTx("변경 요청을 읽지 못했습니다", "The change requests could not be read"), windows: opsTx("변경 일정을 읽지 못했습니다", "The change calendar could not be read"), unauthorized: opsTx("외부 변경을 읽지 못했습니다", "The outside changes could not be read") }[name],
        text: opsTx("없다는 뜻이 아닙니다. 연결을 확인한 뒤 다시 시도하세요.", "This does not mean that there are none. Check the connection and try again."),
        onRetry: () => loadChangeScreens(true),
      }));

    /* ---- change requests ---- */
    function chgFiltered() {
      const q = chgQuery.trim().toLowerCase();
      const order = { run: 0, open: 1, done: 2 };
      return chgRows("requests").filter((r) => (chgType === "all" || r.type === chgType)
        && (chgStage === "all" || r.stateView.stage === chgStage)
        && (!q || `${r.id} ${r.summary} ${r.target_scope} ${r.requested_by} ${r.external_ticket_ref}`.toLowerCase().includes(q)))
        .sort((a, b) => order[a.stateView.stage] - order[b.stateView.stage] || (a.stateView.stage === "done" ? b.startMs - a.startMs : (a.startMs || Infinity) - (b.startMs || Infinity) || 0));
    }

    function chgChoose(values) {
      if (values.type) chgType = values.type;
      if (values.stage) chgStage = values.stage;
      chgPage = 1;
      opsWriteUrl({ type: chgType === "all" ? null : chgType, stage: chgStage === "all" ? null : chgStage });
      renderChangeRequests();
    }

    function chgRow(r) {
      const label = (ko, en) => ({ attrs: { "data-label": opsTx(ko, en) } });
      const blocked = chgBlocks(r, chgRows("windows"));
      return window.FdaiParts.drawer.bindRow(domEl("tr", { attrs: { "data-chg-id": r.id } },
        domEl("td", { className: "ops-cell-main" }, domEl("div", { className: "ops-cell-res" }, chgIcon(r.target_scope),
          domEl("div", null, domEl("strong", { text: chgTitle(r) }), domEl("small", { text: chgScopeText(r.target_scope) })))),
        domEl("td", { ...label("유형", "Type"), text: opsTx(...CHG_TYPE_TEXT[r.type]) }),
        domEl("td", label("단계", "State"), window.FdaiParts.badge(opsTx(...r.stateView.label), r.stateView.tone)),
        domEl("td", { ...label("예정 시각", "Planned"), className: "ops-cell-time" }, r.startMs ? chgShort(r.startMs) : opsTx("정하지 않음", "Not set"),
          blocked.length ? domEl("small", { className: "chg-warn", text: opsTx("동결 기간과 겹침", "Runs into a freeze") }) : null),
        domEl("td", { ...label("위험도", "Risk"), text: CHG_RISK_TEXT[r.risk_tier] ? opsTx(...CHG_RISK_TEXT[r.risk_tier]) : opsTx("기록 없음", "Not recorded") })
      ), (node) => openChangeRequest(r, node));
    }

    function renderChangeRequests() {
      const body = document.getElementById("chgReqListBody");
      const state = document.getElementById("chgReqState");
      const wrap = document.getElementById("chgReqTableWrap");
      if (!body || !state || !wrap || !window.FdaiParts) return;
      const parts = window.FdaiParts;
      const read = Boolean(chgData.requests?.ok);
      const all = chgRows("requests");
      const inStage = (stage) => all.filter((r) => r.stateView.stage === stage);
      const waiting = all.filter((r) => r.state === "pending_approval");
      const undone = all.filter((r) => r.state === "rolled_back");
      const running = inStage("run");
      const one = opsTx("건", "");
      document.getElementById("chgFigures")?.replaceChildren(...parts.figures([
        { label: opsTx("지금 진행 중", "Running now"), value: read ? running.length : null, unit: one, note: running[0] ? chgTitle(running[0]) : "", onOpen: () => chgChoose({ type: "all", stage: "run" }) },
        { label: opsTx("승인 대기", "Waits for approval"), value: read ? waiting.length : null, unit: one, note: waiting[0] ? chgTitle(waiting[0]) : "", onOpen: () => chgChoose({ type: "all", stage: "open" }) },
        { label: opsTx("되돌린 변경", "Undone changes"), value: read ? undone.length : null, unit: one, alert: undone.length > 0, note: undone.length ? opsTx("이유를 확인하세요", "Check the reason") : "", onOpen: () => chgChoose({ type: "all", stage: "done" }) },
      ]).children);
      const count = (n) => (read ? n : NaN);
      opsPaintChips("data-chg-type", chgType, CHG_TYPE_TEXT, Object.fromEntries(Object.keys(CHG_TYPE_TEXT).map((k) => [k, count(k === "all" ? all.length : all.filter((r) => r.type === k).length)])));
      opsPaintChips("data-chg-stage", chgStage, CHG_STAGE_TEXT, Object.fromEntries(["open", "run", "done"].map((k) => [k, count(inStage(k).length)])));
      const total = document.getElementById("chgReqCount");
      const pager = document.getElementById("chgReqPager");
      const blank = (node) => {
        wrap.hidden = true;
        body.replaceChildren();
        pager?.replaceChildren();
        if (total) total.textContent = "";
        state.replaceChildren(node);
      };
      if (!read) return blank(chgUnread("requests"));
      if (!all.length) {
        return blank(parts.state("empty", {
          title: opsTx("등록된 변경 요청이 없습니다", "No change request is registered"),
          text: opsTx("위의 변경 요청 등록 버튼으로 계획한 변경을 남기세요. FDAI가 제안한 조치는 승인 요청 화면에 있습니다.", "Use the button above to register a planned change. Actions that FDAI proposes are on the approval screen."),
        }));
      }
      const rows = chgFiltered();
      if (!rows.length) {
        const none = parts.state("empty", { title: opsTx("조건에 맞는 변경 요청이 없습니다", "No change request matches") });
        none.append(parts.button({ label: opsTx("필터 초기화", "Reset filters"), onClick: () => {
          chgQuery = "";
          const inp = document.getElementById("chgSearchInput");
          if (inp) inp.value = "";
          chgChoose({ type: "all", stage: "all" });
        } }));
        return blank(none);
      }
      state.replaceChildren();
      wrap.hidden = false;
      if (total) total.textContent = rows.length === all.length ? opsTx(`${all.length}건`, `${all.length}`) : opsTx(`${all.length}건 중 ${rows.length}건`, `${rows.length} of ${all.length}`);
      chgPage = Math.min(Math.max(1, chgPage), Math.ceil(rows.length / CHG_PAGE_SIZE));
      body.replaceChildren(...rows.slice((chgPage - 1) * CHG_PAGE_SIZE, chgPage * CHG_PAGE_SIZE).map(chgRow));
      pager?.replaceChildren(...(rows.length > CHG_PAGE_SIZE ? [buildTablePager(rows.length, CHG_PAGE_SIZE, chgPage, (p) => { chgPage = p; renderChangeRequests(); })] : []));
    }

    function openChangeRequest(r, trigger) {
      const blocked = chgBlocks(r, chgRows("windows"));
      const off = (id) => Boolean(window.fdaiIsPanelDisabled?.(id));
      const back = opsRollbackText(r.rollback_ref);
      const need = Number(r.quorum_required) || 0;
      const got = Number(r.quorum_approved) || 0;
      const links = [
        r.stateView.audit && !off("audit") ? { label: opsTx("운영 이력 열기", "Open the audit log"), href: "/evidence/audit" } : null,
        blocked.length && !off("change-calendar") ? { label: opsTx("변경 캘린더 열기", "Open the change calendar"), href: "/operations/change-calendar" } : null,
        r.stateView.stage !== "done" && !off("blast-radius") ? { label: opsTx("변경 영향 살펴보기", "See what it affects"), href: "/governance/blast-radius" } : null,
      ].filter(Boolean);
      const steps = [!blocked.length ? "" : r.state === "approved" ? opsTx("승인한 뒤에 동결이 등록되었습니다. 요청을 취소하고 다시 등록해 소유자 승인을 받으세요.", "The freeze was registered after the approval. Withdraw the request and register it again, so that an owner can approve it.") : opsTx("동결 기간과 겹칩니다. 소유자 한 명의 승인을 받거나 일정을 옮기세요.", "It runs into a freeze. Ask one owner to approve it, or move it out of the freeze."), r.stateView.next ? opsTx(...r.stateView.next) : ""].filter(Boolean);
      return window.FdaiParts.drawer.open({
        id: r.id,
        title: chgTitle(r),
        badge: { text: opsTx(...r.stateView.label), tone: r.stateView.tone },
        meta: opsTx(...CHG_TYPE_TEXT[r.type]),
        summary: [
          opsTx(...r.stateView.say),
          opsTx(...CHG_TYPE_SAY[r.type]),
          r.promotion_mode === "enforce" ? "" : opsTx("FDAI는 이 변경을 대신 실행하지 않습니다. 담당자가 직접 바꿉니다.", "FDAI does not carry it out. The person in charge makes the change."),
        ],
        targets: [{ name: chgScopeText(r.target_scope), ref: r.target_scope, icon: iconForResourceType(liveRefType(`${r.target_scope || ""}/`) || r.target_scope) }],
        facts: [
          [opsTx("예정 시각", "Planned"), chgRange(r.startMs, r.endMs), opsTx("일정을 정하지 않았습니다", "No time was set")],
          [opsTx("위험도", "Risk"), CHG_RISK_TEXT[r.risk_tier] ? opsTx(...CHG_RISK_TEXT[r.risk_tier]) : ""],
          [opsTx("승인", "Approvals"), need ? opsTx(`${need}명 중 ${got}명`, `${got} of ${need}`) : opsTx("필요 없음", "Not needed")],
          chgLetThrough(r).length ? [opsTx("동결 기간", "Freeze"), opsTx(`소유자 ${personName(r.records.find((x) => x.let_through?.length))} 승인으로 통과`, `Let through by owner ${personName(r.records.find((x) => x.let_through?.length))}`)] : null,
          [opsTx("되돌리는 방법", "Way back"), back ? opsTx(...back) : ""],
          [opsTx("요청한 쪽", "Requested by"), r.requested_by ? r.requested_by_name || opsTx(hActor(r.requested_by), opsEnOf(hActor(r.requested_by))) : ""],
          r.external_ticket_ref ? [opsTx("외부 티켓", "Outside ticket"), r.external_ticket_ref] : null,
        ].filter(Boolean),
        flow: chgHistory(r),
        sections: [
          chgRequestActs(r),
          blocked.length ? { title: opsTx("겹치는 동결 기간", "Freezes in the way"), count: String(blocked.length), list: blocked.map((w) => ({ name: w.title || w.id, sub: chgRange(w.startMs, w.endMs), badge: { text: opsTx(...w.kindView.label), tone: w.kindView.tone }, onOpen: (node) => openChangeWindow(w, node) })) } : null,
          opsDrawerTools({ change_id: r.id, type: r.type, state: r.state, risk_tier: r.risk_tier, target_scope: r.target_scope, planned_start_utc: r.planned_start_utc, planned_end_utc: r.planned_end_utc, summary: r.summary }, "변경 요청", chgTitle(r), r.id),
        ].filter(Boolean),
        next: steps.length || links.length ? { steps, links } : null,
        refs: [[opsTx("변경 요청 번호", "Change request ID"), r.id], [opsTx("대상 원본", "Target ID"), r.target_scope], [opsTx("되돌리기 기록", "Rollback reference"), r.rollback_ref], [opsTx("중복 방지 번호", "Idempotency key"), r.idempotency_key], [opsTx("근거 지문", "Evidence digest"), r.evidence_digest]],
        context: { source_domain: "operations", source_panel: "change-requests", entity_kind: "change_request", entity_id: r.id },
      }, trigger);
    }

    /** The five checks as a list; with a sample result each row says how it went. */
    function renderChangeGates() {
      const host = document.getElementById("chgGateList");
      if (!host || !window.FdaiParts) return;
      const result = new Map((chgSampleView?.five_gates || []).map((g) => [g.gate_name, g.status]));
      host.replaceChildren(...Object.entries(CHG_GATES).map(([id, [name, say]]) => {
        const st = CHG_GATE_STATES[result.get(id)];
        return domEl("li", null, domEl("div", null, domEl("strong", { text: opsTx(...name) }), domEl("small", { text: opsTx(...say) })), st ? window.FdaiParts.badge(opsTx(st[0], st[1]), st[2]) : null);
      }));
      const box = document.getElementById("chgDryRunResultBox");
      const said = document.getElementById("chgDryRunSaid");
      if (!box || !said) return;
      box.hidden = !chgSampleText;
      const outcome = CHG_OUTCOMES[chgSampleView?.evaluation?.outcome];
      said.textContent = chgSampleView
        ? `${opsTx("예시 변경의 결과: ", "Result for the sample change: ")}${outcome ? opsTx(...outcome) : opsTx("판정을 받지 못했습니다.", "No verdict was given.")}`
        : opsTx("점검을 실행하지 못했습니다. 잠시 뒤 다시 시도하세요.", "The checks could not run. Try again in a moment.");
    }

    /** Runs the checks on invented values. Nothing is stored or changed. */
    async function runChangeSample(btn) {
      if (btn.disabled) return;
      btn.disabled = true;
      btn.textContent = opsTx("점검하는 중", "Checking");
      try {
        const start = Date.now() + 86400000;
        const res = await fetch("/api/v1/changes/evaluate", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({
            request: {
              change_id: "CHG-DRYRUN-PREVIEW", change_model: "normal", state: "assessed", risk_tier: "A3", promotion_mode: "shadow",
              target_scope: "sub-prod/rg-core", affected_resources: ["aks-core-01"], summary: "Sample change for the five checks", requested_by: "console-operator",
              planned_start_utc: new Date(start).toISOString(), planned_end_utc: new Date(start + 3600000).toISOString(),
              rollback_ref: "git:revert/preview", idempotency_key: "dryrun-preview-01", evidence_digest: "preview-ev-01", quorum_required: 1, quorum_approved: 0, external_ticket_ref: null,
            },
            gate_inputs: {
              policy_what_if_passed: true, policy_what_if_fresh: true, baseline_drift_clear: true, blast_radius_resources: 2, blast_radius_limit: 5,
              active_sev1_sev2_incidents: 0, has_blocking_conflict: false, in_freeze_window: false, emergency_freeze_override_allowed: true, all_seven_safeguards_ready: true,
            },
          }),
        });
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        chgSampleView = await res.json();
        const ev = chgSampleView.evaluation || {};
        chgSampleText = JSON.stringify({ outcome: ev.outcome, admitted: ev.admitted, fail_closed: ev.fail_closed, blocking_reasons: ev.blocking_reasons, five_gates: chgSampleView.five_gates, canonical_digest: chgSampleView.canonical_digest }, null, 2);
      } catch (err) {
        window.__fdaiReportDiag?.("operations", err);
        chgSampleView = null;
        chgSampleText = "not_measured";
      } finally {
        btn.disabled = false;
        btn.textContent = opsTx("예시로 점검해 보기", "Try the checks on a sample");
        renderChangeGates();
      }
    }

    /* ---- change calendar ---- */
    /** Everything on the calendar: the windows, and the requests that have a planned time. */
    function chgEvents() {
      return [
        ...chgRows("windows").filter((w) => w.active && w.startMs && w.endMs).map((w) => ({ id: w.id, from: w.startMs, to: w.endMs, name: w.title || w.id, kind: opsTx(...w.kindView.label), tone: w.kindView.tone, rank: w.kindView.blocks ? 0 : 2, open: (node) => openChangeWindow(w, node) })),
        ...chgRows("requests").filter((r) => chgPlanned(r) && r.state !== "rejected").map((r) => ({ id: r.id, from: r.startMs, to: r.endMs, name: chgTitle(r), kind: opsTx("변경", "Change"), tone: "human", rank: 1, open: (node) => openChangeRequest(r, node) })),
      ].sort((a, b) => a.rank - b.rank || a.from - b.from);
    }

    function openChangeDay(day, list, trigger) {
      return window.FdaiParts.drawer.open({
        id: day,
        title: new Intl.DateTimeFormat(opsTx("ko-KR", "en-US"), { timeZone: "UTC", year: "numeric", month: "long", day: "numeric", weekday: "long" }).format(new Date(`${day}T00:00:00Z`)),
        summary: [opsTx(`이날 일정이 ${list.length}건 있습니다.`, `${list.length} entries on this day.`)],
        sections: [{ title: opsTx("일정", "Entries"), count: String(list.length), list: list.map((e) => ({ name: e.name, sub: chgRange(e.from, e.to), badge: { text: e.kind, tone: e.tone }, onOpen: e.open })) }],
        context: { source_domain: "operations", source_panel: "change-calendar", entity_kind: "change_request" },
      }, trigger);
    }

    function renderChangeMonth() {
      const host = document.getElementById("chgMonth");
      if (!host) return;
      const today = chgDay(Date.now());
      const month = chgMonth || today.slice(0, 7);
      const events = chgEvents().map((e) => ({ ...e, first: chgDay(e.from), last: chgDay(e.to - 1) }));
      const name = document.getElementById("chgMonthName");
      if (name) name.textContent = new Intl.DateTimeFormat(opsTx("ko-KR", "en-US"), { timeZone: "UTC", year: "numeric", month: "long" }).format(new Date(`${month}-01T00:00:00Z`));
      const week = new Intl.DateTimeFormat(opsTx("ko-KR", "en-US"), { timeZone: "UTC", weekday: "short" });
      const heads = [0, 1, 2, 3, 4, 5, 6].map((d) => domEl("span", { className: "chg-week", text: week.format(new Date(Date.UTC(2023, 0, 1 + d))) }));
      host.replaceChildren(...heads, ...chgMonthDays(month).map((day) => {
        const list = events.filter((e) => e.first <= day && day <= e.last);
        const shown = list.length > 3 ? list.slice(0, 2) : list;
        const cell = domEl("div", { className: `chg-day${day.slice(0, 7) === month ? "" : " is-out"}${day === today ? " is-today" : ""}` },
          domEl("time", { attrs: { datetime: day, ...(day === today ? { "aria-current": "date" } : {}) }, text: String(Number(day.slice(8))) }),
          ...shown.map((e) => domEl("button", { type: "button", className: `chg-event tone-${e.tone}`, attrs: { "data-action-surface": "none", "data-no-float-open": "true", title: `${e.kind} · ${e.name}`, "aria-label": `${e.kind} · ${e.name}` }, on: { click: (ev) => e.open(ev.currentTarget) } }, domEl("span", { text: e.name }))),
          list.length > shown.length ? domEl("button", { type: "button", className: "chg-more", attrs: { "data-action-surface": "none", "data-no-float-open": "true", "aria-label": opsTx(`일정 ${list.length}건 모두 보기`, `Show all ${list.length} entries`) }, text: `+${list.length - shown.length}`, on: { click: (ev) => openChangeDay(day, list, ev.currentTarget) } }) : null);
        return cell;
      }));
    }

    function openChangeWindow(w, trigger) {
      const phase = chgWindowPhase(w);
      const hit = chgRows("requests").filter((r) => chgBlocks(r, [w]).length);
      const off = (id) => Boolean(window.fdaiIsPanelDisabled?.(id));
      const through = chgData.windows?.through;
      const passed = Array.isArray(through) ? through.filter((x) => x.window_ids?.includes(w.id)) : through === null ? null : [];
      const passedRequests = chgRows("requests").filter((r) => chgLetThrough(r).includes(w.id));
      const phaseText = { now: opsTx("지금 적용 중", "In effect now"), next: opsTx("예정", "Upcoming"), past: opsTx("끝남", "Over"), off: opsTx("꺼짐", "Switched off") }[phase];
      return window.FdaiParts.drawer.open({
        id: w.id,
        title: w.title || w.id,
        badge: { text: opsTx(...w.kindView.label), tone: phase === "past" || phase === "off" ? "neutral" : w.kindView.tone },
        meta: phaseText,
        summary: [
          phase === "past" ? opsTx("끝난 일정입니다. 지금은 아무 변경도 막지 않습니다.", "This is over. It blocks nothing now.")
            : phase === "off" ? opsTx("꺼 둔 일정입니다. 아무 변경도 막지 않습니다.", "This is switched off. It blocks nothing.")
            : opsTx(...w.kindView.say),
          w.kindView.blocks && (phase === "now" || phase === "next") ? (w.emergency_override_allowed ? opsTx("긴급 변경은 소유자가 없어도 승인자 두 명이 승인하면 진행됩니다.", "An emergency change also passes without an owner when two approvers approve it.") : opsTx("긴급 변경도 소유자 승인이 필요합니다.", "An emergency change needs an owner too.")) : "",
        ],
        targets: [{ name: chgScopeText(w.scope_pattern), ref: w.scope_pattern }],
        facts: [
          [opsTx("시작", "Starts"), w.startMs ? formatEventClockWithDate(w.startMs) : ""],
          [opsTx("끝", "Ends"), w.endMs ? formatEventClockWithDate(w.endMs) : ""],
          [opsTx("등록한 시간대", "Entered in time zone"), w.timezone],
          [opsTx("등록한 사람", "Registered by"), personName(w.records?.find((x) => x.action === "register")), opsTx("등록 기록이 없습니다", "Nothing was recorded")],
        ],
        flow: chgHistory(w),
        sections: [
          chgWindowActs(w),
          hit.length ? { title: opsTx("이 기간에 걸리는 변경 요청", "Change requests in this time"), count: String(hit.length), list: hit.map((r) => ({ name: chgTitle(r), sub: chgRange(r.startMs, r.endMs), badge: { text: opsTx(...r.stateView.label), tone: r.stateView.tone }, onOpen: (node) => openChangeRequest(r, node) })) } : null,
          passedRequests.length ? { title: opsTx("소유자가 허용한 변경 요청", "Change requests that an owner let through"), count: String(passedRequests.length), list: passedRequests.map((r) => ({ name: chgTitle(r), sub: [personName(r.records.find((x) => x.let_through?.includes(w.id))), chgRange(r.startMs, r.endMs)].filter(Boolean).join(" · "), badge: { text: opsTx(...r.stateView.label), tone: r.stateView.tone }, onOpen: (node) => openChangeRequest(r, node) })) } : null,
          w.kindView.blocks && passed === null ? { title: opsTx("FDAI가 실행한 조치", "What FDAI did in this time"), empty: opsTx("기록을 읽지 못했습니다. 없다는 뜻이 아닙니다.", "The record could not be read. This does not mean that there is nothing.") } : null,
          passed?.length ? { title: opsTx("소유자가 허용한 FDAI 조치", "FDAI actions that an owner let through"), count: String(passed.length), list: passed.map((x) => ({
            name: chgLeaf(x.resource_id), sub: [taskActionName(x.action_type), personName(x, "by"), x.at_ms ? formatEventClockWithDate(Number(x.at_ms)) : ""].filter(Boolean).join(" · "),
            onOpen: off("hil-queue") ? undefined : () => { location.href = buildPanelItemUrl("hil-queue", x.approval_id); },
          })) } : null,
          opsDrawerTools({ window_id: w.id, kind: w.window_kind, title: w.title, scope: w.scope_pattern, start_utc: w.start_utc, end_utc: w.end_utc }, "변경 일정", w.title || w.id, w.id),
        ].filter(Boolean),
        next: hit.length ? { text: opsTx("급한 변경 요청은 소유자 승인을 받고, 아니면 일정을 이 기간 밖으로 옮기세요.", "Ask an owner to approve what cannot wait, and move the other requests out of this time."), links: off("change-requests") ? [] : [{ label: opsTx("변경 관리 열기", "Open the change requests"), href: "/operations/change-requests" }] } : null,
        refs: [[opsTx("일정 번호", "Window ID"), w.id], [opsTx("대상 원본", "Target pattern"), w.scope_pattern]],
        context: { source_domain: "operations", source_panel: "change-calendar", entity_kind: "change_request", entity_id: w.id },
      }, trigger);
    }

    function openOutsideChange(u, trigger) {
      const sev = OPS_SEVERITY_TEXT[u.severity] ? opsTx(...OPS_SEVERITY_TEXT[u.severity]) : opsTx("기록 없음", "Not recorded");
      const unknown = !u.actor_principal || u.actor_principal === "azure-arm-delta";
      const off = (id) => Boolean(window.fdaiIsPanelDisabled?.(id));
      return window.FdaiParts.drawer.open({
        id: u.finding_id,
        title: opsTx(`${chgLeaf(u.resource_id)} · 요청 없이 바뀜`, `${chgLeaf(u.resource_id)} · changed without a request`),
        badge: { text: sev, tone: u.severity === "critical" ? "sec" : "sre" },
        summary: [
          opsTx("Azure에서 바뀐 기록은 있지만 그 시각에 맞는 승인된 변경 요청이 없습니다.", "Azure recorded a change, but no approved change request covers that time."),
          opsTx("포털이나 명령으로 직접 바꿨을 수 있습니다. 잘못된 변경이라는 뜻은 아닙니다.", "Someone may have used the portal or a command. It does not have to be a wrong change."),
        ],
        targets: [{ name: chgLeaf(u.resource_id), ref: u.resource_id, icon: iconForResourceType(liveRefType(`${u.resource_id || ""}/`) || u.resource_id) }],
        facts: [
          [opsTx("찾은 시각", "Found at"), chgMs(u.detected_at_utc) ? formatEventClockWithDate(chgMs(u.detected_at_utc)) : ""],
          [opsTx("바꾼 계정", "Changed by"), unknown ? "" : u.actor_principal, opsTx("Azure 기록에 계정이 없었습니다", "The Azure record named no account")],
          [opsTx("찾은 곳", "Found in"), u.source_feed === "azure_inventory_observer" ? opsTx("Azure 변경 기록", "Azure change records") : u.source_feed],
          [opsTx("수정 요청", "Fix request"), u.remediation_pr_ref || opsTx("없음", "None")],
        ],
        sections: [opsDrawerTools({ finding_id: u.finding_id, resource_id: u.resource_id, severity: u.severity, detected_at_utc: u.detected_at_utc }, "요청 없이 바뀐 리소스", chgLeaf(u.resource_id), u.finding_id)],
        next: {
          steps: [opsTx("바꾼 사람에게 의도한 변경인지 확인하세요.", "Ask the person who changed it whether it was meant."), opsTx("의도하지 않은 변경이면 되돌리세요. 다음부터는 바꾸기 전에 변경 요청을 등록하세요.", "If it was not, undo it. Next time, register a change request before the change.")],
          links: [off("configuration-baselines") ? null : { label: opsTx("설정 기준 확인", "Check the baselines"), href: "/operations/configuration-baselines" }, off("incidents") ? null : { label: opsTx("관련 장애 확인", "Check related incidents"), href: "/operations/incidents" }].filter(Boolean),
        },
        refs: [[opsTx("찾은 기록 번호", "Finding ID"), u.finding_id], [opsTx("리소스 원본", "Resource ID"), u.resource_id], [opsTx("맞춰 본 요청", "Matched request"), u.matched_change_id]],
        context: { source_domain: "operations", source_panel: "change-calendar", entity_kind: "azure_resource", entity_id: u.resource_id },
      }, trigger);
    }

    function renderChangeCalendar() {
      const body = document.getElementById("chgCalWindowsBody");
      const state = document.getElementById("chgCalState");
      const wrap = document.getElementById("chgCalTableWrap");
      if (!body || !state || !wrap || !window.FdaiParts) return;
      const parts = window.FdaiParts;
      const now = Date.now();
      const read = Boolean(chgData.windows?.ok);
      const all = chgRows("windows").map((w) => ({ w, phase: chgWindowPhase(w, now) }));
      const live = all.filter((x) => x.phase === "now");
      const frozen = live.filter((x) => x.w.kindView.blocks).map((x) => x.w);
      const next = all.filter((x) => x.phase === "next").map((x) => x.w).sort((a, b) => a.startMs - b.startMs);
      const requests = chgRows("requests");
      const hits = requests.filter((r) => chgBlocks(r, chgRows("windows")).length);
      const outside = chgRows("unauthorized");
      const outsideTotal = chgData.unauthorized?.total || outside.length;
      // Without a single request there is nothing to compare with, so a zero would claim a check that never ran.
      const compared = Boolean(chgData.unauthorized?.ok) && (requests.length > 0 || outside.length > 0);
      const one = opsTx("건", "");
      document.getElementById("chgCalFigures")?.replaceChildren(...parts.figures([
        { label: opsTx("지금 막힌 기간", "Freezes in effect"), value: read ? frozen.length : null, unit: one, alert: frozen.length > 0, note: !read ? "" : frozen[0] ? frozen[0].title : opsTx("지금은 변경할 수 있습니다", "Changes are possible now"), ...(frozen[0] ? { onOpen: (node) => openChangeWindow(frozen[0], node) } : {}) },
        { label: opsTx("다음 일정", "Next entry"), value: read ? (next[0] ? chgShort(next[0].startMs) : opsTx("없음", "None")) : null, note: next[0]?.title || "", ...(next[0] ? { onOpen: (node) => openChangeWindow(next[0], node) } : {}) },
        { label: opsTx("동결과 겹치는 변경", "Changes in a freeze"), value: read && chgData.requests?.ok ? hits.length : null, unit: one, alert: hits.length > 0, note: hits[0] ? chgTitle(hits[0]) : "", ...(hits[0] ? { onOpen: (node) => openChangeRequest(hits[0], node) } : {}) },
        { label: opsTx("요청 없이 바뀐 리소스", "Changed without a request"), value: compared ? outsideTotal : null, unit: one, alert: outside.length > 0, note: chgAlerts?.mode === "off" ? opsTx("알림 꺼짐", "Messages are off") : compared || !chgData.unauthorized?.ok ? "" : opsTx("맞춰 볼 변경 요청이 없습니다", "No change request to compare with"), ...(outside[0] ? { onOpen: () => document.getElementById("chgUnauthCard")?.scrollIntoView({ block: "start", behavior: "smooth" }) } : {}) },
      ]).children);

      // An unread calendar must not look like a month without entries.
      ["chgMonth", "chgLegend"].forEach((id) => { const el = document.getElementById(id); if (el) el.hidden = !read; });
      renderChangeMonth();
      const isPast = (x) => x.phase === "past" || x.phase === "off";
      const shown = all.filter((x) => chgWindowView === "all" || (chgWindowView === "past") === isPast(x))
        .sort((a, b) => Number(isPast(a)) - Number(isPast(b)) || (isPast(a) ? b.w.endMs - a.w.endMs : a.w.startMs - b.w.startMs));
      const count = (n) => (read ? n : NaN);
      opsPaintChips("data-chg-window", chgWindowView, CHG_WINDOW_VIEW_TEXT, { open: count(all.filter((x) => !isPast(x)).length), past: count(all.filter(isPast).length), all: count(all.length) });
      const blank = (node) => { wrap.hidden = true; body.replaceChildren(); state.replaceChildren(node); };
      if (!read) blank(chgUnread("windows"));
      else if (!shown.length) {
        blank(all.length
          ? parts.state("empty", { title: opsTx("조건에 맞는 일정이 없습니다", "No entry matches"), text: opsTx("위에서 다른 보기를 고르세요.", "Choose another view above.") })
          : parts.state("empty", { title: opsTx("등록된 점검·동결 일정이 없습니다", "No maintenance or freeze is registered"), text: opsTx("일정 때문에 막히는 변경은 없습니다.", "No change is blocked by the calendar.") }));
      } else {
        state.replaceChildren();
        wrap.hidden = false;
        const label = (ko, en) => ({ attrs: { "data-label": opsTx(ko, en) } });
        const phases = { now: ["지금", "Now", "sre"], next: ["예정", "Upcoming", "neutral"], past: ["끝남", "Over", "neutral"], off: ["꺼짐", "Switched off", "neutral"] };
        body.replaceChildren(...shown.map(({ w, phase }) => parts.drawer.bindRow(domEl("tr", { className: phase === "past" || phase === "off" ? "is-done" : "", attrs: { "data-window-id": w.id } },
          domEl("td", { className: "ops-cell-main" }, domEl("strong", { text: w.title || w.id }), domEl("small", { text: chgScopeText(w.scope_pattern) })),
          domEl("td", label("종류", "Kind"), parts.badge(opsTx(...w.kindView.label), w.kindView.tone)),
          domEl("td", { ...label("시작", "Starts"), className: "ops-cell-time", text: chgShort(w.startMs) }),
          domEl("td", { ...label("끝", "Ends"), className: "ops-cell-time", text: chgShort(w.endMs) }),
          domEl("td", { ...label("상태", "State") }, mkStatusInline(phase === "now" ? w.kindView.tone : "neutral", opsTx(phases[phase][0], phases[phase][1]), true))
        ), (node) => openChangeWindow(w, node))));
      }

      const host = document.getElementById("chgUnauthBody");
      const n = document.getElementById("chgUnauthCount");
      if (n) n.textContent = !compared ? "" : outsideTotal > outside.length ? opsTx(`전체 ${outsideTotal.toLocaleString()}건 중 최근 ${outside.length}건`, `Latest ${outside.length} of ${outsideTotal.toLocaleString()}`) : opsTx(`${outside.length}건`, String(outside.length));
      chgDrawAlertChoice();
      if (!host) return;
      if (!chgData.unauthorized?.ok) host.replaceChildren(chgUnread("unauthorized"));
      else if (!compared) host.replaceChildren(parts.state("unavailable", { title: opsTx("아직 맞춰 보지 못했습니다", "Nothing to compare with yet"), text: opsTx("Azure에서 바뀐 기록을 변경 요청과 맞춰 봅니다. 등록된 변경 요청이 하나도 없어 판단하지 않았습니다. 바뀐 것이 없다는 뜻은 아닙니다.", "Changes in Azure are compared with the change requests. There is no request yet, so nothing was judged. It does not mean that nothing changed.") }));
      else if (!outside.length) host.replaceChildren(parts.state("empty", { title: opsTx("요청 없이 바뀐 리소스가 없습니다", "Nothing changed without a request") }));
      else host.replaceChildren(parts.list(outside.map((u) => ({
        title: chgLeaf(u.resource_id),
        sub: [u.actor_principal && u.actor_principal !== "azure-arm-delta" ? u.actor_principal : opsTx("계정 기록 없음", "Account not recorded"), chgShort(chgMs(u.detected_at_utc))].join(" · "),
        badge: parts.badge(OPS_SEVERITY_TEXT[u.severity] ? opsTx(...OPS_SEVERITY_TEXT[u.severity]) : opsTx("기록 없음", "Not recorded"), u.severity === "critical" ? "sec" : "sre"),
        onOpen: (node) => openOutsideChange(u, node),
      })), { page: 15 }));
    }

    /* ---- reading and drawing ---- */
    function renderChangeScreens() {
      renderChangeRequests();
      renderChangeGates();
      renderChangeCalendar();
      if (CHG_PANELS.includes(activePanelId())) window.FdaiParts?.drawer.syncLink();
    }

    async function loadChangeScreens(force = false) {
      if (!CHG_PANELS.includes(activePanelId()) || chgReading) return chgReading;
      if (!force && Date.now() - chgReadAt < 60000) return renderChangeScreens();
      const read = async (name, path, key, shape) => {
        try {
          const res = await fetch(path, { headers: { Accept: "application/json" } });
          const data = res.ok ? await res.json() : null;
          const rows = data?.measurement_status === "measured" && Array.isArray(data[key]) ? data[key].map(shape) : null;
          chgData[name] = rows ? { ok: true, rows, total: Number(data.count) || rows.length, through: data.let_through } : { ok: false };
          if (name === "unauthorized") chgAlerts = data?.alerts || null;
        } catch (err) {
          window.__fdaiReportDiag?.("operations", err);
          chgData[name] = { ok: false };
        }
      };
      renderChangeScreens();
      chgReading = Promise.all([
        read("requests", "/api/v1/changes/requests", "items", chgReadRequest),
        read("windows", "/api/v1/changes/calendar", "windows", chgReadWindow),
        read("unauthorized", "/api/v1/changes/unauthorized", "items", (u) => u),
      ]);
      await chgReading;
      chgReading = null;
      // A failed reading is tried again when the screen opens the next time.
      chgReadAt = Object.values(chgData).every((d) => d?.ok) ? Date.now() : 0;
      renderChangeScreens();
    }

    document.querySelectorAll("[data-chg-type]").forEach((chip) => chip.addEventListener("click", () => chgChoose({ type: chip.getAttribute("data-chg-type") || "all" })));
    document.querySelectorAll("[data-chg-stage]").forEach((chip) => chip.addEventListener("click", () => chgChoose({ stage: chip.getAttribute("data-chg-stage") || "all" })));
    document.querySelectorAll("[data-chg-window]").forEach((chip) => chip.addEventListener("click", () => { chgWindowView = chip.getAttribute("data-chg-window") || "open"; renderChangeCalendar(); }));
    document.querySelectorAll("[data-chg-month]").forEach((btn) => btn.addEventListener("click", () => {
      const step = Number(btn.getAttribute("data-chg-month"));
      chgMonth = step ? chgMonthPlus(chgMonth || chgDay(Date.now()).slice(0, 7), step) : "";
      renderChangeMonth();
    }));
    const chgSearchLater = opsDebounce(() => renderChangeRequests(), 220);
    document.getElementById("chgSearchInput")?.addEventListener("input", (ev) => {
      chgQuery = ev.target.value || "";
      chgPage = 1;
      chgSearchLater();
    });
    opsArrowRows(document.getElementById("chgReqListBody"));
    opsArrowRows(document.getElementById("chgCalWindowsBody"));

    const chgPlain = (r) => Object.fromEntries(["change_id", "change_model", "state", "risk_tier", "promotion_mode", "target_scope", "requested_by", "planned_start_utc", "planned_end_utc", "summary"].map((k) => [k, r[k] ?? ""]));
    document.getElementById("chgCopyMdBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      const rows = chgFiltered();
      const md = [
        `## ${opsTx("변경 요청", "Change requests")} (${rows.length})`,
        ...(rows.length ? rows.map((r) => `- **${chgTitle(r)}** · ${opsTx(...CHG_TYPE_TEXT[r.type])} · ${opsTx(...r.stateView.label)} · ${r.startMs ? chgRange(r.startMs, r.endMs) : opsTx("일정 없음", "no time set")} (${r.id})`) : [`- ${opsTx("없음", "None")}`]),
      ].join("\n");
      try {
        if (typeof window.fdaiCopyText === "function") await window.fdaiCopyText(md, opsTx("변경 요약", "Change summary"));
        else await navigator.clipboard.writeText(md);
        flashBtnFeedback(btn);
      } catch (err) { window.__fdaiReportDiag?.("operations", err); }
    });
    document.getElementById("chgExportCsvBtn")?.addEventListener("click", (ev) => {
      const rows = chgFiltered().map(chgPlain);
      const head = Object.keys(chgPlain({}));
      // A cell that starts like a formula is written as text, so that a spreadsheet does not run it.
      const cell = (v) => `"${String(v).replace(/^([=+\-@\t\r])/, "'$1").replace(/"/g, '""')}"`;
      const url = URL.createObjectURL(new Blob(["\uFEFF" + [head.join(","), ...rows.map((r) => head.map((k) => cell(r[k])).join(","))].join("\n")], { type: "text/csv;charset=utf-8;" }));
      domEl("a", { attrs: { href: url, download: "fdai-change-requests.csv" } }).click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      flashBtnFeedback(ev.currentTarget, "내보냄 ✓");
    });
    document.getElementById("chgExportJsonlBtn")?.addEventListener("click", (ev) => opsExportJsonl(chgFiltered().map(chgPlain), "fdai-change-requests.jsonl", ev.currentTarget));
    document.getElementById("chgPrintViewBtn")?.addEventListener("click", () => {
      opsPushActivity("change_print_view", chgType);
      if (typeof window.fdaiPrintView === "function") window.fdaiPrintView();
      else window.print();
    });
    document.getElementById("chgChecklistBtn")?.addEventListener("click", (ev) => {
      const title = opsTx("변경 전 안전 점검 5가지 확인", "Go through the five checks before a change");
      try {
        if (typeof window.fdaiRunbookChecklist?.add === "function") window.fdaiRunbookChecklist.add({ domain: "operations", panel: "change-requests", title, at: new Date().toISOString() });
        else {
          const key = "fdai-ops-runbook-checklist";
          const cur = JSON.parse(window.localStorage.getItem(key) || "[]");
          cur.unshift({ domain: "operations", panel: "change-requests", title, done: false, at: new Date().toISOString() });
          window.localStorage.setItem(key, JSON.stringify(cur.slice(0, 50)));
        }
        flashBtnFeedback(ev.currentTarget, "체크리스트 추가됨 ✓");
      } catch (err) { window.__fdaiReportDiag?.("operations", err); }
    });
    document.getElementById("chgDryRunBtn")?.addEventListener("click", (ev) => runChangeSample(ev.currentTarget));
    document.getElementById("chgDryRunCopyBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      try {
        if (typeof window.fdaiCopyText === "function") await window.fdaiCopyText(chgSampleText, opsTx("점검 결과", "Check result"));
        else await navigator.clipboard.writeText(chgSampleText);
        flashBtnFeedback(btn);
      } catch (err) { window.__fdaiReportDiag?.("operations", err); }
    });

    function openChangeLink(id) {
      const key = String(id || "").toLowerCase();
      clearDeepLinkNotFound(activePanelId());
      const by = (rows, field) => rows.find((r) => String(r[field] || "").toLowerCase() === key);
      const r = by(chgRows("requests"), "id");
      if (r) return openChangeRequest(r, null);
      const w = by(chgRows("windows"), "id");
      if (w) return openChangeWindow(w, null);
      const u = by(chgRows("unauthorized"), "finding_id");
      if (u) return openOutsideChange(u, null);
      // Only lists that were read can say that the item is gone.
      if (/^\d{4}-/.test(key) || !["requests", "windows", "unauthorized"].every((name) => chgData[name]?.ok)) return false;
      showDeepLinkNotFound(activePanelId(), String(id));
      return false;
    }
    function startChangeScreens() {
      CHG_PANELS.forEach((id) => window.FdaiParts?.drawer.onLink(id, openChangeLink));
      loadChangeScreens();
    }
    if (window.FdaiParts) startChangeScreens();
    else document.addEventListener("DOMContentLoaded", startChangeScreens, { once: true });
    window.addEventListener("fdai:panelchange", () => loadChangeScreens());
    ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, () => { if (CHG_PANELS.includes(activePanelId())) renderChangeScreens(); }));
