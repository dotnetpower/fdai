// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- OPERATING OUTCOMES ---------------- */
      // <ov-rule-totals>
      /* Records of finished work, not verdicts on a resource. They stay in the rule table but do not
         count toward compliance. */
      const OV_NON_VERDICT_RULES = ["llm-cost:t0-deterministic-bypass", "cost-governance:analytics-run"];

      /* Totals of the rule table rows. The headline figures use these, so they always agree with the
         rows below them. `passPct` is the table's own column and leaves undecided checks out. It is null
         when nothing was decided. */
      function ovRuleTotals(rows) {
        const t = { violated: 0, compliant: 0, abstained: 0, checked: 0, rules: 0, violatedRules: 0, passPct: null };
        (Array.isArray(rows) ? rows : []).forEach((r) => {
          if (OV_NON_VERDICT_RULES.includes(String(r.id || ""))) return;
          t.rules += 1;
          if (Number(r.violated || 0) > 0) t.violatedRules += 1;
          t.violated += Number(r.violated || 0);
          t.compliant += Number(r.compliant || 0);
          t.abstained += Number(r.abstained || 0);
        });
        const decided = t.compliant + t.violated;
        t.checked = decided + t.abstained;
        if (decided > 0) t.passPct = (t.compliant / decided) * 100;
        return t;
      }
      /** Share of the decided checks that passed, or null. */
      function ovRulePass(r) {
        const decided = Number(r.compliant || 0) + Number(r.violated || 0);
        return decided > 0 ? (Number(r.compliant || 0) / decided) * 100 : null;
      }
      /** Percent with one decimal. A share below 100 never reads as 100, and one above 0 never as 0. */
      function ovPctText(v) {
        if (typeof v !== "number") return "";
        const cut = v > 99.9 && v < 100 ? 99.9 : v > 0 && v < 0.1 ? 0.1 : v;
        return `${cut.toFixed(1).replace(/\.0$/, "")}%`;
      }
      /** Result of a rule: "violated", "undecided", "passed", or "record" for finished work without a verdict. */
      function ovRuleResult(r) {
        if (OV_NON_VERDICT_RULES.includes(String(r.id || ""))) return "record";
        if (Number(r.violated || 0) > 0) return "violated";
        return Number(r.compliant || 0) > 0 ? "passed" : "undecided";
      }
      /** Resources with at least one violation, or null when a rule sent only a part of its resources. */
      function ovViolatedResources(rows) {
        const seen = new Set();
        for (const r of rows) {
          if (ovRuleResult(r) !== "violated") continue;
          const refs = r.violated_resources;
          if (!Array.isArray(refs) || refs.length < Number(r.violated)) return null;
          refs.forEach((ref) => seen.add(String(ref).replace(/^resource:/, "").toLowerCase()));
        }
        return seen.size;
      }
      /** Adds the days without a record, so that the chart keeps an even time axis. Labels are "MM/DD". */
      function ovFillDays(series, endMs) {
        const day = /^(\d{2})\/(\d{2})$/;
        if (series.length < 2 || !series.every((s) => day.test(s.label))) return series;
        // The latest such day that is not after the end. A reader ahead of UTC is in the new year first.
        const latest = endMs + 86400e3, year = new Date(latest).getUTCFullYear();
        const at = (label) => {
          const [, m, d] = label.match(day);
          const ms = Date.UTC(year, Number(m) - 1, Number(d));
          return ms > latest ? Date.UTC(year - 1, Number(m) - 1, Number(d)) : ms;
        };
        const byDay = new Map(series.map((s) => [at(s.label), s]));
        const days = [...byDay.keys()].sort((a, b) => a - b);
        const out = [];
        for (let ms = days[0]; ms <= days[days.length - 1]; ms += 86400e3) {
          const label = new Date(ms).toISOString().slice(5, 10).replace("-", "/");
          out.push(byDay.get(ms) || { label, detected: 0, alerts: 0 });
        }
        return out;
      }
      // </ov-rule-totals>

      const OV_OUT_DOMAINS = {
        sre: { ko: "SRE", en: "SRE", tone: "sre" },
        sec: { ko: "보안", en: "Security", tone: "sec" },
        cfg: { ko: "설정·변경", en: "Configuration", tone: "neutral" },
        cost: { ko: "비용", en: "Cost", tone: "live" },
      };
      const OV_OUT_WAYS = {
        observe: { ko: "관찰 전용", en: "Monitors", tone: "neutral", text: ["이 규칙은 알리기만 하고 직접 바꾸지 않습니다.", "This rule only reports. It changes nothing by itself."] },
        approval: { ko: "승인 후 조치", en: "Acts after approval", tone: "human", text: ["승인하면 FDAI가 조치합니다.", "FDAI acts after someone approves."] },
        auto: { ko: "자동 조치", en: "Acts by itself", tone: "live", text: ["FDAI가 스스로 조치합니다.", "FDAI acts by itself."] },
      };
      const OV_OUT_RESULTS = {
        violated: { ko: "위반 있음", en: "Violated" },
        undecided: { ko: "판단 못 함", en: "Undecided" },
        passed: { ko: "모두 충족", en: "All met" },
        record: { ko: "처리 기록", en: "Work records" },
      };
      const OV_OUT_PERIODS = { "1d": ["최근 1일", "Last day"], "7d": ["최근 7일", "Last 7 days"], "30d": ["최근 30일", "Last 30 days"], "90d": ["최근 90일", "Last 90 days"] };
      let ovOutResultPick = "";

      const ovOutTx = (ko, en) => window.FdaiParts.tx(ko, en);
      const ovOutCount = (n, ko, en) => ovOutTx(`${fmtNum(n)}${ko}`, `${fmtNum(n)}${en ? ` ${en}` : ""}`);
      const ovOutPeriodText = () => ovOutTx(...(OV_OUT_PERIODS[outPeriod] || OV_OUT_PERIODS["30d"]));
      const ovScopePicked = (data) => Boolean(data?.filters?.subscription && data.filters.subscription !== "all");
      /** Name of the subscription or resource group that the figures cover, as the picker shows it. */
      function ovScopeText(data) {
        if (!ovScopePicked(data)) return ovOutTx("모든 구독", "all subscriptions");
        const option = [...(globalSub?.options || [])].find((o) => o.value === data.filters.subscription);
        return option ? option.textContent.replace(/^[^:]+:\s*/, "").replace(/\s*\([^()]*\)$/, "") : ovHumanize.shortSub(data.filters.subscription);
      }
      const ovOutDomain = (r) => OV_OUT_DOMAINS[r.domain] || OV_OUT_DOMAINS.sre;
      const ovOutWay = (r) => OV_OUT_WAYS[ovRuleResult(r) === "record" ? "observe" : r.auth] || OV_OUT_WAYS.observe;
      const ovOutPeriodName = () => ({ "1d": "1d", "7d": "7d", "90d": "90d" })[outPeriod] || "30d";

      /** Plain name of a resource type in the language of the screen. */
      function ovOutType(r) {
        const ko = ovHumanize.resourceType(r.resource || r.id);
        return ovOutTx(ko, window.fdaiV1I18n?.translate?.(ko) || ko);
      }

      /** Plain name of a rule. A known rule has a text of its own in both languages. */
      function ovOutRuleName(r) {
        const id = String(r.id || "");
        const known = OPS_RULE_TEXT[id.toLowerCase().replace(/^rule:/, "")];
        if (known) return ovOutTx(...known);
        if (id === "llm-cost:t0-deterministic-bypass") return ovOutTx("AI 없이 규칙만으로 처리", "Handled by rules without AI");
        if (id === "cost-governance:analytics-run") return ovOutTx("비용 데이터 분석", "Cost data analysis");
        if (id.startsWith("control-loop:")) return ovOutTx(`${ovOutType(r)} 자동 점검`, `Automatic check: ${ovOutType(r)}`);
        if (id.startsWith("code-security:")) return ovOutTx(`코드 보안 점검${r.resource ? ` (${r.resource})` : ""}`, `Code security check${r.resource ? ` (${r.resource})` : ""}`);
        const ko = ovHumanize.clean(r.name || ovHumanize.ruleId(id));
        const translated = window.fdaiV1I18n?.translate?.(ko) || "";
        return ovOutTx(ko, translated && !/[가-힣]/.test(translated) ? translated : r.name_en || ovHumanize.ruleId(id));
      }

      /** One resource that breaks a rule, as a target of the detail panel. */
      function ovOutTarget(ref, r) {
        const id = String(ref).replace(/^resource:/, "");
        const parts = id.split("/").filter(Boolean);
        const at = parts.indexOf("resource-group");
        const name = parts[parts.length - 1] || id;
        const group = at >= 0 ? parts[at + 1] : "";
        return {
          name,
          type: ovOutType(r),
          icon: window.fdaiResolveAzureIcon?.(r.resource || "", name),
          sub: group && group !== name ? ovOutTx(`리소스 그룹 ${group}`, `Resource group ${group}`) : "",
          ref: id,
          href: ovBuildItemUrl("resources", id),
        };
      }

      function ovOutOpenRule(r, trigger) {
        const name = ovOutRuleName(r);
        const result = ovRuleResult(r);
        const way = ovOutWay(r);
        const dom = ovOutDomain(r);
        const type = ovOutType(r);
        const [checked, bad, good, open] = [r.evaluated, r.violated, r.compliant, r.abstained].map((v) => Number(v || 0));
        const refs = Array.isArray(r.violated_resources) ? r.violated_resources : [];
        const id = String(r.id || "");
        const isCode = id.startsWith("code-security:");
        const rulesLink = isCode ? { label: ovOutTx("코드 보안 열기", "Open code security"), href: r.href || ovBuildItemUrl("rules", id) }
          : result === "record" ? { label: ovOutTx("운영 규칙 열기", "Open the operating rules"), href: "/governance/rules" }
            : { label: result === "violated" ? ovOutTx("고치는 방법 보기", "See how to fix it") : ovOutTx("이 규칙 자세히 보기", "Open this rule"), href: result === "violated" ? ruleFixHref(id) : r.href || ovBuildItemUrl("rules", id) };
        const audit = { label: ovOutTx("감사 기록에서 규칙 실행 이력 확인", "Check the runs in the audit record"), href: ovBuildItemUrl("audit", id) };
        const base = {
          id,
          title: name,
          badge: result === "violated" ? { text: ovOutTx(`위반 ${fmtNum(bad)}건`, `${fmtNum(bad)} violated`), tone: dom.tone === "sec" ? "sec" : "sre" }
            : { text: ovOutTx(OV_OUT_RESULTS[result].ko, OV_OUT_RESULTS[result].en), tone: result === "passed" ? "live" : "neutral" },
          refs: [[ovOutTx("규칙 ID", "Rule ID"), id]],
          context: result === "record" ? { entity_kind: "metric" } : { entity_kind: "rule", rule_id: id },
        };
        if (result === "record") {
          const isAi = id.startsWith("llm-cost:");
          return window.FdaiParts.drawer.open({
            ...base,
            summary: isAi
              ? ovOutTx(`${ovOutPeriodText()} 동안 ${fmtNum(good)}건을 AI를 부르지 않고 규칙만으로 처리했습니다.`, `${ovOutPeriodText()}: rules handled ${fmtNum(good)} events without calling an AI model.`)
              : ovOutTx(`${ovOutPeriodText()} 동안 비용 데이터를 ${fmtNum(checked)}회 분석해 ${fmtNum(good)}회 끝냈습니다.`, `${ovOutPeriodText()}: ${fmtNum(good)} of ${fmtNum(checked)} cost analyses finished.`),
            facts: isAi
              ? [[ovOutTx("규칙으로 처리한 이벤트", "Events handled by rules"), ovOutCount(good, "건", "events")], [ovOutTx("AI 호출", "AI calls"), ovOutCount(open, "회", "calls")]]
              : [[ovOutTx("분석 실행", "Analysis runs"), ovOutCount(checked, "회", "runs")], [ovOutTx("완료", "Finished"), ovOutCount(good, "회", "runs")], [ovOutTx("끝나지 않음", "Not finished"), ovOutCount(open, "회", "runs")]],
            next: { text: ovOutTx("할 일은 없습니다.", "Nothing needs to be done."), links: [isAi ? { label: ovOutTx("AI 모델 비용 열기", "Open AI model cost"), href: "/overview/llm-cost" } : rulesLink, audit] },
          }, trigger);
        }
        return window.FdaiParts.drawer.open({
          ...base,
          summary: result === "violated"
            ? ovOutTx(`${type} ${fmtNum(checked)}개를 점검했고, ${fmtNum(bad)}개가 이 기준을 지키지 않습니다.`, `${fmtNum(bad)} of ${fmtNum(checked)} checked resources break this rule (${type}).`)
            : result === "passed"
              ? ovOutTx(`${type} ${fmtNum(checked)}개 중 이 기준을 어긴 것은 없습니다.`, `None of the ${fmtNum(checked)} checked resources breaks this rule (${type}).`)
              : ovOutTx(`${type} ${fmtNum(checked)}개를 점검했지만 지켰는지 판단하지 못했습니다.`, `${fmtNum(checked)} resources were checked, but the result could not be decided (${type}).`),
          facts: [
            [ovOutTx("영역", "Area"), ovOutTx(dom.ko, dom.en)],
            [ovOutTx("점검 대상", "Checked"), ovOutCount(checked, "개", "")],
            [ovOutTx("위반", "Violated"), ovOutCount(bad, "개", "")],
            [ovOutTx("충족", "Met"), ovOutCount(good, "개", "")],
            [ovOutTx("판단 못 함", "Undecided"), ovOutCount(open, "개", "")],
            [ovOutTx("마지막 점검", "Last check"), r.evaluated_at ? ovHumanize.timestamp(r.evaluated_at) : null, ovOutTx("점검 시각이 기록되지 않았습니다", "The time of the check was not recorded")],
          ],
          sections: result === "violated" ? [{
            title: ovOutTx("지키지 않는 리소스", "Resources that break it"),
            count: ovOutCount(bad, "개", ""),
            text: refs.length < bad ? (refs.length ? ovOutTx(`처음 ${fmtNum(refs.length)}개를 보여 줍니다.`, `The first ${fmtNum(refs.length)} are listed.`) : ovOutTx("리소스 목록이 기록되지 않았습니다.", "The resources were not recorded.")) : "",
            list: refs.map((ref) => ovOutTarget(ref, r)),
          }] : [],
          next: {
            text: result === "violated"
              ? `${ovOutTx("목록의 리소스 설정을 기준에 맞게 고치세요.", "Correct the settings of the listed resources.")} ${ovOutTx(...way.text)}`
              : result === "undecided" ? ovOutTx("규칙이 확인하는 값이 수집되는지 확인하세요. 판단하지 못한 이유는 기록되지 않았습니다.", "Check that the values this rule reads are collected. The reason was not recorded.")
                : ovOutTx("할 일은 없습니다.", "Nothing needs to be done."),
            links: [rulesLink, audit],
          },
        }, trigger);
      }

      const ovOutRuleRow = (r) => {
        const dom = ovOutDomain(r);
        return {
          name: ovOutRuleName(r),
          type: ovOutTx(dom.ko, dom.en),
          sub: ovOutTx(`점검 ${fmtNum(r.evaluated)}개 · 위반 ${fmtNum(r.violated)}개`, `${fmtNum(r.evaluated)} checked · ${fmtNum(r.violated)} violated`),
          icon: window.fdaiResolveAzureIcon?.(r.resource || "", ""),
          onOpen: (node) => ovOutOpenRule(r, node),
        };
      };
      const ovOutWorst = (rows) => rows.filter((r) => ovRuleResult(r) === "violated").sort((a, b) => Number(b.violated) - Number(a.violated));

      /* An edition without the approval queue has no page to send the reader to. */
      const ovOutAskNext = () => (ovPanelOff("hil-queue")
        ? { text: ovOutTx("승인 요청이 처리된 과정은 운영 이력에서 확인하세요.", "See in the audit record how the requests were handled."), links: [{ label: ovOutTx("운영 이력 보기", "View the audit record"), href: "/evidence/audit" }] }
        : { text: ovOutTx("답을 기다리는 요청이 있는지 확인하세요.", "Check whether a request still waits for an answer."), links: [{ label: ovOutTx("승인 요청 열기", "Open the approval requests"), href: "/operations/hil-queue" }] });

      function ovOutOpenFigure(kind, trigger) {
        const data = liveOutData || {};
        const rows = ovOutRows(data);
        const t = ovRuleTotals(rows);
        const rules = { label: ovOutTx("위반한 규칙 모두 보기", "See every violated rule"), href: "/governance/rules?tab=todo" };
        const worst = ovOutWorst(rows);
        const worstSection = worst.length ? [{ title: ovOutTx("위반이 많은 규칙", "Rules with the most violations"), count: ovOutCount(worst.length, "개", ""), list: worst.map(ovOutRuleRow) }] : [];
        const id = `outcome-kpi:${kind}:${ovOutPeriodName()}`;
        if (kind === "detected") {
          return window.FdaiParts.drawer.open({
            id,
            title: ovOutTx("확인할 위반", "Violations to check"),
            badge: { text: ovOutCount(t.violated, "건", ""), tone: t.violated ? "sre" : "live" },
            summary: t.violated
              ? ovOutTx(`규칙 ${fmtNum(t.violatedRules)}개에서 위반 ${fmtNum(t.violated)}건을 찾았습니다. 한 리소스가 여러 규칙을 어기면 각각 셉니다.`, `${fmtNum(t.violatedRules)} rules found ${fmtNum(t.violated)} violations. A resource that breaks several rules counts once for each.`)
              : ovOutTx("규칙을 어긴 리소스가 없습니다.", "No resource breaks a rule."),
            facts: Object.entries(OV_OUT_DOMAINS).map(([key, d]) => [ovOutTx(d.ko, d.en), ovOutCount(ovRuleTotals(rows.filter((r) => r.domain === key)).violated, "건", "")]),
            sections: worstSection,
            next: t.violated ? { text: ovOutTx("위반이 많은 규칙부터 열어 대상 리소스를 고치세요.", "Open the rule with the most violations and correct its resources."), links: [rules] } : null,
          }, trigger);
        }
        if (kind === "alerts") {
          const asked = data.hil_requested;
          const late = Number(data.hil_timeout || 0);
          return window.FdaiParts.drawer.open({
            id,
            title: ovOutTx("승인 요청", "Approval requests"),
            badge: { text: typeof asked === "number" ? ovOutCount(asked, "건", "") : ovOutTx("미측정", "Not measured"), tone: late ? "sre" : "neutral" },
            summary: typeof asked === "number"
              ? ovOutTx(`${ovOutPeriodText()} 동안 담당자에게 승인을 ${fmtNum(asked)}번 요청했습니다.`, `${ovOutPeriodText()}: FDAI asked for approval ${fmtNum(asked)} times.`)
              : ovOutTx("승인 요청 기록을 불러오지 못했습니다.", "The approval requests could not be read."),
            facts: [
              [ovOutTx("요청", "Requests"), typeof asked === "number" ? ovOutCount(asked, "건", "") : null],
              [ovOutTx("답 없이 기한 지남", "Expired without an answer"), typeof data.hil_timeout === "number" ? ovOutCount(late, "건", "") : null],
              [ovOutTx("이벤트 100건당 요청", "Requests per 100 events"), ovOutPer100(data)],
              [ovOutTx("실행 전 안전 심사", "Safety checks before acting"), typeof data.risk_gate_evaluations === "number" ? ovOutCount(data.risk_gate_evaluations, "건", "") : null],
            ],
            next: ovOutAskNext(),
          }, trigger);
        }
        if (kind === "precision") {
          const undecided = rows.filter((r) => ovRuleResult(r) !== "record" && Number(r.abstained || 0) > 0).sort((a, b) => Number(b.abstained) - Number(a.abstained));
          return window.FdaiParts.drawer.open({
            id,
            title: ovOutTx("기준 충족률", "Rules met"),
            badge: { text: ovPctText(t.passPct) || ovOutTx("판단 없음", "Undecided"), tone: "neutral" },
            summary: ovOutTx(`판단한 ${fmtNum(t.compliant + t.violated)}건 중 ${fmtNum(t.compliant)}건이 기준을 지켰습니다. 판단하지 못한 점검은 비율에 넣지 않습니다.`, `${fmtNum(t.compliant)} of ${fmtNum(t.compliant + t.violated)} decided checks met their rule. Undecided checks are left out.`),
            facts: [
              [ovOutTx("점검", "Checks"), ovOutCount(t.checked, "건", "")],
              [ovOutTx("충족", "Met"), ovOutCount(t.compliant, "건", "")],
              [ovOutTx("위반", "Violated"), ovOutCount(t.violated, "건", "")],
              [ovOutTx("판단 못 함", "Undecided"), ovOutCount(t.abstained, "건", "")],
            ],
            sections: [
              ...worstSection,
              ...(undecided.length ? [{ title: ovOutTx("판단하지 못한 규칙", "Rules with undecided checks"), count: ovOutCount(undecided.length, "개", ""), list: undecided.map((r) => ({ ...ovOutRuleRow(r), sub: ovOutTx(`점검 ${fmtNum(r.evaluated)}개 · 판단 못 함 ${fmtNum(r.abstained)}개`, `${fmtNum(r.evaluated)} checked · ${fmtNum(r.abstained)} undecided`) })) }] : []),
            ],
            next: t.violated || t.abstained ? { text: ovOutTx("위반이 많은 규칙부터 확인하세요.", "Start with the rules that have the most violations."), links: [rules] } : null,
          }, trigger);
        }
        const acting = rows.filter((r) => ovRuleResult(r) !== "record" && ovOutWay(r) !== OV_OUT_WAYS.observe);
        return window.FdaiParts.drawer.open({
          id,
          title: ovOutTx("조치하는 규칙", "Rules that act"),
          badge: { text: ovOutCount(acting.length, "개", ""), tone: acting.length ? "human" : "neutral" },
          summary: acting.length
            ? ovOutTx(`규칙 ${fmtNum(t.rules)}개 중 ${fmtNum(acting.length)}개가 조치까지 합니다. 나머지는 알리기만 합니다.`, `${fmtNum(acting.length)} of ${fmtNum(t.rules)} rules also act. The others only report.`)
            : ovOutTx(`규칙 ${fmtNum(t.rules)}개가 모두 알리기만 합니다. FDAI가 직접 바꾼 것은 없습니다.`, `All ${fmtNum(t.rules)} rules only report. FDAI changed nothing by itself.`),
          facts: [
            [ovOutTx("조치하는 규칙", "Rules that act"), ovOutCount(acting.length, "개", "")],
            [ovOutTx("관찰 전용 규칙", "Rules that only report"), ovOutCount(t.rules - acting.length, "개", "")],
            [ovOutTx("감시로만 처리한 기록", "Records without a change"), typeof data.shadow_share === "number" ? ovPctText(data.shadow_share * 100) : null],
          ],
          sections: acting.length ? [{ title: ovOutTx("조치하는 규칙", "Rules that act"), count: ovOutCount(acting.length, "개", ""), list: acting.map(ovOutRuleRow) }] : [],
          next: {
            text: ovOutTx("조치 권한은 운영 규칙에서 규칙마다 정합니다.", "You set for each rule in the rule catalog whether it may act."),
            links: [rules, ...(ovPanelOff("promotion-gates") ? [] : [{ label: ovOutTx("자동화 적용 심사 열기", "Open the automation review"), href: "/governance/promotion-gates" }])],
          },
        }, trigger);
      }

      /** Approval requests for each 100 events, or null. */
      function ovOutPer100(data) {
        const [asked, events] = [data.hil_requested, data.event_count];
        if (typeof asked !== "number" || !(events > 0)) return null;
        const v = (asked / events) * 100;
        return v > 0 && v < 0.1 ? ovOutTx("0.1건 미만", "Under 0.1") : ovOutCount(Math.round(v * 10) / 10, "건", "");
      }

      /** Rules that fit the area and the search of the toolbar. */
      function ovOutRows(data) {
        const q = String(outSearch || "").trim().toLowerCase();
        return (Array.isArray(data?.rule_outcomes) ? data.rule_outcomes : []).filter((r) => (outDomain === "all" || r.domain === outDomain)
          && (!q || [ovOutRuleName(r), r.name, r.id, ovOutType(r), r.resource, ...(r.violated_resources || [])].some((v) => String(v || "").toLowerCase().includes(q))));
      }

      const ovOutTable = ovPagedTable({
        tableId: "ovOutcomeRuleTable",
        open: (r, tr) => ovOutOpenRule(r, tr),
        rowAttrs: (r) => ({ "data-rule-id": r.id || "" }),
        columns: [
          { key: "rule", cls: "cell-strong", value: ovOutRuleName, cell: ovOutRuleName },
          { key: "domain", value: (r) => ovOutTx(ovOutDomain(r).ko, ovOutDomain(r).en), cell: (r) => window.FdaiParts.badge(ovOutTx(ovOutDomain(r).ko, ovOutDomain(r).en), "neutral") },
          { key: "violated", cls: "ov-num-cell cell-strong", value: (r) => Number(r.violated || 0), cell: (r) => (ovRuleResult(r) === "record" ? ovOutTx("해당 없음", "Does not apply") : fmtNum(r.violated)) },
          { key: "compliant", cls: "ov-num-cell", value: (r) => Number(r.compliant || 0), cell: (r) => fmtNum(r.compliant) },
          { key: "evaluated", cls: "ov-num-cell", value: (r) => Number(r.evaluated || 0), cell: (r) => fmtNum(r.evaluated) },
          { key: "pass", cls: "ov-num-cell", value: (r) => (ovRuleResult(r) === "record" ? null : ovRulePass(r)), cell: (r) => (ovRuleResult(r) === "record" ? ovOutTx("해당 없음", "Does not apply") : ovPctText(ovRulePass(r)) || ovOutTx("판단 못 함", "Undecided")) },
          { key: "auth", value: (r) => ovOutTx(ovOutWay(r).ko, ovOutWay(r).en), cell: (r) => (ovOutWay(r) === OV_OUT_WAYS.observe ? ovOutTx("관찰 전용", "Monitors") : window.FdaiParts.badge(ovOutTx(ovOutWay(r).ko, ovOutWay(r).en), ovOutWay(r).tone)) },
        ],
      });

      function ovOutDrawTable(rows) {
        const count = (key) => rows.filter((r) => ovRuleResult(r) === key).length;
        // The screen opens on the rules that need work. Without any, it shows them all.
        const pick = ovOutResultPick || (count("violated") ? "violated" : "all");
        document.getElementById("ovOutResultChips").replaceChildren(window.FdaiParts.chips({
          label: ovOutTx("점검 결과", "Result"),
          active: pick,
          items: [
            ...Object.entries(OV_OUT_RESULTS).filter(([key]) => key === pick || count(key)).map(([key, v]) => ({ key, label: ovOutTx(v.ko, v.en), count: count(key) })),
            { key: "all", label: ovOutTx("전체", "All"), count: rows.length },
          ],
          onChange: (key) => { ovOutResultPick = key; ovOutDrawTable(ovOutRows(liveOutData)); },
        }));
        const filtered = outDomain !== "all" || String(outSearch || "").trim() || pick !== "all";
        ovOutTable.set(rows.filter((r) => pick === "all" || ovRuleResult(r) === pick), filtered ? ovOutTx("조건에 맞는 규칙이 없습니다.", "No rule matches.") : ovOutTx("이 기간에는 점검 결과가 없습니다.", "No check results in this period."));
      }

      function ovOutDrawTrend(data) {
        const host = document.getElementById("ovOutcomeTrendChart");
        const end = Date.parse(data.filters?.window_end_at) || Date.now();
        const series = ovFillDays((Array.isArray(data.trend_series) ? data.trend_series : []).map((s) => ({ label: String(s.label || ""), detected: Number(s.detected || 0), alerts: Number(s.alerts || 0) })), end);
        const sig = JSON.stringify([series, document.documentElement.lang]);
        if (host.dataset.sig === sig) return;
        host.dataset.sig = sig;
        if (!series.length) {
          host.replaceChildren(window.FdaiParts.state("empty", { title: ovOutTx("이 기간에는 점검 기록이 없습니다.", "No checks were recorded in this period.") }));
          return;
        }
        const top = Math.max(...series.map((s) => s.detected), 1);
        const step = series.length > 7 ? Math.ceil(series.length / 5) : 1;
        const plot = createEl("div", "ov-llm-plot is-short");
        series.forEach((s, i) => {
          const day = /^\d{2}\/\d{2}$/.test(s.label);
          const label = day ? new Date(`2024-${s.label.replace("/", "-")}T00:00:00Z`).toLocaleDateString(ovLlmIsEn() ? "en-US" : "ko-KR", { month: ovLlmIsEn() ? "short" : "long", day: "numeric", timeZone: "UTC" }) : s.label;
          const bar = createEl("button", "ov-llm-bar");
          bar.type = "button";
          bar.disabled = !s.detected && !s.alerts;
          bar.setAttribute("data-action-surface", "none");
          const [checks, asks] = [ovOutTx(`점검 ${fmtNum(s.detected)}건`, `${fmtNum(s.detected)} checks`), ovOutTx(`승인 요청 ${fmtNum(s.alerts)}건`, `${fmtNum(s.alerts)} approval requests`)];
          bar.setAttribute("aria-label", `${label}, ${checks}, ${asks}`);
          bar.setAttribute("data-ut-title", label);
          bar.setAttribute("data-ut-val", checks);
          bar.setAttribute("data-ut-body", asks);
          const stack = createEl("span", "ov-llm-stack");
          if (s.alerts) stack.append(createEl("b", "ov-out-ask"));
          if (s.detected) {
            const part = createEl("i");
            part.style.height = `${Math.max(1.5, (s.detected / top) * 88)}%`;
            part.style.background = "var(--sig-auto)";
            stack.append(part);
          }
          bar.append(stack, createEl("small", "", (series.length - 1 - i) % step === 0 ? s.label.replace(/^0/, "").replace("/0", "/") : ""));
          bar.addEventListener("click", () => window.FdaiParts.drawer.open({
            title: ovOutTx(`${label} 점검`, `Checks, ${label}`),
            summary: ovOutTx(`규칙으로 ${fmtNum(s.detected)}건을 점검했고, 승인을 ${fmtNum(s.alerts)}번 요청했습니다.`, `Rules ran ${fmtNum(s.detected)} checks, and FDAI asked for approval ${fmtNum(s.alerts)} times.`),
            facts: [[ovOutTx("규칙 점검", "Rule checks"), ovOutCount(s.detected, "건", "")], [ovOutTx("승인 요청", "Approval requests"), ovOutCount(s.alerts, "건", "")]],
            next: s.alerts
              ? ovOutAskNext()
              : { text: ovOutTx("할 일은 없습니다.", "Nothing needs to be done."), links: [{ label: ovOutTx("운영 이력 보기", "View the audit record"), href: "/evidence/audit" }] },
          }, bar));
          plot.append(bar);
        });
        const legend = createEl("div", "ov-llm-legend");
        [["i", "--sig-auto", ovOutTx("규칙 점검", "Rule checks")], ["b", "", ovOutTx("승인 요청", "Approval requests")]].forEach(([tag, color, label]) => {
          const dot = createEl(tag, tag === "b" ? "ov-out-ask" : "");
          if (color) dot.style.background = `var(${color})`;
          const item = createEl("span", "", label);
          item.prepend(dot);
          legend.append(item);
        });
        legend.append(createEl("span", "is-end", ovOutTx(`최고 ${fmtNum(top)}건`, `Highest: ${fmtNum(top)}`)));
        host.replaceChildren(legend, plot);
      }

      const OV_OUT_RECORDS = {
        "resource.availability_state": ["리소스 사용 가능 상태", "Resource availability"],
        "resource.management_event": ["리소스 변경 이벤트", "Resource changes"],
        "resource.operational_state": ["리소스 동작 상태", "Resource running state"],
      };
      /** Last record of each kind of state. One that stopped for more than a day stands out. */
      function ovOutDrawRecords(data) {
        const end = Date.parse(data.filters?.window_end_at) || Date.now();
        const rows = (Array.isArray(data.coverage_by_state) ? data.coverage_by_state : []).map((c) => {
          const at = Date.parse(c.latest_recorded_at);
          const name = OV_OUT_RECORDS[c.state_type] || ["기타 상태", "Other state"];
          const stopped = !(at > 0) || end - at > 86400e3;
          return ovKvRow(ovOutTx(...name), at > 0 ? ovOutTx(`마지막 ${ovHumanize.timestamp(c.latest_recorded_at)}`, `Last ${ovHumanize.timestamp(c.latest_recorded_at)}`) : ovOutTx("기록 없음", "No record"), stopped ? "sre" : "");
        });
        document.getElementById("ovOutRecords").replaceChildren(
          ...rows,
          ovKvRow(ovOutTx("실행 전 안전 심사", "Safety checks before acting"), typeof data.risk_gate_evaluations === "number" ? ovOutCount(data.risk_gate_evaluations, "건", "") : ovOutTx("미측정", "Not measured")),
          ovKvRow(ovOutTx("감시로만 처리한 기록", "Records without a change"), typeof data.shadow_share === "number" ? ovPctText(data.shadow_share * 100) : ovOutTx("미측정", "Not measured")),
          ...(ovScopePicked(data) ? [createEl("p", "fp-figure-note", ovOutTx("상태 기록의 마지막 시각은 모든 구독을 합친 값입니다. 코드 보안 점검과 AI 처리 기록은 구독에 속하지 않아 이 화면에서 뺐습니다.", "The last times of the state records cover all subscriptions. Code security checks and AI records belong to no subscription, so they are left out here."))] : []),
        );
      }

      /** The average time from the start of an incident to its recovery, and how many incidents it covers. */
      function ovOutRecovery(auto) {
        const minutes = Math.max(1, Math.round(auto.mttr_seconds / 60));
        const hours = Math.floor(minutes / 60);
        const took = hours ? ovOutTx(`${fmtNum(hours)}시간 ${minutes % 60}분`, `${fmtNum(hours)} h ${minutes % 60} min`) : ovOutTx(`${minutes}분`, `${minutes} min`);
        const many = Number(auto.recovered_incidents) || 0;
        return ovOutTx(`${took} (인시던트 ${fmtNum(many)}건)`, `${took} (${fmtNum(many)} ${many === 1 ? "incident" : "incidents"})`);
      }

      /** Results of the rules that may act. The Lite edition does not show this part. */
      function ovOutDrawEffect(data) {
        const auto = data.autonomy || {};
        const judged = [data.compliant_count, data.hil_requested, data.abstained_count].reduce((sum, v) => sum + (Number(v) || 0), 0);
        const none = ovOutTx("기록 없음", "No record");
        const settle = createEl("a", "fp-link", ovOutTx("비용 연결 설정", "Set up the cost connection"));
        settle.href = "/settings/integrations";
        settle.setAttribute("data-action-surface", "navigate");
        document.getElementById("ovOutEffect").replaceChildren(
          ovKvRow(ovOutTx(`사람 없이 끝난 판정 (${fmtNum(judged)}건 중)`, `Settled without a person (of ${fmtNum(judged)})`), typeof auto.auto_resolution_rate === "number" ? ovPctText(auto.auto_resolution_rate) : none),
          ovKvRow(ovOutTx("이벤트 100건당 승인 요청", "Approval requests per 100 events"), ovOutPer100(data) || none),
          ovKvRow(ovOutTx("정책 위반 기록", "Policy violations recorded"), typeof data.policy_violations === "number" ? ovOutCount(data.policy_violations, "건", "") : none),
          ovKvRow(ovOutTx("평균 복구 시간", "Average recovery time"), typeof auto.mttr_seconds === "number" ? ovOutRecovery(auto) : typeof auto.recovered_incidents === "number" ? ovOutTx("해결된 인시던트 없음", "No resolved incident") : none),
          ovKvRow(ovOutTx("해결한 이벤트 1건의 비용", "Cost of one settled event"), typeof auto.cost_per_resolved_event === "number" ? ovLlmMoney(auto.cost_per_resolved_event, ovLlmIsEn()) : none),
          ovKvRow(ovOutTx("도입 전 비교 기준", "Baseline before FDAI"), none),
          settle,
        );
      }

      /** Tells the reader when violations grew while the console was open, not each time the screen opens. */
      function ovOutNotifyGrowth(data) {
        const t = ovRuleTotals(data.rule_outcomes);
        const last = window.__ovLastOutcomeViolations;
        const view = `${outPeriod}|${data.filters?.subscription || "all"}`;
        window.__ovLastOutcomeViolations = { view, count: t.violated };
        if (!last || last.view !== view || t.violated <= last.count) return;
        window.fdaiNotifications?.push?.({
          title: ovOutTx(`규칙 위반 ${fmtNum(t.violated - last.count)}건 증가`, `${fmtNum(t.violated - last.count)} more rule violations`),
          body: ovOutTx(`지금 위반은 ${fmtNum(t.violated)}건입니다.`, `There are ${fmtNum(t.violated)} violations now.`),
          tone: "sre",
          href: "/overview/operating-outcomes",
        });
      }

      function ovOutDrawFigures(data, rows) {
        const t = ovRuleTotals(rows);
        const measured = rows.length > 0;
        const resources = ovViolatedResources(rows);
        const acting = rows.filter((r) => ovRuleResult(r) !== "record" && ovOutWay(r) !== OV_OUT_WAYS.observe).length;
        const late = Number(data.hil_timeout || 0);
        document.getElementById("ovOutFigures").replaceChildren(...[
          {
            label: ovOutTx("확인할 위반", "Violations to check"),
            value: measured ? t.violated : null,
            unit: ovOutTx("건", ""),
            note: !measured ? "" : resources === null ? ovOutTx(`규칙 ${fmtNum(t.violatedRules)}개`, `${fmtNum(t.violatedRules)} rules`) : ovOutTx(`규칙 ${fmtNum(t.violatedRules)}개 · 리소스 ${fmtNum(resources)}개`, `${fmtNum(t.violatedRules)} rules · ${fmtNum(resources)} resources`),
            onOpen: (node) => ovOutOpenFigure("detected", node),
          },
          {
            label: ovOutTx("승인 요청", "Approval requests"),
            value: data.hil_requested,
            unit: ovOutTx("건", ""),
            note: late ? ovOutTx(`답 없이 기한 지남 ${fmtNum(late)}건`, `${fmtNum(late)} expired`) : ovOutPeriodText(),
            alert: late > 0,
            onOpen: (node) => ovOutOpenFigure("alerts", node),
          },
          {
            label: ovOutTx("기준 충족률", "Rules met"),
            value: ovPctText(t.passPct).replace("%", "") || null,
            unit: "%",
            note: measured ? ovOutTx(`점검 ${fmtNum(t.checked)}건 · 판단 못 함 ${fmtNum(t.abstained)}건`, `${fmtNum(t.checked)} checks · ${fmtNum(t.abstained)} undecided`) : "",
            onOpen: (node) => ovOutOpenFigure("precision", node),
          },
          {
            label: ovOutTx("조치하는 규칙", "Rules that act"),
            value: measured ? acting : null,
            unit: ovOutTx("개", ""),
            note: measured ? ovOutTx(`관찰 전용 ${fmtNum(t.rules - acting)}개`, `${fmtNum(t.rules - acting)} monitor`) : "",
            onOpen: (node) => ovOutOpenFigure("auto", node),
          },
        ].map(window.FdaiParts.figure));
      }

      function applyLiveOutcomes(data) {
        liveOutData = data;
        ovWithParts(() => {
          if (liveOutData !== data) return;
          const rows = ovOutRows(data);
          ovOutDrawFigures(data, rows);
          const last = rows.map((r) => r.evaluated_at || "").sort().pop();
          document.getElementById("ovOutLastCheck").textContent = last ? ovOutTx(`마지막 점검 ${ovHumanize.timestamp(last)}`, `Last check ${ovHumanize.timestamp(last)}`) : "";
          document.getElementById("ovOutTrendPeriod").textContent = `${ovOutPeriodText()} · ${ovOutTx("모든 영역", "all areas")} · ${ovScopeText(data)}`;
          ovOutDrawTable(rows);
          ovOutDrawTrend(data);
          ovOutDrawRecords(data);
          ovOutDrawEffect(data);
          ovOutNotifyGrowth(data);
          updateOutcomeFilterChrome();
          window.FdaiParts.drawer.onLink("operating-outcomes", (raw) => {
            const id = String(raw).replace(/^(?:top-rule|rule):/, "");
            const figure = String(raw).match(/^outcome-kpi:(detected|alerts|precision|auto)\b/);
            if (figure) return ovOutOpenFigure(figure[1]);
            const hit = (liveOutData?.rule_outcomes || []).find((r) => String(r.id || "").replace(/^rule:/, "").toLowerCase() === id.toLowerCase());
            return hit ? ovOutOpenRule(hit) : false;
          });
        });
      }

      /** The screen without figures: still loading, or not measured. */
      function resetOutcomes(msg, waiting) {
        liveOutData = null;
        ovWithParts(() => {
          if (liveOutData) return;
          const parts = window.FdaiParts;
          document.getElementById("ovOutFigures").replaceChildren(...[["확인할 위반", "Violations to check"], ["승인 요청", "Approval requests"], ["기준 충족률", "Rules met"], ["조치하는 규칙", "Rules that act"]].map(([ko, en]) => parts.figure({ label: parts.tx(ko, en) })));
          ["ovOutLastCheck", "ovOutTrendPeriod"].forEach((id) => { document.getElementById(id).textContent = ""; });
          document.getElementById("ovOutResultChips").replaceChildren();
          const chart = document.getElementById("ovOutcomeTrendChart");
          delete chart.dataset.sig;
          chart.replaceChildren(waiting ? parts.loading(3) : parts.state("unavailable", { text: msg, onRetry: () => hydrateActivePanel("operating-outcomes", { force: true }) }));
          ["ovOutRecords", "ovOutEffect"].forEach((id) => document.getElementById(id).replaceChildren(waiting ? parts.loading(2) : ovKvRow(parts.tx("상태", "State"), parts.tx("미측정", "Not measured"))));
          ovOutTable.set([], msg);
        });
      }

      /** Figures of the screen as they are shown, for the copies and the checklist. */
      // Rule names come from the word list, which can load after the first drawing.
      window.addEventListener("fdai:i18n-ready", () => { if (liveOutData) applyLiveOutcomes(liveOutData); });

      function ovOutSummary() {
        if (!liveOutData) return null;
        const rows = ovOutRows(liveOutData);
        const t = ovRuleTotals(rows);
        return { rows, t, period: ovOutPeriodText(), area: outDomain === "all" ? ovOutTx("모든 영역", "All areas") : ovOutTx(OV_OUT_DOMAINS[outDomain].ko, OV_OUT_DOMAINS[outDomain].en), pass: ovPctText(t.passPct) || ovOutTx("판단 없음", "undecided") };
      }
      const ovOutNothing = () => window.fdaiAnnounce?.(ovOutTx("아직 불러온 점검 결과가 없습니다.", "No check results are loaded yet."));

      document.getElementById("ovOutCopyMdBtn")?.addEventListener("click", () => {
        const s = ovOutSummary();
        if (!s) return ovOutNothing();
        const d = liveOutData;
        window.fdaiCopyText?.([
          `## ${ovOutTx("운영 성과", "Operating outcomes")} (${s.period} · ${s.area} · ${ovScopeText(d)})`,
          `- ${ovOutTx("확인할 위반", "Violations to check")}: **${ovOutCount(s.t.violated, "건", "")}** (${ovOutTx(`규칙 ${fmtNum(s.t.violatedRules)}개`, `${fmtNum(s.t.violatedRules)} rules`)})`,
          `- ${ovOutTx("승인 요청", "Approval requests")}: **${typeof d.hil_requested === "number" ? ovOutCount(d.hil_requested, "건", "") : ovOutTx("미측정", "not measured")}**`,
          `- ${ovOutTx("기준 충족률", "Rules met")}: **${s.pass}** (${ovOutTx(`점검 ${fmtNum(s.t.checked)}건`, `${fmtNum(s.t.checked)} checks`)})`,
          ...ovOutWorst(s.rows).slice(0, 5).map((r) => `  - ${ovOutRuleName(r)}: ${ovOutCount(r.violated, "건", "")}`),
        ].join("\n"), ovOutTx("운영 성과 요약", "Operating outcomes summary"));
      });
      document.getElementById("ovOutCopyJsonBtn")?.addEventListener("click", () => {
        const s = ovOutSummary();
        const d = liveOutData || {};
        ovCopyJsonSafe({
          panel: "operating-outcomes",
          mode: "live",
          measured: Boolean(s),
          period: outPeriod,
          subscription: d.filters?.subscription || "all",
          area: outDomain,
          rules: s ? s.t.rules : null,
          violations: s ? s.t.violated : null,
          met: s ? s.t.compliant : null,
          undecided: s ? s.t.abstained : null,
          met_pct: s && s.t.passPct !== null ? Number(s.t.passPct.toFixed(1)) : null,
          approval_requests: d.hil_requested ?? null,
          approval_requests_expired: d.hil_timeout ?? null,
        }, ovOutTx("운영 성과 요약", "Operating outcomes summary"));
      });
      document.getElementById("ovOutChecklistBtn")?.addEventListener("click", () => {
        const s = ovOutSummary();
        if (!s) return ovOutNothing();
        ovAddChecklistItem(ovOutTx(`[운영 성과] 위반 ${fmtNum(s.t.violated)}건 확인 (기준 충족률 ${s.pass})`, `[Operating outcomes] Check ${fmtNum(s.t.violated)} violations (${s.pass} of rules met)`), "/overview/operating-outcomes");
      });
      document.getElementById("ovOutCsvBtn")?.addEventListener("click", () => {
        const s = ovOutSummary();
        if (!s) return ovOutNothing();
        ovSaveCsv([
          ["rule_id", "rule", "area", "mode", "checked", "violated", "met", "undecided", "met_pct", "last_check"],
          ...s.rows.map((r) => [r.id, ovOutRuleName(r), r.domain, r.auth, r.evaluated, r.violated, r.compliant, r.abstained, ovRuleResult(r) === "record" || ovRulePass(r) === null ? "" : ovRulePass(r).toFixed(1), r.evaluated_at || ""]),
        ], `fdai-operating-outcomes-${outPeriod}.csv`);
        window.fdaiAnnounce?.(ovOutTx(`CSV로 ${s.rows.length}행을 내보냈습니다.`, `Exported ${s.rows.length} rows as CSV.`));
      });
