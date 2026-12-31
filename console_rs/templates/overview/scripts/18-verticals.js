// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- RESULTS BY AREA ---------------- */
      const ovVertTx = (ko, en) => window.FdaiParts.tx(ko, en);
      const ovVertCount = (n, unit = "건") => (typeof n === "number" ? ovVertTx(`${fmtNum(n)}${unit}`, fmtNum(n)) : ovVertTx("미측정", "Not measured"));
      const OV_VERT_KEYS = ["resilience", "change-safety", "cost-governance"];
      const OV_VERT_DOMAINS = { all: OV_VERT_KEYS, ops: ["resilience"], security: ["change-safety"], cost: ["cost-governance"] };
      const OV_VERT_AGENTS = {
        resilience: ["heimdall", "Heimdall · Loki"],
        "change-safety": ["forseti", "Forseti · Saga"],
        "cost-governance": ["njord", "Njord · Freyr"],
      };
      let ovVertDomain = "all";
      let ovVertSort = "risk";

      const ovVertArea = (key) => { const v = liveVertData?.verticals?.[key]; return v ? { ...v, key } : null; };
      const ovVertName = (v) => (v.key === "unattributed" ? ovVertTx("영역 미분류", "No area") : ovVertTx(v.title, v.title_en || v.title));
      const ovVertHasRules = (v) => Number(v.rule_count || 0) > 0;
      const ovVertUnusual = (v) => (typeof v.cost?.anomalies === "number" ? v.cost.anomalies : null);
      /** Things to resolve in an area: violations, open incidents and unusual costs. Orders the areas. */
      const ovVertRisk = (v) => Number(v.violated_rules || 0) + Number(v.open_risks || 0) + Number(ovVertUnusual(v) || 0);
      /** Areas of the picked filter, in the picked order. */
      function ovVertAreas() {
        const areas = OV_VERT_DOMAINS[ovVertDomain].map(ovVertArea).filter(Boolean);
        return ovVertSort === "name" ? areas.sort((a, b) => ovVertName(a).localeCompare(ovVertName(b))) : areas.sort((a, b) => ovVertRisk(b) - ovVertRisk(a));
      }
      /** The areas and, when an incident came without an area, one row for those. */
      function ovVertRows() {
        const d = liveVertData || {};
        const rows = ovVertAreas();
        if (ovVertDomain === "all" && Number(d.unattributed_events || 0) > 0) rows.push({ key: "unattributed", rules: [], rule_count: 0, incidents_total: d.unattributed_events, open_risks: d.unattributed_open });
        return rows;
      }
      const ovVertIncidents = (key) => {
        const items = Array.isArray(liveVertData?.incidents?.items) ? liveVertData.incidents.items : [];
        return items.filter((i) => {
          const area = String(i.vertical || "").toLowerCase().replace(/_/g, "-");
          return (key === "unattributed" ? !OV_VERT_KEYS.includes(area) : area === key) && !/^(resolved|closed)$/i.test(String(i.lifecycle_state || i.status || ""));
        });
      };
      /** The same name as on the dashboard. The recorded sentence is English only. */
      function ovVertIncidentName(i) {
        const raw = ovHumanize.clean(i.title || i.summary || i.incident_number);
        const ko = ovFindingProblemKo({ rule_id: i.rule_id, statement: raw }) || raw;
        const en = window.fdaiV1I18n?.translate?.(ko) || "";
        return ovVertTx(ko, en && !/[가-힣]/.test(en) ? en : raw);
      }
      const ovVertIncidentRow = (i) => ({
        badge: window.FdaiParts.severity(i.severity),
        tone: { critical: "critical", high: "sre" }[String(i.severity || "").toLowerCase()],
        title: ovVertIncidentName(i),
        sub: [i.incident_number, window.fdaiTime.short(i.opened_at)].filter(Boolean).join(" · "),
        href: ovBuildItemUrl("incidents", i.incident_id),
      });
      const ovVertLinkOf = (v) => (v.key === "resilience" || v.key === "unattributed" ? { label: ovVertTx("장애 대응 열기", "Open the incidents"), href: "/operations/incidents" }
        : v.key === "cost-governance" ? { label: ovVertTx("비용 거버넌스 열기", "Open cost governance"), href: "/overview/cost-governance" }
          : { label: ovVertTx("운영 규칙 열기", "Open the rule catalog"), href: "/governance/rules" });
      const ovVertMoney = (v, key) => (typeof v.cost?.[key] === "number" ? ovCostMoney(v.cost[key], v.cost.currency) : ovVertTx("미측정", "Not measured"));

      const ovVertTable = ovPagedTable({
        tableId: "tbl-ov-verticals",
        open: (v, tr) => ovVertOpen(v, tr),
        rowAttrs: (v) => ({ "data-vert-row": v.key }),
        columns: [
          { key: "vertical", cls: "cell-strong", value: ovVertName, cell: ovVertName },
          { key: "events", cls: "ov-num-cell", value: (v) => (ovVertHasRules(v) ? v.observed_events : null), cell: (v) => (ovVertHasRules(v) ? fmtNum(v.observed_events) : ovVertTx("규칙 없음", "No rules")) },
          { key: "violated", cls: "ov-num-cell cell-strong", value: (v) => (ovVertHasRules(v) ? v.violated_rules : null), cell: (v) => (ovVertHasRules(v) ? fmtNum(v.violated_rules) : ovVertTx("규칙 없음", "No rules")) },
          { key: "compliant", cls: "ov-num-cell", value: (v) => (ovVertHasRules(v) ? v.compliant_or_auto : null), cell: (v) => (ovVertHasRules(v) ? fmtNum(v.compliant_or_auto) : ovVertTx("규칙 없음", "No rules")) },
          { key: "rate", cls: "ov-num-cell", value: (v) => v.auto_rate_pct, cell: (v) => ovPctText(v.auto_rate_pct) || (ovVertHasRules(v) ? ovVertTx("판단 못 함", "Undecided") : ovVertTx("규칙 없음", "No rules")) },
          { key: "risks", cls: "ov-num-cell", value: (v) => v.open_risks, cell: (v) => ovVertCount(v.open_risks) },
          { key: "savings", cls: "ov-num-cell", value: (v) => v.verified_savings, cell: (v) => (v.key !== "cost-governance" ? ovVertTx("해당 없음", "Does not apply") : typeof v.verified_savings === "number" ? ovCostMoney(v.verified_savings, v.cost?.currency) : ovVertTx("미측정", "Not measured")) },
        ],
      });
      const ovVertRuleTable = ovPagedTable({
        tableId: "ovVertRuleTable",
        open: (r, tr) => ovOutOpenRule(r, tr),
        rowAttrs: (r) => ({ "data-rule-id": r.id || "" }),
        page: 10,
        columns: [
          { key: "rule", cls: "cell-strong", value: ovOutRuleName, cell: ovOutRuleName },
          { key: "violated", cls: "ov-num-cell cell-strong", value: (r) => Number(r.violated || 0), cell: (r) => fmtNum(r.violated) },
          { key: "evaluated", cls: "ov-num-cell", value: (r) => Number(r.evaluated || 0), cell: (r) => fmtNum(r.evaluated) },
          { key: "pass", cls: "ov-num-cell", value: ovRulePass, cell: (r) => ovPctText(ovRulePass(r)) || ovVertTx("판단 못 함", "Undecided") },
        ],
      });

      function ovVertSummary(v) {
        const open = Number(v.open_risks || 0);
        if (v.key === "unattributed") return ovVertTx(`영역을 정하지 못한 장애가 ${fmtNum(v.incidents_total)}건 있습니다. 다른 영역의 숫자에는 넣지 않았습니다.`, `${fmtNum(v.incidents_total)} incidents have no area. They are not part of the other numbers.`);
        if (v.key === "cost-governance" && !ovVertHasRules(v)) {
          return v.cost && typeof v.cost.month === "number"
            ? ovVertTx(`이번 달 비용은 ${ovVertMoney(v, "month")}이고, 월말에는 ${ovVertMoney(v, "month_expected")}가 될 것 같습니다. 이 영역에는 점검 규칙이 없습니다.`, `This month cost ${ovVertMoney(v, "month")} so far and is expected to end at ${ovVertMoney(v, "month_expected")}. This area has no rules to check.`)
            : ovVertTx("비용 기록이 아직 없습니다. 이 영역에는 점검 규칙도 없습니다.", "No costs are stored yet, and this area has no rules to check.");
        }
        return ovVertTx(`${ovOutPeriodText()} 점검에서 위반 ${fmtNum(v.violated_rules)}건을 찾았고, 열린 장애가 ${typeof v.open_risks === "number" ? `${fmtNum(open)}건 있습니다` : "몇 건인지는 읽지 못했습니다"}.`,
          `${ovOutPeriodText()}: ${fmtNum(v.violated_rules)} violations and ${typeof v.open_risks === "number" ? fmtNum(open) : "an unknown number of"} open incidents.`);
      }

      function ovVertOpen(v, trigger) {
        const worst = ovOutWorst(v.rules || []);
        const incidents = ovVertIncidents(v.key);
        const isCost = v.key === "cost-governance";
        const risk = ovVertRisk(v);
        return window.FdaiParts.drawer.open({
          id: `vertical:${v.key}`,
          title: ovVertName(v),
          badge: { text: ovVertHasRules(v) ? ovVertTx(`위반 ${fmtNum(v.violated_rules)}건`, `${fmtNum(v.violated_rules)} violations`) : isCost ? ovVertTx(`이상 비용 ${ovVertCount(ovVertUnusual(v))}`, `Unusual costs: ${ovVertCount(ovVertUnusual(v))}`) : ovVertCount(v.incidents_total), tone: risk ? "sre" : "neutral" },
          summary: ovVertSummary(v),
          facts: [
            ...(isCost ? [[ovVertTx("이번 달 비용", "Cost of this month"), ovVertMoney(v, "month")], [ovVertTx("월말 예상", "Expected at month end"), ovVertMoney(v, "month_expected")], [ovVertTx("이상 비용 (30일)", "Unusual costs (30 days)"), ovVertCount(ovVertUnusual(v))]] : []),
            ...(ovVertHasRules(v) ? [
              [ovVertTx("점검", "Checks"), ovVertCount(v.observed_events)],
              [ovVertTx("준수율", "Rules met"), ovPctText(v.auto_rate_pct) || null, ovVertTx("판단한 점검이 없습니다", "No decided check")],
              [ovVertTx("판단 못 함", "Undecided"), ovVertCount(v.abstained)],
              [ovVertTx("규칙", "Rules"), ovVertCount(v.rule_count, "개")],
            ] : []),
            [ovVertTx("열린 장애", "Open incidents"), typeof v.open_risks === "number" ? ovVertCount(v.open_risks) : null],
            ...(typeof v.incidents_new === "number" ? [[ovVertTx("기간 안에 생긴 장애", "New incidents in the period"), ovVertCount(v.incidents_new)]] : []),
          ],
          sections: [
            ...(worst.length ? [{ title: ovVertTx("위반이 많은 규칙", "Rules with the most violations"), count: ovVertCount(worst.length, "개"), list: worst.map(ovOutRuleRow) }] : []),
            ...(incidents.length ? [{ title: ovVertTx("열린 장애", "Open incidents"), count: ovVertCount(incidents.length), list: ovPanelRows(incidents.map(ovVertIncidentRow)) }] : []),
          ],
          next: {
            text: isCost ? (risk ? ovVertTx("비용 거버넌스에서 평소보다 늘어난 서비스를 확인하세요.", "See in cost governance which services cost more than usual.") : ovVertTx("할 일은 없습니다.", "Nothing needs to be done."))
              : v.open_risks ? ovVertTx("열린 장애부터 확인하고, 그다음 위반이 많은 규칙을 고치세요.", "Start with the open incidents, then correct the rules with the most violations.")
                : v.violated_rules ? ovVertTx("위반이 많은 규칙부터 열어 대상 리소스를 고치세요.", "Open the rule with the most violations and correct its resources.") : ovVertTx("할 일은 없습니다.", "Nothing needs to be done."),
            links: [
              ovVertLinkOf(v),
              ...(v.key === "resilience" ? [{ label: ovVertTx("운영 규칙 열기", "Open the rule catalog"), href: "/governance/rules" }] : []),
              ...(v.key === "change-safety" && v.open_risks ? [{ label: ovVertTx("장애 대응 열기", "Open the incidents"), href: "/operations/incidents" }] : []),
              ...(v.violated_rules ? [ovCostQueueLink(), { label: ovVertTx("리소스 목록 열기", "Open the resource list"), href: v.key === "resilience" ? "/overview/resources?status=failed" : "/overview/resources" }].filter(Boolean) : []),
            ],
          },
          context: { entity_kind: "metric" },
        }, trigger);
      }

      function ovVertDrawCards() {
        const cards = ovVertAreas();
        document.getElementById("ovVerticalCards").replaceChildren(...cards.map((v) => {
          const isCost = v.key === "cost-governance";
          const money = isCost && typeof v.cost?.month === "number";
          const card = window.FdaiParts.figure({
            label: ovVertName(v),
            value: money ? ovVertMoney(v, "month") : ovVertHasRules(v) ? v.violated_rules : null,
            unit: money ? "" : ovVertTx("건 위반", "violations"),
            note: isCost ? (money ? ovVertTx(`이번 달 비용 · 이상 비용 ${ovVertCount(ovVertUnusual(v))}`, `This month · unusual costs: ${ovVertCount(ovVertUnusual(v))}`) : ovVertTx("비용 기록이 아직 없습니다", "No costs are stored yet"))
              : ovVertTx(`준수율 ${ovPctText(v.auto_rate_pct) || "판단 못 함"} · 열린 장애 ${ovVertCount(v.open_risks)}`, `${ovPctText(v.auto_rate_pct) || "Undecided"} met · open incidents: ${ovVertCount(v.open_risks)}`),
            onOpen: () => ovVertSelect(v.key, true),
          });
          const on = v.key === activeVerticalKey;
          card.classList.add("ov-vert-card");
          card.classList.toggle("is-selected", on);
          card.setAttribute("role", "tab");
          card.setAttribute("aria-selected", String(on));
          card.setAttribute("data-vert-key", v.key);
          card.tabIndex = on || !cards.some((c) => c.key === activeVerticalKey) ? 0 : -1;
          return card;
        }));
      }

      function ovVertDrawDetail() {
        const v = ovVertArea(activeVerticalKey);
        if (!v || !window.FdaiParts) return;
        const isCost = v.key === "cost-governance";
        const link = ovVertLinkOf(v);
        const a = document.getElementById("ovVertDetailLink");
        a.textContent = link.label;
        a.href = link.href;
        document.getElementById("ovVertDetailTitle").textContent = ovVertName(v);
        document.getElementById("ovVertDetailDesc").textContent = isCost && v.cost?.settled_until ? ovVertTx(`${ovCostDate(v.cost.settled_until)}까지 확정된 비용`, `Final costs up to ${ovCostDate(v.cost.settled_until)}`) : ovOutPeriodText();
        const open = window.FdaiParts.button({ label: ovVertTx("자세히 보기", "Show details"), onClick: () => ovVertOpen(v, open) });
        open.id = "ovVertOpenBtn";
        document.getElementById("ovVertMetrics").replaceChildren(
          ...(isCost ? [
            ovKvRow(ovVertTx("이번 달 비용", "Cost of this month"), ovVertMoney(v, "month")),
            ovKvRow(ovVertTx("월말 예상", "Expected at month end"), ovVertMoney(v, "month_expected")),
            ovKvRow(ovVertTx("이상 비용 (최근 30일)", "Unusual costs (last 30 days)"), ovVertCount(ovVertUnusual(v))),
            ovKvRow(ovVertTx("청구서로 확인한 절감액", "Savings confirmed by the bill"), ovVertTx("미측정", "Not measured")),
          ] : [
            ovShareRow({ label: ovVertTx("준수율", "Rules met"), value: ovVertTx(`${ovPctText(v.auto_rate_pct) || "판단 못 함"} · 판단 ${fmtNum(v.compliant_or_auto + v.violated_rules)}건 중 ${fmtNum(v.compliant_or_auto)}건`, `${ovPctText(v.auto_rate_pct) || "Undecided"} · ${fmtNum(v.compliant_or_auto)} of ${fmtNum(v.compliant_or_auto + v.violated_rules)} decided`), pct: v.auto_rate_pct, color: "--sig-live" }),
            ovKvRow(ovVertTx("판단 못 함", "Undecided"), ovVertCount(v.abstained)),
            ovKvRow(ovVertTx("열린 장애", "Open incidents"), ovVertCount(v.open_risks), v.open_risks ? "sre" : ""),
            ovKvRow(ovVertTx("기간 안에 생긴 장애", "New incidents in the period"), ovVertCount(v.incidents_new)),
          ]), open);
        document.getElementById("ovVertRulesBox").hidden = !ovVertHasRules(v);
        const input = document.getElementById("ovVertRuleSearch");
        const q = input.value.trim().toLowerCase();
        document.getElementById("ovVertRuleSearchClear").hidden = !q;
        const bad = ovOutWorst(v.rules || []);
        ovVertRuleTable.set(bad.filter((r) => !q || [ovOutRuleName(r), r.name, r.id].some((x) => String(x || "").toLowerCase().includes(q))), q ? ovVertTx("조건에 맞는 규칙이 없습니다.", "No rule matches.") : ovVertTx("위반이 있는 규칙이 없습니다.", "No rule is violated."));
      }

      function ovVertDrawTable() {
        if (!liveVertData || !window.FdaiParts) return;
        const q = document.getElementById("ovVertSearch").value.trim().toLowerCase();
        document.getElementById("ovVertSearchClear").hidden = !q;
        ovVertTable.set(ovVertRows().filter((v) => !q || [ovVertName(v), v.title, v.title_en].some((x) => String(x || "").toLowerCase().includes(q))), q ? ovVertTx("조건에 맞는 영역이 없습니다.", "No area matches.") : ovVertTx("표시할 영역이 없습니다.", "There is no area to show."));
      }

      function ovVertDrawChrome() {
        [["data-vert-period", outPeriod], ["data-vert-domain", ovVertDomain], ["data-vert-sort", ovVertSort]].forEach(([attr, on]) => document.querySelectorAll(`button[${attr}]`).forEach((b) => {
          const hit = b.getAttribute(attr) === on;
          b.classList.toggle("is-active", hit);
          b.setAttribute("aria-pressed", String(hit));
        }));
      }

      function ovVertDrawSide() {
        const parts = window.FdaiParts;
        const incidents = [...OV_VERT_KEYS, "unattributed"].flatMap(ovVertIncidents);
        // Without the list of incidents their number is still known. An unread list must not look like "none open".
        const open = liveVertData?.incidents ? 0 : [...OV_VERT_KEYS, "unattributed"].reduce((n, key) => n + (Number(ovVertArea(key)?.open_risks) || 0), 0);
        const unread = open ? [{ title: ovVertTx(`열린 장애 ${fmtNum(open)}건`, `Open incidents: ${fmtNum(open)}`), sub: ovVertTx("장애 목록을 불러오지 못했습니다. 장애 대응 화면에서 확인하세요.", "The incident list could not be loaded. See the Incidents screen."), href: "/operations/incidents" }] : [];
        const worst = ovOutWorst(OV_VERT_KEYS.flatMap((key) => ovVertArea(key)?.rules || []));
        document.getElementById("ovVertFirst").replaceChildren(parts.list([...incidents.slice(0, 3).map(ovVertIncidentRow), ...unread, ...worst.slice(0, 5).map((r) => ({ ...ovOutRuleRow(r), title: ovOutRuleName(r) }))], { empty: ovVertTx("먼저 확인할 일이 없습니다", "Nothing to check first") }));
        document.getElementById("ovVertAgents").replaceChildren(...OV_VERT_KEYS.map(ovVertArea).filter(Boolean).map((v) => {
          const row = ovKvRow("", OV_VERT_AGENTS[v.key][1]);
          row.firstChild.append(parts.resource({ name: ovVertName(v), icon: `/agent-icons/${OV_VERT_AGENTS[v.key][0]}.svg` }));
          return row;
        }));
        const d = liveVertData;
        document.getElementById("ovVertBasis").replaceChildren(
          ovKvRow(ovVertTx("규칙 점검", "Rule checks"), ovVertTx("운영 성과와 같은 기록", "Same records as operating outcomes")),
          ovKvRow(ovVertTx("마지막 점검", "Last check"), ovHumanize.timestamp(d.checked_at) || ovVertTx("기록 없음", "No record")),
          ovKvRow(ovVertTx("영역을 정하지 못한 장애", "Incidents without an area"), ovVertCount(d.unattributed_events)),
          ovKvRow(ovVertTx("절감액", "Savings"), ovVertTx("청구서로 확인한 금액만", "Only what the bill confirms")),
          ...(ovScopePicked(d) ? [createEl("p", "fp-figure-note", ovVertTx("코드 보안 점검은 구독에 속하지 않아 뺐습니다.", "Code security checks belong to no subscription, so they are left out."))] : []),
        );
      }

      function applyLiveVerticals(data) {
        liveVertData = data;
        ovWithParts(() => {
          if (liveVertData !== data) return;
          const areas = OV_VERT_KEYS.map(ovVertArea).filter(Boolean);
          const sum = (key) => areas.reduce((n, v) => n + Number(v[key] || 0), 0);
          document.getElementById("ovVertTotals").textContent = ovVertTx(`점검 ${fmtNum(sum("observed_events"))}건 · 위반 ${fmtNum(sum("violated_rules"))}건`, `${fmtNum(sum("observed_events"))} checks · ${fmtNum(sum("violated_rules"))} violations`);
          document.getElementById("ovVertPeriodNote").textContent = `${ovOutPeriodText()} · ${ovScopeText(data)}`;
          ovVertDrawChrome();
          ovVertDrawCards();
          ovVertDrawDetail();
          ovVertDrawTable();
          ovVertDrawSide();
          window.FdaiParts.drawer.onLink("verticals", (raw) => {
            const id = String(raw).replace(/^vertical:/, "");
            const hit = ovVertArea(id) || (id === "unattributed" ? ovVertRows().find((v) => v.key === id) : null);
            if (hit) return ovVertOpen(hit);
            const rule = OV_VERT_KEYS.flatMap((key) => ovVertArea(key)?.rules || []).find((r) => String(r.id || "").toLowerCase() === id.replace(/^rule:/, "").toLowerCase());
            return rule ? ovOutOpenRule(rule) : false;
          });
        });
      }

      /** The screen without figures: still loading, or not measured. */
      function resetVerticals(msg, waiting) {
        liveVertData = null;
        ovWithParts(() => {
          if (liveVertData) return;
          const parts = window.FdaiParts;
          ovVertDrawChrome();
          document.getElementById("ovVerticalCards").replaceChildren(...[["운영 안정성", "Reliability"], ["보안 · 변경 안전", "Security and change safety"], ["비용 관리", "Cost"]].map(([ko, en]) => parts.figure({ label: parts.tx(ko, en) })));
          ["ovVertTotals", "ovVertPeriodNote", "ovVertDetailDesc"].forEach((id) => { document.getElementById(id).textContent = ""; });
          document.getElementById("ovVertMetrics").replaceChildren(waiting ? parts.loading(4) : parts.state("unavailable", { text: msg, onRetry: () => hydrateActivePanel("verticals", { force: true }) }));
          document.getElementById("ovVertRulesBox").hidden = true;
          document.getElementById("ovVertFirst").replaceChildren(waiting ? parts.loading(3) : parts.state("unavailable", { text: msg }));
          ["ovVertAgents", "ovVertBasis"].forEach((id) => document.getElementById(id).replaceChildren(waiting ? parts.loading(2) : ovKvRow(parts.tx("상태", "State"), parts.tx("미측정", "Not measured"))));
          ovVertTable.set([], msg);
        });
      }

      function ovVertSelect(key, fromUser) {
        const changed = activeVerticalKey !== key;
        activeVerticalKey = key;
        if (fromUser) window.FdaiUrlState?.set?.({ vertical: key !== "resilience" ? key : null, item: null }, { push: changed });
        if (!liveVertData || !window.FdaiParts) return;
        document.getElementById("ovVertRuleSearch").value = "";
        ovVertDrawCards();
        ovVertDrawDetail();
        if (fromUser) document.querySelector(`#ovVerticalCards [data-vert-key="${key}"]`)?.focus();
      }

      function ovVertSetView(next, fromUrl) {
        if (OV_VERT_DOMAINS[next.domain]) ovVertDomain = next.domain;
        if (["risk", "name"].includes(next.sort)) ovVertSort = next.sort;
        if (!fromUrl) window.FdaiUrlState?.set?.({ vdom: ovVertDomain !== "all" ? ovVertDomain : null, vsort: ovVertSort !== "risk" ? ovVertSort : null });
        // A filter that hides the selected area selects the one that is left.
        if (!OV_VERT_DOMAINS[ovVertDomain].includes(activeVerticalKey)) activeVerticalKey = OV_VERT_DOMAINS[ovVertDomain][0];
        ovVertDrawChrome();
        if (!liveVertData || !window.FdaiParts) return;
        ovVertDrawCards();
        ovVertDrawDetail();
        ovVertDrawTable();
      }
      document.querySelectorAll("button[data-vert-domain]").forEach((b) => b.addEventListener("click", () => ovVertSetView({ domain: b.getAttribute("data-vert-domain") })));
      document.querySelectorAll("button[data-vert-sort]").forEach((b) => b.addEventListener("click", () => ovVertSetView({ sort: b.getAttribute("data-vert-sort") })));
      document.querySelectorAll("button[data-vert-period]").forEach((b) => b.addEventListener("click", () => {
        const next = b.getAttribute("data-vert-period");
        const changed = outPeriod !== next;
        outPeriod = next;
        window.FdaiUrlState?.set?.({ period: next !== "30d" ? next : null }, { push: changed });
        ovVertDrawChrome();
        hydrateActivePanel("verticals", { force: true });
      }));
      document.getElementById("ovVerticalCards")?.addEventListener("keydown", (ev) => {
        const cards = [...ev.currentTarget.querySelectorAll("[data-vert-key]")];
        const at = cards.indexOf(document.activeElement);
        const to = { ArrowRight: at + 1, ArrowDown: at + 1, ArrowLeft: at - 1, ArrowUp: at - 1, Home: 0, End: cards.length - 1 }[ev.key];
        if (at < 0 || to === undefined) return;
        ev.preventDefault();
        ovVertSelect(cards[(to + cards.length) % cards.length].getAttribute("data-vert-key"), true);
      });
      [["ovVertSearch", ovVertDrawTable], ["ovVertRuleSearch", ovVertDrawDetail]].forEach(([id, draw]) => {
        const input = document.getElementById(id);
        input?.addEventListener("input", draw);
        document.getElementById(`${id}Clear`)?.addEventListener("click", () => { input.value = ""; draw(); input.focus(); });
      });

      const ovVertNothing = () => window.fdaiAnnounce?.(ovVertTx("아직 불러온 점검 결과가 없습니다.", "No check results are loaded yet."));
      document.getElementById("ovVertCopyMdBtn")?.addEventListener("click", () => {
        if (!liveVertData) return ovVertNothing();
        window.fdaiCopyText?.([
          `## ${ovVertTx("영역별 성과", "Results by area")} (${ovOutPeriodText()} · ${ovScopeText(liveVertData)})`,
          ...ovVertRows().map((v) => `- **${ovVertName(v)}**: ${ovVertSummary(v)}${v.key === "cost-governance" ? ` ${ovVertTx("이상 비용", "Unusual costs")}: ${ovVertCount(ovVertUnusual(v))}` : ""}`),
        ].join("\n"), ovVertTx("영역별 성과 요약", "Summary of the areas"));
      });
      document.getElementById("ovVertCopyJsonBtn")?.addEventListener("click", () => {
        const v = ovVertArea(activeVerticalKey);
        if (!v) return ovVertNothing();
        ovCopyJsonSafe({
          panel: "verticals", mode: "live", period: outPeriod, area: v.key, rules: v.rule_count, checks: v.observed_events, violations: v.violated_rules, met: v.compliant_or_auto,
          undecided: v.abstained, met_pct: v.auto_rate_pct, open_incidents: v.open_risks, cost: v.cost || null, verified_savings: v.verified_savings,
        }, ovVertTx("선택한 영역 요약", "Summary of the selected area"));
      });
      document.getElementById("ovVertCsvBtn")?.addEventListener("click", () => {
        if (!liveVertData) return ovVertNothing();
        ovSaveCsv([
          ["area", "name", "checks", "violations", "met", "undecided", "met_pct", "open_incidents", "month_to_date_cost", "currency", "verified_savings"],
          ...ovVertRows().map((v) => [v.key, ovVertName(v), ...(ovVertHasRules(v) ? [v.observed_events, v.violated_rules, v.compliant_or_auto, v.abstained, v.auto_rate_pct ?? ""] : ["", "", "", "", ""]), v.open_risks ?? "", v.cost?.month ?? "", v.cost?.currency ?? "", v.verified_savings ?? ""]),
        ], "fdai-verticals-comparison.csv");
      });
      document.getElementById("ovVertChecklistBtn")?.addEventListener("click", () => {
        const v = ovVertArea(activeVerticalKey);
        if (!v) return ovVertNothing();
        const what = ovVertHasRules(v) ? ovVertTx(`위반 ${fmtNum(v.violated_rules)}건, 열린 장애 ${ovVertCount(v.open_risks)}`, `${fmtNum(v.violated_rules)} violations, open incidents: ${ovVertCount(v.open_risks)}`) : ovVertTx(`이상 비용 ${ovVertCount(ovVertUnusual(v))}`, `unusual costs: ${ovVertCount(ovVertUnusual(v))}`);
        ovAddChecklistItem(ovVertTx(`[${ovVertName(v)}] ${what} 확인`, `[${ovVertName(v)}] Check ${what}`), `/overview/verticals${v.key !== "resilience" ? `?vertical=${v.key}` : ""}`);
      });
      window.addEventListener("fdai:i18n-ready", () => { if (liveVertData) applyLiveVerticals(liveVertData); });
      // The picker gets the names of the subscriptions after the figures of the first screen.
      if (globalSub) {
        new MutationObserver(() => {
          [[liveOutData, applyLiveOutcomes], [liveCtrlData, applyLiveControlAssurance], [liveVertData, applyLiveVerticals]].forEach(([data, draw]) => { if (ovScopePicked(data)) draw(data); });
        }).observe(globalSub, { childList: true });
      }

