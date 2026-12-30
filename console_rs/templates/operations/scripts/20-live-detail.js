// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- LIVE MONITORING: WHAT THE DETAIL PANEL OF AN ITEM EXPLAINS ---------------- */
    // <fdai-ops-live-detail-logic>
    /** Texts are `[Korean, English]`. Records of agents that `LIVE_AGENT_RECORDS` does not name. */
    const LIVE_STEP_TEXT = {
      "control_loop.t0_evaluate": ["기준으로 판정", "Judged against the rules"],
      "control_loop.compliant": ["문제 해소 확인", "Confirmed as fixed"],
      "agent.action_run.awaiting_approval": ["승인 요청", "Approval requested"],
      "agent.action_run.recommended": ["권장 조치", "Recommended action"],
      "hil.requested": ["승인 요청 등록", "Approval request recorded"],
      "incident.open": ["장애로 등록", "Opened as an incident"],
      "incident.transition": ["장애 상태 변경", "Incident state changed"],
      "measurement.control_loop.v1": ["정기 점검 실행", "Scheduled check run"],
    };

    /** What a record means, and what it does not mean. */
    const LIVE_LEAD_TEXT = {
      "agent.event": ["Azure 로그에서 신호를 받아 기록했습니다. 장애가 확인된 것은 아닙니다.", "A signal from the Azure logs was received and recorded. This does not confirm an incident."],
      "agent.anomaly": ["평소와 다른 움직임을 찾았습니다. 장애가 확인된 것은 아닙니다.", "Something unusual was found. This does not confirm an incident."],
      "agent.drift": ["짧은 시간에 설정이 여러 번 바뀌어 확인 대상으로 남겼습니다.", "The settings changed several times in a short period, so this was kept for a check."],
      "agent.issue": ["확인이 필요한 문제로 기록했습니다.", "This was recorded as a problem that needs a check."],
      "agent.handoff-escalation": ["사람이 알아야 할 일로 판단해 콘솔과 설정된 알림 채널로 전달했습니다.", "A person should know about this, so it was passed to the Console and the configured alert channels."],
      "agent.action_run.planned": ["문제를 고칠 조치 계획을 만들었습니다. 아직 실행하지 않았습니다.", "A plan to fix the problem was made. Nothing has been run yet."],
      "agent.action_run.recorded": ["이 조치는 실행하지 않고 기록만 했습니다.", "This action was only recorded. It was not run."],
      "agent.rule-candidate": ["같은 신호가 반복되어 새 규칙을 제안했습니다. 아직 적용되지 않았습니다.", "The same signal kept coming, so a new rule was proposed. It is not in use yet."],
      "agent.retrieval-validation": ["새 규칙 제안의 근거가 된 기록이 실제로 있는지 확인했습니다.", "This checked that the records behind a proposed rule really exist."],
      "agent.action_run.superseded": ["조치할 이유가 사라졌거나 새 요청이 생겨 이 조치를 취소했습니다.", "This action was cancelled because it is no longer needed or a newer request replaced it."],
      "agent.rollback": ["조치하기 전에 원래대로 되돌릴 방법을 준비한 기록입니다. 실제로 되돌린 것은 아닙니다.", "This records how the action could be undone. Nothing was rolled back."],
      "agent.prospective-lineage": ["조치하기 전에 예상 결과를 적어 둔 기록입니다. 나중에 실제 결과와 비교합니다.", "The expected result was written down before the action, to compare it with the real result later."],
      "agent.agent-health": ["에이전트가 평소만큼 처리하는지 점검한 결과입니다. Azure 리소스의 문제가 아닙니다.", "This is the result of a check on how well an agent keeps up. It is not a problem with an Azure resource."],
      "agent.context-index": ["처리가 끝난 사례를 나중에 참고하도록 보관했습니다.", "A finished case was stored for later reference."],
      "agent.state-snapshot": ["리소스 수와 열린 문제 수를 주기적으로 저장하는 기록입니다.", "This is a regular record of how many resources and open problems there are."],
      "agent.chaos-experiment": ["복원력 점수가 낮아 장애 시험을 제안했습니다. 시험을 실행한 것은 아닙니다.", "The resilience score is low, so a failure test was proposed. No test was run."],
      "agent.resilience-score": ["이 리소스가 장애에서 스스로 회복할 수 있는 정도를 점수로 계산했습니다.", "This score shows how well the resource can recover from a failure on its own."],
      "agent.capacity-forecast": ["지금 추세가 이어질 때의 예상입니다. 아직 한도에 닿은 것은 아닙니다.", "This is what happens if the current trend continues. The limit has not been reached."],
      "agent.cost-anomaly": ["비용이 평소보다 많이 늘었습니다.", "The cost rose well above its usual level."],
      "incident.open": ["이 문제를 장애로 등록했습니다.", "This problem was opened as an incident."],
      "incident.transition": ["등록된 장애의 상태가 바뀌었습니다.", "The state of an incident changed."],
      "pantheon.deliberation.sealed": ["에이전트들이 논의한 결과를 나중에 고칠 수 없게 확정해 저장했습니다.", "The result of a discussion between agents was sealed, so that it cannot be changed later."],
      "agent.verdict": ["지난 판정을 현재 기준으로 다시 확인한 점검입니다.", "Earlier judgements were checked again with the current rules."],
      "control_loop.compliant": ["이전에 찾은 문제가 더 이상 확인되지 않아 해소로 기록했습니다.", "A problem found earlier is no longer seen, so it was recorded as fixed."],
      "control_loop.t0_evaluate": ["받은 신호를 정해진 기준으로 판정했습니다. 규칙 위반이 아니라 신호에 대한 판정입니다.", "The signal was judged by fixed rules. This is a judgement about a signal, not a rule violation."],
    };

    /** A record of a setting that Azure itself reports, not of a signal. */
    const isAzureRule = (ruleId) => /^(?:azure-policy|defender)\./i.test(String(ruleId || ""));

    function liveLeadText(kind, ruleId, correlation = "") {
      if (kind === "agent.policy" && /^candidate-/.test(correlation)) {
        return ["제안한 규칙의 초안을 남겼습니다. 사람이 판정 방법을 채워야 하며, 아직 적용되지 않았습니다.", "A draft of the proposed rule was stored. A person must still add how it decides, so it is not in use yet."];
      }
      if (kind === "agent.drift" && correlation === "readiness") {
        return ["리소스마다 감시와 자동 조치가 준비되었는지 점검했습니다. 리소스가 바뀐 것은 아닙니다.", "This checked for every resource whether monitoring and automatic actions are ready. No resource was changed."];
      }
      if (kind === "control_loop.compliant" && !ruleId) return ["이 리소스를 점검했고 문제를 찾지 못했습니다.", "This resource was checked and no problem was found."];
      if (kind === "agent.issue" && /^audit-chain:/.test(correlation)) {
        return ["저장된 운영 이력 한 건의 내용이 저장 당시의 확인 값과 다릅니다. 나중에 내용이 바뀌었을 수 있습니다.", "One stored audit record no longer matches the check value from when it was written. Its content may have been changed later."];
      }
      if (kind === "control_loop.t0_evaluate" && opsCveOfRule(ruleId)) {
        return ["Defender for Cloud가 이 리소스에서 알려진 취약점을 찾았습니다. 공격을 받았다는 뜻은 아닙니다.", "Defender for Cloud found a known vulnerability on this resource. This does not mean an attack."];
      }
      if (kind === "control_loop.t0_evaluate" && isAzureRule(ruleId)) {
        return ["Azure가 이 리소스를 권장 기준에 맞지 않는다고 보고했습니다. 장애가 났다는 뜻은 아닙니다.", "Azure reported that this resource does not meet a recommended setting. This does not mean an outage."];
      }
      if (kind === "control_loop.t0_evaluate" && !/^signal\./.test(String(ruleId || ""))) {
        return ["이 리소스의 설정이 운영 기준에 맞지 않습니다. 장애가 났다는 뜻은 아닙니다.", "A setting of this resource does not meet an operating rule. This does not mean an outage."];
      }
      return Object.hasOwn(LIVE_LEAD_TEXT, String(kind || "")) ? LIVE_LEAD_TEXT[kind] : null;
    }

    /** Why FDAI left a case to a person, by the reasons of its judge. */
    const LIVE_ROUTE_TEXT = {
      no_known_action: ["이 신호에 맞는 자동 조치가 없습니다.", "There is no automatic action for this signal."],
      detection_not_ready: ["조치 결과를 확인할 관측 자료가 아직 부족합니다.", "There is not enough monitoring data yet to confirm the result of an action."],
      risk_table_needs_a_person: ["위험도 기준에서 사람의 승인이 필요한 조치입니다.", "The risk table asks for a person's approval of this action."],
      approval_required: ["이 조치는 항상 사람의 승인을 받습니다.", "This action always needs a person's approval."],
      no_automatic_rollback: ["자동으로 되돌릴 방법이 없습니다.", "There is no automatic way to undo it."],
      irreversible_action: ["한 번 실행하면 되돌릴 수 없습니다.", "It cannot be undone once it has run."],
      critical_severity: ["심각도가 긴급이어서 사람이 결정해야 합니다.", "The severity is critical, so a person must decide."],
      evidence_disputed: ["관측 자료가 서로 맞지 않습니다.", "The monitoring data contradicts itself."],
      raises_a_cost_that_is_already_rising: ["이미 늘고 있는 비용을 더 늘리는 조치입니다.", "It would add to a cost that is already rising."],
      learned_people_refuse: ["사람이 같은 제안을 계속 거절했습니다.", "People have kept refusing the same proposal."],
      learned_needs_a_person: ["지난 결정에 따라 사람이 확인합니다.", "Earlier decisions show that a person should check it."],
      risk_table_denies: ["위험도 기준에서 금지한 조치입니다.", "The risk table does not allow this action."],
    };

    const LIVE_ATTACK_STAGE_TEXT = {
      privilege_gain: ["권한을 얻음", "Gained access rights"],
      credential_read: ["인증 정보를 읽음", "Read credentials"],
      evidence_removal: ["로그를 지움", "Removed logs"],
    };

    /** Why an alert became an incident. */
    const LIVE_BASIS_TEXT = {
      operator_promotion: ["운영자가 직접 등록", "Opened by an operator"],
      provider_service_issue: ["Azure가 서비스 장애를 보고함", "Azure reported a service issue"],
      provider_resource_unavailable: ["Azure가 리소스 중단을 보고함", "Azure reported that the resource is unavailable"],
      decoy_used: ["미끼 자격 증명이 사용됨", "A decoy credential was used"],
      attack_stages_by_one_actor: ["한 계정의 공격 단계가 모두 확인됨", "One account completed every attack stage"],
      security_alert_on_vulnerable_resource: ["취약한 리소스에서 보안 경고 발생", "Security alert on a vulnerable resource"],
      high_severity_security_alert: ["심각도가 높은 보안 경고", "Security alert of high severity"],
    };

    const LIVE_PART_TEXT = {
      subnets: ["서브넷", "Subnet"], secrets: ["비밀", "Secret"], tags: ["태그", "Tags"], extensions: ["확장", "Extension"],
      roleassignments: ["역할 할당", "Role assignment"], roledefinitions: ["역할 정의", "Role definition"], deployments: ["배포", "Deployment"],
      backendaddresspools: ["백엔드 풀", "Backend pool"], virtualnetworklinks: ["네트워크 연결", "Network link"], locks: ["잠금", "Lock"],
      privatednszonegroups: ["DNS 영역 그룹", "DNS zone group"], virtualnetworkpeerings: ["피어링", "Peering"], a: ["A 레코드", "A record"],
      diagnosticsettings: ["진단 설정", "Diagnostic setting"], federatedidentitycredentials: ["페더레이션 자격 증명", "Federated credential"],
      transparentdataencryption: ["저장 데이터 암호화", "Data encryption"], privateendpointconnectionproxies: ["프라이빗 엔드포인트 연결", "Private endpoint connection"],
      workspaces: ["로그 저장소", "Log workspace"], managedclusters: ["AKS 클러스터", "AKS cluster"],
    };

    const LIVE_ACTION_TEXT = {
      write: ["생성 또는 설정 변경", "Created or changed"], delete: ["삭제", "Deleted"], start: ["시작", "Started"], restart: ["다시 시작", "Restarted"],
      stop: ["중지", "Stopped"], poweroff: ["중지", "Powered off"], deallocate: ["중지 (할당 해제)", "Stopped (deallocated)"], runcommand: ["명령 실행", "Command run"],
      validate: ["배포 전 검증", "Deployment validated"], importimage: ["이미지 가져오기", "Image imported"], listclusteradmincredential: ["관리자 인증 정보 조회", "Admin credentials read"],
      deployifnotexists: ["Azure Policy의 자동 배포", "Automatic deployment by Azure Policy"], append: ["Azure Policy의 설정 추가", "Setting added by Azure Policy"],
      modify: ["Azure Policy의 설정 변경", "Setting changed by Azure Policy"], activated: ["경고 발생", "Alert fired"], evictspotvm: ["Azure가 스팟 VM을 회수", "Spot VM taken back by Azure"],
      manualupgrade: ["인스턴스 업데이트", "Instances updated"], deactivate: ["비활성화", "Deactivated"], schedulerun: ["이미지 빌드 실행", "Image build started"],
      purge: ["영구 삭제", "Deleted for good"], backup: ["백업", "Backed up"], unassignuserassignedidentity: ["관리 ID 연결 해제", "Managed identity detached"],
      createwebsite: ["생성", "Created"], updatewebsite: ["설정 변경", "Changed"], deletewebsite: ["삭제", "Deleted"], sharedkeys: ["인증 정보 조회", "Credentials read"],
      begingetaccess: ["디스크 내려받기 허용", "Disk download allowed"], endgetaccess: ["디스크 내려받기 종료", "Disk download ended"], retrievesasuris: ["디스크 내려받기 허용", "Disk download allowed"],
      elevateaccess: ["전체 관리 권한 획득", "Access elevated to everything"], assignuserassignedidentity: ["관리 ID 연결", "Managed identity attached"],
    };

    /** Plain name of an ARM operation. An action without a known name keeps its own. */
    function liveOperationText(operation) {
      const parts = String(operation || "").split("/").filter(Boolean);
      const last = parts[parts.length - 1]?.toLowerCase() || "";
      const own = last === "action" ? parts[parts.length - 2] || "" : last;
      const code = own.toLowerCase();
      const verb = Object.hasOwn(LIVE_ACTION_TEXT, code) ? LIVE_ACTION_TEXT[code]
        : /^(?:list|get).*(?:key|credential|secret|sas|token)/.test(code) ? ["인증 정보 조회", "Credentials read"]
          : [`${own || "알 수 없는"} 작업`, own ? `Operation ${own}` : "Unknown operation"];
      const type = parts[parts.length - (last === "action" ? 3 : 2)]?.toLowerCase() || "";
      const part = Object.hasOwn(LIVE_PART_TEXT, type) ? LIVE_PART_TEXT[type] : null;
      return part ? [`${part[0]} ${verb[0]}`, `${part[1]}: ${verb[1].toLowerCase()}`] : verb;
    }

    function liveCallerText(kind) {
      return { person: ["사람 계정", "A person"], app: ["앱 또는 자동화", "An application or automation"] }[kind] || ["실행한 계정 기록 없음", "Account not recorded"];
    }

    /** Account and acts of an attack chain, in time order, or null when the summary has another form. */
    function liveAttackChain(summary) {
      const text = String(summary || "").trim().replace(/^\[|\]$/g, "");
      const actor = text.match(/^actor=([^;]*)/)?.[1]?.trim();
      if (actor == null) return null;
      const acts = text.split(/;\s*/).slice(1).map((part) => {
        const m = part.match(/^([a-z_]+): (\S+) on (\S+)$/);
        if (!m || !Object.hasOwn(LIVE_ATTACK_STAGE_TEXT, m[1])) return null;
        const names = m[3].split("/").filter(Boolean);
        // A role assignment has only an id. The resource that it opens is what matters.
        const at = names.map((name) => name.toLowerCase()).lastIndexOf("microsoft.authorization");
        const owner = at > 1 ? names.slice(0, at - 1) : names;
        return { stage: LIVE_ATTACK_STAGE_TEXT[m[1]], operation: liveOperationText(m[2]), on: owner[owner.length - 1] || "" };
      });
      return acts.length && acts.every(Boolean) ? { actor, acts } : null;
    }

    /** What happened in an incident, in one sentence. */
    function liveIncidentLead(inc, done) {
      const summary = String(inc?.summary || "");
      if (liveAttackChain(summary)) {
        return ["한 계정이 아래 작업을 이어서 했습니다. 침입자가 흔적을 지울 때의 순서와 같지만, 관리자의 정상 작업일 수도 있습니다.", "One account did the following in a row. An intruder who hides traces works like this, but it can also be normal admin work."];
      }
      if (done && /no longer reports/i.test(summary)) return ["Azure가 더 이상 이 문제를 보고하지 않아 해결로 기록했습니다.", "Azure no longer reports this problem, so it was recorded as resolved."];
      const health = summary.match(/reported (\w+) from Microsoft\.ResourceHealth(?: \(cause: (\w+)\))?/i);
      if (health) {
        if (!health[2]) return ["Azure가 이 리소스를 쓸 수 없다고 보고했습니다.", "Azure reported that this resource is unavailable."];
        return /^planned$/i.test(health[2])
          ? ["Azure가 예정된 작업 때문에 이 리소스를 쓸 수 없다고 보고했습니다.", "Azure reported that this resource is unavailable because of planned work."]
          : ["Azure가 이 리소스를 쓸 수 없다고 보고했습니다. Azure는 원인을 예정에 없던 중단으로 기록했습니다.", "Azure reported that this resource is unavailable and recorded the cause as unplanned."];
      }
      if (/^defender\./i.test(inc?.rule_id || "")) return ["Defender for Cloud의 보안 권장 사항이 적용되지 않았습니다. 지금 공격이 있다는 뜻은 아닙니다.", "A security recommendation of Defender for Cloud is not met. This does not mean that an attack is under way."];
      if (/^Container restart threshold exceeded/i.test(summary)) return ["컨테이너가 기준보다 자주 다시 시작했습니다.", "The container restarted more often than the limit."];
      return null;
    }

    /** What a person does next about an open incident. */
    function liveIncidentTodo(inc) {
      const rule = String(inc?.rule_id || "");
      if (/attack_stage_chain/.test(rule)) {
        return [
          ["계정 주인에게 직접 한 작업인지 확인하세요.", "Ask the owner of the account whether they did this."],
          ["직접 한 작업이 아니면 계정을 차단하고, 새로 받은 권한과 읽힌 인증 정보를 폐기하세요.", "If not, block the account, remove the new access rights and replace the credentials that were read."],
          ["확인이 끝나면 장애 대응 화면에서 결과를 남기고 종료하세요. 보안 장애는 자동으로 종료되지 않습니다.", "Then record the result and close the incident on the Incidents screen. A security incident never closes by itself."],
        ];
      }
      if (/service_health/.test(rule)) {
        return [
          OPS_HEALTH_TEXT.serviceissue.next,
          ["Azure가 복구를 보고하면 자동으로 해결 처리됩니다.", "The incident is resolved automatically when Azure reports the recovery."],
        ];
      }
      if (/resource_health/.test(rule)) {
        return [
          ["중단 직전에 사람이 중지하거나 삭제했는지 아래의 변경 기록에서 확인하세요.", "Check in the changes below whether a person stopped or deleted it just before."],
          ["Azure가 복구를 보고하면 자동으로 해결 처리됩니다. 리소스를 이미 지웠다면 장애 대응 화면에서 직접 종료하세요.", "The incident is resolved automatically when Azure reports the recovery. If the resource was deleted, close the incident yourself on the Incidents screen."],
        ];
      }
      if (/^defender\./i.test(rule)) {
        return [
          ["이 기능이 필요한지, 비용이 얼마나 드는지 먼저 확인하세요.", "First check whether you need this feature and what it costs."],
          ["필요하면 Defender for Cloud에서 켜세요. 다음 점검에서 자동으로 해결 처리됩니다.", "If you do, turn it on in Defender for Cloud. The next check resolves the incident."],
        ];
      }
      return [["장애 대응 화면에서 원인과 조치를 확인하세요.", "See the cause and the fix on the Incidents screen."]];
    }

    /** What happened to an incident, oldest first: `{ text, at, actor }`. */
    function liveIncidentSteps(inc) {
      let opened = 0;
      const recorded = (inc?.history || []).map((h) => {
        const e = h.entry || h;
        const kind = String(e.kind || h.action_kind || "");
        const actor = String(e.actor || h.actor || "");
        const at = String(e.recorded_at || e.opened_at || "");
        if (kind === "incident.open") return { text: opened++ ? ["다시 열림", "Opened again"] : ["장애로 등록", "Opened as an incident"], at, actor };
        const state = String(e.state || e.outcome || "");
        return state === "resolved" || state === "closed" ? { text: ["해결됨", "Resolved"], at, actor } : { text: LIVE_STEP_TEXT["incident.transition"], at, actor };
      });
      const people = (inc?.interventions || []).map((i) => ({
        text: i.target_status === "resolved" ? ["사람이 '해결됨'으로 바꿈", "A person set it to resolved"] : ["사람이 처리 내용을 남김", "A person recorded an action"],
        at: String(i.recorded_at || ""), actor: "",
      }));
      return [...recorded, ...people].sort((a, b) => (Date.parse(a.at) || 0) - (Date.parse(b.at) || 0));
    }

    const LIVE_AGENT_STATE_TEXT = {
      active: ["정상 동작", "Working"], stopped: ["멈춤", "Stopped"], slower_than_usual: ["평소보다 느림", "Slower than usual"],
    };

    /** Agent of a health record and the changes of its state, newest last, or null for another record. */
    function liveAgentHealth(raw, steps) {
      const agent = String(raw?.correlation_id || "").match(/^agent:(\w+)$/)?.[1];
      if (!agent) return null;
      const say = (state) => (Object.hasOwn(LIVE_AGENT_STATE_TEXT, state) ? LIVE_AGENT_STATE_TEXT[state] : [state, state]);
      const changes = (steps || []).filter((s) => s.to_state).map((s) => {
        const [from, to] = [say(s.from_state), say(s.to_state)];
        return { at: s.at, seq: s.seq, text: s.from_state ? [`${from[0]} → ${to[0]}`, `${from[1]} → ${to[1]}`] : to };
      });
      const last = (steps || []).filter((s) => s.to_state).pop()?.to_state || "";
      return { agent, changes: changes.slice(-6), state: last ? say(last) : null, ok: last === "active" };
    }

    function liveAgentTodo(health) {
      if (!health.state) return null;
      return health.ok ? ["지금은 정상으로 동작합니다. 할 일은 없습니다.", "The agent works normally now. Nothing to do."]
        : ["에이전트 화면에서 다시 동작하는지 확인하세요. 계속 멈춰 있으면 FDAI 서비스의 상태를 확인하세요.", "Check on the Agents screen whether it works again. If it stays stopped, check the FDAI services."];
    }

    /** At most eight steps around the open one. Streams that only repeat one record are no flow. */
    function liveFlowSteps(steps, seq) {
      const all = Array.isArray(steps) ? steps : [];
      if (new Set(all.map((s) => s.kind)).size < 2) return [];
      const at = Math.max(0, all.findIndex((s) => s.seq === seq));
      const from = Math.min(Math.max(0, at - 4), Math.max(0, all.length - 8));
      return all.slice(from, from + 8).map((s) => ({ ...s, current: s.seq === seq }));
    }

    /** Reasons of the last judgement of a flow that left it to a person. */
    function liveManualReasons(steps) {
      const last = (steps || []).filter((s) => Array.isArray(s.route_reasons) && s.route_reasons.length).pop();
      return last ? last.route_reasons.filter((r) => Object.hasOwn(LIVE_ROUTE_TEXT, r)).map((r) => LIVE_ROUTE_TEXT[r]) : [];
    }

    function liveFlowSolved(steps) {
      return (steps || []).filter((s) => /^control_loop\.(?:t0_evaluate|compliant)$/.test(s.kind)).pop()?.kind === "control_loop.compliant";
    }

    /** True when the resource left the inventory and its last recorded change is a deletion that succeeded. */
    function liveIsGone(about) {
      const last = about?.known === false ? about.changes?.[0] : null;
      return Boolean(last) && /(?:\/delete(?:\/action)?|^deletewebsite)$/i.test(last.operation) && !/fail|denied|error/i.test(last.status || "");
    }

    /** Next step for a record, as `[Korean, English]`. `fix` is the known fix of its rule. */
    function liveRecordTodo(raw, { solved, fix, hasTarget, alone, gone }) {
      const kind = String(raw?.action_kind || "");
      const reason = String(raw?.reason || "");
      if (kind === "incident.open") return ["장애 대응 화면에서 지금 상태와 조치를 확인하세요.", "Check its present state and the next step on the Incidents screen."];
      if (kind === "incident.transition") return ["참고용 기록입니다. 지금 할 일은 없습니다.", "This is for reference. Nothing to do now."];
      if (kind === "control_loop.compliant" && !raw.rule_id) return ["지금 할 일은 없습니다.", "Nothing to do now."];
      if (solved || kind === "control_loop.compliant") return ["이 문제는 해소되었습니다. 할 일은 없습니다.", "This problem is fixed. Nothing to do."];
      if (gone) return ["이 리소스는 삭제되었습니다. 의도한 삭제였다면 할 일은 없습니다.", "This resource was deleted. If that was intended, there is nothing to do."];
      if (fix) return fix;
      if (/^cpupercentage |^memorypercentage |^CPU|^Resilience score/i.test(reason) && hasTarget) {
        return /^Resilience/.test(reason) ? ["복제본 수와 백업, 영역 중복 설정을 확인하세요.", "Check the number of replicas, the backup and the zone redundancy."]
          : ["사용량이 계속 오르는지 확인하고, 필요하면 크기나 복제본 수를 늘리세요.", "Check whether the usage keeps rising. If so, raise the size or the number of replicas."];
      }
      if (/ cost [\d.]+ USD, usually /.test(reason)) return ["새로 만들거나 크기를 바꾼 리소스 때문인지 비용 화면에서 확인하세요.", "Check on the cost screen whether a new or resized resource explains it."];
      if (/ is -?[\d.]+, usually /.test(reason) && hasTarget) return ["같은 시간대의 변경과 오류 로그를 확인하세요.", "Check the changes and the error logs of the same time."];
      if (opsCveOfRule(raw?.rule_id)) return ["아래의 열린 문제에서 고칠 패키지를 확인하고, 수정된 버전으로 업데이트하세요.", "See in the open problems below which package it is, and update it to a fixed version."];
      if (isAzureRule(raw?.rule_id)) return ["아래의 열린 문제에서 맞지 않는 기준을 확인하고, 의도한 설정인지 판단하세요.", "See in the open problems below which setting it is, and decide whether it is intended."];
      if (/configuration changes/.test(reason)) return ["의도한 변경인지 아래의 최근 변경에서 확인하세요.", "Check in the recent changes below that this was intended."];
      if (kind === "agent.event" && hasTarget) {
        return alone ? ["아직 이상으로 판정되지 않았습니다. 같은 신호가 반복되면 오류 로그를 확인하세요.", "This was not judged as an anomaly. If the signal repeats, check the error logs."]
          : ["리소스 상태와 최근 오류 로그를 확인하세요.", "Check the resource and its latest error logs."];
      }
      if (/^anomaly on /.test(reason)) return ["리소스 상태와 최근 오류 로그를 확인하세요.", "Check the resource and its latest error logs."];
      if (kind === "agent.issue" && /^audit-chain:/.test(raw?.correlation_id || "")) {
        return ["운영 이력에서 이 기록의 앞뒤 내용을 확인하고, 데이터베이스를 직접 고친 사람이 있는지 확인하세요.", "Check the records around it in the audit log, and find out whether someone changed the database directly."];
      }
      if (!hasTarget && ["critical", "high"].includes(String(raw?.severity || "")) && !/rule-candidate|retrieval|policy/.test(kind)) return ["운영 이력에서 이 기록의 앞뒤 내용을 확인하세요.", "Check the records around it in the audit log."];
      if (!["critical", "high", "medium"].includes(String(raw?.severity || "")) || !hasTarget) return ["참고용 기록입니다. 지금 할 일은 없습니다.", "This is for reference. Nothing to do now."];
      return ["의도한 설정인지 확인하고, 아니면 기준에 맞게 바꾸세요.", "Check whether the setting is intended. If not, change it to meet the rule."];
    }

    /** Next step for a changed resource. */
    function liveResourceTodo(about, gone, source) {
      if (gone) return ["의도한 삭제인지 확인하세요.", "Check that the deletion was intended."];
      if (source) return null;
      const open = Number(about?.findings_total) || 0;
      if (open) return [`열린 문제 ${open}건을 확인하세요.`, `Check the ${open} open ${open === 1 ? "problem" : "problems"}.`];
      return ["지금 할 일은 없습니다.", "Nothing to do now."];
    }
    // </fdai-ops-live-detail-logic>

    /** Same item, same panel: an answer that arrives late never lands in the panel of another item. */
    let liveDetailTurn = 0;

    function liveBlock(title, ...children) {
      const kids = children.flat().filter(Boolean);
      return kids.length ? domEl("section", { className: "live-detail-block" }, domEl("h4", { className: "drawer-block-title", text: title }), ...kids) : null;
    }

    const liveText = (pair, soft) => (pair ? domEl("p", { className: `live-detail-text${soft ? " is-soft" : ""}`, text: liveTr(pair) }) : null);

    /** A list of what happened: what, who or where, and when. */
    function liveStepList(steps, ordered = true) {
      return domEl(ordered ? "ol" : "ul", { className: `live-steps${ordered ? "" : " is-plain"}` }, ...steps.map((s) =>
        domEl("li", { className: s.current ? "is-current" : "", attrs: s.current ? { "aria-current": "step" } : {} },
          domEl("span", { className: "live-step-main", attrs: s.hint ? { title: s.hint } : {} }, domEl("strong", { text: s.name }), s.by ? domEl("small", { text: s.by }) : null),
          s.at ? domEl("time", { text: s.at, attrs: { datetime: s.iso || "" } }) : null)));
    }

    function liveStamp(iso) {
      const ms = Date.parse(iso || "");
      if (!ms) return "";
      const p = liveParts(ms);
      const today = liveParts(Date.now());
      return p.day === today.day ? p.clock : `${p.day} ${p.clock}`;
    }

    function liveChangesBlock(about) {
      const rows = (about?.changes || []).map((c) => {
        const failed = /fail|denied|error/i.test(c.status);
        const name = liveTr(liveOperationText(c.operation)) + (failed ? opsTx(" (실패)", " (failed)") : "") + (c.count > 1 ? opsTx(` · ${c.count}번`, ` · ${c.count} times`) : "");
        return { name, by: liveTr(liveCallerText(c.caller)), at: liveStamp(c.at), iso: c.at, hint: c.operation };
      });
      return liveBlock(opsTx("최근 7일의 변경", "Changes in the last 7 days"), rows.length
        ? liveStepList(rows, false)
        : liveText(["Azure 활동 로그에서 받은 변경 기록이 없습니다.", "No change was received from the Azure activity log."], true));
    }

    function liveResourceFacts(about, ref) {
      const group = String(ref || "").match(/\/resource-?groups?\/([^/]+)/i)?.[1] || "";
      const own = !/\/providers\//i.test(String(ref || ""));
      return mkKvGrid([
        about?.known && about.type ? [opsTx("종류", "Type"), liveTypeText(about.type) ? liveTr(liveTypeText(about.type)) : liveTypeName(hRes(about.type), liveSay)] : null,
        group && !own ? [opsTx("리소스 그룹", "Resource group"), group] : null,
        about?.location ? [opsTx("위치", "Region"), about.location] : null,
        about?.status ? [opsTx("상태", "State"), liveSay(hMode(about.status))] : null,
      ].filter(Boolean));
    }

    function liveFindingsBlock(about) {
      const total = Number(about?.findings_total) || 0;
      if (!total) return null;
      const rows = about.findings.map((f) => ({
        // Azure sends some of its policies without a name. The id alone says nothing to a reader.
        name: /^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(f.observation.replace(/^Azure Policy NonCompliant:\s*/i, "").trim()) ? opsTx("이름을 받지 못한 Azure Policy 기준", "Azure Policy rule without a name")
          : opsCveOfRule(f.rule_id) ? opsTx(`${opsCveOfRule(f.rule_id)} 취약점${f.observation ? ` · ${f.observation.replace(/^Update (\S+)$/, "$1 업데이트")}` : ""}`, [opsCveOfRule(f.rule_id), f.observation].filter(Boolean).join(" · "))
          : isAzureRule(f.rule_id) && f.observation ? opsTx(humanizeIncidentText(f.observation), f.observation.replace(/^Azure Policy NonCompliant:\s*/i, "")) : liveSay(hRule(f.rule_id)),
        by: `${opsTx("심각도", "Severity")} ${liveSay(hSev(f.severity))}` }));
      const rest = total - rows.length;
      return liveBlock(opsTx(`열린 문제 ${total}건`, `Open problems: ${total}`), liveStepList(rows, false),
        rest > 0 ? liveText([`그 밖에 ${rest}건이 더 있습니다.`, `And ${rest} more.`], true) : null);
    }

    function liveTodoBlock(list) {
      const steps = (list || []).filter(Boolean);
      if (!steps.length) return null;
      return liveBlock(opsTx("지금 할 일", "What to do now"), steps.length === 1
        ? liveText(steps[0])
        : domEl("ol", { className: "live-todo-steps" }, ...steps.map((step) => domEl("li", { text: liveTr(step) }))));
    }

    /** Blocks for an incident. `inc` starts as the live record and becomes the full one after the read. */
    function liveIncidentBlocks(inc, more) {
      const done = !isOpenLiveIncident(inc);
      const chain = liveAttackChain(inc.summary);
      const first = (inc.history || []).map((h) => h.entry || h).find((e) => e.promotion_basis || e.affected_resource_count) || {};
      const count = Number(first.affected_resource_count) || 0;
      const fix = opsFixStep(opsIncidentReason(inc.title));
      const facts = mkKvGrid([
        chain ? [opsTx("작업한 계정", "Account"), chain.actor || opsTx("기록되지 않음", "Not recorded")] : null,
        count > 1 ? [opsTx("영향받은 리소스", "Affected resources"), opsTx(`${count}개`, String(count))] : null,
        LIVE_BASIS_TEXT[first.promotion_basis] ? [opsTx("등록한 이유", "Why it was opened"), liveTr(LIVE_BASIS_TEXT[first.promotion_basis])] : null,
        inc.lead_agent ? [opsTx("담당 에이전트", "Agent in charge"), String(inc.lead_agent)] : null,
      ].filter(Boolean));
      const steps = liveIncidentSteps(inc);
      return [
        chain ? liveBlock(opsTx("확인된 작업", "What was done"), liveStepList(chain.acts.map((a) => ({ name: liveTr(a.stage), by: `${liveTr(a.operation)} · ${a.on}` })))) : null,
        done ? null : liveTodoBlock(fix ? [[fix, fix]] : liveIncidentTodo(inc)),
        facts,
        more.incident ? liveBlock(opsTx("처리 경과", "Progress"), steps.length
          ? liveStepList(steps.map((s) => ({ name: liveTr(s.text), by: s.actor, at: liveStamp(s.at), iso: s.at })))
          : liveText(["처리 기록이 없습니다.", "No progress was recorded."], true)) : null,
        more.item?.resource ? liveResourceFacts(more.item.resource, inc.resource) : null,
        more.item?.resource ? liveChangesBlock(more.item.resource) : null,
      ];
    }

    function liveRecordBlocks(t, item) {
      const raw = t.raw || {};
      const flow = item?.flow?.steps || [];
      const about = item?.resource;
      const fix = opsFixStep(raw.reason);
      const approval = t.filter === "hil";
      const solved = liveFlowSolved(flow) || raw.action_kind === "control_loop.compliant";
      const why = approval || solved ? [] : liveManualReasons(flow);
      const shown = liveFlowSteps(flow, t.auditSeq);
      const label = (kind) => liveTr(LIVE_STEP_TEXT[kind] || liveAgentRecord(kind, "")?.badge || [hAct(kind), opsEnOf(hAct(kind))]);
      const total = Number(item?.flow?.total) || shown.length;
      const health = liveAgentHealth(raw, flow);
      if (health) {
        return [
          liveTodoBlock([liveAgentTodo(health)]),
          mkKvGrid([[opsTx("에이전트", "Agent"), health.agent], health.state ? [opsTx("지금 상태", "State now"), liveTr(health.state)] : null].filter(Boolean)),
          health.changes.length ? liveBlock(opsTx("최근 상태 변화", "Recent state changes"),
            liveStepList(health.changes.map((c) => ({ name: liveTr(c.text), at: liveStamp(c.at), iso: c.at, current: c.seq === t.auditSeq })))) : null,
        ];
      }
      return [
        liveTodoBlock([approval ? ["승인 요청 화면에서 내용을 확인하고 승인하거나 거절하세요.", "Read the request on the Approvals screen, then approve or reject it."]
          : liveRecordTodo(raw, { solved, fix: fix ? [fix, fix] : null, hasTarget: Boolean(raw.target), alone: total === 1, gone: liveIsGone(about) })]),
        why.length ? liveBlock(opsTx("자동으로 처리하지 않은 이유", "Why it was not handled automatically"), domEl("ul", { className: "live-todo-steps" }, ...why.map((pair) => domEl("li", { text: liveTr(pair) })))) : null,
        shown.length ? liveBlock(total > shown.length ? opsTx(`처리 과정 (전체 ${total}단계 중 ${shown.length}단계)`, `Steps (${shown.length} of ${total})`) : opsTx("처리 과정", "Steps"),
          liveStepList(shown.map((s) => ({ name: label(s.kind), by: String(s.actor || "").replace(/^fdai\.pantheon\.(\w)/, (_, c) => c.toUpperCase()), at: liveStamp(s.at), iso: s.at, current: s.current })))) : null,
        about ? liveResourceFacts(about, raw.target) : null,
        about ? liveFindingsBlock(about) : null,
        about ? liveChangesBlock(about) : null,
      ];
    }

    function liveResourceBlocks(t, kind, item) {
      const about = item?.resource;
      if (!about) return [];
      const source = kind === "observer_source" || /(?:^|\/)deployments$/i.test(String(t.raw?.resource_type || ""));
      return [
        liveTodoBlock([liveResourceTodo(about, kind === "deleted_resource", source)]),
        liveResourceFacts(about, t.raw?.resource_id),
        kind === "deleted_resource" ? null : liveFindingsBlock(about),
        source ? null : liveChangesBlock(about),
      ];
    }

    async function liveReadJson(url) {
      const res = await fetch(url, { headers: { Accept: "application/json" }, cache: "no-store", signal: AbortSignal.timeout(12000) });
      const body = res.ok ? await res.json() : null;
      if (body?.measurement_status !== "measured" || !body.data) throw new Error("not measured");
      return body.data;
    }

    /** Adds the recorded facts of an item to its open detail panel, first the known ones, then the rest. */
    async function fillLiveDetail(t, kind) {
      const turn = ++liveDetailTurn;
      const body = document.getElementById("fdaiFloatDrawerBody");
      if (!body || kind === "policy_evaluation") return;
      const incident = kind === "incident";
      const raw = t.raw || {};
      const known = (value) => (/^[\w.:/()-]{1,600}$/.test(String(value || "")) ? String(value) : "");
      const ref = known(incident ? raw.resource : raw.target || raw.resource_id);
      const resource = /^scope-[0-9a-f]+\/.+/i.test(ref) ? ref : "";
      const flow = incident ? "" : known(raw.correlation_id);
      const box = domEl("div", { className: "live-detail", attrs: { "aria-live": "polite" } });
      body.insertBefore(box, body.querySelector(":scope > .drawer-tech-details"));
      const paint = (state, more = {}) => {
        if (turn !== liveDetailTurn || !box.isConnected) return;
        const blocks = incident ? liveIncidentBlocks(more.incident || raw, more)
          : kind === "audit_event" || kind === "hil_approval" ? (state === "loading" ? [] : liveRecordBlocks(t, more.item)) : liveResourceBlocks(t, kind, more.item);
        const note = state === "loading" ? domEl("p", { className: "live-detail-text is-soft", text: opsTx("자세한 기록을 불러오는 중입니다.", "Loading the detailed records.") })
          : state === "failed" ? domEl("div", { className: "live-detail-failed" },
            domEl("p", { className: "live-detail-text", text: opsTx("자세한 기록의 일부를 불러오지 못했습니다.", "Some of the detailed records could not be loaded.") }),
            domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text: opsTx("다시 시도", "Try again"), on: { click: () => { box.remove(); fillLiveDetail(t, kind); } } })) : null;
        box.replaceChildren(...[...blocks, note].flat().filter(Boolean));
        box.setAttribute("aria-busy", String(state === "loading"));
      };
      const query = new URLSearchParams();
      if (resource) query.set("resource", resource);
      if (flow) query.set("flow", flow);
      const reads = [
        incident ? liveReadJson("/api/v1/operations/incidents") : null,
        query.size ? liveReadJson(`/api/v1/operations/live/item?${query}`) : null,
      ];
      if (!reads.some(Boolean)) { paint("done"); return; }
      paint("loading");
      const [list, item] = await Promise.allSettled(reads);
      const full = (list.value?.items || []).find((x) => x.correlation_id && x.correlation_id === raw.correlation_id);
      const failed = list.status === "rejected" || item.status === "rejected" || (incident && !full);
      paint(failed ? "failed" : "done", { incident: full, item: item.value });
    }
