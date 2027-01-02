// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- ACTION CONTROLS (변경 영향 분석 > 자동화 적용 심사) ---------------- */
    // What FDAI may change for real: the emergency stop, the mode of each action type, the retry of
    // failed events and the decision on drafted and learned rules. 09c adds the scheduled Python tasks. Core owns
    // every state shown here. When it cannot be read, the page says so and shows no state and no
    // button that depends on it.
    // Parts with `data-i18n-skip` hold words that a person wrote; the page translator would drop them.
    const govActionControls = (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr } = mm;
      const $ = (id) => document.getElementById(id);
      const PANEL = "promotion-gates";
      const API = "/api/v1/agents/controls";
      const FORM = "[data-act-form]";
      const STATE_ORDER = ["on", "ready", "watch", "unsupported", "unknown"];
      /** The last answer of Core, or null with the reason in `problem`. */
      let controls = null;
      let problem = "";
      /** The stored action list and change history. It names the actions even when Core is down. */
      let gates;
      let filter = "all";
      let page = 1;
      let pageSize = 10;
      let loading = null;
      let formCount = 0;
      let draftsDrawn = "";
      let learnedDrawn = "";
      let budgetsDrawn = "";
      let objectivesDrawn = "";
      let historyDrawn = "";
      /** Cards of other files that load, draw and reset together with this page. */
      const parts = [];
      /** The part of the drawer that turns an action on or off. It stays the same, so an open form does too. */
      const mode = {
        id: "", drawn: "",
        note: el("div", { cls: "mm-stack", id: "promoModeNote" }),
        actions: el("div", { id: "promoModeActions" }),
        message: el("p", { cls: "act-message", id: "promoModeMessage", role: "status", tabindex: "-1" }),
      };
      mode.host = el("div", { cls: "mm-root act-mode", "data-i18n-skip": true }, mode.note, mode.actions, mode.message);
      let isLinked = false;

      const num = (value) => Number(value || 0).toLocaleString(mm.isEn() ? "en-US" : "ko-KR");
      /** Rounded down, so a value below the limit never reads as if it reached it. */
      const percent = (share) => `${Math.floor(Number(share || 0) * 1000 + 1e-6) / 10}%`;
/* @include: shared/action-names.js */
/* @include: shared/person-name.js */
      function nameOf(action) {
        if (Object.hasOwn(ACTION_NAMES, action)) return tr(...ACTION_NAMES[action]);
        const name = hPromoTitle(hAction(action)).replace(/^거버넌스 조치 · /, "");
        return mm.isEn() ? window.fdaiV1I18n.translate(name) : name;
      }
      /** A draft names its signal as "signal.drift", or as "signal.drift / log error burst" with what was seen. */
      function signalText(code) {
        const [kind, seen] = String(code || "").split(" / ");
        const names = [kind, seen && `signal.anomaly.${seen.trim().replace(/ /g, "_")}`].map((id) => fdaiSignalName(id)).filter(Boolean).map((name) => tr(...name));
        return [...new Set(names)].join(": ") || String(code || "");
      }
      /** `python-task:check@1.0.0#<hash>` without the parts that only machines need. */
      const pythonTaskName = (reference) => String(reference || "").replace(/^python-task:/, "").replace(/#.*$/, "");
      const para = (text, muted) => el("p", { cls: muted ? "mm-muted" : "", text });

      const who = (rec, field = "actor") => personName(rec, field) || tr("알 수 없는 사용자", "an unknown user");
      function changeText(change) {
        if (!change?.changed_at) return "";
        const head = tr(`마지막 변경: ${who(change)}, ${hTimestamp(change.changed_at)}`, `Last changed by ${who(change)}, ${hTimestamp(change.changed_at)}`);
        return change.reason ? `${head}. ${tr("이유", "Reason")}: ${change.reason}` : head;
      }

      function problemText(code) {
        switch (code) {
          case "owner_role_required":
            return tr("소유자(Owner) 역할이 있어야 바꿀 수 있습니다. 소유자에게 요청하세요.", "Only a person with the Owner role can change this. Ask an owner.");
          case "insufficient_operator_role":
          case "access_role_required":
            return tr("이 작업을 할 권한이 없습니다. 관리자에게 역할을 요청하세요.", "You are not allowed to do this. Ask an administrator for a role.");
          case "operator_authentication_required":
          case "authentication_required":
            return tr("로그인한 사람을 확인할 수 없어 바꾸지 않았습니다. 다시 로그인하세요.", "Nothing was changed because your sign-in could not be confirmed. Sign in again.");
          case "operator_authenticator_unconfigured":
            return tr("이 콘솔에 로그인이 설정되어 있지 않아 바꿀 수 없습니다.", "This console has no sign-in set up, so nothing can be changed here.");
          case "not_enough_shadow_evidence":
            return tr("사람이 검토한 제안이나 관찰 기간이 아직 부족해 켤 수 없습니다.", "There are not enough reviewed proposals or days of observation to turn this on.");
          case "no_executor_for_action":
            return tr("이 버전에는 이 조치를 실행하는 기능이 없어 켤 수 없습니다.", "This version cannot perform this action, so it cannot be turned on.");
          case "unknown_action_type":
            return tr("더 이상 없는 조치입니다. 목록을 새로 고치세요.", "This action no longer exists. Refresh the list.");
          case "unknown_draft":
            return tr("더 이상 없는 초안입니다.", "This draft no longer exists.");
          case "rule_not_in_use":
            return tr("이미 꺼졌거나 그사이 바뀐 규칙입니다. 목록을 새로 고치세요.", "This rule is already off, or it changed in the meantime. Refresh the list.");
          case "draft_already_decided":
            return tr("다른 사람이 이미 결정한 초안입니다.", "Someone else has already decided on this draft.");
          case "task_version_exists":
            return tr("이 버전은 다른 내용으로 이미 저장되어 있습니다. 새 버전을 입력하세요.", "This version is already stored with other content. Enter a new version.");
          case "unknown_task":
            return tr("저장된 작업이 아닙니다. 목록에서 다시 고르세요.", "This task is not stored. Choose one from the list again.");
          case "unknown_machine":
            return tr("자원 목록에 이 가상 머신이 없습니다. 삭제되었거나 ID가 다를 수 있습니다.", "The inventory has no such virtual machine. It may be deleted, or the ID may be wrong.");
          case "unknown_schedule":
            return tr("더 이상 없는 예약입니다. 목록을 새로 고치세요.", "This schedule no longer exists. Refresh the list.");
          case "schedule_id_in_use":
            return tr("다른 기능이 이 예약 이름을 쓰고 있습니다. 다른 이름을 입력하세요.", "Another feature uses this schedule name. Enter another name.");
          case "unknown_cost_scope":
            return tr("이 범위의 비용 기록이 더 이상 없습니다. 목록을 새로 고치세요.", "There is no cost record for this scope any more. Refresh the list.");
          case "invalid_request":
            return tr("입력한 내용을 확인하세요.", "Check what you entered.");
          case "agent_runtime_unavailable":
            return tr("Core의 에이전트가 실행 중이 아닙니다. 잠시 후 다시 시도해 주세요.", "The agents in Core are not running. Try again shortly.");
          default:
            if (/^core_/.test(code)) return mm.unavailableText(code);
            return window.fdaiTrouble();
        }
      }

      /** What happens to an action that this version cannot perform. */
      const OUTLOOKS = {
        planned: () => tr("예정", "Planned"),
        elsewhere: () => tr("다른 화면에서 처리", "Done on another screen"),
        by_hand: () => tr("직접 처리", "Done by a person"),
        not_needed: () => tr("필요 없음", "Not needed"),
      };
      const OUTLOOK_SCREENS = {
        "/governance/rules": () => tr("운영 규칙 열기", "Open the operating rules"),
        "/governance/promotion-gates": () => tr("자동화 적용 심사 열기", "Open the automation review"),
        "/operations/alert-quality": () => tr("경고 품질 열기", "Open the alert quality"),
        "/operations/change-history": () => tr("변경 이력 열기", "Open the change history"),
        "/operations/code-security": () => tr("코드 보안 열기", "Open the code security"),
        "/evidence/reports": () => tr("보고서 열기", "Open the reports"),
        "/evidence/rca": () => tr("원인 분석 열기", "Open the cause analysis"),
        "/settings/iam": () => tr("권한 설정 열기", "Open the access settings"),
        "/settings/integrations": () => tr("연동 설정 열기", "Open the integration settings"),
        "/settings/models": () => tr("AI 모델 설정 열기", "Open the AI model settings"),
      };
      const outlookText = (outlook) => (outlook ? tr(outlook.ko, outlook.en) : "");
      const outlookLink = ({ outlook }) => {
        const label = OUTLOOK_SCREENS[outlook?.screen];
        return label && outlook.screen !== "/governance/promotion-gates" ? [{ panel: outlook.screen.split("/").pop(), label: label(), href: outlook.screen }] : [];
      };
      const STATES = {
        on: (row) => (row?.action?.overridden ? ["human", tr("실제 변경(미리 켬)", "Real changes (turned on early)")] : ["live", tr("실제 변경", "Real changes")]),
        ready: () => ["human", tr("켤 수 있음", "Ready to turn on")],
        watch: (row) => (row?.action?.returned ? ["human", tr("관찰만(자동으로 되돌림)", "Observe only (returned)")] : ["neutral", tr("관찰만", "Observe only")]),
        unsupported: (row) => ["neutral", OUTLOOKS[row?.outlook?.plan]?.() || tr("관찰만", "Observe only")],
        unknown: () => ["neutral", tr("확인 못 함", "Not known")],
      };
      function missingText(action) {
        const texts = {
          executor: tr("이 버전에서는 실행할 수 없음", "This version cannot perform it"),
          samples: tr(`제안 검토 ${num(action.min_shadow_samples - action.decided)}건 더 필요`, `${num(action.min_shadow_samples - action.decided)} more reviewed proposals needed`),
          accuracy: tr(`동의 비율 ${percent(action.min_accuracy)} 이상 필요`, `At least ${percent(action.min_accuracy)} agreement needed`),
          days: tr(`관찰 ${num(action.min_shadow_days - (action.shadow_days || 0))}일 더 필요`, `${num(action.min_shadow_days - (action.shadow_days || 0))} more days of observation needed`),
        };
        return govActionMissing(action).map((key) => texts[key]).join(", ");
      }
      /** What people have reviewed so far, next to what is needed. */
      function evidenceText(action, seen = action) {
        const agreed = seen.decided ? tr(`동의 비율 ${percent(seen.accuracy)}(최소 ${percent(action.min_accuracy)})`, `${percent(seen.accuracy)} agreement (at least ${percent(action.min_accuracy)})`) : "";
        return [
          tr(`검토한 제안 ${num(seen.decided)}건(최소 ${num(action.min_shadow_samples)}건)`, `${num(seen.decided)} proposals reviewed (at least ${num(action.min_shadow_samples)})`),
          agreed,
          tr(`관찰 ${num(seen.shadow_days)}일(최소 ${num(action.min_shadow_days)}일)`, `${num(seen.shadow_days)} days observed (at least ${num(action.min_shadow_days)})`),
        ].filter(Boolean).join(", ");
      }
      const RETURN_CAUSES = {
        got_worse: () => tr("변경한 뒤 리소스 상태가 나빠졌습니다.", "The resource got worse after the change."),
        no_effect: () => tr("변경한 결과가 리소스에서 확인되지 않았습니다.", "The result of the change was not seen on the resource."),
        failed: () => tr("변경이 실패했습니다.", "The change failed."),
        not_undone: () => tr("변경을 이전 상태로 되돌리지 못했습니다.", "The change could not be undone."),
      };
      const causeText = (cause) => RETURN_CAUSES[cause]?.() || "";
      /** The change after which FDAI returned an action to observe only, or "". */
      function returnedText({ returned }) {
        if (!returned) return "";
        const resource = String(returned.resource_ref || "").split("/").pop();
        return [causeText(returned.cause), resource ? tr(`대상: ${resource}`, `Resource: ${resource}`) : ""].filter(Boolean).join(" ");
      }
      /** What the owner must know before this action changes resources again. */
      function warnings(action) {
        const refused = action.decided - action.agreed;
        const often = action.decided >= action.min_shadow_samples && action.accuracy < action.min_accuracy;
        return [
          action.returned ? tr(`이 조치의 변경이 잘못되어 ${window.fdaiTime.short(action.changed_at)}에 FDAI가 관찰 전용으로 되돌렸습니다. ${returnedText(action)}`, `A change of this action went wrong, so FDAI returned it to observe only at ${window.fdaiTime.short(action.changed_at)}. ${returnedText(action)}`) : "",
          often ? tr(`사람들이 이 조치의 제안에 기준보다 자주 동의하지 않았습니다. 검토한 ${num(action.decided)}건 중 ${num(refused)}건을 거절했습니다.`, `People refused the proposals of this action more often than the limit allows: ${num(refused)} of ${num(action.decided)}.`) : "",
        ].filter(Boolean);
      }
      /** Why a real change cannot run now even when this action is turned on. */
      function heldText() {
        if (controls?.kill_switch.stopped) return tr("지금은 모든 변경이 중지되어 있어 실제로 바뀌지 않습니다.", "All changes are stopped now, so nothing is changed.");
        if (controls && !controls.executor_connected) return tr("이 설치에는 변경을 실행하는 서비스가 연결되어 있지 않아, 승인해도 실제로 바뀌지 않습니다.", "The service that makes changes is not connected in this installation, so approved changes cannot run.");
        return "";
      }

      /* ---- Requests ---- */
      async function request(path, body) {
        // The shell reuses a GET answer for a few seconds, which would hide a change just made.
        const how = body ? { method: "POST", body: JSON.stringify(body) } : { cache: "reload" };
        const headers = { Accept: "application/json", ...(body ? { "Content-Type": "application/json" } : {}) };
        const res = await fetch(API + path, { credentials: "same-origin", headers, ...how }).catch(() => null);
        const data = await res?.json().catch(() => null);
        if (!res?.ok || !data) throw new Error(String(data?.error || (res ? `http_${res.status}` : "no_answer")));
        return data;
      }
      function load(again) {
        if (activeGovernancePanelId() !== PANEL) return Promise.resolve();
        if (loading && !again) return loading;
        const mine = request("").then((data) => [data, ""], (err) => [null, err.message]).then(([data, code]) => {
          if (loading !== mine) return;
          loading = null;
          controls = data;
          problem = code;
          render();
        });
        loading = mine;
        return mine;
      }
      const loadAll = (again) => Promise.all([load(again), ...parts.map((part) => part.load(again))]);
      /** Shows the state after a change, and its entry in the history. */
      function reload() {
        const shown = loadAll(true);
        // The agents write the record a moment after the change, and the shell would reuse an
        // answer read before that. So the history is read once, a little later.
        setTimeout(() => {
          if (activeGovernancePanelId() === PANEL) probeGovernanceApi(PANEL, true, { fromPulse: true });
        }, 2000);
        return shown;
      }

      /* ---- The form that every change uses ---- */
      let openForm = null;
      /** Puts back what the open form replaced. */
      function closeForm() {
        if (!openForm) return;
        const { host, before, locked } = openForm;
        openForm = null;
        host.replaceChildren(...before);
        if (locked) locked.disabled = false;
      }
      /** Draws a part again. An open form stays, and a button that had the focus keeps it. */
      function put(host, ...nodes) {
        if (host.querySelector(FORM)) return;
        const focused = host.contains(document.activeElement) ? document.activeElement.id : "";
        host.replaceChildren(...nodes.filter(Boolean));
        if (focused) $(focused)?.focus({ preventScroll: true });
      }
      /**
       * Says what will happen, offers a field for the reason, and sends only when the person confirms here.
       * `back` names the element that gets the focus again after the form; `locked` is a control
       * that must not change while the form is open. `fields` are more inputs above the reason, as
       * `{label, hint, node, check, hidden}`, where `check` returns what is wrong with the value.
       * `body` may be a function that reads them, and `forget` runs when they are no longer needed.
       */
      function ask(host, { lines, confirm, danger, path, body, message, done, back, locked, fields = [], length = [0, 1000], forget }) {
        closeForm();
        message.textContent = "";
        const id = `actForm${(formCount += 1)}`;
        const error = el("p", { cls: "act-error", role: "alert", id: `${id}Error` });
        const [least, most] = length;
        const reason = el("textarea", { cls: "cs-input", id: `${id}Reason`, rows: "2", maxlength: String(most), required: least > 0, "aria-describedby": `${id}Effect ${id}Error` });
        const rows = fields.map((field, index) => {
          const { node, label, hint } = field;
          node.id = `${id}Field${index}`;
          node.setAttribute("aria-describedby", `${node.id}Hint ${node.id}Error`);
          field.error = el("p", { cls: "act-error", role: "alert", id: `${node.id}Error` });
          field.row = el("div", { cls: "mm-stack" }, el("label", { for: node.id, text: label }), node,
            el("p", { cls: "mm-muted", id: `${node.id}Hint` }, hint || ""), field.error);
          field.row.hidden = Boolean(field.hidden);
          return field.row;
        });
        /** Names every mistake and moves to the first one. */
        const isComplete = (text) => {
          const checks = fields.map(({ node, error: place, check, row }) => [node, place, (!row.hidden && check?.(node.value.trim())) || ""]);
          const isLong = [...text].length >= least;
          checks.push([reason, error, isLong ? ""
            : tr(`이유를 ${least}자 이상 입력하세요.`, `Enter a reason with at least ${least} characters.`)]);
          checks.forEach(([node, place, wrong]) => {
            node.setAttribute("aria-invalid", String(Boolean(wrong)));
            place.textContent = wrong;
          });
          const first = checks.find(([, , wrong]) => wrong);
          first?.[0].focus();
          return !first;
        };
        const send = el("button", { type: "submit", cls: `cs-btn ${danger ? "cs-btn-danger-soft" : "cs-btn-accent"}`, "data-action-surface": "none", text: confirm });
        const cancel = el("button", { type: "button", cls: "cs-btn", "data-action-surface": "none", text: tr("취소", "Cancel") });
        const finish = () => {
          closeForm();
          render();
          ($(back) || message).focus({ preventScroll: true });
        };
        const submit = async (ev) => {
          ev.preventDefault();
          const text = reason.value.trim();
          if (send.disabled || !isComplete(text)) return;
          send.disabled = true;
          send.textContent = tr("처리 중", "Working");
          try {
            await request(path, { ...(typeof body === "function" ? body() : body), reason: text });
            forget?.();
            await reload();
            message.textContent = done;
            finish();
          } catch (err) {
            error.textContent = problemText(err.message);
            send.disabled = false;
            send.textContent = confirm;
            // Someone else may have changed it, or the answer was lost after the change.
            loadAll(true);
          }
        };
        const form = el("form", {
          cls: "act-form", "data-act-form": true, "aria-label": confirm, novalidate: true,
          on: {
            submit,
            keydown: (ev) => {
              if (ev.key !== "Escape") return;
              ev.preventDefault();
              ev.stopPropagation();
              finish();
            },
          },
        },
        el("div", { cls: "mm-stack", id: `${id}Effect` }, lines.map((line) => para(line))),
        rows,
        el("label", { for: `${id}Reason`, text: !least
          ? tr("이유 (선택, 적으면 기록에 남습니다)", "Reason (optional, kept in the record)")
          : tr(`이유 (${least}~${most}자, 기록에 남습니다)`, `Reason (${least} to ${most} characters, kept in the record)`) }),
        reason, error,
        el("div", { cls: "mm-row" }, send, cancel));
        cancel.addEventListener("click", () => {
          forget?.();
          finish();
        });
        openForm = { host, before: [...host.childNodes], locked };
        if (locked) locked.disabled = true;
        host.replaceChildren(form);
        form.scrollIntoView({ block: "nearest" });
        (fields[0]?.node || reason).focus({ preventScroll: true });
      }

      /* ---- Emergency stop and failed events ---- */
      function renderStop() {
        const stop = controls?.kill_switch;
        const badge = !stop ? ["neutral", problem ? tr("확인 못 함", "Not known") : tr("확인 중", "Checking")]
          : stop.stopped ? ["sec", tr("중지됨", "Stopped")] : ["live", tr("변경 허용", "Changes allowed")];
        $("actStopBadge").replaceChildren(mm.badge(...badge));
        const actions = $("actStopActions");
        if (!stop) {
          put(actions);
          put($("actStopState"), !problem ? para(tr("현재 상태를 확인하고 있습니다.", "Checking the current state."))
            : mm.notice(tr("변경이 중지되어 있는지 확인하지 못했습니다", "Could not check whether changes are stopped"), problemText(problem), () => loadAll(true)));
          return;
        }
        const changed = changeText(stop);
        put($("actStopState"),
          para(stop.stopped
            ? tr("모든 변경이 중지되어 있습니다. FDAI는 관찰과 제안만 합니다.", "All changes are stopped. FDAI only observes and proposes.")
            : tr("변경이 허용되어 있습니다. 사람이 승인한 변경만 실행됩니다.", "Changes are allowed. Only changes that a person approved are made.")),
          controls.executor_connected ? null : para(tr("이 설치에는 변경을 실행하는 서비스가 연결되어 있지 않아, 승인한 변경도 실행되지 않습니다.", "The service that makes changes is not connected in this installation, so approved changes cannot run.")),
          changed ? para(changed, true) : null);
        const shared = { path: "/kill-switch", message: $("actStopMessage"), back: "actStopBtn" };
        const form = stop.stopped ? {
          ...shared,
          body: { stopped: false },
          confirm: tr("변경 다시 허용", "Allow changes again"),
          lines: [tr("멈춰 둔 변경을 다시 진행합니다. 승인이 필요한 변경은 지금처럼 승인을 받아야 합니다.", "Held changes continue. A change that needs approval still needs it.")],
          done: tr("변경을 다시 허용했습니다.", "Changes are allowed again."),
        } : {
          ...shared,
          body: { stopped: true },
          danger: true,
          confirm: tr("모든 변경 중지", "Stop all changes"),
          lines: [
            tr("새 변경과 대기 중인 변경을 모두 멈춥니다. 다시 허용할 때까지 아무것도 바꾸지 않습니다.", "New and waiting changes are held. Nothing is changed until you allow changes again."),
            tr("이미 끝난 변경은 되돌리지 않습니다.", "Changes already made are not undone."),
          ],
          done: tr("모든 변경을 중지했습니다.", "All changes are stopped."),
        };
        put(actions, el("button", {
          type: "button", id: "actStopBtn", cls: `cs-btn ${form.danger ? "cs-btn-danger-soft" : "cs-btn-accent"}`,
          "data-action-surface": "none", text: form.confirm, on: { click: () => ask(actions, form) },
        }));
      }

      function renderFailed() {
        const count = controls?.failed_events || 0;
        const message = $("actFailedMessage");
        $("actFailed").hidden = !count && !message.textContent;
        $("actFailedLine").replaceChildren(...(count ? [
          el("span", { text: tr(`처리하지 못한 이벤트가 ${num(count)}건 있습니다.`, count === 1 ? "1 event could not be processed." : `${num(count)} events could not be processed.`) }),
          el("button", { type: "button", cls: "cs-btn", id: "actRedriveBtn", "data-action-surface": "none", text: tr("다시 시도", "Try again"), on: { click: redrive } }),
        ] : []));
      }
      async function redrive(ev) {
        const message = $("actFailedMessage");
        ev.currentTarget.disabled = true;
        try {
          const { redriven } = await request("/redrive", {});
          message.textContent = tr(`이벤트 ${num(redriven)}건을 다시 처리합니다.`, redriven === 1 ? "Processing 1 event again." : `Processing ${num(redriven)} events again.`);
        } catch (err) {
          message.textContent = problemText(err.message);
        }
        await load(true);
        message.focus({ preventScroll: true });
      }

      /* ---- Drafted rules ---- */
      function actionOptions() {
        const group = (label, executable) => {
          const members = controls.actions.filter((a) => a.executable === executable)
            .map((a) => [nameOf(a.action_type), a.action_type]).sort(([a], [b]) => a.localeCompare(b));
          return members.length ? el("optgroup", { label }, members.map(([text, value]) => el("option", { value, text }))) : null;
        };
        return [
          el("option", { value: "", text: tr("조치 선택", "Choose an action") }),
          group(tr("실행할 수 있는 조치", "Actions this version can perform"), true),
          group(tr("제안만 할 수 있는 조치", "Actions it can only propose"), false),
        ];
      }
      function draftRow(draft, index, { length }) {
        const alone = length === 1;
        const id = `actDraft${index}`;
        const actions = el("div");
        const select = el("select", { cls: "cs-select", id: `${id}Action` }, actionOptions());
        const message = $("actDraftsMessage");
        const needsAction = () => {
          message.textContent = tr("사용할 조치를 먼저 고르세요.", "Choose the action to use first.");
          select.focus();
        };
        const decide = (decision, form) => () => {
          if (decision === "use" && !select.value) {
            needsAction();
            return;
          }
          const body = { candidate_id: draft.candidate_id, decision, ...(decision === "use" ? { action_type: select.value } : {}) };
          ask(actions, { ...form(nameOf(select.value)), path: "/rule-draft", body, message, back: "", locked: select });
        };
        const compared = el("div", { cls: "mm-stack", role: "status" });
        const compare = async (ev) => {
          const action_type = select.value;
          if (!action_type) return needsAction();
          const button = ev.currentTarget;
          button.disabled = true;
          const shown = await request("/what-if", { rule_id: draft.rule_id, action_type })
            .then(whatIfNodes, (err) => [el("p", { cls: "act-error", text: problemText(err.message) })]);
          button.disabled = false;
          // An answer for an action that is no longer chosen would mislead.
          if (select.value === action_type) compared.replaceChildren(...shown);
        };
        select.addEventListener("change", () => compared.replaceChildren());
        const button = (cls, text, click) => el("button", { type: "button", cls: `cs-btn ${cls}`, "data-action-surface": "none", text, on: { click } });
        actions.append(el("div", { cls: "mm-row" },
          button("cs-btn-accent", tr("이 조치 사용", "Use this action"), decide("use", (name) => ({
            confirm: tr("이 조치 사용", "Use this action"),
            lines: [tr(`이 신호가 다시 나타나면 '${name}' 조치를 제안합니다. 실제로 바꿀지는 그 조치의 설정과 승인에 따릅니다.`, `When this signal appears again, FDAI proposes "${name}". Whether it changes anything depends on that action's setting and on approval.`)],
            done: tr("초안을 규칙으로 사용합니다.", "The draft is now used as a rule."),
          }))),
          button("", tr("무엇이 달라지는지 보기", "See what would change"), compare),
          button("", tr("버리기", "Discard"), decide("discard", () => ({
            confirm: tr("초안 버리기", "Discard the draft"),
            lines: [tr("이 초안을 사용하지 않습니다. 지금 쓰는 규칙은 바뀌지 않습니다.", "This draft is not used. Rules in use do not change.")],
            done: tr("초안을 버렸습니다.", "The draft was discarded."),
          })))));
        // What was seen is the name of the signal itself when the draft is about a log and not about a resource.
        const seen = /^observability\./.test(draft.resource_type || "") ? fdaiSignalName(`signal.anomaly.${draft.resource_type.split(".").pop().replace(/-/g, "_")}`) : null;
        const [name, more] = [signalText(draft.rule_id), seen ? tr(...seen) : ""];
        // Several drafts stay short until one is opened. A single one is ready to decide.
        const box = el("details", { cls: "act-draft" },
          el("summary", {},
            el("span", { cls: "mm-stack" },
              el("strong", { text: !more || more === name ? name : fdaiSignalName("signal.")[0] === name || fdaiSignalName("signal.")[1] === name ? more : `${name}: ${more}`, title: draft.rule_id }),
              el("span", { cls: "mm-muted", text: [
                !seen && draft.resource_type ? hResourceType(draft.resource_type) : "",
                tr(`심각도 ${hSeverity(draft.severity)}`, `Severity: ${draft.severity}`),
                tr(`사례 ${num(draft.evidence)}건`, `Cases: ${num(draft.evidence)}`),
                window.fdaiTime.short(draft.created_at)].filter(Boolean).join(" · ") }))),
          el("div", { cls: "act-draft-body" },
            el("div", { cls: "mm-stack act-pick" }, el("label", { for: select.id, text: tr("적용할 조치", "Action to apply") }), select),
            actions, compared));
        box.open = alone;
        return el("li", {}, box);
      }
      /** The latest judgments of the signal, counted as they are now and with the chosen action. */
      function whatIfNodes({ now, then }) {
        if (!now || !then) throw new Error("core_invalid_response");
        if (!now.verdicts) return [para(tr("이 신호를 판단한 기록이 없어 비교할 내용이 없습니다.", "This signal has not been judged yet, so there is nothing to compare."))];
        const row = (label, key) => el("tr", {}, el("th", { scope: "row", text: label }),
          el("td", { text: num(now[key]) }), el("td", {}, now[key] === then[key] ? num(then[key]) : el("strong", { text: num(then[key]) })));
        return [
          el("table", { cls: "act-compare" },
            el("caption", { text: tr(`이 신호의 최근 판단 ${num(now.verdicts)}건을 이 조치로 다시 계산했습니다. 계산만 하며 아무것도 바꾸지 않습니다.`, `The latest ${num(now.verdicts)} judgments of this signal, calculated again with this action. This only calculates and changes nothing.`) }),
            el("thead", {}, el("tr", {}, el("td"), el("th", { scope: "col", text: tr("지금", "Now") }), el("th", { scope: "col", text: tr("이 조치를 쓰면", "With this action") }))),
            el("tbody", {},
              row(tr("제안하지 않음", "Nothing is proposed"), "not_proposed"),
              row(tr("사람에게 승인을 요청함", "A person is asked to approve"), "with_a_person"),
              row(tr("규칙상 승인이 필요 없음", "The rules need no approval"), "without_a_person"))),
          ["not_proposed", "with_a_person", "without_a_person"].every((key) => now[key] === then[key])
            ? para(tr("이 조치를 써도 지금까지의 판단은 달라지지 않습니다.", "With this action, the judgments so far stay the same.")) : null,
          then.without_a_person ? para(tr("규칙상 승인이 필요 없어도, 실제 변경은 한 건마다 사람이 승인해야 실행됩니다.", "Even when the rules need no approval, a person must approve every real change."), true) : null,
        ].filter(Boolean);
      }
      function renderDrafts() {
        const drafts = controls?.drafts || [];
        $("actDrafts").hidden = !drafts.length && !$("actDraftsMessage").textContent;
        // Drawn only when something changed, so a refresh does not clear an action just chosen.
        const list = $("actDraftList");
        const drawn = JSON.stringify([mm.isEn(), drafts, (controls?.actions || []).map((a) => [a.action_type, a.executable])]);
        if (drawn === draftsDrawn || list.querySelector(FORM)) return;
        draftsDrawn = drawn;
        put(list, ...drafts.map(draftRow));
      }

      /* ---- Rules that the agents learned ---- */
      const EFFECTS = {
        stop_proposing: (name) => tr(`'${name}' 조치를 더 이상 제안하지 않습니다. 사람들이 계속 거절했기 때문입니다.`, `"${name}" is no longer proposed, because people kept refusing it.`),
        require_approval: (name) => tr(`'${name}' 조치는 항상 사람이 결정합니다. 실패가 잦았기 때문입니다.`, `A person always decides about "${name}", because it often failed.`),
        allow_auto: (name) => tr(`관찰 단계에서는 '${name}' 조치를 사람에게 묻지 않습니다. 실제 변경은 지금처럼 한 건마다 승인이 필요합니다.`, `While FDAI only observes, nobody is asked about "${name}". Every real change still needs approval.`),
        propose_action: (name) => tr(`이 신호가 나타나면 '${name}' 조치를 제안합니다.`, `When this signal appears, FDAI proposes "${name}".`),
      };
      function learnedRow(rule) {
        const actions = el("div");
        const effect = Object.hasOwn(EFFECTS, rule.effect) ? EFFECTS[rule.effect](nameOf(rule.action_type)) : rule.effect;
        put(actions, el("button", {
          type: "button", cls: "cs-btn", "data-action-surface": "none", text: tr("이 규칙 끄기", "Turn this rule off"),
          on: { click: () => ask(actions, {
            path: "/rule-withdraw", body: { id: rule.id }, message: $("actLearnedMessage"), back: "",
            confirm: tr("이 규칙 끄기", "Turn this rule off"),
            lines: [tr("배우기 전과 같이 판단합니다. 같은 일이 다시 쌓이면 이 규칙을 다시 제안할 수 있습니다.", "FDAI judges as it did before it learned this. It may propose the rule again when it sees the same pattern again.")],
            done: tr("규칙을 껐습니다.", "The rule is off."),
          }) },
        }));
        return el("li", {},
          el("div", { cls: "mm-stack" },
            el("strong", { cls: "mm-mono", text: rule.rule_id }),
            el("span", { text: effect }),
            el("span", { cls: "mm-muted", text: tr(`켠 시각: ${window.fdaiTime.short(rule.active_since)}`, `In use since ${window.fdaiTime.short(rule.active_since)}`) })),
          actions);
      }
      function renderLearned() {
        const rules = controls?.learned_rules || [];
        $("actLearned").hidden = !rules.length && !$("actLearnedMessage").textContent;
        const list = $("actLearnedList");
        const drawn = JSON.stringify([mm.isEn(), rules]);
        if (drawn === learnedDrawn || list.querySelector(FORM)) return;
        learnedDrawn = drawn;
        put(list, ...rules.map(learnedRow));
      }

      /* ---- Monthly budgets ---- */
      const money = (amount, currency) => new Intl.NumberFormat(mm.isEn() ? "en-US" : "ko-KR", { style: "currency", currency, maximumFractionDigits: Math.abs(amount) < 100 ? 2 : 0 }).format(amount);
      function budgetRow(spend, index) {
        const actions = el("div");
        const { scope, currency, monthly, spent, expected } = spend;
        const over = monthly && spent > monthly;
        const near = monthly && !over && expected > monthly;
        const badge = !monthly ? ["neutral", tr("예산 없음", "No budget")] : over ? ["sec", tr("예산 초과", "Over budget")]
          : near ? ["human", tr("초과 예상", "Likely to exceed")] : ["live", tr("예산 안", "Within budget")];
        const button = `actBudgetBtn${index}`;
        const amount = el("input", { type: "number", cls: "cs-input", min: "0", step: "any", inputmode: "decimal", value: monthly || "" });
        put(actions, el("button", {
          type: "button", id: button, cls: "cs-btn", "data-action-surface": "none",
          text: monthly ? tr("예산 바꾸기", "Change budget") : tr("예산 정하기", "Set budget"),
          on: { click: () => ask(actions, {
            path: "/budget", body: () => ({ scope, currency, monthly: Number(amount.value) }), message: $("actBudgetMessage"), back: button,
            confirm: tr("예산 저장", "Save budget"),
            lines: [tr("이번 달 비용이 예산을 넘었거나 지금 속도로 넘을 것 같으면 한 번씩 알립니다. 비용을 막거나 자원을 끄지는 않습니다.", "You are told once when the cost of this month is over the budget, and once when it will exceed it at this rate. Nothing is blocked or turned off.")],
            fields: [{
              label: tr(`한 달 예산 (${currency})`, `Budget for one month (${currency})`), hint: tr("0을 입력하면 예산을 없앱니다.", "Enter 0 to remove the budget."), node: amount,
              check: (value) => (value !== "" && Number(value) >= 0 && Number(value) <= 1e12 ? "" : tr("0 이상의 금액을 입력하세요.", "Enter an amount of 0 or more.")),
            }],
            done: tr("예산을 저장했습니다.", "The budget is saved."),
          }) },
        }));
        const facts = [
          tr(`${spend.month} 비용 ${money(spent, currency)}`, `${money(spent, currency)} in ${spend.month}`),
          expected ? tr(`월말 예상 ${money(expected, currency)}`, `${money(expected, currency)} expected by the end of the month`) : "",
          monthly ? tr(`예산 ${money(monthly, currency)}`, `Budget ${money(monthly, currency)}`) : "",
        ].filter(Boolean).join(" · ");
        const changed = monthly ? changeText(spend) : "";
        return el("li", {},
          el("div", { cls: "mm-stack" },
            el("div", { cls: "mm-row" }, el("strong", { cls: "mm-mono", text: scope }), mm.badge(...badge)),
            el("span", { text: facts }),
            changed ? el("span", { cls: "mm-muted", text: changed }) : null),
          actions);
      }
      function renderBudgets() {
        const budgets = controls?.budgets || [];
        $("actBudgets").hidden = !budgets.length && !$("actBudgetMessage").textContent;
        const list = $("actBudgetList");
        const drawn = JSON.stringify([mm.isEn(), budgets]);
        if (drawn === budgetsDrawn || list.querySelector(FORM)) return;
        budgetsDrawn = drawn;
        put(list, ...budgets.map(budgetRow));
      }

      /* ---- Service objectives ---- */
      const OBJECTIVE_STATES = {
        kept: ["live", "목표 안", "Within the objective"],
        burns_slowly: ["human", "허용한 오류를 빨리 쓰는 중", "Uses the allowed errors quickly"],
        burns_fast: ["sec", "허용한 오류를 매우 빨리 쓰는 중", "Uses the allowed errors very fast"],
        used_up: ["sec", "허용한 오류를 다 씀", "Allowed errors used up"],
        too_old: ["sec", "백업이 너무 오래됨", "The backup is too old"],
      };
      const share = (value) => `${new Intl.NumberFormat(mm.isEn() ? "en-US" : "ko-KR", { maximumFractionDigits: 3 }).format(Math.floor(value * 1000 + 1e-6) / 1000)}%`;
      const hoursText = (value) => tr(`${num(value)}시간`, `${num(value)} hours`);
      const msText = (value) => (value >= 1000 ? tr(`${num(Math.round(value / 10) / 100)}초`, `${num(Math.round(value / 10) / 100)} s`) : `${num(Math.round(value))} ms`);
      const SLOW_STATES = {
        kept: ["live", "목표 안", "Within the objective"],
        burns_slowly: ["human", "느린 시간이 길어지는 중", "Slow for a while"],
        burns_fast: ["sec", "대부분의 응답이 느림", "Most responses are slow"],
        used_up: ["sec", "목표보다 느림", "Slower than the objective"],
      };
      /** What differs between the objectives: the texts, the limits and the measured facts. */
      function responseTime(service) {
        const { target, average_ms: average, good_percent: good } = service;
        const known = typeof average === "number";
        return {
          states: SLOW_STATES, measured: known, max: "60000", measure: "response_time",
          line: tr("5% 넘게 이 시간보다 느린 상태가 이어지면 하루에 한 번 알립니다. 요청을 막거나 자원을 바꾸지는 않습니다.", "You are told once a day while clearly more than 5% of the measurements are slower than this. No request is blocked and no resource changes."),
          field: {
            label: tr("허용할 가장 느린 응답 시간 (밀리초)", "Slowest acceptable response time (milliseconds)"), hint: tr("예: 1000은 1초입니다. 0을 입력하면 목표를 없앱니다.", "For example 1000 is one second. Enter 0 to remove the objective."),
            check: (value) => (value !== "" && (Number(value) === 0 || (Number(value) >= 10 && Number(value) <= 60000)) ? "" : tr("10에서 60000 사이의 숫자나 0을 입력하세요.", "Enter a number from 10 to 60000, or 0.")),
          },
          facts: [
            known ? tr(`최근 하루 평균 응답 시간 ${msText(average)}`, `Average response time of the last day ${msText(average)}`) : tr("최근 하루 동안 응답 시간 측정값이 없습니다.", "There are no response times of the last day."),
            target ? tr(`목표 ${msText(target)} 이내`, `Objective within ${msText(target)}`) : "",
            target && typeof good === "number" ? tr(`목표 안에 든 비율 ${share(good)}`, `${share(good)} within the objective`) : "",
          ].filter(Boolean),
        };
      }
      const LASTING_STATES = {
        kept: ["live", "목표 안", "Within the objective"],
        too_long: ["sec", "복구가 늦어지는 중", "Recovery takes too long"],
      };
      const spanText = (hours) => (hours < 1 ? tr(`${num(Math.max(1, Math.round(hours * 60)))}분`, `${num(Math.max(1, Math.round(hours * 60)))} minutes`) : hoursText(Math.round(hours * 10) / 10));
      function recoveryTime(service) {
        const { target, open_hours: open, longest_hours: longest, recovered } = service;
        return {
          states: LASTING_STATES, measured: true, max: "720", measure: "recovery_time",
          line: tr("인시던트가 이 시간보다 오래 이어지면 한 번 알립니다. 복구를 대신 시작하지는 않습니다.", "You are told once when an incident lasts longer than this. No recovery is started."),
          field: {
            label: tr("복구까지 허용할 최대 시간", "Hours until the recovery"), hint: tr("예: 4. 30분은 0.5입니다. 0을 입력하면 목표를 없앱니다.", "For example 4, or 0.5 for 30 minutes. Enter 0 to remove the objective."),
            check: (value) => (value !== "" && (Number(value) === 0 || (Number(value) >= 0.25 && Number(value) <= 720)) ? "" : tr("0.25에서 720 사이의 숫자나 0을 입력하세요.", "Enter a number from 0.25 to 720, or 0.")),
          },
          facts: [
            typeof open === "number" ? tr(`인시던트가 ${spanText(open)}째 진행 중`, `An incident has lasted ${spanText(open)}`) : tr("진행 중인 인시던트 없음", "No open incident"),
            recovered > 0 && typeof longest === "number" ? tr(`최근 30일 복구 ${num(recovered)}건, 가장 오래 걸린 시간 ${spanText(longest)}`, `${num(recovered)} recovered in 30 days, the longest took ${spanText(longest)}`) : "",
            target ? tr(`목표 ${spanText(target)} 안에 복구`, `Objective: recovery within ${spanText(target)}`) : "",
          ].filter(Boolean),
        };
      }
      function objectiveRow(service, index) {
        const recovery = service.measure === "recovery_point";
        const speed = service.measure === "response_time" ? responseTime(service) : service.measure === "recovery_time" ? recoveryTime(service) : null;
        const actions = el("div");
        const { resource_ref: resource, target, good_percent: good, left_percent: left, measured_hours: hours } = service;
        const measured = speed ? speed.measured : recovery ? typeof service.age_hours === "number" || service.no_point === true : typeof good === "number";
        const states = speed ? speed.states : OBJECTIVE_STATES;
        const state = !target ? ["neutral", tr("목표 없음", "No objective")] : !measured || !Object.hasOwn(states, service.state)
          ? ["neutral", tr("측정값 없음", "Not measured")] : [states[service.state][0], tr(states[service.state][1], states[service.state][2])];
        const button = `actObjectiveBtn${index}`;
        const goal = el("input", { type: "number", cls: "cs-input", min: "0", max: speed ? speed.max : recovery ? "720" : "99.999", step: "any", inputmode: "decimal", value: target || "" });
        put(actions, el("button", {
          type: "button", id: button, cls: "cs-btn", "data-action-surface": "none",
          text: target ? tr("목표 바꾸기", "Change objective") : tr("목표 정하기", "Set objective"),
          on: { click: () => ask(actions, {
            path: "/objective", body: () => ({ resource_ref: resource, target: Number(goal.value), ...(recovery || speed ? { measure: service.measure } : {}) }), message: $("actObjectiveMessage"), back: button,
            confirm: tr("목표 저장", "Save objective"),
            lines: [speed ? speed.line : recovery ? tr("가장 최근 백업이 이 시간보다 오래되면 한 번 알립니다. 백업을 새로 만들지는 않습니다.", "You are told once when the newest backup is older than this. No backup is made.") : tr("허용한 오류를 너무 빨리 쓰면 하루에 한 번, 다 쓰면 한 번 알립니다. 요청을 막거나 자원을 바꾸지는 않습니다.", "You are told once a day while the allowed errors are used too fast, and once when they are used up. No request is blocked and no resource changes.")],
            fields: [speed ? { ...speed.field, node: goal } : recovery ? {
              label: tr("잃어도 되는 데이터의 최대 시간", "Hours of data that may be lost"), hint: tr("예: 24. 0을 입력하면 목표를 없앱니다.", "For example 24. Enter 0 to remove the objective."), node: goal,
              check: (value) => (value !== "" && (Number(value) === 0 || (Number(value) >= 1 && Number(value) <= 720)) ? "" : tr("1에서 720 사이의 숫자나 0을 입력하세요.", "Enter a number from 1 to 720, or 0.")),
            } : {
              label: tr("정상 응답 비율의 목표 (%)", "Share of good responses (%)"), hint: tr("예: 99.9. 0을 입력하면 목표를 없앱니다.", "For example 99.9. Enter 0 to remove the objective."), node: goal,
              check: (value) => (value !== "" && (Number(value) === 0 || (Number(value) >= 50 && Number(value) <= 99.999)) ? "" : tr("50에서 99.999 사이의 숫자나 0을 입력하세요.", "Enter a number from 50 to 99.999, or 0.")),
            }],
            done: tr("목표를 저장했습니다.", "The objective is saved."),
          }) },
        }));
        const backup = service.no_point ? tr("복구 지점 없음", "No recovery point") : tr(`가장 최근 백업: ${hoursText(Math.floor(service.age_hours))} 전`, `Newest backup: ${hoursText(Math.floor(service.age_hours))} ago`);
        const facts = speed ? speed.facts : recovery ? [
          measured ? backup : tr("최근 백업 정보가 없어 판단할 수 없습니다.", "There is no recent backup information, so nothing can be said."),
          target ? tr(`최대 ${hoursText(target)} 손실 허용`, `Accepts the loss of ${hoursText(target)}`) : "",
        ].filter(Boolean) : [
          measured ? tr(`정상 응답 ${share(good)}`, `${share(good)} good responses`) : tr("최근 측정값이 없어 판단할 수 없습니다.", "There are no recent measurements, so nothing can be said."),
          target ? tr(`목표 ${share(target)}`, `Objective ${share(target)}`) : "",
          target && typeof left === "number" ? (left > 0 ? tr(`허용한 오류의 ${share(left)} 남음`, `${share(left)} of the allowed errors left`) : tr("남은 허용 오류 없음", "No allowed errors left")) : "",
          measured ? tr(`측정한 시간 ${num(hours)}시간`, `Measured for ${num(hours)} hours`) : "",
        ].filter(Boolean);
        const changed = target ? changeText(service) : "";
        return el("li", {},
          el("div", { cls: "mm-stack" },
            el("div", { cls: "mm-row" }, el("strong", { cls: "mm-mono", text: resource.split("/").pop(), title: resource }), mm.badge(...state)),
            el("span", { text: facts.join(" · ") }),
            changed ? el("span", { cls: "mm-muted", text: changed }) : null),
          actions);
      }
      function renderObjectives() {
        const services = controls?.objectives || [];
        $("actObjectives").hidden = !services.length && !$("actObjectiveMessage").textContent;
        const list = $("actObjectiveList");
        const drawn = JSON.stringify([mm.isEn(), services]);
        if (drawn === objectivesDrawn || list.querySelector(FORM)) return;
        objectivesDrawn = drawn;
        put(list, ...services.map(objectiveRow));
      }

      /* ---- Action list ---- */
      /** The stored numbers come from the same records and limits that Core decides by. */
      function storedAction(row) {
        if (!["enforce", "shadow"].includes(row.current_mode)) return null;
        return {
          action_type: row.action_type_name, description: "", mode: row.current_mode, executable: row.executable === true, ready: row.ready === true, overridden: row.overridden === true, at_change: row.at_change || null, returned: row.returned || null,
          decided: Number(row.sample_count) || 0, agreed: Number(row.agreed_count) || 0, accuracy: Number(row.accuracy) || 0, shadow_days: row.shadow_days ?? null,
          min_shadow_samples: Number(row.min_shadow_samples) || 0, min_accuracy: Number(row.min_accuracy) || 0, min_shadow_days: Number(row.min_shadow_days) || 0,
        };
      }
      /** Every action that Core or the stored list names. Without Core, the stored state is shown, but nothing can be changed. */
      function actionRows() {
        const live = new Map((controls?.actions || []).map((action) => [action.action_type, action]));
        const stored = new Map((gates?.rows || []).filter((row) => row.action_type_name).map((row) => [String(row.action_type_name), row]));
        return [...new Set([...live.keys(), ...stored.keys()])].map((id) => {
          const action = live.get(id) || (controls ? null : storedAction(stored.get(id)));
          return { id, action, name: nameOf(id), state: govActionState(action), outlook: stored.get(id)?.outlook || null };
        }).sort((a, b) => STATE_ORDER.indexOf(a.state) - STATE_ORDER.indexOf(b.state)
          || (b.action?.decided || 0) - (a.action?.decided || 0) || a.name.localeCompare(b.name));
      }
      const isIn = (row, key) => key === "all" || row.state === key || (key === "watch" && row.state === "unsupported" && !row.outlook);
      function shownRows(rows) {
        const query = $("govPromoSearch").value.trim().toLowerCase();
        return rows.filter((row) => isIn(row, filter) && `${row.name} ${row.id} ${row.action?.description || ""}`.toLowerCase().includes(query));
      }

      function rowNode({ id, action, name, state, outlook }) {
        const share = action ? Math.min(100, (action.decided / Math.max(1, action.min_shadow_samples)) * 100) : 0;
        const fill = el("span", { cls: "gc-prog-fill" });
        fill.style.width = `${share.toFixed(1)}%`;
        const missing = action ? govActionMissing(action) : [];
        const note = !action ? "" : action.returned && causeText(action.returned.cause) ? causeText(action.returned.cause) : state === "unsupported" ? outlookText(outlook) || tr("이 버전에서는 실행할 수 없음", "This version cannot perform it")
          : !action.decided ? tr("검토한 제안 없음", "No proposal reviewed yet")
            : missing.includes("accuracy") ? tr(`동의 비율 ${percent(action.accuracy)}, ${percent(action.min_accuracy)} 이상 필요`, `${percent(action.accuracy)} agreement, at least ${percent(action.min_accuracy)} needed`)
              : tr(`동의 비율 ${percent(action.accuracy)}`, `${percent(action.accuracy)} agreement`);
        return el("button", {
          type: "button", cls: "gc-act gc-row", "aria-haspopup": "dialog", "data-action-surface": "none", "data-no-float-open": "true", "data-promo-id": id, "data-promo-state": state,
          on: { click: (ev) => openAction(id, ev.currentTarget) },
        },
        el("img", { src: safeAssetPath(iconForResourceType(id)), width: "16", height: "16", alt: "" }),
        el("span", { cls: "gc-act-name" }, el("strong", { text: name }), note ? el("small", { text: note }) : null),
        action && !outlook ? el("span", { cls: "gc-prog" },
          el("span", { text: tr(`제안 검토 ${num(action.decided)}/${num(action.min_shadow_samples)}건`, `${num(action.decided)} of ${num(action.min_shadow_samples)} proposals reviewed`) }),
          el("span", { cls: "gc-prog-bar" }, fill)) : el("span"),
        mm.badge(...STATES[state]({ outlook, action })));
      }

      function renderRows() {
        const kit = window.FdaiParts;
        if (!kit) return;
        const rows = actionRows();
        const labels = { all: tr("전체", "All"), on: tr("실제 변경", "Real changes"), ready: tr("켤 수 있음", "Ready to turn on"), watch: tr("관찰만", "Observe only"),
          ...(rows.some((row) => row.outlook) ? { unsupported: tr("FDAI가 실행하지 않음", "Not performed by FDAI") } : {}) };
        const known = rows.length > 0 && rows.every((row) => row.action);
        const filters = $("govPromoFilters");
        const focusedFilter = filters.contains(document.activeElement);
        filters.replaceChildren(kit.chips({
          label: tr("조치 상태 필터", "Filter by state"), active: filter, onChange: (key) => setFilter(key, true),
          items: Object.entries(labels).map(([key, label]) => ({ key, label, count: key === "all" ? rows.length || undefined : known ? rows.filter((row) => isIn(row, key)).length : undefined })),
        }));
        if (focusedFilter) filters.querySelector('[aria-pressed="true"]')?.focus({ preventScroll: true });
        put($("govPromoNotice"), !controls && problem && rows.length ? el("div", { cls: "mm-row" },
          el("span", { text: known ? tr("저장된 기록입니다. 관제 서비스에 연결되면 설정을 바꿀 수 있습니다.", "This is what was recorded. Settings can be changed once the monitoring service answers.")
            : tr("현재 설정을 확인하지 못했습니다.", "The current settings are not known.") }),
          el("button", { type: "button", cls: "cs-btn", "data-action-surface": "none", text: tr("다시 시도", "Try again"), on: { click: () => loadAll(true) } })) : null);
        const shown = shownRows(rows);
        const pages = Math.max(1, Math.ceil(shown.length / pageSize));
        page = Math.max(1, Math.min(page, pages));
        const slice = shown.slice((page - 1) * pageSize, page * pageSize);
        const list = $("govPromoList");
        const focused = list.contains(document.activeElement) ? document.activeElement.getAttribute("data-promo-id") : null;
        const waiting = gates === undefined && !controls && !problem;
        const empty = () => (waiting ? kit.loading(5)
          : rows.length ? kit.state("empty", { title: tr("조건에 맞는 조치가 없습니다", "No action matches") })
            : problem || gates === null ? kit.state("unavailable", { title: tr("조치 목록을 불러오지 못했습니다", "The actions could not be read"), text: problem ? problemText(problem) : "", onRetry: () => { loadAll(true); probeGovernanceApi(PANEL, true); } })
              : kit.state("empty", { title: tr("등록된 조치가 없습니다", "No action is registered") }));
        list.replaceChildren(...(slice.length ? slice.map(rowNode) : [empty()]));
        if (focused) list.querySelector(`[data-promo-id="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
        $("govPromoResultMeta").textContent = !rows.length ? "" : shown.length === rows.length ? tr(`${num(rows.length)}건`, num(rows.length)) : tr(`${num(rows.length)}건 중 ${num(shown.length)}건`, `${num(shown.length)} of ${num(rows.length)}`);
        window.fdaiRenderTablePager?.($("govPromoPager"), {
          total: shown.length, page, pageSize, pageSizes: [10, 25, 50, 100], itemUnit: tr("건", ""), hideWhenSinglePage: true,
          ariaLabel: tr("조치 목록 페이지 이동", "Action list pages"),
          scrollTarget: () => list,
          onPageChange: (next) => { page = next; renderRows(); },
          onPageSizeChange: (next) => { pageSize = next; page = 1; renderRows(); },
        });
      }

      /* ---- One action, in the drawer ---- */
      const drawer = () => window.FdaiParts?.drawer;
      const isDetailOpen = () => Boolean(mode.id && mode.host.isConnected && drawer()?.isOpen());
      const drawerLinks = (...items) => items.filter((link) => !window.fdaiIsPanelDisabled?.(link.panel)).map(({ label, href }) => ({ label, href }));
      /** Opens the details of an action. False while the actions are not known yet. */
      function openAction(id, trigger) {
        const row = actionRows().find((item) => item.id === id);
        if (!row) return false;
        if (id !== mode.id) {
          if (openForm?.host === mode.actions) closeForm();
          mode.message.textContent = "";
        }
        mode.id = id;
        return drawDetail(row, trigger);
      }
      function drawDetail({ id, action, name, state, outlook }, trigger) {
        const summary = {
          on: action?.overridden
            ? tr("사람이 승인하면 실제로 바꾸는 조치입니다. 필요한 조건이 차기 전에 소유자가 미리 켰습니다.", "This action makes real changes once a person approves them. An owner turned it on before the conditions were met.")
            : tr("사람이 승인하면 실제로 바꾸는 조치입니다.", "This action makes real changes once a person approves them."),
          ready: action?.returned ? tr("실제 변경이 잘못되어 FDAI가 관찰 전용으로 되돌렸습니다. 필요한 조건은 채워져 있어 소유자가 다시 켤 수 있습니다.", "A real change went wrong, so FDAI returned it to observe only. It meets the conditions, so an owner can turn it on again.") : tr("지금은 관찰만 합니다. 필요한 조건을 모두 채워 실제 변경을 켤 수 있습니다.", "It only observes now. It meets the conditions, so real changes can be turned on."),
          watch: action?.returned ? tr("실제 변경이 잘못되어 FDAI가 관찰 전용으로 되돌렸습니다. 지금은 제안만 남깁니다.", "A real change went wrong, so FDAI returned it to observe only. Now it only records proposals.") : tr("지금은 관찰만 하고, 무엇을 바꿀지 제안만 남깁니다.", "It only observes now and records what it would change."),
          unsupported: outlookText(outlook) || tr("지금은 관찰만 합니다. 이 버전에는 이 조치를 실행하는 기능이 없습니다.", "It only observes. This version cannot perform this action."),
          unknown: problem ? tr("현재 설정을 확인하지 못했습니다.", "Its current setting is not known.") : tr("현재 설정을 확인하고 있습니다.", "Checking its current setting."),
        };
        renderMode(action, state);
        const changes = (gates?.audit_history || []).filter((entry) => entry.target === id);
        mode.drawn = detailSignature({ id, action, state, outlook });
        const [tone, text] = [...STATES[state]({ outlook, action })];
        // Nothing can be turned on for an action that this version cannot perform.
        const plain = Boolean(outlook) && state === "unsupported";
        mode.host.hidden = plain;
        const none = gates ? tr("이 조치의 설정을 바꾼 기록이 없습니다.", "The setting of this action was never changed.") : tr("기록을 불러오지 못했습니다.", "The history is not available.");
        return drawer().open({
          id,
          title: name,
          badge: { text, tone },
          summary: [summary[state]],
          facts: action ? [...(plain ? [] : [
            [tr("사람이 검토한 제안", "Proposals reviewed by a person"), tr(`${num(action.decided)}건 / 최소 ${num(action.min_shadow_samples)}건`, `${num(action.decided)} of at least ${num(action.min_shadow_samples)}`)],
            [tr("사람이 동의한 비율", "Agreement by people"), action.decided
              ? tr(`${percent(action.accuracy)} / 최소 ${percent(action.min_accuracy)}`, `${percent(action.accuracy)} of at least ${percent(action.min_accuracy)}`)
              : tr(`아직 없음 / 최소 ${percent(action.min_accuracy)}`, `None yet, at least ${percent(action.min_accuracy)}`)],
            [tr("첫 검토 후 지난 기간", "Time since the first review"), action.shadow_days == null
              ? tr(`아직 없음 / 최소 ${num(action.min_shadow_days)}일`, `None yet, at least ${num(action.min_shadow_days)} days`)
              : tr(`${num(action.shadow_days)}일 / 최소 ${num(action.min_shadow_days)}일`, `${num(action.shadow_days)} of at least ${num(action.min_shadow_days)} days`)],
            ]),
            [tr("이 버전에서 실행", "Can this version perform it"), action.executable ? tr("가능", "Yes") : tr("불가", "No")],
            ...(action.overridden && action.at_change ? [[tr("미리 켤 때의 기록", "Record when it was turned on early"), evidenceText(action, action.at_change)]] : []),
            ...(action.returned ? [
              [tr("되돌린 까닭", "Why it was returned"), returnedText(action)],
              [tr("되돌린 시각", "Returned at"), hTimestamp(action.changed_at)],
            ] : action.changed_at ? [
              [tr("마지막 변경", "Last change"), `${who(action, "changed_by")}, ${hTimestamp(action.changed_at)}`],
              [tr("변경 이유", "Reason"), action.reason, tr("이유를 남기지 않았습니다", "No reason was given")],
            ] : []),
          ] : [],
          sections: [
            plain ? null : { title: tr("실제 변경", "Real changes"), node: mode.host },
            { title: tr("바뀐 기록", "Changes"), text: plain && !changes.length ? none : "", list: changes.map(historyItem), node: plain ? mode.host : null, empty: none },
          ],
          next: {
            text: action?.returned ? tr("운영 이력에서 잘못된 변경을 확인하고 원인을 고친 뒤 다시 켤지 정하세요.", "Look at the change that went wrong in the audit log, fix the cause, and then decide whether to turn it on again.")
              : state === "ready" ? tr("제안이 맞았는지 확인한 뒤 실제 변경을 켤지 정하세요.", "Check that the proposals were right, then decide whether to turn on real changes.")
              : state === "watch" ? tr("승인 요청에서 이 조치의 제안을 검토하면 켤 수 있는 조건이 채워집니다.", "Reviewing its proposals among the approval requests fills the conditions.")
                : outlook?.plan === "by_hand" ? tr("필요하면 담당자가 직접 처리하세요.", "A person does this when it is needed.")
                  : outlookLink({ outlook }).length ? tr("아래 화면에서 처리하세요.", "Do it on the screen below.") : tr("할 일은 없습니다.", "Nothing needs to be done."),
            links: drawerLinks(...(outlook ? outlookLink({ outlook }) : [
              ...(action?.returned ? [{ panel: "audit", label: tr("운영 이력 열기", "Open the audit log"), href: "/evidence/audit" }] : []),
              { panel: "hil-queue", label: tr("승인 요청 열기", "Open the approval requests"), href: "/operations/hil-queue" },
              { panel: "workflow-builder", label: tr("자동화 편집기 열기", "Open the automation editor"), href: "/governance/workflow-builder" }])),
          },
          refs: [[tr("조치 코드", "Action code"), id], [tr("원본 설명", "Original description"), action?.description || ""]],
          context: { source_domain: "governance", source_panel: PANEL, entity_kind: "capability", entity_id: id },
        }, trigger);
      }
      const detailSignature = ({ id, action, state, outlook }) => JSON.stringify([mm.isEn(), id, action, state, outlook, problem, heldText(), (gates?.audit_history || []).filter((entry) => entry.target === id).length]);
      /** Draws the open drawer again when its action changed. A form that is being filled in stays. */
      function renderDetail() {
        if (!isDetailOpen() || mode.host.querySelector(FORM)) return;
        const row = actionRows().find((item) => item.id === mode.id);
        if (!row || detailSignature(row) === mode.drawn) return;
        const focused = mode.host.contains(document.activeElement) ? document.activeElement.id : "";
        drawDetail(row);
        if (focused) $(focused)?.focus({ preventScroll: true });
      }
      function renderMode(action, state) {
        const host = mode.actions;
        const note = mode.note;
        if (!action || !controls) {
          put(host);
          put(note, problem ? mm.notice(tr("지금은 바꿀 수 없습니다", "This cannot be changed now"), problemText(problem), () => loadAll(true)) : para(tr("현재 상태를 확인하고 있습니다.", "Checking the current state.")));
          return;
        }
        const isOn = state === "on";
        const why = missingText(action) || (state === "ready" || isOn ? "" : tr("조건이 아직 채워지지 않음", "The conditions are not met yet"));
        const held = isOn || state === "ready" ? heldText() : "";
        put(note,
          para(tr("켜도 변경 한 건마다 사람이 승인해야 실행됩니다.", "Even when it is on, a person must approve every single change.")),
          held ? para(held) : null,
          isOn && action.overridden && missingText(action) ? para(tr(`아직 채워지지 않은 조건: ${missingText(action)}`, `Conditions that are still missing: ${missingText(action)}`))
            : isOn && missingText(action) ? para(tr(`지금은 켜는 조건에 맞지 않습니다: ${missingText(action)}`, `It no longer meets the conditions: ${missingText(action)}`)) : null);
        const shared = { path: "/action-mode", message: mode.message, back: "promoModeBtn" };
        const name = nameOf(action.action_type);
        const form = isOn ? {
          ...shared,
          body: { action_type: action.action_type, mode: "shadow" },
          confirm: tr("관찰 전용으로 되돌리기", "Return to observe only"),
          lines: [tr(`'${name}' 조치는 이제 제안만 남기고 아무것도 바꾸지 않습니다. 이미 끝난 변경은 되돌리지 않습니다.`, `"${name}" only records proposals from now on and changes nothing. Changes already made are not undone.`)],
          done: tr("관찰 전용으로 되돌렸습니다.", "It only observes again."),
        } : {
          ...shared,
          body: { action_type: action.action_type, mode: "enforce" },
          confirm: tr("실제 변경 켜기", "Turn on real changes"),
          lines: [...warnings(action), tr(`사람이 승인하면 '${name}' 조치가 실제 Azure 리소스를 바꿉니다. 변경 한 건마다 승인이 필요합니다.`, `Once a person approves, "${name}" changes real Azure resources. Every single change needs approval.`)],
          done: tr("실제 변경을 켰습니다.", "Real changes are on."),
        };
        const locked = !isOn && state !== "ready";
        const early = {
          ...shared,
          back: "promoModeBtn",
          danger: true,
          body: { action_type: action.action_type, mode: "enforce", override: true },
          confirm: tr("조건이 차기 전에 켜기", "Turn on before the conditions are met"),
          lines: [
            ...warnings(action),
            tr(`지금까지의 기록: ${evidenceText(action)}`, `So far: ${evidenceText(action)}`),
            tr(`건너뛰는 조건: ${missingText(action)}`, `Skipped conditions: ${missingText(action)}`),
            tr(`사람이 승인하면 '${name}' 조치가 실제 Azure 리소스를 바꿉니다. 변경마다 받는 승인, 되돌리기 시험과 나머지 안전장치는 그대로입니다.`, `Once a person approves, "${name}" changes real Azure resources. The approval of each change, the tested undo and the other safeguards stay as they are.`),
            tr("누가 언제 켰는지 기록에 남고, 여기에서 언제든 관찰 전용으로 되돌릴 수 있습니다.", "The record keeps who turned it on and when, and you can return it to observe only here at any time."),
          ],
          done: tr("조건이 차기 전에 실제 변경을 켰습니다.", "Real changes were turned on before the conditions were met."),
        };
        const canBeEarly = locked && action.executable;
        put(host,
          el("div", { cls: "mm-row" },
            el("button", {
              type: "button", id: "promoModeBtn", cls: `cs-btn${isOn ? "" : " cs-btn-accent"}`, disabled: locked,
              "aria-describedby": locked ? "promoModeWhy" : null, "data-action-surface": "none",
              text: form.confirm, on: { click: () => ask(host, form) },
            }),
            canBeEarly ? el("button", {
              type: "button", id: "promoEarlyBtn", cls: "cs-btn", "data-action-surface": "none",
              text: early.confirm, on: { click: () => ask(host, early) },
            }) : null),
          locked ? el("p", { cls: "mm-muted act-why", id: "promoModeWhy", text: tr(`아직 켤 수 없습니다: ${why}`, `Cannot be turned on yet: ${why}`) }) : null,
          canBeEarly ? el("p", { cls: "mm-muted", text: tr("소유자는 조건이 차기 전에도 켤 수 있습니다.", "An owner can turn it on before the conditions are met.") }) : null);
      }

      function historyParts(entry) {
        const what = nameOf(entry.action_kind);
        const target = entry.target && entry.target !== entry.action_kind
          ? (entry.action_kind.startsWith("governance.python_") ? pythonTaskName(entry.target) : nameOf(entry.target)) : "";
        return { what, target, time: window.fdaiTime.short(entry.created_at) || entry.time || "" };
      }
      const RETURNED = "governance.action_mode_returned";
      /** FDAI itself returned an action, so no person stands behind that entry. */
      const actorOf = (entry) => (entry.action_kind === RETURNED ? "FDAI" : who(entry));
      const detailOf = (entry) => (entry.action_kind === RETURNED ? causeText(entry.detail) : entry.detail);
      const historyId = (entry) => `change-${entry.created_at}-${entry.action_kind}`;
      function historyItem(entry) {
        const { what, time } = historyParts(entry);
        return { name: what, sub: [actorOf(entry), time, detailOf(entry)].filter(Boolean).join(" · "), onOpen: (node) => openChange(entry, node) };
      }
      function openChange(entry, trigger) {
        const { what, target, time } = historyParts(entry);
        const isAction = target && actionRows().some((row) => row.id === entry.target);
        return drawer().open({
          id: historyId(entry),
          title: what,
          meta: time,
          summary: [entry.action_kind === RETURNED ? tr(`변경이 잘못되어 FDAI가 '${target}' 조치를 관찰 전용으로 되돌렸습니다.`, `A change went wrong, so FDAI returned "${target}" to observe only.`) : target ? tr(`${who(entry)} 님이 '${target}' 설정을 바꿨습니다.`, `${who(entry)} changed "${target}".`) : tr(`${who(entry)} 님이 바꿨습니다.`, `Changed by ${who(entry)}.`)],
          targets: target ? [{ name: target, onOpen: isAction ? (node) => openAction(entry.target, node) : undefined }] : [],
          facts: [
            [entry.action_kind === RETURNED ? tr("바꾼 주체", "Changed by") : tr("바꾼 사람", "Changed by"), actorOf(entry)],
            [tr("바꾼 시각", "Changed at"), time],
            [tr("이유", "Reason"), detailOf(entry), tr("이유를 남기지 않았습니다", "No reason was given")],
          ],
          next: { text: tr("할 일은 없습니다.", "Nothing needs to be done."), links: drawerLinks({ panel: "audit", label: tr("운영 이력 열기", "Open the audit log"), href: "/evidence/audit" }) },
          refs: [[tr("기록 코드", "Record code"), entry.action_kind], [tr("대상 코드", "Target code"), entry.target]],
          context: { source_domain: "governance", source_panel: PANEL, entity_kind: "audit_event", entity_id: historyId(entry) },
        }, trigger);
      }
      function renderHistory() {
        const kit = window.FdaiParts;
        if (!kit) return;
        const host = $("promoAuditHistory");
        const drawn = JSON.stringify([mm.isEn(), gates === undefined ? 0 : gates === null ? 1 : gates.audit_history || []]);
        if (drawn === historyDrawn) return;
        historyDrawn = drawn;
        const rows = (gates?.audit_history || []).map((entry) => {
          const { what, target, time } = historyParts(entry);
          return { title: target || what, sub: [target && what, actorOf(entry), detailOf(entry)].filter(Boolean).join(" · "), end: time, onOpen: (node) => openChange(entry, node) };
        });
        host.replaceChildren(gates === undefined ? kit.loading(3)
          : gates === null ? kit.state("unavailable", { title: tr("바뀐 기록을 불러오지 못했습니다", "The changes could not be read"), onRetry: () => probeGovernanceApi(PANEL, true) })
            : kit.list(rows, { page: 8, empty: tr("아직 바뀐 기록이 없습니다", "Nothing has been changed yet") }));
      }
      function renderLinks() {
        if (!window.FdaiParts) return;
        $("promoLinks").replaceChildren(...drawerLinks(
          { panel: "hil-queue", label: tr("승인 요청", "Approval requests"), href: "/operations/hil-queue" },
          { panel: "workflow-builder", label: tr("자동화 편집기", "Automation editor"), href: "/governance/workflow-builder" }).map((link) => window.FdaiParts.button(link)));
      }

      function render() {
        $("actStopTitle").textContent = tr("긴급 중지", "Emergency stop");
        $("actDraftsTitle").textContent = tr("새 규칙 초안", "Drafted rules");
        $("actDraftsDesc").textContent = tr("같은 신호가 반복됐지만 정해진 조치가 없습니다. 하나씩 열어 조치를 고르거나 버리세요.", "The same signal came back but no action is set for it. Open each one, then choose an action or discard it.");
        $("actLearnedTitle").textContent = tr("학습으로 바뀐 규칙", "Rules changed by learning");
        $("actLearnedDesc").textContent = tr("지난 결정과 결과에서 배워 사람이 켠 규칙입니다. 맞지 않으면 끌 수 있습니다.", "FDAI learned these from earlier decisions and results, and a person turned them on. You can turn off a rule that does not fit.");
        $("actObjectivesTitle").textContent = tr("서비스 목표", "Service objectives");
        $("actObjectivesDesc").textContent = tr("정상 응답 비율의 목표를 정하면, 허용한 오류를 너무 빨리 쓰거나 다 썼을 때 알려 드립니다. 최근 28일을 기준으로 계산합니다. 백업하는 자원에는 잃어도 되는 데이터의 최대 시간을 정할 수 있고, 웹 서비스에는 허용할 가장 느린 응답 시간도 정할 수 있습니다. 인시던트가 있던 자원에는 복구까지 허용할 시간을 정할 수 있습니다.", "Set the share of good responses that a service must reach. You are told when it uses the allowed errors too fast, or used them up. The last 28 days count. For a resource with a backup, set how many hours of data may be lost. For a web service, you can also set the slowest acceptable response time. For a resource with an incident, set how long a recovery may take.");
        $("actBudgetsTitle").textContent = tr("월 예산", "Monthly budgets");
        $("actBudgetsDesc").textContent = tr("예산을 정하면 이번 달 비용이 넘었거나 넘을 것 같을 때 알려 드립니다. 비용을 막거나 자원을 끄지는 않습니다.", "With a budget, you are told when the cost of this month is over it or will exceed it. Nothing is blocked or turned off.");
        $("govPromoTitle").textContent = tr("자동화 조치", "Automatic actions");
        $("govPromoDesc").textContent = tr("모든 조치는 관찰만 하는 상태로 시작합니다. 제안이 충분히 맞는 것을 확인한 뒤 실제 변경을 켜세요.", "Every action starts by only observing. Turn on real changes once its proposals have proven right often enough.");
        $("govPromoSearch").placeholder = tr("조치 이름 검색", "Search the actions");
        $("govPromoSearch").setAttribute("aria-label", tr("조치 이름 검색", "Search the actions"));
        $("govPromoResetBtn").textContent = tr("필터 초기화", "Reset filters");
        $("promoExportJsonlBtn").textContent = tr("목록 내려받기", "Download the list");
        $("promoPrintBtn").textContent = tr("인쇄", "Print");
        const menu = $("promoMore").querySelector("summary");
        menu.setAttribute("aria-label", tr("추가 작업", "More actions"));
        menu.title = tr("내려받기, 인쇄", "Download, print");
        $("actHistoryTitle").textContent = tr("바뀐 기록", "Changes");
        renderStop();
        renderFailed();
        renderDrafts();
        renderLearned();
        renderBudgets();
        renderObjectives();
        renderRows();
        renderDetail();
        renderHistory();
        renderLinks();
        parts.forEach((part) => part.render());
        if (window.FdaiParts && activeGovernancePanelId() === PANEL) {
          if (!isLinked) {
            isLinked = true;
            drawer().onLink(PANEL, openLinked);
          } else drawer().syncLink();
        }
      }
      function clearMessages() {
        ["actStopMessage", "actFailedMessage", "actDraftsMessage", "actLearnedMessage", "actBudgetMessage", "actObjectiveMessage"].forEach((id) => { $(id).textContent = ""; });
        mode.message.textContent = "";
      }

      /** Opens what the address names, and shows its page of the list. */
      function openLinked(id) {
        const change = (gates?.audit_history || []).find((entry) => historyId(entry) === id);
        if (change) return openChange(change);
        const index = shownRows(actionRows()).findIndex((row) => row.id === id);
        if (index >= 0 && Math.floor(index / pageSize) + 1 !== page) {
          page = Math.floor(index / pageSize) + 1;
          renderRows();
        }
        return openAction(id);
      }
      function setFilter(key, push) {
        filter = key;
        page = 1;
        renderRows();
        if (push && !applyingGovernanceUrlState) window.FdaiUrlState?.set({ gate_state: key === "all" ? null : key }, { push: true });
      }

      $("govPromoSearch").addEventListener("input", govDebounce(() => {
        page = 1;
        renderRows();
        if (!applyingGovernanceUrlState && activeGovernancePanelId() === PANEL) window.FdaiUrlState?.set({ q: $("govPromoSearch").value.trim() || null });
      }, 220));
      $("govPromoResetBtn").addEventListener("click", () => {
        $("govPromoSearch").value = "";
        setFilter("all", false);
        window.FdaiUrlState?.set({ q: null, gate_state: null }, { push: true });
      });
      $("promoMore").addEventListener("click", (ev) => { if (ev.target.closest("button")) $("promoMore").open = false; });
      $("promoExportJsonlBtn").addEventListener("click", (ev) => {
        govExportJsonlSafe(actionRows().map(({ id, name, state, action, outlook }) => ({ name, state, plan: outlook?.plan, plan_reason: outlookText(outlook) || undefined, action_type: id, ...action })), "governance-action-controls.jsonl", ev.currentTarget);
      });
      document.addEventListener("DOMContentLoaded", () => { if (activeGovernancePanelId() === PANEL) render(); });
      // Someone else may have stopped or allowed changes while this page was in the background.
      document.addEventListener("visibilitychange", () => {
        if (!document.hidden) loadAll();
      });
      window.addEventListener("fdai:locale-change", () => {
        closeForm();
        clearMessages();
        render();
      });

      return {
        /** Reads the state from Core. Every refresh of the panel calls it, also when the stored list is unchanged. */
        load: () => { loadAll(); },
        setFilter: (key) => setFilter(["on", "ready", "watch", "unsupported"].includes(key) ? key : "all", false),
        search(text) {
          $("govPromoSearch").value = text;
          renderRows();
        },
        render,
        /** The stored list: undefined while it loads, null when it could not be read. */
        hydrate(payload) {
          gates = payload;
          render();
        },
        /** Forgets everything that was read. */
        reset() {
          closeForm();
          clearMessages();
          controls = null;
          gates = undefined;
          loading = null;
          problem = "";
          parts.forEach((part) => part.reset());
          render();
        },
        /** What the cards of other files share with this one. */
        kit: {
          parts, request, put, ask, para, who, num, heldText, problemText, pythonTaskName,
          isShown: () => activeGovernancePanelId() === PANEL,
          state: () => ({ controls, problem }),
        },
      };
    })();
