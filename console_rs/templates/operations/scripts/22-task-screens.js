// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- 7. WORK THAT RUNS: ACTIONS, REGULAR JOBS, BACKGROUND WORK, AUTOMATIONS, GPUS ----------------
       Five lists with one way of drawing. Each screen says how to read its answer, its columns and its drawer.
       Records of the retired Python Core stay visible, but always as old records and never as running work. */
    const TASK_PAGE_SIZE = 15;
    const TASK_SCREENS = {};
    const TASK_OLD_TEXT = ["오래된 기록", "Old records"];

    const taskMs = (raw) => Date.parse(String(raw || "")) || 0;
    const taskAgo = (ms) => (ms ? opsAgeText((Date.now() - ms) / 1000) : "");
    const taskDays = (ms) => Math.round((Date.now() - ms) / 86400000);
    const taskWhen = (ms) => (ms ? formatEventClockWithDate(ms) : "");
    const taskNumber = (n) => Number(n || 0).toLocaleString();
    const taskOff = (panelId) => Boolean(window.fdaiIsPanelDisabled?.(panelId));
    /** Link of a drawer, or null when this edition does not have the screen. */
    const taskLink = (panelId, label, href) => (taskOff(panelId) ? null : { label, href });
    /** "54 days ago, by the version before this one": the one sentence that every old record starts with. */
    const taskOldSay = (ms) => opsTx(
      `이전 버전의 FDAI가 ${ms ? `${taskDays(ms)}일 전에 ` : ""}남긴 기록입니다. 지금 실행 중인 작업이 아닙니다.`,
      `A record that an earlier version of FDAI left${ms ? ` ${taskDays(ms)} days ago` : ""}. It is not running now.`);

    const taskCell = (ko, en, ...kids) => domEl("td", { attrs: { "data-label": opsTx(ko, en) } }, ...kids);
    const taskMainCell = (icon, name, sub) => domEl("td", { className: "ops-cell-main" }, domEl("div", { className: "ops-cell-res" },
      mkIcon(safeIcon(icon, "/azure-icons/monitor.svg"), "ops-ico-sm"), domEl("div", null, domEl("strong", { text: name }), sub ? domEl("small", { text: sub }) : null)));
    const taskTimeCell = (ko, en, ms, none) => domEl("td", { className: "ops-cell-time", attrs: { "data-label": opsTx(ko, en), ...(ms ? { title: taskWhen(ms), "data-fdai-reltime": new Date(ms).toISOString() } : {}) }, text: taskAgo(ms) || none || opsTx("기록 없음", "Not recorded") });

    /** rows: null while the first answer is on its way, false when it could not be read. */
    function defineTaskScreen(panelId, screen) {
      TASK_SCREENS[panelId] = { rows: null, data: {}, chip: "all", query: "", page: 1, inChip: () => true, note: () => "", ...screen, panelId };
    }
    const taskPart = (s, name) => document.getElementById(s.box + name);

    function hydrateTaskScreen(panelId, data) {
      if (panelId === "background-tasks") followBgInvestigations(data);
      const s = TASK_SCREENS[panelId];
      s.data = data;
      s.rows = s.read(data);
      renderTaskScreen(panelId);
    }
    function clearTaskScreen(panelId, reason) {
      const s = TASK_SCREENS[panelId];
      s.data = {};
      s.rows = reason === OPS_LOADING_REASON ? null : false;
      renderTaskScreen(panelId);
    }

    function taskMatches(s, row) {
      const q = s.query.trim().toLowerCase();
      return s.inChip(row, s.chip) && (!q || `${row.id} ${row.find}`.toLowerCase().includes(q));
    }
    const taskSource = (s) => (Array.isArray(s.rows) ? (s.source ? s.source(s.rows) : s.rows) : []);
    const taskFiltered = (s) => taskSource(s).filter((row) => taskMatches(s, row));

    function chooseTaskChip(panelId, chip) {
      const s = TASK_SCREENS[panelId];
      s.chip = s.chips?.[chip] ? chip : "all";
      s.page = 1;
      opsWriteUrl({ [s.urlName]: s.chip === "all" ? null : s.chip });
      renderTaskScreen(panelId);
    }

    function renderTaskScreen(panelId) {
      const s = TASK_SCREENS[panelId];
      const parts = window.FdaiParts;
      const body = s && taskPart(s, "Body");
      if (!body || !parts) return;
      const read = Array.isArray(s.rows);
      const all = taskSource(s);
      taskPart(s, "Figures")?.replaceChildren(...parts.figures(s.figures(read ? s.data : null, read ? s.rows : [])).children);
      if (s.chips) opsPaintChips(s.chipAttr, s.chip, s.chips, Object.fromEntries(Object.keys(s.chips).map((key) => [key, read ? (s.chipCount?.(key) ?? all.filter((row) => s.inChip(row, key)).length) : NaN])));
      s.paint?.(read);
      const say = taskPart(s, "Say");
      const note = read ? s.note(s.data, s.rows) : "";
      if (say) { say.textContent = note; say.hidden = !note; }
      const wrap = taskPart(s, "Wrap");
      const cards = taskPart(s, "Board");
      const state = taskPart(s, "State");
      const total = taskPart(s, "Count");
      const pager = taskPart(s, "Pager");
      const blank = (node) => {
        wrap.hidden = true;
        if (cards) cards.hidden = true;
        body.replaceChildren();
        pager?.replaceChildren();
        if (total) total.textContent = "";
        state.replaceChildren(node);
      };
      if (s.rows === null) return blank(parts.loading(4));
      if (!read) return blank(opsUnreadState(panelId, opsTx(...s.unread)));
      if (!all.length) return blank(parts.state("empty", { title: opsTx(...s.empty[0]), text: opsTx(...s.empty[1]) }));
      const rows = taskFiltered(s);
      if (!rows.length) {
        const none = parts.state("empty", { title: opsTx("조건에 맞는 항목이 없습니다", "Nothing matches"), text: s.query ? "" : s.noneIn?.(s.chip) || "" });
        none.append(parts.button({ label: opsTx("필터 초기화", "Reset filters"), onClick: () => {
          s.query = "";
          const input = taskPart(s, "SearchInput");
          if (input) input.value = "";
          chooseTaskChip(panelId, "all");
        } }));
        return blank(none);
      }
      state.replaceChildren();
      if (total) total.textContent = s.countText?.(rows, all) || (rows.length === all.length ? opsTx(`${all.length}건`, `${all.length}`) : opsTx(`${all.length}건 중 ${rows.length}건`, `${rows.length} of ${all.length}`));
      const board = cards && s.cards?.();
      if (cards) cards.hidden = !board;
      wrap.hidden = Boolean(board);
      if (board) {
        cards.replaceChildren(...s.board(rows));
        body.replaceChildren();
        pager?.replaceChildren();
      } else {
        s.page = Math.min(Math.max(1, s.page), Math.ceil(rows.length / TASK_PAGE_SIZE));
        body.replaceChildren(...rows.slice((s.page - 1) * TASK_PAGE_SIZE, s.page * TASK_PAGE_SIZE).map((row) => parts.drawer.bindRow(
          domEl("tr", { className: row.old ? "is-old" : "", attrs: { [s.rowAttr]: row.id } }, ...s.cells(row)), (node) => row.open(node))));
        pager?.replaceChildren(...(rows.length > TASK_PAGE_SIZE ? [buildTablePager(rows.length, TASK_PAGE_SIZE, s.page, (p) => { s.page = p; renderTaskScreen(panelId); })] : []));
      }
      if (panelId === activePanelId()) parts.drawer.syncLink();
    }

    /** Takes chip, search text, view and chosen job from the address, also after "back" in the browser. */
    function restoreTaskScreen(panelId, params) {
      const s = TASK_SCREENS[panelId];
      s.chip = s.chips?.[params[s.urlName]] ? params[s.urlName] : "all";
      s.query = params.q || "";
      const input = taskPart(s, "SearchInput");
      if (input) input.value = s.query;
      if (panelId === "scheduler-runs") schedTask = params.task || "all";
      if (panelId === "workflow-apps") wfView = params.view === "schedule" ? "schedule" : "board";
      renderTaskScreen(panelId);
      if (panelId === "processes" && params.proc) openTaskLink(panelId, params.proc);
    }

    /** Opens the item of a link. A link can name the item itself or something it belongs to. */
    function openTaskLink(panelId, id) {
      const s = TASK_SCREENS[panelId];
      if (!Array.isArray(s?.rows)) return false;
      const rows = [...s.rows, ...s.rows.flatMap((row) => row.runs || [])];
      const hit = rows.find((row) => matchesDeepLinkToken(id, [row.id])) || rows.find((row) => matchesDeepLinkToken(id, row.keys || []));
      return hit ? hit.open(null) : false;
    }

    /* ---- actions that run now ---- */
    /** State of an action: tone, name, what it means, and what a person does next. */
    const RUN_STATES = {
      executing: ["sre", ["실행 중", "Running"], ["지금 리소스를 바꾸고 있습니다.", "The resource is being changed now."], ["끝날 때까지 같은 리소스를 직접 바꾸지 마세요.", "Do not change the same resource by hand until it ends."]],
      executed: ["sre", ["결과 확인 중", "Checking"], ["변경을 마쳤고, 효과가 있었는지 확인하고 있습니다.", "The change is done, and its effect is being checked."], ["확인이 끝날 때까지 기다리세요.", "Wait until the check is done."]],
      drill_observed: ["sre", ["되돌리기 준비", "About to undo"], ["훈련으로 바꾼 값을 곧 원래대로 되돌립니다.", "The value that a drill changed will be put back soon."]],
      effect_missing: ["sre", ["효과 없음", "No effect"], ["바꾼 뒤에도 효과가 보이지 않아 되돌릴지 정하고 있습니다.", "The change had no visible effect. Whether to undo it is being decided."], ["리소스 상태를 확인하세요.", "Check the resource."]],
      stopped: ["sec", ["중단됨", "Stopped"], ["바꾼 뒤 상태가 나빠져 멈췄고, 되돌릴지 정하고 있습니다.", "Things got worse after the change, so it stopped. Whether to undo it is being decided."], ["리소스 상태를 바로 확인하세요.", "Check the resource right away."]],
      rolling_back: ["sre", ["되돌리는 중", "Undoing"], ["바꾼 값을 원래대로 되돌리고 있습니다.", "The change is being undone."], ["되돌리기가 끝날 때까지 기다리세요.", "Wait until the change is undone."]],
      planned: ["neutral", ["시작 전", "Not started"], ["계획을 만들었고 아직 시작하지 않았습니다.", "The plan is ready. It has not started."]],
      queued: ["neutral", ["순서 대기", "In line"], ["앞선 작업이 끝나기를 기다립니다.", "It waits for other work to finish."]],
      held: ["sre", ["보류", "On hold"], ["조건이 맞지 않아 시작을 미뤘습니다. 조건이 맞으면 스스로 다시 시도합니다.", "It cannot start yet and tries again by itself."]],
      awaiting_approval: ["human", ["승인 대기", "Waits for approval"], ["사람의 승인을 기다립니다. 아직 바뀐 것은 없습니다.", "It waits for a person. Nothing has changed yet."], ["승인 요청 화면에서 승인하거나 거절하세요.", "Approve or reject it on the approval screen."]],
      recommended: ["human", ["권장 조치", "Recommended"], ["이 에디션에는 승인 화면이 없어 권장 조치로 남겼습니다. 바뀐 것은 없습니다.", "This edition has no approval screen, so it stays a recommendation. Nothing has changed."], ["운영 규칙 화면에서 고치는 방법을 확인하세요.", "See how to fix it on the operating rules screen."]],
      succeeded: ["live", ["완료", "Done"], ["변경을 마쳤고 효과를 확인했습니다.", "The change is done and its effect was checked."]],
      recorded: ["neutral", ["기록만 함", "Recorded only"], ["연습이라 실행하지 않고 기록만 남겼습니다. 리소스는 바뀌지 않았습니다.", "This was practice, so it was only recorded. The resource did not change."]],
      superseded: ["neutral", ["취소됨", "Cancelled"], ["조치할 이유가 사라졌거나 새 요청으로 바뀌어 시작하지 않고 끝냈습니다.", "It ended without starting, because the reason is gone or a newer request replaced it."]],
      rejected: ["neutral", ["거절됨", "Rejected"], ["사람이 거절해 실행하지 않았습니다.", "A person rejected it, so it did not run."]],
      expired: ["neutral", ["기한 지남", "Expired"], ["기한 안에 시작하지 못해 실행하지 않고 끝냈습니다.", "It could not start in time and ended without running."]],
      failed: ["sec", ["실패", "Failed"], ["실행하지 못했습니다.", "It could not run."], ["실행 추적에서 실패한 이유를 확인하세요.", "Read in the trace why it failed."]],
      rolled_back: ["sre", ["되돌림", "Undone"], ["문제가 있어 바꾼 값을 원래대로 되돌렸습니다.", "The change caused a problem and was undone."], ["실행 추적에서 되돌린 이유를 확인하세요.", "Read in the trace why it was undone."]],
      rollback_failed: ["sec", ["되돌리기 실패", "Undo failed"], ["바꾼 값을 원래대로 되돌리지 못했습니다.", "The change could not be undone."], ["리소스를 직접 확인하고 원래 값으로 되돌리세요.", "Check the resource and put the old value back by hand."]],
      unverified: ["sre", ["효과 확인 못 함", "Not verified"], ["변경은 마쳤지만 효과가 있었는지 확인하지 못했습니다.", "The change is done, but its effect could not be checked."], ["리소스 상태를 직접 확인하세요.", "Check the resource yourself."]],
      replaced_by_another_change: ["neutral", ["다른 변경으로 바뀜", "Changed again"], ["누군가 리소스를 다시 바꿔 그 값을 그대로 두었습니다.", "Somebody changed the resource again, so that value was kept."]],
    };
    /** A recommended action that FDAI cannot carry out, with or without an approval. */
    const RUN_BY_HAND = ["human", ["직접 조치", "Do it yourself"], ["FDAI가 이 변경을 실행할 수 없어 승인을 요청하지 않습니다. 바뀐 것은 없습니다.", "FDAI cannot make this change, so it asks for no approval. Nothing has changed."], ["고치는 방법을 보고 직접 바꾸세요.", "See how to fix it and change it yourself."]];
    /** A change that needs an approval, and nobody has been asked yet. */
    const RUN_LINED_UP = ["neutral", ["요청 순서 대기", "Not asked yet"], ["승인이 필요하지만 아직 요청하지 않았습니다. 승인 요청은 한 번에 20건까지만 열어 둡니다.", "It needs an approval, and nobody has been asked yet. Only 20 requests are open at once."], ["지금 할 일은 없습니다. 앞의 요청이 끝나면 승인 요청 화면에 올라옵니다.", "Nothing to do now. It appears on the approval screen when earlier requests are done."]];
    const RUN_HOLDS = {
      another_change_works_on_it: ["같은 리소스에서 진행 중인 다른 변경이 끝나기를 기다립니다.", "It waits until another change of the same resource has ended."],
      executor_not_available: ["조치를 실행하는 서비스에 연결할 수 없습니다.", "The service that carries out actions cannot be reached."],
      installation_not_activated: ["이 설치에서 실제 변경을 아직 허용하지 않았습니다.", "This installation does not allow real changes yet."],
      a_change_that_went_wrong_is_not_handled_yet: ["같은 조치의 앞선 변경이 잘못되었습니다. FDAI가 이 조치를 관찰 전용으로 되돌려야 하는데 아직 끝나지 않아 시작하지 않습니다.", "An earlier change of the same action went wrong. FDAI still has to return this action to observe only, so this change does not start."],
      executor_target_locked: ["다른 작업이 같은 리소스를 바꾸고 있습니다.", "Another action is changing the same resource."],
    };
    const RUN_CHIPS = {
      all: ["전체", "All"], running: ["지금 실행 중", "Running now"], queued: ["시작 전", "Not started"], waiting: ["승인 대기", "Waits for approval"], lined_up: ["요청 순서 대기", "Not asked yet"], recommended: ["권장 조치", "Recommended"], ended: ["끝남", "Ended"], old: TASK_OLD_TEXT,
    };
    const RUN_ORDER = Object.keys(RUN_CHIPS);
    const RUN_STUCK_MS = 3600000;

    function taskActionName(raw) {
      const known = OPS_OTHER_ACTION_NAMES[String(raw || "").toLowerCase()] || OPS_ACTION_NAMES[String(raw || "").toLowerCase()];
      const ko = known ? known[0] : hAct(raw || "");
      return known ? opsTx(...known) : opsTx(ko, opsEnOf(ko)) || opsTx("조치", "Action");
    }

    /** Why the action was proposed. A reason that only the code knows is left out. */
    const runReason = (r) => (r.reason && (OPS_REASON_TEXT[r.reason] || /^missing_required_tag:/.test(r.reason)) ? opsReasonText(r.reason) : "");

    function readActionRun(r) {
      const known = (r.group === "lined_up" ? RUN_LINED_UP : r.state === "recommended" && r.by_hand ? RUN_BY_HAND : RUN_STATES[r.state]) || ["neutral", ["상태 기록 없음", "State not recorded"], ["지금 상태가 기록되지 않았습니다.", "The current state is not recorded."]];
      const ms = taskMs(r.updated_at);
      const target = opsPlaceName(r.resource_name || String(r.resource_ref || "").split("/").pop() || "") || opsTx("대상 기록 없음", "Target not recorded");
      const row = {
        id: String(r.run_id || ""), raw: r, ms, target, tone: known[0], state: known[1], say: known[2], next: known[3],
        why: runReason(r) || (r.rule_id ? opsRuleText(r.rule_id) : ""), group: r.group, name: taskActionName(r.action_type), practice: r.mode !== "enforce",
        steps: Array.isArray(r.steps) ? r.steps : [],
        stuck: (r.group === "running" || r.group === "queued") && ms > 0 && Date.now() - ms > RUN_STUCK_MS,
        keys: [r.correlation_id, r.resource_ref, r.finding_id],
      };
      row.find = `${row.name} ${r.action_type} ${target} ${r.resource_ref} ${r.rule_id} ${r.correlation_id}`;
      row.open = (node) => openActionRun(row, node);
      return row;
    }

    const PROC_STEP_NAMES = {
      design_approval: ["설계 승인", "Design approval"], production_gate: ["운영 적용 승인", "Production approval"], approval: ["승인", "Approval"],
    };
    const PROC_EVENT_NAMES = {
      "step.waiting": ["승인 대기 시작", "Started to wait for an approval"], "step.started": ["단계 시작", "Step started"], "step.completed": ["단계 완료", "Step done"], "step.failed": ["단계 실패", "Step failed"], "process.created": ["작업 생성", "Created"], "process.completed": ["작업 완료", "Completed"],
    };
    function taskWorkflowName(slug) {
      const ko = humanizeWorkflowSlug(slug || "");
      return opsTx(ko, opsEnOf(ko));
    }
    function taskStepName(step) {
      const known = PROC_STEP_NAMES[String(step || "").toLowerCase()];
      return known ? opsTx(...known) : step ? taskWorkflowName(step) : "";
    }

    function readOldProcess(p, events) {
      const ms = taskMs(p.updated_at) || taskMs(p.started_at);
      const st = String(p.status || "").toLowerCase();
      const ended = /^(?:succeeded|completed)$/.test(st);
      const target = opsPlaceName(String(p.target_resource_id || "").split("/").pop() || "");
      const row = {
        id: String(p.process_id || ""), raw: p, ms, old: true, group: "old", ended, step: ended ? "" : taskStepName(p.current_step),
        name: taskWorkflowName(p.workflow_ref), target,
        steps: events.filter((e) => e.process_id === p.process_id).sort((a, b) => Number(a.seq) - Number(b.seq)),
        keys: [p.correlation_id, p.target_resource_id],
      };
      row.find = `${row.name} ${p.workflow_ref} ${target}`;
      row.open = (node) => openOldProcess(row, node);
      return row;
    }

    function openActionRun(row, trigger) {
      const r = row.raw;
      const held = r.state === "held" ? RUN_HOLDS[r.hold_reason] : null;
      const returning = r.state === "held" && r.hold_reason === "a_change_that_went_wrong_is_not_handled_yet";
      const returned = r.state === "superseded" && r.reason === "the_action_type_went_back_to_shadow_mode";
      const say = returned ? ["이 조치가 관찰 전용으로 돌아가 시작하지 않고 끝냈습니다.", "It ended without starting, because this action only observes again."] : row.say;
      // Only FDAI's own change has a way back.
      const back = r.by_hand ? null : opsRollbackText(r.rollback_contract);
      const reason = r.rule_id ? opsRuleText(r.rule_id) : "";
      const why = runReason(r);
      // A signal such as unused capacity is no rule, so no page explains its fix.
      const ofRule = Boolean(r.rule_id) && !r.rule_id.startsWith("signal.");
      const next = returning ? ["30분이 지나도 그대로면 자동화 적용 심사에서 처리하지 못한 이벤트를 다시 시도하세요.", "If nothing changes within 30 minutes, try the events that could not be processed again in the automation review."] : r.state === "recommended" && !ofRule ? ["리소스를 확인하고 필요하면 직접 바꾸세요.", "Check the resource and change it yourself when needed."] : row.next;
      const steps = [next ? opsTx(...next) : "", row.stuck ? opsTx("FDAI 서버(Core)가 실행 중인지 확인하세요.", "Check that the FDAI server (Core) is running.") : ""].filter(Boolean);
      const links = [
        returning ? taskLink("promotion-gates", opsTx("자동화 적용 심사 열기", "Open the automation review"), "/governance/promotion-gates") : null,
        r.state === "awaiting_approval" && r.group !== "lined_up" ? taskLink("hil-queue", opsTx("승인 요청 열기", "Open the approval request"), r.correlation_id ? `/operations/hil-queue?item=${encodeURIComponent(r.correlation_id)}` : "/operations/hil-queue") : null,
        r.state === "recommended" && ofRule ? taskLink("rules", opsTx("고치는 방법 보기", "See how to fix it"), `/governance/rules?item=${encodeURIComponent(r.rule_id)}`) : null,
        r.correlation_id ? taskLink("trace", opsTx("실행 추적 보기", "Open the trace"), buildPanelItemUrl("trace", r.correlation_id)) : null,
      ].filter(Boolean);
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.name,
        badge: { text: opsTx(...row.state), tone: row.tone },
        meta: opsTx(`마지막 변화 ${taskAgo(row.ms)}`, `Last change ${taskAgo(row.ms)}`),
        summary: [
          opsTx(...say),
          held ? opsTx(...held) : "",
          row.practice && !["recorded", "recommended"].includes(r.state) ? opsTx("연습으로 만든 조치라 승인해도 실제 리소스는 바뀌지 않습니다.", "This is practice. No real resource changes, even after an approval.") : "",
          row.stuck ? opsTx(`${taskAgo(row.ms)}부터 새 기록이 없습니다. 멈췄을 수 있습니다.`, `Nothing new was recorded since ${taskAgo(row.ms)}. It may be stuck.`) : "",
        ],
        targets: [{ name: row.target, ref: r.resource_ref, sub: liveTypeText(r.resource_type) ? opsTx(...liveTypeText(r.resource_type)) : "", icon: iconForResourceType(liveRefType(`${r.resource_ref || ""}/`) || r.resource_type || "") }],
        facts: [
          [opsTx("조치하는 이유", "Why"), why || reason],
          why && reason ? [opsTx("찾은 규칙", "Rule"), reason] : null,
          r.severity && OPS_SEVERITY_TEXT[r.severity] ? [opsTx("심각도", "Severity"), opsTx(...OPS_SEVERITY_TEXT[r.severity])] : null,
          [opsTx("방식", "Mode"), row.practice ? opsTx("연습 (바꾸지 않음)", "Practice (changes nothing)") : opsTx("실제 적용", "Applies the change")],
          back ? [opsTx("되돌리는 방법", "Way back"), opsTx(...back)] : null,
          r.requested_by ? [opsTx("요청한 쪽", "Requested by"), r.requested_by_name || opsTx(hActor(r.requested_by), opsEnOf(hActor(r.requested_by)))] : null,
          [opsTx("마지막 변화", "Last change"), taskWhen(row.ms)],
        ].filter(Boolean),
        flow: row.steps.map((step, i) => ({ title: opsTx(...(RUN_STATES[step.state]?.[1] || ["상태 기록 없음", "State not recorded"])), time: taskWhen(taskMs(step.at)), current: i === row.steps.length - 1 && row.group !== "ended" })),
        sections: [opsDrawerTools({ run_id: row.id, action_type: r.action_type, state: r.state, mode: r.mode, resource_ref: r.resource_ref, rule_id: r.rule_id, updated_at: r.updated_at }, opsTx("작업", "Action"), `${row.name} · ${row.target}`, row.id)],
        next: steps.length || links.length ? { steps, links } : null,
        refs: [[opsTx("작업 번호", "Run ID"), row.id], [opsTx("추적 번호", "Correlation ID"), r.correlation_id], [opsTx("리소스 원본", "Resource ID"), r.resource_ref], [opsTx("규칙 번호", "Rule ID"), r.rule_id], [opsTx("이유 코드", "Reason code"), r.hold_reason || r.reason]],
        context: { source_domain: "operations", source_panel: "processes", entity_kind: "workflow", entity_id: row.id },
      }, trigger);
    }

    function openOldProcess(row, trigger) {
      const p = row.raw;
      const step = taskStepName(p.current_step);
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.target ? `${row.name} (${row.target})` : row.name,
        badge: { text: row.ended ? opsTx("끝난 기록", "Ended") : opsTx("멈춘 기록", "Stopped"), tone: "neutral" },
        meta: opsTx(...TASK_OLD_TEXT),
        summary: [
          taskOldSay(row.ms),
          row.ended ? opsTx("그때 끝난 작업입니다.", "The work ended back then.") : step
            ? opsTx(`'${step}' 단계에서 멈췄고, 이어서 실행하는 기능은 없습니다.`, `It stopped at the step "${step}", and nothing continues it.`)
            : opsTx("그때 멈췄고, 이어서 실행하는 기능은 없습니다.", "It stopped back then, and nothing continues it."),
        ],
        targets: row.target ? [{ name: row.target, icon: iconForResourceType(p.target_resource_id) }] : [],
        facts: [
          [opsTx("시작 시각", "Started at"), taskWhen(taskMs(p.started_at))],
          [opsTx("마지막 변화", "Last change"), taskWhen(taskMs(p.updated_at))],
        ],
        flow: row.steps.map((e) => ({ title: opsTx(...(PROC_EVENT_NAMES[e.kind] || ["기록", "Recorded"])), text: taskStepName(e.step_id), time: taskWhen(taskMs(e.recorded_at)) })),
        sections: [opsDrawerTools({ process_id: row.id, workflow: p.workflow_ref, status: p.status, started_at: p.started_at, updated_at: p.updated_at, old_record: true }, opsTx("이전 작업 기록", "Old record"), row.name, row.id)],
        refs: [[opsTx("작업 번호", "Process ID"), row.id], [opsTx("추적 번호", "Correlation ID"), p.correlation_id], [opsTx("대상 원본", "Target ID"), p.target_resource_id]],
        context: { source_domain: "operations", source_panel: "processes", entity_kind: "workflow", entity_id: row.id },
      }, trigger);
    }

    defineTaskScreen("processes", {
      box: "proc", rowAttr: "data-proc-id", chipAttr: "data-proc-state", urlName: "state", chips: RUN_CHIPS,
      unread: ["실행 중인 작업을 불러오지 못했습니다", "The running work could not be read"],
      empty: [["기록된 작업이 없습니다", "No work is recorded"], ["FDAI가 조치를 시작하면 여기에 표시합니다.", "Actions show up here when FDAI starts them."]],
      read: (d) => {
        const events = Array.isArray(d.process_events) ? d.process_events : [];
        return [...(d.action_runs?.items || []).map(readActionRun), ...(d.processes || []).map((p) => readOldProcess(p, events))]
          .sort((a, b) => RUN_ORDER.indexOf(a.group) - RUN_ORDER.indexOf(b.group) || b.ms - a.ms);
      },
      inChip: (row, chip) => chip === "all" || row.group === chip,
      // The server counts every record; the list holds the newest hundred of each kind.
      chipCount(chip) {
        const counts = this.data.action_runs?.counts;
        const old = this.rows.filter((row) => row.old).length;
        if (chip === "old") return old;
        if (!counts) return NaN;
        return chip === "all" ? ["running", "queued", "waiting", "lined_up", "recommended", "ended"].reduce((n, key) => n + Number(counts[key] || 0), old) : Number(counts[chip] || 0);
      },
      countText(rows) {
        const total = this.query ? NaN : this.chipCount(this.chip);
        return total > rows.length ? opsTx(`${taskNumber(total)}건 중 최근 ${rows.length}건`, `Newest ${rows.length} of ${taskNumber(total)}`) : opsTx(`${rows.length}건`, `${rows.length}`);
      },
      note: (d) => (d.action_runs ? "" : opsTx("지금 실행 중인 조치를 불러오지 못했습니다. 아래에는 오래된 기록만 있습니다.", "The current actions could not be read. The list holds old records only.")),
      noneIn: (chip) => ({
        running: opsTx("지금 실행 중인 조치가 없습니다.", "No action is running now."),
        queued: opsTx("시작을 기다리는 조치가 없습니다.", "No action waits to start."),
        waiting: opsTx("승인을 기다리는 조치가 없습니다.", "No action waits for an approval."),
      })[chip] || "",
      figures: (d, rows) => {
        const c = d?.action_runs?.counts;
        const old = rows.filter((row) => row.old).length;
        const one = opsTx("건", "");
        const pick = (chip) => () => chooseTaskChip("processes", chip);
        const practice = Number(c?.waiting_practice || 0);
        const linedUp = Number(c?.lined_up || 0);
        return [
          { label: opsTx("지금 실행 중", "Running now"), value: c ? c.running : null, unit: one, note: c && !c.running ? opsTx("바꾸고 있는 리소스가 없습니다", "No resource is being changed") : "", onOpen: pick("running") },
          { label: opsTx("승인 대기", "Waits for approval"), value: c ? c.waiting : null, unit: one, note: practice ? (practice === c.waiting ? opsTx("모두 연습입니다", "All of them are practice") : opsTx(`그중 ${taskNumber(practice)}건은 연습`, `${taskNumber(practice)} of them are practice`)) : "", onOpen: pick("waiting") },
          ...(linedUp ? [{ label: opsTx(...RUN_CHIPS.lined_up), value: linedUp, unit: one, note: opsTx("승인 요청은 한 번에 20건까지", "Only 20 requests are open at once"), onOpen: pick("lined_up") }] : []),
          { label: opsTx("최근 24시간에 끝남", "Ended in 24 hours"), value: c ? c.ended_24h : null, unit: one, onOpen: pick("ended") },
          ...(old ? [{ label: opsTx(...TASK_OLD_TEXT), value: old, unit: one, note: opsTx("이전 버전이 남긴 기록", "Left by an earlier version"), onOpen: pick("old") }] : []),
        ];
      },
      cells: (row) => (row.old ? [
        taskMainCell("/azure-icons/logic-apps.svg", row.name, row.target),
        taskCell("상태", "State", window.FdaiParts.badge(row.ended ? opsTx("끝난 기록", "Ended") : opsTx("멈춘 기록", "Stopped"), "neutral")),
        taskCell("방식", "Mode", opsTx("이전 버전", "Earlier version")),
        taskCell("이유", "Why", row.ended ? opsTx("그때 끝남", "Ended back then") : row.step ? opsTx(`${row.step} 단계에서 멈춤`, `Stopped at ${row.step}`) : opsTx("기록 없음", "Not recorded")),
        taskTimeCell("마지막 변화", "Last change", row.ms),
      ] : [
        taskMainCell(iconForResourceType(liveRefType(`${row.raw.resource_ref || ""}/`) || row.raw.resource_type || ""), row.name, row.target),
        taskCell("상태", "State", window.FdaiParts.badge(opsTx(...row.state), row.tone)),
        taskCell("방식", "Mode", row.practice ? opsTx("연습", "Practice") : opsTx("실제 적용", "Applies the change")),
        taskCell("이유", "Why", row.stuck ? opsTx("새 기록 없음", "Nothing new") : row.why || opsTx("기록 없음", "Not recorded")),
        taskTimeCell("마지막 변화", "Last change", row.ms),
      ]),
      plain: (row) => (row.old ? { ...row.raw, old_record: true } : row.raw),
    });

    /* ---- regular jobs ---- */
    const count1 = (ko, en) => (n) => opsTx(`${ko} ${taskNumber(n)}건`, `${taskNumber(n)} ${en}`);
    const checked = (r) => (Number(r.degraded_items)
      ? opsTx(`${taskNumber(r.items_observed)}개를 확인했고, 그중 ${taskNumber(r.degraded_items)}개는 살펴봐야 합니다.`, `${taskNumber(r.items_observed)} checked, ${taskNumber(r.degraded_items)} of them need a look.`)
      : opsTx(`${taskNumber(r.items_observed)}개를 확인했고 문제가 없습니다.`, `${taskNumber(r.items_observed)} checked, and none has a problem.`));
    /** Name of a job, what it is for, what the last run found, and the screen that shows the result. */
    const JOB_VULNERABILITY_DATA = ["environment", "/settings/environment?view=vulnerability-data"];
    const REGULAR_JOBS = {
      inventory: [["Azure 리소스 목록 갱신", "Update the Azure resource list"], ["Azure에서 새로 생기거나 바뀌거나 없어진 리소스를 찾습니다.", "Finds resources that were added, changed or deleted in Azure."],
        (r) => opsTx(`리소스 ${taskNumber(r.observed_resources_count)}개를 확인했습니다. 새로 생김 ${taskNumber(r.inserted_count)}, 바뀜 ${taskNumber(r.updated_count)}, 없어짐 ${taskNumber(r.deleted_count)}.`, `${taskNumber(r.observed_resources_count)} resources checked: ${taskNumber(r.inserted_count)} new, ${taskNumber(r.updated_count)} changed, ${taskNumber(r.deleted_count)} deleted.`), ["resources", "/overview/resources"]],
      "activity-log": [["Azure 활동 로그 수집", "Collect the Azure activity log"], ["누가 무엇을 바꿨는지 Azure 활동 로그에서 읽습니다.", "Reads from the Azure activity log who changed what."], (r) => count1("새 활동", "new activities")(r.event_count), ["live", "/operations/live"]],
      metrics: [["지표 수집", "Collect metrics"], ["리소스의 사용률과 오류 지표를 읽습니다.", "Reads usage and error metrics of the resources."],
        (r) => opsTx(`대상 ${taskNumber(r.targets_probed)}개 중 ${taskNumber(r.targets_succeeded)}개에서 지표를 받았습니다.`, `Metrics arrived from ${taskNumber(r.targets_succeeded)} of ${taskNumber(r.targets_probed)} targets.`), ["live", "/operations/live"]],
      logs: [["로그 수집", "Collect logs"], ["Log Analytics에 쌓인 로그에서 오류를 찾습니다.", "Looks for errors in the logs in Log Analytics."],
        (r) => opsTx(`로그 ${taskNumber(r.row_count)}줄을 확인했고 오류는 ${taskNumber(r.error_count)}건입니다.`, `${taskNumber(r.row_count)} log lines checked, ${taskNumber(r.error_count)} errors.`), ["live", "/operations/live"]],
      rules: [["운영 규칙 점검", "Check the operating rules"], ["켜 둔 운영 규칙으로 리소스 설정을 점검합니다.", "Checks the resource settings against the rules that are on."],
        (r) => opsTx(`리소스 ${taskNumber(r.resources_scanned)}개를 점검해 문제 ${taskNumber(r.open_findings)}건을 찾았습니다.`, `${taskNumber(r.resources_scanned)} resources checked, ${taskNumber(r.open_findings)} findings.`), ["rules", "/governance/rules"]],
      "resource-health": [["리소스 상태 확인", "Check the resource health"], ["Azure가 알려 주는 리소스별 상태를 확인합니다.", "Reads the health that Azure reports for each resource."], checked, ["live", "/operations/live"]],
      "service-health": [["Azure 장애 공지 확인", "Check the Azure service notices"], ["Azure 서비스의 장애와 점검 공지를 확인합니다.", "Reads the outage and maintenance notices of Azure."], checked, ["live", "/operations/live"]],
      "network-config": [["네트워크 설정 확인", "Check the network settings"], ["네트워크 연결과 보안 규칙 설정을 읽습니다.", "Reads the network connections and security rules."], checked, ["architecture", "/governance/architecture"]],
      "guest-logs": [["VM 내부 로그 확인", "Check the logs inside VMs"], ["가상 머신 안의 로그가 들어오는지 확인합니다.", "Checks that logs arrive from inside the virtual machines."], checked, ["live", "/operations/live"]],
      recovery: [["백업 상태 확인", "Check the backups"], ["백업과 복구 지점이 있는지 확인합니다.", "Checks that backups and restore points exist."], checked, null],
      cost: [["비용 수집", "Collect the costs"], ["Azure 비용 기록을 읽습니다.", "Reads the Azure cost records."], (r) => opsTx(`비용 기록 ${taskNumber(r.items_observed)}건을 읽었습니다.`, `${taskNumber(r.items_observed)} cost records read.`), ["cost-governance", "/governance/cost-governance"]],
      "ai-agents": [["AI 에이전트 찾기", "Look for AI agents"], ["구독에서 실행되는 AI 에이전트를 찾습니다.", "Looks for AI agents that run in the subscriptions."], () => opsTx("확인을 마쳤습니다.", "The check is done."), null],
      "pg-direct-access": [["데이터베이스 직접 접속 감시", "Watch direct database access"], ["사람이 FDAI 데이터베이스에 직접 접속하는지 감시합니다.", "Watches whether a person connects to the FDAI database directly."], (r) => count1("보관 중인 접속 경고", "access alerts kept")(r.alerts_retained), null],
      "defender-cves": [["Defender 취약점 목록 읽기", "Read the Defender vulnerabilities"], ["Microsoft Defender가 찾은 취약점 번호를 읽습니다.", "Reads the vulnerabilities that Microsoft Defender found."], (r) => count1("Defender가 찾은 취약점", "vulnerabilities found by Defender")(r.count), ["vulnerability-risk", "/operations/vulnerability-risk"]],
      "package-vulnerabilities": [["패키지와 이미지 취약점 목록 갱신", "Update the package and image vulnerability list"], ["코드와 컨테이너 이미지를 검사할 때 쓰는 취약점 목록을 새로 받습니다.", "Downloads the vulnerability list for scans of code and container images."], (r) => count1("알려진 취약점", "known vulnerabilities")(r.items_observed), JOB_VULNERABILITY_DATA],
      "threat-feeds": [["위협 정보 읽기", "Read the threat feeds"], ["설정한 주소에서 실제 공격에 쓰이는 취약점을 찾습니다.", "Looks in the configured addresses for vulnerabilities used in real attacks."], (r) => count1("실제 공격에 쓰이는 취약점", "vulnerabilities used in attacks")(r.exploited_cves), JOB_VULNERABILITY_DATA],
      "entra-logs": [["로그인 기록 분석", "Analyse the sign-ins"], ["Microsoft Entra의 로그인과 권한 변경에서 이상한 점을 찾습니다.", "Looks for anything unusual in sign-ins and permission changes of Microsoft Entra."],
        (r) => opsTx(`로그인 ${taskNumber(r.signins)}건을 분석해 확인할 신호 ${taskNumber(r.signals)}건을 찾았습니다.`, `${taskNumber(r.signins)} sign-ins analysed, ${taskNumber(r.signals)} signals found.`), ["live", "/operations/live"]],
      "recovery-points": [["복구 지점 시각 확인", "Read the restore point times"], ["마지막 복구 지점이 언제 생겼는지 읽습니다.", "Reads when the last restore points were made."], () => opsTx("확인을 마쳤습니다.", "The check is done."), null],
      readiness: [["FDAI 연결 점검", "Check the FDAI connections"], ["FDAI가 일하는 데 필요한 연결을 점검합니다.", "Checks the connections that FDAI needs."],
        (r) => (r.decision === "ready" ? opsTx("필요한 연결이 모두 준비되어 있습니다.", "Every connection that is needed is ready.") : opsTx("준비되지 않은 연결이 있습니다.", "A connection is not ready.")), null],
      catalog: [["규칙 목록 불러오기", "Load the rules"], ["FDAI에 들어 있는 운영 규칙을 데이터베이스에 넣습니다.", "Puts the operating rules of FDAI into the database."], (r) => opsTx(`규칙 ${taskNumber(r.rules_count)}개를 불러왔습니다.`, `${taskNumber(r.rules_count)} rules loaded.`), ["rules", "/governance/rules"]],
    };
    const JOB_CVE = "cve-feed-sync";
    const JOB_CVE_NAME = ["취약점(CVE) 목록 동기화", "Synchronise the vulnerability (CVE) list"];
    const JOB_CVE_TRIGGERS = { startup_auto: ["서버를 시작할 때 자동으로", "Automatically at server start"], manual_api: ["사람이 직접", "By a person"] };
    const JOB_RESULTS = {
      ok: ["live", ["정상", "Done"]], partial: ["sre", ["일부만 완료", "Partly done"]], failed: ["sec", ["실패", "Failed"]], late: ["sre", ["늦음", "Late"]], off: ["neutral", ["꺼짐", "Off"]], waiting: ["neutral", ["아직 실행 안 함", "Not run yet"]], unknown: ["neutral", ["상태 기록 없음", "State not recorded"]],
    };
    const JOB_CHIPS = { all: ["전체", "All"], bad: ["확인 필요", "Needs a look"], old: TASK_OLD_TEXT };
    let schedTask = "all";

    const JOBS_WITHOUT_STATE = new Set(["defender-cves", "entra-logs", "recovery-points", "readiness"]);
    function jobResult(r) {
      const st = String(r.status || "").toLowerCase();
      if (/^(?:error|failed|failure|unavailable)$/.test(st) || (r.decision && r.decision !== "ready")) return "failed";
      if (/^(?:degraded|partial|warning)$/.test(st) || (r.measurement_state && r.measurement_state !== "measured")) return "partial";
      if (/^(?:disabled|not_configured|not-configured|off)$/.test(st)) return "off";
      // Some jobs write their record only when they are done. Any other state that is not known is never called done.
      if (!st) return JOBS_WITHOUT_STATE.has(r.id) ? "ok" : "unknown";
      return /^(?:healthy|ok|ready|measured|complete|completed|succeeded|synced)$/.test(st) ? "ok" : "unknown";
    }
    /** A job is late after five missed runs, but never before 15 minutes: one slow run is not a stop. */
    const jobIsLate = (seconds, ms) => seconds > 0 && ms > 0 && Date.now() - ms > Math.max(seconds * 5, 900) * 1000;
    const jobEvery = (seconds) => (!seconds ? opsTx("서버를 시작할 때", "At server start")
      : seconds < 3600 ? opsTx(`${Math.round(seconds / 60)}분마다`, `Every ${Math.round(seconds / 60)} min`) : opsTx(`${Math.round(seconds / 3600)}시간마다`, `Every ${Math.round(seconds / 3600)} h`));

    function jobRow(values) {
      const row = { group: "job", keys: [], runs: [], tone: JOB_RESULTS[values.result][0], state: JOB_RESULTS[values.result][1], ...values };
      row.find = row.name;
      row.open = (node) => openRegularJob(row, node);
      return row;
    }

    function readCveRun(r, previous) {
      const st = String(r.status || "").toLowerCase();
      const result = st === "synced" ? "ok" : st === "partial" ? "partial" : "failed";
      const before = previous ? Number(previous.merged_total_cves) : NaN;
      const run = {
        id: String(r.run_id || ""), raw: r, ms: taskMs(r.started_at), took: Number(r.duration_ms), result, group: "run", job: JOB_CVE,
        name: opsTx(...JOB_CVE_NAME), tone: JOB_RESULTS[result][0], state: JOB_RESULTS[result][1], keys: [],
        added: Number.isFinite(before) ? Number(r.merged_total_cves || 0) - before : null,
        errors: (Array.isArray(r.errors) ? r.errors : []).map((e) => String(e || "").trim()).filter(Boolean),
      };
      run.find = run.name;
      run.say = opsTx(`취약점 ${taskNumber(r.merged_total_cves)}건을 가지고 있습니다.`, `The list holds ${taskNumber(r.merged_total_cves)} vulnerabilities.`);
      run.open = (node) => openCveRun(run, node);
      return run;
    }

    function readInventoryRun(r) {
      const st = String(r.status || "").toLowerCase();
      const result = st === "ok" ? "ok" : st === "partial" ? "partial" : "failed";
      const run = {
        id: `cycle-${r.seq}`, raw: r, ms: Number(r.completed_epoch_ms) || taskMs(r.completed_at), took: Number(r.duration_ms), result, group: "run", job: "inventory",
        name: r.lane === "arg-deep" ? opsTx("전체 확인", "Full check") : opsTx("빠른 확인", "Quick check"),
        tone: JOB_RESULTS[result][0], state: JOB_RESULTS[result][1], keys: [], say: REGULAR_JOBS.inventory[2](r),
      };
      run.find = run.name;
      run.open = (node) => openInventoryRun(run, node);
      return run;
    }

    const OLD_JOB_NAMES = {
      inventory: ["리소스 목록 저장", "Resource list saved"], cost: ["비용 분석", "Cost analysis"], dispatch: ["예약 작업", "Scheduled task"],
    };
    const OLD_JOB_STATES = {
      active: ["완료", "Done"], superseded: ["완료", "Done"], succeeded: ["완료", "Done"], completed: ["완료", "Done"], complete: ["완료", "Done"], failed: ["실패", "Failed"], disabled: ["기능이 꺼져 있었음", "Was switched off"], partial: ["일부만 완료", "Partly done"], lost: ["결과 없음", "No result"],
      ...Object.fromEntries(["collecting", "running", "claimed", "dispatched"].map((st) => [st, ["끝나지 않음", "Did not finish"]])),
    };
    function readOldJob(kind, r, id, ms, end) {
      const row = {
        id: String(id || ""), raw: r, ms, old: true, group: "old", name: opsTx(...OLD_JOB_NAMES[kind]), took: end > ms ? end - ms : NaN, tone: "neutral",
        state: OLD_JOB_STATES[String(r.status || "").toLowerCase()] || ["상태 기록 없음", "State not recorded"], keys: [],
      };
      row.find = row.name;
      row.open = (node) => openOldJob(kind, row, node);
      return row;
    }

    function readRegularJobs(d) {
      const jobs = (d.regular_jobs || []).filter((r) => REGULAR_JOBS[r.id]).map((r) => {
        const ms = taskMs(r.last_run);
        const result = jobResult(r);
        const [name, why, say, link] = REGULAR_JOBS[r.id];
        return jobRow({
          id: r.id, raw: r, name: opsTx(...name), why, ms, every: r.interval_seconds, took: Number(r.duration_ms),
          result: result === "ok" && jobIsLate(r.interval_seconds, ms) ? "late" : result, say: say(r), link,
          runs: r.id === "inventory" ? (d.inventory_cycles || []).map(readInventoryRun).sort((a, b) => b.ms - a.ms) : [],
        });
      });
      const cves = d.cve_sync_runs || [];
      if (cves.length) {
        const runs = cves.map((r, i) => readCveRun(r, cves[i + 1]));
        jobs.unshift(jobRow({
          id: JOB_CVE, raw: cves[0], name: runs[0].name, why: ["Microsoft, CISA, NVIDIA가 공개한 취약점 목록을 받아 옵니다.", "Fetches the vulnerability lists that Microsoft, CISA and NVIDIA publish."],
          ms: runs[0].ms, every: null, took: runs[0].took, result: runs[0].result, say: runs[0].say, link: ["rules", "/governance/rules?framework=sec-cves&sec_rt=0"], runs,
        }));
      }
      const planned = (d.scheduled_tasks || []).map((t) => jobRow({
        id: t.task_id, raw: t, name: String(t.name || "").trim() || opsTx("예약 작업", "Scheduled task"), planned: true, ms: taskMs(t.last_run), took: NaN, every: null,
        why: ["사람이 등록한 예약 작업입니다.", "A scheduled task that a person registered."], result: !t.enabled ? "off" : t.last_run ? "ok" : "waiting",
        say: t.last_run ? opsTx("마지막 실행을 마쳤습니다.", "The last run is done.") : opsTx("아직 한 번도 실행하지 않았습니다.", "It has not run yet."),
      }));
      const weight = { failed: 0, late: 1, partial: 2 };
      const old = [
        ...(d.inventory_runs || []).map((r) => readOldJob("inventory", r, r.id, taskMs(r.started_at), taskMs(r.completed_at))),
        ...(d.analytics_runs || []).map((r) => readOldJob("cost", r, r.run_id, taskMs(r.started_at), taskMs(r.finished_at))),
        ...(d.dispatch_runs || []).map((r) => readOldJob("dispatch", r, r.run_id, taskMs(r.scheduled_for), taskMs(r.completed_at))),
      ].sort((a, b) => b.ms - a.ms);
      return [...[...planned, ...jobs].sort((a, b) => (weight[a.result] ?? 3) - (weight[b.result] ?? 3)), ...old];
    }

    const jobTook = (ms) => {
      if (!Number.isFinite(ms) || ms < 0) return "";
      const sec = Math.round(ms / 1000);
      if (sec < 1) return opsTx("1초 미만", "Under 1 s");
      return sec < 60 ? opsTx(`${sec}초`, `${sec} s`) : opsTx(`${Math.floor(sec / 60)}분 ${sec % 60}초`, `${Math.floor(sec / 60)} min ${sec % 60} s`);
    };
    /** Success rate of the last 30 days. It counts the runs that FDAI saw, which is at most one a minute. */
    function jobRecord(r) {
      const seen = r.record;
      if (!seen) return [];
      const all = seen.ok + seen.partial + seen.failed;
      // A single failure among many runs must not round up to 100%.
      const rate = Math.floor((seen.ok / all) * 1000) / 10;
      const since = Date.now() - Date.parse(seen.since) > 28 * 86400000 ? opsTx("최근 30일", "Last 30 days") : opsTx(`${taskNumber(Math.max(1, Math.ceil((Date.now() - Date.parse(seen.since)) / 86400000)))}일간`, `Last ${Math.max(1, Math.ceil((Date.now() - Date.parse(seen.since)) / 86400000))} d`);
      const counts = opsTx(`${since} ${taskNumber(all)}회 중 실패 ${taskNumber(seen.failed)}회, 일부 완료 ${taskNumber(seen.partial)}회`, `${since}: ${taskNumber(all)} runs, ${taskNumber(seen.failed)} failed, ${taskNumber(seen.partial)} partly done`);
      // A run that did most of its work is not a failure, so "0%" would say something wrong here.
      const onlyPartly = seen.ok === 0 && seen.failed === 0;
      return [
        onlyPartly ? [opsTx("실행 결과", "Results"), counts] : [opsTx("성공률", "Success rate"), `${rate}% (${counts})`],
        [opsTx("마지막 실패", "Last failure"), seen.last_failure ? taskWhen(taskMs(seen.last_failure)) : opsTx("없음", "None")],
      ];
    }
    const jobFacts = (row) => [
      [opsTx("마지막 실행", "Last run"), taskWhen(row.ms), opsTx("아직 실행하지 않았습니다", "It has not run yet")],
      jobTook(row.took) ? [opsTx("걸린 시간", "Time taken"), jobTook(row.took)] : null,
    ];

    /** Fetches the vulnerability lists now. This only updates the list; no Azure resource changes. */
    async function syncCveFeed() {
      const res = await fetch("/api/v1/governance/security/cves/sync", { method: "POST", headers: { "content-type": "application/json" }, body: "{}" });
      if (!res.ok) {
        showToast(opsTx("취약점 목록을 동기화하지 못했습니다. 잠시 후 다시 시도해 주세요.", "The vulnerability list could not be synchronised. Try again in a moment."));
        return;
      }
      await opsReadAgain("scheduler-runs");
      showToast(opsTx("취약점 목록을 최신으로 바꿨습니다.", "The vulnerability list is up to date."));
      TASK_SCREENS["scheduler-runs"].rows?.find?.((row) => row.id === JOB_CVE)?.open(null);
    }
    const cveSync = () => ({ label: opsTx("지금 동기화", "Synchronise now"), onClick: syncCveFeed });
    const cveLinks = () => [
      taskLink("rules", opsTx("CVE 목록 보기", "Open the CVE list"), "/governance/rules?framework=sec-cves&sec_rt=0"),
      taskLink(JOB_VULNERABILITY_DATA[0], opsTx("받는 간격 바꾸기", "Change how often it runs"), JOB_VULNERABILITY_DATA[1]),
    ].filter(Boolean);

    function openRegularJob(row, trigger) {
      const r = row.raw;
      const reasons = (Array.isArray(r.reason_codes) ? r.reason_codes : []).map(opsReasonText).filter(Boolean);
      const steps = {
        failed: [opsTx("수집 범위와 권한을 확인하세요.", "Check the collection scope and the permissions.")],
        partial: [opsTx("읽지 못한 대상의 권한과 연결을 확인하세요.", "Check the permissions and the connection of what could not be read.")],
        late: [opsTx("FDAI 서버(Core)가 실행 중인지 확인하세요.", "Check that the FDAI server (Core) is running."), opsTx("일부러 꺼 둔 작업이면 그대로 두어도 됩니다.", "If the job was switched off on purpose, nothing has to be done.")],
      }[row.result] || [];
      const links = row.id === JOB_CVE ? [steps.length ? cveSync() : null, ...cveLinks()].filter(Boolean) : row.link ? [taskLink(row.link[0], opsTx("결과를 쓰는 화면 열기", "Open the screen that uses it"), row.link[1])].filter(Boolean) : [];
      if (steps.length && row.id !== JOB_CVE) {
        // The screen that uses the result is not where the problem is solved.
        links.forEach((l) => { l.side = true; });
        const scope = row.planned ? null : taskLink("scope", opsTx("수집 범위와 권한 보기", "Open the collection scope"), "/settings/scope");
        if (scope) links.unshift({ ...scope, side: row.result === "late" });
      }
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.name,
        badge: { text: opsTx(...row.state), tone: row.tone },
        meta: row.every === null ? "" : jobEvery(row.every),
        summary: [
          opsTx(...row.why),
          row.result === "late" ? opsTx(`${taskAgo(row.ms)}부터 새로 실행되지 않았습니다.`, `It has not run since ${taskAgo(row.ms)}.`) : row.say,
        ],
        facts: [
          ...jobFacts(row),
          ...jobRecord(r),
          row.every ? [opsTx("보통 실행하는 간격", "Usual interval"), jobEvery(row.every)] : null,
          row.planned ? [opsTx("일정", "Schedule"), r.cron_expression || r.schedule_kind] : null,
          r.owner_agent ? [opsTx("담당 에이전트", "Agent"), opsTx(hActor(r.owner_agent), opsEnOf(hActor(r.owner_agent)))] : null,
          reasons.length ? [opsTx("이유", "Reason"), reasons.join(", ")] : null,
        ].filter(Boolean),
        sections: [
          row.id === JOB_CVE && !steps.length ? { title: opsTx("바로 실행", "Run it now"), node: domEl("div", { className: "fp-toolbar" }, window.FdaiParts.button(cveSync())) } : null,
          row.runs.length ? {
            title: opsTx("실행 이력", "Runs"), count: String(row.runs.length),
            list: row.runs.map((run) => ({ name: taskWhen(run.ms), sub: [run.job === JOB_CVE ? "" : run.name, run.say, jobTook(run.took)].filter(Boolean).join(" · "), badge: { text: opsTx(...run.state), tone: run.tone }, onOpen: (node) => run.open(node) })),
          } : null,
          opsDrawerTools({ job_id: row.id, name: row.name, result: row.result, last_run: r.last_run || r.started_at, duration_ms: Number.isFinite(row.took) ? row.took : null, detail: r }, opsTx("정기 작업", "Regular job"), row.name, row.id),
        ].filter(Boolean),
        next: { text: steps.length ? "" : opsTx("할 일은 없습니다.", "Nothing needs to be done."), steps, links },
        refs: [[opsTx("작업 번호", "Job ID"), row.id], [opsTx("이유 코드", "Reason codes"), (r.reason_codes || []).join(", ")], [opsTx("오류 원문", "Error text"), r.error], [opsTx("대상 원본", "Target ID"), r.resource_ref]],
        context: { source_domain: "operations", source_panel: "scheduler-runs", entity_kind: "workflow", entity_id: row.id },
      }, trigger);
    }

    function openCveRun(run, trigger) {
      const r = run.raw;
      const failed = (prefix) => run.errors.some((e) => e.startsWith(prefix));
      const feed = (prefix, n, added) => (failed(prefix) ? opsTx("받지 못함", "Not received") : added ? opsTx(`${taskNumber(n)}건 받음`, `${taskNumber(n)} received`) : opsTx(`${taskNumber(n)}건`, taskNumber(n)));
      return window.FdaiParts.drawer.open({
        id: run.id,
        title: run.name,
        badge: { text: opsTx(...run.state), tone: run.tone },
        meta: taskWhen(run.ms),
        summary: [
          run.errors.length ? opsTx("일부 목록을 받지 못했습니다. 받은 목록만 바꿨습니다.", "Some lists could not be fetched. Only the ones that arrived were updated.") : opsTx("공개된 목록을 모두 받았습니다.", "Every published list was fetched."),
          run.say,
          run.added === null ? "" : run.added === 0 ? opsTx("바로 앞의 동기화와 건수가 같습니다.", "The number is the same as in the run before.")
            : opsTx(`바로 앞의 동기화보다 ${taskNumber(Math.abs(run.added))}건 ${run.added > 0 ? "늘었습니다" : "줄었습니다"}.`, `${taskNumber(Math.abs(run.added))} ${run.added > 0 ? "more" : "fewer"} than in the run before.`),
        ],
        facts: [
          ...jobFacts(run),
          [opsTx("시작한 방식", "Started"), opsTx(...(JOB_CVE_TRIGGERS[r.trigger] || ["정해진 시각에 자동으로", "Automatically on schedule"]))],
          [opsTx("Microsoft 보안 업데이트", "Microsoft security updates"), feed("msrc", r.msrc_delta_count, true)],
          [opsTx("실제 공격에 쓰인 취약점 (CISA)", "Used in real attacks (CISA)"), feed("cisa_kev", r.cisa_kev_count)],
          [opsTx("NVIDIA GPU 드라이버", "NVIDIA GPU drivers"), feed("nvd_nvidia", r.nvidia_gpu_count)],
        ].filter(Boolean),
        sections: [opsDrawerTools({ run_id: run.id, job_id: JOB_CVE, ...r }, opsTx("정기 작업", "Regular job"), `${run.name} · ${taskWhen(run.ms)}`, run.id)],
        next: { steps: run.errors.length ? [opsTx("인터넷으로 나가는 연결을 확인한 뒤 다시 동기화하세요.", "Check the outbound connection, then synchronise again.")] : [], links: cveLinks() },
        refs: [[opsTx("실행 번호", "Run ID"), run.id], [opsTx("오류 원문", "Error text"), run.errors.join(" | ")], [opsTx("목록 버전", "List revision"), r.source_revision]],
        context: { source_domain: "operations", source_panel: "scheduler-runs", entity_kind: "workflow", entity_id: run.id },
      }, trigger);
    }

    function openInventoryRun(run, trigger) {
      const r = run.raw;
      return window.FdaiParts.drawer.open({
        id: run.id,
        title: `${opsTx(...REGULAR_JOBS.inventory[0])} · ${run.name}`,
        badge: { text: opsTx(...run.state), tone: run.tone },
        meta: taskWhen(run.ms),
        summary: [
          r.lane === "arg-deep" ? opsTx("모든 리소스의 자세한 설정까지 확인했습니다.", "Every resource was checked with its detailed settings.") : opsTx("생기거나 없어진 리소스가 있는지 빠르게 확인했습니다.", "A quick look for resources that were added or deleted."),
          run.say,
        ],
        facts: [
          ...jobFacts(run),
          [opsTx("확인한 구독", "Subscriptions checked"), taskNumber(r.subscriptions_observed)],
          [opsTx("확인한 리소스 그룹", "Resource groups checked"), taskNumber(r.observed_resource_groups_count)],
        ].filter(Boolean),
        sections: [opsDrawerTools({ job_id: "inventory", ...r }, opsTx("정기 작업", "Regular job"), `${run.name} · ${taskWhen(run.ms)}`, run.id)],
        next: taskOff("resources") ? null : { links: [{ label: opsTx("리소스 목록 열기", "Open the resources"), href: "/overview/resources" }] },
        refs: [[opsTx("실행 번호", "Run ID"), run.id]],
        context: { source_domain: "operations", source_panel: "scheduler-runs", entity_kind: "workflow", entity_id: run.id },
      }, trigger);
    }

    function openOldJob(kind, row, trigger) {
      const r = row.raw;
      const error = r.failure_code || r.failure_reason || r.error_kind || "";
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.name,
        badge: { text: opsTx(...TASK_OLD_TEXT), tone: "neutral" },
        meta: taskAgo(row.ms),
        summary: [
          taskOldSay(row.ms),
          kind === "inventory" ? opsTx("이때 저장한 목록은 지금 쓰지 않습니다. 현재 목록은 'Azure 리소스 목록 갱신' 작업이 바꿉니다.", "The list saved then is not in use. The job \"Update the Azure resource list\" keeps the current one.")
            : kind === "cost" ? opsTx("현재 비용은 '비용 수집' 작업이 읽습니다.", "The job \"Collect the costs\" reads the current costs.") : "",
        ],
        facts: [
          [opsTx("그때의 결과", "Result back then"), opsTx(...row.state)],
          [opsTx("시작 시각", "Started at"), taskWhen(row.ms)],
          jobTook(row.took) ? [opsTx("걸린 시간", "Time taken"), jobTook(row.took)] : null,
          kind === "inventory" ? [opsTx("그때 찾은 리소스", "Resources found then"), opsTx(`${taskNumber(r.resource_count)}개`, taskNumber(r.resource_count))] : null,
          error ? [opsTx("오류", "Error"), opsReasonText(error)] : null,
        ].filter(Boolean),
        sections: [opsDrawerTools({ run_id: row.id, old_record: true, ...r }, opsTx("이전 작업 기록", "Old record"), row.name, row.id)],
        refs: [[opsTx("실행 번호", "Run ID"), row.id], [opsTx("오류 원문", "Error text"), error]],
        context: { source_domain: "operations", source_panel: "scheduler-runs", entity_kind: "workflow", entity_id: row.id },
      }, trigger);
    }

    const jobBad = (row) => /^(?:failed|late|partial)$/.test(row.result || "");
    defineTaskScreen("scheduler-runs", {
      box: "sched", rowAttr: "data-sched-id", chipAttr: "data-sched-view", urlName: "view", chips: JOB_CHIPS,
      unread: ["정기 작업을 불러오지 못했습니다", "The regular jobs could not be read"],
      empty: [["실행된 정기 작업이 없습니다", "No regular job has run"], ["FDAI 서버가 첫 작업을 마치면 여기에 표시합니다.", "Jobs show up here after the FDAI server finished the first one."]],
      read: readRegularJobs,
      // With one job chosen the list shows its runs, or the job itself when only the last run is kept.
      source: (rows) => {
        if (schedTask === "all") return rows;
        const job = rows.find((row) => row.id === schedTask);
        return job ? (job.runs.length ? job.runs : [job]) : rows;
      },
      inChip: (row, chip) => chip === "all" || (chip === "old" ? Boolean(row.old) : jobBad(row)),
      noneIn: (chip) => (chip === "bad" ? opsTx("실패하거나 늦은 작업이 없습니다.", "No job failed or is late.") : ""),
      note: (d, rows) => {
        if (!d.regular_jobs) return opsTx("일부 정기 작업을 불러오지 못했습니다. 아래 목록이 전부가 아닐 수 있습니다.", "Some regular jobs could not be read. The list may not be complete.");
        const timed = rows.filter((row) => row.every);
        return timed.length && timed.every((row) => row.result === "late")
          ? opsTx("정기 작업이 모두 멈춰 있습니다. FDAI 서버(Core)가 실행 중인지 확인하세요.", "Every regular job has stopped. Check that the FDAI server (Core) is running.") : "";
      },
      figures: (d, rows) => {
        const jobs = rows.filter((row) => row.group === "job");
        const good = jobs.filter((row) => row.result === "ok").length;
        const bad = jobs.filter(jobBad);
        const last = Math.max(0, ...jobs.map((row) => row.ms));
        const cve = jobs.find((row) => row.id === JOB_CVE);
        const pick = (chip) => () => { schedTask = "all"; chooseTaskChip("scheduler-runs", chip); };
        return [
          { label: opsTx("정상으로 도는 작업", "Jobs that run well"), value: d ? good : null, unit: opsTx(`/ ${jobs.length}개`, `of ${jobs.length}`), note: rows.length > jobs.length ? opsTx(`오래된 기록 ${rows.length - jobs.length}건은 뺐습니다`, `Without ${rows.length - jobs.length} old records`) : "", onOpen: pick("all") },
          { label: opsTx("확인이 필요한 작업", "Jobs that need a look"), value: d ? bad.length : null, unit: opsTx("개", ""), alert: bad.length > 0, note: bad[0]?.name || "", onOpen: pick("bad") },
          { label: opsTx("마지막 실행", "Last run"), value: d ? taskAgo(last) || opsTx("없음", "None") : null },
          { label: opsTx("취약점 목록 동기화", "Vulnerability list"), value: d ? (cve ? taskAgo(cve.ms) : opsTx("없음", "None")) : null, ...(cve ? { note: opsTx(...cve.state), onOpen: (node) => cve.open(node) } : {}) },
        ];
      },
      paint(read) {
        const select = document.getElementById("schedTaskFilter");
        if (!select) return;
        const jobs = read ? this.rows.filter((row) => row.group === "job") : [];
        if (schedTask !== "all" && read && !jobs.some((row) => row.id === schedTask)) schedTask = "all";
        select.replaceChildren(domEl("option", { value: "all", text: opsTx("전체 작업", "All jobs") }), ...jobs.map((row) => domEl("option", { value: row.id, text: row.name })));
        select.value = jobs.length ? schedTask : "all";
      },
      cells: (row) => [
        taskMainCell(row.id === JOB_CVE || row.job === JOB_CVE ? "/azure-icons/network-security-group.svg" : "/azure-icons/monitor.svg", row.group === "run" && row.job === JOB_CVE ? taskWhen(row.ms) : row.name, row.old ? opsTx("이전 버전이 남긴 기록", "Left by an earlier version") : row.say),
        taskCell("결과", "Result", window.FdaiParts.badge(opsTx(...row.state), row.tone)),
        taskTimeCell("마지막 실행", "Last run", row.ms, opsTx("아직 없음", "Not yet")),
        taskCell("걸린 시간", "Time taken", jobTook(row.took) || opsTx("기록 없음", "Not recorded")),
        taskCell("주기", "Interval", row.old ? opsTx("더 실행하지 않음", "No longer runs") : row.group === "run" || row.every === null ? opsTx("자동", "Automatic") : jobEvery(row.every)),
      ],
      plain: (row) => ({ id: row.id, name: row.name, result: row.old ? "old_record" : row.result, last_run: row.ms ? new Date(row.ms).toISOString() : "", detail: row.raw }),
    });

    /* ---- background work ---- */
    const BG_CHIPS = { all: ["전체", "All"], discussion: ["에이전트 토론", "Agent discussions"], investigation: ["심층 조사", "Investigations"], inventory: ["리소스 동기화", "Resource sync"], failed: ["실패 · 오류만", "Failed only"] };
    const BG_CADENCES = {
      morning: ["매일 아침", "Every morning"], weekly: ["매주", "Every week"], monthly: ["매달", "Every month"], situational: ["일이 생겼을 때", "When something comes up"], manual: ["사람이 요청", "On request"], calibration: ["판단 기준 점검", "Calibration"],
    };
    /** Agents that end without one opinion did their work: this is a result, not a failure. */
    const BG_RESULTS = {
      aligned: ["live", ["의견 일치", "Agreed"], ["에이전트들의 의견이 같았습니다.", "The agents agreed."]],
      conflicting: ["neutral", ["의견이 갈림", "No agreement"], ["에이전트들의 의견이 달라 결론을 내지 않았습니다.", "The agents did not agree, so there is no conclusion."]],
      insufficient_evidence: ["neutral", ["근거 부족", "Not enough evidence"], ["판단할 근거가 부족해 결론을 내지 않았습니다.", "There was not enough evidence for a conclusion."]],
    };
    const BG_STATES = {
      queued: ["neutral", ["순서 대기", "In line"]], cancelled: ["neutral", ["취소됨", "Cancelled"]], timed_out: ["sec", ["시간 초과", "Out of time"]],
      running: ["sre", ["진행 중", "Running"]], completed: ["live", ["끝남", "Ended"]], partial: ["neutral", ["일부만 끝남", "Partly ended"]], held: ["neutral", ["결론 없이 끝남", "Ended without a conclusion"]], aborted: ["sec", ["중단됨", "Stopped"]], failed: ["sec", ["실패", "Failed"]],
    };
    const bgState = (raw) => BG_STATES[{ succeeded: "completed", complete: "completed", error: "failed" }[raw] || raw] || ["neutral", ["상태 기록 없음", "State not recorded"]];


    function readBgDiscussion(r) {
      const [tone, state] = bgState(r.status);
      const result = BG_RESULTS[r.consensus_state];
      const row = {
        id: r.id, raw: r, group: "discussion", ms: taskMs(r.completed_at) || taskMs(r.created_at), tone, state, failed: r.status === "aborted", keys: [],
        name: opsTx(fdaiDiscussionTitle(r.title_ko), fdaiDiscussionTitle(r.title_en || r.title_ko, true)), kind: opsTx("에이전트 토론", "Agent discussion"), agent: r.moderator_agent,
        result: r.status === "running" ? opsTx("토론 중", "In progress") : result ? opsTx(...result[1]) : opsTx("기록 없음", "Not recorded"),
      };
      row.find = `${r.title_ko} ${r.title_en} ${r.moderator_agent}`;
      row.open = (node) => window.FdaiParts.drawer.open({
        id: row.id,
        title: row.name,
        badge: { text: opsTx(...state), tone },
        meta: row.kind,
        summary: [
          r.status === "running" ? opsTx("에이전트들이 지금 의견을 모으고 있습니다.", "The agents are discussing it now.") : result ? opsTx(...result[2]) : "",
          opsTx(r.summary_ko, r.summary_en || r.summary_ko),
          opsTx("토론은 읽기만 하므로 리소스를 바꾸지 않습니다.", "A discussion only reads. It changes no resource."),
        ],
        facts: [
          [opsTx("진행한 에이전트", "Led by"), opsTx(hActor(r.moderator_agent), opsEnOf(hActor(r.moderator_agent)))],
          [opsTx("시작한 때", "Held"), BG_CADENCES[r.cadence] ? opsTx(...BG_CADENCES[r.cadence]) : ""],
          [opsTx("시작 시각", "Started at"), taskWhen(taskMs(r.created_at))],
          Number(r.duration_ms) ? [opsTx("걸린 시간", "Time taken"), jobTook(Number(r.duration_ms))] : null,
        ].filter(Boolean),
        sections: [opsDrawerTools({ id: r.id, title: row.name, status: r.status, result: r.consensus_state, created_at: r.created_at }, row.kind, row.name, row.id)],
        next: taskOff("agent-activity") ? null : { text: r.status === "running" ? opsTx("결론이 날 때까지 기다리세요.", "Wait for the result.") : r.status === "held" || r.status === "aborted" ? opsTx("에이전트들이 무엇 때문에 결론을 내지 못했는지 읽어 보세요.", "Read why the agents reached no result.") : opsTx("할 일은 없습니다.", "Nothing needs to be done."), links: [{ label: opsTx("토론 내용 읽기", "Read the discussion"), href: `/agents/deliberations/${encodeURIComponent(r.id)}` }] },
        refs: [[opsTx("토론 번호", "Discussion ID"), r.id]],
        context: { source_domain: "operations", source_panel: "background-tasks", entity_kind: "workflow", entity_id: r.id },
      }, node);
      return row;
    }

    /** Why an investigation has no answer, and what the person can do. */
    const BG_REASONS = {
      no_free_place: ["다른 조사가 많아 시작하지 못했습니다. 잠시 후 다시 요청하세요.", "It could not start because of other investigations. Ask again in a moment."],
      chat_did_not_answer: ["답을 만들지 못했습니다. 질문을 조금 바꿔 다시 요청하세요.", "No answer could be made. Change the question a little and ask again."],
      time_limit: ["10분 안에 끝내지 못했습니다. 질문의 범위를 좁혀 다시 요청하세요.", "It did not end within 10 minutes. Ask a narrower question."],
      process_lost: ["조사 중에 콘솔이 다시 시작되어 결과가 없습니다. 다시 요청하세요.", "The Console restarted during the investigation, so there is no result. Ask again."],
      cancelled_by_person: ["사람이 취소했습니다.", "A person cancelled it."],
    };
    const bgActive = (t) => t.status === "queued" || t.status === "running";
    const bgFailedSay = () => opsTx("처리하지 못했습니다. 잠시 후 다시 시도해 주세요.", "That did not work. Try again in a moment.");

    /** The answer of the chat, first as plain text and then with its headings and tables. */
    function bgAnswerNode(answer) {
      const node = domEl("div", { className: "agent-prose chat-md ed-prose bg-answer", attrs: { "data-i18n-skip": "" }, text: answer });
      window.fdaiRenderAnswer?.(node, answer);
      return node;
    }

    function readBgInvestigation(t) {
      const [tone, state] = bgState(String(t.status || "").toLowerCase());
      const active = bgActive(t);
      const why = BG_REASONS[t.reason] ? opsTx(...BG_REASONS[t.reason]) : "";
      const row = {
        id: t.task_id, raw: t, group: "investigation", ms: t.ended_ms || t.started_ms || t.created_ms || 0, tone, state, failed: tone === "sec", keys: [],
        name: t.request_summary || opsTx("심층 조사", "Investigation"), kind: [opsTx("심층 조사", "Investigation"), t.resource].filter(Boolean).join(" · "), agent: "Bragi",
        result: t.result_summary || (t.answer ? opsTx("답변 있음", "Answered") : active ? opsTx("아직 없음", "Not yet") : opsTx("없음", "None")),
      };
      row.find = `${t.request_summary} ${t.resource} ${t.result_summary}`;
      const took = t.started_ms && t.ended_ms ? t.ended_ms - t.started_ms : 0;
      const links = [
        active ? { label: opsTx("조사 취소", "Cancel the investigation"), onClick: () => cancelBgInvestigation(row.id) } : null,
        t.answer ? taskLink("command-deck-chat", opsTx("채팅에서 이어서 묻기", "Ask more in the chat"), `/chat/sessions/${encodeURIComponent(t.session_id)}`) : null,
      ].filter(Boolean);
      row.view = () => ({
        id: row.id,
        title: row.name,
        badge: { text: opsTx(...state), tone },
        meta: opsTx("심층 조사", "Investigation"),
        summary: [
          t.status === "queued" ? opsTx("앞선 조사가 끝나기를 기다립니다.", "It waits for other investigations to end.")
            : t.status === "running" ? opsTx("지금 조사하고 있습니다. 이 화면을 떠나도 계속합니다.", "It is running now and goes on when you leave this screen.")
              : t.answer && t.measurement_status === "not-measured" ? opsTx("조사를 마쳤지만 실제 자료로 확인한 답이 아닙니다.", "The investigation is done, but the answer was not checked against real data.")
              : t.answer ? opsTx("조사를 마쳤습니다. 아래에서 답변을 읽을 수 있습니다.", "The investigation is done. The answer is below.") : why || opsTx("결과가 없습니다.", "There is no result."),
          opsTx("조사는 읽기만 하므로 리소스를 바꾸지 않습니다.", "An investigation only reads. It changes no resource."),
        ],
        facts: [
          [opsTx("대상", "Target"), t.resource],
          [opsTx("요청 시각", "Asked at"), taskWhen(t.created_ms)],
          t.ended_ms ? [opsTx("끝난 시각", "Ended at"), taskWhen(t.ended_ms)] : null,
          took >= 1000 ? [opsTx("걸린 시간", "Time taken"), jobTook(took)] : null,
          t.evidence_count ? [opsTx("근거", "Evidence"), opsTx(`${t.evidence_count}건`, String(t.evidence_count))] : null,
        ].filter(Boolean),
        sections: [
          t.answer ? { title: opsTx("답변", "Answer"), node: bgAnswerNode(t.answer) } : null,
          opsDrawerTools(t, row.kind, row.name, row.id),
        ].filter(Boolean),
        next: links.length ? { links } : null,
        refs: [[opsTx("작업 번호", "Task ID"), row.id]],
        context: { source_domain: "operations", source_panel: "background-tasks", entity_kind: "workflow", entity_id: row.id },
      });
      row.open = (node) => window.FdaiParts.drawer.open({
        ...row.view(),
        // The open details follow the investigation until it ends.
        again: async () => {
          const now = TASK_SCREENS["background-tasks"].rows?.find?.((one) => one.id === row.id);
          return now?.view ? now.view() : null;
        },
      }, node);
      return row;
    }

    async function bgSend(path, body) {
      const res = await fetch(`/api/v1/operations/background-tasks${path}`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) });
      return { ok: res.ok, status: res.status, answer: await res.json().catch(() => ({})) };
    }

    async function bgReadNow() {
      await probeActivePanelApi("background-tasks", { force: true, fresh: true, fromPulse: true });
      await window.FdaiParts.drawer.freshen();
    }

    /** Reads the list again every few seconds while an investigation of this person goes on. */
    let bgTimer = 0;
    function followBgInvestigations(data) {
      if (bgTimer || !(data.operator_tasks || []).some(bgActive)) return;
      bgTimer = window.setTimeout(async () => {
        bgTimer = 0;
        if (activePanelId() !== "background-tasks") return;
        if (!document.hidden) await bgReadNow();
        followBgInvestigations(TASK_SCREENS["background-tasks"].data || {});
      }, 4000);
    }

    async function cancelBgInvestigation(id) {
      const sent = await bgSend(`/${encodeURIComponent(id)}/cancel`, {});
      showToast(sent.ok ? opsTx("조사를 취소했습니다.", "The investigation is cancelled.")
        : sent.status === 409 ? opsTx("이미 끝난 조사입니다.", "The investigation has already ended.") : bgFailedSay());
      await bgReadNow();
    }

    /** The progress ledger belongs to the earlier version. Today the resource list is a regular job. */
    function readBgInventory(r) {
      const done = r.state === "complete" || r.stage === "complete";
      const ms = taskMs(r.recorded_at);
      const row = {
        id: r.run_id, raw: r, group: "inventory", old: true, ms, tone: "neutral", state: TASK_OLD_TEXT, failed: r.state === "failed", keys: [],
        name: opsTx("리소스 목록 수집", "Resource list collected"), kind: opsTx("리소스 동기화", "Resource sync"), agent: "Huginn",
        result: done ? opsTx("그때 끝남", "Ended back then") : opsTx("그때 끝나지 않음", "Did not end back then"),
      };
      row.find = `${row.name} ${r.run_id}`;
      const near = Number(r.nearby_inventory_audit?.seq) || 0;
      row.open = (node) => window.FdaiParts.drawer.open({
        id: row.id,
        title: row.name,
        badge: { text: opsTx(...TASK_OLD_TEXT), tone: "neutral" },
        meta: taskAgo(ms),
        summary: [taskOldSay(ms), opsTx("지금은 'Azure 리소스 목록 갱신' 정기 작업이 리소스 목록을 바꿉니다.", "Today the regular job \"Update the Azure resource list\" keeps the resource list.")],
        facts: [[opsTx("기록 시각", "Recorded at"), taskWhen(ms)], [opsTx("그때의 결과", "Result back then"), row.result]],
        flow: (r.events || []).map((ev) => ({ title: ev.stage === "complete" || ev.state === "complete" ? opsTx("수집 끝", "Collected") : opsTx(hMode(ev.stage || ev.state), opsEnOf(hMode(ev.stage || ev.state))), time: taskWhen(taskMs(ev.recorded_at)) })),
        sections: [opsDrawerTools({ run_id: r.run_id, state: r.state, stage: r.stage, recorded_at: r.recorded_at, old_record: true }, row.kind, row.name, row.id)],
        next: { links: [
          taskLink("scheduler-runs", opsTx("스케줄러 실행 이력에서 보기", "See it in the regular jobs"), buildPanelItemUrl("scheduler-runs", "inventory")),
          near ? taskLink("audit", opsTx("동일 시각대 인벤토리 관측 보기", "Open the observation of the same time"), buildPanelItemUrl("audit", `audit:${near}`)) : null,
          taskLink("audit", opsTx("인벤토리 관련 운영 이력 검색", "Search the audit log for the inventory"), buildAuditSearchUrl("inventory")),
        ].filter(Boolean) },
        refs: [[opsTx("작업 번호", "Run ID"), r.run_id], [opsTx("시도 번호", "Attempt ID"), r.attempt_id], [opsTx("기록 지문", "Record digest"), r.record_digest]],
        context: { source_domain: "operations", source_panel: "background-tasks", entity_kind: "workflow", entity_id: r.run_id },
      }, node);
      return row;
    }

    defineTaskScreen("background-tasks", {
      box: "bg", rowAttr: "data-bg-id", chipAttr: "data-bg-filter", urlName: "filter", chips: BG_CHIPS,
      unread: ["백그라운드 작업을 불러오지 못했습니다", "The background work could not be read"],
      empty: [["기록된 백그라운드 작업이 없습니다", "No background work is recorded"], ["에이전트가 토론하거나 조사를 마치면 여기에 표시합니다.", "Discussions and investigations of the agents show up here."]],
      read: (d) => [...(d.operator_tasks || []).map(readBgInvestigation), ...(d.deliberations || []).map(readBgDiscussion)].sort((a, b) => b.ms - a.ms)
        .concat((d.inventory_progress_runs || []).map(readBgInventory)),
      inChip: (row, chip) => chip === "all" || (chip === "failed" ? row.failed : row.group === chip),
      noneIn: (chip) => ({
        investigation: opsTx("요청한 조사가 없습니다. 아래에서 새 조사를 시작할 수 있습니다.", "You asked for no investigation yet. You can start one below."),
        failed: opsTx("실패하거나 중단된 작업이 없습니다.", "No work failed or was stopped."),
      })[chip] || "",
      note: (d) => (d.deliberations === null ? opsTx("에이전트 토론을 불러오지 못했습니다. 아래 목록이 전부가 아닙니다.", "The agent discussions could not be read. The list is not complete.") : ""),
      countText: (rows, all) => (all.filter((row) => row.group === "discussion").length >= 60 ? opsTx(`최근 토론 60건까지 표시 · ${rows.length}건`, `Up to 60 recent discussions · ${rows.length}`) : ""),
      figures: (d, rows) => {
        const now = Date.now();
        const talks = rows.filter((row) => row.group === "discussion");
        const read = Boolean(d) && d.deliberations !== null;
        const running = rows.filter((row) => /^(?:running|queued)$/.test(row.raw.status) && !row.old).length;
        const recent = talks.filter((row) => now - row.ms < 7 * 86400000);
        const failed = rows.filter((row) => row.failed && !row.old).length;
        const one = opsTx("건", "");
        const pick = (chip) => () => chooseTaskChip("background-tasks", chip);
        return [
          { label: opsTx("지금 진행 중", "Running now"), value: read ? running : null, unit: one },
          { label: opsTx("최근 7일 토론", "Discussions in 7 days"), value: read ? recent.length : null, unit: one, note: read && recent.length ? opsTx(`의견 일치 ${recent.filter((row) => row.raw.consensus_state === "aligned").length}건`, `${recent.filter((row) => row.raw.consensus_state === "aligned").length} agreed`) : "", onOpen: pick("discussion") },
          { label: opsTx("실패한 작업", "Failed work"), value: read ? failed : null, unit: one, alert: failed > 0, onOpen: pick("failed") },
        ];
      },
      cells: (row) => [
        taskMainCell(row.group === "inventory" ? "/azure-icons/monitor.svg" : "/azure-icons/logic-apps.svg", row.name, row.kind),
        taskCell("담당 에이전트", "Agent", opsTx(hActor(row.agent), opsEnOf(hActor(row.agent)))),
        taskCell("상태", "State", window.FdaiParts.badge(opsTx(...row.state), row.tone)),
        taskCell("결과", "Result", domEl("span", { text: row.result, attrs: { "data-raw": "" } })),
        taskTimeCell("확인 시각", "Checked", row.ms),
      ],
      plain: (row) => (row.old ? { ...row.raw, old_record: true } : row.raw),
    });

    /* ---- automations ---- */
    const WF_CHIPS = { all: ["전체", "All"], enforce: ["실제 적용", "Applies changes"], shadow: ["관찰 전용", "Observe only"], failed: ["실패 · 주의", "Failed"] };
    let wfView = "board";

    function readWorkflow(w, processes) {
      const live = /^(?:enforce|active|published)$/.test(String(w.lifecycle || "").toLowerCase());
      const runs = processes.filter((p) => p.workflow_ref === w.name).sort((a, b) => taskMs(b.updated_at) - taskMs(a.updated_at));
      const last = runs[0];
      const row = {
        id: w.definition_id || w.name, raw: w, ms: taskMs(w.created_at), mode: live ? "enforce" : "shadow", name: taskWorkflowName(w.name), runs: [], lastMs: last ? taskMs(last.updated_at) : 0,
        failed: Boolean(last && /^(?:failed|aborted|timed_out)$/.test(String(last.status || "").toLowerCase())),
        origin: w.origin === "upstream" ? opsTx("기본 제공", "Built in") : opsTx("직접 만듦", "Made here"), keys: [w.name],
      };
      row.find = `${row.name} ${w.name}`;
      row.open = (node) => window.FdaiParts.drawer.open({
        id: row.id,
        title: row.name,
        badge: { text: opsTx("실행하지 않음", "Does not run"), tone: "neutral" },
        meta: row.origin,
        summary: [
          opsTx("저장된 자동화 정의입니다. 아직 이 정의를 실행하는 기능이 없어 스스로 시작하지 않습니다.", "A stored automation. Nothing runs these definitions yet, so it does not start by itself."),
          live ? opsTx("'실제 적용'으로 설정되어 있지만 지금은 아무것도 바꾸지 않습니다.", "It is set to apply changes, but it changes nothing now.") : opsTx("관찰 전용으로 저장되어 있습니다.", "It is stored as observe only."),
        ],
        facts: [
          [opsTx("설정된 방식", "Set mode"), opsTx(...WF_CHIPS[row.mode])],
          [opsTx("실행 일정", "Schedule"), opsTx("없음", "None")],
          [opsTx("최근 실행", "Last run"), row.lastMs ? opsTx(`${taskWhen(row.lastMs)} (이전 버전)`, `${taskWhen(row.lastMs)} (earlier version)`) : opsTx("없음", "None")],
          w.version ? [opsTx("버전", "Version"), w.version] : null,
          [opsTx("등록 시각", "Registered at"), taskWhen(row.ms)],
        ].filter(Boolean),
        sections: [opsDrawerTools({ definition_id: row.id, name: w.name, version: w.version, lifecycle: w.lifecycle, origin: w.origin }, opsTx("자동화 정의", "Automation"), row.name, row.id)],
        next: { text: opsTx("할 일은 없습니다.", "Nothing needs to be done."), links: [
          last ? taskLink("processes", opsTx("이전 실행 기록 보기", "Open the old run"), buildPanelItemUrl("processes", last.process_id)) : null,
          taskLink("workflow-builder", opsTx("자동화 만들기 화면 열기", "Open the automation builder"), "/governance/workflow-builder"),
        ].filter(Boolean) },
        refs: [[opsTx("자동화 번호", "Automation ID"), row.id], [opsTx("원래 이름", "Original name"), w.name]],
        context: { source_domain: "operations", source_panel: "workflow-apps", entity_kind: "workflow", entity_id: row.id },
      }, node);
      return row;
    }

    defineTaskScreen("workflow-apps", {
      box: "wf", rowAttr: "data-wf-id", chipAttr: "data-wf-mode", urlName: "mode", chips: WF_CHIPS,
      unread: ["저장된 자동화를 불러오지 못했습니다", "The stored automations could not be read"],
      empty: [["저장된 자동화가 없습니다", "No automation is stored"], ["자동화를 만들어 저장하면 여기에 표시합니다.", "An automation shows up here when it is made and stored."]],
      read: (d) => (d.workflows || []).map((w) => readWorkflow(w, d.processes || [])),
      inChip: (row, chip) => chip === "all" || (chip === "failed" ? row.failed : row.mode === chip),
      noneIn: (chip) => ({
        enforce: opsTx("실제로 적용하도록 설정한 자동화가 없습니다.", "No automation is set to apply changes."),
        failed: opsTx("실패한 실행 기록이 없습니다.", "No failed run is recorded."),
      })[chip] || "",
      note: (d, rows) => (rows.length ? opsTx("저장된 자동화 정의만 있습니다. 아직 이 정의를 실행하는 기능이 없어 지금 실행 중인 자동화는 없습니다.", "These are stored definitions. Nothing runs them yet, so no automation is running now.") : ""),
      figures: (d, rows) => {
        const one = opsTx("개", "");
        const pick = (chip) => () => chooseTaskChip("workflow-apps", chip);
        const of = (mode) => rows.filter((row) => row.mode === mode).length;
        return [
          { label: opsTx("저장된 자동화", "Stored automations"), value: d ? rows.length : null, unit: one, onOpen: pick("all") },
          { label: opsTx("지금 실행 중", "Running now"), value: d ? 0 : null, unit: one, note: d ? opsTx("실행 기능이 아직 없습니다", "Nothing runs them yet") : "" },
          { label: opsTx("실제 적용으로 설정", "Set to apply changes"), value: d ? of("enforce") : null, unit: one, onOpen: pick("enforce") },
          { label: opsTx("관찰 전용", "Observe only"), value: d ? of("shadow") : null, unit: one, onOpen: pick("shadow") },
        ];
      },
      paint: () => opsPaintChips("data-mode-switch-btn", wfView, { board: ["단계 보드", "Board"], schedule: ["실행 일정", "Schedule"] }),
      cards: () => wfView === "board",
      board: (rows) => ["enforce", "shadow"].map((mode) => [mode, rows.filter((row) => row.mode === mode)]).filter(([, list]) => list.length).map(([mode, list]) => domEl("section", { className: "wf-lane" },
        domEl("h4", null, opsTx(...WF_CHIPS[mode]), domEl("span", { text: String(list.length) })),
        domEl("div", { className: "wf-cards" }, ...list.map((row) => domEl("button", {
          type: "button", className: "wf-card", attrs: { "data-wf-id": row.id, "data-no-float-open": "true", "data-action-surface": "none", "aria-haspopup": "dialog" }, on: { click: (ev) => row.open(ev.currentTarget) },
        }, domEl("strong", { text: row.name }), domEl("small", { text: `${row.origin} · ${row.lastMs ? opsTx(`${taskAgo(row.lastMs)} 실행 (이전 버전)`, `ran ${taskAgo(row.lastMs)} (earlier version)`) : opsTx("실행 기록 없음", "never ran")}` })))))),
      cells: (row) => [
        taskMainCell("/azure-icons/logic-apps.svg", row.name, row.origin),
        taskCell("실행 일정", "Schedule", opsTx("없음", "None")),
        taskCell("최근 실행", "Last run", row.lastMs ? opsTx(`${taskAgo(row.lastMs)} (이전 버전)`, `${taskAgo(row.lastMs)} (earlier version)`) : opsTx("없음", "None")),
        taskCell("방식", "Mode", opsTx(...WF_CHIPS[row.mode])),
        taskTimeCell("등록 시각", "Registered", row.ms),
      ],
      plain: (row) => row.raw,
    });

    /* ---- GPUs ---- */
    const GPU_VRAM_LIMIT = 85;
    const GPU_USE_LIMIT = 90;
    const GPU_PROBLEMS = {
      "memory pressure": ["메모리 부족", "Memory is short"], "vram pressure": ["메모리 부족", "Memory is short"], "thermal throttling": ["온도가 높아 느려짐", "Slowed down by heat"], "power throttling": ["전력 제한으로 느려짐", "Slowed down by the power limit"], "high utilization": ["사용률이 높음", "Utilization is high"],
    };
    const GPU_STATES = {
      ok: ["live", ["정상", "Normal"]], alert: ["sre", ["확인 필요", "Needs a look"]], off: ["neutral", ["꺼짐", "Off"]], old: ["neutral", TASK_OLD_TEXT], unread: ["neutral", ["수집 안 됨", "Not collected"]], late: ["neutral", ["수집 지연", "Collection delayed"]],
    };

    function readGpu(n, assess, cves) {
      const st = String(n.collector_status || "").toLowerCase();
      const power = String(n.power_state || "").toLowerCase();
      const num = (v) => (typeof v === "number" && Number.isFinite(v) ? v : null);
      const off = st === "stopped" || power.includes("deallocated") || power.includes("stopped");
      const old = !off && (st === "stale" || Boolean(n.stale));
      const vram = num(n.vram_pct);
      const use = num(n.utilization_pct);
      const measured = !off && !old && (st === "ready" || use !== null || vram !== null);
      const code = String(n.finding?.kind || "").trim().toLowerCase().replace(/[_-]+/g, " ");
      const problems = !measured ? [] : [
        code ? opsTx(...(GPU_PROBLEMS[code] || [hRes(n.finding.kind), opsEnOf(hRes(n.finding.kind))])) : "",
        vram !== null && vram >= GPU_VRAM_LIMIT ? opsTx(`메모리를 ${Math.round(vram)}% 쓰고 있음`, `${Math.round(vram)}% of the memory is in use`) : "",
        use !== null && use >= GPU_USE_LIMIT ? opsTx(`사용률 ${Math.round(use)}%`, `Utilization ${Math.round(use)}%`) : "",
      ].filter(Boolean);
      const key = off && n.state_late ? "late" : off ? "off" : old ? "old" : !measured ? "unread" : problems.length ? "alert" : "ok";
      const ref = String(n.resource_ref || "");
      const local = /host\/local|localhost/i.test(ref);
      const model = String(n.model || "").replace(` (${n.vm_size})`, "").trim() || opsTx("모델 기록 없음", "Model not recorded");
      const id = String(n.gpu_id || n.key || "");
      const row = {
        id, raw: n, key, old, ms: taskMs(n.observed_at), vram, use, problems, measured, model, local, assess, cves,
        temp: num(n.temperature_c), watt: num(n.power_w), wattMax: num(n.power_limit_w), queue: num(n.queue_depth),
        name: /^GPU-[0-9a-f-]{8,}$/i.test(id) || !id ? model : id,
        place: local ? opsTx("이 콘솔이 실행되는 컴퓨터", "The computer that runs this console") : [n.resource_group, window.FdaiParts.region(n.location)].filter(Boolean).join(" · "),
        tone: GPU_STATES[key][0], state: GPU_STATES[key][1], sub: ref, keys: [ref, n.key, n.model],
      };
      row.find = `${row.name} ${model}`;
      row.open = (node) => openGpu(row, node);
      return row;
    }

    /** Shows the read-only command that a driver check would run. The answer is a preview; nothing runs. */
    async function openGpuPreview(row, trigger) {
      const res = await fetch("/api/v1/operations/gpu/driver-probe/dry-run", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ targets: [row.id] }) }).catch(() => null);
      const plan = res?.ok ? (await res.json().catch(() => null))?.plan : null;
      const back = { label: opsTx("GPU 정보로 돌아가기", "Back to the GPU"), onClick: () => row.open(trigger) };
      const base = { id: row.id, part: "driver-preview", title: opsTx("드라이버 조회 미리보기", "Preview of the driver check"), meta: row.name, context: { source_domain: "operations", source_panel: "gpu", entity_kind: "azure_resource", entity_id: row.id } };
      if (!plan) {
        return window.FdaiParts.drawer.open({
          ...base, badge: { text: opsTx("불러오지 못함", "Not loaded"), tone: "neutral" },
          summary: [opsTx("미리보기를 불러오지 못했습니다. VM은 바뀌지 않았습니다.", "The preview could not be loaded. The VM was not changed.")],
          next: { steps: [opsTx("잠시 후 다시 시도해 주세요.", "Check the connection and try again.")], links: [back] },
        }, trigger);
      }
      const command = Object.values(plan.whitelisted_commands || {})[0] || "nvidia-smi --query-gpu=driver_version,name --format=csv,noheader";
      const denied = (plan.denial_reasons || []).filter(Boolean);
      const skipped = plan.skipped_stopped_targets || [];
      return window.FdaiParts.drawer.open({
        ...base, badge: { text: opsTx("미리보기", "Preview"), tone: "neutral" },
        summary: [opsTx("아직 아무것도 실행하지 않았습니다.", "Nothing has been run."), opsTx("실제로 조회하려면 원격 조회를 켜고, 요청한 사람이 아닌 다른 사람의 승인을 받아야 합니다.", "To run it, turn on the remote check and get an approval from someone other than the requester."), opsTx("드라이버를 설치하거나 다시 시작하지 않습니다.", "It never installs a driver or restarts a VM.")],
        facts: [
          [opsTx("원격 조회", "Remote check"), plan.opt_in_enabled ? opsTx("켜짐 (승인 필요)", "On (approval needed)") : opsTx("꺼짐", "Off")],
          [opsTx("실행 제한", "Limits"), opsTx(`한 번에 VM ${plan.max_blast_radius_vms || 5}대, 최대 ${plan.timeout_secs || 15}초`, `${plan.max_blast_radius_vms || 5} VMs at a time, up to ${plan.timeout_secs || 15} seconds`)],
          [opsTx("꺼진 VM", "Stopped VMs"), skipped.length ? opsTx(`${skipped.length}대 제외`, `${skipped.length} left out`) : opsTx("켜지 않음", "Never started")],
        ],
        sections: [{ title: opsTx("실행할 명령", "Command"), node: domEl("code", { className: "cell-mono", text: String(command) }) }],
        next: { links: [back] },
        refs: [[opsTx("미리보기 확인값", "Preview digest"), plan.dry_run_digest], [opsTx("지금 실행할 수 없는 이유", "Why it cannot run now"), denied.join(" | ")]],
      }, trigger);
    }

    function openGpuGuide(row, trigger) {
      return window.FdaiParts.drawer.open({
        id: row.id, part: "collector-guide",
        title: opsTx("GPU 지표 수집기 연결 방법", "Connect the GPU metric collector"),
        meta: row.name,
        summary: [opsTx("수집기를 연결하면 메모리, 사용률, 온도, 전력을 볼 수 있습니다.", "With the collector you see memory, utilization, temperature and power.")],
        next: {
          steps: [opsTx("클러스터에 dcgm-exporter를 배포하세요.", "Deploy dcgm-exporter to the cluster."), opsTx("Prometheus나 Azure Monitor가 그 지표를 읽도록 연결하세요.", "Let Prometheus or Azure Monitor read its metrics."), opsTx("이 화면에서 측정값이 들어오는지 확인하세요.", "Check on this screen that measurements arrive.")],
          links: [{ label: opsTx("GPU 정보로 돌아가기", "Back to the GPU"), onClick: () => row.open(trigger) }, taskLink("scope", opsTx("수집 범위 열기", "Open the collection scope"), "/settings/scope")].filter(Boolean),
        },
        context: { source_domain: "operations", source_panel: "gpu", entity_kind: "azure_resource", entity_id: row.id },
      }, trigger);
    }

    function openGpu(row, trigger) {
      const n = row.raw;
      const nvidia = `${n.gpu_vendor} ${n.model}`.toLowerCase().includes("nvidia");
      const cves = row.cves || {};
      const say = {
        ok: [opsTx("문제 없이 측정되고 있습니다.", "It is measured, and nothing is wrong.")],
        alert: row.problems.map((p) => `${p}.`),
        off: [opsTx("가상 머신이 꺼져 있어 지금은 GPU를 쓰지 않습니다.", "The virtual machine is off, so the GPU is not in use.")],
        late: [opsTx("가상 머신은 꺼진 상태로 기록되어 있지만, 한동안 Azure에서 상태를 불러오지 못했습니다. 지금은 다를 수 있습니다.", "The virtual machine is recorded as off, but its state could not be read from Azure for a while. It may have changed.")],
        old: [opsTx(`마지막 측정이 ${taskAgo(row.ms)}입니다. 지금 상태는 알 수 없습니다.`, `The last measurement was ${taskAgo(row.ms)}. The current state is unknown.`)],
        unread: [opsTx("GPU 지표 수집기가 연결되지 않아 지금 상태를 알 수 없습니다.", "The GPU metric collector is not connected, so the current state is unknown.")],
      }[row.key];
      const steps = {
        alert: [opsTx("이 GPU를 쓰는 작업과 최근 추세를 확인하세요.", "Check the work that uses this GPU and its recent trend.")],
        off: [opsTx("더 쓰지 않으면 삭제를 검토하세요. 꺼져 있어도 디스크 요금은 나갑니다.", "If it is no longer needed, consider deleting it. Its disks are billed even while it is off.")],
        old: [opsTx("이 장비가 켜져 있고 지표 수집기가 실행 중인지 확인하세요.", "Check that this machine is on and that its metric collector is running.")],
        late: [opsTx("수집 설정에서 이 구독을 읽지 못하는 이유를 확인하세요.", "Check in the collection settings why this subscription cannot be read.")],
        unread: [opsTx("지표 수집기(dcgm-exporter)를 연결하세요.", "Connect the metric collector (dcgm-exporter).")],
      }[row.key] || [];
      const total = Number(cves.total_cves || 0);
      const top = (Array.isArray(cves.top_cves) ? cves.top_cves : []).slice(0, 3);
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.name,
        badge: { text: opsTx(...row.state), tone: row.tone },
        meta: row.name === row.model ? row.place : row.model,
        summary: say,
        facts: [
          ["GPU", row.model],
          n.vm_size ? [opsTx("VM 크기", "VM size"), `${n.vm_size}${n.os_type ? ` (${n.os_type})` : ""}`] : null,
          row.place ? [opsTx("위치", "Location"), row.place] : null,
          [opsTx("마지막 측정", "Last measured"), taskWhen(row.ms)],
          n.state_checked_at ? [opsTx("마지막 상태 확인", "State last read"), taskWhen(taskMs(n.state_checked_at))] : null,
          row.vram !== null ? [opsTx("메모리", "Memory"), `${Math.round(row.vram)}%${n.memory_total_mib ? ` (${(n.memory_used_mib / 1024).toFixed(1)} / ${(n.memory_total_mib / 1024).toFixed(1)} GiB)` : ""}`] : null,
          row.use !== null ? [opsTx("사용률", "Utilization"), `${Math.round(row.use)}%`] : null,
          row.temp !== null ? [opsTx("온도", "Temperature"), `${Math.round(row.temp)}°C`] : null,
          row.watt !== null ? [opsTx("전력", "Power"), row.wattMax ? `${Math.round(row.watt)} W / ${Math.round(row.wattMax)} W` : `${Math.round(row.watt)} W`] : null,
          row.queue !== null ? [opsTx("대기 중인 추론 요청", "Queued inference requests"), String(row.queue)] : null,
        ].filter(Boolean),
        sections: [
          nvidia ? {
            title: opsTx("GPU 드라이버 취약점", "GPU driver vulnerabilities"),
            text: opsGpuDriverText({ cveAssessment: row.assess, driverProvenance: n.driver_provenance, driverVersion: n.driver_version }),
            facts: n.driver_version ? [[opsTx("드라이버 버전", "Driver version"), `${n.driver_version}${n.cuda_version ? ` · CUDA ${n.cuda_version}` : ""}`]] : [],
          } : null,
          nvidia && top.length ? {
            title: opsTx("점수가 높은 NVIDIA 공지", "NVIDIA notices with a high score"), count: opsTx(`전체 ${taskNumber(total)}건`, `${taskNumber(total)} in all`),
            text: opsTx("공개된 공지 목록입니다. 이 GPU에 해당한다는 뜻은 아닙니다.", "The published notices. They do not have to apply to this GPU."),
            list: top.map((c) => ({ name: c.cve_id, sub: c.primary_product_name || "NVIDIA GPU", badge: Number(c.cvss_base_score) ? { text: `CVSS ${Number(c.cvss_base_score).toFixed(1)}`, tone: "neutral" } : null, href: taskOff("rules") ? "" : `/governance/rules?view=security&search=${encodeURIComponent(c.cve_id || "")}` })),
          } : null,
          opsDrawerTools({ gpu_id: row.id, model: n.model, state: row.key, observed_at: n.observed_at, vram_pct: row.vram, utilization_pct: row.use, temperature_c: row.temp, driver_version: n.driver_version || null }, "GPU", row.name, row.id),
        ].filter(Boolean),
        next: { steps, links: [
          row.key === "unread" ? { label: opsTx("수집기 연결 방법 보기", "How to connect the collector"), onClick: () => openGpuGuide(row, trigger) } : null,
          nvidia ? { label: opsTx("드라이버 조회 미리보기", "Preview the driver check"), side: true, onClick: () => openGpuPreview(row, trigger) } : null,
          nvidia ? taskLink("rules", opsTx("NVIDIA 취약점 목록", "NVIDIA vulnerability list"), cves.governance_cve_url || "/governance/rules?view=security&search=NVIDIA") : null,
        ].filter(Boolean) },
        refs: [["GPU ID", row.id], [opsTx("리소스 원본", "Resource ID"), n.resource_ref]],
        context: { source_domain: "operations", source_panel: "gpu", entity_kind: "azure_resource", entity_id: row.id },
      }, trigger);
    }

    defineTaskScreen("gpu", {
      box: "gpu", rowAttr: "data-gpu-id",
      unread: ["GPU 정보를 불러오지 못했습니다", "The GPU data could not be read"],
      empty: [["GPU가 없습니다", "There is no GPU"], ["GPU가 있는 가상 머신이나 지표 수집기가 생기면 여기에 표시합니다.", "A virtual machine with a GPU, or a metric collector, shows up here."]],
      read: (d) => {
        const cves = d.nvidia_driver_cve_summary || null;
        const assess = new Map((cves?.node_assessments || []).map((a) => [String(a.gpu_id), a]));
        const order = ["alert", "ok", "late", "unread", "off", "old"];
        return (d.nodes || []).map((n) => readGpu(n, assess.get(String(n.gpu_id || n.key || "")) || null, cves)).sort((a, b) => order.indexOf(a.key) - order.indexOf(b.key));
      },
      source: (rows) => rows.filter((row) => matchesSub(row.sub)),
      note: (d, rows) => (rows.length && rows.every((row) => row.old) ? opsTx(`새로 측정되는 GPU가 없습니다. 아래는 ${taskAgo(Math.max(...rows.map((row) => row.ms)))}에 마지막으로 측정한 기록입니다.`, `No GPU is measured now. The list shows records last measured ${taskAgo(Math.max(...rows.map((row) => row.ms)))}.`) : ""),
      figures: (d, rows) => {
        const now = rows.filter((row) => row.measured);
        const mean = (key) => { const v = now.map((row) => row[key]).filter((x) => x !== null); return v.length ? Math.round(v.reduce((a, b) => a + b, 0) / v.length) : null; };
        const bad = now.filter((row) => row.problems.length);
        const risky = rows.filter((row) => row.assess?.assessment_status === "vulnerable_driver_branch").length;
        const known = rows.some((row) => /^(?:vulnerable|patched)_driver_branch$/.test(row.assess?.assessment_status || ""));
        return [
          { label: opsTx("측정 중인 GPU", "GPUs measured now"), value: d ? now.length : null, unit: opsTx(`/ ${rows.length}개`, `of ${rows.length}`) },
          { label: opsTx("평균 메모리 사용", "Memory in use"), value: mean("vram"), unit: "%" },
          { label: opsTx("확인할 GPU", "GPUs to look at"), value: now.length ? bad.length : null, unit: opsTx("개", ""), alert: bad.length > 0, note: bad[0]?.problems[0] || "", ...(bad[0] ? { onOpen: (node) => bad[0].open(node) } : {}) },
          { label: opsTx("취약한 드라이버", "Vulnerable drivers"), value: known ? risky : null, unit: opsTx("개", ""), alert: risky > 0, note: known || !rows.length ? "" : opsTx("드라이버 버전을 확인하지 못했습니다", "The driver version is not known") },
        ];
      },
      cells: (row) => [
        taskMainCell(row.local ? "/azure-icons/virtual-machine.svg" : iconForResourceType("virtualMachines", row.id), row.name, [row.name === row.model ? "" : row.model, row.place].filter(Boolean).join(" · ")),
        taskCell("상태", "State", window.FdaiParts.badge(opsTx(...row.state), row.tone)),
        taskCell("메모리", "Memory", row.vram === null ? opsTx("측정 안 됨", "Not measured") : `${Math.round(row.vram)}%`),
        taskCell("사용률 · 온도", "Utilization · temperature", [row.use === null ? "" : `${Math.round(row.use)}%`, row.temp === null ? "" : `${Math.round(row.temp)}°C`].filter(Boolean).join(" · ") || opsTx("측정 안 됨", "Not measured")),
        taskTimeCell("마지막 측정", "Last measured", row.ms),
      ],
      plain: (row) => row.raw,
    });

    /* ---- controls of the five lists ---- */
    Object.values(TASK_SCREENS).forEach((s) => {
      const search = taskPart(s, "SearchInput");
      const later = opsDebounce(() => renderTaskScreen(s.panelId), 220);
      search?.addEventListener("input", () => { s.query = search.value || ""; s.page = 1; later(); });
      if (s.chipAttr) document.querySelectorAll(`[${s.chipAttr}]`).forEach((chip) => chip.addEventListener("click", () => chooseTaskChip(s.panelId, chip.getAttribute(s.chipAttr) || "all")));
      taskPart(s, "ExportJsonlBtn")?.addEventListener("click", (ev) => opsExportJsonl(taskFiltered(s).map(s.plain), `fdai-${s.panelId}.jsonl`, ev.currentTarget));
      opsArrowRows(taskPart(s, "Body"));
    });
    document.getElementById("schedTaskFilter")?.addEventListener("change", (ev) => {
      schedTask = ev.target.value || "all";
      opsWriteUrl({ task: schedTask === "all" ? null : schedTask });
      chooseTaskChip("scheduler-runs", "all");
    });
    document.querySelectorAll("#wfViewTabs [data-mode-switch-btn]").forEach((btn) => btn.addEventListener("click", () => {
      wfView = btn.getAttribute("data-mode-switch-btn") || "board";
      TASK_SCREENS["workflow-apps"].page = 1;
      opsWriteUrl({ view: wfView === "board" ? null : wfView });
      renderTaskScreen("workflow-apps");
    }));
    opsArrowTabs(document.getElementById("wfViewTabs"));

    /** Starts an investigation that goes on without this screen. */
    const BG_REFUSALS = {
      investigation_only_reads: ["조사는 읽기만 합니다. 바꾸는 작업은 채팅에서 요청하세요.", "An investigation only reads. Ask for a change in the chat."],
      too_many_investigations: ["조사 3건이 진행 중입니다. 하나가 끝나거나 취소한 뒤 다시 요청하세요.", "Three of your investigations are running. Wait for one to end or cancel one."],
    };
    document.getElementById("bgCreateForm")?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const ask = document.getElementById("bgPromptInput");
      const target = document.getElementById("bgResourceInput");
      const said = document.getElementById("bgFormFeedback");
      const button = document.getElementById("bgCreateSubmitBtn");
      const tell = (text) => { if (said) { said.textContent = text; said.hidden = false; } };
      const what = (ask?.value || "").trim();
      const where = (target?.value || "").trim();
      if (!what || !where) {
        tell(!where ? opsTx("대상 리소스를 입력하세요.", "Enter the target resource.") : opsTx("조사할 내용을 입력하세요.", "Enter what to look into."));
        (where ? ask : target)?.focus();
        return;
      }
      if (button.disabled) return;
      button.disabled = true;
      try {
        const sent = await bgSend("", { resource: where, question: what, lang: opsTx("ko", "en") });
        if (!sent.ok) {
          const known = BG_REFUSALS[sent.answer.error];
          tell(known ? opsTx(...known) : sent.status === 401 || sent.status === 403 ? opsTx("이 계정으로는 조사를 시작할 수 없습니다. 참여자 이상의 역할이 필요합니다.", "This account cannot start an investigation. It needs the Contributor role or higher.") : bgFailedSay());
          return;
        }
        ask.value = "";
        opsPushActivity("bg_investigation_started", `${where}: ${what.slice(0, 60)}`);
        tell(opsTx("조사를 시작했습니다. 이 화면을 떠나도 계속되고, 결과는 위 목록에 남습니다.", "The investigation has started. It goes on when you leave, and the result stays in the list above."));
        await bgReadNow();
      } catch (_e) {
        tell(bgFailedSay());
      } finally {
        button.disabled = false;
      }
    });

    function startTaskScreens() {
      Object.keys(TASK_SCREENS).forEach((panelId) => {
        window.FdaiParts?.drawer.onLink(panelId, (id) => openTaskLink(panelId, id));
        renderTaskScreen(panelId);
      });
    }
    if (window.FdaiParts) startTaskScreens();
    else document.addEventListener("DOMContentLoaded", startTaskScreens, { once: true });
    ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, () => {
      const s = TASK_SCREENS[activePanelId()];
      // Names are written when an answer is read, so another language reads the same answer again.
      if (s && Array.isArray(s.rows)) hydrateTaskScreen(s.panelId, s.data);
      else if (s) renderTaskScreen(s.panelId);
    }));
