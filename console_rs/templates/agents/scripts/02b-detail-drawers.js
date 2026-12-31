// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* =======================================================================
       DETAIL DRAWERS: agent, one piece of work, one Azure check. All use the shared FdaiParts drawer.
       ======================================================================= */
    const panelOn = (panelId) => !window.fdaiIsPanelDisabled?.(panelId);
    const drawerKit = () => (window.FdaiParts && window.FdaiParts.drawer ? window.FdaiParts.drawer : null);

    // <agent-work-view>
    const WORK_STATE_TEXT = {
      abstain: ["보류 (자동 조치 안 함)", "Held back (no automatic action)"],
      hil: ["담당자 승인 필요", "Needs a person's approval"],
      requested: ["담당자 승인 요청됨", "Approval requested"],
      awaiting_approval: ["담당자 승인 대기", "Waiting for approval"],
      recommended: ["권장 조치", "Recommended action"],
      allow: ["조치 가능", "Action allowed"],
      auto: ["자동 처리 가능", "Can run automatically"],
      deny: ["정책에서 막음", "Blocked by policy"],
      approved: ["승인됨", "Approved"],
      rejected: ["반려됨", "Rejected"],
      timeout: ["승인 기한 지남", "Approval expired"],
      compliant: ["규칙에 맞음", "Meets the rule"],
      planned: ["계획됨 (실행 전)", "Planned (not run)"],
      prepared: ["되돌릴 준비됨", "Rollback ready"],
      superseded: ["새 계획으로 바뀜", "Replaced by a newer plan"],
      succeeded: ["성공", "Succeeded"],
      failed: ["실패", "Failed"],
      draft_needs_author: ["담당자가 내용을 채워야 함", "Needs a person to complete it"],
      open: ["해결되지 않음", "Open"],
      closed: ["종료", "Closed"],
      resolved: ["해결됨", "Resolved"],
      healthy: ["정상", "Healthy"],
      partial: ["일부만 확인", "Partly checked"],
      unavailable: ["확인하지 못함", "Not reachable"],
      degraded: ["일부 문제 있음", "Partly degraded"],
      active: ["작동 중", "Running"],
      running: ["작동 중", "Running"],
      stopped: ["멈춤", "Stopped"],
      unknown: ["확인 전", "Not checked yet"]
    };
    function workStateText(...raws) {
      for (const raw of raws) {
        const hit = WORK_STATE_TEXT[String(raw || "").trim().toLowerCase()];
        if (hit) return T(hit[0], hit[1]);
      }
      return "";
    }
    function modeText(raw) {
      const s = String(raw || "").trim().toLowerCase();
      if (s === "shadow" || s === "advisory") return T("관찰만 함 (자산 변경 없음)", "Watch only (no resource changed)");
      if (s === "enforce") return T("실제로 적용", "Applied for real");
      if (s === "dry_run" || s === "dry-run") return T("미리 시험만 함", "Trial run only");
      return "";
    }
    const SEVERITY_TEXT = {
      critical: ["긴급", "Critical", "critical"], high: ["높음", "High", "sre"],
      medium: ["보통", "Medium", "neutral"], low: ["낮음", "Low", "neutral"], info: ["정보", "Info", "neutral"]
    };
    function severityView(raw) {
      const hit = SEVERITY_TEXT[String(raw || "").trim().toLowerCase()];
      return hit ? { text: T(hit[0], hit[1]), tone: hit[2] } : null;
    }
    function durationText(ms) {
      if (ms == null || ms === "") return "";
      const n = Number(ms);
      if (!Number.isFinite(n) || n < 0) return "";
      if (n < 1000) return T(`${(n / 1000).toFixed(2)}초`, `${(n / 1000).toFixed(2)} s`);
      if (n < 60000) return T(`${(n / 1000).toFixed(1)}초`, `${(n / 1000).toFixed(1)} s`);
      const m = Math.floor(n / 60000);
      const s = Math.round((n % 60000) / 1000);
      return T(`${m}분${s ? ` ${s}초` : ""}`, `${m} min${s ? ` ${s} s` : ""}`);
    }
    const agentRoleText = (a) => (a ? textOr(a.shortRole, a.name) : "");
    const agentTitle = (name) => {
      const a = AGENT_MAP[name];
      return a ? `${a.name} · ${agentRoleText(a)}` : String(name || "");
    };
    const whenText = (value) => {
      const ms = typeof value === "number" ? value : parseEventEpochMs(value);
      return ms != null ? textOr(H.timestamp(ms), "") || H.timestamp(ms) : "";
    };
    function ageText(value) {
      const rel = formatRelativeAgeKo(value);
      return rel ? textOr(rel, "") : "";
    }

    /** Counts that a regular check wrote into its own sentence. */
    function campaignFacts(raw) {
      const s = String(raw || "");
      const num = (rx) => { const m = s.match(rx); return m ? Number(m[1].replace(/,/g, "")) : null; };
      const facts = [];
      const answered = s.match(/대상\s*([\d,]+)\s*\/\s*([\d,]+)건/);
      if (answered) facts.push([T("응답한 대상", "Targets that answered"), `${answered[1]} / ${answered[2]}`]);
      const checked = num(/리소스\s*([\d,]+)건/);
      if (checked != null) facts.push([T("확인한 자산", "Resources checked"), countText(checked)]);
      const found = num(/탐지\s*([\d,]+)건/);
      if (found != null) facts.push([T("찾은 문제", "Problems found"), countText(found)]);
      const seen = num(/관측\s*([\d,]+)건/);
      if (seen != null && checked == null) facts.push([T("확인한 자산", "Resources checked"), countText(seen)]);
      const total = num(/누적\s*([\d,]+)건/);
      if (total != null) facts.push([T("저장된 자산", "Resources on file"), countText(total)]);
      const only = !facts.length && num(/\(([\d,]+)건\)/);
      if (only) facts.push([T("모은 기록", "Records collected"), countText(only)]);
      return facts;
    }

    /** Everything the lists and the drawer say about one record. Never repeats an internal code. */
    function describeWork(r) {
      const fields = Object.fromEntries((Array.isArray(r.entry_fields) ? r.entry_fields : []).filter((f) => Array.isArray(f) && f.length > 1));
      const pick = (key) => (r[key] != null && r[key] !== "" ? r[key] : fields[key]);
      const kind = String(r.action_kind || r.topic || r.event_type || "").toLowerCase();
      const campaign = /^observation_campaign[.:]/.test(kind);
      const scan = kind === "inventory.observer.sync" || kind.startsWith("azure.resource_graph.poll");
      const target = campaign || scan
        ? { name: "", type: "", typeText: "", group: "" }
        : resourceFromRef(pick("target_resource_ref") || fields.resource_ref || r.target, pick("target_resource_name") || fields.resource_name);
      const rule = ruleNameText(pick("rule_id"));
      const reason = reasonText(pick("reason"));
      const sev = severityView(pick("severity"));
      const state = workStateText(pick("state"), fields.gate_route, r.decision, r.outcome, campaign || kind.startsWith("ontology.finding") ? r.stage : "");
      const action = r.remediation_action || fields.action_type || "";
      const actionTitle = action ? textOr((ACTION_TYPE_KO[String(action).toLowerCase()] || [H.remediationAction(action)])[0], "") : "";
      const cleanAction = actionTitle && !/^[a-z0-9_.-]+$/.test(actionTitle) ? actionTitle : "";
      const about = String(r.canonical_agent || r.agent || "");
      let title = workTitleText(kind);
      const summary = [];

      const stopped = String(fields.title || "").match(/^Agent (\w+) is (\w+)$/);
      if (stopped && AGENT_MAP[stopped[1]]) {
        const st = workStateText(stopped[2]);
        title = T(`${stopped[1]} 상태 알림`, `${stopped[1]} status notice`);
        summary.push(T(`${agentTitle(stopped[1])} 에이전트의 상태가 '${st || "확인 필요"}'(으)로 바뀌어 담당자에게 알렸습니다.`, `Told a person that the agent ${stopped[1]} changed to "${st || "needs a look"}".`));
      } else if (kind.endsWith("agent-health")) {
        const who = String(fields.agent || fields.agent_name || String(r.correlation_id || "").replace(/^agent:/, "")).trim();
        const from = workStateText(fields.previous_state);
        if (AGENT_MAP[who] && state) {
          title = T(`${who} 상태 변경`, `${who} state change`);
          summary.push(from
            ? T(`${agentTitle(who)} 에이전트의 상태가 '${from}'에서 '${state}'(으)로 바뀌었습니다.`, `The agent ${who} went from "${from}" to "${state}".`)
            : T(`${agentTitle(who)} 에이전트의 상태가 '${state}'(으)로 기록되었습니다.`, `The agent ${who} is recorded as "${state}".`));
        } else {
          summary.push(workSentenceText(kind));
        }
      } else if (target.name && rule && /finding|t0_evaluate|t0_match/.test(kind)) {
        summary.push(T(`${target.name}에서 '${rule}' 규칙에 맞지 않는 설정을 찾았습니다.`, `${target.name} does not meet "${rule}".`));
      } else {
        summary.push(workSentenceText(kind));
      }
      if (campaign && String(r.stage).toLowerCase() === "partial") summary.push(T("일부 대상은 확인하지 못했습니다.", "Some targets could not be checked."));

      const facts = [
        [T("규칙", "Rule"), rule],
        [T("심각도", "Severity"), sev ? sev.text : ""],
        [T("결과", "Result"), state],
        [T("이유", "Reason"), reason],
        [T("제안한 조치", "Suggested action"), cleanAction],
        ...(campaign || scan ? campaignFacts(r.summary) : []),
        [T("실행 방식", "How it ran"), modeText(pick("mode"))],
        [T("걸린 시간", "Time taken"), r.duration_ms ? durationText(r.duration_ms) : ""]
      ].filter(([, v]) => v);
      const conf = Number(pick("confidence"));
      if (Number.isFinite(conf) && conf > 0 && conf <= 1) facts.push([T("확신도", "Confidence"), `${Math.round(conf * 100)}%`]);

      const waits = /^hil\.request|awaiting_approval/.test(kind) || state === workStateText("awaiting_approval");
      const watchOnly = String(pick("mode") || "").toLowerCase() !== "enforce";
      let todo;
      if (waits) {
        todo = T("담당자가 승인해야 다음으로 넘어갑니다.", "A person has to approve before it goes on.") + (watchOnly ? T(" 지금은 관찰만 하는 설정이라 승인해도 자산은 바뀌지 않습니다.", " FDAI is set to watch only, so approving does not change the resource.") : "");
      } else if (/finding|control_loop\.t0_evaluate/.test(kind) && rule) {
        todo = T("대상 자산의 설정이 규칙에 맞는지 확인하세요. FDAI가 자동으로 바꾸지는 않습니다.", "Check whether the resource meets the rule. FDAI does not change it by itself.");
      } else if (campaign && String(r.stage).toLowerCase() !== "healthy" && r.stage) {
        todo = T("다음 정기 점검에서도 같은 결과면 해당 구독의 읽기 권한을 확인하세요.", "If the next regular check says the same, check the read permission on the subscription.");
      } else if (stopped) {
        todo = T("에이전트 현황에서 지금도 멈춰 있는지 확인하세요.", "Check on the agent screen whether it is still stopped.");
      } else if (/draft_needs_author/.test(String(pick("state")))) {
        todo = T("규칙 초안에 빠진 내용을 담당자가 채워야 합니다.", "A person has to fill in what the rule draft is missing.");
      }
      const check = waits || (/^(critical|high)$/i.test(String(pick("severity") || "")) && Boolean(todo));
      return { kind, title, check, summary: summary.filter(Boolean), target, rule, reason, severity: sev, state, facts, todo, agent: about, waits };
    }
    // </agent-work-view>

    // <agent-step-lookup>
    /** Approval that a later record of the same work already answered no longer waits. */
    function openChecks(steps) {
      const answered = steps.reduce((at, s, i) => (/hil.*(approv|reject|deni|timeout|expir|decision|resolved|cancel)/.test(s.view.kind) && !/request/.test(s.view.kind) ? i : at), -1);
      return steps.filter((s, i) => s.view.check && !(s.view.waits && i < answered));
    }

    /** The step an address names: by event id, by `seq-N`, or by the plain number. */
    function findStepByToken(steps, token) {
      const tok = String(token || "").toLowerCase();
      if (!tok) return null;
      return steps.find((s) => String(s.id).toLowerCase() === tok || String(s.eventId || "").toLowerCase() === tok)
        || steps.find((s) => s.seq != null && (tok === `seq-${s.seq}` || tok === String(s.seq))) || null;
    }
    // </agent-step-lookup>

    /** A record of the audit log has a hash; only those exist on the audit screen. */
    const isAuditRecord = (r) => Boolean(r && r.entry_hash);

    function stepItemId(trajId, raw) {
      const key = raw.event_id && isAuditRecord(raw) ? String(raw.event_id) : `seq-${raw.seq || 0}`;
      return `${trajId}::${key}`;
    }

    function rawRecordNode(raw) {
      const json = JSON.stringify(raw, null, 2);
      const mod = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      const block = mod && typeof mod.createBlock === "function"
        ? mod.createBlock(json, "json", { title: T("원본 기록", "Raw record"), maxHeight: "260px", compact: true, copyable: true })
        : createAgentCodeBlock(json, "json", T("원본 기록", "Raw record"));
      const details = createEl("details", { className: "drawer-tech-details" },
        createEl("summary", { text: T("원본 기록 펼치기", "Show the raw record") }));
      if (raw.entry_hash) {
        details.appendChild(createEl("div", { className: "ag-dr-hash" },
          createEl("code", { text: `${String(raw.entry_hash).slice(0, 16)}…`, attrs: { title: String(raw.entry_hash) } }),
          createEl("button", {
            type: "button", className: "cs-btn cs-btn-sm", id: "actCopyHashBtn", attrs: { "data-action-surface": "copy" },
            text: T("기록 해시 복사", "Copy record hash"),
            onClick: (ev) => copyText(raw.entry_hash, "기록 해시", ev.currentTarget)
          })));
      }
      details.appendChild(block);
      return details;
    }

    const flowClock = (raw) => {
      const ms = parseEventEpochMs(raw);
      return ms != null ? H.localClock(ms) : "";
    };

    /** The steps around the chosen one. Large checks are lists, not a sequence, so they get no flow. */
    function workFlow(traj, raw) {
      const steps = traj && Array.isArray(traj.steps) ? traj.steps.filter((s) => s.raw) : [];
      if (steps.length < 2 || traj.isBatch) return [];
      const at = Math.max(0, steps.findIndex((s) => s.raw === raw));
      const from = Math.max(0, Math.min(at - 3, steps.length - 7));
      return steps.slice(from, from + 7).map((s) => ({
        title: describeWork(s.raw).title,
        text: agentTitle(s.agent),
        time: flowClock(s.raw),
        current: s.raw === raw
      }));
    }

    // <agent-chat-context>
    /** What the chat is told about a record. Only an audit record has a number that names one record. */
    function workChatContext(raw, view, trajId) {
      const ctx = {
        entity_kind: "agent",
        entity_id: String(raw.correlation_id || trajId || ""),
        event_type: String(raw.action_kind || raw.topic || ""),
        actor: String(view.agent || raw.actor || ""),
        observed_at: String(raw.created_at || "")
      };
      if (isAuditRecord(raw) && Number(raw.seq) > 0) ctx.audit_seq = Number(raw.seq);
      return ctx;
    }
    // </agent-chat-context>

    const REOPEN = { fn: null };

    /** Drawer of one recorded piece of work. `raw` is the record as the server sent it. */
    function openWorkDrawer(raw, traj, trigger) {
      const kit = drawerKit();
      if (!kit || !raw) return false;
      const v = describeWork(raw);
      const trajId = (traj && traj.id) || String(raw.correlation_id || `audit-seq-${raw.seq || 0}`);
      const corr = String(raw.correlation_id || "");
      const at = parseEventEpochMs(raw);
      const agent = AGENT_MAP[v.agent];
      const conv = (Array.isArray(raw.conversation) ? raw.conversation : []).filter((c) => c && c.text);
      const pairs = (rows) => (Array.isArray(rows) ? rows : []).filter((p) => Array.isArray(p) && p[1] != null && String(p[1]).trim() !== "");
      const links = [];
      if (v.waits && panelOn("hil-queue")) links.push({ label: T("승인 화면 열기", "Open approvals"), href: Sel.buildUrl("hil-queue", trajId) });
      if (corr && panelOn("trace")) links.push({ label: T("처리 흐름 보기", "Show the whole flow"), href: Sel.buildUrl("trace", (traj && traj.baseCorrelationId) || corr) });
      if (isAuditRecord(raw) && raw.seq != null && panelOn("audit")) links.push({ label: T("운영 이력에서 보기", "Show in the audit log"), href: Sel.buildUrl("audit", String(raw.seq)) });
      const targetName = v.target.name;
      const shown = {
        id: stepItemId(trajId, raw),
        title: v.title,
        badge: v.severity || (v.state ? { text: v.state, tone: "neutral" } : null),
        meta: [agent ? agent.name : v.agent, at != null ? whenText(at) : ""].filter(Boolean).join(" · "),
        summary: v.summary,
        targets: targetName ? [{ name: targetName, ref: v.target.ref, type: v.target.type, sub: [v.target.typeText, v.target.group].filter(Boolean).join(" · ") }] : [],
        facts: [
          ...v.facts,
          [T("기록 시각", "Recorded"), at != null ? [whenText(at), ageText(at)].filter(Boolean).join(" · ") : "", T("시각이 없는 기록입니다", "this record has no time")]
        ],
        sections: [
          { title: T("받은 내용", "Received"), facts: pairs(raw.inputs) },
          { title: T("만든 결과", "Produced"), facts: pairs(raw.outputs) },
          { title: T("에이전트 대화", "Messages between agents"), list: conv.map((c) => ({ name: textOr(String(c.text), String(c.text)), sub: `${c.from || ""} → ${c.to || ""}` })) },
          agent ? {
            title: T("맡은 에이전트", "Agent"),
            list: [{ name: agentTitle(agent.name), icon: `/agent-icons/${agent.id}.svg`, sub: agentDoes(agent), onOpen: (node) => openSafeAgentDrawer(agent, { triggerEl: node }) }]
          } : null,
          { title: T("원본 기록", "Raw record"), node: rawRecordNode(raw) }
        ].filter((s) => s && (s.node || (s.facts && s.facts.length) || (s.list && s.list.length))),
        flow: workFlow(traj, raw),
        next: { text: v.todo || T("할 일은 없습니다.", "Nothing to do."), links },
        refs: [
          [T("대상 전체 이름", "Full resource name"), v.target.fullName && v.target.fullName !== targetName ? v.target.fullName : ""],
          [T("작업 묶음", "Work group"), corr],
          [T("기록 번호", "Record number"), isAuditRecord(raw) && raw.seq != null ? String(raw.seq) : ""],
          [T("이벤트", "Event"), raw.event_id || ""],
          [T("기록 종류", "Record kind"), raw.action_kind || raw.topic || ""],
          [T("규칙 코드", "Rule id"), raw.rule_id || ""],
          [T("이유 원문", "Reason as recorded"), raw.reason || ""],
          [T("기록 해시", "Record hash"), raw.entry_hash || ""]
        ].filter(([, val]) => val),
        context: workChatContext(raw, v, trajId),
        ask: T(
          `${agentTitle(v.agent)} 에이전트의 '${v.title}'${targetName ? `(${targetName})` : ""} 기록에서 왜 이런 결과가 나왔는지와 다음에 확인할 일을 알려 줘.`,
          `Explain the "${v.title}" record of the agent ${v.agent}${targetName ? ` (${targetName})` : ""}: why it ended this way and what to check next.`
        )
      };
      REOPEN.fn = () => openWorkDrawer(raw, traj, null);
      return kit.open(shown, trigger);
    }

    /** Drawer of one Azure check of the observer. */
    function openScanDrawer(cycle, trigger) {
      const kit = drawerKit();
      const c = normalizeObserverCycle(cycle);
      if (!kit || !c) return false;
      const quick = c.lane !== "arg-deep";
      const kind = quick ? T("빠른 확인", "Quick check") : T("전체 확인", "Full check");
      const changed = (Number(c.inserted_count) || 0) + (Number(c.updated_count) || 0) + (Number(c.deleted_count) || 0);
      const known = [c.inserted_count, c.updated_count, c.deleted_count].some((n) => n != null);
      const ok = !/fail|error|partial/i.test(String(c.status || ""));
      const n = (v) => (v == null || !Number.isFinite(Number(v)) ? "" : countText(v));
      const huginn = AGENT_MAP.Huginn;
      REOPEN.fn = () => openScanDrawer(cycle, null);
      return kit.open({
        id: "",
        title: T("Azure 자산 확인", "Azure resource check"),
        badge: ok ? { text: changed > 0 ? T("바뀐 것 있음", "Changes found") : T("바뀐 것 없음", "No changes"), tone: "neutral" } : { text: T("일부만 확인", "Partly checked"), tone: "sre" },
        meta: [kind, c.completed_epoch_ms ? whenText(Number(c.completed_epoch_ms)) : ""].filter(Boolean).join(" · "),
        summary: [
          quick ? T("Azure 자산이 바뀌었는지 짧은 간격으로 확인했습니다.", "Checked at a short interval whether Azure resources changed.") : T("Azure 자산 목록 전체를 다시 읽어 저장된 목록과 맞췄습니다.", "Read the whole Azure resource list again and matched it with the saved list."),
          known ? (changed > 0 ? T(`지난 확인 뒤 ${countText(changed)}이 달라졌습니다.`, `${countText(changed)} differ from the last check.`) : T("지난 확인과 달라진 것이 없습니다.", "Nothing changed since the last check.")) : ""
        ],
        facts: [
          [T("확인한 구독", "Subscriptions checked"), n(c.subscriptions_observed)],
          [T("확인한 자산", "Resources checked"), n(c.observed_resources_count)],
          [T("새로 생김", "New"), n(c.inserted_count)],
          [T("바뀜", "Changed"), n(c.updated_count)],
          [T("삭제됨", "Deleted"), n(c.deleted_count)],
          [T("걸린 시간", "Time taken"), c.duration_ms ? durationText(c.duration_ms) : ""],
          [T("확인한 리소스 그룹", "Resource groups checked"), n(c.observed_resource_groups_count)],
          [T("저장된 자산", "Resources on file"), n(c.db_azure_resources_total)]
        ],
        sections: huginn ? [{ title: T("맡은 에이전트", "Agent"), list: [{ name: agentTitle("Huginn"), icon: "/agent-icons/huginn.svg", sub: agentDoes(huginn), onOpen: (node) => openSafeAgentDrawer(huginn, { triggerEl: node }) }] }] : [],
        next: ok ? null : { text: T("다음 확인에서도 같으면 구독의 읽기 권한을 확인하세요.", "If the next check says the same, check the read permission on the subscriptions.") },
        refs: [[T("확인 번호", "Check number"), c.seq != null ? String(c.seq) : ""]].filter(([, val]) => val),
        context: { entity_kind: "observer_source", entity_id: "", event_type: String(c.lane || ""), actor: "Huginn", observed_at: c.completed_epoch_ms ? new Date(Number(c.completed_epoch_ms)).toISOString() : "" },
        ask: T("방금 Azure 자산 확인에서 무엇이 바뀌었는지 알려 줘.", "Tell me what changed in the latest Azure resource check.")
      }, trigger);
    }

    // <agent-top-work>
    /** Work an agent did most, with the same plain name counted once. */
    function mergeTopWork(rows) {
      const byTitle = new Map();
      (Array.isArray(rows) ? rows : []).forEach((row) => {
        const n = Number(row && row.count);
        if (!row || !row.action_kind || !Number.isFinite(n) || n <= 0) return;
        const title = workTitleText(row.action_kind);
        byTitle.set(title, (byTitle.get(title) || 0) + n);
      });
      return [...byTitle.entries()].sort((a, b) => b[1] - a[1]);
    }
    // </agent-top-work>

    function agentStatusView(a) {
      const map = {
        working: [T("작업 중", "Working"), "live"],
        watching: [T("대기하며 관찰", "Watching"), "neutral"],
        idle: [T("쉬는 중", "Idle"), "neutral"],
        stopped: [T("멈춤", "Stopped"), "critical"]
      };
      const hit = map[a.status];
      return hit ? { text: hit[0], tone: hit[1] } : { text: T("확인 전", "Not checked yet"), tone: "neutral" };
    }

    function agentModeText(a) {
      const modes = [...new Set((a.liveModes || []).map((m) => String(m).toLowerCase()))].filter(Boolean);
      if (!modes.length) return "";
      if (modes.includes("enforce")) return modes.length > 1 ? T("관찰, 일부는 실제로 적용", "Watching, some applied for real") : modeText("enforce");
      return modeText(modes[0]);
    }

    function stewardText(a) {
      if (!a.stewardMeasured) return "";
      const open = a.isPlaceholderSteward || !a.primary || String(a.primary).startsWith("미지정") || a.primary === "미측정";
      if (a.name === "Loki" || a.isAutonomousOnly) return T("따로 두지 않음", "None needed");
      if (open && !a.backup) return T("정해지지 않음", "Not assigned");
      return `${open ? T("정해지지 않음", "Not assigned") : a.primary} · ${T("대신할 사람", "Backup")} ${a.backup || T("정해지지 않음", "Not assigned")}`;
    }

    function peerItem(name, note) {
      const peer = AGENT_MAP[name];
      if (!peer) return null;
      const st = agentStatusView(peer);
      return {
        name: agentTitle(name), icon: `/agent-icons/${peer.id}.svg`, sub: note, badge: st,
        onOpen: (node) => selectAgentAndOpen(peer, node)
      };
    }

    /** Moves the selection of the visible screen to the agent and opens its drawer. */
    function selectAgentAndOpen(a, trigger) {
      if (activePanelId() === "pantheon") {
        orgState.selected = a.name;
        orgState.userPicked = true;
        highlightOrgNode(a.name);
      } else if (activePanelId() === "agents") {
        agState.selected = a.name;
        agState.userPicked = true;
        renderAgentsPanel();
      }
      // The lists were drawn again, so focus has to return to the new copy of the clicked item.
      let back = trigger;
      if (trigger instanceof Element && !trigger.isConnected) {
        const name = CSS.escape(a.name);
        back = [...document.querySelectorAll(`[data-ag-pick="${name}"], [data-ag-row="${name}"], [data-ag-card="${name}"], [data-org-owner="${name}"]`)]
          .find((el) => el.getClientRects().length) || trigger;
      }
      openSafeAgentDrawer(a, { triggerEl: back });
    }

    function recentWorkItems(items) {
      const groups = [];
      items.forEach((r) => {
        const v = describeWork(r);
        const key = `${v.title}|${v.target.name}|${v.rule}`;
        const same = groups.find((g) => g.key === key);
        if (same) { same.n += 1; return; }
        groups.push({ key, r, v, n: 1 });
      });
      return groups.slice(0, 8).map(({ r, v, n }) => ({
        name: v.target.name ? `${v.title} · ${v.target.name}` : v.title,
        sub: [ageText(r.created_at_ms || r.created_at), v.rule, n > 1 ? T(`같은 작업 ${n}번`, `${n} times`) : ""].filter(Boolean).join(" · "),
        badge: v.severity && v.severity.tone !== "neutral" ? v.severity : null,
        onOpen: (node) => openWorkDrawer(r, TRAJECTORIES.find((t) => (t.baseCorrelationId || t.id) === r.correlation_id && t.steps.some((s) => s.raw && s.raw.seq === r.seq)) || null, node)
      }));
    }

    function agentDrawerView(a) {
      const status = agentStatusView(a);
      const n7 = typeof a.liveEventCount7d === "number" ? a.liveEventCount7d : null;
      const all = typeof a.liveEventCount === "number" ? a.liveEventCount : null;
      const notRead = T("아직 읽지 못했습니다", "not read yet");
      const graph = AGENT_HANDOFF_GRAPH[a.name] || { upstream: [], downstream: [] };
      const top = mergeTopWork(a.liveRecentActions);
      const peers = [
        ...graph.upstream.map((nm) => peerItem(nm, T("이 에이전트에 일을 넘김", "Hands work to this agent"))),
        ...graph.downstream.map((nm) => peerItem(nm, T("이 에이전트의 일을 이어받음", "Takes over from this agent")))
      ].filter(Boolean);
      const boss = AGENTS.find((b) => String(a.reportsTo || "").startsWith(b.name));
      const tools = panelOn("skills") ? SKILLS.filter((sk) => Array.isArray(sk.allowedAgents) && sk.allowedAgents.includes(a.name) && String(sk.name || sk.id || "").trim()) : [];
      const links = [
        { label: T("작업 이력 보기", "Show its work"), href: Sel.buildUrl("agent-activity", "", { agent: a.name }) },
        activePanelId() === "pantheon"
          ? { label: T("에이전트 현황에서 보기", "Show on the agent screen"), href: Sel.buildUrl("agents", a.id) }
          : { label: T("역할과 담당 영역 보기", "Show its role"), href: Sel.buildUrl("pantheon", a.id) }
      ];
      if (panelOn("handover")) links.push({ label: T("담당자 확인", "Check its owners"), href: Sel.buildUrl("handover", a.id) });
      const stopped = a.status === "stopped";
      const last = a.lastSeenEpochMs || null;
      const handled = Number(a.liveHandled7d) || 0;
      return {
        id: a.id,
        title: agentTitle(a.name),
        badge: status,
        meta: last ? T(`마지막 기록 ${ageText(last)}`, `Last record ${ageText(last)}`) : "",
        summary: [agentDoes(a), agentLimit(a)],
        facts: [
          [T("최근 7일 작업", "Work in the last 7 days"), n7 != null ? countText(n7) : "", notRead],
          [T("확인만 한 일 (7일)", "Checked, nothing to record (7 days)"), !n7 && handled ? countText(handled) : ""],
          [T("맡은 일", "Looks after"), a.owns.map(objectTypeText).join(", ")],
          [T("지금까지 한 작업", "Work so far"), all != null ? countText(all) : "", notRead],
          [T("마지막 기록", "Last record"), last ? whenText(last) : "", all === 0 ? T("아직 한 작업이 없습니다", "it has not worked yet") : notRead],
          [T("실행 방식", "How it runs"), agentModeText(a)],
          [T("AI 사용", "AI use"), textOr(a.llm, "")],
          ...(panelOn("handover") ? [[T("담당자", "Owner"), stewardText(a)]] : [])
        ].filter((f) => f[1] || f[2]),
        sections: [
          top.length ? { title: T("가장 많이 한 일", "Most frequent work"), facts: top.slice(0, 6).map(([t, n]) => [t, countText(n)]) } : null,
          peers.length ? { title: T("함께 일하는 에이전트", "Works with"), count: String(peers.length), list: peers } : null,
          boss ? { title: T("보고받는 에이전트", "Reports to"), list: [peerItem(boss.name, agentDoes(boss))] } : null,
          tools.length ? { title: T("쓸 수 있는 도구", "Tools it may use"), count: String(tools.length), list: tools.map((sk) => ({ name: textOr(sk.name || sk.id, sk.id), href: Sel.buildUrl("skills", sk.id) })) } : null
        ].filter(Boolean),
        next: {
          text: stopped
            ? T("멈춘 에이전트입니다. 작업 이력에서 마지막 기록을 확인하고 FDAI 실행 상태를 점검하세요.", "This agent stopped. Look at its last record and check that FDAI is running.")
            : a.status === "unobserved"
              ? T("아직 기록을 불러오지 못했습니다. 잠시 후 새로고침을 눌러 다시 확인하세요.", "Its records are not read yet. Refresh in a moment.")
              : T("할 일은 없습니다.", "Nothing to do."),
          links
        },
        context: { entity_kind: "agent", entity_id: a.id, actor: a.name, observed_at: last ? new Date(last).toISOString() : "" },
        ask: buildAgentChatPrompt(a)
      };
    }

    async function loadAgentWork(a, signal) {
      const reply = await window.FdaiParts.fetchJson(`/api/v1/agents/pantheon/${encodeURIComponent(a.id)}`, { signal });
      const data = reply && reply.data && typeof reply.data === "object" ? reply.data : reply;
      const la = data && data.live_activity;
      if (!la || (data.measurement_status || data.measurement_state || "measured") !== "measured") throw new Error("not-measured");
      const items = Array.isArray(la.items) ? la.items : [];
      agentRecentCache.set(a.name, { ts: Date.now(), items });
      a.liveRecentItems = items;
      const more = agentDrawerView(a);
      return {
        facts: [],
        sections: [{
          title: T("최근 작업", "Recent work"),
          link: { label: T("전체 이력", "All work"), href: Sel.buildUrl("agent-activity", "", { agent: a.name }) },
          list: recentWorkItems(items),
          empty: T("아직 기록된 작업이 없습니다.", "No work is recorded yet.")
        }],
        ask: more.ask
      };
    }

    function openSafeAgentDrawer(a, opts) {
      const kit = drawerKit();
      if (!a || !kit) return;
      const o = opts || {};
      const auto = o.auto === true || o.fromPulse === true || o.source === "deeplink";
      if (auto && shouldSuppressAutoInspector(activePanelId(), a.id || a.name, o)) return;
      const trigger = auto ? null : (o.triggerEl instanceof Element ? o.triggerEl : document.activeElement);
      REOPEN.fn = () => openSafeAgentDrawer(a, { source: "locale" });
      kit.open({
        ...agentDrawerView(a),
        load: (signal) => loadAgentWork(a, signal),
        pending: [T("최근 작업", "Recent work")]
      }, trigger);
    }

    function closeSafeAgentDrawer() {
      const kit = drawerKit();
      if (kit && kit.isOpen()) kit.close();
    }

    /** Draws an open drawer again in the language that was just chosen. */
    function reopenDrawerInLanguage() {
      const kit = drawerKit();
      if (kit && kit.isOpen() && REOPEN.fn) REOPEN.fn();
    }

    /** Makes a list row open a detail by mouse and keyboard. */
    function bindOpen(node, fn) {
      const kit = drawerKit();
      if (kit && typeof kit.bindRow === "function") { kit.bindRow(node, fn); return node; }
      node.addEventListener("click", () => fn(node));
      return node;
    }
