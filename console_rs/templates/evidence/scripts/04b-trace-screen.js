// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- EXECUTION TRACE (shared parts and shared drawer) ----------------
       A list of cases on the left, the recorded steps of the chosen case on the right. A step opens the
       shared detail drawer. Only the step gaps are known: a record keeps when it was written, and only a
       few keep how long the work took. */
    var TRACE_ROWS = 40;
    var traceAnswer = null;
    var traceCases = [];
    var traceView = { chip: "all", q: "", shown: TRACE_ROWS };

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

    function traceCaseOf(item) {
      var ref = item.target_resource_ref || "";
      var target = ref ? evRecordTarget(ref, item.target_label_ko) : "";
      var w = evWordsOrKind(item.opened_kind, "", item.opened_entry, target, "");
      var steps = Number(item.span_count) || 0;
      return {
        id: String(item.correlation_id || ""),
        title: w.title,
        target: target,
        steps: steps,
        at: item.ended_at || item.started_at || "",
        sub: [target, evTx(fmtNum(steps) + "단계", fmtNum(steps) + (steps === 1 ? " step" : " steps"))].filter(Boolean).join(" · ")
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
        var waiting = !!(server[key] || {}).current || /대기/.test(state);
        var stopped = /차단|거부/.test(state);
        var text = waiting ? evTx("승인 기다리는 중", "Waiting for approval")
          : stopped ? evTx("막음", "Blocked")
          : /준비만/.test(state) ? evTx("준비만 함", "Prepared only")
          : count ? evTx(fmtNum(count) + "건", fmtNum(count))
          : key === "approval" ? evTx("필요 없음", "Not needed")
          : key === "execute" ? evTx("실행 안 함", "Not run") : evTx("기록 없음", "No record");
        return { key: key, title: names[key], text: text, count: count, tone: stopped ? "sec" : waiting ? "human" : count ? "live" : "neutral" };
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
        TRACES[cid] = {
          title: listed ? listed.title : steps[0].name,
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
      if (traceState.id !== cid) traceView.shown = TRACE_ROWS;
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
      var many = traceCases.filter(function (c) { return c.steps > 1; });
      document.getElementById("evTraceCaseChips").replaceChildren(parts.chips({
        label: evTx("작업 거르기", "Filter work"),
        items: [{ key: "all", label: evTx("전체", "All"), count: status === "measured" ? traceCases.length : null }, { key: "many", label: evTx("여러 단계", "Several steps"), count: status === "measured" ? many.length : null }],
        active: traceView.chip,
        onChange: function (id) { traceView.chip = id; host.replaceChildren(); renderTraceCases(); }
      }));
      if (status === "loading" || !status) { host.replaceChildren(parts.loading(6)); return; }
      if (status === "not-measured") { host.replaceChildren(parts.state("unavailable", { title: evTx("목록을 불러오지 못했습니다", "The list could not be loaded") })); return; }
      evCaseList(host, (traceView.chip === "many" ? many : traceCases).map(function (c) {
        return { id: c.id, title: c.title, sub: c.sub, end: evShortTime(c.at), onOpen: function () { selectTraceCase(c.id); } };
      }), traceState.id, evTx("기록된 작업이 없습니다", "No work was recorded"));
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
      var status = livePanelStatus.trace;
      var total = Number(traceAnswer && (traceAnswer.data || {}).correlation_total) || traceCases.length;
      ["evTraceStatCount", "evTraceStatDuration", "evTraceStatComplete"].forEach(function (id, i) {
        if (status === "not-measured") setTraceFigure(id, evTx("미측정", "Not measured"), "");
        else if (status === "measured") setTraceFigure(id, i ? "-" : evTx(fmtNum(total) + "건", fmtNum(total)), i ? evTx("고른 작업이 없음", "No work is chosen") : "");
        else setTraceFigure(id, "-", evTx("불러오는 중", "Loading"));
      });
      document.getElementById("evTraceCaseBody").hidden = true;
      var host = document.getElementById("evTraceState");
      host.hidden = false;
      var parts = window.FdaiParts;
      host.replaceChildren(!parts ? mk("p", { text: title }) : kind === "loading" ? parts.loading(6) : parts.state(kind, { title: title, text: text, onRetry: onRetry }));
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
      var sig = [traceState.id, traceState.spanIdx, tr.spans.length, tr.totalMs, traceState.slowOnly, traceState.q, traceView.shown].join("|");
      if (sig === lastTraceRenderSig) return;
      lastTraceRenderSig = sig;
      document.getElementById("evTraceState").hidden = true;
      document.getElementById("evTraceCaseBody").hidden = false;

      var total = (traceAnswer.data || {}).correlation_total;
      setTraceFigure("evTraceStatCount", typeof total === "number" ? evTx(fmtNum(total) + "건", fmtNum(total)) : evTx(fmtNum(traceCases.length) + "건", fmtNum(traceCases.length)), evTx("기록이 남은 작업", "Work with records"));
      setTraceFigure("evTraceStatDuration", tr.duration || evTx("단일 기록", "One record"), tr.duration ? evTx("첫 기록부터 마지막 기록까지", "First to last record") : evTx("이어진 단계 없음", "No further step"));
      setTraceFigure("evTraceStatComplete", tr.integrity === "verified" ? evTx("이상 없음", "No problem") : tr.integrity === "not-measured" || tr.integrity === "unavailable" ? evTx("확인 안 됨", "Unknown") : evTx("이상 있음", "Problem found"), evTx("최신 감사 기록 점검", "Newest audit records"));

      document.getElementById("evTraceTitle").textContent = tr.title;
      document.getElementById("evTraceSub").textContent = [evTx(fmtNum(tr.spans.length) + "단계", fmtNum(tr.spans.length) + (tr.spans.length === 1 ? " step" : " steps")) + (tr.spanTotal > tr.spans.length ? evTx(" (전체 " + fmtNum(tr.spanTotal) + "단계 중 앞부분)", " (first part of " + fmtNum(tr.spanTotal) + ")") : ""), tr.duration, evShortTime(tr.spans[tr.spans.length - 1].recordedAt)].filter(Boolean).join(" · ");
      var targetHost = document.getElementById("evTraceTarget");
      targetHost.replaceChildren.apply(targetHost, tr.target ? [window.FdaiParts.resource({ name: tr.target, ref: tr.targetRef, type: (tr.targetRef.match(/\/providers\/([^/]+\/[^/]+)\//i) || [])[1] || "" })] : []);
      document.getElementById("evTraceCorrChipHost").replaceChildren(makeCopyChip(evTx("추적 번호", "Tracking ID"), traceState.id, evTx("추적 번호를 복사했습니다.", "The tracking ID was copied.")));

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
        rowsHost.replaceChildren.apply(rowsHost, hits.slice(0, traceView.shown).map(function (x) { return traceStepRow(tr, x.s, x.i, x.i === longest); }));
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

    function traceStepRow(tr, s, i, isLongest) {
      var left = tr.totalMs > 0 ? Math.min(94, (s.relMs / tr.totalMs) * 94) : 0;
      return mk("button", {
        type: "button",
        className: "trc-step ev-wf-row" + (i === traceState.spanIdx ? " is-selected" : ""),
        "data-trace-span": i,
        "data-item-id": "trace:" + traceState.id + ":" + i,
        "aria-current": i === traceState.spanIdx ? "true" : null,
        onClick: function () { openTraceStep(i, this); },
        onKeydown: function (e) {
          var step = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: tr.spans.length - 1 }[e.key];
          if (step === undefined) return;
          e.preventDefault();
          var next = document.querySelector('#evTraceRows [data-trace-span="' + step + '"]')
            || (e.key === "ArrowDown" ? this.nextElementSibling : e.key === "ArrowUp" ? this.previousElementSibling : null);
          if (next) next.focus();
        }
      }, [
        mk("img", { className: "ev-icon-sm", src: s.icon, alt: "" }),
        mk("span", { className: "trc-step-copy" }, [
          mk("strong", { text: s.name }),
          mk("small", { text: [s.actor, s.target].filter(Boolean).join(" · ") })
        ]),
        mk("span", { className: "trc-track", "aria-hidden": "true" }, [mk("i", { className: "tone-" + s.tone, style: { left: left.toFixed(1) + "%" } })]),
        mk("span", { className: "trc-step-time" }, [
          mk("span", { text: s.offset }),
          isLongest ? mk("small", { text: (s.durationMeasured ? evTx("가장 오래 걸림 ", "Longest ") : evTx("가장 긴 간격 ", "Longest gap ")) + s.latencyLabel }) : null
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
      renderTrace();
      evOpenDrawer("trace", traceStepView(tr, idx), document.querySelector('#evTraceRows [data-trace-span="' + idx + '"]') || trigger || true);
      setUrlSelectedItem("trace:" + id, { extraParams: { span: idx } });
    }

    function traceStepView(tr, idx) {
      var s = tr.spans[idx];
      var off = function (id) { return !!window.fdaiIsPanelDisabled?.(id); };
      var links = [];
      if (s.auditSeq && !off("audit")) links.push({ label: evTx("감사 기록 보기", "Open the audit record"), onClick: function () { jumpFromRcaToAudit(traceState.id, s.auditSeq); } });
      if (s.words.panel === "hil-queue" && !off("hil-queue")) links.push({ label: evTx("승인 대기 보기", "Open approvals"), href: buildPanelItemUrl("hil-queue", "") });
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
          [evTx("시작 뒤 지난 시간", "Time since the start"), s.offset],
          [s.durationMeasured ? evTx("걸린 시간", "Time taken") : evTx("앞 단계와의 간격", "Gap to the step before"), idx === 0 && !s.durationMeasured ? evTx("첫 단계", "First step") : s.latencyLabel],
          [evTx("적용한 규칙", "Rule"), s.ruleName],
          [evTx("조치 방식", "How FDAI may act"), s.tier]
        ].concat(s.words.facts || []),
        flow: near.length > 1 ? near.map(function (n) { return { title: n.order + ". " + n.name, text: n.status, time: evClock(n.recordedAt), current: n === s }; }) : [],
        next: { text: s.words.next || evTx("할 일은 없습니다.", "Nothing needs to be done."), links: links },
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
    document.getElementById("evTraceFigureCheck").addEventListener("click", function () { openAuditIntegrityDrawer(this); });
