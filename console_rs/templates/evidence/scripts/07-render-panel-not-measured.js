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
        applyAuditKpiCard("evAuditKpiAll", "미측정", rTxt, "전체 감사 기록 (미측정)", "not-measured", "실시간 운영 이력에 연결할 수 없어 미측정으로 표시합니다.");
        applyAuditKpiCard("evAuditKpiApproval", "미측정", "미측정", "담당자 승인 · 정책 차단 (미측정)", "not-measured", rTxt);
        applyAuditKpiCard("evAuditKpiAction", "미측정", "미측정", "실행 완료 · 롤백 복구 (미측정)", "not-measured", rTxt);
        applyAuditKpiCard("evAuditKpiIntegrity", "미측정", "원장 무결성 확인 불가", "원장 무결성 (미측정)", "not-measured", rTxt);
        renderAuditRatioBar(null, false);
        setSelectOptions(document.getElementById("evAuditAgent"), [{ value: "all", label: "주체: 전체" }], "all");
        var moreBar = document.getElementById("evAuditMoreBar");
        if (moreBar) moreBar.hidden = true;
        renderAuditList();
      } else if (panelId === "trace") {
        TRACES = {};
        traceState.id = "";
        setSelectOptions(document.getElementById("evTraceSelector"), [{ value: "", label: "미측정 (실시간 추적 원천 연결 불가)" }], "");
        var tc = document.getElementById("evTraceStatCount");
        if (tc) tc.textContent = "미측정";
        setPillDrawerAttrs("evTraceStatCount", "미측정 (not-measured)", "상태|미측정;사유|" + rTxt);
        setPillDrawerAttrs("evTraceStatDuration", "미측정 (not-measured)", "상태|미측정;사유|" + rTxt);
        setPillDrawerAttrs("evTraceStatComplete", "미측정 (not-measured)", "상태|미측정;사유|" + rTxt);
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

    function restoreSampleDatasets() {
      resetAllEvidenceFiltersForModeSwitch();
      AUDIT_RECORDS = SAMPLE_AUDIT_RECORDS.slice();
      TRACES = Object.assign({}, SAMPLE_TRACES);
      RCA_CASES = Object.assign({}, SAMPLE_RCA_CASES);
      ARTIFACTS = SAMPLE_ARTIFACTS.slice();
      CONVERSATIONS = SAMPLE_CONVERSATIONS.slice();
      REPORTS = SAMPLE_REPORTS.slice();
      liveHydrationFlags = { audit: false, trace: false, rca: false, browser: false, conv: false, reports: false };
      livePanelStatus = {
        audit: "sample",
        trace: "sample",
        rca: "sample",
        "browser-evidence": "sample",
        "conversation-search": "sample",
        reports: "sample"
      };
      lastTraceRenderSig = "";
      lastRcaSvgSig = "";
      lastReportChartsSig = "";
      corrTimelineCacheBySeq = {};
      abortAllPanelChannels();
      livePanelReason = {};
      auditLiveMeta = { nextBeforeSeq: null, hasMore: false, totalCount: 0, loading: false, serverQuery: "", serverAgent: "" };
      knownLiveAuditAgents = {};
      auditState.corr = "";
      var trResetBtnSample = document.getElementById("evTraceLookupReset");
      if (trResetBtnSample) trResetBtnSample.hidden = true;
      closeAllActionMenus();

      auditState.selectedSeq = 86647;
      setAuditDrawerOpen(false);
      applyAuditKpiCard(
        "evAuditKpiAll", "14,210건", "표본 12건 로드 · 클릭하여 전체 보기",
        "전체 감사 기록 (최근 30일 · Sample)", "14,210건",
        "실행 전 의도 기록과 실행 후 독립 검증을 거친 모든 운영·승인·관측 이력을 표시합니다. 클릭하면 전체 보기로 전환합니다."
      );
      applyAuditKpiCard(
        "evAuditKpiApproval", "481건", "승인자·실행자 분리 100% 준수",
        "담당자 승인 · 정책 차단 (Sample)", "481건",
        "승인자 식별자와 실행자 식별자를 100% 분리 기록하며 고위험 정책 위반은 자동 차단합니다."
      );
      applyAuditKpiCard(
        "evAuditKpiAction", "12건 롤백", "독립 효과 검증 · 복구 12/12 완료",
        "실행 완료 · 롤백 복구 (Sample)", "12건 롤백",
        "실행 후 독립 관측으로 실제 효과를 확인했으며 회귀 감지 시 12/12건 안전 복구했습니다."
      );
      applyAuditKpiCard(
        "evAuditKpiIntegrity", "검증됨 · 위변조 0건", "변경 불가 운영 이력 · 민감정보 자동 마스킹",
        "원장 무결성 자동 검증 (Sample)", "결손 0건",
        "수정·삭제가 불가능한 변경 불가 운영 이력으로 위변조 여부를 자동 검증합니다."
      );
      renderAuditRatioBar({ total: 14210, approval: 481, action: 312, observe: 13417 }, true);
      setSelectOptions(document.getElementById("evAuditAgent"), SAMPLE_AUDIT_AGENT_OPTIONS, "all");
      auditState.agent = "all";
      var moreBar = document.getElementById("evAuditMoreBar");
      if (moreBar) moreBar.hidden = true;

      traceState = { id: "corr-8a91f", spanIdx: 3 };
      setSelectOptions(document.getElementById("evTraceSelector"), SAMPLE_TRACE_OPTIONS, "corr-8a91f");
      var tc = document.getElementById("evTraceStatCount");
      if (tc) tc.textContent = "12,840개";
      setPillDrawerAttrs("evTraceStatCount", "최근 24시간 · 운영 이력 기준 (Sample)", "전체 추적 사건|12,840개;사건 추적 연결률|100%;누락 링크|0건");
      setPillDrawerAttrs("evTraceStatDuration", "단계별 소요 시간 집계 (Sample)", "현재 선택 추적|corr-8a91f;총 소요 시간|4.8초;목표 기준|5.0초 이내");
      setPillDrawerAttrs("evTraceStatComplete", "입력 → 규칙 → 온톨로지 → 판정 → 감사 (Sample)", "계통 단절|0건;출처 신선도|12초 이내;결정론적 처리|T0/T1 우선");

      rcaState = { caseId: "rca-441", selectedId: "root", showExcluded: true };
      setSelectOptions(document.getElementById("evRcaCaseSelect"), SAMPLE_RCA_OPTIONS, "rca-441");
      var rcaDone = document.getElementById("evRcaStatDone");
      var rcaRate = document.getElementById("evRcaStatRate");
      var rcaTime = document.getElementById("evRcaStatTime");
      if (rcaDone) rcaDone.textContent = "14건 (확정 13 · 보류 1)";
      if (rcaRate) rcaRate.textContent = "92.8%";
      if (rcaTime) rcaTime.textContent = "42초";
      setPillDrawerAttrs("evRcaStatDone", "최근 7일 · Mimir 인과 그래프 (Sample · 표본 2건 로드)", "완료된 분석|14건 (표본 2건 로드);근거 확정|13건;근거 부족 보류|1건");
      setPillDrawerAttrs("evRcaStatRate", "상관·인과 분리 검증 (Sample)", "근거 충족률|92.8%;원인 제외 분리|100%;판단 보류|1건");
      setPillDrawerAttrs("evRcaStatTime", "토폴로지·시계열 상관 탐색 (Sample)", "평균 분석 시간|42초;목표|60초 이내;주 분석 에이전트|Mimir · Muninn");

      beState.selectedId = "art-2026-901";
      var beTot = document.getElementById("evBeStatTotal");
      var beInj = document.getElementById("evBeStatInj");
      var beHold = document.getElementById("evBeStatHold");
      if (beTot) beTot.textContent = "28건";
      if (beInj) beInj.textContent = "1건";
      if (beHold) beHold.textContent = "2건";
      setPillDrawerAttrs("evBeStatTotal", "격리 브라우저 수집 보관소 (Sample)", "허용됨|28건;검증 지문 3종|스크린샷 · 텍스트 · DOM 구조;원문 노출|차단(안전 경계)");
      setPillDrawerAttrs("evBeStatInj", "신뢰 경계 보호 (Sample)", "인젝션 차단|1건;자동 권한 부여|불가;조치 상태|격리 완료");
      setPillDrawerAttrs("evBeStatHold", "Legal Hold 보관 정책 (Sample)", "자동 삭제 중지|2건;의미|만료일이 지나도 감사 보존;해제 권한|감사 책임자 승인 필요");
      setBrowserWithheldStrip("보류된 스냅샷 (Withheld 2건 · Sample)", [
        "메타데이터 오류: ", mk("strong", { text: "1건" }),
        " · 신뢰 검증 실패: ", mk("strong", { text: "1건" }),
        " · 격리 미검증: ", mk("strong", { text: "0건" })
      ]);

      var activeUrlSearch = getEvidenceUrlParams();
      var defaultSampleConvQ = (activeUrlSearch.has("q") || getUrlSelectedItem()) ? "" : "커넥션";
      convState = { selectedId: "conv-9102", q: defaultSampleConvQ, mode: "terms", role: "all", actor: "", status: "", severity: "", showCtx: false };
      var convInp = document.getElementById("evConvSearch");
      if (convInp) convInp.value = defaultSampleConvQ;

      repState = { selectedId: "weekly-operations-2026-w48", q: "", win: "7d", scope: "all", status: "", severity: "", actor: "", sortKey: "", sortDir: "asc" };
      setSelectOptions(document.getElementById("evRepScope"), SAMPLE_REP_SCOPE_OPTIONS, "all");
      setSelectOptions(document.querySelector("[data-sub-filter]"), SAMPLE_TOP_SUB_OPTIONS, "all");
      setSelectOptions(document.getElementById("evRepWindow"), SAMPLE_REP_WIN_OPTIONS, "7d");

      var activePanelSample = activeEvidencePanelId();
      applyUrlQueryFiltersForPanel(activePanelSample);
      renderAuditList();
      renderTrace();
      renderRca();
      renderBrowserEvidence();
      renderConversations();
      renderReports();
      applyDeepLinkForPanel(activePanelSample);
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
      var ruleLabel = (!isUnmappedRuleLabel)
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
        : rawTitle);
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
      return {
        seq: seq,
        dateGroup: datePart + " (운영 DB)",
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
        hasRealDiff: (item.category === "action" || item.category === "approval") && !!actionType,
        preLines: (item.category === "action" || item.category === "approval") && !!actionType
          ? [{ type: "del", text: "대상 리소스: " + targetLabel + (ruleLabel ? (" · 규칙: " + ruleLabel) : "") }]
          : [],
        postLines: (item.category === "action" || item.category === "approval") && !!actionType
          ? [{ type: "add", text: (item.status_ko || "기록됨") + " · " + (remediationLabel || actionLabel) }]
          : [],
        raw: item
      };
    }

    function syncLiveAuditKpis(d) {
      var data = d.data || {};
      var kpis = (data.summary && data.summary.kpis) || {};
      var total = auditPageTotal(data);
      var allLoaded = total !== null && AUDIT_RECORDS.length >= total;
      var totalText = total === null ? "미측정" : (fmtNum(total) + "건");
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
      applyAuditKpiCard(
        "evAuditKpiAll",
        totalText,
        "전체 누적 운영 이력 " + AUDIT_RECORDS.length + "건 로드 · 클릭하여 전체 보기",
        "전체 감사 기록 (전체 누적 실측 원장)",
        totalText,
        "PostgreSQL 운영 이력 실측 집계 (전체 누적 " + totalText + "). 클릭하면 전체 보기로 전환합니다."
      );
      applyAuditKpiCard(
        "evAuditKpiApproval",
        approval === null ? "미측정" : (fmtNum(approval) + "건"),
        approval === null ? "미측정" : "승인 요청 · 위험 게이트 실측 집계",
        "담당자 승인 · 정책 차단 (실측)",
        approval === null ? "미측정" : (fmtNum(approval) + "건"),
        "PostgreSQL 운영 이력에서 집계된 담당자 승인 요청 및 위험 정책 평가 기록입니다."
      );
      applyAuditKpiCard(
        "evAuditKpiAction",
        action === null ? "미측정" : (fmtNum(action) + "건 실행"),
        action === null ? "미측정" : (action === 0 ? "감시 전용 기준 · 자동 변경 0건" : "실측 실행 · 독립 효과 검증 연동"),
        "실행 완료 · 롤백 복구 (실측)",
        action === null ? "미측정" : (fmtNum(action) + "건"),
        action === null ? "실행 집계 미제공 (0으로 대체하지 않음)." : (action === 0 ? "현재 선택 범위에서 기록된 상태 변경 실행이 0건입니다." : "운영 원장에 기록된 실행 및 복구 건수입니다.")
      );
      var intLabel = intStatus === "not-measured" || gaps === null
        ? "미측정"
        : (verified ? (auditIntegrityScope(integrity) + "검증됨 · 결손 0건") : ("경고 · 결손 " + gaps + "건"));
      var intSub = intStatus === "not-measured" || gaps === null
        ? "무결성 검사 미수행 (0으로 대체하지 않음)"
        : ("점검 시각 " + (String(lastAuditVerifiedAt || "").includes("KST") ? lastAuditVerifiedAt : (lastAuditVerifiedAt + " KST")) + " · 결손 " + gaps + "건");
      applyAuditKpiCard(
        "evAuditKpiIntegrity",
        intLabel,
        intSub,
        "원장 무결성 자동 검증 (실측)",
        intLabel,
        auditIntegrityScope(integrity)
          ? ("가장 최근 기록 " + integrity.checked_window + "건의 해시 연결만 다시 계산한 결과입니다. 그 이전 기록은 이 점검에 포함되지 않습니다.")
          : "변경 불가 운영 이력의 위변조 방지 연결 검증 결과입니다."
      );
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
      var opts = [{ value: "all", label: "주체: 전체" }];
      Object.keys(knownLiveAuditAgents).forEach(function (k) {
        opts.push({ value: k, label: knownLiveAuditAgents[k] });
      });
      if (cur !== "all" && !knownLiveAuditAgents[cur]) {
        opts.push({ value: cur, label: cur });
      }
      setSelectOptions(sel, opts, cur);
      auditState.agent = cur;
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
      add("agent", st.agent);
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
      if (!isEvidenceLiveMode() || !auditLiveMeta.hasMore) {
        var shown = filteredAuditRecords();
        done(shown, { complete: true, matching: isEvidenceLiveMode() ? matching : shown.length });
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
      if (!isEvidenceLiveMode()) return;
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
        if ((res && res.aborted) || !isEvidenceLiveMode()) {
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
      if (!isEvidenceLiveMode()) return;
      var items = (d.data && Array.isArray(d.data.items)) ? d.data.items : [];
      var isDbFiltered = d.source === "postgres-direct";
      auditLiveMeta.serverQuery = isDbFiltered ? (auditState.q || "").trim().toLowerCase() : "";
      auditLiveMeta.serverAgent = (isDbFiltered && auditState.agent && auditState.agent !== "all") ? auditState.agent : "";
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
        moreInfo.textContent = "실시간 운영 이력 · "
          + auditCountText(AUDIT_RECORDS.length, auditLiveMeta.matchingCount, auditLiveMeta.totalCount, fmtNum)
          + (auditState.status ? " · 상태 조건은 불러온 기록에만 적용" : "");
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

    // <trace-list>
    /* The incident list is bounded, so the count names the total when it is known. */
    function traceCountText(listed, total, fmt) {
      if (typeof total !== "number") return "최근 " + fmt(listed) + "개 사건";
      return fmt(total) + "개 사건";
    }
    function traceListNote(listed, total, fmt) {
      if (typeof total !== "number" || total <= listed) return "";
      return "최근 " + fmt(listed) + "개만 표시 · 전체 " + fmt(total) + "개 (이전 사건은 추적 번호로 찾기)";
    }
    /* Many incidents share a name, so each entry ends with its last record time. */
    function traceOptionLabel(item, timeText) {
      var label = String(item.label || item.correlation_id || "");
      return timeText ? label + " · " + timeText : label;
    }
    // </trace-list>

    function hydrateTraceFromLive(d, fromPulse) {
      if (!isEvidenceLiveMode()) return;
      var data = d.data || {};
      var avail = Array.isArray(data.available_correlations) ? data.available_correlations.slice() : [];
      var spans = Array.isArray(data.spans) ? data.spans.slice() : [];
      var cid = data.correlation_id || (avail[0] && avail[0].correlation_id) || "";

      /* Safety fallback: if upstream returned flat audit `items` without `spans`, synthesize correlations & spans */
      if (spans.length === 0 && Array.isArray(data.items) && data.items.length > 0) {
        var byCorr = {};
        var corrOrder = [];
        data.items.forEach(function (it, idx) {
          var itemCid = String(it.correlation_id || ("audit-seq-" + (it.seq || (idx + 1)))).trim();
          if (!byCorr[itemCid]) {
            byCorr[itemCid] = [];
            corrOrder.push(itemCid);
          }
          byCorr[itemCid].push(it);
        });
        if (avail.length === 0) {
          avail = corrOrder.slice(0, 20).map(function (cKey) {
            var grp = byCorr[cKey] || [];
            var head = grp[0] || {};
            var actLbl = head.action_label_ko || hzAction(head.action_kind || "audit.record");
            return {
              correlation_id: cKey,
              span_count: grp.length,
              label: actLbl + " · " + cKey.slice(0, 14) + " (" + grp.length + "단계)",
              origin: "operator_audit"
            };
          });
        }
        if (!cid || !byCorr[cid]) cid = corrOrder[0] || "";
        var chosen = (byCorr[cid] || []).slice().sort(function (a, b) { return Number(a.seq || 0) - Number(b.seq || 0); });
        spans = chosen.map(function (it, idx) {
          var ts = pickEventTimestamp(it);
          var parsedD = parseIsoDateSafe(ts);
          return {
            source_table: "audit_log",
            seq: Number(it.seq || (idx + 1)),
            audit_seq: Number(it.seq || (idx + 1)),
            kind: it.action_kind || "audit.record",
            kind_ko: it.action_label_ko || hzAction(it.action_kind || "audit.record"),
            step_id: it.rule_id || "",
            step_label_ko: it.rule_label_ko || "",
            actor: it.actor_role || hzActor(it.actor || "FDAI System"),
            agent_icon: it.agent_icon || "/agent-icons/saga.svg",
            mode_label_ko: it.mode_label_ko || hzMode(it.mode || "shadow"),
            status: it.status_ko || "기록 완료",
            recorded_at: ts,
            epoch_s: parsedD ? Math.floor(parsedD.getTime() / 1000) : idx,
            summary: it.summary_ko || it.title_ko || ""
          };
        });
      }

      /* Always reset TRACES in Live mode so Sample correlation IDs never leak */
      TRACES = {};
      liveHydrationFlags.trace = true;
      livePanelStatus.trace = "measured";

      var sel = document.getElementById("evTraceSelector");
      if (!cid && avail.length === 0 && spans.length === 0) {
        if (sel) setSelectOptions(sel, [{ value: "", label: "수집된 실행 추적 사건 없음 (0건)" }], "");
        var emptyCnt = document.getElementById("evTraceStatCount");
        if (emptyCnt) emptyCnt.textContent = "0개 사건";
        setPillDrawerAttrs("evTraceStatCount", "실측 조회 완료", "식별된 추적 사건|0개", "조회 원천|실시간 운영 DB");
        setPillDrawerAttrs("evTraceStatDuration", "실측 조회 완료", "현재 선택 추적|없음", "");
        setPillDrawerAttrs("evTraceStatComplete", "실측 조회 완료", "무결성 상태|조회 완료 (0건)", "");
        traceState.id = "";
        traceState.spanIdx = 0;
        renderTrace();
        return;
      }

      if (sel) {
        var opts = avail.map(function (x) {
          return { value: x.correlation_id, label: traceOptionLabel(x, x.ended_at ? hzTimestamp(x.ended_at) : "") };
        });
        var hasCid = avail.some(function (x) { return x.correlation_id === cid; });
        if (cid && !hasCid) {
          opts.unshift({ value: cid, label: cid + " (직접 조회)" });
        }
        setSelectOptions(sel, opts, cid);
        var listNote = traceListNote(avail.length, data.correlation_total, fmtNum);
        if (listNote) {
          var noteOpt = document.createElement("option");
          noteOpt.disabled = true;
          noteOpt.textContent = listNote;
          sel.appendChild(noteOpt);
        }
      }

      function formatTraceDurationKo(ms) {
        var n = Math.max(0, Math.round(Number(ms || 0)));
        if (n < 1000) return n + "ms";
        if (n < 60000) {
          var sec = n / 1000;
          return (sec % 1 === 0 ? String(sec) : sec.toFixed(1)) + "초";
        }
        var totalS = Math.round(n / 1000);
        var m = Math.floor(totalS / 60);
        var remS = totalS % 60;
        if (m < 60) return remS > 0 ? (m + "분 " + remS + "초") : (m + "분");
        var h = Math.floor(m / 60);
        var rm = m % 60;
        return rm > 0 ? (h + "시간 " + rm + "분") : (h + "시간");
      }
      function formatTraceOffsetMsKo(ms) {
        var n = Math.max(0, Math.round(Number(ms || 0)));
        if (n === 0) return "시작";
        return "+" + formatTraceDurationKo(n);
      }
      function spanEpochMsOf(sp, fallbackIdx) {
        if (typeof sp.epoch_ms === "number" && Number.isFinite(sp.epoch_ms) && sp.epoch_ms > 0) {
          return sp.epoch_ms;
        }
        var dt = parseIsoDateSafe(pickEventTimestamp(sp));
        if (dt && Number.isFinite(dt.getTime())) return dt.getTime();
        if (typeof sp.epoch_s === "number" && Number.isFinite(sp.epoch_s) && sp.epoch_s > 0) {
          return sp.epoch_s * 1000;
        }
        return fallbackIdx * 1000;
      }

      var spanEpochsMs = spans.map(function (s, i) { return spanEpochMsOf(s, i); });
      var minEpochMs = spanEpochsMs.length ? Math.min.apply(null, spanEpochsMs) : 0;
      var maxEpochMs = spanEpochsMs.length ? Math.max.apply(null, spanEpochsMs) : 0;
      var totalMs = Math.max(0, maxEpochMs - minEpochMs);
      var durLabel = spans.length === 0 ? "-" : (totalMs > 0 ? formatTraceDurationKo(totalMs) : "1ms 미만");

      var mappedSpans = spans.map(function (sp, idx) {
        var epMs = spanEpochsMs[idx];
        var relMs = Math.max(0, epMs - minEpochMs);
        var explicitDurMs = Number(
          sp.duration_ms != null ? sp.duration_ms
            : (sp.latency_ms != null ? sp.latency_ms
              : (sp.elapsed_ms != null ? sp.elapsed_ms
                : (sp.entry && sp.entry.duration_ms != null ? sp.entry.duration_ms : NaN)))
        );
        var isMeasuredDur = Number.isFinite(explicitDurMs) && explicitDurMs >= 0;
        var rawDurMs = explicitDurMs;
        if (!isMeasuredDur && idx > 0) {
          var deltaMs = epMs - spanEpochsMs[idx - 1];
          if (Number.isFinite(deltaMs) && deltaMs >= 0 && deltaMs <= 86400000) {
            rawDurMs = deltaMs;
          }
        }
        var durationMs = (Number.isFinite(rawDurMs) && rawDurMs >= 0) ? Math.round(rawDurMs) : null;
        var latencyLabel = durationMs !== null ? formatTraceDurationKo(durationMs) : "";
        var leftPct = spans.length === 1
          ? 6
          : (totalMs > 0 ? Math.min(76, Math.round((relMs / totalMs) * 74)) : Math.min(74, idx * Math.floor(74 / Math.max(1, spans.length))));
        var widthPct = spans.length === 1
          ? 28
          : (durationMs !== null && totalMs > 0
            ? Math.max(6, Math.min(34, Math.round((durationMs / totalMs) * 74)))
            : Math.max(10, Math.min(24, Math.floor(82 / Math.max(1, spans.length)))));
        var stageKey = sp.lifecycle_stage || (function () {
          var kd = String(sp.kind || "").toLowerCase();
          if (kd.indexOf("verify") !== -1 || kd.indexOf("effect") !== -1) return "verify";
          if (kd.indexOf("rollback") !== -1 || kd.indexOf("remediat") !== -1 || kd.indexOf("action.") === 0 || kd.indexOf("executor.") === 0) return "execute";
          if (kd.indexOf("hil") !== -1 || kd.indexOf("approv") !== -1 || kd.indexOf("waiting") !== -1) return "approval";
          if (kd.indexOf("risk_gate") === 0 || kd.indexOf("policy.") === 0 || kd.indexOf("abstain") !== -1 || kd.indexOf("compliant") !== -1 || kd.indexOf("t0_") !== -1 || kd.indexOf("t1_") !== -1) return "policy";
          if (kd.indexOf("audit.") === 0 || kd.indexOf("completed") !== -1) return "audit";
          return "observe";
        })();
        var toneColor = (stageKey === "approval")
          ? "var(--sig-human)"
          : ((stageKey === "execute" || stageKey === "verify")
            ? "var(--sig-sre)"
            : ((stageKey === "policy" || sp.source_table === "process_event") ? "var(--sig-auto)" : "var(--sig-live)"));
        var spLocalAction = sp.kind ? LOCAL_ACTION_KO[String(sp.kind).toLowerCase()] : "";
        var kindKo = (spLocalAction && (!sp.kind_ko || sp.kind_ko === "운영 감사 이벤트 기록"))
          ? spLocalAction
          : (sp.kind_ko || hzAction(sp.kind || "event"));
        var spPantheon = resolvePantheonActorMeta(sp.raw_actor || sp.actor || "", sp.entry);
        var spActorGeneric = !sp.actor || sp.actor === "FDAI 시스템" || sp.actor === "FDAI 운영 플랫폼";
        var actorKo = (spPantheon && spActorGeneric)
          ? spPantheon.role
          : (sp.actor ? hzActor(sp.actor) : "FDAI 시스템");
        var sourceKo = sp.source_table === "process_event" ? "워크플로 실행 기록" : "운영 이력 기록";
        var decisionTier = sp.decision_tier || (sp.source_table === "process_event" ? "워크플로 제어" : "관측·기록");
        var stepLabelKo = sp.step_label_ko || "";
        var spTime = pickEventTimestamp(sp);
        var rawSum = sp.summary || "";
        var cleanBody = (!rawSum || looksLikeMachineKey(rawSum))
          ? (actorKo + "에서 '" + kindKo + "' 단계를 처리했습니다. (" + hzTimestamp(spTime) + ")")
          : (rawSum + " (" + hzTimestamp(spTime) + ")");
        return {
          seq: Number(sp.seq || (idx + 1)),
          name: (idx + 1) + ". " + kindKo,
          rawKind: sp.kind || "",
          rawSource: sp.source_table || "",
          rawStepId: sp.step_id || "",
          stepLabel: stepLabelKo,
          recordedAt: spTime,
          startedAt: sp.started_at || spTime,
          endedAt: sp.ended_at || (durationMs !== null && parseIsoDateSafe(spTime) ? new Date(parseIsoDateSafe(spTime).getTime() + durationMs).toISOString() : spTime),
          actor: actorKo,
          icon: safeAssetSrc(sp.agent_icon || "/agent-icons/odin.svg"),
          left: leftPct,
          width: widthPct,
          color: toneColor,
          offset: formatTraceOffsetMsKo(relMs),
          durationMs: durationMs,
          durationMeasured: isMeasuredDur,
          latencyLabel: latencyLabel,
          dur: latencyLabel || stepLabelKo || "즉시 기록",
          tier: (sp.mode_label_ko || "감시 전용") + " · " + decisionTier + " · " + sourceKo,
          sourceLabel: sourceKo,
          status: sp.status || "기록 완료",
          lineageKey: stageKey,
          body: cleanBody,
          auditSeq: Number(sp.audit_seq || sp.seq || 0)
        };
      });
      if (mappedSpans.length === 0) {
        var lookupReset = document.getElementById("evTraceLookupReset");
        if (lookupReset) lookupReset.hidden = false;
        var dlRawTrace = getUrlSelectedItem();
        if (dlRawTrace) {
          setPanelDeepLinkNotice("trace", {
            tone: "human",
            text: "요청한 실행 추적 항목(" + parseDeepLinkItem("trace", dlRawTrace) + ")을 현재 조회된 운영 이력 범위에서 찾을 수 없습니다.",
            actionLabel: "최근 목록으로 복귀",
            onAction: function () {
              if (lookupReset) lookupReset.click();
              else {
                clearUrlSelectedItem();
                setPanelDeepLinkNotice("trace", null);
                hydrateEvidencePanel("trace");
              }
            }
          });
        }
        renderTraceEmpty(
          "일치하는 실행 추적 기록을 찾을 수 없습니다",
          "입력하신 사건 추적 번호(" + (cid || "-") + ")에 연결된 워크플로 또는 감사 기록이 없습니다. 최근 사건 목록으로 돌아가거나 다시 시도해 주세요.",
          "추적 기록 없음",
          [
            { label: "최근 목록으로 복귀", accent: true, onClick: function () { if (lookupReset) lookupReset.click(); else hydrateEvidencePanel("trace"); } },
            { label: "다시 시도", onClick: function () { hydrateEvidencePanel("trace", cid); } }
          ]
        );
        return;
      }

      var hasCreated = spans.some(function (s) { return String(s.kind || "").indexOf("created") !== -1 || String(s.kind || "").indexOf("rca") !== -1; });
      var hasPolicy = spans.some(function (s) { return String(s.kind || "").indexOf("risk_gate") !== -1 || String(s.kind || "").indexOf("evaluate") !== -1; });
      var hasWait = spans.some(function (s) { return String(s.kind || "").indexOf("waiting") !== -1 || String(s.kind || "").indexOf("hil") !== -1; });
      var hasDone = spans.some(function (s) { return String(s.kind || "").indexOf("completed") !== -1 || String(s.kind || "").indexOf("compliant") !== -1; });
      var firstKindKo = spans[0] ? (spans[0].kind_ko || hzAction(spans[0].kind)) : "실행 추적";
      var traceTargetDisplay = (data.target_label_ko && !looksLikeMachineKey(data.target_label_ko))
        ? data.target_label_ko
        : "대상 리소스 미지정";
      var traceTargetIcon = safeAssetSrc(data.target_icon || "/azure-icons/monitor.svg");
      var wfTicks;
      if (spans.length === 0) {
        wfTicks = ["-"];
      } else if (totalMs > 0) {
        wfTicks = [
          "시작",
          formatTraceOffsetMsKo(Math.round(totalMs * 0.25)),
          formatTraceOffsetMsKo(Math.round(totalMs * 0.5)),
          formatTraceOffsetMsKo(Math.round(totalMs * 0.75)),
          formatTraceOffsetMsKo(totalMs)
        ];
      } else if (spans.length === 1) {
        wfTicks = ["시작", "단일 기록", "완료"];
      } else {
        wfTicks = ["시작", "단계 1", "단계 " + Math.ceil(spans.length / 2), "단계 " + spans.length, "완료"];
      }

      var trIntStatus = (d.audit_integrity && d.audit_integrity.status) || "not-measured";
      var hasStage = function (key) {
        return mappedSpans.some(function (s) { return s.lineageKey === key; });
      };
      var honestLifecycle = (Array.isArray(data.lifecycle_summary) && data.lifecycle_summary.length > 0)
        ? data.lifecycle_summary
        : [
            { key: "observe", step: "1. 감지·관측", state: hasStage("observe") || spans.length > 0 ? "기록됨" : "미관측", current: false },
            { key: "policy", step: "2. 정책·위험 평가", state: hasStage("policy") ? "평가 완료" : "미수행", current: false },
            { key: "approval", step: "3. 담당자 승인", state: hasWait ? "승인 대기" : (hasStage("approval") ? "승인 기록" : "해당 없음 (감시 전용)"), current: hasWait && !hasDone },
            { key: "execute", step: "4. 안전 실행", state: hasStage("execute") ? "실행 기록됨" : "해당 없음 (감시 전용)", current: false },
            { key: "verify", step: "5. 독립 효과 검증", state: hasStage("verify") ? "검증 완료" : "미수행", current: false },
            { key: "audit", step: "6. 운영 이력 기록", state: trIntStatus === "verified" ? "검증 완료" : "기록됨", current: false }
          ];
      var stageCountOf = function (key) {
        return mappedSpans.filter(function (s) { return s.lineageKey === key; }).length;
      };
      TRACES[cid] = {
        title: firstKindKo + " · 단계별 실행 타임라인 (" + spans.length + "개 단계 · " + durLabel + ")",
        duration: durLabel,
        complete: trIntStatus === "verified" ? "정상 검증됨 (누락 0건)" : (trIntStatus === "not-measured" ? "미측정" : "무결성 확인 필요"),
        badge: "실제 운영 데이터 · " + spans.length + "개 단계",
        badgeTone: spans.length > 0 ? "live" : "neutral",
        target: traceTargetDisplay,
        targetRef: data.target_resource_ref || cid,
        targetIcon: traceTargetIcon,
        ticks: wfTicks,
        defaultSpan: 0,
        lifecycle: honestLifecycle,
        spans: mappedSpans,
        lineage: [
          { key: "observe", stage: "1단계 감지·관측", title: "사건 감지 및 상태 관측 (Heimdall · Odin)", meta: "관측·시작 기록 " + stageCountOf("observe") + "건 · 상관관계와 원인을 구분해 수집합니다." },
          { key: "policy", stage: "2단계 정책·위험 평가", title: "규칙 기반 정책 및 위험도 판정 (Forseti · Mimir)", meta: stageCountOf("policy") > 0 ? ("정책·위험 평가 기록 " + stageCountOf("policy") + "건이 규칙 기반으로 점검되었습니다.") : "이 사건에는 별도 정책 위반 판정 단계가 기록되지 않았습니다." },
          { key: "approval", stage: "3단계 담당자 승인", title: "명시적 승인 확인 (Var · 미응답 시 실행 없음)", meta: stageCountOf("approval") > 0 ? ("승인 절차 기록 " + stageCountOf("approval") + "건 · 승인자와 실행자 신원을 분리합니다.") : "감시 전용 또는 상태 변경이 없어 승인 요청이 발생하지 않았습니다." },
          { key: "execute", stage: "4~5단계 실행·검증", title: "안전 실행 및 독립 효과 검증 (Thor · Vidar)", meta: (stageCountOf("execute") + stageCountOf("verify")) > 0 ? ("실행 " + stageCountOf("execute") + "건 · 독립 검증 " + stageCountOf("verify") + "건 (실행 성공과 효과 검증 분리)") : "실제 리소스 변경 실행 없음 (조회·감시 전용 안전 경계 유지)" },
          { key: "audit", stage: "6단계 운영 이력", title: "변경 불가 운영 이력 기록 (Saga)", meta: "기록 위변조 점검: " + (trIntStatus === "verified" ? "정상 검증됨 (누락 0건)" : (trIntStatus === "not-measured" ? "미측정" : "점검 필요")) }
        ]
      };

      window.__evLiveTraceCorrelations = avail.slice(0, 12);
      var cntEl = document.getElementById("evTraceStatCount");
      var spanTotal = typeof data.span_total === "number" ? data.span_total : spans.length;
      var spanText = spanTotal > spans.length
        ? ("앞 " + fmtNum(spans.length) + " / 전체 " + fmtNum(spanTotal) + "단계")
        : (fmtNum(spans.length) + "단계");
      if (cntEl) cntEl.textContent = traceCountText(avail.length, data.correlation_total, fmtNum) + " (" + spanText + ")";
      var bnSpan = mappedSpans.reduce(function (best, sp) {
        var curMs = typeof sp.durationMs === "number" ? sp.durationMs : 0;
        var bestMs = best && typeof best.durationMs === "number" ? best.durationMs : -1;
        return curMs > bestMs ? sp : best;
      }, null);
      var bnLabel = bnSpan ? (bnSpan.name + " (" + (typeof bnSpan.durationMs === "number" ? formatTraceDurationKo(bnSpan.durationMs) : (bnSpan.dur || "-")) + ")") : "단일 단계";
      setPillDrawerAttrs("evTraceStatCount", "실시간 실행 추적 집계", "식별된 추적 사건|" + (typeof data.correlation_total === "number" ? fmtNum(data.correlation_total) + "개" : "미측정") + ";목록 표시|최근 " + fmtNum(avail.length) + "개;현재 선택 사건|" + traceTargetDisplay + ";단계 수|" + spanText, "사건 추적 번호|" + cid);
      setPillDrawerAttrs("evTraceStatDuration", "실시간 실행 추적 집계", "총 소요 시간|" + durLabel + ";단계 수|" + fmtNum(spans.length) + "개;최장 구간|" + bnLabel, "사건 추적 번호|" + cid);
      setPillDrawerAttrs("evTraceStatComplete", "실시간 실행 추적 집계", "무결성 상태|" + TRACES[cid].complete + ";권한 경계|조회 전용 (재실행 불가);대상|" + traceTargetDisplay, "사건 추적 번호|" + cid);

      var prevSpanIdx = fromPulse && traceState.id === cid ? traceState.spanIdx : 0;
      traceState.id = cid;
      traceState.spanIdx = Math.min(prevSpanIdx, Math.max(0, mappedSpans.length - 1));
      renderTrace();
      if (fromPulse) {
        shimmerBorder(document.getElementById("evTraceModeBadge"), 1100);
        var lastSpanBtn = document.querySelector('#evTraceRows [data-trace-span="' + Math.max(0, mappedSpans.length - 1) + '"]');
        if (lastSpanBtn) shimmerPulse(lastSpanBtn, 1400);
      } else {
        applyDeepLinkForPanel("trace");
      }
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
      if (!isEvidenceLiveMode()) return;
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
        function humanizeRcaTitle(raw) {
          var s = String(raw || "").trim();
          if (!s) return "";
          var polM = s.match(/^Azure Policy NonCompliant:\s*([0-9a-f-]{8,36})(?:\s*\((\d+)\s+resources?\))?/i);
          if (polM) {
            var polId = polM[1].toLowerCase();
            var resCnt = polM[2] ? (" · 대상 " + polM[2] + "건") : "";
            var KNOWN_POL = {
              "404c3081-a854-4457-ae30-26a93ef643f9": "스토리지 계정 HTTPS 전용 전송 필수",
              "b2982f36-99f2-4db5-8eff-283140c09693": "스토리지 공용 네트워크 액세스 차단",
              "0a914e76-4921-4c19-b460-a2d36003525a": "구독 보안 담당자 연락처 구성",
              "c3d20c29-b36d-48fe-808b-99a87530ad99": "Key Vault 진단 로그 활성화",
              "1f314764-cb73-4fc9-b863-8eca98ac36e9": "Key Vault 퍼지 보호 활성화",
              "0b60c0b2-2dc2-4e1c-b5c9-abbed971de53": "Key Vault 일시 삭제 활성화",
              "4f4f78cc-4539-4d4a-b2d1-25b21912c714": "가상 머신 취약점 평가 활성화",
              "fc4d8e41-e223-45ea-9bf5-eada37891d87": "Azure Policy 보안 기준선 미준수",
              "ca88aadc-3a41-4259-b6d4-4be6b3a7f5e1": "Azure Policy 리소스 규정 미준수"
            };
            var knownName = KNOWN_POL[polId];
            return knownName
              ? ("Azure Policy 미준수 · " + knownName + resCnt)
              : ("Azure Policy 규정 미준수 (정책 " + polId.slice(0, 8) + "…" + resCnt + ")");
          }
          return s;
        }
        var rawTitle = (c.title_ko && !looksLikeMachineKey(c.title_ko))
          ? c.title_ko
          : ((c.title && !looksLikeMachineKey(c.title)) ? c.title : (key + " 운영 이상 원인 분석"));
        var titleKo = humanizeRcaTitle(rawTitle);
        var summaryKo = (c.summary_ko && !looksLikeMachineKey(c.summary_ko))
          ? c.summary_ko
          : (c.summary || titleKo || "운영 이상이 감지되었습니다.");
        var shortTitle = titleKo.length > 26 ? (titleKo.slice(0, 25) + "…") : titleKo;
        var caseIcon = c.target_icon || rcaIconForText(titleKo + " " + summaryKo);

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
              sub: hzMode(t0.from_state) + " → " + hzMode(t0.to_state),
              detail: hzResourceType(t0.subject_short || t0.subject_ref) + " 상태가 " + hzMode(t0.from_state) + "에서 " + hzMode(t0.to_state) + "로 변경되었습니다. (" + hzTimestamp(pickEventTimestamp(t0)) + ")"
            }
          : (h0
            ? {
                id: "prop", x: 282,
                role: "정책 위반 평가", roleColor: "var(--sig-sre-text)", stroke: "var(--sig-sre)",
                icon: "/agent-icons/forseti.svg",
                title: h0.rule_label_ko || hzRuleId(h0.rule_id || "정책 규칙"),
                sub: "감사 #" + (h0.seq || "-") + " · OPA 평가",
                detail: h0.rca_cause || summaryKo
              }
            : {
                id: "prop", x: 282,
                role: "전파 경로 (미확인)", roleColor: "var(--cs-text-soft)", stroke: "var(--cs-hairline)",
                icon: "/azure-icons/monitor.svg",
                title: "직접 상태 전이 없음",
                sub: "연관 전이 0건 · 추측 금지",
                detail: "사건 추적 번호(" + (c.correlation_id || "-") + ")와 직접 연결된 상태 변경 이력이 기록되지 않아 전파 경로를 추측하지 않고 보류했습니다.",
                uncertain: true
              });

        var causalGates = Array.isArray(c.causal_gates) && c.causal_gates.length > 0
          ? c.causal_gates
          : [
              { key: "temporal", label: "시간 선행성 (Δt)", status: t0 ? "met" : (isHypCase ? "met" : "not-measured"), detail: t0 ? ("연관 상태 전이 " + matchedTrans.length + "건 선행 확인") : (isHypCase ? "운영 이력 기록 시점 기준 정책 위반 도출" : "직접 연결된 선행 상태 전이 미확인") },
              { key: "topology", label: "온톨로지 의존 경로", status: isGrounded ? "met" : "not-measured", detail: isGrounded ? "대상 리소스·규칙 경로 매칭 확인" : "직접 인과 토폴로지 경로 미확정" },
              { key: "evidence", label: "독립 관측 근거", status: isGrounded ? "met" : "unmet", detail: "연관 전이 " + matchedTrans.length + "건 · 가설 " + matchedHyps.length + "건 대조" },
              { key: "exclusion", label: "비인과 이벤트 배제", status: "met", detail: "무관한 동시 관측 전이 " + exclSource.length + "건 원인에서 분리" }
            ];

        var timelineEvents = Array.isArray(c.timeline_events) && c.timeline_events.length > 0
          ? c.timeline_events
          : [{ offset: "T0 (감지)", kind: isHypCase ? "hypothesis" : "incident", title: titleKo, source: actorKo, timestamp: c.opened_at || "", isCausal: true }].concat(
              matchedTrans.slice(0, 4).map(function (mt) {
                return { offset: "연관 전이", kind: "transition", title: hzResourceType(mt.subject_short || "관측 대상") + " (" + hzMode(mt.from_state) + " → " + hzMode(mt.to_state) + ")", source: mt.source_identity || "상태 전이 기록", timestamp: pickEventTimestamp(mt), isCausal: true };
              })
            );

        var humanizeHypText = function (rawText) {
          var s = hzCausalConcepts(rawText);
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
              return Object.assign({}, h, {
                title: humanizeHypText(h.title),
                supporting: humanizeHypText(h.supporting),
                missingOrRefuting: humanizeHypText(h.missingOrRefuting)
              });
            })
          : [
              {
                verdict: isGrounded ? "adopted" : "abstained",
                verdictLabel: isGrounded ? "근거 확인" : "근거 부족 보류",
                title: titleKo,
                supporting: summaryKo + " (" + actorKo + ")",
                missingOrRefuting: isGrounded ? "운영 이력 및 관측 기록과 일치" : "사건 correlation_id와 직접 연결된 상태 전이·배포 변경 이력 미수집"
              }
            ].concat(exclSource.slice(0, 2).map(function (ex) {
              return {
                verdict: "refuted",
                verdictLabel: "반증 기각 (비인과)",
                title: hzResourceType(ex.subject_short || "관측 대상") + " (" + hzMode(ex.from_state) + " → " + hzMode(ex.to_state) + ")",
                supporting: "시각 " + hzTimestamp(pickEventTimestamp(ex)) + " 관측",
                missingOrRefuting: "사건 추적 번호 및 의존 경로 불일치로 원인에서 배제"
              };
            }));

        var citations = (Array.isArray(c.evidence_citations) && c.evidence_citations.length > 0)
          ? c.evidence_citations
          : [
              { sourceTag: "운영 이력", title: "관련 감사 기록 필터링해 보기", summary: "사건 추적 번호 " + (c.correlation_id || "-") + " 기준 운영 이력 조회", tab: "audit" },
              { sourceTag: "실행 추적", title: "단계별 실행 흐름 보기", summary: "감지 → 정책 → 승인 → 실행 → 검증 워터폴", tab: "trace" }
            ];

        function extractRcaTargetName(sumRaw, sumKo, fallback) {
          var mRes = String(sumRaw || "").match(/resource:[A-Za-z0-9_./-]+\/([A-Za-z0-9_-]+)/);
          if (mRes && mRes[1]) return mRes[1].replace(/\.+$/, "");
          var mPref = String(sumKo || "").match(/^([A-Za-z0-9._-]{3,40}):\s/);
          if (mPref && mPref[1]) return mPref[1].replace(/\.+$/, "");
          return fallback;
        }
        var extractedTarget = extractRcaTargetName(c.summary, summaryKo, titleKo);
        var blastRaw = c.blast_radius || null;
        var blastRadius = blastRaw
          ? {
              targetLabel: blastRaw.target_label || extractedTarget,
              targetIcon: blastRaw.target_icon || caseIcon,
              snapshotResources: blastRaw.snapshot_resources,
              snapshotLinks: blastRaw.snapshot_links,
              directAffectedCount: blastRaw.direct_affected_count,
              scopeNote: blastRaw.scope_note || ""
            }
          : {
              targetLabel: extractedTarget,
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
          title: key + " · " + titleKo,
          sub: (isGrounded ? "핵심 결론: 관측 이력과 직접 근거가 확인되었습니다." : "핵심 결론: 직접 인과 근거가 부족해 원인을 단정하지 않고 보류했습니다.") + " (심각도 " + sevKo + " · " + stateKo + ")",
          badgeTone: isGrounded ? "live" : "human",
          badgeLabel: isGrounded ? ("근거 확인 · " + stateKo) : ("근거 부족 보류 · " + stateKo),
          causalGates: causalGates,
          timelineEvents: timelineEvents,
          competingHypotheses: competingHyps,
          blastRadius: blastRadius,
          linkedHil: Array.isArray(c.linked_hil) ? c.linked_hil : [],
          additionalChecks: isGrounded ? [] : [
            "사건 추적 번호(" + (c.correlation_id || "-") + ") 기준 배포·설정 변경 감사 기록 확인",
            "대상 리소스의 상태 전이 수집 파이프라인 및 의존성 스냅샷 최신화 확인"
          ],
          nodes: [
            {
              id: "root", x: 12,
              role: isHypCase ? "정책 위반 가설" : "사건 트리거", roleColor: "var(--sig-sec-text)", stroke: "var(--sig-sec)",
              icon: caseIcon,
              title: titleKo,
              sub: "심각도 " + sevKo + " · " + stateKo,
              detail: summaryKo + " (담당 관측: " + actorKo + ")",
              uncertain: !isGrounded
            },
            node2,
            {
              id: "fail", x: 552,
              role: "현재 상태", roleColor: isGrounded ? "var(--sig-live-text)" : "var(--sig-human-text)", stroke: isGrounded ? "var(--sig-live)" : "var(--sig-human)",
              icon: caseIcon,
              title: "상태: " + stateKo,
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
              title: hzResourceType(tr.subject_short || "관측 대상") + " (" + hzMode(tr.from_state) + " → " + hzMode(tr.to_state) + ")",
              reason: hzTimestamp(pickEventTimestamp(tr)) + "에 동시 관측된 상태 전이이나 이 사건과의 직접 인과 경로가 입증되지 않아 원인에서 분리했습니다."
            };
          }),
          citations: citations,
          actionNote: isGrounded
            ? "실측 근거 기반 읽기 전용 원인 분석입니다. 상태 변경은 반드시 담당자 승인 요청 흐름을 거칩니다."
            : "근거 부족 보류 상태에서는 자동 조치나 롤백을 제안하지 않습니다. 아래 추가 관측 항목을 먼저 확인하세요.",
          actions: [
            { label: "관련 감사 기록 필터링해 보기", tab: "audit" },
            { label: "장애 대응 화면 열기", href: buildPanelItemUrl("incidents", c.canonical_incident_id || key) },
            { label: "AI 채팅으로 추가 원인 조사 질의", chat: true }
          ],
          abstainedTitle: isGrounded ? "추가 가설 보류 · 상관관계 ≠ 인과관계" : "근거 부족 보류 · 자동 확정 차단",
          abstainedBody: isGrounded
            ? ("실측 근거 범위: 관측 상태 전이 " + transitions.length + "건 대조 완료. 직접 연결 근거가 없는 동시 전이는 원인으로 단정하지 않고 제외 영역으로 분리했습니다.")
            : ("실측 근거 범위: 관측 상태 전이 " + transitions.length + "건을 대조했으나 직접 인과 경로가 입증되지 않아 추측성 원인 확정을 보류했습니다. (확신도 미측정)")
        };
        selOpts.push({ value: key, label: key + " · " + shortTitle + " (" + (isGrounded ? "근거 확인" : "보류") + ")" });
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
          var causeRaw = h.rca_cause || "정책 기준선 위반 원인 가설이 기록되었습니다.";
          var hIcon = h.target_icon || rcaIconForText(hRule + " " + causeRaw);
          effectiveGrounded += 1;
          newMap[hKey] = {
            corr: hCorr,
            caseKind: "hypothesis",
            repeatCount: repeatCount,
            incidentId: "",
            statusRaw: "grounded",
            severityRaw: "medium",
            actorRaw: h.actor || "Mimir",
            openedAt: h.created_at || "",
            title: hKey + " · " + ruleKo + " 위반 원인 가설",
            sub: "핵심 결론: OPA 정책 규칙 평가에서 도출된 원인 가설이 운영 이력(#" + hSeq + ")에 봉인되었습니다. (반복 " + repeatCount + "건 · 감시 전용)",
            badgeTone: "live",
            badgeLabel: "근거 확인 · 정책 가설 기록",
            causalGates: [
              { key: "temporal", label: "시간 선행성 (Δt)", status: "not-measured", detail: "단일 정책 평가 기록(#" + hSeq + ") · 선행 전이 Δt 미측정" },
              { key: "topology", label: "온톨로지 의존 경로", status: hTarget ? "met" : "not-measured", detail: hTarget ? ("규칙 " + (hRule || "OPA") + " · 대상 " + hTarget + " 매칭") : ("규칙 " + (hRule || "OPA") + " 유형 매칭 · 개별 인스턴스 경로 미측정") },
              { key: "evidence", label: "독립 관측 근거", status: "met", detail: "운영 이력 #" + hSeq + " (원인 분석 가설) 검증 완료 · 반복 " + repeatCount + "건" },
              { key: "exclusion", label: "비인과 이벤트 배제", status: "met", detail: "무관한 동시 상태 전이 " + Math.min(3, transitions.length) + "건 분리" }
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
              { x1: 478, x2: 552, label: "보통" }
            ],
            excluded: transitions.slice(0, 3).map(function (tr, ei) {
              return {
                id: "ex-hyp-" + hSeq + "-" + ei,
                title: hzResourceType(tr.subject_short || "관측 대상") + " (" + hzMode(tr.from_state) + " → " + hzMode(tr.to_state) + ")",
                reason: hzTimestamp(pickEventTimestamp(tr)) + "에 동시 관측된 상태 전이이나 이 정책 가설과의 직접 인과 경로가 없어 분리했습니다."
              };
            }),
            citations: [
              { sourceTag: "감사 #" + hSeq, title: ruleKo + " (rca.hypothesis)", summary: causeRaw, timestamp: h.created_at || "", tab: "audit", auditSeq: hSeq },
              { sourceTag: "실행 추적", title: "연관 실행 흐름 보기", summary: "사건 추적 번호 " + (hCorr || "-"), tab: "trace" }
            ],
            actionNote: "정책 위반 원인 가설이 불변 원장에 기록되었습니다. 교정 조치는 담당자 승인 요청을 통해 실행됩니다.",
            actions: [
              { label: "감사 기록 #" + hSeq + " 상세 보기", tab: "audit", auditSeq: hSeq },
              { label: "운영 규칙 카탈로그 확인", href: "/governance/rules" },
              { label: "AI 채팅으로 교정 방안 질의", chat: true }
            ],
            abstainedTitle: "추가 가설 보류 · 상관관계 ≠ 인과관계",
            abstainedBody: "규칙 기반 위반 원인은 확인되었으며, 관련 없는 동시 상태 전이는 원인에서 분리했습니다."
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
      if (!isEvidenceLiveMode()) return;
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
      if (!isEvidenceLiveMode()) return;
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
      if (!isEvidenceLiveMode()) return;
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

