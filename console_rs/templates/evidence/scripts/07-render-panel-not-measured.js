      /* R040: Clear inactive panel DOM cheaply and render ONLY the currently visible panel immediately for fast TTI */
      var activePid = activeEvidencePanelId();
      var lazyClearIds = {
        audit: ["evAuditTbody"],
        trace: ["evTraceRows", "evTraceLineage", "evTraceRawTable"],
        rca: ["evRcaSvgWrap", "evRcaExcludedGrid", "evRcaCitations"],
        "browser-evidence": ["evBeGallery"],
        "conversation-search": ["evConvList", "evConvMainTurns"],
        reports: ["evRepList", "evRepCharts", "evRepTable"]
      };
      Object.keys(lazyClearIds).forEach(function (pid) {
        if (pid === activePid) return;
        lazyClearIds[pid].forEach(function (elId) {
          var node = document.getElementById(elId);
          if (node) node.replaceChildren();
        });
      });
      renderPanelById(activePid);
    }

    function renderPanelNotMeasured(panelId, reason) {
      setPanelBusy(panelId, false);
      var rTxt = reason || "백엔드 또는 DB 응답을 확인할 수 없습니다.";
      livePanelStatus[panelId] = "not-measured";
      livePanelReason[panelId] = rTxt;

      if (panelId === "audit") {
        AUDIT_RECORDS = [];
        auditState.selectedSeq = null;
        setAuditDrawerOpen(false);
        ["evAuditKpiAll", "evAuditKpiApproval", "evAuditKpiAction", "evAuditKpiIntegrity"].forEach(function (id) {
          applyAuditKpiCard(id, evTx("확인 안 됨", "Unknown"), evTx("서버에 연결할 수 없음", "The server cannot be reached"));
          document.getElementById(id).classList.remove("is-alert");
          document.querySelector("#" + id + " .aud-kpi-val").classList.add("is-word");
        });
        renderAuditRatioBar(null, false);
        setSelectOptions(document.getElementById("evAuditAgent"), [{ value: "all", label: "모든 에이전트" }], "all");
        var moreBar = document.getElementById("evAuditMoreBar");
        if (moreBar) moreBar.hidden = true;
        renderAuditList();
      } else if (panelId === "trace") {
        TRACES = {};
        traceState.id = "";
        renderTrace();
      } else if (panelId === "rca") {
        RCA_CASES = {};
        rcaState.caseId = "";
        setSelectOptions(document.getElementById("evRcaCaseSelect"), [{ value: "", label: "미측정 (실시간 RCA 원천 연결 불가)" }], "");
        ["evRcaStatDone", "evRcaStatRate", "evRcaStatTime"].forEach(function (id) {
          var el = document.getElementById(id);
          if (el) el.textContent = "미측정";
          setPillDrawerAttrs(id, "미측정 (not-measured)", "상태|미측정;사유|" + rTxt);
        });
        renderRca();
      } else if (panelId === "browser-evidence") {
        ARTIFACTS = [];
        beState.selectedId = "";
        ["evBeStatTotal", "evBeStatInj", "evBeStatHold"].forEach(function (id) {
          var el = document.getElementById(id);
          if (el) el.textContent = "미측정";
          setPillDrawerAttrs(id, "미측정 (not-measured)", "상태|미측정;사유|" + rTxt);
        });
        setBrowserWithheldStrip("보류된 스냅샷 (미측정)", "백엔드 응답 불가: 미측정 항목은 0으로 대체하지 않습니다.");
        renderBrowserEvidence();
      } else if (panelId === "conversation-search") {
        CONVERSATIONS = [];
        convState.selectedId = "";
        renderConversations();
      } else if (panelId === "reports") {
        REPORTS = [];
        repState.selectedId = "";
        renderReports();
      }
    }

    function fmtNum(n) {
      return safeFormatNumber(n);
    }

    function looksLikeMachineKey(str) {
      var s = String(str || "").trim();
      if (!s) return false;
      if (/^(disk|system)$/i.test(s)) return true;
      return /(?:^|[\s(·:'"-])(compute\.|network\.|data\.|security\.|storage\.|messaging\.|monitoring\.|measurement\.|fdai\.|control_loop\.|hil\.|risk_gate\.|observation-campaign\.|remediate\.|no_neighbour_found|no_rule_matches|config_drift|policies\/|resource:)/i.test(s)
        || /\.rego\b/i.test(s)
        || /\bdisk(?:의|\s·|\s-|\s)/i.test(s);
    }

    function mapLiveAuditItem(item) {
      var seq = Number(item.seq || 0);
      var created = pickEventTimestamp(item);
      var datePart = hzLocalDate(created);
      var timePart = hzLocalClock(created);
      var fc = item.forensic_crypto || {};
      var modeKo = item.mode_label_ko || hzMode(item.mode || "shadow");
      var rawActor = item.actor || "";
      var resolvedPantheon = resolvePantheonActorMeta(rawActor, item.entry);
      var isGenericActorLabel = !item.actor_label || item.actor_label === "FDAI 시스템" || item.actor_label === "FDAI System";
      var isGenericActorRole = !item.actor_role || item.actor_role === "FDAI 운영 플랫폼" || item.actor_role === "FDAI Operations Platform";
      var actorDisplay = (resolvedPantheon && isGenericActorRole)
        ? resolvedPantheon.role
        : ((item.actor_role && !looksLikeMachineKey(item.actor_role))
          ? item.actor_role
          : hzActor(rawActor || item.actor_label || "FDAI System"));
      var actorLabel = (resolvedPantheon && isGenericActorLabel)
        ? resolvedPantheon.label
        : ((item.actor_label && !looksLikeMachineKey(item.actor_label))
          ? item.actor_label
          : actorDisplay);
      var auditWriterRaw = (item.entry && typeof item.entry === "object" && item.entry.audit_writer)
        ? String(item.entry.audit_writer).trim()
        : "";
      var auditWriterMeta = auditWriterRaw ? resolvePantheonActorMeta(auditWriterRaw) : null;
      var auditWriterLabel = auditWriterMeta ? auditWriterMeta.role : auditWriterRaw;
      var rawTarget = (item.target_resource_ref && item.target_resource_ref !== "system")
        ? item.target_resource_ref
        : ((item.resource_name && item.resource_name !== "system")
          ? item.resource_name
          : ((item.target && item.target !== "system") ? item.target : (item.resource_type || "")));
      var rawTargetLabel = item.target_label_ko || "";
      var targetLabel = (rawTargetLabel && rawTargetLabel !== "플랫폼 시스템" && rawTargetLabel !== "*.rego" && rawTargetLabel.slice(-7) !== "/*.rego" && !looksLikeMachineKey(rawTargetLabel))
        ? rawTargetLabel
        : (rawTarget ? hzResourceType(rawTarget) : "대상 미지정");
      var ruleId = item.rule_id || "";
      var rawRuleLabel = item.rule_label_ko || "";
      var isUnmappedRuleLabel = !rawRuleLabel || looksLikeMachineKey(rawRuleLabel) ||
        !/[\uAC00-\uD7A3]/.test(rawRuleLabel);
      // The rule catalog names the resource type exactly, so it wins over the recorded label.
      var catalogRuleLabel = opsRuleNameKo(ruleId);
      var ruleLabel = catalogRuleLabel ? catalogRuleLabel : (!isUnmappedRuleLabel)
        ? rawRuleLabel
        : (ruleId ? hzRuleId(ruleId) : rawRuleLabel);
      var actionType = item.action_type || "";
      var remediationLabel = (item.remediation_action_ko && !looksLikeMachineKey(item.remediation_action_ko))
        ? item.remediation_action_ko
        : (actionType ? hzRemediationAction(actionType) : "");
      var rawActionLabel = item.action_label_ko || "";
      var localActionMapped = item.action_kind ? LOCAL_ACTION_KO[String(item.action_kind).toLowerCase()] : "";
      var actionLabel = (localActionMapped && (!rawActionLabel || rawActionLabel === "운영 감사 이벤트 기록" || looksLikeMachineKey(rawActionLabel)))
        ? localActionMapped
        : ((rawActionLabel && !looksLikeMachineKey(rawActionLabel))
          ? rawActionLabel
          : hzAction(item.action_kind || "audit.record"));
      var sevKo = item.severity_label_ko || (item.severity ? hzSeverity(item.severity) : "");
      var rawRisk = item.risk_label || "";
      var riskLabel = rawRisk
        ? rawRisk.replace(/위험도\s+(critical|high|medium|low|info)\b/i, function (_m, sv) { return "심각도 " + hzSeverity(sv); })
        : (sevKo ? ("심각도 " + sevKo) : "표준 거버넌스");
      var corr = item.correlation_id || ("seq-" + seq);
      var rawTitle = item.title_ko || item.human_summary || "";
      var subj = ruleLabel || (targetLabel !== "대상 미지정" ? targetLabel : "운영 정책 이벤트");
      var isRegoLoopMeasure = String(item.action_kind || "").toLowerCase().indexOf("measurement.control_loop") === 0 &&
        (String(item.target || "").trim() === "*.rego" || String(item.target || "").trim().slice(-5).toLowerCase() === ".rego");
      var titleNeedsUpgrade = !rawTitle || looksLikeMachineKey(rawTitle) ||
        (localActionMapped && rawTitle.indexOf("운영 감사 이벤트 기록") !== -1) ||
        rawTitle.indexOf("*.rego") === 0 ||
        isRegoLoopMeasure ||
        (isUnmappedRuleLabel && ruleLabel && rawRuleLabel && rawTitle.indexOf(rawRuleLabel) === 0);
      var effectiveTitleSubj = isRegoLoopMeasure ? "전체 정책 규칙 (OPA Rego)" : subj;
      var title = hzClean(titleNeedsUpgrade
        ? (effectiveTitleSubj + ": " + (remediationLabel || actionLabel))
        : (catalogRuleLabel && rawRuleLabel && rawTitle.indexOf(rawRuleLabel) === 0
          ? catalogRuleLabel + rawTitle.slice(rawRuleLabel.length)
          : rawTitle));
      var rawSummary = item.summary_ko || "";
      var summaryNote = hzClean((!rawSummary || looksLikeMachineKey(rawSummary))
        ? (actorDisplay + "에서 " + targetLabel + " 대상 '" + (remediationLabel || actionLabel) + "' 작업을 기록했습니다.")
        : rawSummary);
      var sub = summaryNote.length > 96 ? (summaryNote.slice(0, 95) + "…") : summaryNote;
      var targetIcon = item.target_icon || "/azure-icons/monitor.svg";
      if (targetIcon === "/azure-icons/monitor.svg" && /load-?balancer/i.test(rawTarget + " " + (item.resource_type || ""))) {
        targetIcon = "/azure-icons/load-balancer.svg";
      }
      var statusClean = (item.status_ko === "원장 기록 완료") ? "기록됨" : (item.status_ko || "기록됨");
      return withAuditWords({
        seq: seq,
        dateGroup: datePart,
        action: item.action_kind || "audit.record",
        actionLabel: actionLabel,
        actionType: actionType,
        remediationLabel: remediationLabel,
        ruleId: ruleId,
        ruleLabel: ruleLabel,
        approvalId: item.approval_id || "",
        incidentNumber: item.incident_number || "",
        title: title,
        sub: sub,
        actor: hzClean(actorLabel),
        rawActor: rawActor,
        actorRole: hzClean(actorDisplay),
        auditWriter: auditWriterLabel,
        actorInitial: "",
        agentIcon: safeAssetSrc((resolvedPantheon && isGenericActorLabel) ? resolvedPantheon.icon : (item.agent_icon || (resolvedPantheon ? resolvedPantheon.icon : "/agent-icons/saga.svg"))),
        approver: modeKo === "승인 후 조치" ? "승인자 분리 검증" : modeKo,
        risk: riskLabel,
        target: rawTarget,
        targetRef: item.target_resource_ref || rawTarget,
        targetLabel: hzClean(hzShortResId(targetLabel)),
        targetIcon: safeAssetSrc(targetIcon),
        corr: corr,
        mode: modeKo,
        cat: item.category || "observe",
        window: "24h",
        tone: safeTone(item.tone || "live"),
        status: statusClean,
        time: created || "",
        shortTime: timePart,
        entryHash: fc.entry_hash || item.entry_hash || "",
        prevHash: fc.previous_hash || item.previous_hash || "",
        prevSeq: seq > 1 ? (seq - 1) : 0,
        idem: item.idempotency_key || ("audit-seq-" + seq),
        rollback: modeKo === "감시 전용" ? "해당 없음 (감시 전용)" : "안전 롤백 경로 연결",
        recordedPhase: item.recorded_phase || "close",
        summaryNote: summaryNote,
        // The ledger stores no before/after values, so there is nothing to compare.
        hasRealDiff: false,
        preLines: [],
        postLines: [],
        raw: item
      });
    }

    /** Puts plain words over the recorded codes. The recorded status stays in `status` for the filters. */
    function withAuditWords(rec) {
      var w = evRecordWords({
        kind: rec.action, entry: rec.raw.entry, ruleId: rec.ruleId,
        target: rec.targetRef && rec.targetRef !== "*.rego" ? evRecordTarget(rec.targetRef, rec.targetLabel) : "",
        actionLabel: rec.actionType ? evNameOf(hzRemediationAction(rec.actionType), rec.actionType) : "",
        watchOnly: rec.mode === "감시 전용"
      });
      rec.targetText = rec.targetRef ? evRecordTarget(rec.targetRef, rec.targetLabel) : "";
      if (!w) {
        // Older records without stored details keep the wording made from the rule and the resource.
        var plain = evAuditPlain(rec);
        rec.statusText = evTr(plain.status);
        rec.title = evTr(plain.title);
        rec.summaryNote = evTr(plain.summary);
        rec.sub = rec.summaryNote;
        return rec;
      }
      rec.words = w;
      rec.title = w.title;
      rec.summaryNote = w.summary;
      rec.sub = w.summary;
      rec.statusText = w.status;
      rec.tone = w.tone;
      return rec;
    }

    var lastAuditPage = null;

    function syncLiveAuditKpis(d) {
      lastAuditPage = d;
      var data = d.data || {};
      var kpis = (data.summary && data.summary.kpis) || {};
      var total = auditPageTotal(data);
      var allLoaded = total !== null && AUDIT_RECORDS.length >= total;
            var approval = typeof kpis.approval === "number"
        ? kpis.approval
        : (allLoaded ? AUDIT_RECORDS.filter(function (r) { return r.cat === "approval"; }).length : null);
      var action = typeof kpis.action === "number"
        ? kpis.action
        : (allLoaded ? AUDIT_RECORDS.filter(function (r) { return r.cat === "action"; }).length : null);
      var integrity = d.audit_integrity || data.audit_integrity || {};
      var intStatus = integrity.status || "not-measured";
      // A gap count next to "unavailable" was never counted.
      var gaps = intStatus !== "unavailable" && typeof integrity.current_link_gap_count === "number" ? integrity.current_link_gap_count : null;
      var verified = intStatus === "verified" && gaps === 0 && !d.integrity_alert;
      lastAuditVerifiedAt = hzLocalClock(new Date().toISOString());
      /* These totals count the whole log. The window and the other filters do not narrow them. */
      // Every record was made in monitor-only mode: no resource was ever changed.
      var onlyWatched = total !== null && kpis.shadow === total;
      function count(n) { return n === null ? evTx("확인 안 됨", "Unknown") : evTx(fmtNum(n) + "건", fmtNum(n)); }
      applyAuditKpiCard("evAuditKpiAll", count(total), evTx("저장된 모든 기록", "Everything that was stored"));
      applyAuditKpiCard("evAuditKpiApproval", count(approval), evTx("승인 요청과 위험도 판정", "Approval requests and risk checks"));
      applyAuditKpiCard("evAuditKpiAction", count(action), onlyWatched
        ? evTx("감시 전용이라 실제로 바꾼 리소스 없음", "Monitor only, no resource was changed")
        : evTx("조치와 되돌리기 준비 기록", "Changes and prepared rollbacks"));
      var checkedN = Number(integrity.checked_window) || 0;
      auditLiveMeta.checkedWindow = checkedN;
      auditLiveMeta.linkGaps = gaps;
      var unchecked = intStatus === "not-measured" || gaps === null;
      applyAuditKpiCard("evAuditKpiIntegrity",
        unchecked ? evTx("확인 안 됨", "Unknown") : verified ? evTx("이상 없음", "No problem") : evTx("이상 있음", "Problem found"),
        unchecked ? evTx("이번 점검 결과를 받지 못함", "No check result this time")
          : verified ? (checkedN ? evTx("최신 " + fmtNum(checkedN) + "건 점검", "Newest " + fmtNum(checkedN) + " checked") : evTx("전체 점검", "All checked"))
          : evTx("빠진 연결 " + gaps + "건", gaps + " missing links"));
      document.getElementById("evAuditKpiIntegrity").classList.toggle("is-alert", !unchecked && !verified);
      ["evAuditKpiAll", "evAuditKpiApproval", "evAuditKpiAction", "evAuditKpiIntegrity"].forEach(function (id) {
        var v = document.querySelector("#" + id + " .aud-kpi-val");
        v.classList.toggle("is-word", !/\d/.test(v.textContent));
      });
      if (total !== null && approval !== null && action !== null) {
        var observeCnt = typeof kpis.observe === "number" ? kpis.observe : Math.max(0, total - approval - action);
        renderAuditRatioBar({ total: total, approval: approval, action: action, observe: observeCnt }, true);
      } else {
        renderAuditRatioBar(null, false);
      }
    }

    var knownLiveAuditAgents = {};

    function syncLiveAuditAgentsDropdown(actors) {
      var sel = document.getElementById("evAuditAgent");
      if (!sel) return;
      var cur = auditState.agent || sel.value || "all";
      /* The server lists every writer of the log; the loaded rows alone hold only the latest few. */
      (Array.isArray(actors) ? actors : []).forEach(function (a) {
        if (a && a.label) knownLiveAuditAgents[hzClean(a.label)] = hzClean(a.role || a.label);
      });
      AUDIT_RECORDS.forEach(function (r) {
        if (r.actor && !knownLiveAuditAgents[r.actor]) {
          knownLiveAuditAgents[r.actor] = r.actorRole || r.actor;
        }
      });
      var opts = [{ value: "all", label: "모든 에이전트" }];
      Object.keys(knownLiveAuditAgents).forEach(function (k) {
        opts.push({ value: k, label: evAgentText(k) });
      });
      if (cur !== "all" && !knownLiveAuditAgents[cur]) {
        opts.push({ value: cur, label: cur });
      }
      setSelectOptions(sel, opts, cur);
      auditState.agent = cur;
    }

    /** True when the chosen writer has no name the server can filter by. */
    function auditAgentIsLocal() {
      return !/^[\x20-\x7e]*$/.test(String(auditState.agent || ""));
    }

    function auditModeParamValue(label) {
      if (label === "승인 후 조치") return "enforce";
      if (label === "자동 조치") return "auto";
      if (label === "감시 전용") return "shadow";
      return "";
    }

    // <audit-query>
    /* One request builder for the first load, paging, live refresh and export, so all of them
       read the same filtered set. */
    function auditQueryUrl(st, modeParam, opts) {
      opts = opts || {};
      var limit = opts.limit || (([25, 50, 100].indexOf(Number(st.pageSize)) !== -1) ? Number(st.pageSize) : 25);
      var params = ["limit=" + limit];
      function add(key, value) {
        var v = String(value == null ? "" : value).trim();
        if (v && v !== "all") params.push(key + "=" + encodeURIComponent(v));
      }
      add("before_seq", opts.beforeSeq);
      add("correlation_id", opts.correlationId || st.corr);
      add("q", st.q);
      add("category", st.cat);
      // The server knows agents by their ASCII name. Any other writer is filtered on the loaded rows.
      if (/^[\x20-\x7e]*$/.test(String(st.agent || ""))) add("agent", st.agent);
      add("mode", modeParam);
      add("window", st.win);
      add("severity", st.sev);
      return "/api/v1/evidence/audit?" + params.join("&");
    }
    /* Total of the whole log, or null when the server did not send one. */
    function auditPageTotal(data) {
      var kpis = (data && data.summary && data.summary.kpis) || {};
      if (data && typeof data.total_count === "number") return data.total_count;
      return typeof kpis.total === "number" ? kpis.total : null;
    }
    /* Paging fields of a page. The operator service calls the next position `next_cursor`. */
    function auditPagePaging(data) {
      var next = Number((data && (data.next_before_seq || data.next_cursor)) || 0);
      if (!Number.isFinite(next) || next <= 0) return { next: null, hasMore: false };
      return { next: next, hasMore: data.has_more !== false };
    }
    /* A live refresh returns only the newest page. When it overlaps what is loaded, the new rows are
       put in front and the older pages stay. */
    function mergeAuditRefresh(existing, incoming) {
      var seen = {};
      existing.forEach(function (r) { seen[r.seq] = true; });
      if (!incoming.some(function (r) { return seen[r.seq]; })) return null;
      return incoming.filter(function (r) { return !seen[r.seq]; }).concat(existing);
    }
    /* "최신 N건 " when the integrity check covered only the newest records, otherwise "". */
    function auditIntegrityScope(integrity) {
      var checked = Number(integrity && integrity.checked_window);
      var total = Number(integrity && integrity.current_record_count);
      if (!Number.isFinite(checked) || checked <= 0) return "";
      return Number.isFinite(total) && total > 0 && total <= checked ? "" : "최신 " + checked + "건 ";
    }
    function auditCountText(loaded, matching, total, fmt) {
      var all = typeof total === "number" ? fmt(total) + "건" : "미측정";
      if (typeof matching === "number" && matching !== total) {
        return "현재 " + fmt(loaded) + " / 조건 일치 " + fmt(matching) + "건 (전체 " + all + ")";
      }
      return "현재 " + fmt(loaded) + " / 전체 " + all;
    }
    // </audit-query>

    /* Collects the filtered set for an export, page by page. Stops at AUDIT_EXPORT_MAX records and
       reports whether anything was left out. */
    var AUDIT_EXPORT_MAX = 2000;
    function collectAuditExport(done) {
      var matching = typeof auditLiveMeta.matchingCount === "number" ? auditLiveMeta.matchingCount : null;
      if (!auditLiveMeta.hasMore) {
        var shown = filteredAuditRecords();
        done(shown, { complete: true, matching: matching });
        return;
      }
      var bySeq = {};
      var all = [];
      function addRows(rows) {
        rows.forEach(function (r) {
          if (!bySeq[r.seq]) { bySeq[r.seq] = true; all.push(r); }
        });
      }
      addRows(AUDIT_RECORDS);
      showToast("내보낼 감사 기록을 불러오는 중입니다.");
      function finish(complete) {
        done(filteredAuditRecords(all), { complete: complete, matching: matching });
      }
      function next(beforeSeq) {
        var url = auditQueryUrl(auditState, auditModeParamValue(auditState.mode), { limit: 100, beforeSeq: beforeSeq });
        liveFetchJson(url, "audit-export").then(function (res) {
          var data = res && res.ok && res.data && res.data.measurement_state === "measured" && res.data.data;
          if (!data || !Array.isArray(data.items)) { finish(false); return; }
          var before = all.length;
          addRows(data.items.map(mapLiveAuditItem));
          var paging = auditPagePaging(data);
          if (!paging.hasMore) { finish(true); return; }
          if (all.length >= AUDIT_EXPORT_MAX || all.length === before) { finish(false); return; }
          next(paging.next);
        }).catch(function () { finish(false); });
      }
      next(auditLiveMeta.nextBeforeSeq);
    }

    var auditFetchSeq = 0;

    function setAuditPartialRetryBanner(msg, onRetry) {
      var bar = document.getElementById("evAuditPartialRetry");
      if (!bar) return;
      if (!msg) {
        bar.hidden = true;
        bar.replaceChildren();
        return;
      }
      var kids = [
        mk("span", { className: "ev-pdf-status-main" }, [
          mk("span", { className: "cs-dot", style: { background: "var(--sig-human)" } }),
          mk("span", { text: evTr(msg) })
        ])
      ];
      if (typeof onRetry === "function") {
        kids.push(mk("button", {
          type: "button",
          className: "cs-btn cs-btn-sm cs-btn-accent",
          "data-action-surface": "none",
          text: evTr("다시 시도"),
          onClick: onRetry
        }));
      }
      bar.replaceChildren.apply(bar, kids);
      bar.hidden = false;
    }

    function fetchLiveAudit(opts) {
      opts = opts || {};
      if (opts.append && auditLiveMeta.loading) return;
      auditLiveMeta.loading = true;
      var mySeq = ++auditFetchSeq;
      var reqLimit = ([25, 50, 100].indexOf(Number(auditState.pageSize)) !== -1) ? Number(auditState.pageSize) : 25;
      var url = auditQueryUrl(auditState, auditModeParamValue(auditState.mode), opts);
      var moreBtnStart = document.getElementById("evAuditLoadMore");
      if (opts.append && moreBtnStart) {
        moreBtnStart.disabled = true;
        moreBtnStart.setAttribute("aria-busy", "true");
        moreBtnStart.textContent = evTr("이전 기록 " + reqLimit + "건 불러오는 중...");
      }
      if (!opts.fromPulse) setPanelBusy("audit", true);
      function restoreLoadMoreBtn() {
        var mb = document.getElementById("evAuditLoadMore");
        if (mb) {
          mb.removeAttribute("aria-busy");
          mb.textContent = evTr("이전 기록 " + reqLimit + "건 더 보기");
          mb.disabled = !auditLiveMeta.hasMore || !auditLiveMeta.nextBeforeSeq;
        }
      }
      liveFetchJson(url, opts.append ? "audit-append" : "audit").then(function (res) {
        if (mySeq !== auditFetchSeq) {
          if (opts.append) restoreLoadMoreBtn();
          return;
        }
        setPanelBusy("audit", false);
        auditLiveMeta.loading = false;
        if (res && res.aborted) {
          if (opts.append) restoreLoadMoreBtn();
          return;
        }
        var moreBtn = document.getElementById("evAuditLoadMore");
        if (moreBtn) {
          moreBtn.removeAttribute("aria-busy");
          moreBtn.textContent = evTr("이전 기록 " + reqLimit + "건 더 보기");
        }
        if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured" || !res.data.data) {
          if (moreBtn) moreBtn.disabled = !auditLiveMeta.hasMore || !auditLiveMeta.nextBeforeSeq;
          var errReason = (res && res.data && res.data.reason) || "운영 이력 API 응답 없음";
          if (opts.append || AUDIT_RECORDS.length > 0) {
            setAuditPartialRetryBanner(
              "일부 운영 이력 조회에 실패했습니다 (" + errReason + "). 기존 표시 목록은 유지됩니다.",
              function () { setAuditPartialRetryBanner("", null); fetchLiveAudit(opts); }
            );
          } else if (!opts.fromPulse) {
            setAuditPartialRetryBanner("", null);
            renderPanelNotMeasured("audit", errReason);
          }
          return;
        }
        setAuditPartialRetryBanner("", null);
        hydrateAuditFromLive(res.data, !!opts.append, !!opts.fromPulse);
      });
    }

    function hydrateAuditFromLive(d, append, fromPulse) {
      var items = (d.data && Array.isArray(d.data.items)) ? d.data.items : [];
      var isDbFiltered = d.source === "postgres-direct";
      auditLiveMeta.serverQuery = isDbFiltered ? (auditState.q || "").trim().toLowerCase() : "";
      auditLiveMeta.serverAgent = (isDbFiltered && auditState.agent && auditState.agent !== "all" && !auditAgentIsLocal()) ? auditState.agent : "";
      auditLiveMeta.serverSev = (isDbFiltered && auditState.sev !== "all") ? auditState.sev : "";
      var mapped = items.map(mapLiveAuditItem);
      var prevSeqMap = {};
      AUDIT_RECORDS.forEach(function (r) { prevSeqMap[r.seq] = true; });
      var newSeqs = [];
      if (fromPulse && !append) {
        mapped.forEach(function (r) {
          if (!prevSeqMap[r.seq]) newSeqs.push(r.seq);
        });
        var incomingTotal = auditPageTotal(d.data);
        if (newSeqs.length === 0 && incomingTotal === auditLiveMeta.totalCount && AUDIT_RECORDS.length > 0) {
          syncLiveAuditKpis(d);
          return;
        }
      }
      var appendedSeqs = [];
      var refreshed = fromPulse && !append ? mergeAuditRefresh(AUDIT_RECORDS, mapped) : null;
      if (append) {
        mapped.forEach(function (r) {
          if (!prevSeqMap[r.seq]) {
            AUDIT_RECORDS.push(r);
            appendedSeqs.push(r.seq);
          }
        });
      } else {
        var prevSelected = auditState.selectedSeq;
        AUDIT_RECORDS = refreshed || mapped;
        var deepLinkRaw = parseDeepLinkItem("audit", getUrlSelectedItem());
        var deepLinkSeq = deepLinkRaw ? Number(deepLinkRaw.replace(/^#/, "")) : NaN;
        if (pinnedDeepLinkAuditRecord && Number.isFinite(deepLinkSeq) && pinnedDeepLinkAuditRecord.seq === deepLinkSeq) {
          if (!AUDIT_RECORDS.some(function (r) { return r.seq === pinnedDeepLinkAuditRecord.seq; })) {
            AUDIT_RECORDS.unshift(pinnedDeepLinkAuditRecord);
          }
        }
        if (Number.isFinite(deepLinkSeq) && deepLinkSeq > 0 && AUDIT_RECORDS.some(function (r) { return r.seq === deepLinkSeq; })) {
          auditState.selectedSeq = deepLinkSeq;
          var dlAuditItem = getUrlSelectedItem() || ("audit:" + deepLinkSeq);
          if (!fromPulse && isEvidenceDeepLinkAutoOpenAllowed("audit", dlAuditItem, { fromPulse: false })) {
            setAuditDrawerOpen(true, { autoDeepLink: true, itemId: dlAuditItem });
            markEvidenceDeepLinkApplied("audit", dlAuditItem);
          }
        } else if (fromPulse && prevSelected && AUDIT_RECORDS.some(function (r) { return r.seq === prevSelected; })) {
          auditState.selectedSeq = prevSelected;
        } else if (mapped.length > 0) {
          if (!auditState.drawerOpen || !AUDIT_RECORDS.some(function (r) { return r.seq === auditState.selectedSeq; })) {
            auditState.selectedSeq = mapped[0].seq;
          }
          if (mapped[0].seq > lastPulseAuditSeq) lastPulseAuditSeq = mapped[0].seq;
        } else {
          auditState.selectedSeq = null;
        }
      }
      if (mapped.length > 0 && mapped[0].seq > lastPulseAuditSeq) {
        lastPulseAuditSeq = mapped[0].seq;
      }
      liveHydrationFlags.audit = true;
      livePanelStatus.audit = "measured";
      stalePanels.audit = false;
      if (lastPulseAuditSeq > 0) lastSyncedSeqByPanel.audit = lastPulseAuditSeq;
      if (!refreshed) {
        var paging = auditPagePaging(d.data);
        auditLiveMeta.nextBeforeSeq = paging.next;
        auditLiveMeta.hasMore = paging.hasMore;
      }
      if (!append) {
        auditLiveMeta.totalCount = auditPageTotal(d.data);
        auditLiveMeta.matchingCount = d.data.summary && typeof d.data.summary.matching_record_count === "number"
          ? d.data.summary.matching_record_count
          : auditLiveMeta.totalCount;
        var pageIntegrity = d.audit_integrity || d.data.audit_integrity || {};
        auditLiveMeta.integrityScope = auditIntegrityScope(pageIntegrity);
        syncLiveAuditKpis(d);
      }
      syncLiveAuditAgentsDropdown(d.data.summary && d.data.summary.actors);
      var moreBar = document.getElementById("evAuditMoreBar");
      var moreInfo = document.getElementById("evAuditMoreInfo");
      var moreBtn = document.getElementById("evAuditLoadMore");
      if (moreBar && moreInfo && moreBtn) {
        moreBar.hidden = false;
        moreInfo.textContent = evTr(auditCountText(AUDIT_RECORDS.length, auditLiveMeta.matchingCount, auditLiveMeta.totalCount, fmtNum))
          + (auditState.status || auditAgentIsLocal() ? evTx(" · 일부 필터는 불러온 기록에만 적용됩니다", " · Some filters apply only to the loaded records") : "");
        moreBtn.hidden = !auditLiveMeta.hasMore || !auditLiveMeta.nextBeforeSeq;
        moreBtn.disabled = !auditLiveMeta.hasMore || !auditLiveMeta.nextBeforeSeq;
      }
      var auditTableEl = document.getElementById("evAuditTable");
      var auditShellEl = (fromPulse && auditTableEl && auditTableEl.closest) ? auditTableEl.closest(".aud-shell") : null;
      var tableWrapEl = (fromPulse && auditTableEl && auditTableEl.closest) ? auditTableEl.closest(".aud-table-wrap") : null;
      var savedShellScrollTop = auditShellEl ? auditShellEl.scrollTop : 0;
      var savedScrollTop = tableWrapEl ? tableWrapEl.scrollTop : 0;
      renderAuditList();
      if (auditShellEl && savedShellScrollTop > 0) {
        auditShellEl.scrollTop = savedShellScrollTop;
      }
      if (tableWrapEl && savedScrollTop > 0) {
        tableWrapEl.scrollTop = savedScrollTop;
      }
      if (append && appendedSeqs.length > 0) {
        showToast("이전 감사 기록 " + appendedSeqs.length + "건을 추가로 불러왔습니다.");
        appendedSeqs.slice(0, 6).forEach(function (sq) {
          var rowEl = document.querySelector('#evAuditTbody tr[data-audit-seq="' + sq + '"]');
          if (rowEl) shimmerPulse(rowEl, 1400);
        });
      }
      if (fromPulse && newSeqs.length > 0) {
        shimmerPulse(document.getElementById("evAuditKpiAll"), 1300);
        shimmerBg(moreInfo, 1200);
        newSeqs.slice(0, 8).forEach(function (sq) {
          var rowEl = document.querySelector('#evAuditTbody tr[data-audit-seq="' + sq + '"]');
          if (rowEl) shimmerPulse(rowEl, 1600);
        });
      }
      if (!append && !fromPulse) applyDeepLinkForPanel("audit");
    }


    function syncRcaStatStripAttrs(totalCases, groundedCnt, abstainedCnt, transCnt, hypCnt) {
      var doneEl = document.getElementById("evRcaStatDone");
      var rateEl = document.getElementById("evRcaStatRate");
      var timeEl = document.getElementById("evRcaStatTime");
      if (doneEl) doneEl.textContent = fmtNum(totalCases) + "건 (확정 " + fmtNum(groundedCnt) + " · 보류 " + fmtNum(abstainedCnt) + ")";
      setPillDrawerAttrs(
        "evRcaStatDone",
        "실시간 원인 분석 집계",
        "전체 사건|" + fmtNum(totalCases) + "건;근거 확인|" + fmtNum(groundedCnt) + "건;판단 보류|" + fmtNum(abstainedCnt) + "건",
        ""
      );
      var rateLabel = totalCases > 0 ? ((groundedCnt / totalCases) * 100).toFixed(1) + "%" : "미측정";
      if (rateEl) rateEl.textContent = rateLabel;
      setPillDrawerAttrs(
        "evRcaStatRate",
        "상관·인과 분리 실측 집계",
        "근거 충족률|" + rateLabel + ";관측 상태 전이|" + fmtNum(transCnt) + "건;판단 보류|" + fmtNum(abstainedCnt) + "건",
        ""
      );
      if (timeEl) timeEl.textContent = "미측정";
      setPillDrawerAttrs(
        "evRcaStatTime",
        "원인 분석 소요 계측 현황",
        "평균 분석 시간|미측정 (계측값 없음);최근 원인 가설|" + fmtNum(hypCnt) + "건;관측 상태 전이|" + fmtNum(transCnt) + "건",
        ""
      );
    }

    function hydrateRcaFromLive(d, fromPulse) {
      var data = d.data || {};
      var cases = Array.isArray(data.cases) ? data.cases : [];
      var transitions = Array.isArray(data.transitions) ? data.transitions : [];
      var hyps = Array.isArray(data.recent_hypotheses) ? data.recent_hypotheses : [];
      var summary = data.summary || {};

      var caseCount = typeof summary.case_count === "number" ? summary.case_count : cases.length;
      var groundedCount = typeof summary.grounded_count === "number" ? summary.grounded_count : 0;
      var abstainedCount = typeof summary.abstained_count === "number" ? summary.abstained_count : Math.max(0, caseCount - groundedCount);
      var transCount = typeof summary.transition_count === "number" ? summary.transition_count : transitions.length;
      var hypCount = typeof summary.hypothesis_count === "number" ? summary.hypothesis_count : hyps.length;

      syncRcaStatStripAttrs(caseCount, groundedCount, abstainedCount, transCount, hypCount);

      liveHydrationFlags.rca = true;
      livePanelStatus.rca = "measured";

      if (cases.length === 0 && hyps.length === 0) {
        RCA_CASES = {};
        rcaState.caseId = "";
        setSelectOptions(document.getElementById("evRcaCaseSelect"), [{ value: "", label: "수집된 원인 분석 사건 없음 (0건)" }], "");
        renderRca();
        if (!fromPulse) applyDeepLinkForPanel("rca");
        return;
      }

      function rcaIconForText(txt) {
        var low = String(txt || "").toLowerCase();
        if (low.indexOf("postgres") !== -1 || low.indexOf("psql") !== -1 || low.indexOf("sql") !== -1) return "/azure-icons/postgresql.svg";
        if (low.indexOf("aks") !== -1 || low.indexOf("kube") !== -1) return "/azure-icons/kubernetes-services.svg";
        if (low.indexOf("redis") !== -1 || low.indexOf("cache") !== -1) return "/azure-icons/cache-redis.svg";
        if (low.indexOf("key-vault") !== -1 || low.indexOf("keyvault") !== -1 || low.indexOf("kv-") !== -1) return "/azure-icons/key-vault.svg";
        if (low.indexOf("storage") !== -1 || low.indexOf("disk") !== -1) return "/azure-icons/storage-account.svg";
        if (low.indexOf("nsg") !== -1 || low.indexOf("firewall") !== -1 || low.indexOf("network") !== -1) return "/azure-icons/network-security-group.svg";
        if (low.indexOf("vm") !== -1 || low.indexOf("gpu") !== -1 || low.indexOf("compute") !== -1) return "/azure-icons/virtual-machine.svg";
        if (low.indexOf("container") !== -1) return "/azure-icons/container-apps.svg";
        return "/azure-icons/monitor.svg";
      }

      var newMap = {};
      var selOpts = [];
      var seenLiveCorrs = {};
      var effectiveGrounded = 0;
      cases.forEach(function (c, idx) {
        var key = c.case_id || c.correlation_id || ("case-" + idx);
        if (c.correlation_id) seenLiveCorrs[c.correlation_id] = true;
        var matchedTrans = Array.isArray(c.matched_transitions) ? c.matched_transitions : [];
        var matchedHyps = Array.isArray(c.matched_hypotheses) ? c.matched_hypotheses : [];
        var isHypCase = c.case_kind === "hypothesis";
        /* Phase 1 honesty fix: never mark resolved incident as grounded when 0 direct transitions and 0 hypotheses exist */
        var isGrounded = isHypCase || matchedTrans.length > 0 || matchedHyps.length > 0;
        if (isGrounded) effectiveGrounded += 1;

        /* Phase 1 honesty fix: NEVER stuff unrelated transitions[idx] into node 2 (② 전파) */
        var t0 = matchedTrans[0] || null;
        var h0 = matchedHyps[0] || null;
        var stateKo = c.state_label_ko || hzMode(c.projected_state || "unknown");
        if (!isGrounded && (c.projected_state === "resolved" || c.projected_state === "closed")) {
          stateKo = "해결됨 (원인 미확정)";
        }
        var sevKo = c.severity_label_ko || hzSeverity(c.projected_severity || "medium");
        var actorKo = hzActor(c.actor || "Heimdall");
        var rawTitle = (c.title_ko && !looksLikeMachineKey(c.title_ko))
          ? c.title_ko
          : ((c.title && !looksLikeMachineKey(c.title)) ? c.title : (key + " 운영 이상 원인 분석"));
        var finding = evFindingName(rawTitle, c.summary);
        var hypRuleId = isHypCase && h0 ? String(h0.rule_id || "") : "";
        if (opsRuleNameKo(hypRuleId)) {
          finding.name = opsUnmetPolicyKo(opsRuleNameKo(hypRuleId));
          finding.target = evTargetNameKo(h0.target_short);
          finding.known = true;
        }
        if (!finding.target) finding.target = evTargetNameKo(c.target_short);
        var titleKo = finding.name;
        var problemKo = finding.reason || finding.name;
        var summaryKo = finding.known
          ? ((finding.target || "규칙 평가") + (problemKo === titleKo ? "에서 이 문제가 확인됐습니다." : ("에서 확인된 문제: " + problemKo + ".")))
          : ((c.summary_ko && !looksLikeMachineKey(c.summary_ko)) ? c.summary_ko : (titleKo || "운영 이상이 감지되었습니다."));
        var outcomeKo = isGrounded
          ? (isHypCase ? "규칙 평가 결과가 근거이며, 리소스는 변경하지 않았습니다." : "직접 연결된 기록에서 근거가 확인되었습니다.")
          : "직접 연결된 변경 기록이 없어 원인은 아직 정하지 않았습니다.";
        var caseIcon = c.target_icon || rcaIconForText(rawTitle + " " + (c.summary || ""));

        var matchedTransIds = {};
        matchedTrans.forEach(function (mt) {
          if (mt && mt.transition_id) matchedTransIds[mt.transition_id] = true;
        });
        var exclSource = Array.isArray(c.excluded_transitions)
          ? c.excluded_transitions
          : transitions.filter(function (tr) { return !tr || !matchedTransIds[tr.transition_id]; }).slice(0, 4);

        var node2 = t0
          ? {
              id: "prop", x: 282,
              role: "직접 상태 전이", roleColor: "var(--sig-sre-text)", stroke: "var(--sig-sre)",
              icon: rcaIconForText((t0.subject_short || "") + " " + (t0.subject_type || "")),
              title: hzResourceType(t0.subject_short || "관측 대상"),
              evidenceAt: pickEventTimestamp(t0),
              targetLabel: t0.subject_short || "",
              sub: hzMode(t0.from_state) + " → " + hzMode(t0.to_state),
              detail: hzResourceType(t0.subject_short || t0.subject_ref) + " 상태가 " + hzMode(t0.from_state) + "에서 " + hzMode(t0.to_state) + "로 변경되었습니다. (" + hzTimestamp(pickEventTimestamp(t0)) + ")"
            }
          : (h0
            ? {
                id: "prop", x: 282,
                role: "정책 위반 평가", roleColor: "var(--sig-sre-text)", stroke: "var(--sig-sre)",
                icon: "/agent-icons/forseti.svg",
                title: h0.rule_label_ko || hzRuleId(h0.rule_id || "정책 규칙"),
                evidenceAt: h0.created_at || "",
                targetLabel: evTargetNameKo(h0.target_short),
                sub: "감사 #" + (h0.seq || "-") + " · OPA 평가",
                detail: evPlainCause(h0.rca_cause, true) || summaryKo
              }
            : {
                id: "prop", x: 282,
                role: "전파 경로 (미확인)", roleColor: "var(--cs-text-soft)", stroke: "var(--cs-hairline)",
                icon: "/azure-icons/monitor.svg",
                title: "직접 상태 전이 없음",
                evidenceAt: "",
                sub: "연관 전이 0건 · 추측 금지",
                detail: "이 사건과 직접 연결된 상태 변경 기록이 없어 전파 경로를 추측하지 않았습니다.",
                uncertain: true
              });

        var causalGates = Array.isArray(c.causal_gates) && c.causal_gates.length > 0
          ? c.causal_gates
          : [
              { key: "temporal", label: "시간 선행성 (Δt)", status: t0 ? "met" : (isHypCase ? "met" : "not-measured"), detail: t0 ? ("연관 상태 전이 " + matchedTrans.length + "건 선행 확인") : (isHypCase ? "운영 이력 기록 시점 기준 정책 위반 도출" : "직접 연결된 선행 상태 전이 미확인") },
              { key: "topology", label: "온톨로지 의존 경로", status: isGrounded ? "met" : "not-measured", detail: isGrounded ? "대상 리소스·규칙 경로 매칭 확인" : "직접 인과 토폴로지 경로 미확정" },
              { key: "evidence", label: "독립 관측 근거", status: isGrounded ? "met" : "unmet", detail: "연관 전이 " + matchedTrans.length + "건 · 가설 " + matchedHyps.length + "건 대조" },
              { key: "exclusion", label: "비인과 이벤트 배제", status: "met", detail: "무관한 관측 전이 " + exclSource.length + "건 원인에서 분리" }
            ];

        var timelineEvents = Array.isArray(c.timeline_events) && c.timeline_events.length > 0
          ? c.timeline_events.map(function (te) {
              var teFinding = te ? evFindingName(te.title, c.summary) : null;
              return teFinding && teFinding.known ? Object.assign({}, te, { title: teFinding.name }) : te;
            })
          : [{ offset: "T0 (감지)", kind: isHypCase ? "hypothesis" : "incident", title: titleKo, source: actorKo, timestamp: c.opened_at || "", isCausal: true }].concat(
              matchedTrans.slice(0, 4).map(function (mt) {
                return { offset: "연관 전이", kind: "transition", title: hzResourceType(mt.subject_short || "관측 대상") + " (" + hzMode(mt.from_state) + " → " + hzMode(mt.to_state) + ")", source: mt.source_identity || "상태 전이 기록", timestamp: pickEventTimestamp(mt), isCausal: true };
              })
            );

        var humanizeHypText = function (rawText) {
          var s = hzCausalConcepts(evPlainCause(rawText));
          if (!s) return s;
          s = s.replace(/\(([a-z_]+)\s*(?:→|->)\s*([a-z_]+)\)/gi, function (_, a, b) {
            return "(" + hzMode(a) + " → " + hzMode(b) + ")";
          });
          s = s.replace(/\b\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})\b/g, function (iso) {
            return hzTimestamp(iso);
          });
          return s;
        };
        var competingHyps = Array.isArray(c.competing_hypotheses) && c.competing_hypotheses.length > 0
          ? c.competing_hypotheses.map(function (h) {
              if (!h || typeof h !== "object") return h;
              var ownCause = h.verdict !== "refuted";
              return Object.assign({}, h, {
                title: ownCause ? titleKo : humanizeHypText(h.title),
                verdictLabel: evVerdictKo(h.verdict, h.verdictLabel || h.verdict_label),
                evidenceAt: h.observed_at,
                targetLabel: h.subject_short || "",
                supporting: humanizeHypText(h.supporting),
                missingOrRefuting: humanizeHypText(h.missingOrRefuting || h.missing_or_refuting)
              });
            })
          : [
              {
                verdict: isGrounded ? "adopted" : "abstained",
                verdictLabel: isGrounded ? "근거 확인" : "판단 보류",
                title: titleKo,
                supporting: summaryKo,
                missingOrRefuting: isGrounded ? "운영 이력 및 관측 기록과 일치" : "이 사건과 직접 연결된 상태 변경·배포 기록이 없습니다."
              }
            ].concat(exclSource.slice(0, 2).map(function (ex) {
              return {
                verdict: "refuted",
                verdictLabel: "원인 아님",
                title: hzResourceType(ex.subject_short || "관측 대상") + " (" + hzMode(ex.from_state) + " → " + hzMode(ex.to_state) + ")",
                evidenceAt: pickEventTimestamp(ex),
                targetLabel: ex.subject_short || "",
                supporting: hzTimestamp(pickEventTimestamp(ex)) + "에 관측",
                missingOrRefuting: "이 사건과 추적 번호도 리소스 연결 관계도 맞지 않아 원인에서 제외했습니다."
              };
            }));

        var citations = (Array.isArray(c.evidence_citations) && c.evidence_citations.length > 0)
          ? c.evidence_citations.map(function (ec) {
              return Object.assign({}, ec, {
                title: String(ec.title || "").replace(/\s*\([a-z_]+(?:\.[a-z_]+)+\)$/, ""),
                summary: evPlainCause(ec.summary)
              });
            })
          : [];

        var targetKo = finding.target || "기록되지 않음";
        var blastRaw = c.blast_radius || null;
        var blastRadius = blastRaw
          ? {
              targetLabel: targetKo,
              targetIcon: blastRaw.target_icon || caseIcon,
              snapshotResources: blastRaw.snapshot_resources,
              snapshotLinks: blastRaw.snapshot_links,
              directAffectedCount: blastRaw.direct_affected_count,
              scopeNote: blastRaw.scope_note || ""
            }
          : {
              targetLabel: targetKo,
              targetIcon: caseIcon,
              snapshotResources: null,
              snapshotLinks: null,
              directAffectedCount: isGrounded ? Math.max(1, matchedTrans.length) : null,
              scopeNote: isGrounded ? "관측된 직접 연관 근거 기준" : "직접 인과 경로 미확정으로 영향 반경 추측 보류 (미측정)"
            };

        newMap[key] = {
          corr: c.correlation_id,
          caseKind: c.case_kind || "incident",
          incidentId: c.canonical_incident_id || "",
          statusRaw: isGrounded ? "grounded" : "abstained",
          severityRaw: c.projected_severity || "",
          actorRaw: c.actor || "",
          openedAt: c.opened_at || "",
          title: key + " · " + titleKo + (finding.target ? (" · " + finding.target) : ""),
          name: titleKo,
          targetName: finding.target,
          ruleId: hypRuleId || finding.ruleId,
          severityLabel: sevKo,
          summaryText: summaryKo + " " + outcomeKo,
          sub: (isGrounded ? "핵심 결론: 관측 이력과 직접 근거가 확인되었습니다." : "핵심 결론: 직접 인과 근거가 부족해 원인을 단정하지 않고 보류했습니다.") + " (심각도 " + sevKo + " · " + stateKo + ")",
          badgeTone: isGrounded ? "live" : "human",
          badgeLabel: isGrounded ? ("근거 확인 · " + stateKo) : ("판단 보류 · " + stateKo),
          causalGates: causalGates,
          timelineEvents: timelineEvents,
          competingHypotheses: competingHyps,
          blastRadius: blastRadius,
          linkedHil: Array.isArray(c.linked_hil) ? c.linked_hil : [],
          additionalChecks: isGrounded ? [] : [
            "이 사건 전후의 배포·설정 변경 기록이 있는지 운영 이력에서 확인",
            "대상 리소스의 상태 변경 기록과 연결 관계가 최신으로 수집되고 있는지 확인"
          ],
          nodes: [
            {
              id: "root", x: 12,
              role: isHypCase ? "정책 위반 가설" : "사건 트리거", roleColor: "var(--sig-sec-text)", stroke: "var(--sig-sec)",
              icon: caseIcon,
              title: titleKo,
              sub: "심각도 " + sevKo + " · " + stateKo,
              detail: summaryKo + " " + outcomeKo,
              uncertain: !isGrounded
            },
            node2,
            {
              id: "fail", x: 552,
              role: "현재 상태", roleColor: isGrounded ? "var(--sig-live-text)" : "var(--sig-human-text)", stroke: isGrounded ? "var(--sig-live)" : "var(--sig-human)",
              icon: caseIcon,
              title: "상태: " + stateKo,
              evidenceAt: c.state_at || "",
              sub: "이력 " + (c.history_count || 1) + "건 · " + (isGrounded ? "근거 검증" : "보류"),
              detail: "현재 사건 상태는 '" + stateKo + "'이며, " + (isGrounded ? "직접 관측·감사 근거와 일치합니다." : "직접 인과 경로가 미확정되어 원인을 단정하지 않고 보류했습니다.")
            }
          ],
          edges: [
            { x1: 208, x2: 282, label: isGrounded ? (isHypCase ? "규칙 일치" : "전이 관측") : "근거 부족" },
            { x1: 478, x2: 552, label: sevKo }
          ],
          excluded: exclSource.map(function (tr, ei) {
            return {
              id: "ex-live-" + ei,
              evidenceAt: pickEventTimestamp(tr),
              targetLabel: tr.subject_short || "",
              title: hzResourceType(tr.subject_short || "관측 대상") + " (" + hzMode(tr.from_state) + " → " + hzMode(tr.to_state) + ")",
              reason: hzTimestamp(pickEventTimestamp(tr)) + "에 관측된 상태 전이이나 이 사건과의 직접 인과 경로가 입증되지 않아 원인에서 분리했습니다."
            };
          }),
          citations: citations,
          actionNote: isGrounded ? "" : "원인이 확인되기 전에는 자동 조치나 되돌리기를 제안하지 않습니다.",
          actions: (isHypCase ? [] : [
            { label: "장애 대응 화면 열기", href: buildPanelItemUrl("incidents", c.canonical_incident_id || key) }
          ]).concat([
            { label: "이 사건의 운영 이력 보기", tab: "audit" },
            { label: "AI 채팅으로 추가 원인 조사 질의", chat: true }
          ]),
          abstainedTitle: isGrounded ? "원인으로 보지 않은 신호" : "원인을 정할 근거가 부족합니다",
          abstainedBody: isGrounded
            ? ("최근 상태 변경 기록 " + transitions.length + "건 중 이 사건과 직접 연결되지 않은 변경은 원인에서 제외했습니다.")
            : ("최근 상태 변경 기록 " + transitions.length + "건에서 이 사건과 직접 연결된 변경을 찾지 못했습니다.")
        };
        selOpts.push({ value: key, label: key + " · " + titleKo + " (" + (isGrounded ? "근거 확인" : "보류") + ")" });
      });

      /* Phase 1 live uplift: surface recent_hypotheses from audit_log as selectable policy hypothesis cases if backend hasn't merged them yet */
      var hasHypInCases = cases.some(function (c) { return c.case_kind === "hypothesis"; });
      if (!hasHypInCases && hyps.length > 0) {
        var hypRepeatMap = {};
        hyps.forEach(function (h) {
          var rk = (h.rule_id || "") + "|" + (h.target_short || "");
          hypRepeatMap[rk] = (hypRepeatMap[rk] || 0) + 1;
        });
        var seenRuleKeys = {};
        hyps.forEach(function (h) {
          var hCorr = h.correlation_id || "";
          var hRule = h.rule_id || "";
          var hSeq = Number(h.seq || 0);
          var hTarget = h.target_short || "";
          var dedupK = hRule + "|" + hTarget;
          if ((hCorr && seenLiveCorrs[hCorr]) || seenRuleKeys[dedupK]) return;
          seenRuleKeys[dedupK] = true;
          var repeatCount = hypRepeatMap[dedupK] || 1;
          var hKey = "HYP-" + hSeq;
          var ruleKo = h.rule_label_ko || hzRuleId(hRule || "정책 위반 가설");
          var hName = opsUnmetPolicyKo(opsRuleNameKo(hRule) || ruleKo);
          var hIcon = h.target_icon || rcaIconForText(hRule + " " + (h.rca_cause || ""));
          var causeRaw = evPlainCause(h.rca_cause, Boolean(opsRuleNameKo(hRule))) || "정책 기준선 위반 원인 가설이 기록되었습니다.";
          effectiveGrounded += 1;
          newMap[hKey] = {
            corr: hCorr,
            caseKind: "hypothesis",
            repeatCount: repeatCount,
            incidentId: "",
            statusRaw: "grounded",
            severityRaw: h.severity || "",
            actorRaw: h.actor || "Mimir",
            openedAt: h.created_at || "",
            title: hKey + " · " + hName + (hTarget ? (" · " + hTarget) : ""),
            name: hName,
            targetName: hTarget,
            ruleId: hRule,
            severityLabel: h.severity ? hzSeverity(h.severity) : "",
            summaryText: causeRaw + " 규칙 평가 결과가 근거이며, 리소스는 변경하지 않았습니다.",
            sub: "핵심 결론: OPA 정책 규칙 평가에서 도출된 원인 가설이 운영 이력(#" + hSeq + ")에 봉인되었습니다. (반복 " + repeatCount + "건 · 감시 전용)",
            badgeTone: "live",
            badgeLabel: "근거 확인 · 정책 가설 기록",
            causalGates: [
              { key: "temporal", label: "시간 선행성 (Δt)", status: "not-measured", detail: "단일 정책 평가 기록(#" + hSeq + ") · 선행 전이 Δt 미측정" },
              { key: "topology", label: "온톨로지 의존 경로", status: hTarget ? "met" : "not-measured", detail: hTarget ? ("규칙 " + (hRule || "OPA") + " · 대상 " + hTarget + " 매칭") : ("규칙 " + (hRule || "OPA") + " 유형 매칭 · 개별 인스턴스 경로 미측정") },
              { key: "evidence", label: "독립 관측 근거", status: "met", detail: "운영 이력 #" + hSeq + " (원인 분석 가설) 검증 완료 · 반복 " + repeatCount + "건" },
              { key: "exclusion", label: "비인과 이벤트 배제", status: "met", detail: "무관한 상태 전이 " + Math.min(3, transitions.length) + "건 분리" }
            ],
            timelineEvents: [
              { offset: "#" + hSeq, kind: "hypothesis", title: ruleKo + " 위반 원인 가설 도출", source: "원인 분석 엔진 (Mimir)", timestamp: h.created_at || "", isCausal: true }
            ],
            competingHypotheses: [
              { verdict: "adopted", verdictLabel: "정책 근거 확인", title: ruleKo, supporting: causeRaw, missingOrRefuting: "OPA Rego 결정론 규칙 평가로 검증됨 (감시 전용)" }
            ],
            blastRadius: {
              targetLabel: hTarget || ruleKo,
              targetIcon: hIcon,
              snapshotResources: null,
              snapshotLinks: null,
              directAffectedCount: hTarget ? 1 : null,
              scopeNote: hTarget ? "정책 위반 규칙 매칭 대상 (감시 전용 · 자동 변경 없음)" : "정책 규칙 유형 매칭 · 개별 영향 인스턴스 수 미측정"
            },
            linkedHil: [],
            additionalChecks: [],
            nodes: [
              { id: "root", x: 12, role: "정책 위반 가설", roleColor: "var(--sig-sec-text)", stroke: "var(--sig-sec)", icon: hIcon, title: ruleKo, sub: "규칙 " + (hRule || "OPA"), detail: causeRaw },
              { id: "prop", x: 282, role: "결정론 규칙 평가", roleColor: "var(--sig-sre-text)", stroke: "var(--sig-sre)", icon: "/agent-icons/forseti.svg", title: "OPA Rego 기준 대조", sub: "감사 #" + hSeq + " · T0/T1", detail: causeRaw },
              { id: "fail", x: 552, role: "현재 상태", roleColor: "var(--sig-live-text)", stroke: "var(--sig-live)", icon: "/agent-icons/mimir.svg", title: "상태: 정책 가설 기록", sub: "반복 " + repeatCount + "건 · 감시 전용", detail: "운영 이력 #" + hSeq + "에 원인 분석 가설이 기록되었습니다. 실제 변경은 담당자 승인 절차를 거칩니다." }
            ],
            edges: [
              { x1: 208, x2: 282, label: "규칙 일치" },
              { x1: 478, x2: 552, label: h.severity ? hzSeverity(h.severity) : "기록" }
            ],
            excluded: transitions.slice(0, 3).map(function (tr, ei) {
              return {
                id: "ex-hyp-" + hSeq + "-" + ei,
                evidenceAt: pickEventTimestamp(tr),
                targetLabel: tr.subject_short || "",
                title: hzResourceType(tr.subject_short || "관측 대상") + " (" + hzMode(tr.from_state) + " → " + hzMode(tr.to_state) + ")",
                reason: hzTimestamp(pickEventTimestamp(tr)) + "에 관측된 상태 전이이나 이 정책 가설과의 직접 인과 경로가 없어 분리했습니다."
              };
            }),
            citations: [
              { sourceTag: "감사 #" + hSeq, title: ruleKo, summary: causeRaw, timestamp: h.created_at || "", tab: "audit", auditSeq: hSeq }
            ],
            actionNote: "",
            actions: [
              { label: "운영 규칙 카탈로그 확인", href: "/governance/rules" },
              { label: "AI 채팅으로 교정 방안 질의", chat: true }
            ],
            abstainedTitle: "원인으로 보지 않은 신호",
            abstainedBody: "최근 상태 변경 기록 " + transitions.length + "건 중 이 사건과 직접 연결되지 않은 변경은 원인에서 제외했습니다."
          };
          selOpts.push({ value: hKey, label: hKey + " · " + ruleKo + " (정책 가설)" });
        });
      }

      var totalDisplayCases = Object.keys(newMap).length;
      var effectiveAbstained = Math.max(0, totalDisplayCases - effectiveGrounded);
      syncRcaStatStripAttrs(totalDisplayCases, effectiveGrounded, effectiveAbstained, transCount, hypCount);

      RCA_CASES = newMap;
      var keys = Object.keys(newMap);
      if (!newMap[rcaState.caseId]) {
        rcaState.caseId = keys[0];
        rcaState.selectedId = "root";
      }
      setSelectOptions(document.getElementById("evRcaCaseSelect"), selOpts, rcaState.caseId);
      renderRca();
      if (fromPulse) {
        shimmerPulse(document.getElementById("evRcaStatDone") && document.getElementById("evRcaStatDone").closest(".stat-pill"), 1200);
        shimmerBorder(document.getElementById("evRcaStatusBadge"), 1100);
      } else {
        applyDeepLinkForPanel("rca");
      }
    }

    function hydrateBrowserFromLive(d, fromPulse) {
      var data = d.data || {};
      var items = Array.isArray(data.items) ? data.items : [];
      var sum = data.summary || { total: items.length, injection_blocked: 0, legal_hold: 0, withheld: null };
      var totalNum = typeof sum.total === "number" ? sum.total : items.length;
      var injNum = typeof sum.injection_blocked === "number" ? sum.injection_blocked : 0;
      var holdNum = typeof sum.legal_hold === "number" ? sum.legal_hold : 0;

      var elTotal = document.getElementById("evBeStatTotal");
      var elInj = document.getElementById("evBeStatInj");
      var elHold = document.getElementById("evBeStatHold");
      if (elTotal) elTotal.textContent = fmtNum(totalNum) + "건";
      setPillDrawerAttrs("evBeStatTotal", "격리 브라우저 수집 보관소 (실측)", "보관 아티팩트|" + fmtNum(totalNum) + "건;원문 노출|차단(안전 경계)", "조회 원천|웹 수집 보관소");
      if (elInj) elInj.textContent = fmtNum(injNum) + "건";
      setPillDrawerAttrs("evBeStatInj", "신뢰 경계 보호 (실측)", "인젝션 차단|" + fmtNum(injNum) + "건;자동 권한 부여|불가", "조회 원천|웹 수집 보관소");
      if (elHold) elHold.textContent = fmtNum(holdNum) + "건";
      setPillDrawerAttrs("evBeStatHold", "법적 보류 보관 정책 (실측)", "자동 삭제 중지|" + fmtNum(holdNum) + "건;해제 권한|감사 책임자 승인 필요", "조회 원천|웹 수집 보관소");

      var withheld = data.withheld || (sum && sum.withheld) || null;
      if (withheld && typeof withheld === "object" && typeof withheld.total === "number") {
        setBrowserWithheldStrip("보류된 스냅샷 (Withheld " + fmtNum(withheld.total) + "건)", [
          "메타데이터 오류: ", mk("strong", { text: fmtNum(withheld.metadata_error || 0) + "건" }),
          " · 신뢰 검증 실패: ", mk("strong", { text: fmtNum(withheld.trust_failed || 0) + "건" }),
          " · 격리 미검증: ", mk("strong", { text: fmtNum(withheld.isolation_unverified || 0) + "건" })
        ]);
      } else {
        setBrowserWithheldStrip("보류된 스냅샷 (미측정)", "보류 스냅샷 집계 원천이 수집되지 않았습니다 (예제값 또는 0으로 대체하지 않음).");
      }

      var prevBeIds = {};
      ARTIFACTS.forEach(function (a) { prevBeIds[a.id] = true; });
      ARTIFACTS = items.map(function (a) {
        var inj = Number(a.injection_count || 0);
        var held = !!a.legal_hold;
        return {
          id: a.artifact_id || "art",
          host: a.canonical_source_url || "-",
          finalHost: a.canonical_final_url || a.canonical_source_url || "-",
          redirectPolicy: (a.canonical_source_url === a.canonical_final_url) ? "리다이렉트 없음" : "리다이렉트 기록됨",
          policy: (a.policy_id || "policy") + "@v" + (a.policy_version || 1),
          capturedRaw: a.captured_at || pickEventTimestamp(a) || "",
          captured: hzKstTimestamp(a.captured_at || pickEventTimestamp(a)),
          sizeBytes: (a.size_bytes != null ? Number(a.size_bytes)
            : (a.byte_size != null ? Number(a.byte_size)
              : (a.content_length != null ? Number(a.content_length)
                : (a.artifact_size_bytes != null ? Number(a.artifact_size_bytes) : null)))),
          failureReason: String(a.failure_reason || a.error_reason || a.capture_error || a.withheld_reason || (String(a.status || "").toLowerCase() === "failed" ? "웹 수집 실행 실패" : "")).trim(),
          retention: held ? "held" : "retained",
          retentionLabel: held ? "자동 삭제 중지 (법적 보류)" : ("정상 보관 (만료 " + hzKstTimestamp(a.expires_at) + ")"),
          finding: inj > 0 ? "present" : "clear",
          injectionCount: inj,
          tone: inj > 0 ? "sec" : (held ? "human" : "live"),
          status: inj > 0 ? ("인젝션 차단 (" + inj + "건)") : (held ? "법적 보류 · 검증됨" : "검증됨"),
          hash: a.content_digest || a.screenshot_hash || "-",
          selectors: Number(a.selector_count || 0),
          redactions: Number(a.redaction_count || 0),
          digests: { dom: !!a.snapshot_hash, text: !!a.text_hash, screenshot: !!a.screenshot_hash },
          holdRef: a.legal_hold_ref || "해당 없음",
          runtime: (a.browser_version || "isolated-browser") + " · 감사 연계 " + (a.chain_of_custody_audit_ref || "-"),
          previewDesc: "격리 브라우저 메타데이터 및 3종 검증 지문만 안전하게 보관 중입니다. 원시 HTML 및 스크립트는 노출하지 않습니다."
        };
      });
      liveHydrationFlags.browser = true;
      livePanelStatus["browser-evidence"] = "measured";
      renderBrowserEvidence();
      if (fromPulse) {
        ARTIFACTS.forEach(function (a) {
          if (!prevBeIds[a.id]) {
            var card = Array.prototype.find.call(document.querySelectorAll("#evBeGallery [data-be-id]"), function (el) {
              return el.getAttribute("data-be-id") === a.id;
            });
            if (card) shimmerPulse(card, 1500);
          }
        });
      } else {
        applyDeepLinkForPanel("browser-evidence");
      }
    }

    function hydrateConversationsFromLive(d, fromPulse) {
      var data = d.data || {};
      var items = Array.isArray(data.items) ? data.items : (Array.isArray(data.conversations) ? data.conversations : []);
      var prevConvIds = {};
      CONVERSATIONS.forEach(function (c) { prevConvIds[c.id] = true; });
      CONVERSATIONS = items.map(function (c, idx) {
        var cid = c.conversation_id || c.id || ("conv-" + idx);
        var created = pickEventTimestamp(c);
        var shortTime = hzLocalClock(created);
        var summaryTxt = (!c.summary || /^Operational posture notification delivered$/i.test(String(c.summary).trim()))
          ? "운영 상태 알림이 정상 전달되었습니다."
          : c.summary;
        var mapTurn = function (t) {
          var role = (t && (t.role === "operator" || t.role === "user")) ? "operator" : "assistant";
          return {
            role: role,
            author: (t && t.author) || (role === "operator" ? "운영자" : "Bragi"),
            icon: safeAssetSrc((t && t.icon) || (role === "operator" ? "/agent-icons/odin.svg" : "/agent-icons/bragi.svg")),
            time: (t && t.time) ? hzLocalClock(t.time) : shortTime,
            text: (t && (t.text || t.content)) || summaryTxt
          };
        };
        var mappedTurns = (Array.isArray(c.turns) && c.turns.length > 0)
          ? c.turns.map(mapTurn)
          : [
              {
                role: "assistant",
                author: "Bragi",
                icon: "/agent-icons/bragi.svg",
                time: shortTime,
                text: summaryTxt + " (" + (c.channel_label || "웹 콘솔") + " · " + (c.status_ko || "전달 완료") + ")"
              }
            ];
        var mappedBefore = Array.isArray(c.before) ? c.before.map(mapTurn) : [];
        var mappedAfter = Array.isArray(c.after) ? c.after.map(mapTurn) : [];
        var mappedRefs = (Array.isArray(c.refs) && c.refs.length > 0)
          ? c.refs.map(String)
          : [
              "채널: " + (c.channel_label || c.channel_kind || "웹 콘솔"),
              "전달 ID: " + (c.delivery_id || cid)
            ];
        var mappedIncident = (c.incident && typeof c.incident === "object")
          ? c.incident
          : {
              isIncident: false,
              id: c.delivery_id || cid,
              title: "채널 전달 상태: " + (c.status_ko || hzMode(c.state) || "전달 완료") + " (시도 " + (c.attempt_count || 1) + "회)",
              status: c.status_ko || "전달 완료",
              tone: c.state === "failed" ? "sec" : "live"
            };
        return {
          id: cid,
          sessionId: c.session_id || c.conversation_id || cid,
          distinctChip: "전달 #" + (idx + 1),
          title: summaryTxt,
          channel: c.channel_label || c.channel_kind || "웹 콘솔",
          time: created || "",
          shortTime: shortTime,
          tone: c.state === "failed" ? "sec" : "live",
          status: c.status_ko || hzMode(c.state) || "전달 완료",
          roles: Array.isArray(c.roles) && c.roles.length ? c.roles : mappedTurns.map(function (t) { return t.role; }),
          corr: c.correlation_id || c.delivery_id || cid,
          incident: mappedIncident,
          refs: mappedRefs,
          before: mappedBefore,
          turns: mappedTurns,
          after: mappedAfter
        };
      });
      liveHydrationFlags.conv = true;
      livePanelStatus["conversation-search"] = "measured";
      renderConversations();
      if (fromPulse) {
        var matchedNewConv = false;
        CONVERSATIONS.forEach(function (c) {
          if (!prevConvIds[c.id]) {
            matchedNewConv = true;
            var cvBtn = Array.prototype.find.call(document.querySelectorAll("#evConvList [data-conv-id]"), function (el) {
              return el.getAttribute("data-conv-id") === c.id;
            });
            if (cvBtn) shimmerPulse(cvBtn, 1500);
          }
        });
        if (!matchedNewConv) {
          var firstCv = document.querySelector("#evConvList .wb-item");
          if (firstCv) shimmerBg(firstCv, 1000);
        }
      } else {
        applyDeepLinkForPanel("conversation-search");
      }
    }

    function hydrateReportsFromLive(d, fromPulse) {
      var data = d.data || {};
      var items = Array.isArray(data.items) ? data.items : [];

      REPORTS = items.map(function (r) {
        var metrics = Array.isArray(r.metrics) ? r.metrics : [];
        var rows = Array.isArray(r.rows) ? r.rows.map(function (row) {
          return {
            item: row.item || "-",
            owner: row.owner || "-",
            result: row.result || "-",
            asOf: row.as_of || row.asOf || "-"
          };
        }) : [];
        var sources = Array.isArray(r.sources) ? r.sources.map(function (s) {
          return {
            name: s.name || "-",
            state: s.state || "실측",
            tone: safeTone(s.tone || "live"),
            asOf: s.as_of || s.asOf || "실시간 DB"
          };
        }) : [];
        return {
          id: r.id || "report-live",
          title: r.title || "운영 보고서 (실시간)",
          version: r.version || "v1-live",
          category: r.category || "감사 · 운영",
          status: r.status || "수집 완료",
          tone: safeTone(r.tone || "live"),
          availLabel: r.avail_label || "실제 운영 데이터 수집 완료",
          provKind: r.prov_kind || "실제 운영 데이터 (읽기 전용)",
          generatedAt: r.generated_at || data.generated_at || "미측정",
          scopeQualifier: r.scope_qualifier || "",
          integritySummary: r.integrity_summary || "",
          executiveHighlights: Array.isArray(r.executive_highlights) ? r.executive_highlights : [],
          scorecards: Array.isArray(r.scorecards) ? r.scorecards.map(function (sc) {
            return {
              area: sc.area || "",
              headline: sc.headline || "-",
              detail: (window.fdaiIsEn && window.fdaiIsEn()) ? (sc.detail || sc.detail_ko || "") : (sc.detail_ko || sc.detail || ""),
              scopeLabel: sc.scope_label || sc.scopeLabel || "",
              ratio: typeof sc.ratio === "number" ? sc.ratio : null,
              ratioLabel: sc.ratio_label || sc.ratioLabel || "",
              tone: safeTone(sc.tone || "neutral")
            };
          }) : [],
          decisions: Array.isArray(r.decisions) ? r.decisions.map(function (dec) {
            return {
              kind: dec.kind || "검토 권고",
              severity: dec.severity || "",
              tone: safeTone(dec.tone || "human"),
              title: dec.title || "-",
              reason: dec.reason || "",
              impact: dec.impact || "",
              owner: dec.owner || "지정 필요",
              timeKind: dec.time_kind || dec.timeKind || "",
              dueAt: dec.due_at || dec.dueAt || "지정 필요"
            };
          }) : [],
          charts: r.charts && typeof r.charts === "object" ? r.charts : {},
          blindSpots: Array.isArray(r.blind_spots) ? r.blind_spots : [],
          metricsByWin: { "24h": metrics, "7d": metrics, "30d": metrics, "90d": metrics },
          rows: rows,
          sources: sources
        };
      });
      applyLiveScopesToSelects(data.available_scopes, data.ontology_resource_count);
      liveHydrationFlags.reports = true;
      livePanelStatus.reports = "measured";
      renderReports();
      if (fromPulse) {
        shimmerBorder(document.getElementById("evRepAvailBadge"), 1100);
        var firstKpi = document.querySelector("#evRepMetrics .ev-report-kpi");
        if (firstKpi) shimmerPulse(firstKpi, 1300);
      } else {
        applyDeepLinkForPanel("reports");
      }
    }

    /* Unified URL query-filter & deep-link resolver for all 6 Evidence panels
       Supports ?item= (with/without prefix), ?node=, ?span=, ?q=, ?severity=, ?actor=, ?status=, ?window=, ?scope=, ?report_id= */
    var lastAppliedDeepLinkKey = "";
    var deepLinkFallbackTried = {};

    function getEvidenceUrlParams() {
      try {
        return new URLSearchParams(location.search || "");
      } catch (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
        return new URLSearchParams();
      }
    }

    function ensureSelectHasOption(sel, value, label) {
      if (!sel || !value) return;
      var exists = Array.prototype.some.call(sel.options, function (o) { return o.value === value; });
      if (!exists) {
        var opt = document.createElement("option");
        opt.value = value;
        opt.textContent = label || value;
        sel.appendChild(opt);
      }
      sel.value = value;
    }

    function setPanelDeepLinkNotice(panelId, notice) {
      var sec = document.querySelector('section.panel-view[data-panel-id="' + panelId + '"]');
      if (!sec) return;
      var existing = sec.querySelector('.ev-deeplink-notice[data-dl-notice-panel="' + panelId + '"]');
      if (!notice || !notice.text) {
        if (existing && existing.parentNode) existing.parentNode.removeChild(existing);
        return;
      }
      var tone = safeTone(notice.tone || "neutral");
      var dotColor = tone === "sec" ? "var(--sig-sec)" : (tone === "human" ? "var(--sig-human)" : (tone === "live" ? "var(--sig-live)" : "var(--cs-text-soft)"));
      var actions = [];
      if (notice.actionLabel && typeof notice.onAction === "function") {
        actions.push(mk("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          "data-action-surface": "none",
          text: notice.actionLabel,
          onClick: notice.onAction
        }));
      }
      actions.push(mk("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        "data-action-surface": "none",
        "aria-label": "안내 배너 닫기",
        text: "닫기",
        onClick: function () { setPanelDeepLinkNotice(panelId, null); }
      }));
      var banner = mk("div", {
        className: "ev-deeplink-notice",
        role: "status",
        "aria-live": "polite",
        "data-dl-notice-panel": panelId
      }, [
        mk("div", { className: "ev-deeplink-notice-copy" }, [
          mk("span", { className: "cs-dot", style: { background: dotColor }, "aria-hidden": "true" }),
          mk("span", { text: notice.text })
        ]),
        mk("div", { className: "ev-deeplink-notice-actions" }, actions)
      ]);
      if (existing && existing.parentNode) {
        existing.parentNode.replaceChild(banner, existing);
      } else {
        sec.insertBefore(banner, sec.firstChild);
      }
    }

