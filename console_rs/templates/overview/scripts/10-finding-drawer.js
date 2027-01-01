// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- INCIDENT AND CHART POINT DRAWER ---------------- */
      // <ov-finding-text>
      const OV_VERTICAL_KO = {
        resilience: "복원력",
        change_safety: "변경 안전",
        cost_governance: "비용 거버넌스",
      };

      /** Alert rules that open an incident. Their recorded sentence is English only. Same names as in shared/incident-text.js. */
      const OV_ALERT_RULE_KO = {
        "fdai.alert.attack_stage_chain": "권한 획득 뒤 로그 삭제와 키 조회",
        "fdai.alert.resource_health_outage": "Azure 쪽 문제로 리소스 중단",
      };

      /** What is wrong, or "" when neither a rule nor a sentence was recorded. */
      function ovFindingProblemKo(finding) {
        const ruleId = String(finding?.rule_id || "").trim();
        if (OV_ALERT_RULE_KO[ruleId]) return OV_ALERT_RULE_KO[ruleId];
        const ruleName = opsRuleNameKo(ruleId);
        if (ruleName) return /취약점$/.test(ruleName) ? ruleName : `${ruleName} 미준수`;
        const policy = ruleId.match(/^azure-policy\.([0-9a-f-]+)$/i);
        if (policy) {
          const known = AZURE_POLICY_DEF_KO[policy[1].toLowerCase()];
          return known ? opsUnmetPolicyKo(known) : `Azure Policy (${policy[1].slice(0, 8)}) 미준수`;
        }
        const sentence = String(finding?.statement || "").trim();
        // The rule list carries only the id, which is the Defender sentence in another form.
        const assessment = ruleId.match(/^defender\.assessment\.(.+)$/i);
        const said = sentence || (assessment ? assessment[1].replace(/-/g, " ") : "");
        if (said) return opsPostureTitleKo(said) || said.charAt(0).toUpperCase() + said.slice(1);
        return ruleId ? opsUnmetPolicyKo(ovHumanize.ruleId(ruleId)) : "";
      }

      /** An incident that records something that happened, such as an outage, and not a setting that breaks a rule. */
      function ovIsEventIncident(finding) {
        return finding?.observation_class === "incident"
          && (finding.rule_id ? /^fdai\.alert\./.test(finding.rule_id) : Boolean(finding.statement));
      }

      /** A target that is a whole subscription, by its name when the name is known. */
      function ovWholeSubscriptionKo(ref) {
        const name = typeof window === "undefined" ? "" : window.fdaiSubscriptionName?.(ref);
        return name ? `${name} 구독 전체` : "Azure 구독 전체";
      }

      /** Where it is wrong, or "" when no target was recorded. */
      function ovFindingTargetKo(finding) {
        const count = Number(finding?.affected_count) || 0;
        const name = finding?.affected_resource || finding?.affected_names?.[0];
        if (count > 1) return name ? `${name} 외 ${(count - 1).toLocaleString("ko-KR")}개` : `리소스 ${count}개`;
        if (finding?.affected_resource) return String(finding.affected_resource);
        return finding?.resource_type === "subscription" ? ovWholeSubscriptionKo(finding.target_ref) : "";
      }

      function ovFindingTitleKo(finding) {
        const unknown = finding?.observation_class === "finding" ? "내용이 기록되지 않은 발견 사항" : "내용이 기록되지 않은 장애";
        return [ovFindingProblemKo(finding) || unknown, ovFindingTargetKo(finding)]
          .filter(Boolean)
          .join(" · ");
      }

      function ovIsClosedIncident(item) {
        return /^(?:resolved|closed)$/i.test(String(item?.raw_status || "").trim());
      }

      function ovIncidentStatusKo(item) {
        const raw = String(item?.raw_status || "").trim().toLowerCase();
        return !raw || raw === "open" || raw === "opened" ? "미해결" : String(item.status || "").trim() || "미해결";
      }

      /** Catalog text for people: no code marks, no evaluation snapshot, no remediation template ID. */
      function ovCleanRuleText(raw) {
        return String(raw || "")
          .replace(/\s*\[(?:실제 운영 평가 현황|Live evaluation):[\s\S]*$/, "")
          .replace(/`/g, "")
          .replace(/^Use remediate\.[\w-]+ to (\w)/, (_whole, first) => first.toUpperCase())
          .replace(/^(?:HIL 승인을 거치는\s+)?remediate\.[\w.-]+(?:\s*(?:교정\s*)?(?:템플릿|조치))?(?:을|를)?\s*(?:통해|로)\s*/, "")
          .replace(/\s+/g, " ")
          .trim();
      }

      /** One resource has one key, whether the reference starts with `resource:` or not. */
      function ovRefKey(raw) {
        return String(raw || "").trim().toLowerCase().replace(/^resource:/, "").replace(/\/+$/, "");
      }

      /** Trace ID of a fix request. Two resources that break the same rule never share one. */
      function ovFixCorrelationId(finding) {
        let hash = 0x811c9dc5;
        for (const char of ovRefKey(finding.target_ref)) hash = Math.imul(hash ^ char.codePointAt(0), 0x01000193) >>> 0;
        const rule = String(finding.rule_id).replace(/[^A-Za-z0-9_-]+/g, "-").slice(0, 100);
        return `finding-${rule}-${hash.toString(16).padStart(8, "0")}`;
      }

      /**
       * Splits the violated samples of a rule by the open target. `targetViolates` is null when the
       * samples are not the whole list, because then a missing target proves nothing.
       */
      function ovSameRuleViolations(outcomes, targetRef) {
        const samples = (Array.isArray(outcomes?.sample_violated_resources) ? outcomes.sample_violated_resources : [])
          .map((ref) => String(ref || "")).filter(Boolean);
        const violated = Number(outcomes?.violated) || 0;
        const want = ovRefKey(targetRef);
        const others = samples.filter((ref) => ovRefKey(ref) !== want);
        const complete = samples.length >= violated;
        const found = Boolean(want) && others.length < samples.length;
        return { others, violated, complete, targetViolates: found ? true : (complete && want ? false : null) };
      }

      const OV_APPROVAL_DONE = /^(?:approved?|approved_ready_to_execute|reject(?:ed)?|den(?:y|ied)|expired|executed|resolved|completed|cancelled|closed)$/i;

      /** The approval requests for this rule and target, and the one that still waits. */
      const ovOwnRequests = (queue, finding) => (Array.isArray(queue?.items) ? queue.items : []).filter((item) => finding?.rule_id && finding?.target_ref
        && String(item.rule_id || "") === finding.rule_id && ovRefKey(item.target_resource_ref) === ovRefKey(finding.target_ref));
      const ovWaitingRequest = (queue, finding) => ovOwnRequests(queue, finding)
        .find((item) => item.expired !== true && !OV_APPROVAL_DONE.test(String(item.status || "").trim())) || null;

      /**
       * State of the approval request for this rule and target: "pending", "closed" when every
       * request is already decided, "none", or "" when unknown.
       */
      function ovApprovalState(queue, finding) {
        const items = Array.isArray(queue?.items) ? queue.items : null;
        if (!items || !finding?.rule_id || !finding?.target_ref) return "";
        if (ovWaitingRequest(queue, finding)) return "pending";
        if (items.length < (Number(queue.total_count ?? queue.count) || 0)) return "";
        return ovOwnRequests(queue, finding).length ? "closed" : "none";
      }

      /** A chart point that records a rule violation, not an inventory change or a measurement. */
      function ovIsViolationPoint(pt) {
        return Boolean(pt && pt.rule_id && pt.reason)
          && pt.action_kind === "control_loop.t0_evaluate"
          && !/^(?:resolved|compliant|abstain)/i.test(String(pt.reason));
      }

      function ovFindingFromPoint(pt) {
        const name = String(pt.resource_name || "").trim();
        return {
          rule_id: pt.rule_id,
          reason: pt.reason,
          target_ref: pt.resource_ref || "",
          affected_resource: name,
          affected_count: name ? 1 : null,
          resource_type: pt.resource_type || "",
          resource_group: extractRgFromArmPath(pt.resource_ref),
          mode: pt.mode || "",
        };
      }
      // </ov-finding-text>

      function ovWhenKo(value) {
        return ovHumanize.timestamp(value).replace(/(\d{1,2}:\d{2}):\d{2}$/, "$1");
      }

      function ovIncidentBadgeKo(item) {
        return [item.raw_severity ? ovHumanize.severity(item.raw_severity) : "", ovIncidentStatusKo(item)].filter(Boolean).join(" · ");
      }

      /** Drawer attributes shared by the work list and the table row of one incident. */
      function ovIncidentDrawerAttrs(item) {
        const itemId = String(item.deep_link_item || item.id || "");
        const area = OV_VERTICAL_KO[String(item.raw_vertical || "").replace(/-/g, "_")] || "운영";
        const hasContent = Boolean(ovFindingProblemKo(item));
        return {
          title: ovFindingTitleKo(item),
          badge: ovIncidentBadgeKo(item),
          tone: item.tone || "sre",
          meta: `${ovWhenKo(item.observed_at)} 감지 · ${area}`,
          facts: "",
          tech: ovFormatKv([
            ["추적 ID", itemId],
            ["규칙 ID", item.rule_id],
            ["판단", item.decided_by ? ovHumanize.actor(item.decided_by) : ""],
            ["실행 추적 기록", item.history_count ? `${item.history_count}건` : ""],
            ["기록된 원문", item.statement],
          ]),
          body: ovFindingLeadKo(item),
          itemId,
          href: hasContent ? ovBuildItemUrl("incidents", itemId) : ovBuildItemUrl("trace", itemId),
          hrefLabel: hasContent ? "장애 상세 열기" : "실행 추적 열기",
        };
      }

      function ovPair(pair) {
        const i18n = window.fdaiV1I18n;
        return typeof i18n?.t === "function" ? i18n.t(pair[0], pair[1]) : pair[0];
      }

      /** Title, first sentence and next step of a sign, from the alert that recorded it. */
      function ovSignText(item) {
        const read = opsReadAlert(item.alert);
        const title = read.title ? ovPair(read.title) : read.recordedTitle || ovPair(["내용이 기록되지 않은 알림", "Alert without recorded details"]);
        const where = read.target ? ovPair(read.target) : "";
        return {
          title: [title, where].filter(Boolean).join(" · "),
          lead: read.summary ? ovPair(read.summary) : title,
          next: ovPair(read.next),
          target: where,
          facts: read.facts.map(([label, value]) => [ovPair(label), ovPair(value)]),
        };
      }

      /** Drawer attributes of a classified row, or null for an analyzer row. */
      function ovObservationDrawerAttrs(item) {
        if (item.deep_link_panel === "incidents") return ovIncidentDrawerAttrs(item);
        const itemId = String(item.deep_link_item || item.id || "");
        const attrs = { badge: item.badge_label, tone: item.tone, meta: `${ovWhenKo(item.observed_at)} 감지 · ${item.category}`, facts: "", itemId };
        if (item.alert) {
          const text = ovSignText(item);
          return {
            ...attrs, title: text.title, body: text.lead, tech: ovFormatKv([["알림 ID", itemId]]),
            href: ovBuildItemUrl("alert-quality", itemId), hrefLabel: "알림 화면에서 판단하기",
          };
        }
        if (item.observation_class !== "finding") return null;
        return {
          ...attrs, title: ovFindingTitleKo(item), body: ovFindingLeadKo(item), tech: ovFormatKv([["규칙 ID", itemId], ["기록된 원문", item.statement]]),
          href: ovBuildItemUrl("rules", itemId), hrefLabel: "위반 규칙 열기",
        };
      }

      /** A sign: what was seen, that no harm is confirmed, and where a person decides. */
      function ovSignView(item) {
        const text = ovSignText(item);
        const same = Number(item.same_kind_count) || 1;
        const id = String(item.deep_link_item || item.id || "");
        return {
          title: text.title,
          summary: [text.lead, item.observation_class === "security_sign"
            ? ovTx("침해가 확인된 것은 아니므로 보안 사고로 등록하지 않았습니다.", "No compromise is confirmed, so it is not a security incident.")
            : ovTx("서비스 영향이 확인된 것은 아니므로 장애로 등록하지 않았습니다.", "No service impact is confirmed, so it is not an incident.")],
          targets: text.target ? [{ name: text.target, ref: item.alert?.resource || "" }] : [],
          next: {
            steps: [text.next, ovTx("아는 일이면 확인 처리하고, 문제이면 장애로 등록하세요.", "If you know about it, acknowledge it. If it is a problem, register an incident.")],
            links: [{ label: ovTx("알림 화면에서 판단하기", "Decide on the alert screen"), href: ovBuildItemUrl("alert-quality", id) }],
          },
          facts: [...text.facts, ...(same > 1 ? [[ovTx("같은 종류의 열린 알림", "Open alerts of the same kind"), ovAmount(same, "alert")]] : [])],
          refs: [[ovTx("알림 ID", "Alert ID"), id]],
        };
      }

      /** Asks for approval to fix one finding. The request changes no resource. */
      function ovFixRequest(finding, action) {
        const box = createEl("div", "ov-fix-request");
        const button = createEl("button", "cs-btn cs-btn-sm", ovTx("조치 승인 요청", "Request approval to fix"));
        button.type = "button";
        const state = createEl("p", "ov-dr-text is-soft");
        state.setAttribute("role", "status");
        button.addEventListener("click", async () => {
          button.disabled = true;
          const title = ovFindingTitleKo({ ...finding, affected_count: 1 });
          const res = await window.fdaiV1Live?.fetchJson?.("/api/v1/operations/incidents/hil-request", {
            method: "POST",
            headers: { "Content-Type": "application/json", Accept: "application/json" },
            body: JSON.stringify({
              correlation_id: ovFixCorrelationId(finding),
              action_type: action,
              target_resource_ref: finding.target_ref,
              title,
              severity: finding.raw_severity || "medium",
              rule_id: finding.rule_id,
              mode: "shadow",
              dry_run_summary: "사전 점검을 아직 실행하지 않았습니다.",
              reason: `대시보드에서 요청: ${title}`,
            }),
          });
          const recorded = res?.ok && res.data?.recorded === true;
          button.disabled = recorded;
          state.textContent = recorded
            ? ovTx("승인 요청을 등록했습니다.", "The approval request is registered.")
            : res?.data?.error === "action_not_executable"
            ? ovTx("FDAI가 이 리소스에 실행할 수 없는 조치입니다. 위 방법으로 직접 고치세요.", "FDAI cannot carry out this fix on this resource. Fix it yourself as described above.")
            : ovTx("요청을 등록하지 못했습니다. 권한과 연결 상태를 확인하세요.", "The request was not registered. Check your permission and the connection.");
          const url = String(res?.data?.hil_url || "");
          if (!recorded || !url.startsWith("/operations/hil-queue")) return;
          const link = createEl("a", "cs-btn cs-btn-sm", ovTx("승인 요청 열기", "Open the approval request"));
          link.href = url;
          link.setAttribute("data-action-surface", "navigate");
          button.replaceWith(link);
        });
        box.append(button, state);
        return box;
      }

      function ovFindingLeadKo(finding) {
        const problem = ovFindingProblemKo(finding);
        const target = ovFindingTargetKo(finding);
        const found = opsReasonKo(finding.reason) || problem;
        if (found) return target ? `${target}에서 확인된 문제: ${found}.` : `확인된 문제: ${found}.`;
        const severity = finding.raw_severity ? `심각도 ${ovHumanize.severity(finding.raw_severity)} ` : "";
        return target
          ? `${target}에 ${severity}장애가 등록되었지만, 위반 내용이 기록되지 않았습니다.`
          : `${severity}장애가 등록되었지만, 위반 규칙과 대상이 기록되지 않았습니다.`;
      }

      /** Rule catalog text in the current language. "" when only another language is recorded. */
      function ovRuleTextFor(ko, en) {
        const i18n = window.fdaiV1I18n;
        const text = ovCleanRuleText(ko);
        if (!i18n?.isEn?.()) return text;
        const translated = i18n.t(text, ovCleanRuleText(en));
        return /[가-힣]/.test(translated) ? "" : translated;
      }

      /**
       * An incident, a finding, or a chart point that records a violation. Every value that was not
       * recorded is named as missing. `detections` are the times of the same violation in the chart.
       */
      function ovFindingView(finding, { detections = [] } = {}) {
        const problem = ovFindingProblemKo(finding);
        const ruleId = String(finding.rule_id || "").trim();
        const isEvent = ovIsEventIncident(finding);
        const evidence = isEvent && opsAlertEvidence(ruleId);
        const isRule = Boolean(ruleId) && !isEvent;
        const isCatalogRule = isRule && !/^(?:azure-policy|defender)\./i.test(ruleId);
        const closed = ovIsClosedIncident(finding);
        const isIncident = finding.deep_link_panel === "incidents" || finding.observation_class === "incident";
        const needsApproval = !closed && !isEvent && !ovPanelOff("hil-queue") && (String(finding.gate_route || "").toLowerCase() === "hil" || (!isIncident && isCatalogRule));
        const known = isRule ? ovRuleProblem(ruleId) : null;
        const cve = finding.is_vulnerability ? ruleId.match(/cve-\d{4}-\d+/i)?.[0].toUpperCase() : "";
        const software = cve ? String(finding.statement || "").match(/^Update (\S.*)$/)?.[1] : "";
        const id = String(finding.deep_link_item || finding.id || "");
        const targetRef = String(finding.target_ref || "");
        const count = Number(finding.affected_count) || 0;
        const reason = opsReasonKo(finding.reason);

        const fixLink = cve ? { label: ovTx("취약점과 수정 버전 보기", "See the vulnerability and its fix"), href: ovBuildItemUrl("vulnerability-risk", "", { q: cve }) } : isRule ? { label: ovTx("고치는 방법 보기", "See how to fix it"), href: ruleFixHref(ruleId) } : null;
        const incidentLink = isIncident ? { label: closed ? ovTx("장애 상세 열기", "Open the incident") : ovTx("이 장애 대응하기", "Handle this incident"), href: ovBuildItemUrl("incidents", id) } : null;
        const nextOf = ({ fix = known?.todo || "", gone = false, request = null } = {}) => {
          if (closed) return { text: ovTx("해결된 장애입니다. 할 일은 없습니다.", "This incident is resolved. Nothing needs to be done."), links: [incidentLink, fixLink].filter(Boolean) };
          if (!problem) return {
            text: ovTx("어떻게 등록됐는지 실행 추적에서 확인하세요.", "See in the trace how it was registered."),
            links: [{ label: ovTx("실행 추적 열기", "Open the trace"), href: ovBuildItemUrl("trace", id) }, incidentLink].filter(Boolean),
          };
          const ask = request ? { label: ovTx("승인 요청 열기", "Open the approval request"), href: ovBuildItemUrl("hil-queue", request.approval_id || request.correlation_id || "") } : null;
          const steps = isEvent
            ? [evidence ? ovPair(evidence[2]) : ovTx("대상 리소스의 최근 변경과 상태를 확인하세요.", "Check the recent changes and the state of the resource.")]
            : cve ? [software ? ovTx(`${software} 패키지를 수정된 버전으로 업데이트하세요.`, `Update the package ${software} to a fixed version.`) : ovTx("취약한 소프트웨어를 수정된 버전으로 업데이트하세요.", "Update the affected software to a fixed version.")]
            : ask ? [ovTx("기다리는 승인 요청이 있습니다. 내용을 확인하고 승인하거나 거절하세요.", "An approval request is waiting. Read it, then approve or reject.")]
              : [gone ? ovTx("이미 고쳐졌는지 먼저 확인하세요.", "First check whether it is already fixed.") : /^missing_required_tag/i.test(String(finding.reason || "")) ? "" : ovTx("의도한 설정인지 먼저 확인하세요.", "First check whether this setting is intended."), fix];
          return { steps: steps.filter(Boolean), links: [ask, incidentLink, fixLink].filter(Boolean) };
        };

        const names = [finding.affected_resource, ...(Array.isArray(finding.affected_names) ? finding.affected_names : [])].filter(Boolean);
        const shown = [...new Map(names.map((name) => [String(name).toLowerCase(), String(name)])).values()].slice(0, Math.max(1, count));
        const first = shown[0] || (targetRef ? targetRef.split("/").pop() : "");
        const targets = targetRef || first ? [first, ...shown.slice(1)].map((name, i) => ({
          name, type: finding.resource_type, icon: i ? "" : finding.icon, ref: i ? "" : targetRef,
          href: i ? ovBuildItemUrl("resources", "", { q: name }) : undefined,
        })) : [];

        const lead = evidence ? ovPair(evidence[1]) : cve ? ovTx(`${ovFindingTargetKo(finding) || "리소스"}에서 알려진 취약점을 찾았습니다.`, `A known vulnerability was found on ${first || "a resource"}.`) : known ? `${known.why}.`.replace(/\.\.$/, ".") : ovFindingLeadKo(finding);
        return {
          ...(problem ? { title: known?.title || problem } : {}),
          summary: [closed ? ovTx("이 장애는 해결되어 종료되었습니다.", "This incident is resolved and closed.") : "", lead,
            isIncident ? "" : cve ? ovTx("악용된 흔적이 확인된 것은 아닙니다.", "There is no sign that it was exploited.") : ovTx("설정이 규칙에 맞지 않는다는 뜻이며, 장애가 난 것은 아닙니다.", "The setting does not follow a rule. It is not an incident.")].filter(Boolean),
          targets,
          next: nextOf(),
          facts: [
            [ovTx("대상", "Affected"), targets.length ? "" : ovTx("대상 리소스가 기록되지 않았습니다.", "No affected resource was recorded.")],
            [ovTx("영향 대상", "Affected resources"), count > Math.max(1, shown.length) ? ovTx(`${count.toLocaleString()}개`, count.toLocaleString()) : ""],
            [ovTx("어긴 규칙", "Rule"), isRule && !cve ? opsRuleNameKo(ruleId) || problem.replace(/ 미준수$/, "") : ""],
            [ovTx("이유", "Reason"), reason],
            [ovTx("장애 번호", "Incident number"), finding.incident_number],
            [ovTx("이 구간에서 감지", "Detected in this range"), detections.length > 1 ? ovTx(`${detections.length}번 (${detections.slice(0, 3).join(", ")}${detections.length > 3 ? " …" : ""})`, `${detections.length} times (${detections.slice(0, 3).join(", ")}${detections.length > 3 ? " …" : ""})`) : ""],
            [ovTx("FDAI가 하는 일", "What FDAI does"), String(finding.mode || "").toLowerCase() === "shadow" ? ovTx("지켜보기만 하고 설정을 바꾸지 않음", "Watches only and changes nothing") : ""],
          ].filter(([, value]) => value),
          refs: [
            [ovTx("추적 ID", "Trace ID"), isIncident ? id : finding.correlation_id],
            [ovTx("규칙 ID", "Rule ID"), ruleId],
            [ovTx("판단", "Decided by"), finding.decided_by ? ovHumanize.actor(finding.decided_by) : ""],
            [ovTx("기록된 원문", "Recorded text"), finding.statement],
          ].filter(([, value]) => value),
          ...(isCatalogRule || needsApproval ? {
            pending: [ovTx("같은 규칙의 점검 결과", "Result of this rule")],
            load: async (signal) => {
              const [ruleData, queue] = await Promise.all([
                isCatalogRule ? fetchDrawerLazyJson(`/api/v1/governance/rules?q=${encodeURIComponent(ruleId)}&limit=3`, signal) : null,
                needsApproval ? fetchDrawerLazyJson("/api/v1/operations/hil-queue?limit=100", signal) : null,
              ]);
              const rule = (Array.isArray(ruleData?.items) ? ruleData.items : []).find((r) => String(r.rule_id || r.id || "") === ruleId);
              const approval = ovApprovalState(queue, finding);
              const outcomes = rule?.baseline_outcomes?.evaluated === true ? rule.baseline_outcomes : null;
              const peers = ovSameRuleViolations(outcomes, targetRef);
              const gone = Boolean(outcomes) && peers.targetViolates === false;
              const action = String(rule?.remediation_action || rule?.remediates || "").trim();
              const canAsk = !isIncident && targetRef && action && (approval === "none" || approval === "closed");
              const violated = Number(outcomes?.violated) || 0;
              const held = Number(outcomes?.abstained) || 0;
              return {
                next: nextOf({ gone, request: ovWaitingRequest(queue, finding), fix: known?.todo || (rule ? ovRuleTextFor(rule.recommended_config_ko, rule.recommended_config_en) : "") }),
                sections: [
                  canAsk ? { title: ovTx("승인받아 고치기", "Fix it with approval"), text: ovTx("승인 요청만 등록하고, 승인 전에는 리소스를 바꾸지 않습니다.", "This only registers a request. Nothing changes before the approval."), node: ovFixRequest(finding, action) } : null,
                  isCatalogRule ? {
                    title: ovTx("같은 규칙의 점검 결과", "Result of this rule"),
                    text: [
                      outcomes ? ovTx(`점검한 리소스 ${(Number(outcomes.total_evaluated) || 0).toLocaleString()}개 중 ${violated.toLocaleString()}개가 이 규칙에 맞지 않습니다.`, `${violated.toLocaleString()} of ${(Number(outcomes.total_evaluated) || 0).toLocaleString()} checked resources do not follow this rule.`) : ovTx("이 규칙의 점검 결과는 아직 없습니다.", "There is no result for this rule yet."),
                      held ? ovTx(`${held.toLocaleString()}개는 정보가 부족해 판단하지 않았습니다.`, `${held.toLocaleString()} were not judged because information is missing.`) : "",
                      gone ? ovTx("이 대상은 최근 점검의 위반 목록에 없습니다.", "The latest check does not list this resource.") : "",
                    ].filter(Boolean).join(" "),
                    list: peers.others.slice(0, 3).map((ref) => ({ name: ref.split("/").pop(), type: finding.resource_type, ref, href: ovBuildItemUrl("resources", "", { q: ref.split("/").pop() }) })),
                  } : null,
                ].filter(Boolean),
              };
            },
          } : {}),
        };
      }

      (() => {
        const tr = (s) => (window.fdaiV1I18n?.translate ? window.fdaiV1I18n.translate(s) : s);
        const catalog = {
          "내용이 기록되지 않은 장애": "Incident without recorded details",
          "내용이 기록되지 않은 발견 사항": "Finding without recorded details",
          "발견 사항": "Finding",
          "발견 사항 · 취약점": "Finding · Vulnerability",
          "취약점": "Vulnerability",
          "기준 미준수": "Rule not met",
          "미분류": "Unrated",
          "보안 의심 징후": "Suspicious sign",
          "이상 징후": "Anomaly",
          "의심 징후 · 확인 필요": "Suspicious · Needs a check",
          "이상 징후 · 확인 필요": "Anomaly · Needs a check",
          "보안 인시던트": "Security incident",
          "알림 ID": "Alert ID",
          "알림 화면에서 판단하기": "Decide on the alert page",
          "같은 종류의 열린 알림": "Open alerts of the same kind",
          "서비스 영향이 확인된 것은 아니므로 장애로 등록하지 않았습니다.": "No service impact is confirmed, so it is not an incident.",
          "조치 승인 요청": "Request approval to fix",
          "이유를 5자 이상 적어 주세요.": "Give the reason in at least 5 characters.",
          "승인 요청 보기": "View the request",
          "FDAI가 이 리소스에 실행할 수 없는 조치입니다. 위 방법으로 직접 고치세요.": "FDAI cannot carry out this fix on this resource. Fix it yourself as described above.",
          "요청을 등록하지 못했습니다. 권한과 연결 상태를 확인하세요.": "The request was not recorded. Check your permission and the connection.",
          "Azure 구독 전체": "Whole Azure subscription",
          "요약": "Summary",
          "위반 내용": "Violation",
          "Azure 구독": "Azure subscription",
          "지켜보기만 함": "Only watched",
          "기록된 원문": "Recorded text",
          "규칙 보기": "View rule",
          "보류": "On hold",
          "영향 대상": "Affected resources",
          "리소스 관계": "Resource relations",
          "지금 할 일": "What to do now",
          "추적 정보": "Trace details",
          "추적 ID": "Trace ID",
          "실행 추적 기록": "Trace records",
          "실행 추적 열기": "Open trace",
          "장애 상세 열기": "Open incident",
          "위반 규칙 열기": "Open rule",
          "장애가 등록되었지만, 위반 규칙과 대상이 기록되지 않았습니다.": "An incident was recorded, but not the violated rule or the target.",
          "이 장애는 해결되어 종료되었습니다.": "This incident is resolved and closed.",
          "이미 고쳐졌는지 먼저 확인": "First check if this is already fixed",
          "의도한 설정인지 먼저 확인": "First check if this setting is intended",
        };
        const rules = [
          [/^확인 필요 ([\d,]+)건 · 정상 ([\d,]+)건$/, (_, open, fine) => `${open} to check · ${fine} fine`],
          [/^의심 징후 ([\d,]+|미측정)건 · 발견 사항 ([\d,]+|미측정)건$/, (_, signs, findings) => `${tr(signs)} suspicious · ${tr(findings)} findings`],
          [/^([\d,]+)건 \(취약점 ([\d,]+)건 포함\)$/, (_, n, vulnerable) => `${n} (${vulnerable} vulnerabilities)`],
          [/^(취약점|기준 미준수|보안 인시던트|장애) · (긴급|높음|보통|낮음|미분류)$/, (_, kind, rating) => `${kind === "장애" ? "Incident" : tr(kind)} · ${tr(rating)}`],
          [/^(보안 인시던트|장애) · (.+) · 기록 ([\d,]+)건$/, (_, kind, area, n) => `${kind === "장애" ? "Incident" : tr(kind)} · ${tr(area)} · ${n} records`],
          [/^승인 요청 대상: (.+)$/, (_, target) => `Approval target: ${target}`],
          [/^최근 감지 · (.+)$/, (_, what) => `Latest: ${tr(what)}`],
          [/^상세 내용 · (INC-\d+)$/, (_, num) => `${tr("상세 내용")} · ${num}`],
          [/^(.+) (미준수|비활성화|미적용|미설정|감지|완료) · (리소스 [\d,]+개|[^·]+ 구독 전체|[^\s가-힣]+)$/, (_, what, end, target) => `${tr(`${what} ${end}`)} · ${tr(target)}`],
          [/^(?!Azure 구독 전체$)([^·:]+) 구독 전체$/, (_, name) => `the whole subscription ${name}`],
          [/^내용이 기록되지 않은 장애 · (.+)$/, (_, target) => `Incident without recorded details · ${tr(target)}`],
          [/^([^\s가-힣]+) · (.+ \d{1,2}:\d{2}) 감지$/, (_, num, when) => `${num} · Detected ${tr(when)}`],
          [/^리소스 ([\d,]+)개$/, (_, n) => `${n} resources`],
          [/^([가-힣]+) · (미해결|규칙 위반)$/, (_, sev, state) => `${tr(sev)} · ${state === "미해결" ? "Open" : "Rule violation"}`],
          [/^(.+ \d{1,2}:\d{2}) 감지 · (.+)$/, (_, when, area) => `Detected ${tr(when)} · ${tr(area)}`],
          [/^(.+)에서 확인된 문제: (.+)\.$/, (_, target, what) => `Problem found on ${tr(target)}: ${tr(what)}.`],
          [/^확인된 문제: (.+)\.$/, (_, what) => `Problem found: ${tr(what)}.`],
          [/^(.+)에 심각도 (.+) 장애가 등록되었지만, 위반 내용이 기록되지 않았습니다\.$/, (_, target, sev) => `An incident with severity ${tr(sev)} was recorded for ${tr(target)}, but not what was violated.`],
          [/^(.+)에 장애가 등록되었지만, 위반 내용이 기록되지 않았습니다\.$/, (_, target) => `An incident was recorded for ${tr(target)}, but not what was violated.`],
          [/^심각도 (.+) 장애가 등록되었지만, 위반 규칙과 대상이 기록되지 않았습니다\.$/, (_, sev) => `An incident with severity ${tr(sev)} was recorded, but not the violated rule or the target.`],
          [/^차트 구간에서 (\d+)번 감지됨 \((.+)\)$/, (_, n, times) => `Detected ${n} times in the chart range (${times})`],
          [/^이 규칙으로 평가한 리소스 ([\d,]+)개$/, (_, n) => `Resources evaluated by this rule: ${n}`],
          [/^같은 규칙을 위반한 다른 리소스 ([\d,]+)개$/, (_, n) => `Other resources that violate this rule: ${n}`],
          [/^같은 규칙을 위반한 다른 리소스 \(전체 위반 ([\d,]+)개 중 일부\)$/, (_, n) => `Other resources that violate this rule (some of ${n})`],
        ];
        const i18n = window.fdaiV1I18n;
        if (typeof i18n?.registerCatalog === "function") i18n.registerCatalog(catalog);
        else (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(catalog);
        if (typeof i18n?.registerRules === "function") i18n.registerRules(rules, true);
        else (window.__FDAI_I18N_DOMAIN_RULES__ = window.__FDAI_I18N_DOMAIN_RULES__ || []).push(rules);
      })();
