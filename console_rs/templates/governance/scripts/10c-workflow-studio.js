// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ── 10c. Interactive Workflow Builder Studio (Dynamic DAG · Step CRUD · 7-Safeguard Validator · Shadow Draft Persistence) ── */
    const WF_STEP_KIND_META = {
      trigger: { labelKo: "트리거 (Heimdall)", labelEn: "Trigger (Heimdall)", dot: "var(--sig-live)", color: "var(--sig-live-text)", badge: "신호 감지" },
      gate: { labelKo: "정책·영향 가드 (Forseti)", labelEn: "Policy & Risk Guard (Forseti)", dot: "var(--sig-sre)", color: "var(--sig-sre-text)", badge: "정책 가드" },
      approval: { labelKo: "담당자 승인 (Var)", labelEn: "Human Approval (Var)", dot: "var(--sig-human)", color: "var(--sig-human-text)", badge: "승인" },
      action: { labelKo: "관찰 전용 실행 (Thor)", labelEn: "Isolated Action (Thor)", dot: "var(--sig-auto)", color: "var(--cs-text)", badge: "관찰 실행" },
      verify: { labelKo: "독립 검증·이력 (Vidar·Saga)", labelEn: "Verify & Audit (Vidar·Saga)", dot: "var(--sig-live)", color: "var(--sig-live-text)", badge: "독립 검증" },
      parallel: { labelKo: "병렬 영역 검토", labelEn: "Parallel Review", dot: "var(--sig-sre)", color: "var(--sig-sre-text)", badge: "병렬 검토" },
      wait: { labelKo: "근거·조건 대기", labelEn: "Wait for Evidence", dot: "var(--sig-auto)", color: "var(--cs-text-soft)", badge: "조건 대기" },
      decision: { labelKo: "판정·분기", labelEn: "Decision Gate", dot: "var(--sig-human)", color: "var(--sig-human-text)", badge: "판정 분기" },
      audit: { labelKo: "운영 이력 기록 (Saga)", labelEn: "Operational History (Saga)", dot: "var(--sig-live)", color: "var(--sig-live-text)", badge: "이력 기록" }
    };
    const WF_STEP_ID_KO = {
      approve_plan: "계획 승인",
      tune_evaluation: "알림 평가 기준 조정",
      set_notification_window: "알림 시간창 설정",
      update_routing: "알림 라우팅 변경",
      domain_reviews: "영역별 병렬 검토",
      evidence: "근거 자료 수집 대기",
      design_approval: "설계 승인",
      design_decision: "설계 판정",
      production_evidence: "운영 전환 근거 대기",
      production_gate: "운영 전환 게이트",
      production_approval: "운영 전환 승인",
      production_decision: "운영 전환 판정",
      blast_radius: "영향 범위 확인",
      restart_approval: "재시작 승인",
      restart_service: "서비스 재시작",
      change_risk: "변경 위험 확인",
      scale_in_approval: "규모 축소 승인",
      scale_in: "규모 축소",
      scale_out: "규모 확장",
      run_experiment: "실험 실행",
      request_release: "배포 요청",
      drain_primary: "주 시스템 트래픽 비우기",
      failover: "예비 시스템으로 전환",
      select_plan: "계획 선택",
      change_window: "변경 가능 시간 확인",
      change_approval: "변경 승인",
      start_vm: "가상 머신 시작",
      publish_summary: "결과 요약 발행",
      open_fix_pr: "수정 PR 열기",
      run_gpu_task: "GPU 작업 실행",
      file_security_followup: "보안 후속 항목 등록"
    };
    const WF_APPROVAL_ROLE_KO = { owner: "소유자", approver: "승인자", sre_lead: "SRE 리드", security_lead: "보안 담당자", operator: "운영자" };
    function humanizeWorkflowStepTitle(st, meta, isEn) {
      if (st?.title) return String(st.title);
      const id = String(st?.id || "").trim();
      if (!isEn && WF_STEP_ID_KO[id]) return WF_STEP_ID_KO[id];
      if (id) {
        const words = id.replace(/[_-]+/g, " ");
        return isEn ? words.charAt(0).toUpperCase() + words.slice(1) : words;
      }
      return isEn ? meta.labelEn : meta.labelKo;
    }

    const wfStudioState = {
      draftId: "",
      revision: 0,
      name: "draft-pg-pool-advisory",
      version: "1.0.0",
      mode: "shadow",
      origin: "operator-draft",
      editable: true,
      description: "PostgreSQL 연결 풀 포화 시 7대 안전장치와 담당자 승인 하에 격리 조치를 준비하는 Shadow 워크플로입니다.",
      trigger: { kind: "signal", signal_type: "pg_pool_utilization >= 90% for 5m" },
      promotion_gate: { min_shadow_days: 21, min_samples: 40, min_accuracy: 0.98, max_policy_escapes: 0 },
      anti_scope: "영향 범위가 미측정이거나 롤백 검증이 없는 변경은 자동 차단되며, 승인자 자가승인을 금지합니다.",
      steps: [
        { id: "blast_radius_guard", kind: "gate", title: "영향 범위 · Rego 정책 가드", gate_ref: "ontology-function:decision.blast_radius" },
        { id: "sre_lead_approval", kind: "approval", title: "담당자 명시적 승인 관문", approval_role: "sre_lead", quorum: 1, no_self_approval: true, timeout_seconds: 900 },
        { id: "adjust_pool_action", kind: "action", title: "격리 연결 풀 증설 (Shadow)", action_type_ref: "pg.adjust_pool_size", target_resource_ref: "${event.resource_ref}" },
        { id: "independent_verify", kind: "verify", title: "독립 지표 검증 · Saga 감사 봉인", verify_ref: "vidar.independent_metrics+saga.seal" }
      ],
      selectedIdx: 0, // -1 = trigger, 0..N-1 = steps[idx]
      lastValidation: null
    };
    let wfInFlight = false;

    function wfStudioIsEn() {
      return typeof isGovEnglishLocale === "function" && isGovEnglishLocale();
    }

    function wfStudioT(ko, en) {
      if (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function") {
        return window.fdaiV1I18n.t(ko, en);
      }
      return wfStudioIsEn() ? en : ko;
    }

    function isValidWorkflowSlugClient(raw) {
      const s = String(raw || "").trim();
      if (!s || s.length > 96 || s.includes("..")) return false;
      return /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/.test(s);
    }

    function isSafeWorkflowRefClient(raw) {
      const s = String(raw || "").trim();
      if (!s || s.length > 200 || s.includes("*") || s.includes("..")) return false;
      return !/[\x00-\x1f\x7f]/.test(s);
    }

    function yamlSafeScalar(raw) {
      const escaped = String(raw == null ? "" : raw)
        .replace(/\\/g, "\\\\")
        .replace(/"/g, '\\"')
        .replace(/\r/g, "\\r")
        .replace(/\n/g, "\\n")
        .replace(/\t/g, "\\t")
        .replace(/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/g, "");
      return `"${escaped}"`;
    }

    function nextUniqueWorkflowStepId(kind, steps) {
      const existing = new Set((steps || []).map((s) => String(s?.id || "").trim().toLowerCase()).filter(Boolean));
      const baseKind = String(kind || "step").replace(/[^a-zA-Z0-9_-]/g, "").toLowerCase() || "step";
      let seq = (steps || []).length + 1;
      let cand = `${baseKind}_step_${seq}`;
      while (existing.has(cand.toLowerCase())) {
        seq += 1;
        cand = `${baseKind}_step_${seq}`;
      }
      return cand;
    }

    async function wfFetchWithTimeout(url, options, timeoutMs) {
      const ms = Number(timeoutMs || 15000);
      if (typeof AbortController === "undefined") {
        return fetch(url, options);
      }
      const ctrl = new AbortController();
      const timer = setTimeout(() => ctrl.abort(), ms);
      try {
        return await fetch(url, { ...(options || {}), signal: ctrl.signal });
      } finally {
        clearTimeout(timer);
      }
    }

    function wfAuthHeaders(idemPrefix) {
      const headers = { "Content-Type": "application/json" };
      if (window.fdaiV1Live && typeof window.fdaiV1Live.getAuthHeaders === "function") {
        const authHdrs = window.fdaiV1Live.getAuthHeaders() || {};
        Object.keys(authHdrs).forEach((k) => {
          if (authHdrs[k]) headers[k] = authHdrs[k];
        });
      }
      if (idemPrefix) {
        headers["Idempotency-Key"] = `${idemPrefix}-${Date.now()}-${crypto.getRandomValues(new Uint32Array(2)).join("-")}`;
      }
      return headers;
    }

    function workflowModelToYaml(m) {
      const trigKind = ["signal", "schedule", "metric"].includes(String(m.trigger?.kind || "").toLowerCase())
        ? String(m.trigger.kind).toLowerCase()
        : "signal";
      const minDays = Math.max(14, Math.min(365, Math.round(Number(m.promotion_gate?.min_shadow_days || 21))));
      const minSamples = Math.max(20, Math.min(10000, Math.round(Number(m.promotion_gate?.min_samples || 40))));
      const minAccRaw = Number(m.promotion_gate?.min_accuracy ?? 0.98);
      const minAcc = Number.isFinite(minAccRaw) ? Math.max(0.9, Math.min(1.0, Math.round(minAccRaw * 1000) / 1000)) : 0.98;
      const lines = [
        `schema_version: "1.0.0"`,
        `name: ${yamlSafeScalar(m.name || "draft-shadow-workflow")}`,
        `version: ${yamlSafeScalar(m.version || "1.0.0")}`,
        `default_mode: shadow # ${wfStudioT("적용 심사를 통과하기 전에는 관찰만 합니다", "Observe only until it passes the review")}`,
        `description: ${yamlSafeScalar(m.description || "")}`,
        `trigger:`,
        `  kind: ${trigKind}`,
        `  signal_type: ${yamlSafeScalar(m.trigger?.signal_type || "")}`,
        `promotion_gate:`,
        `  min_shadow_days: ${minDays}`,
        `  min_samples: ${minSamples}`,
        `  min_accuracy: ${minAcc}`,
        `  max_policy_escapes: 0`,
        `steps:`
      ];
      (m.steps || []).forEach((st) => {
        const safeKind = ["gate", "approval", "action", "verify", "audit"].includes(String(st.kind || "").toLowerCase())
          ? String(st.kind).toLowerCase()
          : "gate";
        lines.push(`  - id: ${yamlSafeScalar(st.id || "step")}`);
        lines.push(`    kind: ${safeKind}`);
        if (st.title) lines.push(`    title: ${yamlSafeScalar(st.title)}`);
        if (safeKind === "gate" && st.gate_ref) lines.push(`    gate_ref: ${yamlSafeScalar(st.gate_ref)}`);
        if (safeKind === "approval") {
          lines.push(`    approval_role: ${yamlSafeScalar(st.approval_role || "owner")}`);
          lines.push(`    quorum: ${Math.max(1, Math.min(5, Math.round(Number(st.quorum || 1))))}`);
          lines.push(`    no_self_approval: true`);
          lines.push(`    timeout_seconds: ${Math.max(60, Math.min(86400, Math.round(Number(st.timeout_seconds || 900))))}`);
        }
        if (safeKind === "action") {
          lines.push(`    action_type_ref: ${yamlSafeScalar(st.action_type_ref || "remediate.tag-add")}`);
          if (st.target_resource_ref) lines.push(`    target_resource_ref: ${yamlSafeScalar(st.target_resource_ref)}`);
        }
        if ((safeKind === "verify" || safeKind === "audit") && st.verify_ref) {
          lines.push(`    verify_ref: ${yamlSafeScalar(st.verify_ref)}`);
        }
      });
      lines.push(`anti_scope: ${yamlSafeScalar(m.anti_scope || "")}`);
      return lines.join("\n");
    }

    function computeWorkflowStepIssues(model) {
      const issuesByIdx = {};
      const addIssue = (idx, msg) => {
        if (!issuesByIdx[idx]) issuesByIdx[idx] = [];
        issuesByIdx[idx].push(msg);
      };
      const steps = Array.isArray(model?.steps) ? model.steps : [];
      if (!String(model?.trigger?.signal_type || "").trim()) {
        addIssue(-1, wfStudioT("트리거 신호 미입력", "Trigger signal required"));
      }
      const idCounts = {};
      let firstGate = -1;
      let firstAppr = -1;
      steps.forEach((s, i) => {
        const sid = String(s?.id || "").trim().toLowerCase();
        if (sid) idCounts[sid] = (idCounts[sid] || 0) + 1;
        const k = String(s?.kind || "").toLowerCase();
        if (k === "gate" && firstGate < 0) firstGate = i;
        if (k === "approval" && firstAppr < 0) firstAppr = i;
      });
      steps.forEach((s, i) => {
        const sid = String(s?.id || "").trim();
        if (!isValidWorkflowSlugClient(sid)) {
          addIssue(i, wfStudioT("유효하지 않은 단계 ID", "Invalid step ID"));
        } else if (idCounts[sid.toLowerCase()] > 1) {
          addIssue(i, wfStudioT("중복된 단계 ID", "Duplicate step ID"));
        }
        const k = String(s?.kind || "").toLowerCase();
        if (k === "gate" && !isSafeWorkflowRefClient(s?.gate_ref)) {
          addIssue(i, wfStudioT("정책 확인 기준을 지정하세요", "Set a policy check reference"));
        }
        if (k === "approval") {
          const q = Number(s?.quorum || 0);
          const t = Number(s?.timeout_seconds || 0);
          if (s?.no_self_approval === false || q < 1 || t < 60 || t > 86400) {
            addIssue(i, wfStudioT("승인 인원과 만료 시간을 확인하세요", "Check the approval count and timeout"));
          }
        }
        if (k === "action") {
          if (!isSafeWorkflowRefClient(s?.action_type_ref)) {
            addIssue(i, wfStudioT("등록된 조치를 지정하세요", "Set a registered action"));
          }
          if (firstGate < 0 || firstGate > i) {
            addIssue(i, wfStudioT("실행 전에 정책 확인 단계가 필요합니다", "Needs a policy check before the action"));
          }
          if (firstAppr < 0 || firstAppr > i) {
            addIssue(i, wfStudioT("실행 전에 담당자 승인 단계가 필요합니다", "Needs a human approval before the action"));
          }
        }
      });
      return issuesByIdx;
    }

    function wfLocalStaticValidate(m) {
      const checks = [];
      const errors = [];
      const warnings = [];
      const nameOk = isValidWorkflowSlugClient(m.name);
      if (!nameOk) errors.push(wfStudioT("워크플로 이름은 영문·숫자·하이픈·밑줄·점(최대 96자, '..' 금지)만 허용됩니다.", "Workflow name must be a valid slug (max 96 chars, no '..')."));

      const modeOk = String(m.mode || "shadow").toLowerCase() === "shadow";
      if (!modeOk) errors.push(wfStudioT("초안은 반드시 shadow 모드여야 합니다.", "Drafts must stay in shadow mode."));
      checks.push({
        id: "shadow_mode_lock",
        title_ko: "1. 관찰 전용 잠금",
        title_en: "1. Observe-Only Lock",
        passed: modeOk && nameOk,
        detail_ko: modeOk && nameOk ? "실제 리소스를 바꾸지 않습니다" : (modeOk ? "워크플로 이름 형식을 확인하세요" : "관찰 전용으로 바꾸세요"),
        detail_en: modeOk && nameOk ? "No resource is changed" : (modeOk ? "Check workflow name slug" : "Shadow mode lock required")
      });

      const trigSig = String(m.trigger?.signal_type || "").trim();
      const trigOk = Boolean(trigSig) && trigSig.length <= 240 && !/[\x00-\x1f\x7f]/.test(trigSig);
      if (!trigOk) errors.push(wfStudioT("트리거 신호를 입력하세요.", "Trigger signal is required."));
      checks.push({
        id: "deterministic_trigger",
        title_ko: "2. 시작 조건 (Heimdall)",
        title_en: "2. Start Condition (Heimdall)",
        passed: trigOk,
        detail_ko: trigOk ? "시작 신호가 지정되어 있습니다" : "시작 신호를 입력하세요",
        detail_en: trigOk ? "A start signal is set" : "Enter a start signal"
      });

      const steps = Array.isArray(m.steps) ? m.steps : [];
      const stepsBounded = steps.length > 0 && steps.length <= 16;
      if (!stepsBounded) errors.push(wfStudioT("워크플로 단계는 1~16개 사이여야 합니다.", "Workflow must contain 1 to 16 steps."));

      const seenIds = new Set();
      const dupIds = [];
      let firstGate = -1;
      let firstAppr = -1;
      let firstAction = -1;
      steps.forEach((s, i) => {
        const sid = String(s?.id || "").trim();
        if (!isValidWorkflowSlugClient(sid) || seenIds.has(sid.toLowerCase())) {
          dupIds.push(sid || `step#${i + 1}`);
        } else {
          seenIds.add(sid.toLowerCase());
        }
        const k = String(s?.kind || "").toLowerCase();
        if (k === "gate" && firstGate < 0) firstGate = i;
        if (k === "approval" && firstAppr < 0) firstAppr = i;
        if (k === "action" && firstAction < 0) firstAction = i;
      });
      if (dupIds.length) errors.push(wfStudioT(`중복/유효하지 않은 단계 ID: ${dupIds.join(", ")}`, `Duplicate/invalid step IDs: ${dupIds.join(", ")}`));

      const orderOk = firstAction >= 0 && firstGate >= 0 && firstGate < firstAction && firstAppr >= 0 && firstAppr < firstAction;
      if (firstAction >= 0 && !orderOk) {
        errors.push(wfStudioT("실행(action) 단계 앞에 정책 가드(gate)와 담당자 승인(approval)이 반드시 선행해야 합니다.", "Policy gate and human approval must precede every action step."));
      }

      const hasGate = steps.some((s) => s.kind === "gate" && isSafeWorkflowRefClient(s.gate_ref));
      const gateOk = hasGate && stepsBounded && (firstAction < 0 || (firstGate >= 0 && firstGate < firstAction));
      if (!gateOk) errors.push(wfStudioT("action 선행 정책·영향반경 가드(gate) 단계가 필요합니다.", "At least one policy/risk gate step preceding action is required."));
      checks.push({
        id: "policy_risk_guard",
        title_ko: "3. 실행 전 정책 확인 (Forseti)",
        title_en: "3. Policy Check Before Action (Forseti)",
        passed: gateOk,
        detail_ko: gateOk ? "실행 단계 앞에 있습니다" : "실행 단계 앞에 정책 확인 단계를 추가하세요",
        detail_en: gateOk ? "Placed before the action" : "Add a policy check before the action"
      });

      const appr = steps.find((s) => s.kind === "approval");
      const apprOk = Boolean(appr && appr.no_self_approval !== false && Number(appr.quorum || 0) >= 1 && Number(appr.timeout_seconds || 0) >= 60 && Number(appr.timeout_seconds || 0) <= 86400)
        && (firstAction < 0 || (firstAppr >= 0 && firstAppr < firstAction));
      if (!apprOk) errors.push(wfStudioT("action 선행 담당자 승인(approval) 단계가 필요합니다.", "Human approval step preceding action with no_self_approval & valid timeout is required."));
      checks.push({
        id: "human_approval_gate",
        title_ko: "4. 실행 전 담당자 승인 (Var)",
        title_en: "4. Human Approval Before Action (Var)",
        passed: apprOk,
        detail_ko: apprOk ? "실행 전에 승인을 받으며 본인 승인은 막습니다" : "실행 단계 앞에 승인 단계를 추가하세요",
        detail_en: apprOk ? "Approved before the action, with no self-approval" : "Add an approval step before the action"
      });

      const acts = steps.filter((s) => s.kind === "action");
      const actOk = acts.length > 0 && dupIds.length === 0 && acts.every((s) => isSafeWorkflowRefClient(s.action_type_ref) && isSafeWorkflowRefClient(s.target_resource_ref || "${event.resource_ref}"));
      if (!actOk) errors.push(wfStudioT("유효한 ActionType(action) 단계 및 고유 단계 ID가 필요합니다.", "Valid bounded action_type_ref and unique step IDs are required."));
      checks.push({
        id: "bounded_action_type",
        title_ko: "5. 등록된 조치만 실행 (Thor)",
        title_en: "5. Registered Actions Only (Thor)",
        passed: actOk,
        detail_ko: actOk ? `등록된 조치 ${acts.length}건을 사용합니다` : "조치 이름과 단계 ID를 확인하세요",
        detail_en: actOk ? `Registered actions: ${acts.length}` : "Check the action name and step ID"
      });

      const antiLen = String(m.anti_scope || "").trim().length;
      const pgDays = Number(m.promotion_gate?.min_shadow_days || 0);
      const pgSamples = Number(m.promotion_gate?.min_samples || 0);
      const stopOk = antiLen >= 12 && pgDays >= 14 && pgSamples >= 20;
      if (!stopOk) errors.push(wfStudioT("anti_scope(12자+) 및 실제 적용 조건(14일+/20표본+)가 필요합니다.", "anti_scope (12+ chars) and promotion gate floor (14d+/20+ samples) required."));
      checks.push({
        id: "stop_condition_and_promotion_gate",
        title_ko: "6. 중지 조건과 관찰 기준",
        title_en: "6. Stop Condition and Observation Floor",
        passed: stopOk,
        detail_ko: stopOk ? `관찰 ${pgDays}일, 표본 ${pgSamples}건 이상` : "중지 조건과 관찰 기준을 채우세요",
        detail_en: stopOk ? `At least ${pgDays} days and ${pgSamples} samples` : "Fill in the stop condition and observation floor"
      });

      const hasVerify = steps.some((s) => s.kind === "verify" || s.kind === "audit");
      if (!hasVerify) warnings.push(wfStudioT("독립 검증(verify) 단계 추가를 권장합니다.", "Adding an independent verify step is recommended."));
      checks.push({
        id: "independent_verify_audit",
        title_ko: "7. 실행 뒤 효과 확인 (Vidar·Saga)",
        title_en: "7. Effect Check After Action (Vidar·Saga)",
        passed: hasVerify,
        detail_ko: hasVerify ? "확인 단계가 있습니다" : "실행 뒤 확인 단계를 추가하는 것이 좋습니다",
        detail_en: hasVerify ? "A verification step is included" : "Adding a verification step is recommended"
      });

      const passedCount = checks.filter((c) => c.passed).length;
      return {
        schema_version: "1.0.0",
        static_validation_passed: errors.length === 0 && passedCount >= 6,
        approval_before_action: orderOk,
        duplicate_step_ids: dupIds,
        passed_count: passedCount,
        total_checks: checks.length,
        checks,
        errors,
        warnings,
        live_dry_run_executed: false,
        execution_authority: false
      };
    }

    function renderWorkflowSafeguards(validation) {
      const listEl = document.getElementById("wfSafeguardChecklist");
      const badgeEl = document.getElementById("wfDryRunBadge");
      if (!validation) return;
      wfStudioState.lastValidation = validation;
      const isEn = wfStudioIsEn();
      const passed = Number(validation.passed_count || 0);
      const total = Number(validation.total_checks || 7);
      const ok = Boolean(validation.static_validation_passed);
      if (badgeEl) {
        setBadgeEl(
          badgeEl,
          ok ? "live" : "human",
          wfStudioT(`사전 점검 ${passed}/${total}`, `Pre-check ${passed}/${total}`),
          true
        );
      }
      if (!listEl) return;
      clearEl(listEl);
      (validation.checks || []).forEach((chk) => {
        const row = mkEl("div", { className: "wf-safeguard-row" });
        const left = mkEl("span", { style: "display:inline-flex;align-items:flex-start;gap:6px;font-weight:600;min-width:0;line-height:1.35" });
        left.appendChild(mkEl("span", { className: "cs-dot", style: `flex:0 0 auto;margin-top:4px;background:${chk.passed ? "var(--sig-live)" : "var(--sig-sec)"}` }));
        const titleTxt = isEn ? String(chk.title_en || chk.title_ko || chk.id || "") : String(chk.title_ko || chk.id || "");
        const detailTxt = isEn
          ? String(chk.detail_en || chk.detail_ko || (chk.passed ? "Pass" : "Needs attention"))
          : String(chk.detail_ko || (chk.passed ? "통과" : "보완 필요"));
        left.appendChild(document.createTextNode(titleTxt));
        row.appendChild(left);
        row.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px;text-align:left;padding-left:14px;line-height:1.35;white-space:normal;overflow-wrap:anywhere" }, detailTxt));
        listEl.appendChild(row);
      });
    }

    function openWorkflowInspectorPanel(triggerEl) {
      const aside = document.getElementById("wfStepInspector");
      if (aside && typeof window.fdaiOpenInlineInspector === "function") {
        window.fdaiOpenInlineInspector(aside, triggerEl || null);
        renderWorkflowInspectorHead();
      }
    }

    // Title, summary and facts of the selected step. An open inspector sits under <body>, so find it by id.
    function renderWorkflowInspectorHead() {
      const aside = document.getElementById("wfStepInspector");
      if (!aside) return;
      const isEn = wfStudioIsEn();
      const steps = wfStudioState.steps || [];
      const idx = wfStudioState.selectedIdx;
      const st = idx >= 0 ? steps[idx] : null;
      const kind = st ? String(st.kind || "gate").toLowerCase() : "trigger";
      const meta = WF_STEP_KIND_META[kind] || WF_STEP_KIND_META.gate;
      const role = String(st?.approval_role || "owner").toLowerCase();
      setGovInspectorTitle(aside, st ? humanizeWorkflowStepTitle(st, meta, isEn) : wfStudioT("시작 조건", "Start condition"));
      setGovInspectorSummary(aside, govWfStepSummary({
        kind,
        triggerKind: wfStudioState.trigger?.kind,
        role: isEn ? role.replace(/_/g, " ") : (WF_APPROVAL_ROLE_KO[role] || role),
        quorum: st?.quorum,
        timeoutSeconds: st?.timeout_seconds,
        action: st?.action_type_ref ? (isEn ? st.action_type_ref.split(".").pop().replace(/[-_]+/g, " ") : wfActionNameKo(st)) : ""
      }, isEn));
      const setF = (id, v) => { const el = document.getElementById(id); if (el) el.textContent = v; };
      setF("wfInspWorkflow", isEn ? hWorkflowNameEn(wfStudioState.name) : hWorkflowName(wfStudioState.name));
      setF("wfInspOrder", isEn ? `Step ${idx + 2} of ${steps.length + 1}` : `전체 ${steps.length + 1}단계 중 ${idx + 2}번째`);
      setF("wfInspKind", isEn ? meta.labelEn : meta.labelKo);
      renderInspectorTechDetails(document.getElementById("wfInspLinks"), [
        [wfStudioT("워크플로 ID", "Workflow ID"), wfStudioState.name],
        [wfStudioT("단계 ID", "Step ID"), st?.id],
        [wfStudioT("참조 ID", "Reference ID"), st ? (kind === "gate" ? st.gate_ref : kind === "action" ? st.action_type_ref : st.verify_ref) : wfStudioState.trigger?.signal_type]
      ], "wfTechDetails");
      govSyncDrawerAddress(aside);
    }

    // The action's own name when there is a Korean one, else the step name.
    function wfActionNameKo(st) {
      const name = String(hAction(st.action_type_ref) || "");
      return /[가-힣]/.test(name) && !/[a-z]{3,} [a-z]{2,}/.test(name) ? name : humanizeWorkflowStepTitle(st, WF_STEP_KIND_META.action, false);
    }

    const WF_TRIGGER_NAMES = {
      "change.request.submitted": ["변경 요청을 받으면", "When a change is requested"],
      "release.ready": ["배포 준비가 끝나면", "When a release is ready"],
      "object.drift": ["설정이 기준과 달라지면", "When a setting changes from the baseline"],
      "object.capacity-forecast": ["용량이 부족할 것 같으면", "When capacity may run out"],
      "control_plane.defect": ["FDAI에서 결함을 찾으면", "When FDAI finds a defect in itself"],
      "chaos.experiment.requested": ["장애 실험을 요청하면", "When a failure experiment is requested"],
      "architecture.review.requested": ["아키텍처 검토를 요청하면", "When an architecture review is requested"],
      "alert_noise.suppression.proposed": ["알림 숨김을 제안하면", "When hiding an alert is proposed"],
      "alert_noise.routing.proposed": ["알림 받는 곳 변경을 제안하면", "When a new alert receiver is proposed"],
      "alert_noise.evaluation.proposed": ["알림 기준 변경을 제안하면", "When a new alert threshold is proposed"],
    };
    /** When the workflow starts, in words. The raw signal stays in the drawer. */
    function wfTriggerName(trigger) {
      const raw = String(trigger?.signal_type || "");
      const known = WF_TRIGGER_NAMES[raw];
      if (known) return wfStudioT(known[0], known[1]);
      if (/^\S+(\s+\S+){4}$/.test(raw)) return govBpScheduleLabel(raw, "", wfStudioIsEn());
      if (trigger?.kind === "metric" || trigger?.kind === "condition") return wfStudioT("지표가 기준을 넘으면", "When a metric crosses its limit");
      return trigger?.kind === "schedule" ? wfStudioT("정해진 주기마다", "On a schedule") : wfStudioT("시작 신호를 받으면", "When its signal arrives");
    }

    function renderWorkflowDagSvg(model) {
      const svg = document.getElementById("wfDynamicSvg");
      if (!svg || !model) return;
      clearEl(svg);
      const isEn = wfStudioIsEn();
      const stepIssues = computeWorkflowStepIssues(model);
      const allNodes = [
        {
          idx: -1,
          kind: "trigger",
          title: wfStudioT("1. 시작 조건", "1. Start condition"),
          sub: wfTriggerName(model.trigger),
          meta: wfStudioT("시작", "Start"),
          agent: "Heimdall"
        },
        ...(model.steps || []).map((st, idx) => {
          const meta = WF_STEP_KIND_META[st.kind] || WF_STEP_KIND_META.gate;
          let sub = st.gate_ref || st.action_type_ref || st.verify_ref || st.approval_role || st.id || "";
          if (st.kind === "action") {
            sub = isEn ? String(st.action_type_ref || "").split(".").pop().replace(/[-_]+/g, " ") : wfActionNameKo(st);
          } else if (st.kind === "gate" || st.kind === "verify" || st.kind === "audit") {
            sub = isEn ? meta.labelEn : meta.labelKo;
          } else if (st.kind === "approval") {
            const rRaw = String(st.approval_role || "owner").toLowerCase();
            const rLbl = isEn ? rRaw : (WF_APPROVAL_ROLE_KO[rRaw] || rRaw);
            const mins = Math.round(Number(st.timeout_seconds || 900) / 60);
            sub = isEn
              ? `${rLbl} · quorum ${st.quorum || 1} · ${mins}m`
              : `${rLbl} ${st.quorum || 1}명 승인 · ${mins}분 안에`;
          } else if (st.kind === "parallel" && Array.isArray(st.branches)) {
            sub = isEn ? `${st.branches.length} branches` : `${st.branches.length}개 영역 병렬 검토`;
          } else if (st.kind === "wait") {
            sub = String(st.wait_for || (isEn ? "wait condition" : "조건 대기"));
          } else if (st.kind === "decision" && Array.isArray(st.outcomes)) {
            sub = st.outcomes.join(" / ");
          }
          const agentLbl = st.kind === "gate" ? "Forseti"
            : (st.kind === "approval" ? "Var"
              : (st.kind === "action" ? "Thor"
                : (st.kind === "verify" || st.kind === "audit" ? "Vidar·Saga" : "Odin")));
          return {
            idx,
            kind: st.kind || "gate",
            title: `${idx + 2}. ${humanizeWorkflowStepTitle(st, meta, isEn)}`,
            sub: String(sub || st.id || ""),
            meta: meta.badge,
            agent: agentLbl
          };
        })
      ];

      const cardW = 216;
      const cardH = 92;
      const gapX = 36;
      const padX = 20;
      const svgW = Math.max(760, padX * 2 + allNodes.length * cardW + Math.max(0, allNodes.length - 1) * gapX);
      const svgH = 236;
      svg.setAttribute("viewBox", `0 0 ${svgW} ${svgH}`);
      svg.setAttribute("data-orig-vbw", String(svgW));
      svg.setAttribute("data-orig-vbh", String(svgH));
      svg.style.minWidth = allNodes.length > 4 ? `${svgW}px` : "0";
      svg.style.width = allNodes.length > 4 ? `${svgW}px` : "100%";
      svg.style.maxWidth = allNodes.length > 4 ? "none" : "100%";
      svg.style.height = "auto";

      const defs = mkSvgEl("defs");
      const m = mkSvgEl("marker", { id: "wf-dag-arr", markerUnits: "userSpaceOnUse", markerWidth: "10", markerHeight: "10", refX: "1.5", refY: "5", orient: "auto" });
      m.appendChild(mkSvgEl("path", { d: "M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z", fill: "var(--sig-live)" }));
      defs.appendChild(m);
      svg.appendChild(defs);

      const edgesLayer = mkSvgEl("g", { class: "cs-graph-layer-edges" });
      const nodesLayer = mkSvgEl("g", { class: "cs-graph-layer-nodes" });
      const y = 72;
      allNodes.forEach((nd, i) => {
        const x = padX + i * (cardW + gapX);
        if (i > 0) {
          const prevRight = padX + (i - 1) * (cardW + gapX) + cardW;
          const eg = mkSvgEl("g", { class: "svg-edge-group", "pointer-events": "none" });
          eg.appendChild(mkSvgEl("path", {
            d: `M${prevRight} ${y + Math.round(cardH / 2)} L${x - 8} ${y + Math.round(cardH / 2)}`,
            fill: "none",
            stroke: "var(--sig-live)",
            "stroke-width": "1.5",
            "stroke-opacity": "0.82",
            "marker-end": "url(#wf-dag-arr)"
          }));
          edgesLayer.appendChild(eg);
        }

        const meta = WF_STEP_KIND_META[nd.kind] || WF_STEP_KIND_META.gate;
        const isSel = nd.idx === wfStudioState.selectedIdx;
        const issues = stepIssues[nd.idx] || [];
        const hasIssue = issues.length > 0;
        const issueSuffix = hasIssue ? ` · ⚠ ${issues.join(" / ")}` : "";
        const g = mkSvgEl("g", {
          class: `graph-node${isSel ? " is-selected" : ""}`,
          tabindex: "0",
          role: "button",
          "data-wf-step-idx": String(nd.idx),
          "aria-current": isSel ? "step" : null,
          "aria-label": `${nd.title} · ${nd.sub}${issueSuffix}`,
          style: "cursor:pointer"
        });
        g.appendChild(mkSvgEl("title", null, `${nd.title} (${nd.agent}): ${nd.sub}${issueSuffix}`));
        g.appendChild(mkSvgEl("rect", { class: "node-hit-area", x: String(x), y: String(y), width: String(cardW), height: String(cardH), rx: "4", fill: "transparent", "pointer-events": "all" }));
        g.appendChild(mkSvgEl("rect", {
          x: String(x),
          y: String(y),
          width: String(cardW),
          height: String(cardH),
          rx: "4",
          fill: "var(--cs-surface, var(--cs-card))",
          stroke: isSel ? "var(--sig-live)" : "var(--cs-hairline)",
          "stroke-width": isSel ? "1.8" : "1"
        }));
        g.appendChild(mkSvgEl("circle", { cx: String(x + cardW - 14), cy: String(y + 16), r: "4.5", fill: hasIssue ? "var(--sig-sec)" : meta.dot }));
        g.appendChild(mkSvgEl("text", { x: String(x + 14), y: String(y + 22), "font-size": "12", "font-weight": "600", fill: hasIssue ? "var(--sig-sec-text)" : meta.color }, `${nd.agent} · ${hasIssue ? wfStudioT("확인 필요", "Check") : nd.meta}`));
        g.appendChild(mkSvgEl("text", { x: String(x + 14), y: String(y + 48), "font-size": "13", "font-weight": "700", fill: "var(--cs-text)" }, truncateAsciiEllipsis(nd.title, 26)));
        g.appendChild(mkSvgEl("text", { x: String(x + 14), y: String(y + 72), "font-size": "12", fill: "var(--cs-text-soft)" }, truncateAsciiEllipsis(hasIssue ? issues[0] : (nd.sub || "-"), 30)));
        const onPick = (ev) => {
          ev?.stopPropagation?.();
          wfStudioState.selectedIdx = nd.idx;
          syncWorkflowStudioUi(true);
          openWorkflowInspectorPanel(g);
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "workflow-builder") {
            window.FdaiUrlState.set({ step: nd.idx === 0 ? null : String(nd.idx) });
          }
        };
        g.addEventListener("click", onPick);
        g.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            onPick(ev);
          }
        });
        nodesLayer.appendChild(g);
      });
      svg.append(edgesLayer, nodesLayer);
      window.fdaiEnforceSvgEdgeBehindNode?.(svg);
    }

    function renderWorkflowStepTree() {
      const wfSearch = document.getElementById("wfStepSearch");
      if (wfSearch && typeof window.fdaiMountResourceAutocomplete === "function" && wfSearch.dataset.csAcMountKind !== "custom") {
        window.fdaiMountResourceAutocomplete({
          input: wfSearch,
          emptyText: "일치하는 워크플로 단계가 없습니다.",
          fetchItems: async (rawQ) => {
            const qLow = String(rawQ || "").trim().toLowerCase();
            const isEn = wfStudioIsEn();
            const allSteps = [
              {
                id: "-1",
                name: wfStudioT("1. 시작 조건", "1. Start condition"),
                rawType: "automation",
                typeLabel: "Heimdall",
                resourceGroup: String(wfStudioState.trigger?.kind || "signal"),
                subHint: String(wfStudioState.trigger?.signal_type || "signal"),
                icon: typeof window.fdaiResolveAzureIcon === "function" ? window.fdaiResolveAzureIcon("automation", "trigger") : "/azure-icons/monitor.svg"
              },
              ...(wfStudioState.steps || []).map((st, idx) => {
                const meta = WF_STEP_KIND_META[st.kind] || WF_STEP_KIND_META.gate;
                const agent = st.kind === "gate" ? "Forseti" : (st.kind === "approval" ? "Var" : (st.kind === "action" ? "Thor" : "Vidar·Saga"));
                const ref = st.gate_ref || st.action_type_ref || st.verify_ref || st.approval_role || st.id || "";
                return {
                  id: String(idx),
                  name: `${idx + 2}. ${st.title || st.id || (isEn ? meta.labelEn : meta.labelKo)}`,
                  rawType: st.kind || "gate",
                  typeLabel: `${agent} · ${meta.badge}`,
                  resourceGroup: String(st.id || ""),
                  subHint: String(ref),
                  icon: typeof window.fdaiResolveAzureIcon === "function" ? window.fdaiResolveAzureIcon(st.kind || "policy", st.title || "") : "/azure-icons/policy.svg"
                };
              })
            ];
            return !qLow
              ? allSteps
              : allSteps.filter((s) => `${s.name} ${s.typeLabel} ${s.resourceGroup} ${s.subHint}`.toLowerCase().includes(qLow));
          },
          onSelect: (it) => {
            if (!it) return;
            wfStudioState.selectedIdx = Number(it.id);
            syncWorkflowStudioUi(true);
            openWorkflowInspectorPanel(wfSearch);
          }
        });
      }
      const tree = document.getElementById("wfStepTreeList");
      if (!tree) return;
      clearEl(tree);
      const stepIssues = computeWorkflowStepIssues(wfStudioState);

      // Trigger item (idx = -1)
      const trigActive = wfStudioState.selectedIdx === -1;
      const trigBtn = mkEl("button", {
        type: "button",
        className: `tree-node-btn${trigActive ? " is-active" : ""}`,
        "data-no-float-open": "1",
        "data-wf-tree-idx": "-1",
        "aria-current": trigActive ? "step" : null
      });
      trigBtn.appendChild(mkEl("span", null, `1. ${wfStudioT("시작 조건", "Start condition")}`));
      trigBtn.appendChild(mkEl("span", { className: "cs-dot", style: `background:${stepIssues[-1]?.length ? "var(--sig-sec)" : "var(--sig-live)"}` }));
      trigBtn.addEventListener("click", () => {
        wfStudioState.selectedIdx = -1;
        syncWorkflowStudioUi(true);
        openWorkflowInspectorPanel(trigBtn);
        if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "workflow-builder") {
          window.FdaiUrlState.set({ step: "-1" });
        }
      });
      tree.appendChild(trigBtn);

      (wfStudioState.steps || []).forEach((st, idx) => {
        const meta = WF_STEP_KIND_META[st.kind] || WF_STEP_KIND_META.gate;
        const isAct = wfStudioState.selectedIdx === idx;
        const hasIssue = Boolean(stepIssues[idx]?.length);
        const btn = mkEl("button", {
          type: "button",
          className: `tree-node-btn${isAct ? " is-active" : ""}`,
          "data-no-float-open": "1",
          "data-wf-tree-idx": String(idx),
          "aria-current": isAct ? "step" : null
        });
        btn.appendChild(mkEl("span", null, `${idx + 2}. ${truncateAsciiEllipsis(st.title || st.id || meta.badge, 22)}`));
        btn.appendChild(mkEl("span", { className: "cs-dot", style: `background:${hasIssue ? "var(--sig-sec)" : meta.dot}` }));
        btn.addEventListener("click", () => {
          wfStudioState.selectedIdx = idx;
          syncWorkflowStudioUi(true);
          openWorkflowInspectorPanel(btn);
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "workflow-builder") {
            window.FdaiUrlState.set({ step: idx === 0 ? null : String(idx) });
          }
        });
        tree.appendChild(btn);
      });
    }

    function focusWorkflowStepTarget(idx, focusHint) {
      const host = document.getElementById("wfStepEditorForm");
      if (focusHint && host) {
        const btn = host.querySelector(`[data-wf-editor-act="${focusHint}"]`);
        if (btn && !btn.disabled) {
          btn.focus();
          return;
        }
      }
      const treeBtn = document.querySelector(`#wfStepTreeList [data-wf-tree-idx="${idx}"]`);
      if (treeBtn) treeBtn.focus();
    }

    function addWorkflowStep(kind) {
      if ((wfStudioState.steps || []).length >= 16) {
        showWfValidation(wfStudioT("단계는 최대 16개까지 추가할 수 있습니다.", "Up to 16 workflow steps are allowed."));
        return;
      }
      const safeKind = ["gate", "approval", "action", "verify"].includes(kind) ? kind : "verify";
      const newStep = { id: nextUniqueWorkflowStepId(safeKind, wfStudioState.steps), kind: safeKind, title: "" };
      if (safeKind === "gate") {
        newStep.title = wfStudioT("정책 · 영향 범위 가드", "Policy & Blast-Radius Guard");
        newStep.gate_ref = "ontology-function:decision.blast_radius";
      } else if (safeKind === "approval") {
        newStep.title = wfStudioT("담당자 승인 관문", "Human Approval Gate");
        newStep.approval_role = "sre_lead";
        newStep.quorum = 1;
        newStep.no_self_approval = true;
        newStep.timeout_seconds = 900;
      } else if (safeKind === "action") {
        newStep.title = wfStudioT("격리 안전 조치 (Shadow)", "Isolated Safe Action (Shadow)");
        newStep.action_type_ref = "remediate.tag-add";
        newStep.target_resource_ref = "${event.resource_ref}";
      } else {
        newStep.title = wfStudioT("독립 효과 검증 · 감사 봉인", "Independent Verify & Audit Seal");
        newStep.verify_ref = "vidar.independent_metrics+saga.seal";
      }
      wfStudioState.steps.push(newStep);
      wfStudioState.selectedIdx = wfStudioState.steps.length - 1;
      localWorkflowDraftActive = true;
      syncWorkflowStudioUi(true);
      openWorkflowInspectorPanel(document.getElementById("wfOpenInspectorBtn"));
      focusWorkflowStepTarget(wfStudioState.selectedIdx);
    }

    function removeWorkflowStep(idx) {
      if (idx < 0 || idx >= wfStudioState.steps.length) return;
      if (wfStudioState.steps.length <= 1) {
        showWfValidation(wfStudioT("최소 1개 이상의 실행/가드 단계가 필요합니다.", "At least one step is required."));
        return;
      }
      wfStudioState.steps.splice(idx, 1);
      wfStudioState.selectedIdx = Math.min(idx, wfStudioState.steps.length - 1);
      localWorkflowDraftActive = true;
      syncWorkflowStudioUi(true);
      focusWorkflowStepTarget(wfStudioState.selectedIdx);
    }

    function moveWorkflowStep(idx, delta) {
      const target = idx + delta;
      if (idx < 0 || target < 0 || target >= wfStudioState.steps.length) return;
      const arr = wfStudioState.steps;
      const tmp = arr[idx];
      arr[idx] = arr[target];
      arr[target] = tmp;
      wfStudioState.selectedIdx = target;
      localWorkflowDraftActive = true;
      syncWorkflowStudioUi(true);
      focusWorkflowStepTarget(target, delta < 0 ? "up" : "down");
    }

    function renderWorkflowStepEditor() {
      const host = document.getElementById("wfStepEditorForm");
      if (!host) return;
      clearEl(host);

      const mkField = (labelTxt, inputEl) => {
        const wrap = mkEl("label", { className: "wf-field" });
        wrap.appendChild(mkEl("span", { className: "wf-field-lbl" }, labelTxt));
        wrap.appendChild(inputEl);
        return wrap;
      };

      const idx = wfStudioState.selectedIdx;
      if (idx === -1) {
        const kindSel = mkEl("select", { className: "cs-select" });
        [["signal", wfStudioT("신호가 들어올 때", "On a signal")], ["schedule", wfStudioT("정해진 주기", "On a schedule")], ["metric", wfStudioT("지표가 기준을 넘을 때", "On a metric threshold")]].forEach(([v, l]) => {
          const o = mkEl("option", { value: v }, l);
          if ((wfStudioState.trigger?.kind || "signal") === v) o.selected = true;
          kindSel.appendChild(o);
        });
        kindSel.addEventListener("change", () => {
          wfStudioState.trigger.kind = kindSel.value;
          localWorkflowDraftActive = true;
          syncWorkflowStudioUi(true);
        });
        const sigInp = mkEl("input", { type: "text", className: "cs-input", "aria-label": wfStudioT("규칙 기반 조건 또는 신호", "Deterministic condition or signal"), value: String(wfStudioState.trigger?.signal_type || "") });
        sigInp.addEventListener("input", () => {
          wfStudioState.trigger.signal_type = sigInp.value;
          localWorkflowDraftActive = true;
          syncWorkflowStudioUi(false, true);
        });
        host.appendChild(mkField(wfStudioT("시작 방식", "Start type"), kindSel));
        host.appendChild(mkField(wfStudioT("시작 신호 또는 주기", "Start signal or schedule"), sigInp));
        return;
      }

      const st = wfStudioState.steps[idx];
      if (!st) return;
      const actBar = mkEl("div", { className: "toolbar-inline", style: "margin-bottom:6px;justify-content:space-between" });
      const moveGrp = mkEl("div", { className: "toolbar-inline" });
      const upBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-wf-editor-act": "up" }, wfStudioT("↑ 위로", "↑ Up"));
      upBtn.disabled = idx <= 0;
      const dnBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-wf-editor-act": "down" }, wfStudioT("↓ 아래로", "↓ Down"));
      dnBtn.disabled = idx >= wfStudioState.steps.length - 1;
      upBtn.addEventListener("click", () => moveWorkflowStep(idx, -1));
      dnBtn.addEventListener("click", () => moveWorkflowStep(idx, 1));
      moveGrp.appendChild(upBtn);
      moveGrp.appendChild(dnBtn);
      const delBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-wf-editor-act": "remove" }, wfStudioT("단계 삭제", "Remove"));
      delBtn.addEventListener("click", () => removeWorkflowStep(idx));
      actBar.appendChild(moveGrp);
      actBar.appendChild(delBtn);
      host.appendChild(actBar);

      const idInp = mkEl("input", { type: "text", className: "cs-input", "aria-label": wfStudioT("단계 ID", "Step ID"), value: String(st.id || "") });
      idInp.addEventListener("input", () => { st.id = idInp.value; localWorkflowDraftActive = true; syncWorkflowStudioUi(false, true); });
      const titleInp = mkEl("input", { type: "text", className: "cs-input", "aria-label": wfStudioT("단계 표시 이름", "Step display title"), value: String(st.title || "") });
      titleInp.addEventListener("input", () => { st.title = titleInp.value; localWorkflowDraftActive = true; syncWorkflowStudioUi(false, true); });
      const stepKind = String(st.kind || "gate").toLowerCase();
      const wfStepKindSelect = mkEl("select", { className: "cs-select", id: "wfStepKindSelect" });
      [
        ["gate", wfStudioT("정책·영향 가드 (Forseti)", "Policy & Risk Guard (Forseti)")],
        ["approval", wfStudioT("담당자 승인 (Var)", "Human Approval (Var)")],
        ["action", wfStudioT("관찰 전용 실행 (Thor)", "Observe-only action (Thor)")],
        ["verify", wfStudioT("독립 검증·감사 (Vidar·Saga)", "Independent Verify & Audit")]
      ].concat(["parallel", "wait", "decision", "audit"].includes(stepKind)
        ? [[stepKind, wfStudioT(WF_STEP_KIND_META[stepKind].labelKo, WF_STEP_KIND_META[stepKind].labelEn)]]
        : []
      ).forEach(([v, l]) => {
        const o = mkEl("option", { value: v }, l);
        if (stepKind === v) o.selected = true;
        wfStepKindSelect.appendChild(o);
      });
      wfStepKindSelect.addEventListener("change", () => {
        st.kind = wfStepKindSelect.value;
        if (st.kind === "gate" && !st.gate_ref) st.gate_ref = "ontology-function:decision.blast_radius";
        if (st.kind === "approval") {
          st.no_self_approval = true;
          st.quorum = Math.max(1, Number(st.quorum || 1));
          st.timeout_seconds = Math.max(60, Number(st.timeout_seconds || 900));
          st.approval_role = st.approval_role || "owner";
        }
        if (st.kind === "action") {
          st.action_type_ref = st.action_type_ref || "remediate.tag-add";
          st.target_resource_ref = st.target_resource_ref || "${event.resource_ref}";
        }
        if (st.kind === "verify" && !st.verify_ref) st.verify_ref = "vidar.independent_metrics+saga.seal";
        localWorkflowDraftActive = true;
        syncWorkflowStudioUi(true);
      });
      host.appendChild(mkField(wfStudioT("단계 유형", "Step Kind"), wfStepKindSelect));
      host.appendChild(mkField(wfStudioT("단계 ID", "Step ID"), idInp));
      host.appendChild(mkField(wfStudioT("표시 이름", "Display Title"), titleInp));

      if (st.kind === "gate") {
        const gInp = mkEl("input", { type: "text", className: "cs-input", "aria-label": wfStudioT("게이트 참조", "Gate reference"), value: String(st.gate_ref || "") });
        gInp.addEventListener("input", () => { st.gate_ref = gInp.value; localWorkflowDraftActive = true; syncWorkflowStudioUi(false, true); });
        host.appendChild(mkField(wfStudioT("정책 확인 기준", "Policy check reference"), gInp));
      } else if (st.kind === "approval") {
        const roleInp = mkEl("input", { type: "text", className: "cs-input", "aria-label": wfStudioT("승인 역할", "Approval role"), value: String(st.approval_role || "owner") });
        roleInp.addEventListener("input", () => { st.approval_role = roleInp.value; localWorkflowDraftActive = true; syncWorkflowStudioUi(false, true); });
        const qInp = mkEl("input", { type: "number", className: "cs-input", "aria-label": wfStudioT("최소 승인 수", "Minimum quorum"), min: "1", max: "5", value: String(st.quorum || 1) });
        qInp.addEventListener("input", () => { st.quorum = Math.max(1, Math.min(5, Number(qInp.value || 1))); localWorkflowDraftActive = true; syncWorkflowStudioUi(false, true); });
        const tInp = mkEl("input", { type: "number", className: "cs-input", "aria-label": wfStudioT("승인 만료 시간(초)", "Approval timeout seconds"), min: "60", max: "86400", value: String(st.timeout_seconds || 900) });
        tInp.addEventListener("input", () => { st.timeout_seconds = Math.max(60, Math.min(86400, Number(tInp.value || 900))); localWorkflowDraftActive = true; syncWorkflowStudioUi(false, true); });
        host.appendChild(mkField(wfStudioT("승인 역할", "Approval Role"), roleInp));
        host.appendChild(mkField(wfStudioT("필요한 승인 인원", "Approvals needed"), qInp));
        host.appendChild(mkField(wfStudioT("승인 만료 시간 (초)", "Timeout (sec)"), tInp));
        host.appendChild(mkEl("span", { className: "cell-muted", style: "font-size:12px" }, wfStudioT("본인 승인 금지와 시간 초과 시 거부는 바꿀 수 없습니다.", "Self-approval stays blocked, and no answer counts as a denial.")));
      } else if (st.kind === "action") {
        const aInp = mkEl("input", { type: "text", className: "cs-input", "aria-label": wfStudioT("등록 ActionType", "Registered ActionType"), value: String(st.action_type_ref || "") });
        aInp.addEventListener("input", () => { st.action_type_ref = aInp.value; localWorkflowDraftActive = true; syncWorkflowStudioUi(false, true); });
        const trInp = mkEl("input", { type: "text", className: "cs-input", "aria-label": wfStudioT("대상 리소스 표현식", "Target resource expression"), value: String(st.target_resource_ref || "${event.resource_ref}") });
        trInp.addEventListener("input", () => { st.target_resource_ref = trInp.value; localWorkflowDraftActive = true; syncWorkflowStudioUi(false, true); });
        host.appendChild(mkField(wfStudioT("실행할 조치", "Action to run"), aInp));
        host.appendChild(mkField(wfStudioT("대상 리소스", "Target resource"), trInp));
      } else if (stepKind === "verify" || stepKind === "audit") {
        const vInp = mkEl("input", { type: "text", className: "cs-input", "aria-label": wfStudioT("독립 검증 기준", "Independent verification spec"), value: String(st.verify_ref || "vidar.independent_metrics+saga.seal") });
        vInp.addEventListener("input", () => { st.verify_ref = vInp.value; localWorkflowDraftActive = true; syncWorkflowStudioUi(false, true); });
        host.appendChild(mkField(wfStudioT("효과 확인 기준", "Verification reference"), vInp));
      }
    }

    function syncWorkflowStudioUi(rebuildEditor, skipEditorRebuild) {
      const nameEl = document.getElementById("wfActiveName");
      if (nameEl) nameEl.textContent = wfStudioIsEn() ? hWorkflowNameEn(wfStudioState.name) : hWorkflowName(wfStudioState.name);
      setBadgeEl(
        document.getElementById("wfModeBadge"),
        "human",
        wfStudioT("관찰 전용 잠금", "Observe-Only Locked"),
        true
      );
      const dirtyBadge = document.getElementById("wfDirtyBadge");
      if (dirtyBadge) {
        dirtyBadge.hidden = !localWorkflowDraftActive;
        const forkSuffix = wfStudioState.origin !== "operator-draft"
          ? wfStudioT(" · 새 관찰 전용 초안으로 분기 저장", " · Will fork as observe-only draft")
          : "";
        dirtyBadge.textContent = `${wfStudioT("미저장 변경", "Unsaved Changes")}${forkSuffix}`;
      }
      const delBtn = document.getElementById("wfDeleteDraftBtn");
      if (delBtn) delBtn.hidden = !(wfStudioState.origin === "operator-draft" && wfStudioState.draftId);

      const metaName = document.getElementById("wfMetaNameInput");
      const metaVer = document.getElementById("wfMetaVersionInput");
      const metaAcc = document.getElementById("wfMetaAccuracyInput");
      const metaDesc = document.getElementById("wfMetaDescInput");
      const metaAnti = document.getElementById("wfMetaAntiScopeInput");
      const metaDays = document.getElementById("wfMetaShadowDaysInput");
      const metaSamples = document.getElementById("wfMetaMinSamplesInput");
      if (metaName && document.activeElement !== metaName) metaName.value = String(wfStudioState.name || "");
      if (metaVer && document.activeElement !== metaVer) metaVer.value = String(wfStudioState.version || "1.0.0");
      if (metaAcc && document.activeElement !== metaAcc) metaAcc.value = String(wfStudioState.promotion_gate?.min_accuracy ?? 0.98);
      if (metaDesc && document.activeElement !== metaDesc) metaDesc.value = String(wfStudioState.description || "");
      if (metaAnti && document.activeElement !== metaAnti) metaAnti.value = String(wfStudioState.anti_scope || "");
      if (metaDays && document.activeElement !== metaDays) metaDays.value = String(wfStudioState.promotion_gate?.min_shadow_days || 21);
      if (metaSamples && document.activeElement !== metaSamples) metaSamples.value = String(wfStudioState.promotion_gate?.min_samples || 40);

      renderWorkflowDagSvg(wfStudioState);
      renderWorkflowStepTree();
      if (!skipEditorRebuild || rebuildEditor) renderWorkflowStepEditor();

      const yamlText = workflowModelToYaml(wfStudioState);
      const yamlEl = document.getElementById("wfYamlPreview");
      if (yamlEl) {
        if (typeof renderGovCodeHost === "function") {
          renderGovCodeHost(yamlEl, yamlText, "yaml", wfStudioT("워크플로 YAML 정의", "Workflow YAML Definition"), "360px");
        } else {
          yamlEl.textContent = yamlText;
        }
      }

      renderWorkflowInspectorHead();
      renderWorkflowSafeguards(wfLocalStaticValidate(wfStudioState));
    }

    function wfStudioLoadFromTemplate(tpl) {
      if (!tpl) return;
      const doc = tpl.workflowDocument || null;
      wfStudioState.draftId = tpl.origin === "operator-draft" ? String(tpl.draftId || tpl.definitionId || "") : "";
      wfStudioState.revision = tpl.origin === "operator-draft" ? Number(tpl.revision || 0) : 0;
      wfStudioState.origin = String(tpl.origin || "upstream");
      wfStudioState.editable = wfStudioState.origin === "operator-draft";
      wfStudioState.name = String(doc?.name || tpl.rawName || tpl.name || "draft-shadow").replace(/\.v[\d.]+.*\.yaml$/i, "").replace(/\.yaml$/i, "");
      wfStudioState.version = String(doc?.version || tpl.version || "1.0.0");
      wfStudioState.mode = "shadow";
      wfStudioState.description = String(doc?.description || tpl.msg || "");
      wfStudioState.trigger = (doc && doc.trigger && typeof doc.trigger === "object")
        ? { kind: String(doc.trigger.kind || "signal"), signal_type: String(doc.trigger.signal_type || doc.trigger.schedule || doc.trigger.condition || tpl.n1 || "change.request.submitted") }
        : { kind: "signal", signal_type: String(tpl.n1 || "change.request.submitted") };
      wfStudioState.promotion_gate = (doc && doc.promotion_gate && typeof doc.promotion_gate === "object")
        ? {
            min_shadow_days: Number(doc.promotion_gate.min_shadow_days || 21),
            min_samples: Number(doc.promotion_gate.min_samples || 40),
            min_accuracy: Number(doc.promotion_gate.min_accuracy ?? 0.98),
            max_policy_escapes: 0
          }
        : { min_shadow_days: 21, min_samples: 40, min_accuracy: 0.98, max_policy_escapes: 0 };
      wfStudioState.anti_scope = String(doc?.anti_scope || tpl.antiScope || wfStudioT("근거가 부족하거나 승인이 없으면 실제 리소스를 바꾸지 않습니다.", "Never change a real resource without enough evidence and an approval."));

      if (doc && Array.isArray(doc.steps) && doc.steps.length) {
        wfStudioState.steps = doc.steps.map((s, i) => ({
          id: String(s.id || `step_${i + 1}`),
          kind: String(s.kind || "gate").toLowerCase(),
          title: String(s.title || humanizeWorkflowStepTitle({ id: s.id || `step_${i + 1}` }, WF_STEP_KIND_META[String(s.kind || "gate").toLowerCase()] || WF_STEP_KIND_META.gate, wfStudioIsEn())),
          gate_ref: s.gate_ref ? String(s.gate_ref) : "",
          approval_role: s.approval_role ? String(s.approval_role) : "owner",
          quorum: Number(s.quorum || 1),
          no_self_approval: true,
          timeout_seconds: Number(s.timeout_seconds || 900),
          action_type_ref: s.action_type_ref ? String(s.action_type_ref) : "",
          target_resource_ref: s.params?.target_resource_ref ? String(s.params.target_resource_ref) : (s.target_resource_ref ? String(s.target_resource_ref) : "${event.resource_ref}"),
          verify_ref: s.verify_ref ? String(s.verify_ref) : ""
        }));
      } else {
        wfStudioState.steps = [
          { id: "policy_guard", kind: "gate", title: String(tpl.n2 || "정책·영향 가드"), gate_ref: "ontology-function:decision.blast_radius" },
          { id: "human_approval", kind: "approval", title: String(tpl.n3 || "담당자 승인 관문"), approval_role: "sre_lead", quorum: 1, no_self_approval: true, timeout_seconds: 900 },
          { id: "isolated_action", kind: "action", title: String(tpl.n4 || "격리 실행 (Shadow)"), action_type_ref: "ops.review-remediation", target_resource_ref: "${event.resource_ref}" },
          { id: "verify_audit", kind: "verify", title: "독립 지표 검증 · 감사 봉인", verify_ref: "vidar.independent_metrics+saga.seal" }
        ];
      }
      wfStudioState.selectedIdx = 0;
      syncWorkflowStudioUi(true);
    }
    window.__wfStudioLoadFromTemplate = wfStudioLoadFromTemplate;
    window.__wfStudioGetActiveSelection = () => ({
      draftId: wfStudioState.draftId || "",
      name: wfStudioState.name || ""
    });

    async function confirmDiscardUnsavedWorkflow(triggerEl) {
      if (!localWorkflowDraftActive) return true;
      return confirmGovernanceAction(
        triggerEl,
        wfStudioT("미저장 편집 내용 전환", "Discard Unsaved Changes"),
        wfStudioT("저장하지 않은 워크플로 편집 내용이 있습니다. 다른 워크플로로 전환하면 현재 미저장 편집 내용이 초기화됩니다.", "You have unsaved workflow edits. Switching templates will discard unsaved edits."),
        () => Boolean(localWorkflowDraftActive)
      );
    }
    window.__wfStudioConfirmSwitch = confirmDiscardUnsavedWorkflow;

    async function runWorkflowStaticValidation() {
      if (wfInFlight) return;
      const btn = document.getElementById("wfDryRunBtn");
      const localVal = wfLocalStaticValidate(wfStudioState);
      renderWorkflowSafeguards(localVal);
      wfInFlight = true;
      if (btn) btn.disabled = true;
      try {
        const resp = await wfFetchWithTimeout("/api/v1/governance/workflows/validate", {
          method: "POST",
          credentials: "same-origin",
          headers: wfAuthHeaders("gov-wf-val"),
          body: JSON.stringify({
            name: wfStudioState.name,
            version: wfStudioState.version,
            default_mode: "shadow",
            description: wfStudioState.description,
            trigger: wfStudioState.trigger,
            promotion_gate: wfStudioState.promotion_gate,
            steps: wfStudioState.steps,
            anti_scope: wfStudioState.anti_scope
          })
        }, 15000);
        const body = await resp.json().catch(() => ({}));
        if (resp.status === 401) {
          showWfValidation(wfStudioT(
            `로컬 정적 검증 ${localVal.passed_count}/${localVal.total_checks} 통과 (서버 검증 API 호출에는 인증 헤더가 필요합니다).`,
            `Local static check ${localVal.passed_count}/${localVal.total_checks} passed (server validation requires authentication).`
          ));
          return;
        }
        if (resp.ok && body.data) {
          renderWorkflowSafeguards(body.data);
          const ok = Boolean(body.data.static_validation_passed);
          showWfValidation(ok
            ? wfStudioT(`서버 7대 안전장치 정적 검증 통과 (${body.data.passed_count}/${body.data.total_checks}) · 실제 Azure Dry-Run 및 실행 권한 부여 없음.`, `Server 7-safeguard static validation passed (${body.data.passed_count}/${body.data.total_checks}) · no live dry-run or execution authority.`)
            : wfStudioT(`정적 검증 보완 필요 (${body.data.passed_count}/${body.data.total_checks}): ${(body.data.errors || []).join(" / ")}`, `Validation needs attention (${body.data.passed_count}/${body.data.total_checks}): ${(body.data.errors || []).join(" / ")}`));
        } else {
          showWfValidation(String(body?.error?.message || wfStudioT("정적 검증 응답 오류", "Validation response error")));
        }
      } catch (err) {
        const isAbort = err && err.name === "AbortError";
        showWfValidation(isAbort
          ? wfStudioT("서버 검증 요청이 15초를 초과해 중단되었습니다 (로컬 결과 표시 중).", "Server validation timed out after 15s (showing local result).")
          : wfStudioT("네트워크 오류로 서버 검증을 완료하지 못했습니다 (로컬 결과 표시 중).", "Network error during server validation (showing local result)."));
      } finally {
        wfInFlight = false;
        if (btn) btn.disabled = false;
      }
    }

    async function saveWorkflowDraftToLedger() {
      if (wfInFlight) return;
      const btn = document.getElementById("wfSaveDraftBtn");
      const val = wfLocalStaticValidate(wfStudioState);
      renderWorkflowSafeguards(val);
      if (!val.static_validation_passed || !val.approval_before_action) {
        showWfValidation(wfStudioT(
          `저장 전 안전장치 보완 필요: ${(val.errors || []).join(" / ")}`,
          `Fix safety checks before saving: ${(val.errors || []).join(" / ")}`
        ));
        return;
      }
      wfInFlight = true;
      if (btn) btn.disabled = true;
      try {
        const reqPayload = {
          draft_id: wfStudioState.draftId || undefined,
          expected_revision: wfStudioState.draftId ? Number(wfStudioState.revision || 0) : undefined,
          workflow_name: wfStudioState.name,
          version: wfStudioState.version,
          default_mode: "shadow",
          description: wfStudioState.description,
          trigger: wfStudioState.trigger,
          promotion_gate: wfStudioState.promotion_gate,
          steps: wfStudioState.steps,
          anti_scope: wfStudioState.anti_scope
        };
        const resp = await wfFetchWithTimeout("/api/v1/governance/workflows/drafts", {
          method: "POST",
          credentials: "same-origin",
          headers: wfAuthHeaders("gov-wf-save"),
          body: JSON.stringify(reqPayload)
        }, 15000);
        const body = await resp.json().catch(() => ({}));
        if (resp.status === 401) {
          showWfValidation(wfStudioT("인증이 필요합니다. 운영자 토큰 또는 로그인 세션을 확인한 뒤 초안을 저장하세요.", "Authentication required. Verify your operator token or login session before saving drafts."));
          return;
        }
        if (resp.status === 409) {
          showWfValidation(String(body?.error?.message || wfStudioT("다른 세션에서 초안이 갱신되었습니다. 새로고침 후 다시 저장하세요.", "Draft revision conflict. Refresh before saving.")));
          return;
        }
        if (!resp.ok || !body.persisted) {
          if (body?.error?.validation) renderWorkflowSafeguards(body.error.validation);
          showWfValidation(String(body?.error?.message || wfStudioT("워크플로 초안 저장에 실패했습니다.", "Failed to save workflow draft.")));
          return;
        }
        const saved = body.data?.draft;
        if (saved && saved.draft_id) {
          wfStudioState.draftId = saved.draft_id;
          wfStudioState.revision = Number(saved.revision || 1);
          wfStudioState.origin = "operator-draft";
          wfStudioState.editable = true;
        }
        localWorkflowDraftActive = false;
        syncWorkflowStudioUi(false, true);
        showWfValidation(wfStudioT(
          `Shadow 초안 '${wfStudioState.name}'이 PostgreSQL 감사 기록에 저장되었습니다 (Rev #${saved?.revision || 1} · 실행 권한 부여 없음).`,
          `Shadow draft '${wfStudioState.name}' saved to operational history (Rev #${saved?.revision || 1} · no execution authority).`
        ));
        if (typeof probeGovernanceApi === "function") {
          await probeGovernanceApi("workflow-builder", true);
        }
      } catch (err) {
        const isAbort = err && err.name === "AbortError";
        showWfValidation(isAbort
          ? wfStudioT("초안 저장 요청이 15초를 초과했습니다.", "Saving workflow draft timed out after 15s.")
          : wfStudioT("초안 저장 중 네트워크 오류가 발생했습니다.", "Network error while saving workflow draft."));
      } finally {
        wfInFlight = false;
        if (btn) btn.disabled = false;
      }
    }

    async function deleteWorkflowDraftFromLedger(triggerBtn) {
      if (wfInFlight || !wfStudioState.draftId) return;
      const ok = await confirmGovernanceAction(
        triggerBtn,
        wfStudioT("Shadow 초안 삭제", "Delete Shadow Draft"),
        wfStudioT(`저장된 초안 '${wfStudioState.name}'을 삭제합니다. 운영 카탈로그 정의는 영향받지 않습니다.`, `Delete saved draft '${wfStudioState.name}'. Upstream catalog workflows are unaffected.`),
        () => Boolean(wfStudioState.draftId)
      );
      if (!ok) return;
      wfInFlight = true;
      if (triggerBtn) triggerBtn.disabled = true;
      try {
        const resp = await wfFetchWithTimeout(`/api/v1/governance/workflows/drafts/${encodeURIComponent(wfStudioState.draftId)}`, {
          method: "DELETE",
          credentials: "same-origin",
          headers: wfAuthHeaders("gov-wf-del")
        }, 15000);
        const body = await resp.json().catch(() => ({}));
        if (resp.status === 401) {
          showWfValidation(wfStudioT("인증이 필요합니다. 운영자 토큰을 확인하세요.", "Authentication required."));
          return;
        }
        if (!resp.ok || !body.deleted) {
          showWfValidation(String(body?.error?.message || wfStudioT("초안 삭제에 실패했습니다.", "Failed to delete draft.")));
          return;
        }
        wfStudioState.draftId = "";
        wfStudioState.revision = 0;
        wfStudioState.origin = "operator-draft";
        localWorkflowDraftActive = false;
        syncWorkflowStudioUi(true);
        showWfValidation(wfStudioT("저장된 Shadow 초안이 삭제되었습니다.", "Saved Shadow draft deleted."));
        if (typeof probeGovernanceApi === "function") {
          await probeGovernanceApi("workflow-builder", true);
        }
      } catch (err) {
        const isAbort = err && err.name === "AbortError";
        showWfValidation(isAbort
          ? wfStudioT("초안 삭제 요청이 15초를 초과했습니다.", "Deleting draft timed out after 15s.")
          : wfStudioT("초안 삭제 중 네트워크 오류가 발생했습니다.", "Network error while deleting draft."));
      } finally {
        wfInFlight = false;
        if (triggerBtn) triggerBtn.disabled = false;
      }
    }

    function wfCopyYamlFallback(txt) {
      const yamlEl = document.getElementById("wfYamlPreview");
      if (yamlEl) {
        yamlEl.hidden = false;
        if (typeof renderGovCodeHost === "function") {
          renderGovCodeHost(yamlEl, txt, "yaml", wfStudioT("워크플로 YAML 정의", "Workflow YAML Definition"), "360px");
        } else {
          yamlEl.textContent = txt;
        }
      }
      try {
        const ta = document.createElement("textarea");
        ta.value = txt;
        ta.setAttribute("readonly", "readonly");
        ta.style.position = "fixed";
        ta.style.opacity = "0";
        document.body.appendChild(ta);
        ta.select();
        const copied = typeof document.execCommand === "function" && document.execCommand("copy");
        document.body.removeChild(ta);
        if (copied) {
          showWfValidation(wfStudioT("YAML 정의를 클립보드에 복사했습니다.", "Copied YAML definition to clipboard."));
          return;
        }
      } catch (_ignore) { window.__fdaiReportDiag?.("governance", _ignore); }
      showWfValidation(wfStudioT("브라우저 클립보드 권한이 제한되어 YAML 원문 보기를 열었습니다. 원문에서 직접 복사하세요.", "Clipboard API unavailable; YAML preview has been opened for manual copy."));
    }

    (function wireWorkflowStudioEvents() {
      const panel = document.querySelector('.panel-view[data-panel-id="workflow-builder"]');
      if (!panel || panel.dataset.wfStudioWired) return;
      panel.dataset.wfStudioWired = "1";

      panel.querySelectorAll("[data-wf-add-kind]").forEach((btn) => {
        btn.addEventListener("click", () => addWorkflowStep(btn.getAttribute("data-wf-add-kind") || "gate"));
      });
      document.getElementById("wfOpenInspectorBtn")?.addEventListener("click", (ev) => openWorkflowInspectorPanel(ev.currentTarget));
      panel.querySelector("[data-yaml-toggle]")?.addEventListener("click", () => {
        window.setTimeout(() => {
          const yEl = document.getElementById("wfYamlPreview");
          if (!applyingGovernanceUrlState && yEl && window.FdaiUrlState && activeGovernancePanelId() === "workflow-builder") {
            window.FdaiUrlState.set({ yaml: !yEl.hidden ? "1" : null });
          }
        }, 0);
      });
      window.__wfStudioApplyStepFromUrl = (stepNum) => {
        const maxIdx = (wfStudioState.steps || []).length - 1;
        if (!Number.isFinite(stepNum) || stepNum < -1 || stepNum > maxIdx) return;
        wfStudioState.selectedIdx = stepNum;
        syncWorkflowStudioUi(true);
      };
      window.__wfStudioLoadBlueprintDraft = (bp) => {
        if (!bp) return;
        const rawSlug = String(bp.id || "blueprint-draft").replace(/[^a-zA-Z0-9._-]+/g, "-").replace(/^-+|-+$/g, "") || "blueprint-draft";
        const slug = `draft-${rawSlug.replace(/^draft-/i, "")}`.slice(0, 64);
        const title = wfStudioIsEn() ? (bp.titleEn || bp.titleKo || slug) : (bp.titleKo || bp.titleEn || slug);
        const scopeTxt = String(bp.scope || "${event.resource_ref}");
        const toolsTxt = String(bp.rawTools || bp.toolsKo || "read-only");
        wfStudioState.draftId = "";
        wfStudioState.revision = 0;
        wfStudioState.name = slug;
        wfStudioState.version = "1.0.0";
        wfStudioState.mode = "shadow";
        wfStudioState.origin = "operator-draft";
        wfStudioState.editable = true;
        wfStudioState.description = `${title} · 범위: ${scopeTxt} · 허용 도구: ${toolsTxt}`;
        wfStudioState.trigger = { kind: "signal", signal_type: `blueprint:${rawSlug}` };
        wfStudioState.anti_scope = "자동화 템플릿 초안은 Shadow 모드로 고정되며 7대 안전장치 및 담당자 승인 없이 실행할 수 없습니다.";
        wfStudioState.steps = [
          { id: "policy_guard", kind: "gate", title: "정책 · 영향 범위 가드", gate_ref: "ontology-function:decision.blast_radius" },
          { id: "human_approval", kind: "approval", title: "담당자 명시적 승인 관문", approval_role: "sre_lead", quorum: 1, no_self_approval: true, timeout_seconds: 900 },
          { id: "blueprint_shadow_action", kind: "action", title: `${title} (Shadow)`, action_type_ref: rawSlug, target_resource_ref: scopeTxt },
          { id: "independent_verify", kind: "verify", title: "독립 지표 검증 · 감사 봉인", verify_ref: "vidar.independent_metrics+saga.seal" }
        ];
        wfStudioState.selectedIdx = 0;
        wfStudioState.lastValidation = null;
        if (typeof syncWorkflowStudioUi === "function") syncWorkflowStudioUi(false);
        if (typeof showWfValidation === "function") {
          const stepCntTxt = typeof govFormatNumber === "function" ? govFormatNumber((wfStudioState.steps || []).length) : String((wfStudioState.steps || []).length);
          const loadedAt = typeof hTimestamp === "function" ? hTimestamp(Date.now()) : "";
          showWfValidation(wfStudioT(
            `자동화 템플릿 '${title}'에서 관찰 전용(Shadow) 초안(${stepCntTxt}단계)을 열었습니다${loadedAt ? ` · ${loadedAt}` : ""}.`,
            `Opened Shadow draft (${stepCntTxt} steps) from blueprint '${title}'${loadedAt ? ` · ${loadedAt}` : ""}.`
          ));
        }
        govPushActivity({ domain: "governance", panel: "workflow-builder", action: "open_blueprint_draft", id: bp.id || slug, title });
      };
      document.getElementById("wfSaveDraftBtn")?.addEventListener("click", () => saveWorkflowDraftToLedger());
      document.getElementById("wfDeleteDraftBtn")?.addEventListener("click", (ev) => deleteWorkflowDraftFromLedger(ev.currentTarget));
      document.getElementById("wfCopyYamlBtn")?.addEventListener("click", async () => {
        const txt = workflowModelToYaml(wfStudioState);
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          try {
            await navigator.clipboard.writeText(txt);
            showWfValidation(wfStudioT("YAML 정의를 클립보드에 복사했습니다.", "Copied YAML definition to clipboard."));
            return;
          } catch (_err) {
            wfCopyYamlFallback(txt);
            return;
          }
        }
        wfCopyYamlFallback(txt);
      });
      document.getElementById("wfCopyJsonBtn")?.addEventListener("click", (ev) => {
        govCopyJsonSafe({
          name: wfStudioState.name,
          version: wfStudioState.version,
          mode: wfStudioState.mode,
          origin: wfStudioState.origin,
          description: wfStudioState.description,
          trigger: wfStudioState.trigger,
          promotion_gate: wfStudioState.promotion_gate,
          anti_scope: wfStudioState.anti_scope,
          steps: wfStudioState.steps
        }, "워크플로 명세 JSON", ev.currentTarget);
      });
      document.getElementById("wfExportJsonlBtn")?.addEventListener("click", (ev) => {
        const recs = [
          { kind: "workflow_meta", name: wfStudioState.name, version: wfStudioState.version, mode: wfStudioState.mode, trigger: wfStudioState.trigger },
          ...(Array.isArray(wfStudioState.steps) ? wfStudioState.steps.map((s, idx) => ({ kind: "workflow_step", order: idx + 1, ...s })) : [])
        ];
        govExportJsonlSafe(recs, `governance-workflow-${wfStudioState.name || "draft"}.jsonl`, ev.currentTarget);
      });
      document.getElementById("wfChecklistBtn")?.addEventListener("click", (ev) => {
        const stepsCnt = (wfStudioState.steps || []).length;
        govAddChecklistItem(
          `[워크플로 초안 검토] ${wfStudioState.name || "draft"} (${govFormatNumber(stepsCnt)}단계 · ${wfStudioState.mode || "shadow"}) 7대 안전장치 검증`,
          { name: wfStudioState.name, mode: wfStudioState.mode, steps: stepsCnt },
          ev.currentTarget
        );
      });

      const bindMeta = (id, applyFn) => {
        const el = document.getElementById(id);
        if (!el) return;
        el.addEventListener("input", () => {
          applyFn(el.value);
          localWorkflowDraftActive = true;
          syncWorkflowStudioUi(false, true);
        });
      };
      bindMeta("wfMetaNameInput", (v) => { wfStudioState.name = v.replace(/[^a-zA-Z0-9._-]/g, "-").slice(0, 96); });
      bindMeta("wfMetaVersionInput", (v) => { wfStudioState.version = v.replace(/[^a-zA-Z0-9._-]/g, "").slice(0, 32) || "1.0.0"; });
      bindMeta("wfMetaAccuracyInput", (v) => {
        const n = Number(v);
        wfStudioState.promotion_gate.min_accuracy = Number.isFinite(n) ? Math.max(0.9, Math.min(1.0, n)) : 0.98;
      });
      bindMeta("wfMetaDescInput", (v) => { wfStudioState.description = v.slice(0, 500); });
      bindMeta("wfMetaAntiScopeInput", (v) => { wfStudioState.anti_scope = v; });
      bindMeta("wfMetaShadowDaysInput", (v) => { wfStudioState.promotion_gate.min_shadow_days = Math.max(1, Number(v || 21)); });
      bindMeta("wfMetaMinSamplesInput", (v) => { wfStudioState.promotion_gate.min_samples = Math.max(1, Number(v || 40)); });

      window.addEventListener("fdai:locale-change", () => {
        syncWorkflowStudioUi(true);
      });

      // Override static validate & new draft handlers cleanly via capture-safe studio functions
      window.__wfStudioValidate = runWorkflowStaticValidation;
      window.__wfStudioNewBlankDraft = () => {
        wfStudioState.draftId = "";
        wfStudioState.revision = 0;
        wfStudioState.origin = "operator-draft";
        wfStudioState.editable = true;
        wfStudioState.name = `draft-shadow-${Date.now().toString().slice(-4)}`;
        wfStudioState.version = "0.1.0-draft";
        wfStudioState.mode = "shadow";
        wfStudioState.description = "신규 관찰 전용(Shadow) 자동화 초안";
        wfStudioState.trigger = { kind: "signal", signal_type: "change.request.submitted" };
        wfStudioState.promotion_gate = { min_shadow_days: 21, min_samples: 40, min_accuracy: 0.98, max_policy_escapes: 0 };
        wfStudioState.anti_scope = "영향 범위 미측정 또는 담당자 승인 없는 변경을 자동 차단하며 Shadow 모드로 잠금 유지합니다.";
        wfStudioState.steps = [
          { id: "policy_guard", kind: "gate", title: "정책 · 영향 범위 가드", gate_ref: "ontology-function:decision.blast_radius" },
          { id: "human_approval", kind: "approval", title: "담당자 승인 관문", approval_role: "sre_lead", quorum: 1, no_self_approval: true, timeout_seconds: 900 },
          { id: "isolated_action", kind: "action", title: "격리 안전 조치 (Shadow)", action_type_ref: "remediate.tag-add", target_resource_ref: "${event.resource_ref}" },
          { id: "independent_verify", kind: "verify", title: "독립 효과 검증 · 감사 봉인", verify_ref: "vidar.independent_metrics+saga.seal" }
        ];
        wfStudioState.selectedIdx = 0;
        localWorkflowDraftActive = true;
        syncWorkflowStudioUi(true);
      };

      // First render
      syncWorkflowStudioUi(true);
    })();
