
      /* ---------------- INCIDENT AND CHART POINT DRAWER ---------------- */
      // <ov-finding-text>
      const OV_VERTICAL_KO = {
        resilience: "복원력",
        change_safety: "변경 안전",
        cost_governance: "비용 거버넌스",
      };

      /** What is wrong, or "" when neither a rule nor a sentence was recorded. */
      function ovFindingProblemKo(finding) {
        const ruleId = String(finding?.rule_id || "").trim();
        const ruleName = opsRuleNameKo(ruleId);
        if (ruleName) return `${ruleName} 미준수`;
        const policy = ruleId.match(/^azure-policy\.([0-9a-f-]+)$/i);
        if (policy) {
          const known = AZURE_POLICY_DEF_KO[policy[1].toLowerCase()];
          return known ? opsUnmetPolicyKo(known) : `Azure Policy (${policy[1].slice(0, 8)}) 미준수`;
        }
        const sentence = String(finding?.statement || "").trim();
        if (sentence) return opsPostureTitleKo(sentence) || sentence;
        return ruleId ? opsUnmetPolicyKo(ovHumanize.ruleId(ruleId)) : "";
      }

      /** Where it is wrong, or "" when no target was recorded. */
      function ovFindingTargetKo(finding) {
        const count = Number(finding?.affected_count) || 0;
        if (count > 1) return `리소스 ${count}개`;
        if (finding?.affected_resource) return String(finding.affected_resource);
        return finding?.resource_type === "subscription" ? "Azure 구독 전체" : "";
      }

      function ovFindingTitleKo(finding) {
        return [ovFindingProblemKo(finding) || "내용이 기록되지 않은 장애", ovFindingTargetKo(finding)]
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

      /**
       * State of the approval request for this rule and target: "pending", "closed" when every
       * request is already decided, "none", or "" when unknown.
       */
      function ovApprovalState(queue, finding) {
        const items = Array.isArray(queue?.items) ? queue.items : null;
        if (!items || !finding?.rule_id || !finding?.target_ref) return "";
        const own = items.filter((item) => String(item.rule_id || "") === finding.rule_id
          && ovRefKey(item.target_resource_ref) === ovRefKey(finding.target_ref));
        if (own.some((item) => item.expired !== true && !OV_APPROVAL_DONE.test(String(item.status || "").trim()))) return "pending";
        if (items.length < (Number(queue.total_count ?? queue.count) || 0)) return "";
        return own.length ? "closed" : "none";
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

      /** Drawer attributes shared by the "latest" chip and the table row of one incident. */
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
          ]),
          body: ovFindingLeadKo(item),
          itemId,
          href: hasContent ? ovBuildItemUrl("incidents", itemId) : ovBuildItemUrl("trace", itemId),
          hrefLabel: hasContent ? "장애 상세 열기" : "실행 추적 열기",
        };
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

      function drSentence(host, text) {
        if (!text) return null;
        if (host.childNodes.length) host.appendChild(document.createTextNode(" "));
        return host.appendChild(createEl("span", "", text));
      }

      /** One open incident in a list of another drawer. */
      function drIncidentItem(item) {
        return drItemLink({
          icon: item.icon,
          title: ovFindingTitleKo(item),
          sub: [item.incident_number, `${ovWhenKo(item.observed_at)} 감지`].filter(Boolean).join(" · "),
          badge: ovIncidentBadgeKo(item),
          tone: item.tone || "sre",
          href: ovBuildItemUrl("incidents", item.deep_link_item || item.id || ""),
        });
      }

      function drTargetItem(ref, facts) {
        const segments = String(ref || "").split("/").filter(Boolean);
        const parsed = drParentChildName(ref, facts.name || segments[segments.length - 1]);
        const typeKo = facts.type ? ovHumanize.resourceType(facts.type) : "";
        const isSubscription = facts.type === "subscription";
        return drItemLink({
          icon: facts.icon || window.fdaiResolveAzureIcon(facts.type || "", parsed.name),
          parentPrefix: parsed.parent,
          title: isSubscription ? "Azure 구독 전체" : parsed.name,
          sub: [isSubscription ? "" : typeKo, facts.group || extractRgFromArmPath(ref)].filter(Boolean).join(" · "),
          href: isSubscription ? "/overview/resources" : ovBuildItemUrl("resources", "", { q: parsed.name }),
        });
      }

      /**
       * Body of an incident or of a chart point that records a violation: summary, violation,
       * affected resources, next step. Every value that was not recorded is named as missing.
       */
      async function mountFindingDrawer(rich, finding, opts) {
        const { reqId, signal, detections, moreHref } = opts;
        const problem = ovFindingProblemKo(finding);
        const ruleId = String(finding.rule_id || "").trim();
        const ruleName = opsRuleNameKo(ruleId) || problem.replace(/ 미준수$/, "");
        const isCatalogRule = Boolean(ruleId) && !/^(?:azure-policy|defender)\./i.test(ruleId);
        const closed = ovIsClosedIncident(finding);
        const needsApproval = !closed && String(finding.gate_route || "").toLowerCase() === "hil";

        const bodyEl = document.getElementById("fdaiDrawerBody");
        if (bodyEl) bodyEl.hidden = true;

        const sSummary = drSection("요약");
        const summary = createEl("p", "ov-dr-text");
        if (closed) drSentence(summary, "이 장애는 해결되어 종료되었습니다.");
        drSentence(summary, ovFindingLeadKo(finding));
        const ruleSlot = summary.appendChild(createEl("span"));
        if (needsApproval) drSentence(summary, "설정을 바꾸려면 사람의 승인이 필요합니다.");
        const approvalSlot = summary.appendChild(createEl("span"));
        sSummary.appendChild(summary);
        rich.appendChild(sSummary);

        const sViolation = drSection("위반 내용", "", {
          dotColor: "var(--sig-sec)",
          moreHref: isCatalogRule ? ovBuildItemUrl("rules", ruleId) : "",
          moreLabel: "규칙 보기",
        });
        const statsSlot = createEl("div", "ov-dr-finding-stats");
        if (ruleId) {
          sViolation.appendChild(createEl("p", "ov-dr-text is-strong", ruleName));
          const reasonKo = opsReasonKo(finding.reason);
          if (reasonKo) sViolation.appendChild(createEl("p", "ov-dr-text is-soft", reasonKo));
          // The headline is our wording, so the recorded sentence stays readable next to it.
          const recorded = String(finding.statement || "").trim();
          if (recorded && recorded !== ruleName) sViolation.appendChild(createEl("p", "ov-dr-text is-soft", `기록된 원문: ${recorded}`));
        } else {
          if (problem) sViolation.appendChild(createEl("p", "ov-dr-text is-strong", problem));
          sViolation.appendChild(drState(createEl("div", "ov-dr-loading", "위반 규칙은 수집되지 않았습니다."), "unavailable"));
        }
        if (Array.isArray(detections) && detections.length > 1) {
          sViolation.appendChild(createEl("p", "ov-dr-text is-soft", `차트 구간에서 ${detections.length}번 감지됨 (${detections.slice(0, 3).join(", ")}${detections.length > 3 ? " …" : ""})`));
        }
        if (isCatalogRule) statsSlot.appendChild(drLoading("준수 현황을 불러오는 중"));
        sViolation.appendChild(statsSlot);
        rich.appendChild(sViolation);

        const targetRef = String(finding.target_ref || "");
        const count = Number(finding.affected_count) || 0;
        const sTarget = drSection("영향 대상", "", {
          countText: count ? `${fmtNum(count)}개` : "",
          moreHref: targetRef && finding.affected_resource ? ovBuildItemUrl("ontology", targetRef) : "",
          moreLabel: "리소스 관계",
        });
        const sameRuleSlot = createEl("div", "ov-dr-finding-peers");
        if (targetRef) {
          const list = createEl("div", "ov-dr-list");
          list.appendChild(drTargetItem(targetRef, {
            name: finding.affected_resource, type: finding.resource_type, group: finding.resource_group, icon: finding.icon,
          }));
          const more = (Array.isArray(finding.affected_names) ? finding.affected_names : [])
            .filter((name) => String(name).toLowerCase() !== String(finding.affected_resource || "").toLowerCase());
          const shown = count > 1 ? more.slice(0, 2) : [];
          shown.forEach((name) => list.appendChild(drTargetItem("", { name, type: finding.resource_type })));
          const rest = count - 1 - shown.length;
          if (rest > 0) {
            const restRow = createEl(moreHref ? "a" : "div", "ov-dr-more-row", `외 ${fmtNum(rest)}개`);
            if (moreHref) {
              restRow.href = moreHref;
              restRow.setAttribute("data-action-surface", "navigate");
            }
            list.appendChild(restRow);
          }
          sTarget.appendChild(list);
        } else {
          sTarget.appendChild(drState(createEl("div", "ov-dr-loading", "대상 리소스는 수집되지 않았습니다."), "unavailable"));
        }
        sTarget.appendChild(sameRuleSlot);
        rich.appendChild(sTarget);

        const sNext = drSection("지금 할 일");
        const steps = createEl("ul", "ov-dr-steps");
        let checkStep = null;
        const isTagRule = /^missing_required_tag/i.test(String(finding.reason || ""));
        if (problem && !isTagRule) checkStep = steps.appendChild(createEl("li", "", "의도한 설정인지 먼저 확인"));
        const fixStep = steps.appendChild(createEl("li", "", problem
          ? "장애 상세에서 조치 계획 확인"
          : "실행 추적에서 이 장애가 등록된 과정 확인"));
        if (problem && !moreHref) fixStep.textContent = "규칙 화면에서 권장 설정 확인";
        sNext.appendChild(steps);
        if (String(finding.mode || "").toLowerCase() === "shadow") {
          sNext.appendChild(drBoundaryNote("관찰 전용: FDAI가 설정을 직접 바꾸지 않습니다."));
        }
        if (!closed) rich.appendChild(sNext);

        rich.ovKeepFooterJump = true;
        mountRichDrawerSlot(rich, false);

        const [ruleData, queue] = await Promise.all([
          isCatalogRule ? fetchDrawerLazyJson(`/api/v1/governance/rules?q=${encodeURIComponent(ruleId)}&limit=3`, signal) : null,
          needsApproval ? fetchDrawerLazyJson("/api/v1/operations/hil-queue?limit=100", signal) : null,
        ]);
        if (reqId !== drawerRichReqSeq) return;

        const approval = ovApprovalState(queue, finding);
        if (approval) {
          approvalSlot.append(" ", createEl("span", "", approval === "pending"
            ? "승인을 기다리는 요청이 있습니다."
            : approval === "closed"
            ? "이 대상의 이전 승인 요청은 이미 끝났습니다. 지금 기다리는 요청은 없습니다."
            : "이 대상에 대한 승인 요청은 아직 없습니다."));
        }
        if (!isCatalogRule) return;

        const rule = (Array.isArray(ruleData?.items) ? ruleData.items : []).find((r) => String(r.rule_id || r.id || "") === ruleId);
        const outcomes = rule?.baseline_outcomes;
        const should = rule ? ovRuleTextFor(rule.description_ko, rule.description_en) : "";
        if (should) ruleSlot.append(" ", createEl("span", "", should));
        const fix = rule ? ovRuleTextFor(rule.recommended_config_ko, rule.recommended_config_en) : "";
        if (fix) fixStep.textContent = fix;

        if (!outcomes || outcomes.evaluated !== true) {
          statsSlot.replaceChildren(drState(createEl("div", "ov-dr-loading", "이 규칙의 준수 현황은 수집되지 않았습니다."), "unavailable"));
          return;
        }
        const total = Number(outcomes.total_evaluated) || 0;
        const cells = [
          ["위반", Number(outcomes.violated) || 0, "var(--sig-sec)"],
          ["준수", Number(outcomes.compliant) || 0, "var(--sig-live)"],
          ["보류", Number(outcomes.abstained) || 0, "var(--cs-text-soft)"],
        ];
        const strip = drKpiStrip(
          cells.map(([label, value, dotColor], idx) => ({ label, value: fmtNum(value), dotColor, tone: idx === 0 && value > 0 ? "alert" : "" })),
          cells.map(([, value, color]) => ({ pct: (value / Math.max(1, total)) * 100, color }))
        );
        statsSlot.replaceChildren(
          createEl("p", "ov-dr-text is-soft", `이 규칙으로 평가한 리소스 ${fmtNum(total)}개`),
          ...Array.from(strip.childNodes)
        );

        const peers = ovSameRuleViolations(outcomes, targetRef);
        if (peers.targetViolates === false) {
          if (checkStep) checkStep.textContent = "이미 고쳐졌는지 먼저 확인";
          statsSlot.appendChild(drState(createEl("div", "ov-dr-loading", "최근 평가에서는 이 대상이 위반 목록에 없습니다."), "info"));
        }
        if (peers.others.length) {
          const shownPeers = peers.others.slice(0, 3);
          const list = createEl("div", "ov-dr-list");
          shownPeers.forEach((ref) => list.appendChild(drTargetItem(ref, { type: finding.resource_type })));
          sameRuleSlot.append(
            createEl("p", "ov-dr-text is-soft", peers.complete
              ? `같은 규칙을 위반한 다른 리소스 ${fmtNum(peers.others.length)}개`
              : `같은 규칙을 위반한 다른 리소스 (전체 위반 ${fmtNum(peers.violated)}개 중 일부)`),
            list
          );
        }
      }

      (() => {
        const tr = (s) => (window.fdaiV1I18n?.translate ? window.fdaiV1I18n.translate(s) : s);
        const catalog = {
          "내용이 기록되지 않은 장애": "Incident without recorded details",
          "Azure 구독 전체": "Whole Azure subscription",
          "요약": "Summary",
          "위반 내용": "Violation",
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
          "이 규칙의 준수 현황은 수집되지 않았습니다.": "Compliance for this rule was not collected.",
          "준수 현황을 불러오는 중": "Loading compliance",
          "위반 규칙은 수집되지 않았습니다.": "The violated rule was not collected.",
          "대상 리소스는 수집되지 않았습니다.": "The affected resource was not collected.",
          "설정을 바꾸려면 사람의 승인이 필요합니다.": "A person must approve any change to the setting.",
          "승인을 기다리는 요청이 있습니다.": "A request is waiting for approval.",
          "이 대상의 이전 승인 요청은 이미 끝났습니다. 지금 기다리는 요청은 없습니다.": "The earlier approval request for this target is already closed. No request is waiting now.",
          "장애가 등록되었지만, 위반 규칙과 대상이 기록되지 않았습니다.": "An incident was recorded, but not the violated rule or the target.",
          "이 장애는 해결되어 종료되었습니다.": "This incident is resolved and closed.",
          "이 대상에 대한 승인 요청은 아직 없습니다.": "There is no approval request for this target yet.",
          "최근 평가에서는 이 대상이 위반 목록에 없습니다.": "The latest evaluation does not list this target as a violation.",
          "이미 고쳐졌는지 먼저 확인": "First check if this is already fixed",
          "의도한 설정인지 먼저 확인": "First check if this setting is intended",
          "장애 상세에서 조치 계획 확인": "See the fix plan in the incident details",
          "규칙 화면에서 권장 설정 확인": "See the recommended setting on the rule page",
          "실행 추적에서 이 장애가 등록된 과정 확인": "See in the trace how this incident was recorded",
          "관찰 전용: FDAI가 설정을 직접 바꾸지 않습니다.": "Observe only: FDAI does not change the setting itself.",
        };
        const rules = [
          [/^최근 감지 · (.+)$/, (_, what) => `Latest: ${tr(what)}`],
          [/^실측 상세 · (INC-\d+)$/, (_, num) => `${tr("실측 상세")} · ${num}`],
          [/^(.+) (미준수|비활성화|미적용|미설정|감지|완료) · (리소스 [\d,]+개|Azure 구독 전체|[^\s가-힣]+)$/, (_, what, end, target) => `${tr(`${what} ${end}`)} · ${tr(target)}`],
          [/^내용이 기록되지 않은 장애 · (.+)$/, (_, target) => `Incident without recorded details · ${tr(target)}`],
          [/^기록된 원문: (.+)$/, (_, text) => `Recorded text: ${text}`],
          [/^(INC-\d+) · (.+ \d{1,2}:\d{2}) 감지$/, (_, num, when) => `${num} · Detected ${tr(when)}`],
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
