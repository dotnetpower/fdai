// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- THE CAUSE THAT FDAI LOOKED FOR BY ITSELF ----------------
       A new serious incident is studied without anybody asking. What an AI found stands apart from what the
       records prove, and a cause counts as likely only when the study confirmed it. */
    var RCA_STUDY_URL = "/api/v1/incidents/studies";
    var rcaStudies = null;
    var rcaStudyTimer = 0;
    var RCA_STUDY_WHY = {
      no_model: ["AI 모델이 답하지 않아 조사를 마치지 못했습니다.", "The AI model did not answer, so the study did not finish."],
      chat_did_not_answer: ["답을 만들지 못했습니다.", "No answer could be made."],
      asks_for_a_change: ["조사 대신 변경을 제안해서 결과로 쓰지 않았습니다.", "It proposed a change instead of an answer, so it was not used."],
      time_limit: ["10분 안에 끝내지 못했습니다.", "It did not finish within 10 minutes."],
      process_lost: ["조사 중에 콘솔이 다시 시작되었습니다.", "The Console restarted during the study."]
    };

    function rcaStudyOf(c) {
      return rcaStudies && !c.byRule && (rcaStudies.items || []).find(function (s) { return s.incident === c.corr; }) || null;
    }
    function rcaStudyActive(s) { return !!s && (s.status === "queued" || s.status === "running"); }
    /** The cause that the study confirmed, or null. */
    function rcaStudyCause(c) {
      var s = c.known ? null : rcaStudyOf(c);
      return s && s.status === "succeeded" && (s.causes || []).find(function (one) { return one.verdict === "yes"; }) || null;
    }

    async function loadRcaStudies() {
      window.clearTimeout(rcaStudyTimer);
      try {
        rcaStudies = await window.FdaiParts.fetchJson(RCA_STUDY_URL);
      } catch {
        rcaStudies = false;
      }
      renderRca();
      if (rcaStudies && rcaStudies.items.some(rcaStudyActive)) rcaStudyTimer = window.setTimeout(function () { if (!document.hidden) loadRcaStudies(); else rcaStudyTimer = window.setTimeout(loadRcaStudies, 15000); }, 8000);
    }

    async function rcaStudySend(path, body, done) {
      var ok = false;
      try {
        ok = (await fetch(RCA_STUDY_URL + path, { method: "POST", credentials: "same-origin", headers: { "content-type": "application/json" }, body: JSON.stringify(Object.assign({ lang: evTx("ko", "en") }, body)) })).ok;
      } catch { /* said below */ }
      window.fdaiToast(ok ? done : evTx("처리하지 못했습니다. 권한을 확인하고 다시 시도해 주세요.", "That did not work. Check your role and try again."));
      await loadRcaStudies();
    }

    async function rcaStudyAnswer(body, incident) {
      body.replaceChildren(window.FdaiParts.loading(3));
      var answer = "";
      try { answer = (await window.FdaiParts.fetchJson(RCA_STUDY_URL + "?incident=" + encodeURIComponent(incident))).answer; } catch { /* said below */ }
      if (!answer) { body.replaceChildren(window.FdaiParts.failure({ onRetry: function () { rcaStudyAnswer(body, incident); } })); return; }
      var node = mk("div", { className: "agent-prose chat-md ed-prose", "data-i18n-skip": "", text: answer });
      if (window.fdaiRenderAnswer) window.fdaiRenderAnswer(node, answer);
      body.replaceChildren(node);
    }

    /* ----- what the last 30 days say about recovery and causes ----- */
    var RCA_KINDS = {
      change: ["배포와 설정 변경", "Releases and settings"], capacity: ["용량 부족", "Capacity"], code: ["애플리케이션 오류", "Application faults"], dependency: ["연결된 서비스", "Connected services"],
      network: ["네트워크", "Network"], access: ["권한과 암호", "Rights and secrets"], expired: ["만료", "Expired items"], azure: ["Azure 쪽 문제", "Faults of Azure"], other: ["그 밖의 원인", "Other causes"]
    };
    function rcaKindName(kind) { return evTx.apply(null, RCA_KINDS[kind] || RCA_KINDS.other); }
    function rcaTook(seconds) {
      var minutes = Math.max(1, Math.round(seconds / 60)), hours = Math.floor(minutes / 60), days = Math.floor(hours / 24);
      if (days) return evTx(days + "일 " + (hours % 24) + "시간", days + " d " + (hours % 24) + " h");
      return hours ? evTx(hours + "시간 " + (minutes % 60) + "분", hours + " h " + (minutes % 60) + " min") : evTx(minutes + "분", minutes + " min");
    }
    /** Recovered incidents with and without help, and the average of all of them. */
    function rcaRecovery() {
      var r = rcaStudies && rcaStudies.recovery;
      if (!r) return null;
      var n = r.helped.count + r.others.count;
      return { helped: r.helped, others: r.others, count: n, seconds: n ? (r.helped.count * (r.helped.seconds || 0) + r.others.count * (r.others.seconds || 0)) / n : 0 };
    }
    function renderRcaMeasures() {
      var wait = rcaStudies === null, r = rcaRecovery(), kinds = (rcaStudies && rcaStudies.cause_kinds) || [];
      setTraceFigure("evRcaStatTime", wait ? "-" : !r ? evTx("미측정", "Not measured") : r.count ? rcaTook(r.seconds) : evTx("기록 없음", "No record"),
        wait ? evTx("불러오는 중", "Loading") : r && r.count ? evTx("최근 30일, FDAI가 도운 " + fmtNum(r.helped.count) + "건 포함 " + fmtNum(r.count) + "건", "Last 30 days, " + evCount(r.count, "incident") + ", " + fmtNum(r.helped.count) + " with help of FDAI") : "");
      setTraceFigure("evRcaStatKind", wait ? "-" : !rcaStudies ? evTx("미측정", "Not measured") : kinds.length ? rcaKindName(kinds[0].kind) : evTx("기록 없음", "No record"),
        wait ? evTx("불러오는 중", "Loading") : kinds.length ? evTx("최근 30일, AI가 원인을 찾은 장애 중 " + fmtNum(kinds[0].count) + "건", "Last 30 days, " + evCount(kinds[0].count, "incident") + " with a cause found by the AI") : "");
    }
    function openRcaMeasure(what, trigger) {
      var r = rcaRecovery(), kinds = (rcaStudies && rcaStudies.cause_kinds) || [];
      if (rcaStudies === null) return;
      var part = function (one) { return one.count ? evTx(rcaTook(one.seconds) + " (" + fmtNum(one.count) + "건)", rcaTook(one.seconds) + " (" + evCount(one.count, "incident") + ")") : ""; };
      var none = evTx("해당하는 장애가 없습니다", "No such incident");
      evOpenDrawer("rca", what === "time" ? {
        id: "rca-time", title: evTx("평균 복구 시간", "Average recovery time"),
        summary: evTx("최근 30일에 해결된 장애가 시작부터 해결까지 걸린 시간입니다. 장애마다 내용이 달라서 두 값의 차이가 곧 FDAI의 효과는 아닙니다.", "The time from the start to the end of incidents that were resolved in the last 30 days. The incidents differ, so the gap between the two is not the effect of FDAI."),
        facts: [[evTx("전체", "All"), r && r.count ? part(r) : "", none], [evTx("FDAI가 도운 장애", "Helped by FDAI"), r ? part(r.helped) : "", none], [evTx("그 외", "Others"), r ? part(r.others) : "", none], [evTx("도운 것으로 세는 기준", "What counts as help"), evTx("해결되기 전에 AI가 원인을 찾았거나 FDAI가 조치를 실행한 장애", "The AI found the cause, or FDAI acted, before it was over")]],
        next: { text: evTx("할 일은 없습니다.", "Nothing needs to be done.") }
      } : {
        id: "rca-kind", title: evTx("원인 종류", "Kinds of causes"),
        summary: evTx("최근 30일에 AI가 원인을 찾은 장애를 종류별로 셌습니다. 원인을 찾지 못한 장애는 들어 있지 않습니다.", "Incidents of the last 30 days with a cause found by the AI, by kind. Incidents without a known cause are not included."),
        facts: kinds.length ? kinds.map(function (k) { return [rcaKindName(k.kind), evTx(fmtNum(k.count) + "건", fmtNum(k.count))]; }) : [[evTx("원인을 찾은 장애", "Incidents with a cause"), "", none]],
        next: { text: kinds.length && kinds[0].count > 1 ? evTx("가장 많은 원인부터 재발 방지를 검토하세요.", "Start with the most frequent cause to prevent it.") : evTx("할 일은 없습니다.", "Nothing needs to be done.") }
      }, trigger);
    }

    function renderRcaStudy(c, parts) {
      var box = document.getElementById("evRcaStudy");
      box.hidden = c.byRule || rcaStudies === null;
      if (box.hidden) return;
      var s = rcaStudyOf(c);
      var said = mk("p", { className: "rca-study-text" });
      var nodes = [];
      var start = function (label, kind) { return parts.button({ label: label, kind: kind, onClick: function () { rcaStudySend("", { incident: c.corr }, evTx("조사를 시작했습니다. 보통 몇 분 안에 끝납니다.", "The study has begun. It usually takes some minutes.")); } }); };
      var button = null;
      if (rcaStudies === false) {
        said.textContent = evTx("조사 결과를 불러오지 못했습니다.", "The study could not be read.");
      } else if (rcaStudyActive(s)) {
        said.textContent = evTx("지금 원인을 조사하고 있습니다. 이 화면을 떠나도 계속합니다.", "The cause is being looked for now. It goes on when you leave this screen.");
        nodes.push(parts.loading(2));
      } else if (s && s.status === "succeeded") {
        said.textContent = s.summary || "";
        said.setAttribute("data-i18n-skip", "");
        var words = { yes: [evTx("맞음", "Confirmed"), "live"], no: [evTx("아님", "Ruled out"), "neutral"], unknown: [evTx("모름", "Not known"), "human"] };
        nodes.push(mk("ul", { className: "rca-causes" }, (s.causes || []).map(function (one) {
          var word = words[one.verdict] || words.unknown;
          return mk("li", null, [parts.badge(word[0], word[1]), mk("div", { "data-i18n-skip": "" }, [mk("strong", { text: one.cause }), mk("span", { text: one.because })])]);
        })));
        var more = mk("details", { className: "cs-disclosure" }, [mk("summary", null, [mk("span", { text: evTx("조사 내용 전체", "The whole study") })]), mk("div", { className: "disc-body" })]);
        more.addEventListener("toggle", function () { var body = more.lastChild; if (more.open && !body.firstChild) rcaStudyAnswer(body, c.corr); });
        nodes.push(more);
        var lesson = s.lesson && window.fdaiLesson ? window.fdaiLesson(s.lesson) : null;
        if (lesson) nodes.push(mk("div", { className: "rca-lesson" }, [mk("strong", { text: evTx("메모로 남길까요?", "Keep this as a note?") }), lesson]));
        button = start(evTx("다시 조사", "Study again"), "quiet");
      } else {
        said.textContent = s ? evTx.apply(null, RCA_STUDY_WHY[s.reason] || ["조사를 마치지 못했습니다.", "The study did not finish."]) : c.target ? evTx("아직 조사하지 않았습니다.", "Not studied yet.") : evTx("기록에 리소스 이름이 없어 조사할 수 없습니다.", "The record names no resource, so it cannot be studied.");
        button = c.target ? start(s ? evTx("다시 조사", "Study again") : evTx("원인 조사", "Look for the cause"), "normal") : null;
      }
      var when = s && s.ended_ms ? (s.by_person ? evTx("요청으로 조사", "Asked for") : evTx("자동 조사", "By itself")) + " · " + evShortTime(new Date(s.ended_ms).toISOString()) : "";
      if (s && (s.procedures || []).length) when += " · " + evTx("팀 절차 ", "Team procedure ") + s.procedures.join(", ");
      box.replaceChildren(mk("div", { className: "rca-sec-head" }, [mk("h4", { text: evTx("AI가 조사한 원인", "Cause found by the AI") }), mk("span", { className: "fp-count", text: when }), button].filter(Boolean)), said, ...nodes, rcaStudyFoot());
    }

    /** The switch for studies that begin by themselves, with how many of the day are used. */
    function rcaStudyFoot() {
      if (!rcaStudies) return mk("span");
      var on = rcaStudies.on === true;
      var toggle = mk("button", { type: "button", className: "cs-switch", role: "switch", "aria-checked": String(on), "aria-label": evTx("심각한 장애를 자동으로 조사", "Study serious incidents by themselves"), "data-action-surface": "none",
        onClick: function () { rcaStudySend("/settings", { on: !on }, on ? evTx("자동 조사를 껐습니다.", "Studies no longer begin by themselves.") : evTx("자동 조사를 켰습니다.", "Studies now begin by themselves.")); } }, [mk("span", { className: "cs-switch-thumb" })]);
      return mk("div", { className: "rca-study-foot" }, [toggle, mk("span", { text: on
        ? evTx("긴급과 높음 장애는 자동으로 조사합니다. 하루 " + rcaStudies.per_day + "건까지, 오늘 " + rcaStudies.begun_today + "건.", "Critical and high incidents are studied by themselves. Up to " + rcaStudies.per_day + " a day, " + rcaStudies.begun_today + " today.")
        : evTx("자동 조사가 꺼져 있습니다.", "Studies do not begin by themselves.") })]);
    }
