    // Pure rules of the governance lists: page merging, status filters and what an empty or
    // unmeasured value may say. Kept free of the DOM so tests/governance_list_facts.test.cjs runs
    // this file as shipped.
    const GOV_FW_PAGE_LIMIT = 500;
    const GOV_FW_MAX_PAGES = 12;

    // Rows the server holds for one framework, from its first page.
    function govFrameworkTotal(page, apiKey) {
      const csaTotal = page?.csa_summary?.filtered_total;
      if (typeof csaTotal === "number") return csaTotal;
      const counted = page?.counts?.[String(apiKey || "").replace(/-/g, "_")];
      return typeof counted === "number" ? counted : null;
    }

    // Offsets still to read after a first page of `loaded` rows.
    function govFrameworkOffsets(total, loaded) {
      const out = [];
      if (loaded < GOV_FW_PAGE_LIMIT) return out;
      for (let at = GOV_FW_PAGE_LIMIT; at < total && out.length < GOV_FW_MAX_PAGES - 1; at += GOV_FW_PAGE_LIMIT) out.push(at);
      return out;
    }

    // Joins the pages of one framework. A page that failed is left out, and `total` still says how
    // many rows exist, so the screen can tell a short list from a complete one.
    function govMergeFrameworkPages(pages, apiKey) {
      const ok = pages.filter((p) => p && typeof p === "object");
      if (!ok.length) return null;
      const seen = new Set();
      const controls = [];
      ok.forEach((page) => (Array.isArray(page.controls) ? page.controls : []).forEach((ctrl) => {
        const id = String(ctrl.control_id || ctrl.id || "");
        if (id && seen.has(id)) return;
        if (id) seen.add(id);
        controls.push(ctrl);
      }));
      const merged = { ...ok[0], controls };
      if (ok.length > 1 && ok[0].interview_queue_summary) {
        const sum = { ...ok[0].interview_queue_summary };
        ["open_high_impact_count", "answered_count", "auto_observed_count", "not_in_scope_count"].forEach((field) => {
          sum[field] = ok.reduce((acc, p) => acc + Number(p.interview_queue_summary?.[field] || 0), 0);
        });
        merged.interview_queue_summary = sum;
      }
      const total = govFrameworkTotal(ok[0], apiKey);
      const complete = ok.length === pages.length && (total == null || pages.length * GOV_FW_PAGE_LIMIT >= total);
      return { data: merged, loaded: controls.length, total: complete ? controls.length : Math.max(total || 0, controls.length), complete };
    }

    // One status or method filter of the framework list. The bars and the select use the same values.
    function govFrameworkTierMatches(tier, it) {
      const state = String(it.assessmentState || "");
      switch (tier) {
        case "all": return true;
        case "compliant": return state === "auto_compliant" || (state === "operator_interviewed" && it.satisfaction === "satisfied");
        case "interview_open": return state === "operator_interviewed" && it.satisfaction !== "satisfied";
        case "awaiting_evidence": return !state || state === "awaiting_evidence";
        case "auto_violated":
        case "interview_required":
        case "operator_interviewed":
        case "not_in_scope": return state === tier;
        case "in_scope": return state !== "not_in_scope" && it.inScope !== false;
        case "automated":
        case "semi_automated":
        case "manual_evidence": return it.automationTier === tier;
        default: return true;
      }
    }

    const GOV_FW_BAR_FIELDS = [
      "auto_compliant", "operator_interviewed", "interview_satisfied", "interview_not_applicable",
      "interview_required", "awaiting_evidence", "not_in_scope"
    ];

    // The parts of a framework's bar. An answer counts as met only when it says so; an answer that
    // names a gap, or that nothing can judge, is still open.
    function govFrameworkBar(f) {
      const n = (field) => Number(f?.[field] || 0);
      return {
        compliant: n("auto_compliant") + n("interview_satisfied"),
        pending: n("interview_required") + n("awaiting_evidence")
          + n("operator_interviewed") - n("interview_satisfied") - n("interview_not_applicable"),
        inactive: n("not_in_scope") + n("interview_not_applicable")
      };
    }

    // What a saved answer says about the control. Saving an answer does not make it met.
    function govInterviewVerdict(satisfaction, isMsrc) {
      switch (String(satisfaction || "unknown")) {
        case "satisfied": return { status: "인터뷰 응답 완료", tone: "live" };
        case "not_applicable": return isMsrc
          ? { status: "비영향 확인 (인터뷰)", tone: "neutral" }
          : { status: "해당 없음 응답 (인터뷰)", tone: "neutral" };
        case "mitigated": return isMsrc
          ? { status: "완화 적용 확인 (인터뷰)", tone: "live" }
          : { status: "부분 적용 응답 (인터뷰)", tone: "sre" };
        case "unverified": return { status: "패치 일정 수립 (인터뷰)", tone: "sre" };
        case "violated": return { status: "미적용 응답 (인터뷰)", tone: "sec" };
        default: return { status: "응답 저장됨 · 충족 여부 미판정", tone: "neutral" };
      }
    }

    // Violations of one rule in its latest evaluation. Null means the evaluation decided nothing,
    // which is not the same as zero violations.
    function govRuleViolations(raw, summaryCount) {
      const bo = raw?.baseline_outcomes || null;
      if (bo && bo.evaluated) {
        const violated = Number(bo.violated || 0);
        return violated > 0 || Number(bo.compliant || 0) > 0 ? violated : null;
      }
      if (typeof summaryCount === "number") return summaryCount;
      return typeof raw?.findings_24h === "number" ? raw.findings_24h : null;
    }

    // The framework that holds most rows of one state, so a shortcut opens a list that has them.
    function govBusiestFramework(frameworks, field) {
      return (Array.isArray(frameworks) ? frameworks : [])
        .filter((f) => Number(f?.[field] || 0) > 0)
        .sort((a, b) => Number(b[field]) - Number(a[field]))[0] || null;
    }

    // What the linked-rules cell says for a control no catalog rule is linked to.
    function govControlLinkNote(ctrl) {
      const state = String(ctrl?.assessmentState || "");
      if (state === "auto_violated" || state === "auto_compliant") return "자동 관측 (연결 규칙 없음)";
      if (state === "not_in_scope") return "대상 리소스 없음";
      return "수동 검토";
    }

    // A CVSS score, or that there is none. Feeds write 0 for a missing score.
    function govCvssText(score) {
      const n = Number(score);
      return score != null && n > 0 ? `CVSS ${n.toFixed(1)}` : "CVSS 미측정";
    }

    // How many controls the filters leave, and whether the list itself is complete.
    function govFrameworkCountText(shown, fw) {
      const num = (n) => Number(n).toLocaleString("ko-KR");
      const loaded = Array.isArray(fw?.items) ? fw.items.length : 0;
      const text = shown === loaded ? `기준 ${num(shown)}건` : `기준 ${num(shown)} / ${num(loaded)}건`;
      return fw?.partial ? `${text} · 전체 ${num(fw.availableTotal)}건 중 일부만 불러옴` : text;
    }

    // ── What a detail panel says ──

    // Why a control-loop step ended as it did, or "" when the stored reason is not known.
    function govTrustReasonKo(raw) {
      const code = String(raw || "").trim();
      const tag = code.match(/^missing_required_tag:\s*([\w.-]+)$/i);
      if (tag) return `필수 태그 ${tag[1]} 없음`;
      const evalRun = code.match(/^t0_opa_eval:resources=(\d+),open=(\d+)/i);
      if (evalRun) return `리소스 ${evalRun[1]}개를 점검해 미해결 항목 ${evalRun[2]}건 확인`;
      return "";
    }

    // What follows from one routing result.
    function govRouteNextKo(route) {
      switch (String(route || "").toLowerCase()) {
        case "hil": return "실행하기 전에 담당자 승인이 필요합니다.";
        case "compliant": return "기준을 지키고 있어 조치가 필요하지 않습니다.";
        case "abstain": return "근거가 부족해 자동으로 실행하지 않고 보류했습니다.";
        default: return "";
      }
    }

    // Summary of each trust-routing number, from the counts the screen shows.
    function govTrustSummaries(n) {
      const num = (v) => Number(v || 0).toLocaleString("ko-KR");
      if (!(Number(n.total) > 0)) {
        const none = "아직 수집된 판단 기록이 없어 비율을 계산하지 않았습니다.";
        return [none, none, none, none];
      }
      return [
        `자동 판단 ${num(n.total)}건 중 ${num(n.t0)}건을 AI 호출 없이 정해진 규칙만으로 처리했습니다.`,
        `규칙만으로 정하지 못해 정책과 리소스 관계까지 확인한 판단이 ${num(n.t1)}건입니다.`,
        Number(n.t2) > 0
          ? `규칙과 정책으로 정하지 못해 AI 추론까지 넘어간 판단이 ${num(n.t2)}건입니다.`
          : "규칙과 정책만으로 모두 처리되어 AI 추론까지 넘어간 판단이 없습니다.",
        Number(n.t2) > 0
          ? `AI 추론 결과는 독립 검증기를 통과해야 실행할 수 있습니다. 근거가 부족한 ${num(n.abstain)}건은 실행하지 않고 보류했습니다.`
          : `AI 추론이 없어 독립 검증기가 확인할 판단도 없었습니다. 근거가 부족한 ${num(n.abstain)}건은 실행하지 않고 보류했습니다.`,
      ];
    }

    // Risk grade in words first, with its code for reference.
    function govRiskKo(code) {
      const c = String(code || "").trim().toUpperCase();
      const word = { A4: "매우 높음", A3: "높음", A2: "주의", A1: "낮음", A0: "낮음" }[c];
      return word ? `${word} (${c})` : (c || "미측정");
    }

    // What changing the target means, or how the change reaches one resource.
    function govBlastSummaryKo(info) {
      const num = (v) => Number(v || 0).toLocaleString("ko-KR");
      const hop = Number(info.hop || 1);
      if (info.isTarget) {
        if (!(Number(info.total) > 0)) return "연결이 확인된 리소스가 없어 다른 리소스로 번질 영향이 확인되지 않았습니다.";
        const approval = info.needsApproval ? " 위험 등급이 높아 담당자 승인을 받아야 진행할 수 있습니다." : "";
        return `변경하면 연결된 리소스 ${num(info.total)}개가 영향을 받을 수 있습니다. 바로 연결된 ${num(info.direct)}개부터 확인하세요.${approval}`;
      }
      const reach = hop <= 1
        ? "변경 대상과 바로 연결되어 있어 가장 먼저 영향을 받을 수 있습니다."
        : `${info.parent || "다른 리소스"}에 연결되어 있어 변경 영향이 ${hop}단계를 거쳐 전달될 수 있습니다.`;
      return Number(info.children) > 0 ? `${reach} 이 리소스를 거쳐 ${num(info.children)}개가 더 영향을 받습니다.` : reach;
    }

    // What one resource of the system map is connected to.
    function govArchSummaryKo(info) {
      const links = Number(info.links || 0);
      if (!links) return "현재 화면 범위에서 다른 리소스와 직접 연결된 관계가 확인되지 않았습니다.";
      const names = (Array.isArray(info.names) ? info.names : []).filter(Boolean).slice(0, 2);
      return names.length
        ? `직접 연결된 리소스가 ${links}개 있습니다(${names.join(", ")}${links > names.length ? " 등" : ""}). 변경하기 전에 함께 확인하세요.`
        : `직접 연결된 리소스가 ${links}개 있습니다. 변경하기 전에 함께 확인하세요.`;
    }

    // A stored resource state in words, or "" when the source did not report one.
    function govStateKo(raw) {
      const s = String(raw || "").trim();
      const low = s.toLowerCase();
      if (!low || low === "unknown" || s === "관측됨") return "";
      return {
        running: "실행 중", succeeded: "배포 완료", healthy: "정상", available: "정상", active: "활성",
        stopped: "중지됨", deallocated: "중지됨 (할당 해제)", failed: "실패", unhealthy: "비정상",
        degraded: "성능 저하", unavailable: "사용 불가", updating: "변경 중", creating: "만드는 중", deleting: "삭제 중"
      }[low] || s;
    }

    // How long ago a value was read.
    function govAgoKo(seconds) {
      const s = Number(seconds);
      if (seconds == null || !Number.isFinite(s) || s < 0) return "";
      if (s < 60) return "방금";
      if (s < 3600) return `${Math.round(s / 60)}분 전`;
      if (s < 172800) return `${Math.round(s / 3600)}시간 전`;
      return `${Math.round(s / 86400)}일 전`;
    }

    // What one resource of the ontology is doing, how it is connected and what to look at first.
    function govOntoSummaryKo(info) {
      const out = [];
      if (Number(info.violated) > 0) out.push(`위반한 규칙이 ${Number(info.violated)}건 있습니다. 규칙 · 보안 탭에서 먼저 확인하세요.`);
      if (info.state) out.push(`마지막으로 확인한 상태는 '${info.state}'입니다.`);
      if (info.incoming != null && info.outgoing != null) {
        const total = Number(info.incoming) + Number(info.outgoing);
        out.push(total > 0
          ? `들어오는 연결 ${Number(info.incoming)}건, 나가는 연결 ${Number(info.outgoing)}건이 있습니다.`
          : "다른 리소스와 연결된 관계가 확인되지 않았습니다.");
      } else if (info.relation) {
        out.push(`${info.center || "중심 리소스"} 기준 관계: ${info.relation}.`);
      }
      if (info.stale && info.ago) out.push(`${info.ago}에 읽은 값이라 지금 상태와 다를 수 있습니다.`);
      return out.join(" ");
    }

    // What one concept of the ontology schema allows.
    function govConceptSummaryKo(info) {
      const total = Number(info.incoming || 0) + Number(info.outgoing || 0);
      return total > 0
        ? `'${info.name}' 개념의 정의입니다. 다른 개념에서 들어오는 관계 ${Number(info.incoming || 0)}가지, 다른 개념으로 나가는 관계 ${Number(info.outgoing || 0)}가지를 허용합니다.`
        : `'${info.name}' 개념의 정의입니다. 다른 개념과 허용된 관계가 아직 없습니다.`;
    }

    // What one allowed relation of the schema means, and whether real resources use it.
    function govTripleSummaryKo(info) {
      const real = info.count == null ? ""
        : Number(info.count) > 0 ? ` 실제로 확인된 연결은 ${Number(info.count).toLocaleString("ko-KR")}건입니다.` : " 실제로 확인된 연결은 아직 없습니다.";
      return `'${info.source}' 항목은 '${info.target}' 항목과 '${info.relation}' 관계로 연결할 수 있습니다.${real}`;
    }

    // Where the data of one lineage item comes from and where it goes.
    function govLineageSummaryKo(info) {
      const num = (v) => Number(v || 0).toLocaleString("ko-KR");
      const head = info.group ? `'${info.name}' 묶음에 항목 ${num(info.children)}개가 들어 있습니다.` : `'${info.name}' 리소스의 데이터 흐름입니다.`;
      const from = Number(info.from) > 0 ? `${num(info.from)}곳에서 데이터가 들어오고` : "데이터가 들어온 곳은 확인되지 않았고";
      const to = Number(info.to) > 0 ? `${num(info.to)}곳으로 이어집니다.` : "이어지는 곳도 확인되지 않았습니다.";
      const to2 = Number(info.from) > 0 && !(Number(info.to) > 0) ? "이어지는 곳은 확인되지 않았습니다." : to;
      return `${head} ${from} ${to2}`;
    }

    // What one action type does now. An action that Core did not report has no known state.
    function govActionState(action) {
      if (!action) return "unknown";
      if (action.mode === "enforce") return "on";
      if (!action.executable) return "unsupported";
      return action.ready ? "ready" : "watch";
    }

    // Which conditions for real changes one action type does not meet.
    function govActionMissing(action) {
      const out = [];
      if (!action.executable) out.push("executor");
      if (action.decided < action.min_shadow_samples) out.push("samples");
      if (!action.decided || action.accuracy < action.min_accuracy) out.push("accuracy");
      if (action.min_shadow_days && !(action.shadow_days >= action.min_shadow_days)) out.push("days");
      return out;
    }

    // What one proposed automation would do and whether it runs now.
    function govBlueprintSummary(info, en) {
      const out = [];
      if (info.state === "expired") {
        out.push(en ? "This proposal has expired and is turned off." : "제안 기한이 지나 꺼져 있습니다.");
      } else if (info.state === "accepted" || info.state === "materialized") {
        out.push(en ? "This proposal was approved." : "승인된 제안입니다.");
      } else {
        out.push(en ? "This proposal has not been approved yet." : "아직 승인되지 않은 제안입니다.");
      }
      if (info.shadowOnly) out.push(en ? "It only reads and reports. It does not change any resource." : "켜져도 조회와 보고만 하고 리소스를 바꾸지 않습니다.");
      return out.join(" ");
    }

    // What the console may do in one resource group.
    // Split an indexed rule document into its parts. The index stores them one per line:
    // requirement text, action id, action description, signal id, property ids.
    function govDocParts(raw) {
      const out = { rule: "", action: "", actionText: "", signals: [] };
      const isId = (l) => /^[a-z0-9_-]+(\.[A-Za-z0-9_-]+)+$/.test(l);
      String(raw || "").split("\n").map((l) => l.trim()).filter(Boolean).forEach((line) => {
        if (isId(line)) {
          if (!out.action && !out.signals.length && /^(remediate|ops|governance)\./.test(line)) out.action = line;
          else out.signals.push(line);
        } else if (out.action) {
          out.actionText = out.actionText ? `${out.actionText} ${line}` : line;
        } else {
          out.rule = out.rule ? `${out.rule} ${line}` : line;
        }
      });
      return out;
    }

    function govDocSummaryKo(info) {
      const i = info || {};
      if (i.user) {
        const out = [`운영자가 등록한 문서이며 현재 버전은 v${i.version || 1}입니다.`];
        out.push(i.active === false
          ? "비활성 상태라 검색과 답변에 쓰이지 않습니다."
          : "활성 상태라 검색과 답변의 근거로 쓰입니다.");
        return out;
      }
      const out = [`'${i.resource || "Azure 리소스"}' 리소스에 적용하는 운영 규칙 문서입니다.`];
      if (i.action) out.push(`규칙에 어긋나면 '${String(i.action).replace(/ 조치$/, "")}' 조치를 검토합니다.`);
      return out;
    }

    function govWfStepSummary(step, en) {
      const s = step || {};
      const kind = String(s.kind || "gate").toLowerCase();
      if (kind === "trigger") {
        if (s.triggerKind === "schedule") return en ? "This workflow starts on a set schedule." : "이 워크플로는 정해진 주기에 시작합니다.";
        if (s.triggerKind === "metric") return en ? "This workflow starts when a metric meets the condition below." : "이 워크플로는 지표가 아래 조건에 맞으면 시작합니다.";
        return en ? "This workflow starts when the signal below arrives." : "이 워크플로는 아래 신호가 들어오면 시작합니다.";
      }
      if (kind === "approval") {
        const n = Math.max(1, Number(s.quorum || 1));
        const mins = Math.max(1, Math.round(Number(s.timeoutSeconds || 900) / 60));
        return en
          ? `${n} approval${n === 1 ? "" : "s"} from the ${s.role || "owner"} role ${n === 1 ? "is" : "are"} needed within ${mins} minutes to continue. The requester cannot approve their own request.`
          : `${s.role || "소유자"} ${n}명이 ${mins}분 안에 승인해야 다음 단계로 넘어갑니다. 요청한 사람은 직접 승인할 수 없습니다.`;
      }
      if (kind === "action") {
        const name = s.action || "";
        return en
          ? `This step ${name ? `runs '${name}'` : "runs the action"}. The workflow is observe-only, so no resource is changed now.`
          : `${name ? `'${name}' 조치를` : "조치를"} 실행하는 단계입니다. 지금은 관찰 전용이라 실제 리소스를 바꾸지 않습니다.`;
      }
      const text = {
        gate: ["정책과 영향 범위를 확인하는 단계입니다. 통과하지 못하면 다음 단계로 넘어가지 않습니다.", "This step checks policy and impact. The workflow does not continue if the check fails."],
        verify: ["실행한 뒤 결과를 따로 측정해 효과를 확인하는 단계입니다.", "This step measures the result separately after the action to confirm its effect."],
        audit: ["실행 결과를 운영 이력에 남기는 단계입니다.", "This step records the result in the operational history."],
        parallel: ["여러 영역을 동시에 검토하는 단계입니다.", "This step reviews several areas at the same time."],
        wait: ["필요한 근거나 조건이 갖춰질 때까지 기다리는 단계입니다.", "This step waits until the required evidence or condition is ready."],
        decision: ["검토 결과에 따라 다음 방향을 정하는 단계입니다.", "This step chooses the next direction from the review result."]
      }[kind];
      return text ? text[en ? 1 : 0] : (en ? "This is a workflow step." : "워크플로의 한 단계입니다.");
    }

    function govScopeSummaryKo(info) {
      const count = Number(info.count || 0).toLocaleString("ko-KR");
      return info.canAct
        ? `리소스 ${count}개를 관측합니다. 승인을 받은 조치만 이 그룹을 바꿀 수 있습니다.`
        : `리소스 ${count}개를 관측만 합니다. 변경은 허용되지 않아 자동 조치가 실행되지 않습니다.`;
    }

    // The limits that Core puts on a scheduled Python task (fdai-agents/src/python_task.rs), so a
    // mistake is named next to its field instead of after a request.
    function govIsPythonId(value) { return /^[a-z][a-z0-9_.-]{0,79}$/.test(value); }
    function govIsPythonVersion(value) { return /^[A-Za-z0-9_.-]{1,64}$/.test(value); }
    function govIsPythonFile(value) {
      return value.length <= 200 && /^[A-Za-z0-9_./-]+\.py$/.test(value) && value.split("/").every((part) => /^[^.-]/.test(part));
    }
    function govIsScheduleName(value) { return /^[a-z0-9-]{3,80}$/.test(value); }
    function govIsMachineId(value) { return /\/providers\/microsoft\.compute\/virtualmachines\/[^/]+$/i.test(value); }
    /** Five fields of numbers, lists, ranges and steps. A step needs `*` or a range before it. */
    function govIsCron(value) {
      const limits = [[0, 59], [0, 23], [1, 31], [1, 12], [0, 7]];
      const fields = value.trim().split(/\s+/);
      return fields.length === limits.length && fields.every((field, i) => field.split(",").every((part) => {
        const m = part.match(/^(?:\*|(\d{1,2})(?:-(\d{1,2}))?)(?:\/(\d{1,2}))?$/);
        if (!m) return false;
        const [, first, last, step] = m;
        if (step !== undefined && (Number(step) < 1 || Number(step) > 59 || (first !== undefined && last === undefined))) return false;
        const from = first === undefined ? limits[i][0] : Number(first);
        const to = last === undefined ? from : Number(last);
        return from >= limits[i][0] && to <= limits[i][1] && from <= to;
      }));
    }
    /**
     * When a schedule last asked for a run, as UTC text, or "". Core stores the due minute there, and
     * the moment of saving while no run was asked for. Only a due minute has no seconds.
     */
    function govLastRequest(value) {
      const time = new Date(value || NaN);
      if (Number.isNaN(time.getTime()) || !/:00(?:\.0+)?(?:Z|[+-]\d\d(?::?\d\d)?)$/.test(value)) return "";
      return `${time.toISOString().slice(0, 16).replace("T", " ")} UTC`;
    }

    /**
     * How many rules of the catalog FDAI evaluates and how many have a result, from the counts that
     * the server computed, or "" when it sent none.
     */
    function govRuleCoverageText(summary, isEn) {
      const counts = ["total", "evaluated_count", "no_evaluator_count", "input_not_collected_count"].map((key) => summary?.[key]);
      if (counts.some((value) => typeof value !== "number")) return "";
      const [total, evaluated, reference, missing] = counts.map((value) => value.toLocaleString("ko-KR"));
      const parts = isEn
        ? [`FDAI evaluates ${evaluated} of ${total} rules.`, `${reference} are for reference only and are not evaluated.`]
        : [`규칙 ${total}건 중 FDAI가 평가하는 규칙은 ${evaluated}건입니다.`, `${reference}건은 참고용이라 평가하지 않습니다.`];
      if (typeof summary.with_result_count === "number") {
        const known = summary.with_result_count.toLocaleString("ko-KR");
        parts.splice(1, 0, isEn
          ? `${known} of them have a recent result.`
          : `그중 최근 결과가 있는 규칙은 ${known}건입니다.`);
      }
      const off = counts[0] - counts[1] - counts[2] - counts[3];
      if (off > 0) {
        const count = off.toLocaleString("ko-KR");
        parts.push(isEn ? `${count} are turned off.` : `${count}건은 꺼져 있습니다.`);
      }
      if (counts[3] > 0) {
        parts.push(isEn
          ? `${missing} cannot be judged because their input is not collected.`
          : `${missing}건은 필요한 값을 수집하지 않아 판정하지 못합니다.`);
      }
      const outside = govOutsideCatalogText(summary.detected_outside_catalog_count, isEn);
      if (outside) parts.push(outside);
      return parts.join(" ");
    }

    /**
     * The activation filter a rules link asks for. A link that names nothing opens the rules that
     * found a violation; one that names a rule or another filter must not hide its target.
     */
    function govRuleActFromUrl(params) {
      if (params.act) return params.act;
      const named = ["q", "cat", "sev", "src", "mode", "shield_family", "item"].some((key) => params[key]);
      const framework = params.framework || "";
      return named || (framework && framework !== "rules-all") ? "all" : "detected";
    }

    /** Whether a CVE link asks only for the CVEs found in this environment, by the same rule. */
    function govCveDetectedFromUrl(params) {
      if (params.sec_rt) return params.sec_rt === "1" || params.sec_rt === "true";
      return !["sec_q", "sec_sev", "sec_exp", "sec_pri", "sec_page", "item"].some((key) => params[key]);
    }

    /** Why a list of detected rules is empty: nothing was found, or nothing has a result yet. */
    function govNoDetectedText(resultCount, isEn) {
      if (typeof resultCount !== "number") return isEn ? "Not measured." : "미측정 상태입니다.";
      if (!resultCount) return isEn ? "No rule has an evaluation result yet." : "아직 평가 결과가 있는 규칙이 없습니다.";
      const count = resultCount.toLocaleString("ko-KR");
      return isEn
        ? `No violation was found by the ${count} rules that have a result.`
        : `평가 결과가 있는 규칙 ${count}건에서 위반이 탐지되지 않았습니다.`;
    }

    /** Findings of rules the list does not hold, so its count does not read as every finding. */
    function govOutsideCatalogText(count, isEn) {
      if (!(count > 0)) return "";
      const shown = count.toLocaleString("ko-KR");
      return isEn
        ? `Azure Policy and Defender also report findings for ${shown} rules that are not in this list.`
        : `이 목록에 없는 Azure Policy · Defender 규칙 ${shown}건에서도 탐지 결과가 있습니다.`;
    }

    /** What a rule does in practice. `modeKo` is the mode that is set for it. */
    function govRuleModeKo(rule, modeKo) {
      if (rule.inputNotCollected) return "판정하지 못함";
      return rule.detectOnly && rule.enabled ? "탐지만 함" : modeKo;
    }
