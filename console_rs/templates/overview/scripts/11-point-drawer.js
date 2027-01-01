// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- CHART POINT: HOVER CARD AND DRAWER ---------------- */
      // <ov-point-text>
      /* Text for one recorded point: what happened, to which resource, in which flow and what a person
         can do. Every fact comes from the point, its trace, its audit row or the approval queue. */
      const OV_SEVERITY_WORD = { critical: "긴급", high: "높음", medium: "보통", low: "낮음" };
      const OV_METRIC_KO = { cpupercentage: "CPU 사용률", memorypercentage: "메모리 사용률", serviceapilatency: "API 응답 시간" };

      /** Record kind -> [name on the badge, name of the step inside a flow]. */
      const OV_POINT_KIND = {
        "agent.event": ["신호 수신", "로그 신호 수신"],
        "agent.anomaly": ["이상 감지", "평소와 다르다고 판단"],
        "agent.drift": ["변경 감지", "잦은 설정 변경 감지"],
        "control_loop.t0_evaluate": ["판정", "기준에 따라 판정"],
        "control_loop.compliant": ["문제 해소", "문제 해소 확인"],
        "agent.prospective-lineage": ["예상 결과 기록", "예상 결과를 미리 기록"],
        "agent.action_run.planned": ["조치 계획", "조치 계획 작성"],
        "agent.rollback": ["되돌릴 방법", "되돌릴 방법 확인"],
        "agent.action_run.awaiting_approval": ["승인 요청", "사람에게 승인 요청"],
        "agent.action_run.recommended": ["권장 조치", "권장 조치로 안내"],
        "agent.action_run.superseded": ["조치 취소", "이유가 사라져 조치 취소"],
        "agent.context-index": ["사례 종료", "사례를 닫고 보관"],
        "agent.handoff-escalation": ["사람에게 알림", "사람에게 알림"],
        "agent.agent-health": ["에이전트 상태", "에이전트 상태 변화"],
        "agent.state-snapshot": ["현황 저장", "전체 현황 저장"],
        "agent.resilience-score": ["복원력 점수", "복원력 점수 계산"],
        "agent.chaos-experiment": ["장애 시험 제안", "장애 시험 제안"],
        "agent.capacity-forecast": ["용량 예측", "용량 부족 예측"],
        "agent.verdict": ["판정 자체 점검", "지난 판정 다시 확인"],
        "measurement.control_loop.v1": ["정책 점검", "정책 점검 실행"],
        "agent.cost-anomaly": ["비용 이상", "평소와 다른 비용 감지"],
        "agent.capacity-graduation-recommendation": ["용량 조정 의견", "용량 조정 의견 기록"],
        "agent.issue": ["확인할 일", "확인할 일로 등록"],
        "agent.action_run.recorded": ["조치 기록", "실행하지 않고 기록"],
        "agent.action_run.expired": ["조치 만료", "승인이 없어 조치 종료"],
        "hil.requested": ["승인 요청", "승인 요청 등록"],
        "hil.approved": ["승인", "담당자가 승인"],
        "hil.rejected": ["반려", "담당자가 반려"],
        "hil.timeout": ["승인 기한 지남", "승인 기한 지남"],
        "pantheon.deliberation.sealed": ["에이전트 논의", "에이전트 논의 결과 저장"],
        "incident.open": ["새 장애", "장애로 등록"],
        "incident.transition": ["장애 상태 변경", "장애 상태 변경"],
        "inventory.upsert": ["리소스 정보 갱신", "리소스 정보 갱신"],
        "inventory.delete": ["리소스 삭제", "리소스 삭제 감지"],
        "sse.live_pulse": ["연결 확인", "연결 확인"],
      };

      /** A judgement about a received signal. It is not a violation of a catalog rule. */
      function ovIsSignalPoint(pt) {
        return /^(?:signal\.|fdai\.alert\.)/.test(String(pt?.rule_id || ""));
      }

      /** Streams that repeat on their own and belong to no single resource. */
      function ovIsSystemStream(pt) {
        return /^(?:readiness|system-state|policy-check|agent:|self-test)/.test(String(pt?.correlation_id || ""));
      }

      function ovIsReadinessPoint(pt) {
        return pt.action_kind === "agent.drift" && pt.correlation_id === "readiness";
      }

      function ovPointAgent(pt) {
        return /^agent:/.test(String(pt.correlation_id || "")) ? pt.correlation_id.slice(6) : "";
      }

      function ovPointReason(pt) {
        const raw = String(pt.reason || "");
        const metric = (name) => OV_METRIC_KO[name.toLowerCase()] || opsLogSignal(name)?.[0] || name;
        let m;
        if (pt.action_kind === "sse.live_pulse") return "";
        if (/^anomaly on /.test(raw)) return "로그 오류가 평소보다 급증함";
        if ((m = raw.match(/^(\d+) configuration changes within one hour/))) return `1시간 동안 설정이 ${m[1]}번 바뀜`;
        if (opsLogReading(raw)) return opsLogReading(raw)[0];
        if ((m = raw.match(/^(\S+) is ([\d.]+), usually ([\d.]+)/))) return `${metric(m[1])} ${m[2]} (평소 ${m[3]})`;
        if ((m = raw.match(/^(\S+) reaches ([\d.]+)% in (\d+) hours?/))) return `약 ${m[3]}시간 뒤 ${metric(m[1])} ${m[2]}% 도달 예상`;
        if ((m = raw.match(/^Resilience score (\d+) of 100/))) return `복원력 점수 100점 중 ${m[1]}점`;
        if ((m = raw.match(/^(\d+) of (\d+) verdicts would be different now/))) return `지난 판정 ${m[2]}건을 다시 확인해 ${m[1]}건이 달라짐`;
        if (raw === "the_cloud_provider_no_longer_reports_it") return "Azure가 더 이상 이 문제를 보고하지 않음";
        if (raw === "the_resource_was_deleted") return "리소스가 삭제됨";
        if (raw === "reported_by_the_cloud_provider") return "Azure가 보고한 문제";
        if (raw === "the_policy_check_now_passes") return "정책 점검을 이제 통과함";
        if (raw === "resolved") return "해결됨";
        if (/^hil\./.test(pt.action_kind)) return "";
        const said = fdaiAgentSentence(raw);
        if (said) return said[typeof window !== "undefined" && window.fdaiV1I18n?.isEn?.() ? 1 : 0];
        return raw ? opsReasonKo(raw) || raw : "";
      }

      function ovPointRule(pt) {
        return pt.rule_id && !ovIsSignalPoint(pt) ? opsRuleNameKo(pt.rule_id) || ovHumanize.ruleId(pt.rule_id) : "";
      }

      /** The resource a record is about: its own fields, then the trace, then the key of the audit row. */
      function ovPointTarget(pt, extras) {
        const refs = [pt.resource_ref, extras?.trace?.target_resource_ref];
        for (const raw of [...refs, extras?.row?.idempotency_key, pt.reason]) {
          // An Azure name may hold spaces. Only in free text does a space end the reference.
          const ref = String(raw || "").match(refs.includes(raw) ? /scope-[0-9a-f]+(?:\/[^|:]+)?/i : /scope-[0-9a-f]+(?:\/[^\s|:]+)?/i)?.[0].trim();
          if (!ref) continue;
          const parts = ref.split("/");
          if (parts.length === 1) return { ref, name: ovWholeSubscriptionKo(ref), type: "subscription", group: "" };
          const at = parts.indexOf("providers");
          return {
            ref,
            name: parts[parts.length - 1],
            type: at > 0 ? parts.slice(at + 1).filter((_part, i) => i === 0 || i % 2 === 1).join("/") : "resource-group",
            group: parts[1] === "resource-group" && at > 0 ? parts[2] : "",
          };
        }
        return null;
      }

      function ovPointTitle(pt) {
        // Without a recorded rule or reason nothing follows the colon.
        return ovPointTitleText(pt).replace(/:\s*$/, "");
      }

      function ovPointTitleText(pt) {
        const why = ovPointReason(pt);
        const rule = ovPointRule(pt);
        const what = rule || why;
        const agent = ovPointAgent(pt);
        const name = String(pt.resource_name || "").trim();
        switch (pt.action_kind) {
          case "agent.event": return "로그 오류 신호를 받음";
          case "agent.drift": if (ovIsReadinessPoint(pt)) return "에이전트가 볼 수 있는 리소스 범위가 바뀜"; break;
          case "control_loop.t0_evaluate": if (what) return `${what}: 확인 필요로 판정`; break;
          case "control_loop.compliant": return `문제 해소: ${what}`;
          case "agent.prospective-lineage": return `예상 결과 기록: ${what}`;
          case "agent.action_run.planned": return `조치 계획: ${what}`;
          case "agent.action_run.awaiting_approval": return `승인 요청: ${what}`;
          case "agent.action_run.recommended": return `권장 조치: ${what}`;
          case "agent.action_run.superseded": return `조치 취소: ${what}`;
          case "agent.context-index": return `사례 종료: ${what}`;
          case "agent.chaos-experiment": return `장애 시험 제안: ${what}`;
          case "agent.rollback":
            return pt.action_type ? `되돌릴 방법 확인: ${ovHumanize.remediationAction(pt.action_type)}` : "되돌릴 방법 확인";
          case "agent.handoff-escalation":
            return agent ? `${agent} 에이전트 상태를 사람에게 알림` : `사람에게 알림: ${what || "운영 알림"}`;
          case "agent.agent-health": return agent ? `${agent} 에이전트 상태가 바뀜` : "에이전트 상태가 바뀜";
          case "agent.state-snapshot": return "전체 운영 현황을 저장함";
          case "measurement.control_loop.v1": return "정책 규칙 점검을 실행함";
          case "agent.issue": return `확인할 일 등록: ${what || "운영 기록"}`;
          case "agent.action_run.recorded": return `실행하지 않고 기록: ${what || "조치"}`;
          case "agent.action_run.expired": return `조치 만료: ${what || "조치"}`;
          case "hil.requested": return `승인 요청: ${what || "조치"}`;
          case "hil.approved": return `승인됨: ${what || "조치"}`;
          case "hil.rejected": return `반려됨: ${what || "조치"}`;
          case "hil.timeout": return `승인 기한 지남: ${what || "조치"}`;
          case "pantheon.deliberation.sealed": return "에이전트들이 논의한 결과를 저장함";
          case "incident.open": return `장애 등록: ${OV_ALERT_RULE_KO[pt.rule_id] || what || "확인 필요"}`;
          case "incident.transition":
            return `장애 ${pt.reason === "resolved" ? "해결" : "상태 변경"}: ${OV_ALERT_RULE_KO[pt.rule_id] || rule || "확인 필요"}`;
          case "inventory.upsert": return name ? `${name} 정보 갱신` : "리소스 정보 갱신";
          case "inventory.delete": return name ? `${name} 삭제됨` : "리소스 삭제됨";
          case "sse.live_pulse": return "실시간 연결 상태 확인";
          default: break;
        }
        if (what && OV_POINT_KIND[pt.action_kind]) return what;
        const type = pt.resource_type ? ovHumanize.resourceType(pt.resource_type) : "";
        return `${type || name || "운영 리소스"}: ${ovHumanize.action(pt.action_kind || "audit.record")}`;
      }

      function ovPointBadge(pt) {
        const kind = ovIsReadinessPoint(pt) ? "관측 범위 변화" : OV_POINT_KIND[pt.action_kind]?.[0] || ovHumanize.action(pt.action_kind || "audit.record");
        return ["critical", "high", "medium"].includes(pt.severity) ? `${kind} · 심각도 ${OV_SEVERITY_WORD[pt.severity]}` : kind;
      }

      /** First sentence of the drawer: what this record means, and what it does not mean. */
      function ovPointLead(pt, extras) {
        const undo = String(extras?.row?.idempotency_key || "").split(":").pop();
        const steps = Number(extras?.trace?.span_total) || 0;
        const agent = ovPointAgent(pt);
        switch (pt.action_kind) {
          case "agent.event":
            if (steps === 1) return "Azure 로그에서 오류 신호를 받아 기록했습니다. 이 신호로 이어진 이상 판정이나 알림은 없습니다.";
            if (steps > 1) return "Azure 로그에서 오류 신호를 받아 기록했습니다. 이 신호는 아래처럼 이어서 처리되었습니다.";
            return "Azure 로그에서 오류 신호를 받아 기록했습니다.";
          case "agent.drift":
            return ovIsReadinessPoint(pt)
              ? "에이전트가 충분히 관측할 수 있는 리소스가 달라져 다시 기록했습니다. Azure 설정이 바뀌었다는 뜻이 아닙니다."
              : "짧은 시간에 설정이 여러 번 바뀌어 확인 대상으로 남겼습니다.";
          case "agent.anomaly": return "평소와 다른 움직임을 찾았습니다. 장애가 확인된 것은 아닙니다.";
          case "control_loop.t0_evaluate": return "받은 신호를 정해진 기준으로 판정했습니다. 규칙 위반이 아니라 신호에 대한 판정입니다.";
          case "control_loop.compliant": return "이전에 찾은 문제가 더 이상 확인되지 않아 해소로 기록했습니다.";
          case "agent.prospective-lineage": return "조치하기 전에 예상 결과를 먼저 적어 둔 기록입니다. 나중에 실제 결과와 비교하는 데 씁니다.";
          case "agent.action_run.planned": return "문제를 고칠 조치 계획을 만들었습니다. 계획만 세운 단계입니다.";
          case "agent.rollback":
            if (undo === "prepared") return "조치하기 전에 원래대로 되돌릴 방법을 준비했습니다. 실제로 되돌린 것은 아닙니다.";
            if (undo === "unavailable") return "이 조치는 원래대로 되돌릴 방법이 없다고 기록했습니다.";
            return "조치를 원래대로 되돌릴 방법에 대한 기록입니다.";
          case "agent.action_run.recommended":
            return "문제를 고칠 방법을 권장 조치로 남겼습니다. 리소스는 바꾸지 않았습니다.";
          case "agent.action_run.awaiting_approval":
            return pt.mode === "shadow"
              ? "조치 전에 사람에게 승인을 요청했습니다. 관찰 전용이라 승인해도 리소스는 바뀌지 않습니다."
              : "조치 전에 사람에게 승인을 요청했습니다.";
          case "agent.action_run.superseded": return "조치할 이유가 사라져 계획한 조치를 취소했습니다.";
          case "agent.context-index": return "처리가 끝난 사례를 닫고, 나중에 참고하도록 보관했습니다.";
          case "agent.handoff-escalation": return "사람이 알아야 할 일로 판단해 콘솔과 설정된 알림 채널로 넘겼습니다.";
          case "agent.agent-health":
            return agent
              ? `${agent} 에이전트가 평소만큼 처리하는지 점검한 결과가 달라졌습니다. Azure 리소스의 문제가 아닙니다.`
              : "에이전트가 평소만큼 처리하는지 점검한 결과가 달라졌습니다. Azure 리소스의 문제가 아닙니다.";
          case "agent.state-snapshot": return "한 시간마다 리소스 수, 열린 위반, 진행 중인 조치 수를 저장하는 정기 기록입니다.";
          case "agent.resilience-score": return "이 리소스가 장애에서 스스로 회복할 수 있는 정도를 점수로 계산했습니다.";
          case "agent.chaos-experiment": return "복원력 점수가 낮아 장애 시험을 제안했습니다. 시험을 실행한 것은 아닙니다.";
          case "agent.capacity-forecast": return "지금 추세가 이어질 때의 예상입니다. 아직 한도에 닿은 것은 아닙니다.";
          case "agent.verdict": return "지난 판정을 현재 기준으로 다시 확인한 자체 점검입니다.";
          case "measurement.control_loop.v1": return "정책 규칙 전체를 정기적으로 점검한 실행 기록입니다.";
          case "inventory.upsert": return "리소스 정보를 Azure에서 다시 읽어 저장했습니다. 문제가 생겼다는 뜻이 아닙니다.";
          case "inventory.delete": return "Azure에서 이 리소스가 더 이상 보이지 않아 삭제된 것으로 기록했습니다.";
          case "agent.cost-anomaly": return "평소와 다른 비용을 찾았습니다.";
          case "agent.capacity-graduation-recommendation": return "비용에 비해 사용량이 적어 용량을 줄일 수 있는지 검토했습니다.";
          case "agent.issue": return "이어서 확인할 일로 등록했습니다.";
          case "agent.action_run.recorded": return "이 조치는 실행하지 않고 기록만 했습니다.";
          case "agent.action_run.expired": return "정해진 시간 안에 승인이 없어 조치를 끝냈습니다.";
          case "hil.requested": return "담당자의 승인이 필요해 요청을 올렸습니다.";
          case "hil.approved": return "담당자가 이 조치를 승인했습니다.";
          case "hil.rejected": return "담당자가 이 조치를 반려했습니다.";
          case "hil.timeout": return "정해진 시간 안에 승인이 없어 요청이 끝났습니다.";
          case "pantheon.deliberation.sealed": return "에이전트들이 함께 검토한 결과를 나중에 고칠 수 없게 저장했습니다.";
          case "incident.open": return "장애로 등록했습니다.";
          case "incident.transition": return "장애 상태를 바꾸어 기록했습니다.";
          case "sse.live_pulse": return "콘솔이 실시간 연결을 확인한 기록입니다. 새로운 문제가 없다는 뜻입니다.";
          default: return "";
        }
      }

      /** Records of the same kind about the same thing, newest first. */
      function ovPointRepeats(pt, points) {
        const same = pt.action_kind === "inventory.upsert" ? (p) => p.resource_ref === pt.resource_ref
          : /^anomaly on /.test(String(pt.reason || "")) ? (p) => p.reason === pt.reason
            : pt.correlation_id && !ovIsSystemStream(pt) ? (p) => p.correlation_id === pt.correlation_id : null;
        if (!same) return [];
        return points.filter((p) => p.action_kind === pt.action_kind && same(p)).sort((a, b) => b.recorded_epoch_ms - a.recorded_epoch_ms);
      }

      /** Whether the problem of this flow is over now, by its latest judgement. */
      function ovPointSolved(pt, extras, points) {
        if (/^incident\./.test(pt.action_kind)) {
          const last = points.filter((p) => p.correlation_id === pt.correlation_id && p.action_kind === "incident.transition")
            .sort((a, b) => b.seq - a.seq)[0];
          return last?.reason === "resolved";
        }
        const verdict = (extras?.trace?.spans || []).filter((s) => /^control_loop\.(?:t0_evaluate|compliant)$/.test(s.kind)).pop();
        return verdict?.kind === "control_loop.compliant";
      }

      /** At most eight steps of a flow around the open one, and how many are left out on each side. */
      function ovFlowWindow(spans, seq) {
        const at = Math.max(0, spans.findIndex((s) => s.audit_seq === seq));
        const from = spans.length > 8 ? Math.min(Math.max(0, at - 4), spans.length - 8) : 0;
        const part = spans.slice(from, from + 8);
        return { part, before: from, after: spans.length - from - part.length };
      }

      /** What a person can do next: one sentence and up to three links, the first one primary. */
      function ovPointNext(pt, extras, points) {
        const target = ovPointTarget(pt, extras);
        const rule = pt.rule_id && !ovIsSignalPoint(pt) ? { label: "고치는 방법 보기", href: ruleFixHref(pt.rule_id) } : null;
        const done = ovPointSolved(pt, extras, points);
        const reason = String(pt.reason || "");
        const links = [];
        let text = "";
        if (/^(?:agent\.action_run\.awaiting_approval|hil\.requested)$/.test(pt.action_kind) && !done) {
          const queue = extras?.queue;
          const own = queue?.items.find((i) => i.correlation_id === pt.correlation_id && i.status === "pending" && !i.expired);
          if (own) {
            text = "승인 화면에서 내용을 확인하고 승인하거나 거절하세요.";
            links.push({ label: "승인 요청 열기", href: ovBuildItemUrl("hil-queue", own.approval_id) });
          } else if (queue && queue.items.length >= (queue.total_count ?? 0)) {
            text = "이미 처리된 승인 요청입니다. 여기서 할 일은 없습니다.";
          } else if (extras && !ovPanelOff("hil-queue")) {
            text = "승인 요청 화면에서 이 요청의 현재 상태를 확인하세요.";
            links.push({ label: "승인 요청 화면 열기", href: "/operations/hil-queue" });
          }
        } else if (/^incident\./.test(pt.action_kind)) {
          text = done ? "이 장애는 해결되었습니다. 할 일은 없습니다." : "장애 화면에서 현재 상태와 조치를 확인하세요.";
          links.push({ label: "장애 상세 열기", href: ovBuildItemUrl("incidents", pt.deep_link_item) });
        } else if (done) {
          text = pt.action_kind === "control_loop.compliant" ? "해소된 문제입니다. 할 일은 없습니다." : "이 문제는 이후 해소되었습니다. 할 일은 없습니다.";
        } else if (rule && extras?.trace) {
          text = "의도한 설정인지 먼저 확인하세요. 아니라면 고치는 방법을 보고 바꾸세요.";
          links.push(rule);
        } else if (pt.action_kind === "agent.capacity-forecast") {
          text = target ? "실제로 늘고 있는지 리소스 상태에서 확인하세요." : "원본 기록에서 자세한 내용을 확인하세요.";
        } else if (!["critical", "high", "medium"].includes(pt.severity)) {
          text = "참고용 기록입니다. 지금 할 일은 없습니다.";
        } else if (!target || target.type === "subscription" || pt.action_kind === "inventory.delete") {
          text = "원본 기록에서 자세한 내용을 확인하세요.";
          if (pt.source_table === "audit_log") links.push({ label: "원본 기록 보기", href: ovBuildItemUrl("audit", pt.id) });
        } else if (/^anomaly on /.test(reason)) {
          text = "리소스 상태와 최근 오류 로그를 확인하세요.";
        } else if (/configuration changes/.test(reason)) {
          text = "의도한 변경인지 리소스 상태에서 확인하세요.";
        } else {
          text = "리소스 상태에서 자세한 내용을 확인하세요.";
        }
        if (target && target.type !== "subscription" && pt.action_kind !== "inventory.delete") {
          links.push({ label: "리소스 상태 보기", href: ovBuildItemUrl("resources", target.name) });
        }
        if (rule && !links.includes(rule)) links.push(rule);
        if (pt.source_table === "audit_log" && !links.some((l) => l.label === "원본 기록 보기")) links.push({ label: "원본 기록 보기", href: ovBuildItemUrl("audit", pt.id) });
        return { text, links: links.slice(0, 3) };
      }
      // </ov-point-text>

      /** Rows of the hover card: only what helps to decide whether to open the point. */
      function ovPointTipRows(pt) {
        const rows = [];
        const violation = ovIsViolationPoint(pt) && !ovIsSignalPoint(pt);
        const target = ovPointTarget(pt);
        const type = pt.resource_type && !/^(?:observability|inventory|governance|telemetry)\./.test(pt.resource_type) ? ovHumanize.resourceType(pt.resource_type) : "";
        if (target) rows.push({ k: "대상", v: target.name });
        else if (type) rows.push({ k: "대상 종류", v: type });
        const why = ovPointReason(pt);
        if (why && (violation || !ovPointTitle(pt).includes(why))) rows.push({ k: "이유", v: why });
        rows.push({ k: "구분", v: violation ? `규칙 위반 · 심각도 ${OV_SEVERITY_WORD[pt.severity] || "정보"}` : ovPointBadge(pt) });
        rows.push({ k: "시각", v: ovHumanize.timestamp(pt.recorded_epoch_ms) });
        return rows;
      }

      /** Trace, own audit row and, for an approval request, the queue. A part that cannot be read is null. */
      async function readPointExtras(pt, signal) {
        const id = String(pt.correlation_id || "");
        if (!id) return {};
        const query = encodeURIComponent(id);
        const wantsQueue = /^(?:agent\.action_run\.awaiting_approval|hil\.requested)$/.test(pt.action_kind) && !ovPanelOff("hil-queue");
        const [trace, audit, queue] = await Promise.all([
          fetchDrawerLazyJson(`/api/v1/evidence/trace?correlation_id=${query}`, signal),
          fetchDrawerLazyJson(`/api/v1/evidence/audit?q=${query}&limit=100`, signal),
          wantsQueue ? fetchDrawerLazyJson("/api/v1/operations/hil-queue?limit=100", signal) : null,
        ].map((read) => Promise.resolve(read).catch(() => null)));
        return {
          trace: trace?.correlation_id === id ? trace : null,
          row: (audit?.items || []).find((row) => row.seq === pt.seq) || null,
          queue: Array.isArray(queue?.items) ? queue : null,
        };
      }

      /** Steps of the flow a point belongs to. Records that only repeat are a count, not steps. */
      function ovPointFlow(pt, extras, points) {
        const spans = extras?.trace?.spans || [];
        if (spans.length < 2) return {};
        const total = Number(extras.trace.span_total) || spans.length;
        if (new Set(spans.map((s) => s.kind)).size === 1) {
          return { facts: [[ovTx("같은 기록", "Same records"), ovTx(`지금까지 ${total.toLocaleString()}번`, `${total.toLocaleString()} so far`)]] };
        }
        const { part, before, after } = ovFlowWindow(spans, pt.seq);
        const gap = (n, ko, en) => (n ? [{ title: ovTx(`${ko} ${n}개`, `${n} ${en}`) }] : []);
        return {
          flow: [
            ...gap(before, "앞 단계", "earlier steps"),
            ...part.map((step) => {
              const other = step.audit_seq === pt.seq ? null : points.find((p) => p.seq === step.audit_seq);
              return {
                title: OV_POINT_KIND[step.kind]?.[1] || ovHumanize.action(step.kind),
                text: step.actor_label,
                time: ovHumanize.localClock(step.epoch_ms),
                current: step.audit_seq === pt.seq,
                onOpen: other ? () => ovScatterGl.openPoint(other) : null,
              };
            }),
            ...gap(after + Math.max(0, total - spans.length), "뒤 단계", "later steps"),
          ],
        };
      }

      const ovTraceLink = (pt, extras) => ((extras?.trace?.spans || []).length > 1
        ? [{ label: ovTx("실행 추적 전체 보기", "See the whole trace"), href: ovBuildItemUrl("trace", pt.correlation_id) }] : []);

      const ovPointRefs = (pt) => [
        [ovTx("추적 ID", "Trace ID"), pt.correlation_id],
        [ovTx("승인 요청 ID", "Approval request ID"), pt.approval_id],
        [ovTx("규칙 ID", "Rule ID"), pt.rule_id],
        [ovTx("운영 이력 번호", "Record number"), pt.seq != null ? `#${pt.seq}` : ""],
      ].filter(([, value]) => value);

      /** A point that records a rule violation: the same drawer as the violation, with its steps. */
      function ovViolationPointView(pt, points) {
        const build = (target) => {
          const finding = ovFindingFromPoint(target ? { ...pt, resource_ref: target.ref, resource_name: target.name, resource_type: target.type } : pt);
          // Without a resource on the point, only the same flow is known to be the same resource.
          const same = pt.resource_ref ? (p) => ovRefKey(p.resource_ref) === ovRefKey(pt.resource_ref) : (p) => p.correlation_id === pt.correlation_id;
          const detections = points.filter((p) => ovIsViolationPoint(p) && p.rule_id === pt.rule_id && same(p))
            .sort((x, y) => Number(y.recorded_epoch_ms || 0) - Number(x.recorded_epoch_ms || 0))
            .map((p) => ovHumanize.localClock(p.recorded_epoch_ms));
          return ovFindingView({ ...finding, correlation_id: pt.correlation_id, observation_class: "finding" }, { detections });
        };
        const first = build(null);
        return {
          title: first.title,
          refs: ovPointRefs(pt),
          pending: [ovTx("대상과 처리 과정", "Affected resource and steps")],
          load: async (signal) => {
            const extras = await readPointExtras(pt, signal);
            const { load, pending, refs, ...view } = build(pt.resource_ref ? null : ovPointTarget(pt, extras));
            const more = load ? await load(signal) : {};
            const next = ovPointSolved(pt, extras, points)
              ? { text: ovTx("이 문제는 이후 해소되었습니다. 할 일은 없습니다.", "This problem was cleared later. There is nothing to do."), links: (more.next || view.next).links }
              : more.next || view.next;
            return {
              ...view, ...more,
              next: { ...next, links: [...next.links, ...ovTraceLink(pt, extras)] },
              facts: [...view.facts, ...(ovPointFlow(pt, extras, points).facts || [])],
              flow: ovPointFlow(pt, extras, points).flow,
            };
          },
        };
      }

      function ovPointView(pt, points) {
        const why = ovPointReason(pt);
        const repeats = ovPointRepeats(pt, points);
        const facts = [
          [pt.action_kind === "control_loop.compliant" ? ovTx("관련 규칙", "Rule") : ovTx("어긴 규칙", "Rule"), ovPointRule(pt)],
          [pt.action_kind === "incident.transition" ? ovTx("바뀐 상태", "New state") : ovTx("이유", "Reason"), ovPointTitle(pt).includes(why) ? "" : why],
          [ovTx("제안한 조치", "Suggested fix"), pt.action_type ? ovHumanize.remediationAction(pt.action_type) : ""],
          [ovTx("이 구간에서 반복", "Repeated in this range"), repeats.length > 1 ? ovTx(`${repeats.length}번 (처음 ${ovWhenKo(repeats[repeats.length - 1].recorded_epoch_ms)})`, `${repeats.length} times (first ${ovWhenKo(repeats[repeats.length - 1].recorded_epoch_ms)})`) : ""],
        ].filter(([, value]) => value);
        const rest = (extras) => {
          const target = ovPointTarget(pt, extras);
          const steps = ovPointFlow(pt, extras, points);
          const next = ovPointNext(pt, extras, points);
          const lost = !target && pt.correlation_id && !ovIsSystemStream(pt);
          return {
            summary: ovPointLead(pt, extras),
            targets: target ? [{ name: target.name, type: target.type, ref: target.ref }] : [],
            facts: [...facts, ...(steps.facts || []), ...(lost ? [[ovTx("대상", "Affected"), ovTx("이 기록에는 대상 리소스가 남아 있지 않습니다.", "This record names no resource.")]] : [])],
            flow: steps.flow,
            next: { ...next, links: [...next.links, ...ovTraceLink(pt, extras)] },
          };
        };
        if (!pt.correlation_id) return { ...rest({}), refs: ovPointRefs(pt) };
        return {
          summary: ovPointLead(pt, null),
          refs: ovPointRefs(pt),
          pending: [ovTx("대상과 처리 과정", "Affected resource and steps")],
          load: async (signal) => rest(await readPointExtras(pt, signal)),
        };
      }
