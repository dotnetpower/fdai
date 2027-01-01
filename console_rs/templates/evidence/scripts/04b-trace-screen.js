// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- EXECUTION TRACE (shared parts and shared drawer) ----------------
       A list of cases with their result on the left. On the right the result of the chosen case in words, what is
       left to do, and the recorded steps in the order of time. A step opens the shared detail drawer. Only the
       step gaps are known: a record keeps when it was written, and only a few keep how long the work took. */
    var TRACE_ROWS = 40;
    var traceAnswer = null;
    var traceCases = [];
    var traceView = { chip: "all", q: "", shown: TRACE_ROWS, open: {} };
    /* Records that say how far the work has come. The server reads the same ones (`TRACE_STATE_SQL`). */
    var TRACE_STATE_KINDS = /^(?:hil\.|agent\.action_run\.(?:planned|awaiting_approval|recommended|superseded)$|agent\.context-index$|control_loop\.(?:t0_evaluate|abstain|compliant)$|risk_gate\.unified$|incident\.(?:open|transition)$)/;

    function evDuration(ms) {
      var n = Math.max(0, Math.round(Number(ms || 0)));
      if (n < 1) return evTx("1ms 미만", "under 1 ms");
      if (n < 1000) return n + (evTx("ms", " ms"));
      if (n < 60000) return String(Math.round(n / 100) / 10) + evTx("초", " s");
      var s = Math.round(n / 1000);
      var m = Math.floor(s / 60);
      if (m < 60) return m + evTx("분", " min") + (s % 60 ? " " + (s % 60) + evTx("초", " s") : "");
      var h = Math.floor(m / 60);
      if (h < 24) return h + evTx("시간", " h") + (m % 60 ? " " + (m % 60) + evTx("분", " min") : "");
      return Math.floor(h / 24) + evTx("일", " d") + (h % 24 ? " " + (h % 24) + evTx("시간", " h") : "");
    }

    /** Date and time without the year, for lists. */
    function evShortTime(iso) {
      var d = parseIsoDateSafe(iso);
      return d ? window.fdaiTime.short(d) : "";
    }

    function evWordsOrKind(kind, kindKo, entry, target, ruleId) {
      var w = evRecordWords({ kind: kind, entry: entry, target: target, ruleId: ruleId, watchOnly: true });
      if (w) return w;
      return { title: evNameOf(kindKo || hzAction(kind || "event"), kind), summary: "", status: "", tone: "neutral", next: "", facts: [] };
    }

    /**
     * How a piece of work ended, or what it waits for, out of its newest telling record.
     * `group` is "wait" when a person has to decide and "fail" when it went wrong. `panel` is where to go next.
     */
    function traceResultOf(kind, entry) {
      var k = String(kind || "").toLowerCase(), e = entry || {};
      var route = String(e.gate_route || e.route || e.decision || "").toLowerCase();
      var is = function (status, tone, text, more) { return Object.assign({ status: status, tone: tone, text: text, next: "", panel: "", group: "" }, more || {}); };
      var fixIt = { next: evTx("문제가 남아 있으면 직접 고쳐야 합니다. 먼저 고치는 방법을 확인하세요.", "If the problem is still there, it has to be fixed by hand. Read how to fix it first."), panel: "rules" };
      var wait = is(evTx("승인 기다림", "Waiting"), "human", evTx("담당자의 승인을 기다리고 있습니다. 승인하기 전에는 리소스를 바꾸지 않습니다.", "A person has to approve it. Nothing is changed before that."), { group: "wait", next: evTx("바뀌는 내용을 확인하고 승인하거나 거절하세요.", "Read what changes, then approve or reject it."), panel: "hil-queue" });
      var late = is(evTx("승인 기한 지남", "Expired"), "sre", evTx("정해진 시간 안에 결정이 없어 조치하지 않고 끝났습니다.", "Nobody decided in time, so it ended without a change."), fixIt);
      var refused = is(evTx("거절됨", "Rejected"), "neutral", evTx("담당자가 거절해 리소스를 바꾸지 않았습니다.", "A person rejected it, so nothing was changed."));
      var blocked = is(evTx("막음", "Blocked"), "sec", evTx("위험이 커서 조치를 막았습니다.", "The change was blocked, because it is too risky."), Object.assign({ group: "fail" }, fixIt));
      if (/^hil\.(?:timeout|expired)/.test(k)) return late;
      if (/^hil\.(?:rejected|denied)/.test(k)) return refused;
      if (k === "hil.approved") return is(evTx("승인됨", "Approved"), "live", evTx("담당자가 승인했습니다. 그 뒤의 기록은 아직 없습니다.", "A person approved it. Nothing was recorded after that yet."));
      if (k === "hil.requested" || k === "hil.request.dispatch_unavailable" || k === "agent.action_run.awaiting_approval") return wait;
      if (k === "agent.context-index") return {
        agreed_in_shadow: is(evTx("승인됨, 실행 안 함", "Approved, not run"), "live", evTx("담당자가 제안에 동의했습니다. 지금은 관찰만 하는 설정이라 FDAI가 리소스를 바꾸지 않았습니다.", "A person agreed with the proposal. FDAI only watches now, so it did not change the resource."), fixIt),
        succeeded: is(evTx("조치 성공", "Change worked"), "live", evTx("조치를 실행했고 결과까지 확인했습니다.", "The change ran and its effect was confirmed.")),
        failed: is(evTx("조치 실패", "Change failed"), "sec", evTx("조치를 실행했지만 실패했습니다.", "The change ran and failed."), { group: "fail", next: evTx("마지막 단계를 열어 실패한 이유를 확인하세요.", "Open the last step to see why it failed."), panel: "last" }),
        unverified: is(evTx("효과 확인 못 함", "Effect unknown"), "sre", evTx("조치를 실행했지만 문제가 사라졌는지 확인하지 못했습니다.", "The change ran, but FDAI could not confirm that the problem is gone."), { group: "fail", next: evTx("리소스의 상태를 직접 확인하세요.", "Check the state of the resource yourself."), panel: "resources" }),
        rolled_back: is(evTx("되돌림", "Undone"), "neutral", evTx("조치를 실행한 뒤 원래 상태로 되돌렸습니다.", "The change ran and was undone.")),
        resolved_without_action: is(evTx("해결됨", "Resolved"), "live", evTx("FDAI가 조치하지 않았고 문제는 사라졌습니다.", "The problem went away without a change by FDAI.")),
        rejected: refused,
        expired: late
      }[e.outcome] || null;
      if (k === "control_loop.compliant") return e.kind === "finding_resolved" ? is(evTx("해결됨", "Resolved"), "live", evTx("문제가 사라진 것을 확인했습니다.", "The problem is gone.")) : is(evTx("문제 없음", "No problem"), "live", evTx("어긋난 규칙을 찾지 못했습니다.", "No broken rule was found."));
      if (k === "control_loop.t0_evaluate" || k === "risk_gate.unified") return {
        hil: wait, deny: blocked,
        compliant: is(evTx("문제 없음", "No problem"), "live", evTx("지금은 기준을 지키고 있습니다.", "The resource meets the rule now.")),
        abstain: is(evTx("조치 안 함", "No change"), "neutral", evTx("문제를 기록했고, FDAI가 스스로 고치지는 않기로 했습니다.", "The problem was recorded, and FDAI decided not to fix it on its own."), fixIt)
      }[route] || null;
      if (k === "control_loop.abstain") return is(evTx("판단 보류", "No decision"), "neutral", evTx("근거가 부족해 판단하지 않았습니다.", "There was not enough evidence to decide."));
      if (k === "agent.action_run.recommended") return is(evTx("권장 조치 있음", "Recommended"), "human", evTx("고칠 방법을 권장 조치로 남겼습니다. FDAI가 바꾼 것은 없습니다.", "A way to fix it was recommended. FDAI changed nothing."), fixIt);
      if (k === "agent.action_run.superseded") return is(evTx("요청 종료", "Closed"), "neutral", evTx("같은 문제의 새 요청이 생겼거나 문제가 사라져 이 요청을 끝냈습니다.", "A newer request replaced this one, or the problem is gone."));
      if (k === "agent.action_run.planned") return is(evTx("계획만 함", "Planned only"), "neutral", evTx("고칠 방법까지 정했습니다. 그 뒤의 기록은 없습니다.", "A way to fix it was chosen. Nothing was recorded after that."));
      if (k === "incident.open") return is(evTx("장애로 등록", "Incident"), "sre", evTx("장애로 등록했고 아직 닫지 않았습니다.", "It was opened as an incident and is not closed."), { next: evTx("장애 화면에서 진행 상태를 확인하세요.", "Follow it on the incidents screen."), panel: "incidents" });
      if (k === "incident.transition" && e.state === "resolved") return is(evTx("장애 해결", "Resolved"), "live", evTx("장애를 닫았습니다.", "The incident was closed."));
      return null;
    }

    /** What the work is about: the problem when a rule found one, otherwise its first record. */
    function traceTitleOf(problemEntry, problemRule, opened) {
      var rule = String(problemRule || "");
      var problem = rule.indexOf("signal.") === 0 ? "" : evRecordProblem((problemEntry || {}).rule_title, rule);
      return problem || opened;
    }

    function traceCaseOf(item) {
      var ref = item.target_resource_ref || "";
      var target = ref ? evRecordTarget(ref, item.target_label_ko) : "";
      var w = evWordsOrKind(item.opened_kind, "", item.opened_entry, target, "");
      var steps = Number(item.span_count) || 0;
      var fromRule = item.opened_kind === "control_loop.t0_evaluate" ? item.opened_entry : null;
      var at = item.ended_at || item.started_at || "";
      return {
        id: String(item.correlation_id || ""),
        title: traceTitleOf(item.problem_entry || fromRule, item.problem_rule, w.title),
        target: target,
        steps: steps,
        result: traceResultOf(item.state_kind || item.opened_kind, item.state_kind ? item.state_entry : item.opened_entry),
        at: at,
        sub: [target, evShortTime(at), evTx(fmtNum(steps) + "단계", fmtNum(steps) + (steps === 1 ? " step" : " steps"))].filter(Boolean).join(" · ")
      };
    }

    function traceStageKey(sp) {
      if (sp.lifecycle_stage) return sp.lifecycle_stage;
      var kd = String(sp.kind || "").toLowerCase();
      if (/verify|effect/.test(kd)) return "verify";
      if (/rollback|remediat|^action\.|^executor\./.test(kd)) return "execute";
      if (/hil|approv|waiting/.test(kd)) return "approval";
      if (/^risk_gate|^policy\.|abstain|compliant|t0_|t1_/.test(kd)) return "policy";
      if (/^audit\.|completed/.test(kd)) return "audit";
      return "observe";
    }

    function traceStepOf(sp, idx, at, prevAt, startAt) {
      var ref = sp.target_resource_ref || "";
      var target = ref ? evRecordTarget(ref, "") : "";
      var ruleId = sp.step_id || "";
      var w = evWordsOrKind(sp.kind, sp.kind_ko, sp.entry, target, ruleId);
      var known = [sp.duration_ms, sp.latency_ms, sp.elapsed_ms, sp.entry && sp.entry.duration_ms].find(function (v) { return v !== null && v !== undefined && Number.isFinite(Number(v)) && Number(v) >= 0; });
      var measured = known !== undefined;
      var gap = measured ? Number(known) : (idx > 0 && at >= prevAt ? at - prevAt : null);
      var mode = evTr(sp.mode_label_ko || "관찰 전용");
      var account = evPersonText(sp, "raw_actor");
      var actor = account ? account : sp.raw_actor && resolvePantheonActorMeta(sp.raw_actor, sp.entry) ? evAgentText(sp.actor_label || sp.raw_actor) : evTr(hzActor(sp.actor || "FDAI 시스템"));
      var status = w.status || evTr(sp.status || "기록 완료");
      return {
        order: idx + 1,
        name: w.title,
        body: w.summary || (sp.summary && !looksLikeMachineKey(sp.summary) && !/[0-9a-f]{8}-[0-9a-f]{4}|[a-z]+_[a-z]+/i.test(sp.summary) ? evTr(sp.summary) : ""),
        status: status,
        tone: w.tone === "auto" ? "neutral" : w.tone,
        words: w,
        actor: actor,
        icon: safeAssetSrc(sp.agent_icon || "/agent-icons/odin.svg"),
        kind: sp.kind || "",
        ref: ref,
        target: target,
        ruleId: ruleId,
        ruleName: evRuleText(ruleId, sp.step_label_ko),
        reason: (sp.entry && sp.entry.reason) || "",
        recordedAt: pickEventTimestamp(sp),
        startedAt: sp.started_at || pickEventTimestamp(sp),
        relMs: Math.max(0, at - startAt),
        offset: at > startAt ? "+" + evDuration(at - startAt) : evTx("시작", "Start"),
        durationMs: gap === null ? null : Math.round(gap),
        durationMeasured: measured,
        latencyLabel: gap === null ? "" : evDuration(gap),
        tier: mode,
        lineageKey: traceStageKey(sp),
        source: sp.source_table === "process_event" ? evTx("업무 흐름 기록", "Workflow log") : evTx("감사 로그", "Audit log"),
        seq: Number(sp.seq || (idx + 1)),
        auditSeq: sp.source_table === "process_event" ? Number(sp.audit_seq || 0) : Number(sp.audit_seq || sp.seq || 0)
      };
    }

    function traceStages(d, steps) {
      var names = {
        observe: evTx("감지", "Detect"), policy: evTx("판정", "Judge"), approval: evTx("승인", "Approve"),
        execute: evTx("실행", "Run"), verify: evTx("결과 확인", "Verify"), audit: evTx("기록", "Record")
      };
      var server = {};
      ((d.data || {}).lifecycle_summary || []).forEach(function (s) { server[s.key] = s; });
      return Object.keys(names).map(function (key) {
        var count = key === "audit" ? steps.length : steps.filter(function (s) { return s.lineageKey === key; }).length;
        var state = String((server[key] || {}).state || "");
        var waiting = key === "approval" && /대기/.test(state);
        var stopped = /차단|거부|거절/.test(state);
        var text = waiting ? evTx("승인 기다리는 중", "Waiting for approval")
          : stopped ? (/거절/.test(state) ? evTx("거절됨", "Rejected") : evTx("막음", "Blocked"))
          : /기한/.test(state) ? evTx("기한 지남", "Expired")
          : /요청 종료/.test(state) ? evTx("요청 종료", "Closed")
          : key === "approval" && /완료/.test(state) ? evTx("승인됨", "Approved")
          : /준비만/.test(state) ? evTx("준비만 함", "Prepared only")
          : count ? evTx(fmtNum(count) + "건", fmtNum(count))
          : key === "approval" ? evTx("필요 없음", "Not needed")
          : key === "execute" ? evTx("실행 안 함", "Not run") : evTx("기록 없음", "No record");
        return { key: key, title: names[key], text: text, count: count, tone: stopped && !/거절/.test(state) ? "sec" : waiting ? "human" : count ? "live" : "neutral" };
      });
    }

    function hydrateTraceFromLive(d, fromPulse) {
      var data = d.data || {};
      var spans = Array.isArray(data.spans) ? data.spans : [];
      var avail = Array.isArray(data.available_correlations) ? data.available_correlations : [];
      var cid = data.correlation_id || (avail[0] && avail[0].correlation_id) || "";
      traceAnswer = d;
      liveHydrationFlags.trace = true;
      livePanelStatus.trace = "measured";
      traceCases = avail.map(traceCaseOf).filter(function (c) { return c.id; });
      TRACES = {};
      lastTraceRenderSig = "";

      if (spans.length) {
        var times = spans.map(function (s, i) {
          if (typeof s.epoch_ms === "number" && s.epoch_ms > 0) return s.epoch_ms;
          var t = parseIsoDateSafe(pickEventTimestamp(s));
          return t ? t.getTime() : i;
        });
        var first = Math.min.apply(null, times);
        var last = Math.max.apply(null, times);
        var steps = spans.map(function (s, i) { return traceStepOf(s, i, times[i], times[i - 1], first); });
        var listed = traceCases.find(function (c) { return c.id === cid; });
        var ref = data.target_resource_ref || (steps.find(function (s) { return s.ref; }) || {}).ref || "";
        var integrity = (d.audit_integrity && d.audit_integrity.status) || "not-measured";
        var judged = spans.filter(function (s) { return s.kind === "control_loop.t0_evaluate" && ((s.entry || {}).rule_title || s.step_id); }).pop();
        var told = spans.filter(function (s) { return TRACE_STATE_KINDS.test(String(s.kind || "").toLowerCase()); }).pop();
        TRACES[cid] = {
          title: judged ? traceTitleOf(judged.entry, judged.step_id, listed ? listed.title : steps[0].name) : listed ? listed.title : steps[0].name,
          result: (told && traceResultOf(told.kind, told.entry)) || (listed && listed.result) || null,
          target: ref ? evRecordTarget(ref, data.target_label_ko) : "",
          targetRef: ref,
          spans: steps,
          spanTotal: typeof data.span_total === "number" ? data.span_total : steps.length,
          totalMs: last - first,
          duration: steps.length > 1 ? evDuration(last - first) : "",
          integrity: integrity,
          stages: traceStages(d, steps)
        };
      }
      traceState.spanIdx = fromPulse && traceState.id === cid ? Math.min(traceState.spanIdx, Math.max(0, spans.length - 1)) : 0;
      if (traceState.id !== cid) { traceView.shown = TRACE_ROWS; traceView.open = {}; traceView.picked = false; }
      traceState.id = cid;
      renderTrace();
      if (!spans.length) return;
      if (fromPulse) shimmerPulse(document.querySelector("#evTraceRows .ev-wf-row:last-child"), 1400);
      else applyDeepLinkForPanel("trace");
    }

    function selectTraceCase(id) {
      if (!id) return;
      evShowCase("evTraceState");
      traceState.id = id;
      traceState.spanIdx = 0;
      Object.assign(traceView, { shown: TRACE_ROWS, open: {}, picked: false });
      setPanelDeepLinkNotice("trace", null);
      setUrlSelectedItem("trace:" + id);
      syncEvidenceUrlParams({ span: null, corr: id });
      renderTraceCases();
      setPanelBusy("trace", true);
      hydrateEvidencePanel("trace", id);
    }

    /** On a narrow screen the chosen case is below the list, so it is brought into view. */
    function evShowCase(id) {
      var card = document.getElementById(id).closest(".fp-card");
      if (window.matchMedia("(max-width: 900px)").matches) card.scrollIntoView({ block: "start", behavior: "smooth" });
    }

    function renderTraceCases() {
      var host = document.getElementById("evTraceCases");
      var parts = window.FdaiParts;
      if (!parts) return;
      var status = livePanelStatus.trace;
      var total = traceAnswer && (traceAnswer.data || {}).correlation_total;
      document.getElementById("evTraceCaseCount").textContent = status === "measured" ? (typeof total === "number" && total > traceCases.length ? evTx(fmtNum(total) + "건 중 최신 " + fmtNum(traceCases.length) + "건", "Newest " + fmtNum(traceCases.length) + " of " + fmtNum(total)) : evTx(fmtNum(traceCases.length) + "건", fmtNum(traceCases.length))) : "";
      var inGroup = function (key) { return function (c) { return key === "many" ? c.steps > 1 : !!c.result && c.result.group === key; }; };
      var q = traceView.q.trim().toLowerCase();
      var found = traceCases.filter(function (c) { return !q || [c.title, c.target, c.id, c.result && c.result.status].join(" ").toLowerCase().indexOf(q) !== -1; });
      var chip = function (key, label) {
        return { key: key, label: label, count: status === "measured" ? (key === "all" ? found : found.filter(inGroup(key))).length : null };
      };
      document.getElementById("evTraceCaseChips").replaceChildren(parts.chips({
        label: evTx("작업 거르기", "Filter work"),
        items: [chip("all", evTx("전체", "All")), chip("wait", evTx("승인 기다림", "Waiting")), chip("fail", evTx("실패, 막힘", "Failed or blocked")), chip("many", evTx("여러 단계", "Several steps"))],
        active: traceView.chip,
        onChange: showTraceGroup
      }));
      if (status === "loading" || !status) { host.replaceChildren(parts.loading(6)); return; }
      if (status === "not-measured") { host.replaceChildren(parts.state("unavailable", { title: evTx("목록을 불러오지 못했습니다", "The list could not be loaded") })); return; }
      evCaseList(host, (traceView.chip === "all" ? found : found.filter(inGroup(traceView.chip))).map(function (c) {
        return { id: c.id, title: c.title, sub: c.sub, end: c.result ? parts.badge(c.result.status, c.result.tone) : "", onOpen: function () { selectTraceCase(c.id); } };
      }), traceState.id, q ? evTx("최근 작업 가운데 맞는 것이 없습니다. 추적 번호 전체를 넣고 '찾기'를 누르면 더 오래된 작업도 찾습니다.", "No recent work matches. Enter a whole tracking ID and press Find to look further back.")
        : traceView.chip === "wait" ? evTx("승인을 기다리는 작업이 없습니다", "No work waits for an approval") : traceView.chip === "fail" ? evTx("실패하거나 막힌 작업이 없습니다", "No work failed or was blocked") : evTx("기록된 작업이 없습니다", "No work was recorded"));
    }

    function showTraceGroup(key) {
      traceView.chip = key;
      document.getElementById("evTraceCases").replaceChildren();
      renderTraceCases();
    }

    /** The first listed work that fits what was typed, or null. */
    function traceFirstFound() {
      var row = document.querySelector("#evTraceCases .fp-row");
      return traceView.q.trim() && row && row.tagName === "BUTTON" ? row : null;
    }

    /** List of cases with the chosen one marked. A redraw keeps the rows that were already opened. */
    function evCaseList(host, rows, chosen, empty) {
      var page = window.matchMedia("(max-width: 900px)").matches ? 5 : 10;
      var at = rows.findIndex(function (r) { return r.id === chosen; });
      var open = Math.max(page, host.querySelectorAll(".fp-list > li").length, at + 1);
      host.replaceChildren(window.FdaiParts.list(rows.map(function (r) {
        return r.id !== chosen ? r : Object.assign({}, r, { title: mk("span", { className: "ev-chosen", text: r.title }) });
      }), { page: Math.min(open, 100), empty: empty }));
      var mark = host.querySelector(".ev-chosen");
      if (mark) mark.closest(".fp-row").setAttribute("aria-current", "true");
    }

    function renderTraceEmpty(kind, title, text, onRetry) {
      renderTraceFigures();
      document.getElementById("evTraceCaseBody").hidden = true;
      var host = document.getElementById("evTraceState");
      host.hidden = false;
      var parts = window.FdaiParts;
      host.replaceChildren(!parts ? mk("p", { text: title }) : kind === "loading" ? parts.loading(6) : parts.state(kind, { title: title, text: text, onRetry: onRetry }));
    }

    /** What needs a look among the newest work. Each number opens the same group in the list. */
    function renderTraceFigures() {
      var status = livePanelStatus.trace;
      var tr = TRACES[traceState.id];
      var total = Number(traceAnswer && (traceAnswer.data || {}).correlation_total) || traceCases.length;
      var among = total > traceCases.length ? evTx("최근 작업 " + fmtNum(traceCases.length) + "건 가운데", "Among the newest " + fmtNum(traceCases.length)) : evTx("작업 " + fmtNum(traceCases.length) + "건 가운데", "Of " + fmtNum(traceCases.length));
      [["evTraceStatWait", "wait"], ["evTraceStatFail", "fail"]].forEach(function (f) {
        var n = traceCases.filter(function (c) { return c.result && c.result.group === f[1]; }).length;
        if (status === "not-measured") setTraceFigure(f[0], evTx("미측정", "Not measured"), "");
        else if (status !== "measured") setTraceFigure(f[0], "-", evTx("불러오는 중", "Loading"));
        else setTraceFigure(f[0], evTx(fmtNum(n) + "건", fmtNum(n)), among);
        document.getElementById(f[0]).closest(".fp-figure").classList.toggle("is-alert", status === "measured" && f[1] === "fail" && n > 0);
      });
      var integrity = tr ? tr.integrity : (traceAnswer && traceAnswer.audit_integrity && traceAnswer.audit_integrity.status) || "not-measured";
      if (status !== "measured") setTraceFigure("evTraceStatComplete", status === "not-measured" ? evTx("미측정", "Not measured") : "-", status === "not-measured" ? "" : evTx("불러오는 중", "Loading"));
      else setTraceFigure("evTraceStatComplete", integrity === "verified" ? evTx("이상 없음", "No problem") : integrity === "not-measured" || integrity === "unavailable" ? evTx("확인 안 됨", "Unknown") : evTx("이상 있음", "Problem found"), evTx("최신 감사 기록이 바뀌지 않았는지 점검", "Whether the newest audit records were changed"));
    }

    /** The skeleton stands in the place of the value; its note stays empty. */
    function evWaitFigure(value, note) {
      if (!value || note !== evTx("불러오는 중", "Loading")) return;
      var wait = document.createElement("span");
      wait.setAttribute("data-wait", "");
      wait.textContent = note;
      value.replaceChildren(wait);
      if (value.nextElementSibling) value.nextElementSibling.textContent = "";
    }
    function setTraceFigure(id, value, note) {
      var el = document.getElementById(id);
      el.textContent = value;
      el.classList.toggle("is-word", !/\d/.test(value));
      document.getElementById(id + "Note").textContent = note;
      evWaitFigure(el, note);
    }

    function traceLongest(tr) {
      var best = -1;
      tr.spans.forEach(function (s, i) { if (s.durationMs > 0 && (best < 0 || s.durationMs > tr.spans[best].durationMs)) best = i; });
      return tr.spans.length > 1 ? best : -1;
    }

    function renderTrace() {
      if (window.fdaiTip) window.fdaiTip.hide();
      if (!window.FdaiParts) {
        document.addEventListener("DOMContentLoaded", function () { lastTraceRenderSig = ""; renderTrace(); }, { once: true });
        return;
      }
      setPanelBusy("trace", livePanelStatus.trace === "loading");
      renderTraceCases();
      if (livePanelStatus.trace === "loading") { renderTraceEmpty("loading"); return; }
      if (livePanelStatus.trace === "not-measured") {
        renderTraceEmpty("error", evTx("처리 단계를 불러오지 못했습니다", "The steps could not be loaded"), evTx("FDAI 서버에 연결할 수 없습니다. 기록이 사라진 것은 아닙니다. 잠시 후 다시 시도해 주세요.", "FDAI cannot be reached. The records are not lost. Please try again in a moment."), function () { hydrateEvidencePanel("trace", traceState.id || undefined); });
        return;
      }
      var tr = TRACES[traceState.id];
      if (!tr) {
        if (traceState.id) renderTraceEmpty("empty", evTx("이 번호의 기록이 없습니다", "No record has this number"), evTx("추적 번호 " + traceState.id + "의 기록을 찾지 못했습니다. 목록에서 골라 보세요.", "Tracking ID " + traceState.id + " was not found. Choose one from the list."));
        else renderTraceEmpty("empty", evTx("기록된 작업이 없습니다", "No work was recorded"), "");
        document.getElementById("evTraceLookupReset").hidden = !traceState.id;
        return;
      }
      if (traceState.spanIdx >= tr.spans.length) traceState.spanIdx = 0;
      var sig = [traceState.id, traceState.spanIdx, tr.spans.length, tr.totalMs, traceState.slowOnly, traceState.q, traceView.shown, Object.keys(traceView.open).join()].join("|");
      if (sig === lastTraceRenderSig) return;
      lastTraceRenderSig = sig;
      document.getElementById("evTraceState").hidden = true;
      document.getElementById("evTraceCaseBody").hidden = false;

      renderTraceFigures();
      document.getElementById("evTraceTitle").textContent = tr.title;
      document.getElementById("evTraceSub").textContent = evTx(fmtNum(tr.spanTotal) + "단계", fmtNum(tr.spanTotal) + (tr.spanTotal === 1 ? " step" : " steps")) + (tr.spanTotal > tr.spans.length ? evTx(" 가운데 최근 " + fmtNum(tr.spans.length) + "단계", ", newest " + fmtNum(tr.spans.length)) : "");
      var targetHost = document.getElementById("evTraceTarget");
      targetHost.replaceChildren.apply(targetHost, tr.target ? [window.FdaiParts.resource({ name: tr.target, ref: tr.targetRef, type: (tr.targetRef.match(/\/providers\/([^/]+\/[^/]+)\//i) || [])[1] || "" })] : []);
      document.getElementById("evTraceCorrChipHost").replaceChildren(makeCopyChip(evTx("추적 번호", "Tracking ID"), traceState.id, evTx("추적 번호를 복사했습니다.", "The tracking ID was copied.")));
      renderTraceResult(tr);

      var stageHost = document.getElementById("evTraceLifecycle");
      stageHost.replaceChildren.apply(stageHost, tr.stages.map(function (st) {
        var at = st.key === "audit" ? tr.spans.length - 1 : tr.spans.findIndex(function (s) { return s.lineageKey === st.key; });
        return mk("li", { className: "trc-stage tone-" + st.tone }, [mk("button", {
          type: "button", disabled: at < 0 || !st.count,
          onClick: function () { openTraceStep(at, this); }
        }, [mk("strong", { text: st.title }), mk("span", { text: st.text })])]);
      }));

      var slowBtn = document.getElementById("evTraceSlowOnly");
      slowBtn.classList.toggle("is-active", !!traceState.slowOnly);
      slowBtn.setAttribute("aria-pressed", String(!!traceState.slowOnly));
      var q = String(traceState.q || "").trim().toLowerCase();
      var hits = tr.spans.map(function (s, i) { return { s: s, i: i }; }).filter(function (x) {
        if (traceState.slowOnly && !(x.s.durationMs > 500)) return false;
        return !q || [x.s.name, x.s.actor, x.s.status, x.s.body, x.s.target, x.s.tier].join(" ").toLowerCase().indexOf(q) !== -1;
      });
      // The chosen step must be among the drawn rows, for example when a link names step 60.
      var chosenAt = hits.findIndex(function (x) { return x.i === traceState.spanIdx; });
      if (chosenAt >= traceView.shown) traceView.shown = chosenAt + 1;
      var longest = traceLongest(tr);
      var rowsHost = document.getElementById("evTraceRows");
      if (!hits.length) {
        rowsHost.replaceChildren(window.FdaiParts.state("empty", {
          title: q ? evTx("조건에 맞는 단계가 없습니다", "No step matches") : evTx("0.5초 넘게 벌어진 단계가 없습니다", "No step took over 0.5 s"),
          text: evTx("검색어를 지우거나 전체 단계를 보세요.", "Clear the search or show all steps.")
        }), window.FdaiParts.button({ label: evTx("전체 단계 보기", "Show all steps"), onClick: function () {
          traceState.slowOnly = false;
          traceState.q = "";
          document.getElementById("evTraceSpanSearch").value = "";
          syncEvidenceUrlParams({ slow: null });
          renderTrace();
        } }));
      } else {
        rowsHost.replaceChildren.apply(rowsHost, traceStepRows(tr, hits.slice(0, traceView.shown), longest, !q && !traceState.slowOnly));
        if (hits.length > traceView.shown) rowsHost.appendChild(mk("button", { type: "button", className: "fp-more", text: evTx("나머지 " + fmtNum(hits.length - traceView.shown) + "단계 더 보기", "Show " + fmtNum(hits.length - traceView.shown) + " more steps"), onClick: function () { traceView.shown += TRACE_ROWS; renderTrace(); } }));
      }

      document.getElementById("evTraceTableMeta").textContent = evTx(fmtNum(hits.length) + "단계", fmtNum(hits.length) + (hits.length === 1 ? " step" : " steps"));
      var table = document.getElementById("evTraceRawTable");
      table.replaceChildren.apply(table, hits.map(function (x) {
        var row = mk("tr", { className: "ev-trace-raw-row" + (x.i === traceState.spanIdx ? " is-selected" : ""), "data-trace-table-span": String(x.i) }, [
          mk("td", { className: "ev-num-tabular", text: String(x.s.order) }),
          mk("td", { text: x.s.name }),
          mk("td", { text: x.s.actor }),
          mk("td", { className: "ev-num-tabular", text: x.s.offset + (x.s.latencyLabel ? " (" + x.s.latencyLabel + ")" : "") }),
          mk("td", { text: x.s.status })
        ]);
        window.FdaiParts.drawer.bindRow(row, function (_ev) { openTraceStep(x.i, row); });
        return row;
      }));
      var picker = evColPickerInstances.evTraceTableEl;
      if (picker && typeof picker.apply === "function") picker.apply();
    }

    /** The result of the chosen work in words, what is left to do, and how long it took. */
    function renderTraceResult(tr) {
      var host = document.getElementById("evTraceResult");
      var last = tr.spans[tr.spans.length - 1];
      var r = tr.result || { status: evTx("기록만 남김", "Recorded only"), tone: "neutral", text: last.body || evTx("확인한 내용을 기록했습니다. 조치한 기록은 없습니다.", "What was checked was recorded. No change was recorded."), next: "" };
      var link = traceNextLink(r.panel, tr);
      var tone = { human: "human", sec: "sec", sre: "sre", live: "live" }[r.tone] || "neutral";
      host.className = "trc-result tone-" + tone;
      host.replaceChildren.apply(host, [
        mk("div", { className: "trc-result-head" }, [mk("h4", { text: evTx("결과", "Result") }), window.FdaiParts.badge(r.status, r.tone)]),
        mk("p", { text: r.text }),
        mk("p", { className: "trc-result-next" }, [mk("strong", { text: evTx("지금 할 일", "What to do") }), mk("span", { text: r.next || evTx("할 일은 없습니다.", "Nothing needs to be done.") })]),
        link ? mk(link.href ? "a" : "button", Object.assign({ className: "cs-btn is-primary", text: link.label }, link.href ? { href: link.href, "data-action-surface": "navigate" } : { type: "button", "data-action-surface": "sidebar", onClick: link.onClick })) : null
      ].filter(Boolean));
      var time = document.getElementById("evTraceFigureTime");
      time.replaceChildren(mk("span", { text: evTx("걸린 시간", "Time taken") }), mk("strong", { text: tr.duration || evTx("단일 기록", "One record") }));
      time.disabled = !tr.duration;
    }

    function traceNextLink(panel, tr) {
      var off = !panel || (panel !== "last" && !!window.fdaiIsPanelDisabled?.(panel));
      if (off) return null;
      if (panel === "last") return { label: evTx("마지막 단계 열기", "Open the last step"), onClick: function () { openTraceStep(tr.spans.length - 1, this); } };
      // The rule that found the problem, when it belongs to the catalog of the operating rules screen.
      var rule = (tr.spans.find(function (s) { return s.ruleId && opsRuleNameKo(s.ruleId); }) || {}).ruleId;
      return {
        "hil-queue": { label: evTx("승인 요청 열기", "Open the approval request"), href: buildPanelItemUrl("hil-queue", traceState.id) },
        rules: rule ? { label: evTx("고치는 방법 보기", "See how to fix it"), href: "/governance/rules?tab=" + (typeof PROBLEM !== "undefined" && PROBLEM[rule] ? "todo" : "rules") + "&item=" + encodeURIComponent(rule) }
          : { label: evTx("운영 규칙 열기", "Open operating rules"), href: "/governance/rules" },
        resources: { label: evTx("리소스 현황 열기", "Open resources"), href: "/overview/resources" },
        incidents: { label: evTx("장애 열기", "Open incidents"), href: "/operations/incidents" }
      }[panel] || null;
    }

    function traceDay(iso) { return evShortTime(iso).replace(/,?\s*\d{1,2}:\d{2}.*$/, ""); }

    /** The steps, with the day where it changes, long waits, and repeated records put together. */
    function traceStepRows(tr, hits, longest, together) {
      var rows = [], day = "", i = 0;
      var same = function (a, b) { return a.s.name === b.s.name && a.s.status === b.s.status && a.s.actor === b.s.actor && a.s.target === b.s.target; };
      var add = function (x) {
        var now = traceDay(x.s.recordedAt), notes = [];
        if (now !== day) { notes.push(now); day = now; }
        if (together && x.i > 0 && x.s.durationMs >= 60000 && !x.s.durationMeasured) notes.push(evTx(x.s.latencyLabel + " 뒤", x.s.latencyLabel + " later") + (x.i === longest && tr.spans.length > 2 ? evTx(" · 가장 긴 간격", " · longest gap") : ""));
        if (notes.length) rows.push(mk("p", { className: "trc-mark", text: notes.join(" · ") }));
        rows.push(traceStepRow(tr, x.s, x.i, x.i === longest));
      };
      while (i < hits.length) {
        var end = i;
        while (together && end + 1 < hits.length && same(hits[i], hits[end + 1])) end += 1;
        var hidden = end - i - 1, from = hits[i].i, chosen = traceState.spanIdx;
        if (hidden >= 3 && !traceView.open[from] && !(chosen > from && chosen < hits[end].i)) {
          add(hits[i]);
          rows.push(traceMoreSame(from, hidden));
          day = traceDay(hits[end - 1].s.recordedAt);
          rows.push(traceStepRow(tr, hits[end].s, hits[end].i, false));
        } else for (var n = i; n <= end; n += 1) add(hits[n]);
        i = end + 1;
      }
      return rows;
    }

    function traceMoreSame(from, count) {
      return mk("button", { type: "button", className: "trc-same", "data-action-surface": "none", text: evTx("같은 기록 " + fmtNum(count) + "건 펼치기", "Show " + fmtNum(count) + " more records like this"), onClick: function () { traceView.open[from] = true; renderTrace(); } });
    }

    function traceStepRow(tr, s, i, isLongest) {
      // The result above says once that nothing was changed. The drawer of a step keeps its whole sentence.
      var quiet = evTx(" 관찰 전용이라 리소스는 바꾸지 않았습니다.", " The resource was not changed, because FDAI only watches.");
      var picked = i === traceState.spanIdx && traceView.picked;
      return mk("button", {
        type: "button",
        className: "trc-step ev-wf-row tone-" + s.tone + (picked ? " is-selected" : ""),
        "data-trace-span": i,
        "data-item-id": "trace:" + traceState.id + ":" + i,
        "aria-current": picked ? "true" : null,
        onClick: function () { openTraceStep(i, this); },
        onKeydown: function (e) {
          var step = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: tr.spans.length - 1 }[e.key];
          if (step === undefined) return;
          e.preventDefault();
          var next = document.querySelector('#evTraceRows [data-trace-span="' + step + '"]');
          for (var n = this; !next && n; ) { n = e.key === "ArrowUp" ? n.previousElementSibling : n.nextElementSibling; if (n && n.matches("[data-trace-span]")) next = n; }
          if (next) next.focus();
        }
      }, [
        mk("span", { className: "trc-step-time" }, [
          mk("span", { text: evClock(s.recordedAt) }),
          isLongest && s.durationMeasured ? mk("small", { text: evTx("가장 오래 걸림 ", "Longest ") + s.latencyLabel }) : null
        ].filter(Boolean)),
        mk("img", { className: "ev-icon-sm", src: s.icon, alt: "" }),
        mk("span", { className: "trc-step-copy" }, [
          mk("strong", { text: s.name }),
          s.body ? mk("span", { text: s.body.split(quiet).join("") }) : null,
          mk("small", { text: [s.actor, s.target !== tr.target ? s.target : ""].filter(Boolean).join(" · ") })
        ].filter(Boolean)),
        mk("span", { className: "fp-badge tone-" + s.tone, text: s.status })
      ]);
    }

    /* ----- drawers ----- */
    function onTraceDrawerClosed() {
      if (activeEvidencePanelId() === "trace") syncEvidenceUrlParams({ span: null });
    }

    function openTraceStep(idx, trigger) {
      var tr = TRACES[traceState.id];
      if (!tr || !tr.spans[idx]) return;
      var id = traceState.id;
      traceState.spanIdx = idx;
      traceView.picked = true;
      lastTraceRenderSig = "";
      renderTrace();
      evOpenDrawer("trace", traceStepView(tr, idx), document.querySelector('#evTraceRows [data-trace-span="' + idx + '"]') || trigger || true);
      setUrlSelectedItem("trace:" + id, { extraParams: { span: idx } });
    }

    function traceStepView(tr, idx) {
      var s = tr.spans[idx];
      var off = function (id) { return !!window.fdaiIsPanelDisabled?.(id); };
      var links = [];
      var audit = s.auditSeq && !off("audit") ? [{ side: true, label: evTx("감사 기록 보기", "Open the audit record"), onClick: function () { jumpFromRcaToAudit(traceState.id, s.auditSeq); } }] : [];
      // A request that was decided later needs nothing any more, whatever its own record says.
      var asks = s.words.panel === "hil-queue", open = !asks || (!!tr.result && tr.result.group === "wait");
      var decided = asks && !open ? tr.spans.slice(idx + 1).filter(function (x) { return /^hil\.(?:approved|rejected|timeout|expired)/.test(x.kind); })[0] : null;
      var after = asks && !open && tr.result && tr.result.next ? tr.result : null;
      var closed = [after ? "" : evTx("할 일은 없습니다.", "Nothing needs to be done."),
        decided ? evTx("이 요청은 " + evShortTime(decided.recordedAt) + "에 끝났습니다.", "This request ended on " + evShortTime(decided.recordedAt) + ".") : evTx("이 요청은 끝났습니다.", "This request has ended."),
        after ? after.next : ""].filter(Boolean).join(" ");
      if (after && traceNextLink(after.panel, tr)) links.unshift(traceNextLink(after.panel, tr));
      if (asks && open && !off("hil-queue")) links.push({ label: evTx("승인 요청 보기", "Open the approval request"), href: buildPanelItemUrl("hil-queue", traceState.id) });
      if (s.words.panel === "agents" && !off("agents")) links.push({ label: evTx("에이전트 현황 보기", "Open agents"), href: "/agents" });
      if (!off("rca") && (findRcaCaseForCorr(traceState.id) || /^inc|rca|incident/i.test(traceState.id + " " + s.kind))) links.push({ label: evTx("원인 분석 보기", "Open root cause"), onClick: function () { evCloseDrawer(); openRcaForCorr(traceState.id); } });
      var from = Math.max(0, Math.min(idx - 2, tr.spans.length - 5));
      var near = tr.spans.slice(from, from + 5);
      return {
        id: "trace:" + traceState.id,
        node: String(idx),
        title: s.name,
        badge: { text: s.status, tone: s.tone },
        meta: evTx(s.order + "번째 단계 · ", "Step " + s.order + " · ") + safeFormatTimezone(s.recordedAt, "full"),
        summary: s.body || evTx(s.actor + "의 처리 기록입니다. 자세한 내용은 남아 있지 않습니다.", "Work recorded by " + s.actor + ". No further details were stored."),
        targets: s.target ? [{ name: s.target, ref: s.ref, type: (s.ref.match(/\/providers\/([^/]+\/[^/]+)\//i) || [])[1] || "", sub: auditTargetGroup(s.ref) }] : [],
        facts: [
          [evTx("담당", "Handled by"), s.actor],
          [evTx("적용한 규칙", "Rule"), s.ruleName],
          [evTx("이 작업의 결과", "Result of this work"), tr.result ? tr.result.status : ""],
          [s.durationMeasured ? evTx("걸린 시간", "Time taken") : evTx("앞 단계가 끝난 뒤", "After the step before"), s.latencyLabel],
          [evTx("시작 뒤 지난 시간", "Time since the start"), idx ? s.offset.replace(/^\+/, "") : ""],
          [evTx("조치 방식", "How FDAI may act"), s.tier === evTr("관찰 전용") ? evTx("관찰만 하고 리소스는 바꾸지 않음", "Watches only, changes nothing") : s.tier]
        ].concat(s.words.facts || []),
        flow: near.length > 1 ? near.map(function (n) { return { title: n.order + ". " + n.name, text: n.status, time: evClock(n.recordedAt), current: n === s }; }) : [],
        next: {
          text: asks ? (open ? tr.result && tr.result.next || s.words.next : closed)
            : s.words.next || evTx("할 일은 없습니다.", "Nothing needs to be done."),
          links: links.concat(audit)
        },
        sections: [{
          title: evTx("이동과 저장", "Move and save"),
          node: evToolRow([
            idx > 0 ? { label: evTx("이전 단계", "Previous step"), onClick: function () { openTraceStep(idx - 1); } } : null,
            idx < tr.spans.length - 1 ? { label: evTx("다음 단계", "Next step"), onClick: function () { openTraceStep(idx + 1); } } : null,
            { label: evTx("링크 복사", "Copy link"), surface: "copy", onClick: function (b) { safeCopyText(location.href, evTx("단계 링크를 복사했습니다.", "The link to this step was copied."), b); } },
            { label: evTx("체크리스트에 추가", "Add to checklist"), onClick: function (b) { addTraceStepToChecklist(s, b); } }
          ])
        }],
        refs: [
          [evTx("추적 번호", "Correlation id"), traceState.id],
          [evTx("기록 종류", "Record kind"), s.kind],
          [evTx("감사 기록 번호", "Audit record"), s.auditSeq ? "#" + s.auditSeq : ""],
          [evTx("저장된 곳", "Stored in"), s.source],
          [evTx("대상 원본", "Resource reference"), s.ref],
          [evTx("규칙 번호", "Rule id"), s.ruleId],
          [evTx("이유 원문", "Reason as recorded"), s.reason],
          [evTx("기록 시각 (UTC)", "Recorded at (UTC)"), s.recordedAt]
        ],
        context: { entity_kind: "audit_event", audit_seq: s.auditSeq, event_type: s.kind, actor: s.actor, observed_at: s.recordedAt, raw_reason: s.reason || s.body || s.status || "" },
        ask: evTx("추적 번호 " + traceState.id + "의 " + s.order + "번째 단계 \"" + s.name + "\"에 대해 쉽게 설명해 줘. 대상: " + (s.target || "없음") + ", 결과: " + s.status + ".", "Explain step " + s.order + " \"" + s.name + "\" of tracking ID " + traceState.id + " in simple words. Resource: " + (s.target || "none") + ", outcome: " + s.status + ".")
      };
    }

    function addTraceStepToChecklist(s, btn) {
      safeAddChecklistItem(
        evTx("단계 확인 · ", "Check step · ") + s.name + (s.latencyLabel ? " (" + s.latencyLabel + ")" : ""),
        [evTx("추적 번호: ", "Tracking ID: ") + traceState.id, s.actor, s.status].join(" · "),
        { panel: "trace", correlation_id: traceState.id || null, duration_ms: s.durationMs }, btn
      );
    }

    function openTraceTimeDrawer(trigger) {
      var tr = TRACES[traceState.id];
      if (!tr) return;
      var slow = tr.spans.map(function (s, i) { return { s: s, i: i }; }).filter(function (x) { return x.s.durationMs > 0; }).sort(function (a, b) { return b.s.durationMs - a.s.durationMs; });
      evOpenDrawer("trace", {
        id: "trace:" + traceState.id,
        title: evTx("단계 사이 간격", "Gaps between steps"),
        meta: tr.title,
        summary: tr.duration ? evTx("첫 기록부터 마지막 기록까지 " + tr.duration + " 동안 " + fmtNum(tr.spans.length) + "단계가 기록됐습니다.", fmtNum(tr.spans.length) + " steps were recorded over " + tr.duration + ".") : evTx("기록이 하나뿐이라 간격이 없습니다.", "There is only one record, so there is no gap."),
        facts: [
          [evTx("첫 기록", "First record"), safeFormatTimezone(tr.spans[0].recordedAt, "full")],
          [evTx("마지막 기록", "Last record"), safeFormatTimezone(tr.spans[tr.spans.length - 1].recordedAt, "full")],
          [evTx("0.5초 넘게 벌어진 단계", "Steps over 0.5 s"), evTx(slow.filter(function (x) { return x.s.durationMs > 500; }).length + "개", String(slow.filter(function (x) { return x.s.durationMs > 500; }).length))]
        ],
        sections: [{
          title: evTx("간격이 긴 단계", "Longest gaps"),
          list: slow.slice(0, 8).map(function (x) { return { name: x.s.name, sub: x.s.actor + " · " + x.s.latencyLabel, badge: { text: x.s.status, tone: x.s.tone }, onOpen: function () { openTraceStep(x.i); } }; }),
          empty: evTx("간격이 있는 단계가 없습니다.", "No step has a gap.")
        }],
        next: { text: evTx("간격은 기록된 시각의 차이입니다. 기다린 시간도 들어 있어 처리 속도와는 다릅니다.", "A gap is the difference between two recorded times. It includes waiting, so it is not the speed of the work.") },
        refs: [[evTx("추적 번호", "Correlation id"), traceState.id]]
      }, trigger);
    }

    function rewriteTraceWords() {
      if (!traceAnswer || livePanelStatus.trace !== "measured") { lastTraceRenderSig = ""; if (activeEvidencePanelId() === "trace") renderTrace(); return; }
      hydrateTraceFromLive(traceAnswer, true);
    }
    window.addEventListener("fdai:locale-change", rewriteTraceWords);
    evWhenWordsReady(rewriteTraceWords);
    document.getElementById("evTraceFigureTime").addEventListener("click", function () { openTraceTimeDrawer(this); });
    document.getElementById("evTraceFigureWait").addEventListener("click", function () { showTraceGroup("wait"); });
    document.getElementById("evTraceFigureFail").addEventListener("click", function () { showTraceGroup("fail"); });
    document.getElementById("evTraceFigureCheck").addEventListener("click", function () { openAuditIntegrityDrawer(this); });
