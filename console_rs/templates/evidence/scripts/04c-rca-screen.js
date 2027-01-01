// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- ROOT CAUSE ANALYSIS (shared parts and shared drawer) ----------------
       Incidents and recorded rule findings on the left, what is known about the cause on the right.
       A cause is named only when a record is tied to the incident. Every row shows its own time and
       facts; a value that nobody recorded says so and is never borrowed from the incident. */
    var RCA_CHIPS = ["all", "grounded", "abstained", "hypothesis"];
    var RCA_CASES = {};
    var rcaState = { caseId: "", showExcluded: true, q: "", filter: "all" };
    var rcaAnswer = null;
    var rcaNode = "";

    var EV_RESOURCE_STATES = {
      available: ["사용 가능", "Available"], unavailable: ["사용 불가", "Unavailable"], degraded: ["성능 저하", "Degraded"], unknown: ["알 수 없음", "Unknown"],
      running: ["실행 중", "Running"], stopped: ["멈춤", "Stopped"], deallocated: ["꺼짐", "Turned off"], succeeded: ["정상", "OK"], failed: ["실패", "Failed"], updating: ["변경 중", "Updating"]
    };
    function evResourceState(raw) {
      var s = String(raw || "").trim();
      var known = EV_RESOURCE_STATES[s.toLowerCase()];
      return known ? evTx(known[0], known[1]) : (s ? evNameOf(hzMode(s), s) : evTx("알 수 없음", "Unknown"));
    }
    function evCount(n, one) {
      return evTx(fmtNum(n) + "건", fmtNum(n) + " " + (n === 1 ? one : one + "s"));
    }

    function rcaChangeOf(tr, id) {
      var at = pickEventTimestamp(tr) || tr.observed_at || "";
      return {
        id: id, ref: tr.subject_ref || "", at: at,
        name: evRecordTarget(tr.subject_ref || tr.subject_short, tr.subject_short) || evTx("이름 없는 리소스", "Unnamed resource"),
        change: tr.to_state ? evResourceState(tr.from_state) + " → " + evResourceState(tr.to_state) : "",
        source: /azure-resource-health/i.test(tr.source_identity || "") ? evTx("Azure 리소스 상태", "Azure Resource Health") : (tr.source_identity ? evTx("상태 변경 기록", "State change log") : ""),
        number: tr.transition_id || ""
      };
    }

    /** A change of the same resource in the hour before the incident. It is worth a look and proves nothing. */
    var RCA_CHANGE_WORDS = { "생성": "Created", "삭제": "Deleted", "설정 변경": "Settings changed", "전원 상태 변경": "Power state changed" };
    /** Azure names an account by its number and its own work "System"; neither tells a reader who made the change. */
    function rcaChangedBy(raw) {
      var guess = /^(.+) \(활동 로그로 추정, (.+)\)$/.exec(raw);
      if (guess) return evTx(rcaChangedBy(guess[1]) + " · 활동 로그로 추정 (" + guess[2] + ")", rcaChangedBy(guess[1]) + " · probable, from the activity log (" + guess[2] + ")");
      if (/^system$/i.test(raw)) return evTx("Azure 자체 작업", "Azure itself");
      if (/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(raw)) return evTx("계정 이름은 모름 (끝자리 " + raw.slice(-4) + ")", "Account with no known name (ends in " + raw.slice(-4) + ")");
      return raw;
    }
    function rcaChangeBeforeOf(b, i) {
      var name = evRecordTarget(b.target_ref || b.target_short, b.target_short) || evTx("이름 없는 리소스", "Unnamed resource");
      var what = evTx(b.change || "", RCA_CHANGE_WORDS[b.change] || "") || evTx("변경", "Changed");
      return {
        id: "before-" + i, before: true, name: name, change: what, title: what + " · " + name,
        verdict: evTx("확인할 후보", "To be checked"), tone: "human", at: b.at || "", target: name, ref: b.target_ref || "", by: b.changed_by_name || b.changed_by || "", account: b.changed_by || "",
        source: /resource.?(graph|changes)|arm|azure_inventory/i.test(b.source || "") ? evTx("Azure 변경 기록", "Azure change record") : (b.source || ""),
        basis: evTx("장애 전 1시간 안에 같은 리소스가 바뀌었습니다.", "The same resource changed in the hour before the incident."),
        missing: evTx("이 변경이 원인이라는 증거는 아직 없습니다.", "Nothing proves yet that this change was the cause.")
      };
    }

    /** Registered work or a maintenance period on the resource when the incident began. */
    function rcaWorkOf(w, i, ref, target) {
      var upkeep = w.kind === "maintenance";
      return {
        id: "work-" + i, before: true, name: target, change: upkeep ? evTx("점검 기간", "Maintenance period") : evTx("진행 중이던 작업", "Work in progress"),
        title: (upkeep ? evTx("점검 기간", "Maintenance period") : evTx("진행 중이던 작업", "Work in progress")) + " · " + (w.title || w.window_id),
        verdict: evTx("확인할 후보", "To be checked"), tone: "human", at: "", target: target, ref: ref, by: "", account: "",
        source: evTx("변경 캘린더 (" + w.window_id + ")", "Change calendar (" + w.window_id + ")"),
        basis: upkeep ? evTx("장애가 시작될 때 이 리소스는 등록된 점검 기간이었습니다.", "This resource was in a registered maintenance period when the incident began.")
          : evTx("장애가 시작될 때 이 리소스에서 등록된 작업이 진행 중이었습니다.", "Registered work was in progress on this resource when the incident began."),
        missing: evTx("이 작업이 원인이라는 증거는 아직 없습니다. 작업한 사람에게 먼저 확인하세요.", "Nothing proves yet that this work was the cause. Ask the person who did it first.")
      };
    }
    /** One case of the answer, in the words of the screen. */
    function rcaCaseOf(c, lastChangeAt) {
      var byRule = c.case_kind === "hypothesis";
      var changes = (c.matched_transitions || []).map(function (t, i) { return rcaChangeOf(t, "cause-" + i); });
      var hyps = c.matched_hypotheses || [];
      var h0 = hyps[0] || null;
      var ruleId = h0 ? String(h0.rule_id || "") : "";
      var words = incidentWords(c.title);
      var found = evFindingName(c.title, c.summary);
      var problem = (byRule && evRecordProblem("", ruleId)) || evIncidentTitle(c.title) || evRecordProblem("", ruleId) || (ruleId ? evNameOf((h0 || {}).rule_label_ko, ruleId) : "") || evTx("이름 없는 문제", "Unnamed problem");
      var ref = c.target_ref || (h0 || {}).target_ref || "";
      var many = found.target && / 외 \d+개$|^리소스 \d+개$/.test(found.target);
      var target = evTx(many ? found.target : "", "") || evRecordTarget(ref || found.target, c.target_short || (h0 || {}).target_short || found.target);
      var st = incidentStateWords(c.projected_state);
      var done = /^(?:resolved|closed)$/i.test(c.projected_state || "");
      var known = byRule || changes.length > 0 || hyps.length > 0;
      var seen = {};
      var excluded = (c.excluded_transitions || []).map(function (t, i) { return rcaChangeOf(t, "ex-live-" + i); }).filter(function (x) {
        var k = x.number || x.name + x.at;
        if (seen[k]) return false;
        seen[k] = seen[x.name + "|" + (parseIsoDateSafe(x.at) || 0)] = true;
        return true;
      });
      (c.competing_hypotheses || []).forEach(function (h, i) {
        if (h.verdict !== "refuted" || seen[String(h.subject_short || "") + "|" + (parseIsoDateSafe(h.observed_at) || 0)]) return;
        excluded.push(rcaChangeOf({ subject_short: h.subject_short, observed_at: h.observed_at }, "ex-ref-" + i));
      });
      var opened = c.opened_at || "";
      var before = known || byRule ? [] : (c.changes_before || []).map(rcaChangeBeforeOf);
      var work = known || byRule ? [] : (c.planned_work || []).map(function (w, i) { return rcaWorkOf(w, i, ref, target); });
      // Changes stopped arriving when the newest one of all resources is more than a day older than the incident.
      var stale = !!(lastChangeAt && opened && parseIsoDateSafe(opened) - parseIsoDateSafe(lastChangeAt) > 86400000);
      var why = known ? ""
        : before.length ? evTx("장애 전 1시간 안에 이 리소스가 바뀐 기록이 " + fmtNum(before.length) + "건 있습니다. 원인인지는 아직 확인되지 않았습니다.", evCount(before.length, "change") + " of this resource in the hour before the incident. It is not known yet whether this was the cause.")
        : work.length ? evTx("장애가 시작될 때 이 리소스에 등록된 작업이나 점검이 있었습니다. 원인인지는 아직 확인되지 않았습니다.", "Work or maintenance was registered for this resource when the incident began. It is not known yet whether this was the cause.")
        : lastChangeAt === null ? evTx("리소스 변경 기록을 읽지 못해 원인을 정하지 못했습니다.", "The cause is open, because the resource changes could not be read.")
        : !lastChangeAt ? evTx("리소스가 바뀐 기록이 없어 원인을 정하지 못했습니다.", "The cause is open, because no resource change was recorded.")
        : stale ? evTx("리소스 변경 기록이 " + evShortTime(lastChangeAt) + "까지만 있어 원인을 정하지 못했습니다.", "The cause is open, because the last recorded resource change is from " + evShortTime(lastChangeAt) + ".")
        : evTx("이 장애와 이어진 변경 기록이 없어 원인을 정하지 못했습니다.", "The cause is open, because no recorded change is tied to this incident.");
      var what = words ? evTx(words.what[0], words.what[1])
        : byRule ? evTx("규칙 점검에서 이 문제를 찾았습니다. 리소스는 바꾸지 않았습니다.", "A rule check found this problem. The resource was not changed.")
        : target ? evTx(target + "에서 찾은 문제입니다.", "This problem was found on " + target + ".") : evTx("점검에서 찾은 문제입니다.", "This problem was found by a check.");

      var candidates = changes.map(function (x) {
        return { id: x.id, title: x.name + " · " + x.change, verdict: evTx("근거 있음", "Has evidence"), tone: "live", at: x.at, target: x.name, ref: x.ref, basis: evTx("장애와 같은 추적 번호나 연결 관계를 가진 변경입니다.", "This change shares the tracking ID or a connection with the incident."), missing: "" };
      }).concat(hyps.map(function (h, i) {
        return {
          id: "hyp-" + i, title: evRecordProblem("", h.rule_id) || problem, verdict: evTx("규칙으로 확인", "Confirmed by a rule"), tone: "live", at: h.created_at || "", target: evRecordTarget(h.target_ref, h.target_short), ref: h.target_ref || "", rule: h.rule_id || "", seq: Number(h.seq || 0), agent: h.actor || "",
          basis: evTx("규칙 점검에서 기준을 지키지 않은 것으로 나왔습니다.", "The rule check showed that the rule is not met."), missing: ""
        };
      }));
      // Azure names its own side when it reports an outage. Any other incident has no candidate yet.
      candidates = candidates.concat(before, work);
      if (!known && words && words.cause) candidates.push({
        id: "open-0", title: evTx(words.cause[0], words.cause[1]), verdict: evTx("근거 부족", "Not enough evidence"), tone: "human", at: "", target: target, ref: ref,
        basis: evTx("Azure가 계획된 작업이 아니라고 알렸습니다.", "Azure said that it was not planned maintenance."), missing: evTx("더 자세한 이유는 알리지 않았습니다.", "It gave no further reason.")
      });

      var events = changes.slice(0, 4).map(function (x) { return { at: x.at, title: x.name, text: x.change, node: x.id }; });
      before.forEach(function (x) { events.push({ at: x.at, title: evTx("장애 전 변경", "Change before the incident"), text: x.title, node: x.id }); });
      if (opened) events.push({ at: opened, title: byRule ? evTx("규칙 점검에서 문제 확인", "Problem found by a rule check") : evTx("장애 등록", "Incident opened"), text: problem, node: "fail" });
      // A state that was written together with the incident says nothing new.
      var sameMinute = Math.abs((parseIsoDateSafe(c.state_at) || 0) - (parseIsoDateSafe(opened) || 0)) < 60000;
      if (c.state_at && !(sameMinute && !done) && c.state_at !== opened && !byRule) events.push({ at: c.state_at, title: done ? evTx("장애 종료", "Incident closed") : evTx("마지막 상태 기록", "Last state record"), text: evTx(st[0], st[1]), node: "fail" });
      events.sort(function (a, b) { return (parseIsoDateSafe(a.at) || 0) - (parseIsoDateSafe(b.at) || 0); });

      var gate = {};
      (c.causal_gates || []).forEach(function (g) { gate[g.key] = g.status; });
      var gateOf = function (key, title, yes, no) {
        var ok = gate[key] === "met";
        return { key: key, title: title, ok: ok, status: ok ? evTx("확인", "Confirmed") : gate[key] === "unmet" || key === "exclusion" ? evTx("없음", "None") : evTx("확인 못 함", "Not known"), text: ok ? yes : no };
      };
      var blast = c.blast_radius || {};
      var num = function (v) { return typeof v === "number" ? v : null; };
      return {
        id: c.case_id || c.correlation_id || "", byRule: byRule, corr: c.correlation_id || "",
        incidentId: c.canonical_incident_id || "", incidentNumber: byRule ? "" : (c.canonical_incident_number || c.case_id || ""),
        known: known, done: done, name: problem, target: target, ref: ref, recordedTitle: c.title || "",
        title: problem + (target ? " · " + target : ""),
        severityRaw: byRule ? String((h0 || {}).severity || "") : String(c.projected_severity || ""), statusRaw: known ? "grounded" : "abstained", actorRaw: c.actor || (h0 || {}).actor || "",
        state: { text: byRule ? evTx("규칙 점검 기록", "Rule check record") : evTx(st[0], st[1]), tone: byRule ? "neutral" : st[2] },
        badge: byRule ? { text: evTx("규칙 위반 확인", "Rule not met"), tone: "sre" } : known ? { text: evTx("원인 확인", "Cause found"), tone: "live" } : { text: evTx("원인 미확정", "Cause open"), tone: "human" },
        openedAt: opened, stateAt: c.state_at || "", repeat: Number(c.repeat_count || 0), history: Number(c.history_count || 0), ruleId: ruleId,
        what: what, why: why, lastChangeAt: lastChangeAt, stale: stale,
        changes: changes, before: before, candidates: candidates, excluded: excluded, events: events,
        gates: [
          gateOf("temporal", evTx("시간 순서", "Order in time"), evTx("문제보다 먼저 일어난 변경이 있습니다.", "A change happened before the problem."), byRule ? evTx("점검 시점의 상태만 기록되어 있습니다.", "Only the state at the time of the check is recorded.") : evTx("문제 앞에 일어난 변경 기록이 없습니다.", "No change before the problem is recorded.")),
          gateOf("topology", evTx("연결 관계", "Connection"), evTx("바뀐 리소스와 대상이 이어져 있습니다.", "The changed resource and the target are connected."), byRule ? evTx("어느 리소스인지 기록되지 않았습니다.", "The record does not name the resource.") : evTx("이어진 리소스의 변경을 찾지 못했습니다.", "No change on a connected resource was found.")),
          gateOf("evidence", evTx("기록 근거", "Evidence"), byRule ? evTx("규칙 점검 기록이 남아 있습니다.", "The rule check is on record.") : evTx("이 장애와 직접 이어진 기록이 있습니다.", "A record is tied directly to the incident."), evTx("이 장애와 직접 이어진 기록이 없습니다.", "No record is tied directly to the incident.")),
          gateOf("exclusion", evTx("무관한 신호 제외", "Unrelated signals left out"), evTx("무관한 변경 " + fmtNum(excluded.length) + "건을 뺐습니다.", evCount(excluded.length, "unrelated change") + " left out."), evTx("원인에서 뺀 변경이 없습니다.", "No change was left out."))
        ],
        blast: { direct: num(blast.direct_affected_count), resources: num(blast.snapshot_resources), links: num(blast.snapshot_links) },
        // The changes before the incident are possible causes above, and no evidence.
        citations: (c.evidence_citations || []).filter(function (ci) { return ci.source_tag !== "사건 전 변경"; }).map(function (ci) {
          var seq = Number(ci.audit_seq || ci.auditSeq || 0);
          return { tab: ci.tab || "audit", seq: seq, href: ci.href || "", at: ci.timestamp || "", title: byRule ? evTx("규칙 점검: ", "Rule check: ") + problem : (evIncidentTitle(String(ci.title || "").replace(/\s*\([a-z_]+(?:\.[a-z_]+)+\)$/, "")) || evTx("근거 기록", "Evidence record")), sub: ci.tab === "trace" ? evTx("실행 추적", "Execution trace") : seq ? evTx("감사 기록 #" + seq, "Audit record #" + seq) : evTx("연결된 기록", "Linked record") };
        }),
        hil: (c.linked_hil || []).map(function (h) {
          return { title: evNameOf(h.rule_label_ko || h.ruleLabelKo || "", h.rule_id || "approval") || evTx("승인 대기", "Waiting for approval"), sub: [evNameOf(h.action_label_ko || h.actionLabelKo || "", h.action_type || ""), h.target ? evRecordTarget(h.target, "") : ""].filter(Boolean).join(" · ") };
        }),
        steps: rcaSteps({ words: words, done: done, byRule: byRule, known: known, before: before, stale: stale, lastChangeAt: lastChangeAt })
      };
    }

    function rcaSteps(o) {
      if (o.byRule) return [evTx("규칙 화면에서 기준과 고치는 방법을 확인하세요.", "See the rule and how to meet it on the rules screen.")];
      var out = [];
      if (o.done) out.push(evTx("이 장애는 끝났습니다. 멈춘 동안 실패한 작업이 있으면 다시 실행하세요.", "This incident is over. Rerun any work that failed meanwhile."));
      else out.push(o.words ? evTx(o.words.next[0], o.words.next[1]) : evTx("대상 리소스의 지금 상태와 최근에 바꾼 설정을 확인하세요.", "Check the present state of the resource and its latest changes."));
      if (o.before.length) out.push(evTx("장애 직전에 바뀐 내용이 예정된 작업이었는지 확인하세요.", "Check whether the change just before the incident was planned."));
      else if (!o.known && (o.stale || !o.lastChangeAt)) out.push(evTx("리소스 변경 기록이 계속 들어오는지 확인하세요. 기록이 있어야 다음 장애의 원인을 찾을 수 있습니다.", "Check that resource changes still arrive. FDAI needs them to find the cause of the next incident."));
      else if (!o.known) out.push(evTx("장애 앞뒤로 배포나 설정 변경이 있었는지 확인하세요.", "Check whether a deployment or a setting changed around that time."));
      return out;
    }

    function hydrateRcaFromLive(d, fromPulse) {
      var data = d.data || {};
      var list = Array.isArray(data.cases) ? data.cases.slice() : [];
      var changes = Array.isArray(data.transitions) ? data.transitions : [];
      var hyps = Array.isArray(data.recent_hypotheses) ? data.recent_hypotheses : [];
      if (!list.some(function (c) { return c.case_kind === "hypothesis"; })) {
        // An older server sends rule findings apart from the cases. The same finding is shown once.
        var corrs = {}, byKey = {};
        list.forEach(function (c) { corrs[c.correlation_id || ""] = true; });
        hyps.forEach(function (h) {
          var key = (h.rule_id || "") + "|" + (h.target_short || "");
          if (h.correlation_id && corrs[h.correlation_id]) return;
          if (byKey[key]) { byKey[key].repeat_count += 1; return; }
          byKey[key] = { case_id: "HYP-" + (h.seq || 0), case_kind: "hypothesis", correlation_id: h.correlation_id, opened_at: h.created_at, actor: h.actor, repeat_count: 1, matched_hypotheses: [h], target_ref: h.target_ref, target_short: h.target_short, excluded_transitions: changes.slice(0, 3), causal_gates: [{ key: "evidence", status: "met" }, { key: "exclusion", status: "met" }], evidence_citations: [{ tab: "audit", audit_seq: h.seq, timestamp: h.created_at }] };
          list.push(byKey[key]);
        });
      }
      // null: the time could not be read. "": nothing was ever recorded.
      var last = (data.summary || {}).latest_change_at;
      if (last === undefined) last = changes.map(pickEventTimestamp).filter(function (t) { return parseIsoDateSafe(t); }).sort(function (a, b) { return parseIsoDateSafe(b) - parseIsoDateSafe(a); })[0] || "";
      rcaAnswer = d;
      liveHydrationFlags.rca = true;
      livePanelStatus.rca = "measured";
      var rank = { critical: 0, high: 1, medium: 2, low: 3 };
      var cases = list.map(function (c) { return rcaCaseOf(c, last); }).filter(function (c) { return c.id; });
      // Open problems first, then the most serious, then the newest.
      cases.sort(function (a, b) {
        var open = function (c) { return c.byRule || c.done ? 1 : 0; };
        var lvl = function (c) { var r = rank[c.severityRaw.toLowerCase()]; return r === undefined ? 4 : r; };
        return open(a) - open(b) || (open(a) ? 0 : lvl(a) - lvl(b)) || (parseIsoDateSafe(b.openedAt) || 0) - (parseIsoDateSafe(a.openedAt) || 0);
      });
      RCA_CASES = {};
      cases.forEach(function (c) { RCA_CASES[c.id] = c; });
      if (!RCA_CASES[rcaState.caseId]) rcaState.caseId = (cases[0] || {}).id || "";
      renderRca();
      if (!fromPulse || rcaStudies === false) loadRcaStudies();
      if (fromPulse) shimmerPulse(document.getElementById("evRcaFigureCases"), 1200);
      else applyDeepLinkForPanel("rca");
    }

    function rcaHay(c) {
      return [c.id, c.title, c.target, c.corr, c.incidentId, c.recordedTitle, c.ruleId, c.state.text, c.badge.text].join(" ").toLowerCase();
    }
    function rcaInFilter(c, chip) {
      return chip === "all" || (chip === "grounded" && c.known) || (chip === "abstained" && !c.known) || (chip === "hypothesis" && c.byRule);
    }
    function rcaList() { return Object.keys(RCA_CASES).map(function (k) { return RCA_CASES[k]; }); }

    /** The case that a link names by case number, tracking ID or incident id, or null. */
    function rcaFindCase(value) {
      var v = String(value || "").trim().toLowerCase();
      return v ? rcaList().find(function (c) { return [c.id, c.corr, c.incidentId, c.incidentNumber].some(function (x) { return x && String(x).toLowerCase() === v; }); }) || null : null;
    }
    function findRcaCaseForCorr(corr) { return (rcaFindCase(corr) || {}).id || ""; }
    function openRcaForCorr(corr) {
      if (window.fdaiIsPanelDisabled?.("rca")) return;
      var hit = rcaFindCase(corr);
      if (hit) rcaShow(hit.id);
      jumpToTab("rca");
      if (hit || corr) setUrlSelectedItem("rca:" + (hit ? hit.id : corr));
    }
    /** Chooses a case. Filters that would hide it are cleared. */
    function rcaShow(id) {
      var c = RCA_CASES[id];
      if (!c) return;
      rcaState.caseId = id;
      if (!rcaInFilter(c, rcaState.filter)) rcaState.filter = "all";
      if (rcaState.q && rcaHay(c).indexOf(rcaState.q.trim().toLowerCase()) === -1) {
        rcaState.q = "";
        document.getElementById("evRcaCaseSearch").value = "";
      }
      renderRca();
    }
    function selectRcaCase(id) {
      evShowCase("evRcaState");
      rcaState.caseId = id;
      setPanelDeepLinkNotice("rca", null);
      setUrlSelectedItem("rca:" + id);
      syncEvidenceUrlParams({ node: null });
      safePushActivity({ panel: "rca", action: "rca.case_selected", title: id });
      renderRca();
    }

    function jumpFromRcaToAudit(corr, auditSeq) {
      evCloseDrawer();
      resetAuditFilters(true);
      if (auditSeq) {
        auditState.selectedSeq = auditSeq;
        setAuditDrawerOpen(true);
        jumpToTab("audit", { itemId: "audit:" + auditSeq });
        applyDeepLinkForPanel("audit", "audit:" + auditSeq);
        return;
      }
      if (corr) {
        auditState.corr = corr;
        fetchLiveAudit({ append: false, correlationId: corr });
        showToast(evTx("이 일의 감사 기록만 보여 줍니다.", "Showing only the audit records of this case."));
      }
      jumpToTab("audit");
    }

    function renderRcaCases() {
      var parts = window.FdaiParts;
      var host = document.getElementById("evRcaCaseList");
      var status = livePanelStatus.rca;
      var all = rcaList();
      document.getElementById("evRcaCaseCount").textContent = status === "measured" ? evTx(fmtNum(all.length) + "건", fmtNum(all.length)) : "";
      var names = { all: evTx("전체", "All"), grounded: evTx("원인 확인", "Cause found"), abstained: evTx("원인 미확정", "Cause open"), hypothesis: evTx("규칙 위반", "Rule not met") };
      document.getElementById("evRcaCaseChips").replaceChildren(parts.chips({
        label: evTx("분석한 일 거르기", "Filter cases"),
        items: RCA_CHIPS.map(function (id) { return { key: id, label: names[id], count: status === "measured" ? all.filter(function (c) { return rcaInFilter(c, id); }).length : null }; }),
        active: rcaState.filter,
        onChange: function (id) { rcaState.filter = id; syncEvidenceUrlParams({ filter: id === "all" ? null : id }); host.replaceChildren(); renderRcaCases(); }
      }));
      if (status === "loading" || !status) { host.replaceChildren(parts.loading(6)); return; }
      if (status === "not-measured") { host.replaceChildren(parts.state("unavailable", { title: evTx("목록을 불러오지 못했습니다", "The list could not be loaded") })); return; }
      var q = rcaState.q.trim().toLowerCase();
      var shown = all.filter(function (c) { return rcaInFilter(c, rcaState.filter) && (!q || rcaHay(c).indexOf(q) !== -1); });
      if (!shown.length && all.length) {
        host.replaceChildren(parts.state("empty", { title: evTx("조건에 맞는 일이 없습니다", "No case matches") }), parts.button({ label: evTx("전체 보기", "Show all"), onClick: function () {
          rcaState.q = "";
          rcaState.filter = "all";
          document.getElementById("evRcaCaseSearch").value = "";
          syncEvidenceUrlParams({ q: null, filter: null });
          renderRcaCases();
        } }));
        return;
      }
      evCaseList(host, shown.map(function (c) {
        return { id: c.id, title: c.name, sub: [c.target, c.state.text].filter(Boolean).join(" · "), end: evShortTime(c.openedAt), badge: c.known ? parts.badge(c.badge.text, c.badge.tone) : undefined, onOpen: function () { selectRcaCase(c.id); } };
      }), rcaState.caseId, evTx("분석한 장애가 없습니다", "No incident was analysed"));
    }

    function renderRca() {
      if (window.fdaiTip) window.fdaiTip.hide();
      if (!window.FdaiParts) { document.addEventListener("DOMContentLoaded", renderRca, { once: true }); return; }
      var parts = window.FdaiParts;
      var status = livePanelStatus.rca;
      setPanelBusy("rca", status === "loading");
      renderRcaCases();
      var stateBox = document.getElementById("evRcaState");
      var body = document.getElementById("evRcaBody");
      var c = status === "measured" ? RCA_CASES[rcaState.caseId] : null;
      stateBox.hidden = !!c;
      body.hidden = !c;
      var all = rcaList();
      if (status === "measured") {
        var n = all.filter(function (x) { return x.known; }).length;
        setTraceFigure("evRcaStatDone", evTx(fmtNum(all.length) + "건", fmtNum(all.length)), evTx("장애 " + fmtNum(all.filter(function (x) { return !x.byRule; }).length) + "건, 규칙 위반 " + fmtNum(all.filter(function (x) { return x.byRule; }).length) + "건", evCount(all.filter(function (x) { return !x.byRule; }).length, "incident") + ", " + evCount(all.filter(function (x) { return x.byRule; }).length, "rule finding")));
        setTraceFigure("evRcaStatRate", evTx(fmtNum(n) + "건", fmtNum(n)), all.length ? evTx("전체의 " + Math.round((n / all.length) * 100) + "%", Math.round((n / all.length) * 100) + "% of all") : "");
      } else {
        ["evRcaStatDone", "evRcaStatRate"].forEach(function (id) {
          setTraceFigure(id, status === "not-measured" ? evTx("미측정", "Not measured") : "-", status === "not-measured" ? "" : evTx("불러오는 중", "Loading"));
        });
      }
      renderRcaMeasures();
      if (!c) {
        stateBox.replaceChildren(status === "not-measured"
          ? parts.state("error", { title: evTx("원인 분석을 불러오지 못했습니다", "The analysis could not be loaded"), text: evTx("FDAI 서버에 연결할 수 없습니다. 기록이 사라진 것은 아닙니다. 잠시 후 다시 시도해 주세요.", "FDAI cannot be reached. The records are not lost. Please try again in a moment."), onRetry: function () { hydrateEvidencePanel("rca"); } })
          : status === "measured" ? parts.state("empty", { title: evTx("분석한 장애가 없습니다", "No incident was analysed"), text: evTx("장애가 생기면 언제 무엇이 바뀌었는지 비교해 여기에 보여 줍니다.", "When an incident opens, FDAI compares what changed and shows it here.") }) : parts.loading(7));
        return;
      }
      renderRcaCase(c, parts);
    }

    function renderRcaCase(c, parts) {
      var el = function (id) { return document.getElementById(id); };
      var fill = function (id, nodes) { var h = el(id); h.replaceChildren.apply(h, nodes.filter(Boolean)); };
      el("evRcaTitle").textContent = c.name;
      el("evRcaSub").textContent = [c.incidentNumber, evShortTime(c.openedAt)].filter(Boolean).join(" · ");
      fill("evRcaBadges", [rcaStudyCause(c) ? parts.badge(evTx("원인 유력", "Likely cause"), "human") : parts.badge(c.badge.text, c.badge.tone), c.byRule ? null : parts.badge(c.state.text, c.state.tone), c.severityRaw ? parts.severity(c.severityRaw) : null]);
      fill("evRcaTarget", [c.target ? parts.resource({ name: c.target, ref: c.ref, type: rcaType(c.ref) }) : null]);
      fill("evRcaCorrChipHost", [c.corr ? makeCopyChip(evTx("추적 번호", "Tracking ID"), c.corr, evTx("추적 번호를 복사했습니다.", "The tracking ID was copied.")) : null]);
      var likely = rcaStudyCause(c);
      el("evRcaSummary").textContent = [c.what, likely ? evTx("기록만으로는 원인이 정해지지 않았고, AI 조사에서 유력한 원인을 찾았습니다.", "The records alone do not prove the cause, and the AI found a likely one.") : c.why].filter(Boolean).join(" ");

      renderRcaStudy(c, parts);
      fill("evRcaFlow", rcaNodes(c).map(function (n) {
        return mk("li", { className: "rca-node tone-" + n.tone }, [mk("button", { type: "button", "data-rca-node": n.id, onClick: function () { openRcaItem(n.id, this); } }, [
          mk("small", { text: n.role }), mk("strong", { text: n.title }), mk("span", { text: n.text })
        ])]);
      }));
      fill("evRcaSteps", c.steps.map(function (s) { return mk("li", { text: s }); }));
      fill("evRcaLinkedHil", c.hil.slice(0, 3).map(function (h) { return parts.row({ badge: parts.badge(evTx("승인 대기", "Waiting for approval"), "human"), title: h.title, sub: h.sub, href: window.fdaiIsPanelDisabled?.("hil-queue") ? undefined : buildPanelItemUrl("hil-queue", "") }); }));
      fill("evRcaActions", rcaLinks(c).map(function (l, i) { return parts.button({ label: l.label, href: l.href, onClick: l.onClick, kind: i ? "normal" : "main" }); }).concat([
        mk("button", { type: "button", className: "cs-btn is-quiet", "data-open-chat-context": "", "data-action-surface": "chat", text: evTx("AI에게 물어보기", "Ask the AI") })
      ]));
      fill("evRcaGates", c.gates.map(function (g) {
        return mk("li", { className: g.ok ? "is-ok" : "" }, [mk("strong", { text: g.title }), mk("em", { text: g.status }), mk("span", { text: g.text })]);
      }));
      fill("evRcaTimeline", [parts.list(c.events.map(function (e) {
        return { title: e.title, sub: e.text, end: evShortTime(e.at), onOpen: function () { openRcaItem(e.node, this); } };
      }), { empty: evTx("시각이 남은 기록이 없습니다", "No record has a time") })]);
      fill("evRcaHyps", [parts.list(c.candidates.map(function (h) {
        return { badge: parts.badge(h.verdict, h.tone), title: h.title, sub: h.basis, end: h.at ? evShortTime(h.at) : evTx("근거 시각 없음", "No evidence time"), onOpen: function () { openRcaItem(h.id, this); } };
      }), { empty: evTx("기록으로 뒷받침되는 원인 후보가 없습니다", "No possible cause is backed by a record") })]);
      fill("evRcaImpact", rcaImpact(c).map(function (f) { return mk("div", null, [mk("dt", { text: f[0] }), mk("dd", { text: f[1] || evTx("확인 못 함", "Not known"), title: f[1] ? null : f[2] })]); }));
      fill("evRcaCitations", [parts.list(c.citations.map(function (ci) {
        return { title: ci.title, sub: ci.sub, end: ci.at ? evShortTime(ci.at) : "", href: ci.href ? safeInternalHref(ci.href) : undefined, onOpen: ci.href ? undefined : function () {
          if (ci.tab === "trace" && c.corr) openTraceForCorr(c.corr);
          else jumpFromRcaToAudit(c.corr, ci.seq || null);
        } };
      }), { empty: evTx("이 일에 연결된 근거 기록이 없습니다", "No evidence record is linked") })]);
      el("evRcaExcludedCount").textContent = evTx(fmtNum(c.excluded.length) + "건", fmtNum(c.excluded.length));
      var toggle = el("evRcaToggleExcluded");
      toggle.textContent = rcaState.showExcluded ? evTx("숨기기", "Hide") : evTx("보기", "Show");
      toggle.setAttribute("aria-expanded", String(rcaState.showExcluded));
      toggle.setAttribute("aria-label", rcaState.showExcluded ? evTx("원인에서 뺀 신호 숨기기", "Hide signals that were left out") : evTx("원인에서 뺀 신호 보기", "Show signals that were left out"));
      el("evRcaExcluded").hidden = !rcaState.showExcluded;
      fill("evRcaExcluded", rcaState.showExcluded ? [parts.list(c.excluded.map(function (x) {
        return { title: x.name, sub: x.change || x.source, end: evShortTime(x.at), onOpen: function () { openRcaItem(x.id, this); } };
      }), { page: 5, empty: evTx("원인에서 뺀 신호가 없습니다", "No signal was left out") })] : []);
      fill("evRcaTracking", rcaRefs(c).filter(function (r) { return r[1]; }).map(function (r) { return mk("div", null, [mk("dt", { text: r[0] }), mk("dd", null, [mk("code", { text: r[1] })])]); }));
    }

    /** Why no time of a last change can be shown. */
    function rcaNoChange(at) {
      return at === null ? evTx("지금은 읽지 못했습니다", "It could not be read now") : evTx("변경 기록이 하나도 없습니다", "No change was ever recorded");
    }

    function rcaType(ref) { return (String(ref || "").match(/\/providers\/([^/]+\/[^/]+)\//i) || [])[1] || ""; }

    /** Cause, spread and result. A part without a record says that it is not known. */
    function rcaNodes(c) {
      var first = c.changes[0], likely = rcaStudyCause(c);
      return [
        likely ? { id: "root", role: evTx("원인", "Cause"), title: likely.cause, text: evTx("AI 조사 결과, 확인 필요", "Found by the AI, to be checked"), tone: "human" } :
        first ? { id: "root", role: evTx("원인", "Cause"), title: first.name, text: first.change, tone: "sre" }
          : c.known ? { id: "root", role: evTx("원인", "Cause"), title: c.candidates[0].title, text: evTx("규칙 점검에서 확인", "Found by a rule check"), tone: "sre" }
          : { id: "root", role: evTx("원인", "Cause"), title: evTx("아직 모름", "Not known yet"), text: c.before.length ? evTx("확인할 변경 " + fmtNum(c.before.length) + "건", evCount(c.before.length, "change") + " to check") : evTx("이어진 변경 기록 없음", "No related change recorded"), tone: "unknown" },
        first ? { id: "prop", role: evTx("퍼진 경로", "Spread"), title: evTx("연결된 리소스", "Connected resource"), text: evTx("변경 " + fmtNum(c.changes.length) + "건이 이어짐", evCount(c.changes.length, "change") + " tied to it"), tone: "sre" }
          : { id: "prop", role: evTx("퍼진 경로", "Spread"), title: c.byRule ? evTx("다른 리소스로 퍼지지 않음", "No spread to others") : evTx("확인 못 함", "Not known"), text: c.byRule ? evTx("설정 점검 결과", "Result of a settings check") : evTx("원인을 알아야 정할 수 있음", "Needs the cause first"), tone: "unknown" },
        { id: "fail", role: evTx("결과", "Result"), title: c.name, text: [c.target, c.state.text].filter(Boolean).join(" · "), tone: c.done ? "live" : c.byRule ? "neutral" : "sec" }
      ];
    }

    function rcaImpact(c) {
      return [
        [evTx("대상", "Resource"), c.target, evTx("기록에 리소스 이름이 없습니다.", "The record does not name a resource.")],
        [evTx("함께 영향받은 리소스", "Other resources affected"), c.blast.direct === null ? "" : evTx(fmtNum(c.blast.direct) + "개", fmtNum(c.blast.direct)), evTx("원인이 확인되지 않아 셀 수 없습니다.", "It cannot be counted while the cause is open.")],
        [evTx("비교한 리소스", "Resources compared"), c.blast.resources === null ? "" : evTx(fmtNum(c.blast.resources) + "개", fmtNum(c.blast.resources)), evTx("비교한 수가 기록되지 않았습니다.", "The number was not recorded.")],
        [evTx("비교한 연결 관계", "Connections compared"), c.blast.links === null ? "" : evTx(fmtNum(c.blast.links) + "개", fmtNum(c.blast.links)), evTx("비교한 수가 기록되지 않았습니다.", "The number was not recorded.")]
      ];
    }

    function rcaRefs(c) {
      return [
        [evTx("분석 번호", "Case"), c.id], [evTx("장애 원본 번호", "Incident id"), c.incidentId], [evTx("추적 번호", "Tracking ID"), c.corr],
        [evTx("규칙 번호", "Rule id"), c.ruleId], [evTx("대상 원본", "Resource reference"), c.ref], [evTx("기록된 제목", "Title as recorded"), c.recordedTitle]
      ];
    }

    function rcaLinks(c) {
      var off = function (id) { return !!window.fdaiIsPanelDisabled?.(id); };
      var out = [];
      if (!c.byRule && !off("incidents")) out.push({ label: evTx("장애 대응 보기", "Open the incident"), href: buildPanelItemUrl("incidents", c.incidentId || c.id) });
      if (c.byRule && !off("rules")) out.push({ label: evTx("규칙 보기", "Open the rule"), href: "/governance/rules" + (c.ruleId ? "?q=" + encodeURIComponent(c.ruleId) : "") });
      if (!off("audit")) out.push({ label: evTx("감사 기록 보기", "Open audit records"), onClick: function () { var seq = c.byRule && c.candidates[0].seq; jumpFromRcaToAudit(c.corr, seq || null); } });
      if (c.corr && !off("trace")) out.push({ label: evTx("처리 단계 보기", "Open the trace"), onClick: function () { evCloseDrawer(); openTraceForCorr(c.corr); } });
      return out;
    }

    /* ----- drawers ----- */
    function onRcaDrawerClosed() {
      rcaNode = "";
      if (activeEvidencePanelId() === "rca") syncEvidenceUrlParams({ node: null });
    }

    /** Opens cause, spread, result, a possible cause or a signal that was left out of the chosen case. */
    function openRcaItem(id, trigger) {
      var c = RCA_CASES[rcaState.caseId];
      var view = c && rcaItemView(c, String(id || "").toLowerCase());
      if (!view) return false;
      if (/^ex-/.test(view.node) && !rcaState.showExcluded) { rcaState.showExcluded = true; renderRca(); }
      rcaNode = view.node;
      view.id = "rca:" + c.id;
      view.refs = (view.refs || []).concat(rcaRefs(c));
      view.context = {
        entity_kind: c.incidentNumber ? "incident" : "policy_evaluation", entity_id: c.incidentNumber || "rca:" + c.id,
        actor: c.actorRaw, observed_at: c.openedAt, raw_reason: view.summary
      };
      evOpenDrawer("rca", view, trigger || true);
      setUrlSelectedItem("rca:" + c.id, { extraParams: { node: view.node } });
      return true;
    }

    /** The question of a rule violation. It has no incident, and its number is not on the screen. */
    function rcaRuleQuestion(c) {
      return evTx("규칙 점검에서 찾은 '" + c.title + "'에 대해 쉽게 설명해 줘. 이 기준이 무엇을 요구하는지, 지금 어기고 있는 리소스가 무엇인지, 어떻게 고치는지 알려 줘.",
        "Explain the finding '" + c.title + "' of the rule check in simple words. Say what the rule requires, which resources violate it now, and how to fix them.");
    }

    function rcaItemView(c, id) {
      var when = function (iso) { return iso ? safeFormatTimezone(iso, "full") : ""; };
      var target = c.target ? [{ name: c.target, ref: c.ref, type: rcaType(c.ref), sub: auditTargetGroup(c.ref) }] : [];
      var next = { text: c.steps[0], steps: c.steps.slice(1), links: rcaLinks(c) };
      var ask = function (what) { return c.byRule ? rcaRuleQuestion(c) : evTx("원인 분석 " + c.id + " (" + c.title + ")에서 " + what + "에 대해 쉽게 설명하고, 무엇을 더 확인하면 좋은지 알려 줘.", "In root cause analysis " + c.id + " (" + c.title + "), explain " + what + " in simple words and say what else to check."); };
      var chain = rcaNodes(c);
      var flow = function (at) { return chain.map(function (n) { return { title: n.role + ": " + n.title, text: n.text, current: n.id === at }; }); };
      var cand = c.candidates.find(function (h) { return h.id === id; });
      if (id === "root" && c.known) cand = c.candidates[0];
      if (cand && cand.before) {
        var lead = c.openedAt && cand.at ? parseIsoDateSafe(c.openedAt) - parseIsoDateSafe(cand.at) : 0;
        return {
          node: cand.id, title: cand.title, badge: { text: cand.verdict, tone: cand.tone }, meta: evTx("원인 후보", "Possible cause"),
          summary: cand.basis + " " + cand.missing,
          targets: [{ name: cand.target, ref: cand.ref, type: rcaType(cand.ref), sub: auditTargetGroup(cand.ref) }],
          facts: [
            [evTx("바뀐 내용", "Change"), cand.change],
            [evTx("바뀐 시각", "Changed at"), when(cand.at), evTx("시각이 남아 있지 않습니다", "No time was recorded")],
            [evTx("바꾼 쪽", "Changed by"), rcaChangedBy(cand.by), evTx("Azure가 알려 주지 않았습니다", "Azure did not say")],
            [evTx("장애와의 시간 차이", "Distance to the incident"), lead > 0 ? evTx(evDuration(lead) + " 전", evDuration(lead) + " before") : lead === 0 && cand.at ? evTx("같은 시각", "At the same time") : ""],
            [evTx("알려 준 곳", "Reported by"), cand.source]
          ],
          flow: flow("root"),
          next: { text: evTx("이 변경이 예정된 작업이었는지 바꾼 쪽에 확인하세요. 아니라면 되돌릴 수 있는지 보세요.", "Ask whoever changed it whether it was planned. If not, see whether it can be undone."), links: rcaLinks(c) },
          refs: [[evTx("바뀐 리소스 원본", "Changed resource reference"), cand.ref], [evTx("바꾼 계정", "Account that made the change"), cand.account]],
          ask: ask(evTx("장애 전에 일어난 변경 '" + cand.title + "'", "the change before the incident '" + cand.title + "'"))
        };
      }
      if (cand) {
        return {
          node: id === "root" ? "root" : cand.id, title: cand.title, badge: { text: cand.verdict, tone: cand.tone },
          meta: id === "root" ? evTx("원인", "Cause") : evTx("원인 후보", "Possible cause"),
          summary: cand.basis + (cand.missing ? " " + cand.missing : ""),
          targets: cand.target ? [{ name: cand.target, ref: cand.ref, type: rcaType(cand.ref), sub: auditTargetGroup(cand.ref) }] : [],
          facts: [
            [evTx("판단", "Judgement"), cand.verdict],
            [evTx("근거 시각", "Evidence time"), when(cand.at), evTx("이 후보에는 근거 시각이 남아 있지 않습니다", "This candidate has no evidence time")],
            [evTx("심각도", "Severity"), cand.rule || !c.severityRaw ? evSeverityText(c.byRule ? c.severityRaw : "") : evSeverityText(c.severityRaw), evTx("원인 기록에는 심각도가 없습니다", "The cause record holds no severity")],
            [evTx("적용한 규칙", "Rule"), cand.rule ? evNameOf(opsRuleNameKo(cand.rule), cand.rule) : "", evTx("규칙으로 찾은 후보가 아닙니다", "No rule found this candidate")],
            [evTx("기록한 에이전트", "Recorded by"), cand.agent || c.actorRaw ? evAgentText(cand.agent || c.actorRaw) : ""]
          ].concat(c.repeat > 1 && cand.rule ? [[evTx("같은 결과", "Same result"), evTx(fmtNum(c.repeat) + "번 반복", fmtNum(c.repeat) + " times")]] : []),
          flow: flow("root"), next: next,
          refs: cand.seq ? [[evTx("감사 기록 번호", "Audit record"), "#" + cand.seq]] : [],
          ask: ask(evTx("이 원인 후보 '" + cand.title + "'", "the possible cause '" + cand.title + "'"))
        };
      }
      if (id === "root") {
        return {
          node: "root", title: evTx("원인을 아직 모름", "Cause not known yet"), badge: c.badge, meta: c.title, summary: c.why, targets: target,
          facts: [
            [evTx("장애가 난 시각", "Incident time"), when(c.openedAt)],
            [evTx("이어진 변경 기록", "Related changes"), evTx("0건", "0")],
            [evTx("확인할 변경", "Changes to check"), evTx(fmtNum(c.before.length) + "건", fmtNum(c.before.length))],
            [evTx("마지막 변경 기록 (모든 리소스)", "Last recorded change (all resources)"), when(c.lastChangeAt), rcaNoChange(c.lastChangeAt)],
            [evTx("원인에서 뺀 신호", "Signals left out"), evTx(fmtNum(c.excluded.length) + "건", fmtNum(c.excluded.length))]
          ],
          sections: c.before.length ? [{ title: evTx("장애 전 1시간 안의 변경", "Changes in the hour before"), list: c.before.map(function (x) { return { name: x.title, sub: [rcaChangedBy(x.by), evShortTime(x.at)].filter(Boolean).join(" · "), onOpen: function () { openRcaItem(x.id); } }; }) }] : [],
          flow: flow("root"), next: next, ask: ask(evTx("원인을 정하지 못한 이유", "why the cause is open"))
        };
      }
      if (id === "prop") {
        return {
          node: "prop", title: evTx("퍼진 경로", "Spread"), badge: { text: chain[1].title, tone: c.changes.length ? "sre" : "neutral" }, meta: c.title,
          summary: c.changes.length ? evTx("바뀐 리소스와 이 장애의 대상이 이어져 있습니다.", "The changed resource is connected to the target of this incident.")
            : c.byRule ? evTx("설정이 기준에 맞는지 본 점검이라 다른 리소스로 퍼지는 문제가 아닙니다.", "This check looked at settings, so the problem does not spread to other resources.")
            : evTx("원인이 되는 변경을 찾지 못해 어디서 퍼졌는지 정하지 않았습니다. 추측은 보여 주지 않습니다.", "No change was found that could be the cause, so the way it spread is open. FDAI does not guess."),
          targets: target, facts: rcaImpact(c).slice(1),
          sections: c.changes.length ? [{ title: evTx("이어진 변경", "Related changes"), list: c.changes.map(function (x) { return { name: x.name, sub: x.change + " · " + evShortTime(x.at), onOpen: function () { openRcaItem(x.id); } }; }) }] : [],
          flow: flow("prop"), next: next, ask: ask(evTx("문제가 퍼진 경로", "how the problem spread"))
        };
      }
      if (id === "fail") {
        return {
          node: "fail", title: c.name, badge: { text: c.state.text, tone: c.state.tone }, meta: evTx("결과", "Result") + (c.incidentNumber ? " · " + c.incidentNumber : ""), summary: c.what, targets: target,
          facts: [
            [evTx("심각도", "Severity"), evSeverityText(c.severityRaw), evTx("규칙 점검 기록에는 심각도가 없습니다", "The rule check record holds no severity")],
            [evTx("처음 기록", "First recorded"), when(c.openedAt)],
            [c.done ? evTx("끝난 시각", "Ended") : evTx("마지막 상태 기록", "Last state record"), when(c.stateAt), evTx("그 뒤로 기록이 없습니다", "Nothing was recorded after that")],
            [evTx("이어진 시간", "Lasted"), c.done && c.stateAt && c.openedAt ? evDuration(parseIsoDateSafe(c.stateAt) - parseIsoDateSafe(c.openedAt)) : "", evTx("아직 끝난 기록이 없습니다", "No end is recorded")],
            [evTx("기록한 에이전트", "Recorded by"), c.actorRaw ? evAgentText(c.actorRaw) : ""],
            [evTx("기록 수", "Records"), c.history ? evTx(fmtNum(c.history) + "건", fmtNum(c.history)) : ""]
          ],
          flow: flow("fail"), next: next, ask: ask(evTx("이 장애의 결과와 지금 상태", "the result and present state of this incident"))
        };
      }
      var ex = c.excluded.find(function (x) { return x.id === id; });
      if (!ex) return null;
      var gap = c.openedAt && ex.at ? parseIsoDateSafe(c.openedAt) - parseIsoDateSafe(ex.at) : 0;
      return {
        node: ex.id, title: ex.name, badge: { text: evTx("원인 아님", "Not the cause"), tone: "neutral" }, meta: evTx("원인에서 뺀 신호", "Signal left out"),
        summary: evTx("이 장애와 추적 번호가 다르고 대상 리소스와 이어진 관계도 없어 원인에서 뺐습니다.", "It has another tracking ID and no connection to the target, so it was left out."),
        targets: [{ name: ex.name, ref: ex.ref, type: rcaType(ex.ref), sub: auditTargetGroup(ex.ref) }],
        facts: [
          [evTx("바뀐 상태", "State change"), ex.change, evTx("어떻게 바뀌었는지 남아 있지 않습니다", "The change itself was not recorded")],
          [evTx("바뀐 시각", "Changed at"), when(ex.at), evTx("시각이 남아 있지 않습니다", "No time was recorded")],
          [evTx("장애와의 시간 차이", "Distance to the incident"), gap ? evTx(evDuration(Math.abs(gap)) + (gap > 0 ? " 전" : " 뒤"), evDuration(Math.abs(gap)) + (gap > 0 ? " before" : " after")) : ""],
          [evTx("알려 준 곳", "Reported by"), ex.source]
        ],
        next: { text: evTx("할 일은 없습니다. 이 변경이 관련 있다고 생각하면 두 리소스가 이어져 있는지 확인하세요.", "Nothing needs to be done. If you think it is related, check whether the two resources are connected."), links: rcaLinks(c) },
        refs: [[evTx("변경 기록 번호", "Change record"), ex.number], [evTx("바뀐 리소스 원본", "Changed resource reference"), ex.ref]],
        ask: ask(evTx("'" + ex.name + "' 신호를 원인에서 뺀 이유", "why the signal '" + ex.name + "' was left out"))
      };
    }

    function evSeverityText(raw) {
      var hit = { critical: ["긴급", "Critical"], high: ["높음", "High"], medium: ["보통", "Medium"], low: ["낮음", "Low"] }[String(raw || "").toLowerCase()];
      return hit ? evTx(hit[0], hit[1]) : "";
    }

    function openRcaFigure(kind, trigger) {
      if (livePanelStatus.rca !== "measured") return;
      var all = rcaList();
      var known = all.filter(function (c) { return c.known; });
      var rows = function (list) {
        return list.slice(0, 20).map(function (c) { return { name: c.name, sub: [c.target, evShortTime(c.openedAt)].filter(Boolean).join(" · "), badge: { text: c.badge.text, tone: c.badge.tone }, onOpen: function () { evCloseDrawer(); rcaShow(c.id); setUrlSelectedItem("rca:" + c.id); } }; });
      };
      var withChange = all.filter(function (c) { return c.before.length; }).length;
      var last = (all[0] || {}).lastChangeAt;
      var facts = [
        [evTx("분석한 일", "Cases"), evTx(fmtNum(all.length) + "건", fmtNum(all.length))],
        [evTx("원인 확인", "Cause found"), evTx(fmtNum(known.length) + "건", fmtNum(known.length))],
        [evTx("원인 미확정", "Cause open"), evTx(fmtNum(all.length - known.length) + "건", fmtNum(all.length - known.length))],
        [evTx("확인할 변경이 있는 장애", "Incidents with a change to check"), evTx(fmtNum(withChange) + "건", fmtNum(withChange))],
        [evTx("마지막 변경 기록", "Last recorded change"), last ? safeFormatTimezone(last, "full") : "", rcaNoChange(last)]
      ];
      evOpenDrawer("rca", {
        id: "rca-" + kind,
        title: kind === "cases" ? evTx("분석한 일", "Cases") : evTx("원인 확인 비율", "Share with a known cause"),
        summary: kind === "cases" ? evTx("장애가 나면 앞뒤로 바뀐 것을 비교해 원인을 찾습니다.", "When an incident opens, FDAI compares what changed around it to find the cause.")
          : evTx("장애와 직접 이어진 기록이 있을 때만 원인을 확인한 것으로 셉니다. 같은 때 일어났다는 것만으로는 세지 않습니다.", "A cause counts only when a record is tied to the incident. Happening at the same time is not enough."),
        facts: facts,
        sections: [{ title: kind === "cases" ? evTx("분석한 일 목록", "Cases") : evTx("원인을 확인한 일", "Cases with a known cause"), list: rows(kind === "cases" ? all : known), empty: evTx("원인을 확인한 일이 없습니다.", "No case has a known cause.") }],
        next: { text: all.some(function (c) { return !c.known && c.stale; }) ? evTx("리소스 변경 기록이 멈춰 있습니다. 기록이 다시 들어와야 새 장애의 원인을 찾을 수 있습니다.", "Resource changes have stopped arriving. FDAI needs them to find the cause of new incidents.") : evTx("할 일은 없습니다.", "Nothing needs to be done.") }
      }, trigger);
    }

    /* ----- copy, checklist and download ----- */
    function rcaChosen() {
      var c = RCA_CASES[rcaState.caseId];
      if (!c) showToast(evTx("먼저 목록에서 하나를 고르세요.", "Choose a case first."));
      return c;
    }
    function mdTableCell(val) {
      return String(val == null ? "" : val).replace(/[\x00-\x1f\x7f]/g, " ").replace(/\|/g, "\\|").replace(/</g, "&lt;").replace(/>/g, "&gt;").trim();
    }
    function computeRcaPostmortemHash(bodyText) {
      var failed = evTx("계산하지 못함", "not computed");
      if (!window.crypto || !window.crypto.subtle || typeof TextEncoder !== "function") return Promise.resolve(failed);
      return window.crypto.subtle.digest("SHA-256", new TextEncoder().encode(String(bodyText || ""))).then(function (buf) {
        return "sha256:" + Array.prototype.map.call(new Uint8Array(buf), function (b) { return b.toString(16).padStart(2, "0"); }).join("");
      }).catch(function (_e) { window.__fdaiReportDiag?.("evidence", _e); return failed; });
    }
    function rcaMarkdown(c, full) {
      var boundary = currentExportBoundaryMeta();
      var m = mdTableCell;
      var none = evTx("기록 없음", "Not recorded");
      var out = [
        "# " + m(c.title),
        "- " + evTx("분석 번호", "Case") + ": " + m(c.id),
        "- " + evTx("추적 번호", "Tracking ID") + ": " + m(c.corr || none),
        "- " + evTx("판단", "Judgement") + ": " + m(c.badge.text) + " · " + m(c.state.text),
        "- " + evTx("심각도", "Severity") + ": " + m(evSeverityText(c.severityRaw) || none),
        "- " + evTx("처음 기록", "First recorded") + ": " + m(c.openedAt ? safeFormatTimezone(c.openedAt, "full") : none),
        "- " + evTx("저장한 시각 (UTC)", "Saved at (UTC)") + ": " + m(boundary.exported_at),
        "", "## " + evTx("요약", "Summary"), m([c.what, c.why].filter(Boolean).join(" ")),
        "", "## " + evTx("원인, 퍼진 경로, 결과", "Cause, spread, result")
      ];
      rcaNodes(c).forEach(function (n, i) { out.push((i + 1) + ". " + m(n.role) + ": " + m(n.title) + " (" + m(n.text) + ")"); });
      out.push("", "## " + evTx("확인 기준", "Criteria"), "| " + evTx("기준", "Criterion") + " | " + evTx("결과", "Result") + " | " + evTx("설명", "Detail") + " |", "|---|---|---|");
      c.gates.forEach(function (g) { out.push("| " + m(g.title) + " | " + m(g.status) + " | " + m(g.text) + " |"); });
      out.push("", "## " + evTx("시간순 기록", "Timeline"));
      c.events.forEach(function (e) { out.push("- " + m(safeFormatTimezone(e.at, "full")) + " " + m(e.title) + ": " + m(e.text)); });
      if (!full) return out.join("\n");
      out.push("", "## " + evTx("원인 후보", "Possible causes"), "| " + [evTx("판단", "Judgement"), evTx("후보", "Candidate"), evTx("근거", "Basis"), evTx("부족한 근거", "What is missing"), evTx("근거 시각", "Evidence time")].join(" | ") + " |", "|---|---|---|---|---|");
      c.candidates.forEach(function (h) { out.push("| " + [h.verdict, h.title, h.basis, h.missing || "-", h.at ? safeFormatTimezone(h.at, "full") : none].map(m).join(" | ") + " |"); });
      out.push("", "## " + evTx("원인에서 뺀 신호", "Signals left out"));
      c.excluded.forEach(function (x) { out.push("- " + m(x.name) + ": " + m(x.change) + " (" + m(x.at ? safeFormatTimezone(x.at, "full") : none) + ")"); });
      out.push("", "## " + evTx("지금 할 일", "What to do now"));
      c.steps.forEach(function (s) { out.push("- " + m(s)); });
      out.push("", "## " + evTx("추적 정보", "References"), "- " + evTx("데이터 구분", "Data mode") + ": " + m(boundary.export_mode));
      rcaRefs(c).filter(function (r) { return r[1]; }).forEach(function (r) { out.push("- " + m(r[0]) + ": `" + m(r[1]) + "`"); });
      return out.join("\n");
    }

    document.getElementById("evRcaFigureCases").addEventListener("click", function () { openRcaFigure("cases", this); });
    document.getElementById("evRcaFigureRate").addEventListener("click", function () { openRcaFigure("rate", this); });
    document.getElementById("evRcaFigureTime").addEventListener("click", function () { openRcaMeasure("time", this); });
    document.getElementById("evRcaFigureKind").addEventListener("click", function () { openRcaMeasure("kind", this); });
    (function () {
      var search = document.getElementById("evRcaCaseSearch");
      var apply = function () { syncEvidenceUrlParams({ q: rcaState.q.trim() || null }); renderRcaCases(); };
      var later = debounce(apply, 180);
      search.addEventListener("input", function () { rcaState.q = search.value; later(); });
      search.addEventListener("keydown", function (e) { if (e.key === "Enter") { e.preventDefault(); rcaState.q = search.value; apply(); } });
    })();
    document.getElementById("evRcaCopyLink").addEventListener("click", function () {
      if (rcaChosen()) copyPanelItemLink("rca", "rca:" + rcaState.caseId, evTx("원인 분석", "Root cause analysis"), this);
    });
    document.getElementById("evRcaAddChecklist").addEventListener("click", function () {
      var c = rcaChosen();
      if (c) safeAddChecklistItem(evTx("원인 확인 · ", "Check the cause · ") + c.title, [c.badge.text, c.steps[0], evTx("추적 번호: ", "Tracking ID: ") + (c.corr || "-")].join(" · "), { panel: "rca", case_id: c.id, correlation_id: c.corr || null }, this);
    });
    document.getElementById("evRcaCopyMd").addEventListener("click", function () {
      var c = rcaChosen();
      if (!c) return;
      safeCopyText(rcaMarkdown(c, false), evTx("요약을 복사했습니다.", "The summary was copied."), document.getElementById("evRcaShareMenuBtn"));
      safePushActivity({ panel: "rca", action: "rca.copy_markdown", title: c.title });
    });
    document.getElementById("evRcaExportMd").addEventListener("click", function () {
      var c = rcaChosen();
      if (!c) return;
      var doc = rcaMarkdown(c, true) + "\n";
      computeRcaPostmortemHash(doc).then(function (digest) {
        var name = "fdai-rca-" + c.id.replace(/[^A-Za-z0-9._-]/g, "-") + "-postmortem-" + formatLocalIsoDate() + ".md";
        downloadText(name, doc + "\n---\n- " + evTx("파일 확인 값", "File check value") + " (SHA-256): `" + digest + "`\n", "text/markdown;charset=utf-8", evTx("장애 보고서를 저장했습니다.", "The report was saved."));
      });
    });
    document.getElementById("evRcaToggleExcluded").addEventListener("click", function () {
      rcaState.showExcluded = !rcaState.showExcluded;
      syncEvidenceUrlParams({ excluded: rcaState.showExcluded ? null : "0" });
      renderRca();
    });
    function rewriteRcaWords() {
      if (rcaAnswer && livePanelStatus.rca === "measured") hydrateRcaFromLive(rcaAnswer, true);
      else if (activeEvidencePanelId() === "rca") renderRca();
    }
    window.addEventListener("fdai:locale-change", rewriteRcaWords);
    evWhenWordsReady(rewriteRcaWords);
