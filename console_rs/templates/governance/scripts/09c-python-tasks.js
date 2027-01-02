// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- SCHEDULED PYTHON TASKS (변경 영향 분석 > 자동화 적용 심사) ---------------- */
    // Python tasks that a schedule asks to run on a virtual machine: the list of schedules, storing a
    // task, and planning a stored one. It uses the requests and the form of 09b-action-controls.js.
    (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr } = mm;
      const { parts, request, put, ask, para, who, num, heldText, problemText, pythonTaskName, isShown, state } = govActionControls.kit;
      const $ = (id) => document.getElementById(id);
      const ACTION = "tool.run-python-on-vm";
      const MACHINES = "/api/v1/governance/ontology/instances?resource_type=compute.vm&limit=200";
      const OTHER = "other";
      const MAX_BYTES = 64 * 1024;
      const FIRST_SHOWN = 10;
      /** The last answer of Core, or null with the reason in `problem`. */
      let list = null;
      let problem = "";
      let loading = null;
      let showsAll = false;
      /** What was typed into each form, kept until it is sent or cancelled. */
      let typed = { task: {}, plan: {} };

      function load(again) {
        if (!isShown()) return Promise.resolve();
        if (loading && !again) return loading;
        const mine = request("/python-tasks").then((data) => [data, ""], (err) => [null, err.message]).then(([data, code]) => {
          if (loading !== mine) return;
          loading = null;
          list = data;
          problem = code;
          render();
        });
        loading = mine;
        return mine;
      }

      /* ---- Schedules ---- */
      function whenText(cron) {
        const text = window.fdaiV1Humanize.cron(cron);
        return text.includes("UTC") ? text : `${text} (UTC)`;
      }
      function scheduleRow(schedule) {
        const { schedule_id, enabled } = schedule;
        const host = el("div");
        const last = govLastRequest(schedule.last_run);
        const form = {
          path: "/python-schedule", message: $("actPythonMessage"), back: `actPython-${schedule_id}`,
          body: { schedule_id, cron: schedule.cron, artifact_ref: schedule.artifact_ref, resource_ref: schedule.resource_ref, enabled: !enabled },
          ...(enabled ? {
            confirm: tr("예약 멈추기", "Stop the schedule"),
            lines: [
              tr("다시 시작할 때까지 새 실행을 요청하지 않습니다.", "It asks for no new run until you start it again."),
              tr("이미 승인을 기다리거나 실행 중인 작업은 멈추지 않습니다. 필요 없는 요청은 승인 대기열에서 거부하세요.", "A run that waits for approval or already runs is not stopped. Reject a request you do not need in the approval queue."),
            ],
            done: tr(`'${schedule_id}' 예약을 멈췄습니다.`, `The schedule "${schedule_id}" is stopped.`),
          } : {
            // The reason goes with every later request, where the action asks for 10 characters.
            length: [10, 200],
            confirm: tr("예약 다시 시작", "Start the schedule again"),
            lines: [tr("다음 예정 시각부터 다시 실행을 요청합니다. 멈춘 동안 지난 시각은 건너뜁니다. 실행할 때마다 사람이 승인해야 합니다.", "It asks for a run again from the next set time. Times that passed while it was stopped are skipped. A person must approve every run.")],
            done: tr(`'${schedule_id}' 예약을 다시 시작했습니다.`, `The schedule "${schedule_id}" is started again.`),
          }),
        };
        host.append(el("button", {
          type: "button", cls: "cs-btn", id: form.back, "data-action-surface": "none", "aria-label": `${form.confirm}: ${schedule_id}`,
          text: enabled ? tr("멈추기", "Stop") : tr("다시 시작", "Start again"), on: { click: () => ask(host, form) },
        }));
        const machine = String(schedule.resource_ref || "").split("/").pop();
        return el("li", { "data-python-schedule": schedule_id },
          el("div", { cls: "mm-row" }, el("strong", { cls: "mm-mono", text: schedule_id }),
            mm.badge(...(enabled ? ["live", tr("예약됨", "Scheduled")] : ["neutral", tr("멈춤", "Stopped")]))),
          el("dl", { cls: "mm-facts" },
            el("dt", { text: tr("가상 머신", "Virtual machine") }), el("dd", { text: machine, title: schedule.resource_ref }),
            el("dt", { text: tr("시각", "Time") }), el("dd", { text: whenText(schedule.cron), title: schedule.cron }),
            el("dt", { text: tr("작업", "Task") }), el("dd", { text: pythonTaskName(schedule.artifact_ref), title: schedule.artifact_ref }),
            el("dt", { text: tr("마지막 실행 요청", "Last run requested") }), el("dd", { text: last || tr("마지막으로 저장한 뒤 아직 없음", "None since it was last saved") }),
            el("dt", { text: tr("이유", "Reason") }), el("dd", { text: `${schedule.reason || "-"} (${who(schedule, "created_by")})` })),
          host);
      }

      /* ---- Forms ---- */
      const refresh = (node) => node.dispatchEvent(new Event("input"));
      /** An input that remembers what was typed, so closing the form by accident loses nothing. */
      function input(form, key, node, initial = "") {
        node.value = typed[form][key] ?? initial;
        node.addEventListener("input", () => { typed[form][key] = node.value; });
        return node;
      }
      const textInput = (attrs) => el("input", { type: "text", cls: "cs-input", autocomplete: "off", spellcheck: "false", required: true, ...attrs });

      function askTask(host) {
        const id = input("task", "id", textInput({ maxlength: "80" }));
        const version = input("task", "version", textInput({ maxlength: "64" }), "1.0.0");
        const file = input("task", "file", textInput({ maxlength: "200" }), "main.py");
        const code = input("task", "code", el("textarea", { cls: "cs-input act-code", rows: "10", spellcheck: "false", wrap: "off", required: true }));
        const limit = input("task", "limit", textInput({ type: "number", min: "10", max: "1500", step: "1", inputmode: "numeric" }), "300");
        ask(host, {
          path: "/python-tasks", message: $("actPythonMessage"), back: "actPythonStore",
          confirm: tr("작업 저장", "Store the task"),
          lines: [
            tr("저장만 하고 실행하지는 않습니다. 실행하려면 저장한 뒤 예약하세요.", "This only stores the task and runs nothing. Plan it afterwards to run it."),
            tr("저장한 버전의 내용은 바뀌지 않습니다. 고치려면 새 버전으로 저장하세요.", "A stored version never changes. To change the task, store a new version."),
            tr("내용이 그대로 저장되므로 비밀번호나 키를 넣지 마세요.", "The content is stored as it is, so do not put passwords or keys in it."),
          ],
          fields: [
            { label: tr("작업 ID", "Task ID"), node: id, hint: tr("영문 소문자로 시작하고 소문자, 숫자, . _ - 만 씁니다. 예: disk-check", "Starts with a small letter. Small letters, digits, and . _ - only. Example: disk-check"),
              check: (v) => (govIsPythonId(v) ? "" : tr("작업 ID를 규칙에 맞게 입력하세요.", "Enter a task ID that follows the rule above.")) },
            { label: tr("버전", "Version"), node: version, hint: tr("영문자, 숫자, . _ - 만 씁니다.", "Letters, digits, and . _ - only."),
              check: (v) => (govIsPythonVersion(v) ? "" : tr("버전을 규칙에 맞게 입력하세요.", "Enter a version that follows the rule above.")) },
            { label: tr("시작 파일 이름", "Start file name"), node: file, hint: tr("작업을 시작하는 .py 파일입니다.", "The .py file that starts the task."),
              check: (v) => (govIsPythonFile(v) ? "" : tr("main.py 같은 파일 이름을 입력하세요. 영문자, 숫자, . _ - / 만 쓸 수 있습니다.", "Enter a file name such as main.py. Letters, digits, and . _ - / only.")) },
            { label: tr("파일 내용", "File content"), node: code, hint: tr("64KB까지 저장할 수 있습니다. 가상 머신에서 권한이 적은 사용자(nobody)로 실행됩니다.", "Up to 64 KB. It runs on the virtual machine as a user with few rights (nobody)."),
              check: (v) => (!v ? tr("파일 내용을 입력하세요.", "Enter the file content.")
                : new TextEncoder().encode(code.value).length > MAX_BYTES ? tr("내용이 64KB보다 큽니다.", "The content is larger than 64 KB.") : "") },
            { label: tr("시간 제한(초)", "Time limit (seconds)"), node: limit, hint: tr("이 시간이 지나면 작업을 끝냅니다. 10~1500초", "The task is ended after this time. 10 to 1500 seconds."),
              check: (v) => (/^\d+$/.test(v) && Number(v) >= 10 && Number(v) <= 1500 ? "" : tr("10에서 1500 사이의 정수를 입력하세요.", "Enter a whole number from 10 to 1500.")) },
          ],
          body: () => ({ task: {
            task_id: id.value.trim(), version: version.value.trim(), entrypoint: file.value.trim(),
            files: { [file.value.trim()]: code.value }, timeout_seconds: Number(limit.value),
          } }),
          forget: () => { typed.task = {}; },
          done: tr("작업을 저장했습니다. 이제 예약할 수 있습니다.", "The task is stored. You can plan it now."),
        });
      }

      /** Fills the choice of machines from the inventory. The ID can always be typed instead. */
      async function fillMachines(select, field) {
        const answer = await fetch(MACHINES, { credentials: "same-origin", headers: { Accept: "application/json" } })
          .then((res) => (res.ok ? res.json() : null)).catch(() => null);
        const items = answer?.data?.items;
        const machines = (Array.isArray(items) ? items : []).filter((item) => govIsMachineId(String(item.id)));
        select.replaceChildren(
          el("option", { value: "", text: tr("가상 머신 선택", "Choose a virtual machine") }),
          ...machines.map((item) => [`${item.name || String(item.id).split("/").pop()} (${item.resource_group || "-"})`, item.id])
            .sort(([a], [b]) => a.localeCompare(b)).map(([text, value]) => el("option", { value, text })),
          el("option", { value: OTHER, text: tr("목록에 없음: ID 직접 입력", "Not in the list: enter its ID") }));
        select.value = typed.plan.machine ?? "";
        if (select.selectedIndex < 0) select.value = "";
        select.disabled = false;
        const hint = field.row.querySelector(".mm-muted");
        hint.textContent = !Array.isArray(items) ? tr("자원 목록을 불러오지 못했습니다. ID를 직접 입력하세요.", "The inventory could not be read. Enter the ID yourself.")
          : !machines.length ? tr("자원 목록에 가상 머신이 없습니다.", "The inventory has no virtual machine.")
            : answer.data.total > items.length ? tr("일부만 표시했습니다. 목록에 없으면 ID를 직접 입력하세요.", "Only some are shown. Enter the ID if yours is missing.")
              : tr("실행 중인 Linux 가상 머신에서만 실행됩니다.", "It runs only on a Linux virtual machine that is on.");
        refresh(select);
      }
      function askPlan(host) {
        const name = input("plan", "name", textInput({ maxlength: "80" }));
        const task = input("plan", "task", el("select", { cls: "cs-select", required: true },
          el("option", { value: "", text: tr("작업 선택", "Choose a task") }),
          list.tasks.map((item) => el("option", { value: item.artifact_ref, text: `${item.task_id}@${item.version}` }))));
        const machine = el("select", { cls: "cs-select", required: true, disabled: true }, el("option", { value: "", text: tr("자원 목록을 읽고 있습니다.", "Reading the inventory.") }));
        const machineId = input("plan", "machineId", textInput({ maxlength: "1000" }));
        const cron = input("plan", "cron", textInput({ maxlength: "120" }), "30 2 * * *");
        const reads = el("span", { "aria-live": "polite" });
        const showTime = () => {
          const text = govIsCron(cron.value) ? whenText(cron.value.trim()) : "";
          reads.textContent = text && !text.startsWith(cron.value.trim()) ? tr(` 지금 값: ${text}`, ` This means: ${text}`) : "";
        };
        cron.addEventListener("input", showTime);
        showTime();
        const machineField = { label: tr("가상 머신", "Virtual machine"), node: machine, hint: " ", check: (v) => (v ? "" : tr("가상 머신을 고르세요.", "Choose a virtual machine.")) };
        const idField = {
          label: tr("가상 머신 ID", "Virtual machine ID"), node: machineId, hidden: true,
          hint: tr("자원 목록에 있는 ID를 그대로 넣으세요. 끝부분이 /providers/microsoft.compute/virtualmachines/이름 입니다.", "Enter the ID as the inventory shows it. It ends with /providers/microsoft.compute/virtualmachines/name."),
          check: (v) => (govIsMachineId(v) ? "" : tr("가상 머신의 ID가 아닙니다.", "This is not the ID of a virtual machine.")),
        };
        machine.addEventListener("input", () => {
          typed.plan.machine = machine.value;
          idField.row.hidden = machine.value !== OTHER;
        });
        ask(host, {
          path: "/python-schedule", message: $("actPythonMessage"), back: "actPythonPlan", length: [10, 200],
          confirm: tr("실행 예약", "Plan the task"),
          lines: [
            tr("정한 시각마다 실행을 요청합니다. 실행할 때마다 사람이 승인해야 시작합니다.", "It asks for a run at each set time. Every run starts only after a person approves it."),
            tr("작업이 한 일은 FDAI가 되돌릴 수 없습니다.", "FDAI cannot undo what a task did."),
          ],
          fields: [
            { label: tr("예약 이름", "Schedule name"), node: name, hint: tr("영문 소문자, 숫자, - 로 3~80자. 예: nightly-disk-check", "3 to 80 small letters, digits, or hyphens. Example: nightly-disk-check"),
              // Core would replace a schedule with the same name.
              check: (v) => (!govIsScheduleName(v) ? tr("예약 이름을 규칙에 맞게 입력하세요.", "Enter a name that follows the rule above.")
                : list?.schedules.some((item) => item.schedule_id === v) ? tr("같은 이름의 예약이 이미 있습니다. 다른 이름을 입력하세요.", "A schedule with this name exists. Enter another name.") : "") },
            { label: tr("저장한 작업", "Stored task"), node: task, check: (v) => (v ? "" : tr("작업을 고르세요.", "Choose a task.")) },
            machineField, idField,
            { label: tr("시각 (cron, UTC)", "Time (cron, UTC)"), node: cron,
              hint: [tr("분 시 일 월 요일 순서입니다. 한국 시간은 UTC보다 9시간 빠릅니다.", "Minute, hour, day, month, weekday. The time is UTC, not your local time."), reads],
              check: (v) => (govIsCron(v) ? "" : tr("30 2 * * 1-5 처럼 다섯 칸을 입력하세요.", "Enter five fields, such as 30 2 * * 1-5.")) },
          ],
          body: () => ({
            schedule_id: name.value.trim(), artifact_ref: task.value, cron: cron.value.trim(), enabled: true,
            resource_ref: machine.value === OTHER ? machineId.value.trim() : machine.value,
          }),
          forget: () => { typed.plan = {}; },
          done: tr("실행을 예약했습니다. 정한 시각에 승인 요청이 올라옵니다.", "The task is planned. A request for approval appears at each set time."),
        });
        fillMachines(machine, machineField);
      }

      /* ---- The card ---- */
      function noteNodes() {
        if (!list) {
          const shared = state();
          if (!problem) return [para(tr("예약을 확인하고 있습니다.", "Checking the schedules."))];
          // The emergency stop above already explains a Core that does not answer, with a retry.
          return !shared.controls ? [para(problemText(problem), true)]
            : [mm.notice(tr("예약된 작업을 확인하지 못했습니다", "Could not read the scheduled tasks"), problemText(problem), () => load(true))];
        }
        const action = state().controls?.actions.find((item) => item.action_type === ACTION);
        const held = heldText() || (action && action.mode !== "enforce"
          ? tr("지금은 '가상 머신에서 Python 실행' 조치가 관찰만 하는 상태입니다. 승인해도 실행하지 않고 기록만 남깁니다.", "The action \"Run Python on a virtual machine\" only observes now. An approved run is recorded but not started.") : "");
        return [held ? para(held) : null, list.schedules.length ? null : para(tr("예약된 작업이 없습니다.", "No task is scheduled."), true)].filter(Boolean);
      }
      function render() {
        $("actPythonTitle").textContent = tr("예약된 Python 작업", "Scheduled Python tasks");
        $("actPythonDesc").textContent = tr("정한 시각마다 가상 머신에서 Python 작업을 실행하자고 요청합니다. 실행할 때마다 사람이 승인해야 하고, 예약 시각은 UTC입니다.", "At each set time, FDAI asks to run a Python task on a virtual machine. A person must approve every run, and the set times are UTC.");
        put($("actPythonNote"), ...noteNodes());
        const schedules = list?.schedules || [];
        const shown = showsAll ? schedules : schedules.slice(0, FIRST_SHOWN);
        put($("actPythonList"), ...shown.map(scheduleRow), shown.length < schedules.length ? el("li", {}, el("button", {
          type: "button", cls: "cs-btn", "data-action-surface": "none", text: tr(`예약 ${num(schedules.length)}건 모두 보기`, `Show all ${num(schedules.length)} schedules`),
          on: { click: () => { showsAll = true; render(); } },
        })) : null);
        const host = $("actPythonActions");
        const button = (id, text, open, extra) => el("button", { type: "button", id, cls: "cs-btn", "data-action-surface": "none", text, on: { click: () => open(host) }, ...extra });
        put(host, list ? el("div", { cls: "mm-row" },
          button("actPythonStore", tr("새 작업 저장", "Store a task"), askTask),
          button("actPythonPlan", tr("실행 예약", "Plan a task"), askPlan, list.tasks.length ? {} : { disabled: true, "aria-describedby": "actPythonNeeds" }),
          list.tasks.length ? null : el("span", { cls: "mm-muted", id: "actPythonNeeds", text: tr("예약하려면 먼저 작업을 저장하세요.", "Store a task first to plan it.") })) : null);
      }
      function reset() {
        list = null;
        loading = null;
        problem = "";
        typed = { task: {}, plan: {} };
        $("actPythonMessage").textContent = "";
      }
      // Its text is in the language of the moment it was written.
      window.addEventListener("fdai:locale-change", () => { $("actPythonMessage").textContent = ""; });
      parts.push({ load, render, reset });
    })();
