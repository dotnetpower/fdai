// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---- how judgments are made: fixed rules, similar past cases or AI ---- */
    const RT_TIERS = {
      T0: { key: "t0", tone: "live", name: ["정해진 규칙", "Fixed rules"], say: ["정해진 규칙만으로 판단합니다. AI 모델을 부르지 않으므로 같은 상황이면 결과가 항상 같습니다.", "Fixed rules decide on their own. No AI model is called, so the same situation always gives the same result."] },
      T1: { key: "t1", tone: "sre", name: ["비슷한 지난 사례", "Similar past cases"], say: ["이미 끝난 비슷한 사례를 찾아 그때 결과로 판단합니다. AI 모델은 부르지 않습니다.", "A similar case that already ended decides by its result. No AI model is called."] },
      T2: { key: "t2", tone: "human", name: ["AI 판단", "AI judgment"], say: ["규칙과 지난 사례로 정하지 못한 경우입니다. 에이전트들이 논의하고 AI 모델들의 답이 일치할 때만 결과를 씁니다.", "Neither rules nor past cases could decide. Agents discuss it, and the result counts only when the AI models agree."] },
    };
    const RT_ROUTES = {
      auto: { tone: "live", name: ["자동 처리 가능", "May run by itself"], say: ["사람의 승인 없이 처리해도 된다고 판단했습니다.", "This may be handled without a person's approval."] },
      hil: { tone: "human", name: ["담당자 확인", "Needs a person"], say: ["사람이 확인하고 정해야 한다고 판단했습니다.", "A person has to check this and decide."] },
      abstain: { tone: "neutral", name: ["보류", "On hold"], say: ["정할 근거가 부족해 아무것도 하지 않았습니다.", "There was not enough to decide on, so nothing was done."] },
      deny: { tone: "sec", name: ["거부", "Denied"], say: ["허용되지 않는 조치라 거부했습니다.", "The action is not allowed, so it was denied."] },
    };
    const RT_UNKNOWN = { tone: "neutral", name: ["결과 기록 없음", "Result not recorded"], say: ["판단 결과가 기록되지 않았습니다.", "The result of this judgment is not recorded."] };
    const RT_WHY = {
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
      within_policy: ["위험도가 낮고 되돌릴 수 있는 조치입니다.", "The action has a low risk and can be undone."],
      worked_for_similar_signals: ["비슷한 신호에서 같은 조치가 효과가 있었습니다.", "The same action worked for similar signals."],
      two_models_chose_it_after_a_discussion: ["논의한 뒤 두 AI 모델이 같은 조치를 골랐습니다.", "After a discussion, two AI models chose the same action."],
      no_neighbour_found: ["참고할 만한 비슷한 지난 사례가 없습니다.", "There is no similar past case to go by."],
    };
    const RT_PERIODS = { all: ["전체 기간", "All time"], "24h": ["최근 24시간", "Last 24 hours"], "7d": ["최근 7일", "Last 7 days"], "30d": ["최근 30일", "Last 30 days"] };
    const RT_SEVERITY = { critical: ["긴급", "Critical"], high: ["높음", "High"], medium: ["보통", "Medium"], low: ["낮음", "Low"], info: ["참고", "Info"] };
    const rt = { period: "all", tier: "all", route: "all", q: "", page: 1, allKinds: false };

    const rtTier = (ev) => RT_TIERS[ev.tier] || RT_TIERS.T0;
    const rtRoute = (ev) => RT_ROUTES[ev.gate_route] || RT_UNKNOWN;
    const rtCount = (data, tier) => Number(data.tiers?.[RT_TIERS[tier].key]?.count || 0);
    const rtTypeOf = (ev) => gcTypeName(ev.resource_type, ev.resource_label);
    const rtProblem = (ev) => gcProblem(ev.rule_id) || (ev.tier === "T1" ? gcTx("비슷한 사례 찾기", "Search for a similar case") : gcTx("신호 판단", "Judgment of a signal"));
    const rtTarget = (ev) => {
      const name = String(ev.resource_name || "").trim(), where = window.FdaiParts.where;
      const whole = [ev.resource_ref, name].find((ref) => where.isSubscription(ref));
      return whole ? where.wholeName(whole) : name || rtTypeOf(ev);
    };
    const rtAsList = (events) => events.map((ev) => ({ name: rtProblem(ev), sub: `${rtTarget(ev)} · ${gcShort(ev.created_at)}`, badge: { text: gcT(rtRoute(ev).name), tone: rtRoute(ev).tone }, onOpen: (node) => rtOpenEvent(ev, node) }));
    const rtRecent = (data, keep) => {
      const list = (data.recent_events || []).filter(keep).slice(0, 8);
      return list.length ? { title: gcTx("최근 판단", "Latest judgments"), list: rtAsList(list) } : null;
    };
    const rtContext = (id) => ({ source_domain: "governance", source_panel: "trust-routing", entity_kind: "metric", entity_id: id });

    const rtScreen = gcScreen({
      id: "trust-routing",
      url: () => (rt.period === "all" ? "/api/v1/governance/trust-routing" : `/api/v1/governance/trust-routing?window=${rt.period}`),
      usable: (body) => (body.data && body.measurement_state !== "not-measured" && typeof body.data.total_events === "number" ? body.data : null),
      restore: () => {
        const get = (key, table) => { const v = window.FdaiUrlState?.getParam?.(key, "") || ""; return table[v] ? v : "all"; };
        Object.assign(rt, { period: get("period", RT_PERIODS), tier: get("tier", RT_TIERS), route: get("result", RT_ROUTES) });
      },
      draw: rtDraw,
      openLinked: rtOpenLinked,
    });

    function rtChoose(values) {
      Object.assign(rt, values, { page: 1 });
      const url = (v) => (v === "all" ? null : v);
      window.FdaiUrlState?.set({ tier: url(rt.tier), result: url(rt.route), period: url(rt.period) });
      if ("period" in values) gcRefresh("trust-routing", false);
      else rtDrawList();
    }
    const rtReset = () => {
      const input = document.getElementById("trustEventSearch");
      if (input) input.value = "";
      rtChoose({ tier: "all", route: "all", q: "" });
    };

    function rtOpenTier(tier, trigger) {
      const data = rtScreen.state.data;
      const def = RT_TIERS[tier];
      const count = rtCount(data, tier);
      return window.FdaiParts.drawer.open({
        id: `tier-${tier}`,
        title: gcT(def.name),
        meta: gcT(RT_PERIODS[rt.period]),
        summary: [gcT(def.say), count ? "" : gcTx("이 기간에는 이 방식으로 판단한 기록이 없습니다.", "No judgment was made this way in this period.")],
        facts: [
          [gcTx("판단 횟수", "Judgments"), gcTimes(count)],
          [gcTx("전체 중 비율", "Share of all"), gcPct(count, data.total_events), gcTx("이 기간에 판단이 없습니다", "No judgment in this period")],
          [gcTx("AI 모델 호출", "AI model calls"), tier === "T2" ? gcTx("있음", "Yes") : gcTx("없음", "None")],
        ],
        sections: [rtRecent(data, (ev) => ev.tier === tier)],
        next: { text: gcTx("할 일은 없습니다.", "Nothing needs to be done."), links: gcLinks(tier === "T0" ? { panel: "rules", label: gcTx("운영 규칙 열기", "Open the operating rules"), href: "/governance/rules" } : { panel: "promotion-gates", label: gcTx("자동화 적용 심사 열기", "Open the automation review"), href: "/governance/promotion-gates" }) },
        refs: [[gcTx("처리 단계 코드", "Tier code"), tier]],
        context: rtContext(`tier-${tier}`),
      }, trigger);
    }

    function rtOpenRoute(route, trigger) {
      const data = rtScreen.state.data;
      const def = RT_ROUTES[route];
      const count = Number(data.routes?.[route] || 0);
      const why = new Map();
      (data.recent_events || []).filter((ev) => ev.gate_route === route).forEach((ev) => (ev.route_reasons || []).forEach((code) => RT_WHY[code] && why.set(code, (why.get(code) || 0) + 1)));
      const reasons = [...why].sort((a, b) => b[1] - a[1]).slice(0, 4).map(([code]) => gcT(RT_WHY[code]));
      return window.FdaiParts.drawer.open({
        id: `result-${route}`,
        title: gcT(def.name),
        meta: gcT(RT_PERIODS[rt.period]),
        summary: [gcT(def.say), gcTx("같은 문제를 점검할 때마다 다시 판단하므로 판단 횟수는 문제 수보다 많습니다.", "The same problem is judged again at every check, so there are more judgments than problems.")],
        facts: [
          [gcTx("판단 횟수", "Judgments"), gcTimes(count)],
          [gcTx("전체 중 비율", "Share of all"), gcPct(count, data.total_events), gcTx("이 기간에 판단이 없습니다", "No judgment in this period")],
          [gcTx("판단한 대상 전체", "Targets judged in all"), Number.isFinite(data.judged_resources) ? gcTx(`${gcNum(data.judged_resources)}개`, gcNum(data.judged_resources)) : "", gcTx("대상 수를 불러오지 못했습니다", "The number of targets could not be read")],
        ],
        sections: [
          reasons.length ? { title: gcTx("최근 판단의 이유", "Reasons in the latest judgments"), node: gcEl("ul", { className: "ov-dr-steps" }, reasons.map((r) => gcEl("li", null, r))) } : null,
          rtRecent(data, (ev) => ev.gate_route === route),
        ],
        next: route === "hil" && count
          ? { steps: [gcTx("승인 요청 화면에서 지금 기다리는 항목을 확인하세요.", "See on the approval screen what waits now.")], links: gcLinks({ panel: "hil-queue", label: gcTx("승인 요청 열기", "Open the approval requests"), href: "/operations/hil-queue" }) }
          : { text: gcTx("할 일은 없습니다.", "Nothing needs to be done.") },
        refs: [[gcTx("결과 코드", "Result code"), route]],
        context: rtContext(`result-${route}`),
      }, trigger);
    }

    function rtOpenDomain(row, trigger) {
      const data = rtScreen.state.data;
      const name = gcTypeName(row.domain, row.domain_label);
      const line = (count) => (count ? `${gcTimes(count)} · ${gcPct(count, row.total)}` : gcTx("없음", "None"));
      const noAi = Number(row.t0_count) + Number(row.t1_count);
      return window.FdaiParts.drawer.open({
        id: `kind-${row.domain}`,
        title: name,
        meta: gcT(RT_PERIODS[rt.period]),
        summary: [gcTx(`${name}에 대해 ${gcTimes(row.total)} 판단했습니다.`, `Judged ${gcTimes(row.total)}.`),
          noAi === Number(row.total) ? gcTx("모두 AI 없이 처리했습니다.", "All of it without AI.") : gcTx(`이 중 ${gcTimes(noAi)}는 AI 없이 처리했습니다.`, `${gcTimes(noAi)} of it without AI.`)],
        sections: [
          { title: gcTx("처리 방식", "How it was judged"), facts: Object.values(RT_TIERS).map((def) => [gcT(def.name), line(Number(row[`${def.key}_count`]))]) },
          { title: gcTx("판단 결과", "Results"), facts: Object.entries(RT_ROUTES).map(([key, def]) => [gcT(def.name), line(Number(row.routes?.[key] || 0))]) },
          rtRecent(data, (ev) => (ev.resource_type || "unknown") === row.domain),
        ],
        next: { text: gcTx("할 일은 없습니다.", "Nothing needs to be done.") },
        refs: [[gcTx("종류 코드", "Kind code"), row.domain]],
        context: rtContext(`kind-${row.domain}`),
      }, trigger);
    }

    function rtOpenEvent(ev, trigger) {
      const tier = rtTier(ev);
      const route = rtRoute(ev);
      const reasons = (ev.route_reasons?.length ? ev.route_reasons : [ev.reason]).map((code) => gcT(RT_WHY[code])).filter(Boolean);
      const title = rtProblem(ev);
      const steps = ev.gate_route === "hil" ? [gcTx("이 대상의 설정을 확인하고, 승인 요청이 있으면 승인하거나 거절하세요.", "Check the setting of this target, and approve or reject it if there is a request.")]
        : ev.gate_route === "abstain" && (ev.route_reasons || []).includes("no_known_action") ? [gcTx("같은 신호가 반복되면 담당자가 원인을 직접 확인하세요.", "If the same signal keeps coming, have a person look for the cause.")] : [];
      return window.FdaiParts.drawer.open({
        id: ev.event_key,
        title,
        badge: { text: gcT(route.name), tone: route.tone },
        meta: gcWhen(ev.created_at),
        summary: [gcT(route.say), ev.mode === "shadow" ? gcTx("판단만 기록했고 실제 리소스는 바꾸지 않았습니다.", "Only the judgment was recorded. No resource was changed.") : ""],
        targets: [{ name: rtTarget(ev), ref: ev.resource_ref, sub: ev.resource_name ? rtTypeOf(ev) : "", icon: gcIcon(ev.resource_type) }],
        facts: [
          [gcTx("처리 방식", "Judged by"), gcT(tier.name)],
          [gcTx("확인한 내용", "What was seen"), gcFound(ev.reason), gcTx("규칙 이름 외에 남긴 내용이 없습니다", "Nothing was recorded besides the rule")],
          [gcTx("심각도", "Severity"), gcT(RT_SEVERITY[ev.severity]), gcTx("이 판단에는 심각도가 없습니다", "This judgment has no severity")],
          [gcTx("관련 조치", "Related action"), ev.action_type ? gcNamed(hAction(ev.action_type), ev.action_type) : "", gcTx("정해진 조치가 없습니다", "There is no action for it")],
          [gcTx("판단한 시각", "Judged at"), gcWhen(ev.created_at)],
          [gcTx("판단한 에이전트", "Judged by agent"), ev.source === "Forseti" || ev.source === "fdai.core.control_loop" ? "Forseti" : ev.source],
        ],
        sections: [
          { title: gcTx("이렇게 판단한 이유", "Why"), node: reasons.length ? gcEl("ul", { className: "ov-dr-steps" }, reasons.map((r) => gcEl("li", null, r))) : null, empty: gcTx("이유를 남기기 전에 만들어진 기록입니다.", "This record is from before reasons were kept.") },
          gcDrawerTools({ seq: ev.seq, tier: ev.tier, result: ev.gate_route, reasons: ev.route_reasons, rule_id: ev.rule_id, target: ev.resource_name, resource_type: ev.resource_type, created_at: ev.created_at }, title, `${title}: ${rtTarget(ev)}`, { seq: ev.seq }),
        ],
        next: steps.length ? { steps, links: gcLinks(ev.gate_route === "hil" ? { panel: "hil-queue", label: gcTx("승인 요청 열기", "Open the approval requests"), href: "/operations/hil-queue" } : { panel: "audit", label: gcTx("운영 이력 열기", "Open the audit log"), href: "/evidence/audit" }) } : { text: gcTx("할 일은 없습니다.", "Nothing needs to be done.") },
        refs: [[gcTx("기록 번호", "Record number"), ev.seq], [gcTx("규칙 코드", "Rule code"), ev.rule_id], [gcTx("대상 원본", "Target ID"), ev.resource_ref], [gcTx("이유 코드", "Reason codes"), (ev.route_reasons || []).join(", ")], [gcTx("조치 코드", "Action code"), ev.action_type], [gcTx("추적 번호", "Correlation ID"), ev.correlation_id]],
        context: { source_domain: "governance", source_panel: "trust-routing", entity_kind: "policy_evaluation", entity_id: String(ev.seq || ev.event_key) },
      }, trigger);
    }

    /** Opens what the address names. False while there is no data yet. */
    function rtOpenLinked(id) {
      const data = rtScreen.state.data;
      if (!data) return false;
      const [kind, ...rest] = String(id).split("-");
      const key = rest.join("-");
      if (kind === "tier" && RT_TIERS[key]) return rtOpenTier(key);
      if (kind === "result" && RT_ROUTES[key]) return rtOpenRoute(key);
      const row = kind === "kind" && (data.domain_breakdown || []).find((d) => d.domain === key);
      if (row) return rtOpenDomain(row);
      const ev = (data.recent_events || []).find((e) => e.event_key === id);
      return ev ? rtOpenEvent(ev) : false;
    }

    function rtRows() {
      const q = rt.q.trim().toLowerCase();
      return (rtScreen.state.data?.recent_events || []).filter((ev) => (rt.tier === "all" || ev.tier === rt.tier)
        && (rt.route === "all" || ev.gate_route === rt.route)
        && (!q || [rtProblem(ev), rtTarget(ev), rtTypeOf(ev), gcFound(ev.reason), ev.rule_id, ev.seq].join(" ").toLowerCase().includes(q)));
    }

    function rtDrawList() {
      const host = document.getElementById("trustList");
      const data = rtScreen.state.data;
      if (!host || !data) return;
      const parts = window.FdaiParts;
      const all = data.recent_events;
      const count = document.getElementById("trustListCount");
      const chips = document.getElementById("trustChips");
      const picker = (label, every, table, active, onChange) => parts.chips({ label, active, onChange, items: [{ key: "all", label: every }, ...Object.entries(table).map(([key, def]) => ({ key, label: gcT(def.name) }))] });
      chips.replaceChildren(
        picker(gcTx("처리 방식 필터", "Filter by way of judging"), gcTx("모든 방식", "Every way"), RT_TIERS, rt.tier, (tier) => rtChoose({ tier })),
        picker(gcTx("판단 결과 필터", "Filter by result"), gcTx("모든 결과", "Every result"), RT_ROUTES, rt.route, (route) => rtChoose({ route })));
      if (!all) {
        count.textContent = "";
        host.replaceChildren(parts.state("unavailable", { title: gcTx("최근 판단 기록을 불러오지 못했습니다", "The latest judgments could not be read"), onRetry: () => gcRefresh("trust-routing", true) }));
        return;
      }
      const rows = rtRows();
      count.textContent = rows.length === all.length ? gcTx(`최근 ${all.length}건`, `Latest ${all.length}`) : gcTx(`${all.length}건 중 ${rows.length}건`, `${rows.length} of ${all.length}`);
      if (!rows.length) {
        const none = parts.state("empty", { title: all.length ? gcTx("조건에 맞는 판단 기록이 없습니다", "No judgment matches") : gcTx("이 기간에 판단 기록이 없습니다", "There is no judgment in this period") });
        if (all.length) none.append(parts.button({ label: gcTx("필터 초기화", "Reset filters"), onClick: rtReset }));
        host.replaceChildren(none);
        return;
      }
      rt.page = gcPageIn(rt.page, rows.length);
      host.replaceChildren(
        gcTable({
          id: "tbl-trust-routing",
          label: gcTx("최근 판단 기록", "Latest judgments"),
          columns: [gcTx("문제 · 대상", "Problem and target"), gcTx("처리 방식", "Judged by"), gcTx("결과", "Result"), gcTx("시각", "Time")],
          rows: gcSlice(rows, rt.page).map((ev) => ({
            id: ev.event_key,
            cells: [gcNameCell(rtProblem(ev), ev.resource_name ? `${rtTarget(ev)} · ${rtTypeOf(ev)}` : rtTypeOf(ev), ev.resource_type || "resource"), gcT(rtTier(ev).name), parts.badge(gcT(rtRoute(ev).name), rtRoute(ev).tone), gcEl("time", { datetime: ev.created_at }, gcShort(ev.created_at))],
            open: (node) => rtOpenEvent(ev, node),
          })),
        }),
        gcPager(rows.length, rt.page, (page) => { rt.page = page; rtDrawList(); }));
    }

    /* ---- copy and export ---- */
    const rtSummaryLines = (data) => [
      `## ${gcTx("자동 · AI 처리 비율", "Automation and AI share")} (${gcT(RT_PERIODS[rt.period])})`,
      `- ${gcTx("판단 전체", "All judgments")}: ${gcTimes(data.total_events)}`,
      ...Object.entries(RT_TIERS).map(([tier, def]) => `- ${gcT(def.name)}: ${gcTimes(rtCount(data, tier))}${data.total_events ? ` (${gcPct(rtCount(data, tier), data.total_events)})` : ""}`),
      ...Object.entries(RT_ROUTES).map(([key, def]) => `- ${gcT(def.name)}: ${gcTimes(data.routes?.[key] || 0)}`),
    ];
    const rtRowsCsv = () => [[gcTx("시각", "Time"), gcTx("문제", "Problem"), gcTx("대상", "Target"), gcTx("종류", "Kind"), gcTx("처리 방식", "Judged by"), gcTx("결과", "Result"), gcTx("규칙 코드", "Rule code"), gcTx("기록 번호", "Record number")],
      ...rtRows().map((ev) => [gcWhen(ev.created_at), rtProblem(ev), rtTarget(ev), rtTypeOf(ev), gcT(rtTier(ev).name), gcT(rtRoute(ev).name), ev.rule_id || "", String(ev.seq ?? "")])];
    function rtMetricsCsv(data) {
      const names = Object.values(RT_TIERS).map((def) => gcT(def.name));
      return [[gcTx("대상 종류", "Kind of target"), gcTx("판단 횟수", "Judgments"), ...names, gcTx("기간", "Period")],
        [gcTx("전체", "All"), data.total_events, ...Object.keys(RT_TIERS).map((t) => rtCount(data, t)), gcT(RT_PERIODS[rt.period])],
        ...(data.domain_breakdown || []).map((d) => [gcTypeName(d.domain, d.domain_label), d.total, d.t0_count, d.t1_count, d.t2_count, gcT(RT_PERIODS[rt.period])])].map((r) => r.map(String));
    }
    const rtJsonl = (data) => [
      { kind: "summary", period: rt.period, total_events: data.total_events, judged_resources: data.judged_resources, deterministic_pct: data.deterministic_pct, tiers: data.tiers, routes: data.routes },
      ...(data.domain_breakdown || []).map((d) => ({ kind: "domain_breakdown", period: rt.period, ...d })),
      ...rtRows().map((ev) => ({ kind: "routing_event", period: rt.period, ...ev })),
    ];

    const rtBar = (counts, total, open) => gcEl("div", { className: `gc-bar${total ? "" : " is-empty"}`, "aria-hidden": open ? null : "true" },
      total ? Object.entries(RT_TIERS).map(([tier, def], i) => {
        if (!counts[i]) return null;
        const text = `${gcT(def.name)}: ${gcTimes(counts[i])} · ${gcPct(counts[i], total)}`;
        const attrs = { className: `tone-${def.tone}`, style: `flex-grow:${counts[i]}`, title: text };
        return open ? gcEl("button", { ...attrs, type: "button", "aria-label": text, "data-action-surface": "none", "data-no-float-open": "true", on: { click: (ev) => open(tier, ev.currentTarget) } }) : gcEl("span", attrs);
      }) : []);

    function rtDraw(st) {
      const host = rtScreen.host();
      const parts = window.FdaiParts;
      const period = gcSelect({ id: "trustPeriodSelect", label: gcTx("집계 기간 선택", "Choose the period"), value: rt.period, options: Object.entries(RT_PERIODS).map(([k, t]) => [k, gcT(t)]), onChange: (v) => rtChoose({ period: v }) });
      const head = gcEl("div", { className: "fp-toolbar" }, period);
      const wait = gcWaiting(rtScreen, st, gcTx("판단 기록을 불러오지 못했습니다", "The judgments could not be read"));
      if (wait) { host.replaceChildren(head, wait); return; }
      const data = st.data;
      const total = data.total_events;
      const measured = (n) => (total ? n : null);
      const noAi = rtCount(data, "T0") + rtCount(data, "T1");
      const note = total ? "" : gcTx("이 기간에 판단이 없습니다", "No judgment in this period");
      const figures = parts.figures([
        { label: gcTx("AI 없이 판단", "Judged without AI"), value: measured(total ? gcPct(noAi, total) : ""), note: note || (noAi === total ? gcTx(`판단 ${gcTimes(total)} 모두`, `All ${gcNum(total)} judgments`) : gcTx(`${gcTimes(total)} 중 ${gcTimes(noAi)}`, `${gcNum(noAi)} of ${gcNum(total)} judgments`)), onOpen: (n) => rtOpenTier("T0", n) },
        { label: gcTx("AI 판단", "AI judgments"), value: measured(rtCount(data, "T2")), unit: gcTx("회", ""), note, onOpen: (n) => rtOpenTier("T2", n) },
        { label: gcTx("담당자 확인", "Needs a person"), value: measured(Number(data.routes?.hil || 0)), unit: gcTx("회", ""), note: note || (Number.isFinite(data.judged_resources) ? gcTx(`대상 ${gcNum(data.judged_resources)}개를 반복 점검`, `${gcNum(data.judged_resources)} targets, checked again and again`) : ""), onOpen: (n) => rtOpenRoute("hil", n) },
        { label: gcTx("보류", "On hold"), value: measured(Number(data.routes?.abstain || 0)), unit: gcTx("회", ""), note: note || gcTx("근거가 부족해 멈춤", "Not enough to decide on"), onOpen: (n) => rtOpenRoute("abstain", n) },
      ]);
      const counts = Object.keys(RT_TIERS).map((t) => rtCount(data, t));
      const ways = gcCard(gcTx("처리 방식", "How judgments are made"), { count: total ? gcTimes(total) : "", cls: "gc-ways" },
        rtBar(counts, total, rtOpenTier),
        gcEl("ul", { className: "fp-list" }, Object.entries(RT_TIERS).map(([tier, def], i) => gcEl("li", null, parts.row({ badge: gcEl("i", { className: `gc-dot tone-${def.tone}`, "aria-hidden": "true" }), title: gcT(def.name), sub: tier === "T2" ? gcTx("규칙과 지난 사례로 정하지 못할 때", "When rules and past cases cannot decide") : gcTx("AI 모델 호출 없음", "No AI model call"), end: total ? `${gcTimes(counts[i])} · ${counts[i] ? gcPct(counts[i], total) : "0%"}` : gcTx("기록 없음", "No record"), onOpen: (n) => rtOpenTier(tier, n) })))));
      const domains = data.domain_breakdown || [];
      const kindRow = (d) => gcEl("li", { hidden: !rt.allKinds && domains.indexOf(d) >= 4 }, gcEl("button", { type: "button", className: "gc-kind gc-row", "data-action-surface": "none", "data-no-float-open": "true", on: { click: (ev) => rtOpenDomain(d, ev.currentTarget) } },
        parts.resource({ name: gcTypeName(d.domain, d.domain_label), icon: gcIcon(d.domain) }), gcEl("span", null, gcTimes(d.total)), rtBar([d.t0_count, d.t1_count, d.t2_count], d.total)));
      const kinds = gcCard(gcTx("대상 종류", "Kinds of target"), { count: domains.length < Number(data.domain_total) ? gcTx(`${data.domain_total}종 중 많은 순 ${domains.length}종`, `Top ${domains.length} of ${data.domain_total}`) : domains.length ? gcTx(`${domains.length}종`, String(domains.length)) : "" },
        domains.length ? gcEl("ul", { className: "fp-list", id: "trustDomainBreakdown" }, domains.map(kindRow))
          : parts.state("empty", { title: gcTx("이 기간에 판단 기록이 없습니다", "There is no judgment in this period") }),
        domains.length > 4 && !rt.allKinds ? gcEl("button", { type: "button", className: "fp-more", "data-action-surface": "none", "data-no-float-open": "true", on: { click: (ev) => {
          rt.allKinds = true;
          const rest = kinds.querySelectorAll("li[hidden]");
          rest.forEach((li) => { li.hidden = false; });
          ev.currentTarget.remove();
          rest[0]?.querySelector("button").focus();
        } } }, gcTx(`${domains.length - 4}종 더 보기`, `Show ${domains.length - 4} more`)) : null);
      const more = gcMore([
        { id: "trustCopyMdBtn", label: gcTx("요약 복사", "Copy summary"), surface: "copy", run: (btn) => govCopyMarkdownSafe(rtSummaryLines(data).join("\n"), gcTx("처리 비율 요약", "Summary of the shares"), btn) },
        { id: "trustListCsvBtn", label: gcTx("판단 기록 CSV", "Judgments as CSV"), surface: "download", run: (btn) => govExportRowsCsv(rtRowsCsv(), "governance-trust-routing.csv", btn) },
        { id: "trustMetricsCsvBtn", label: gcTx("비율 CSV", "Shares as CSV"), surface: "download", run: (btn) => govExportRowsCsv(rtMetricsCsv(data), `governance-trust-routing-metrics-${rt.period}.csv`, btn) },
        { id: "trustExportJsonlBtn", label: gcTx("전체 JSONL", "All as JSONL"), surface: "download", run: (btn) => govExportJsonlSafe(rtJsonl(data), `governance-trust-routing-${rt.period}.jsonl`, btn) },
        { id: "trustChecklistBtn", label: gcTx("AI 판단 점검을 체크리스트에 추가", "Add a check of AI judgments to the checklist"), run: (btn) => govAddChecklistItem(gcTx(`AI 판단 ${gcTimes(rtCount(data, "T2"))}의 원인 확인 (${gcT(RT_PERIODS[rt.period])})`, `Check why AI judged ${gcTimes(rtCount(data, "T2"))} (${gcT(RT_PERIODS[rt.period])})`), { period: rt.period, t2_count: rtCount(data, "T2") }, btn) },
      ]);
      const list = gcCard(gcTx("판단 기록", "Judgments"), {},
        gcEl("div", { className: "gc-tools" },
          gcEl("div", { className: "fp-toolbar" }, gcSearch({ id: "trustEventSearch", label: gcTx("판단 기록 검색", "Search the judgments"), placeholder: gcTx("문제, 대상 검색", "Search problem or target"), value: rt.q, onInput: (q) => { rt.q = q; rt.page = 1; rtDrawList(); } }), more),
          gcEl("div", { id: "trustChips", className: "gc-chip-rows" })),
        gcEl("div", { id: "trustList" }),
        gcEl("p", { className: "gc-note" }, gcTx("드문 판단도 보이도록 방식과 결과마다 최근 40건까지 표시합니다.", "Up to 40 of the latest are listed for each way and result, so that rare ones show too.")));
      list.querySelector(".fp-card-head").append(gcEl("span", { className: "fp-count", id: "trustListCount", role: "status" }));
      const links = gcLinks(
        { panel: "rules", label: gcTx("운영 규칙", "Operating rules"), href: "/governance/rules" },
        { panel: "promotion-gates", label: gcTx("자동화 적용 심사", "Automation review"), href: "/governance/promotion-gates" },
        { panel: "hil-queue", label: gcTx("승인 요청", "Approval requests"), href: "/operations/hil-queue" });
      const foot = gcEl("div", { className: "fp-toolbar" }, links.map((l) => parts.button(l)),
        gcButton(gcTx("보류한 이유 묻기", "Ask why these are on hold"), () => {}, { id: "trustAskAbstainBtn", "data-open-chat-context": "", "data-action-surface": "chat" }));
      host.replaceChildren(head, figures, gcEl("div", { className: "fp-split" }, ways, kinds), list, foot);
      rtDrawList();
    }
