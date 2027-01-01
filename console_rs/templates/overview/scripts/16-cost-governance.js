// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ---------------- COST GOVERNANCE ---------------- */
      // <ov-cost-figures>
      /** Money in the currency of the bill. An amount above zero never reads as zero. */
      function ovCostMoney(value, currency) {
        if (typeof value !== "number" || !Number.isFinite(value)) return "";
        const text = (n) => new Intl.NumberFormat("en-US", { style: "currency", currency: currency || "USD" }).format(n);
        const size = Math.abs(value);
        const least = 10 ** -new Intl.NumberFormat("en-US", { style: "currency", currency: currency || "USD" }).resolvedOptions().maximumFractionDigits;
        return size > 0 && size < least / 2 ? `<${text(least)}` : text(value);
      }
      /** How a week compares with the week before it: difference, and share or multiple of the earlier week. */
      function ovCostChange(now, before) {
        if (typeof now !== "number" || typeof before !== "number") return null;
        const diff = now - before;
        if (Math.abs(diff) < 0.005) return { diff: 0, kind: "same" };
        if (before < 0.005) return { diff, kind: "new" };
        const ratio = now / before;
        return ratio >= 3 ? { diff, kind: "times", ratio } : { diff, kind: "share", pct: (ratio - 1) * 100 };
      }
      /** One entry for each service of a subscription, with its days, newest first. The largest rise comes first. */
      function ovCostUnusual(items) {
        const found = new Map();
        (Array.isArray(items) ? items : []).forEach((a) => {
          const key = a.kind === "budget" ? `budget|${a.scope}|${a.month}|${a.state}` : `${a.scope}|${a.service}`;
          const hit = found.get(key) || { key, scope: a.scope, scope_name: a.scope_name, service: a.service, budget: a.kind === "budget", days: [] };
          hit.days.push(a);
          found.set(key, hit);
        });
        return [...found.values()].map((hit) => {
          hit.days.sort((a, b) => String(b.day || b.recorded_at || "").localeCompare(String(a.day || a.recorded_at || "")));
          const last = hit.days[0];
          const usual = hit.budget ? Number(last.budget || 0) : Number(last.expected_amount || 0);
          const now = hit.budget && last.state !== "used_up" ? Number(last.expected_amount || 0) : Number(last.amount || 0);
          return { ...hit, last, usual, now, rise: now - usual };
        }).sort((a, b) => Number(b.budget) - Number(a.budget) || Math.abs(b.rise) - Math.abs(a.rise));
      }
      /** Every day from the first to the last one. A day without a record has no amount. */
      function ovCostDays(daily) {
        const rows = (Array.isArray(daily) ? daily : []).filter((d) => /^\d{4}-\d{2}-\d{2}$/.test(d.day));
        if (!rows.length) return [];
        const byDay = new Map(rows.map((d) => [d.day, d]));
        const end = Date.parse(rows[rows.length - 1].day);
        const out = [];
        for (let ms = Date.parse(rows[0].day); ms <= end; ms += 86400e3) {
          const day = new Date(ms).toISOString().slice(0, 10);
          out.push(byDay.get(day) || { day, amount: null, incomplete: false });
        }
        return out;
      }
      // </ov-cost-figures>

      const ovCostTx = (ko, en) => window.FdaiParts.tx(ko, en);
      const ovCostCur = () => liveCostData?.spend?.currency || "USD";
      const ovCostText = (v) => ovCostMoney(v, ovCostCur());
      const ovCostPane = () => (["overview", "efficiency", "cases", "outcomes"].includes(activeCostSurface) ? activeCostSurface : "overview");
      let ovCostList = "service";
      let ovCostOnlyUnusual = false;

      function ovCostDate(day) {
        const at = Date.parse(`${String(day || "").slice(0, 10)}T00:00:00Z`);
        return Number.isFinite(at) ? new Date(at).toLocaleDateString(ovLlmIsEn() ? "en-US" : "ko-KR", { month: ovLlmIsEn() ? "short" : "long", day: "numeric", timeZone: "UTC" }) : "";
      }
      const ovCostRange = (from, to) => ovCostTx(`${ovCostDate(from)} ~ ${ovCostDate(to)}`, `${ovCostDate(from)} to ${ovCostDate(to)}`);
      const ovCostMonthRange = (s) => ovCostRange(`${String(s.settled_until).slice(0, 8)}01`, s.settled_until);
      const ovCostWeekRange = (s, back = 0) => {
        const end = Date.parse(s.settled_until) - back * 86400e3;
        const day = (ms) => new Date(ms).toISOString().slice(0, 10);
        return Number.isFinite(end) ? ovCostRange(day(end - 6 * 86400e3), day(end)) : "";
      };

      function ovCostChangeText(now, before) {
        const c = ovCostChange(now, before);
        if (!c) return "";
        if (c.kind === "same") return ovCostTx("변화 없음", "No change");
        const money = `${c.diff > 0 ? "+" : "-"}${ovCostText(Math.abs(c.diff))}`;
        if (c.kind === "new") return ovCostTx(`${money} (새로 발생)`, `${money} (new)`);
        if (c.kind === "times") return ovCostTx(`${money} (${c.ratio.toFixed(1)}배)`, `${money} (${c.ratio.toFixed(1)} times)`);
        return `${money} (${c.pct > 0 ? "+" : "-"}${Math.abs(c.pct).toFixed(0)}%)`;
      }

      /** The rows of the list that is picked: services, or subscriptions. */
      function ovCostRows(data) {
        const s = data?.spend;
        if (!s) return [];
        const unusual = ovCostUnusual(data.anomalies?.items);
        const count = (test) => unusual.filter(test).length;
        const share = (v) => (s.month > 0 ? (v / s.month) * 100 : null);
        return ovCostList === "scope"
          ? (s.scopes || []).map((r) => ({ ...r, isScope: true, share: share(r.month), alerts: count((a) => a.scope === r.id) }))
          : (s.services || []).map((r) => ({ ...r, share: share(r.month), alerts: count((a) => a.service === r.name) })).sort((a, b) => b.month - a.month);
      }
      const ovCostFind = (values) => {
        const q = String(document.getElementById("ovCostSpendSearch")?.value || "").trim().toLowerCase();
        return !q || values.some((v) => String(v || "").toLowerCase().includes(q));
      };
      function ovCostShown(data) {
        const s = data?.spend;
        const scopesOf = (name) => (s?.by_scope_and_service || []).filter((m) => m.service === name).map((m) => (s.scopes || []).find((x) => x.id === m.scope)?.name);
        return ovCostRows(data).filter((r) => (!ovCostOnlyUnusual || r.alerts) && ovCostFind(r.isScope ? [r.name] : [r.name, ...scopesOf(r.name)]));
      }
      const ovCostGroups = (data) => (Array.isArray(data?.inventory_groups) ? data.inventory_groups : []).filter((g) => ovCostFind([g.group]));

      const ovCostScopeIcon = "/azure-icons/subscriptions.svg";
      // Service names of the Azure bill. The first name that is part of the service gives the icon.
      const OV_COST_ICONS = [
        ["foundry", "ai-foundry"], ["openai", "azure-openai"], ["virtual machine", "virtual-machine"], ["container app", "container-apps"], ["container reg", "container-registry"],
        ["kubernetes", "kubernetes-services"], ["storage", "storage-account"], ["backup", "disk-snapshots"], ["virtual network", "virtual-network"], ["nat gateway", "nat"], ["vpn gateway", "virtual-network-gateway"],
        ["bastion", "bastion"], ["firewall", "firewall"], ["load balancer", "load-balancer"], ["application gateway", "application-gateway"], ["postgresql", "postgresql"], ["mysql", "mysql-server"], ["cosmos", "cosmos-db"],
        ["sql", "sql-database"], ["redis", "cache-redis"], ["event hub", "event-hubs"], ["event grid", "event-grid-topics"], ["service bus", "service-bus"], ["defender", "policy"], ["dns", "dns-zones"], ["logic app", "logic-apps"],
        ["functions", "function-apps"], ["app service", "app-service-plans"], ["key vault", "key-vault"], ["api management", "api-management-services"], ["log analytics", "monitor"], ["monitor", "monitor"], ["grafana", "managed-grafana"],
      ];
      const ovCostServiceIcon = (name) => {
        const n = String(name || "").toLowerCase();
        return `/azure-icons/${OV_COST_ICONS.find(([part]) => n.includes(part))?.[1] || "resource-graph"}.svg`;
      };
      const ovCostNameNode = (r) => window.FdaiParts.resource({ name: r.name, icon: r.isScope ? ovCostScopeIcon : ovCostServiceIcon(r.name) });

      const ovCostTable = ovPagedTable({
        tableId: "ovCostSpendTable",
        page: 12,
        open: (r, tr) => (r.isScope ? ovCostOpenScope(r, tr) : ovCostOpenService(r, tr)),
        rowAttrs: (r) => ({ "data-cost-row": r.isScope ? "scope" : "service" }),
        columns: [
          { key: "name", cls: "cell-strong", value: (r) => r.name, cell: ovCostNameNode },
          { key: "month", cls: "ov-num-cell cell-strong", value: (r) => r.month, cell: (r) => ovCostText(r.month) },
          { key: "share", cls: "ov-num-cell", value: (r) => r.share, cell: (r) => (r.share > 0 && r.share < 0.1 ? "<0.1%" : ovPctText(r.share)) },
          { key: "week", cls: "ov-num-cell", value: (r) => r.last_7_days, cell: (r) => ovCostText(r.last_7_days) },
          { key: "change", cls: "ov-num-cell", value: (r) => r.last_7_days - r.previous_7_days, cell: (r) => ovCostChangeText(r.last_7_days, r.previous_7_days) },
          { key: "alerts", value: (r) => r.alerts, cell: (r) => (r.alerts ? window.FdaiParts.badge(r.isScope ? ovCostTx(`서비스 ${fmtNum(r.alerts)}개`, `${fmtNum(r.alerts)} services`) : ovCostTx("평소보다 많음", "Above usual"), "sre") : ovCostTx("없음", "None")) },
        ],
      });
      const ovCostGroupTable = ovPagedTable({
        tableId: "ovCostGroupTable",
        page: 12,
        open: (g, tr) => ovCostOpenGroup(g, tr),
        columns: [
          { key: "group", cls: "cell-strong", value: (g) => g.group, cell: (g) => window.FdaiParts.resource({ name: g.group, icon: "/azure-icons/resource-groups.svg" }) },
          { key: "count", cls: "ov-num-cell", value: (g) => Number(g.resource_count || 0), cell: (g) => fmtNum(g.resource_count) },
          { key: "cost", value: () => null, cell: () => ovCostTx("수집하지 않음", "Not collected") },
        ],
      });

      const OV_COST_RUN_STATES = {
        completed: ["완료", "Done", "live"], succeeded: ["완료", "Done", "live"], healthy: ["완료", "Done", "live"],
        failed: ["실패", "Failed", "sec"], disabled: ["꺼져 있어 실행 안 함", "Turned off", "neutral"], skipped: ["실행 안 함", "Skipped", "neutral"],
        running: ["실행 중", "Running", "human"],
      };
      const ovCostRunState = (r) => OV_COST_RUN_STATES[String(r.status || "").toLowerCase()] || ["상태 기록 없음", "No state recorded", "neutral"];
      const ovCostRunTable = ovPagedTable({
        tableId: "tbl-cost-eff",
        open: (r, tr) => ovCostOpenRun(r, tr),
        columns: [
          { key: "at", value: (r) => r.recorded_at || "", cell: (r) => window.fdaiTime.short(r.recorded_at) },
          { key: "scope", cls: "cell-strong", value: (r) => r.scope_label, cell: (r) => window.FdaiParts.resource({ name: r.scope_label, icon: ovCostScopeIcon }) },
          { key: "status", value: (r) => ovCostTx(...ovCostRunState(r)), cell: (r) => { const s = ovCostRunState(r); return window.FdaiParts.badge(ovCostTx(s[0], s[1]), s[2]); } },
          { key: "observed", cls: "ov-num-cell", value: (r) => Number(r.observation_count || 0), cell: (r) => fmtNum(r.observation_count) },
          { key: "advice", cls: "ov-num-cell", value: (r) => Number(r.recommendation_count || 0), cell: (r) => fmtNum(r.recommendation_count) },
          {
            key: "copy",
            value: () => null,
            cell: (r) => {
              const btn = createEl("button", "fdai-copy-chip", ovCostTx("복사", "Copy"));
              btn.type = "button";
              btn.setAttribute("data-action-surface", "copy");
              btn.setAttribute("data-ov-copy-text", `${ovHumanize.timestamp(r.recorded_at)} | ${r.scope_label} | ${ovCostTx(...ovCostRunState(r))} | ${r.run_id}`);
              btn.setAttribute("aria-label", ovCostTx("실행 이력 복사", "Copy this run"));
              return btn;
            },
          },
        ],
      });

      /* ---- Detail panels ---- */
      const ovCostManage = () => ({ label: ovCostTx("Azure Cost Management에서 분석", "Analyze in Azure Cost Management"), href: "https://portal.azure.com/#view/Microsoft_Azure_CostManagement/Menu/~/costanalysis" });
      const ovCostBudgetLink = () => (ovPanelOff("promotion-gates") ? null : { label: ovCostTx("월 예산 정하기", "Set a monthly budget"), href: "/governance/promotion-gates#actBudgets" });
      const ovCostQueueLink = () => (ovPanelOff("hil-queue") ? null : { label: ovCostTx("승인 요청 열기", "Open the approval requests"), href: "/operations/hil-queue" });
      const ovCostLinks = (...links) => links.filter(Boolean);
      const ovCostUnknown = () => ovCostTx("비용 기록이 아직 없습니다", "No costs are stored yet");
      const ovCostSettledNote = (s) => ovCostTx(`Azure가 최근 이틀 금액을 계속 고치므로 ${ovCostDate(s.settled_until)}까지만 더합니다.`, `Azure still changes the newest two days, so the sum stops at ${ovCostDate(s.settled_until)}.`);

      /** Rows of a list on the page as rows of a detail panel, where the value at the end is a badge. */
      function ovPanelRows(rows) {
        return rows.map(({ title, end, badge, tone, ...row }) => {
          const text = end || badge?.textContent || "";
          return { ...row, name: title, ...(text ? { badge: { text, tone: tone || "neutral" } } : {}) };
        });
      }

      function ovCostRowItem(r) {
        return {
          title: r.name,
          icon: r.isScope ? ovCostScopeIcon : ovCostServiceIcon(r.name),
          sub: ovCostTx(`최근 7일 ${ovCostText(r.last_7_days)} · ${ovCostChangeText(r.last_7_days, r.previous_7_days)}`, `Last 7 days ${ovCostText(r.last_7_days)} · ${ovCostChangeText(r.last_7_days, r.previous_7_days)}`),
          end: ovCostText(r.month),
          onOpen: (node) => (r.isScope ? ovCostOpenScope(r, node) : ovCostOpenService(r, node)),
        };
      }
      const ovCostUnusualTitle = (a) => (a.budget ? ovCostTx(`${a.scope_name || "구독"} 월 예산`, `Monthly budget of ${a.scope_name || "a subscription"}`) : a.service);
      function ovCostUnusualItem(a) {
        const when = ovCostDate(a.last.day || a.last.recorded_at);
        return {
          title: ovCostUnusualTitle(a),
          sub: a.budget
            ? ovCostTx(a.last.state === "used_up" ? "예산을 다 썼습니다" : "이 속도면 예산을 넘습니다", a.last.state === "used_up" ? "The budget is used up" : "On course to exceed the budget")
            : (a.usual < 0.005 ? ovCostTx(`${when} ${ovCostText(a.now)} · 평소에는 비용 없음`, `${when}: ${ovCostText(a.now)} · usually no cost`) : ovCostTx(`${when} ${ovCostText(a.now)} · 평소 ${ovCostText(a.usual)}`, `${when}: ${ovCostText(a.now)} · usually ${ovCostText(a.usual)}`)) + (a.scope_name ? ` · ${a.scope_name}` : ""),
          end: `${a.rise >= 0 ? "+" : "-"}${ovCostText(Math.abs(a.rise))}`,
          onOpen: (node) => ovCostOpenUnusual(a, node),
        };
      }
      const ovCostUnusualSection = (items) => (items.length ? [{ title: ovCostTx("평소보다 늘어난 비용", "Above the usual cost"), count: ovCostTx(`${fmtNum(items.length)}건`, fmtNum(items.length)), list: ovPanelRows(items.map(ovCostUnusualItem)) }] : []);

      function ovCostOpenService(r, trigger) {
        const s = liveCostData.spend;
        const days = Object.entries(r.daily || {}).filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1]);
        const scopes = (s.by_scope_and_service || []).filter((m) => m.service === r.name).map((m) => ({ ...(s.scopes || []).find((x) => x.id === m.scope), ...m, isScope: true, id: m.scope }));
        const unusual = ovCostUnusual(liveCostData.anomalies?.items).filter((a) => a.service === r.name);
        const rising = r.last_7_days > r.previous_7_days + 0.005;
        return window.FdaiParts.drawer.open({
          id: `cost-service:${r.name}`,
          title: r.name,
          badge: { text: ovCostTx(`이번 달 ${ovCostText(r.month)}`, `${ovCostText(r.month)} this month`), tone: unusual.length ? "sre" : "neutral" },
          summary: ovCostTx(
            `${ovCostMonthRange(s)} 동안 ${ovCostText(r.month)}를 썼습니다. 이번 달 비용의 ${ovPctText(s.month > 0 ? (r.month / s.month) * 100 : 0)}입니다.`,
            `${ovCostText(r.month)} from ${ovCostMonthRange(s)}. That is ${ovPctText(s.month > 0 ? (r.month / s.month) * 100 : 0)} of the cost of this month.`),
          facts: [
            [ovCostTx("이번 달", "This month"), ovCostText(r.month)],
            [ovCostTx("최근 7일", "Last 7 days"), `${ovCostText(r.last_7_days)} (${ovCostWeekRange(s)})`],
            [ovCostTx("그 전 7일", "7 days before"), `${ovCostText(r.previous_7_days)} (${ovCostWeekRange(s, 7)})`],
            [ovCostTx("변화", "Change"), ovCostChangeText(r.last_7_days, r.previous_7_days)],
            [ovCostTx("가장 많이 쓴 날", "Highest day"), days.length ? `${ovCostDate(days[0][0])} ${ovCostText(days[0][1])}` : null],
            [ovCostTx(`기록 전체 (${fmtNum(s.day_count)}일)`, `All records (${fmtNum(s.day_count)} days)`), ovCostText(r.amount)],
          ],
          sections: [
            { title: ovCostTx("하루 비용", "Cost per day"), node: ovCostPlot(ovCostDays(s.daily).map((d) => ({ ...d, amount: r.daily?.[d.day] ?? (d.amount === null ? null : 0) }))) },
            ...ovCostUnusualSection(unusual),
            { title: ovCostTx("구독별", "By subscription"), count: ovCostTx(`${fmtNum(scopes.length)}개`, fmtNum(scopes.length)), list: ovPanelRows(scopes.map(ovCostRowItem)) },
          ],
          next: rising || unusual.length
            ? { text: ovCostTx("비용이 늘기 시작한 날에 만들거나 키운 리소스가 있는지 확인하세요.", "Check which resources were created or enlarged on the day the cost began to rise."), links: ovCostLinks(ovCostManage(), { label: ovCostTx("리소스 목록 열기", "Open the resources"), href: "/overview/resources" }) }
            : null,
          context: { entity_kind: "cost_governance" },
        }, trigger);
      }

      function ovCostOpenScope(r, trigger) {
        const s = liveCostData.spend;
        const scope = (s.scopes || []).find((x) => x.id === r.id) || r;
        const services = (s.by_scope_and_service || []).filter((m) => m.scope === scope.id)
          .map((m) => ({ ...(s.services || []).find((x) => x.name === m.service), ...m, name: m.service })).sort((a, b) => b.month - a.month);
        const budget = typeof scope.budget === "number" ? scope.budget : null;
        const over = budget !== null && scope.expected > budget;
        const only = activeCostBudget === scope.id;
        return window.FdaiParts.drawer.open({
          id: `cost-scope:${scope.id}`,
          title: scope.name,
          badge: { text: ovCostTx(`이번 달 ${ovCostText(scope.month)}`, `${ovCostText(scope.month)} this month`), tone: over ? "sre" : "neutral" },
          summary: typeof scope.expected === "number"
            ? ovCostTx(`${ovCostMonthRange(s)} 동안 ${ovCostText(scope.month)}를 썼고, 이 속도면 월말에 ${ovCostText(scope.expected)}입니다.`, `${ovCostText(scope.month)} from ${ovCostMonthRange(s)}. At this rate the month ends at ${ovCostText(scope.expected)}.`)
            : ovCostTx(`${ovCostMonthRange(s)} 동안 ${ovCostText(scope.month)}를 썼습니다.`, `${ovCostText(scope.month)} from ${ovCostMonthRange(s)}.`),
          targets: [{ name: scope.name, sub: ovCostTx("Azure 구독", "Azure subscription"), icon: ovCostScopeIcon }],
          facts: [
            [ovCostTx("이번 달", "This month"), ovCostText(scope.month)],
            [ovCostTx("월말 예상", "Expected at month end"), ovCostText(scope.expected), ovCostTx("이달 기록이 아직 적습니다", "Too few days of this month")],
            [ovCostTx("월 예산", "Monthly budget"), ovCostText(budget), ovCostTx("정한 예산이 없습니다", "No budget is set")],
            [ovCostTx("최근 7일", "Last 7 days"), ovCostText(scope.last_7_days)],
            [ovCostTx("그 전 7일보다", "Against the 7 days before"), ovCostChangeText(scope.last_7_days, scope.previous_7_days)],
            [ovCostTx("서비스", "Services"), ovCostTx(`${fmtNum(services.length)}개`, fmtNum(services.length))],
          ],
          sections: [
            ...ovCostUnusualSection(ovCostUnusual(liveCostData.anomalies?.items).filter((a) => a.scope === scope.id)),
            { title: ovCostTx("비용이 큰 서비스", "Services with the highest cost"), count: ovCostTx(`${fmtNum(services.length)}개`, fmtNum(services.length)), list: ovPanelRows(services.map(ovCostRowItem)) },
          ],
          next: {
            text: over ? ovCostTx("이 속도면 예산을 넘습니다. 비용이 큰 서비스부터 확인하세요.", "At this rate the budget is exceeded. Start with the most expensive services.")
              : budget === null ? ovCostTx("예산을 정하면 넘을 것 같을 때 미리 알려 드립니다.", "Set a budget to hear about it before it is exceeded.") : ovCostTx("할 일은 없습니다.", "Nothing needs to be done."),
            links: ovCostLinks(
              only || (s.scopes || []).length < 2 ? null : { label: ovCostTx("이 구독만 보기", "Show only this subscription"), onClick: () => window.FdaiParts.drawer.closeThen(() => ovCostPickScope(scope.id)) },
              budget === null ? ovCostBudgetLink() : null, ovCostManage()),
          },
          refs: [[ovCostTx("구독 참조", "Subscription reference"), scope.id]],
          context: { entity_kind: "cost_governance" },
        }, trigger);
      }

      function ovCostOpenGroup(g, trigger) {
        return window.FdaiParts.drawer.open({
          id: `cost-group:${g.group}`,
          title: g.group,
          badge: { text: ovCostTx(`리소스 ${fmtNum(g.resource_count)}개`, `${fmtNum(g.resource_count)} resources`), tone: "neutral" },
          summary: ovCostTx("비용은 구독과 서비스 단위로만 수집합니다. 그래서 이 그룹의 금액은 여기에 표시하지 못합니다.", "Costs are collected per subscription and service only, so the amount of this group cannot be shown here."),
          targets: [{ name: g.group, sub: ovCostTx("리소스 그룹", "Resource group"), icon: "/azure-icons/resource-groups.svg" }],
          facts: [
            [ovCostTx("리소스", "Resources"), ovCostTx(`${fmtNum(g.resource_count)}개`, fmtNum(g.resource_count))],
            [ovCostTx("비용", "Cost"), null, ovCostTx("그룹 단위로 수집하지 않습니다", "Not collected per group")],
          ],
          next: {
            text: ovCostTx("그룹의 금액은 Azure Cost Management에서 확인하세요.", "See the amount of the group in Azure Cost Management."),
            links: ovCostLinks({ label: ovCostTx("이 그룹의 리소스 보기", "Show the resources of this group"), href: `/overview/resources?rg=${encodeURIComponent(g.group)}` }, ovCostManage()),
          },
          context: { entity_kind: "cost_governance" },
        }, trigger);
      }

      function ovCostOpenUnusual(a, trigger) {
        const days = a.days.length;
        const usualText = a.usual < 0.005 ? ovCostTx("거의 없음", "Almost nothing") : ovCostText(a.usual);
        const service = (liveCostData?.spend?.services || []).find((r) => r.name === a.service);
        return window.FdaiParts.drawer.open({
          id: `cost-anomaly:${a.key}`,
          title: a.budget ? ovCostUnusualTitle(a) : ovCostTx(`${a.service} 비용 증가`, `Higher cost of ${a.service}`),
          badge: { text: `${a.rise >= 0 ? "+" : "-"}${ovCostText(Math.abs(a.rise))}`, tone: "sre" },
          summary: a.budget
            ? ovCostTx(`예산 ${ovCostText(a.usual)}${a.last.state === "used_up" ? "를 이미 넘었습니다." : ` 중 ${ovCostText(Number(a.last.amount || 0))}를 썼고, 월말에는 ${ovCostText(a.now)}가 될 것 같습니다.`}`, a.last.state === "used_up" ? `The budget of ${ovCostText(a.usual)} is used up.` : `${ovCostText(Number(a.last.amount || 0))} of ${ovCostText(a.usual)} is used. The month is expected to end at ${ovCostText(a.now)}.`)
            : ovCostTx(`${ovCostDate(a.last.day)}에 ${ovCostText(a.now)}를 썼습니다. 평소 하루 비용은 ${usualText}${a.usual < 0.005 ? "이었습니다." : "입니다."}`, `${ovCostText(a.now)} on ${ovCostDate(a.last.day)}. The usual cost of a day is ${a.usual < 0.005 ? "almost nothing" : usualText}.`),
          targets: a.scope_name ? [{ name: a.scope_name, sub: ovCostTx("Azure 구독", "Azure subscription"), icon: ovCostScopeIcon }] : [],
          facts: a.budget
            ? [[ovCostTx("월 예산", "Monthly budget"), ovCostText(a.usual)], [ovCostTx("쓴 금액", "Used"), ovCostText(Number(a.last.amount || 0))], [ovCostTx("월말 예상", "Expected at month end"), ovCostText(a.last.expected_amount)], [ovCostTx("찾은 시각", "Found"), ovHumanize.timestamp(a.last.recorded_at)]]
            : [
              [ovCostTx("그날 비용", "Cost of that day"), ovCostText(a.now)],
              [ovCostTx("평소 하루 비용", "Usual cost of a day"), usualText],
              [ovCostTx("늘어난 날", "Days above usual"), ovCostTx(`최근 30일 중 ${fmtNum(days)}일`, `${fmtNum(days)} of the last 30 days`)],
              [ovCostTx("찾은 시각", "Found"), ovHumanize.timestamp(a.last.recorded_at)],
              ...(a.last.alert_min == null ? [] : [[ovCostTx("알림", "Alert"), a.last.below_alert_min
                ? ovCostTx(`기록만 함 (하루 ${ovCostText(a.last.alert_min)}보다 적은 증가)`, `Record only (the rise is below ${ovCostText(a.last.alert_min)} a day)`)
                : ovCostTx("보냄", "Sent")]]),
            ],
          sections: [
            ...(a.budget ? [] : [{ title: ovCostTx("늘어난 날", "Days above usual"), count: ovCostTx(`${fmtNum(days)}일`, fmtNum(days)), facts: a.days.map((d) => [ovCostDate(d.day), ovCostTx(`${ovCostText(d.amount)} (평소 ${ovCostText(d.expected_amount)})`, `${ovCostText(d.amount)} (usually ${ovCostText(d.expected_amount)})`)]) }]),
            { title: ovCostTx("판단 기준", "How it is judged"), text: a.budget ? ovCostTx("구독의 월 예산과 이번 달 비용, 월말 예상을 비교합니다.", "The monthly budget is compared with the cost so far and with the expected cost.") : ovCostTx("같은 구독과 서비스의 지난 하루 비용과 비교합니다. 구독 하루 비용의 5%보다 작은 변화는 알리지 않습니다.", "The day is compared with the earlier days of the same service. A change below 5% of the daily cost of the subscription is left out.") },
          ],
          next: {
            text: a.budget ? ovCostTx("비용이 큰 서비스를 줄이거나 예산을 고치세요.", "Reduce the most expensive services or change the budget.") : ovCostTx("일부러 늘린 것인지 확인하고, 아니면 그날 만든 리소스를 정리하세요.", "Check whether the rise was intended. If not, remove what was created that day."),
            links: ovCostLinks(service ? { label: ovCostTx("이 서비스의 비용 보기", "Show the cost of this service"), onClick: (ev) => { ovCostOpenService(service, ev.currentTarget); } } : null, ovCostManage(), a.budget ? ovCostBudgetLink() : null),
          },
          refs: [[ovCostTx("추적 참조 ID", "Trace reference"), a.last.correlation_id], [ovCostTx("이벤트 ID", "Event ID"), a.last.event_id]],
          context: { entity_kind: "cost_governance" },
        }, trigger);
      }

      function ovCostOpenDay(d, trigger) {
        const s = liveCostData.spend;
        const used = (s.services || []).map((r) => ({ r, amount: Number(r.daily?.[d.day] || 0) })).filter((x) => x.amount > 0).sort((a, b) => b.amount - a.amount);
        const all = ovCostDays(s.daily);
        const at = all.findIndex((x) => x.day === d.day);
        const week = all.slice(Math.max(0, at - 7), at).filter((x) => x.amount !== null);
        const mean = week.length ? week.reduce((sum, x) => sum + x.amount, 0) / week.length : null;
        return window.FdaiParts.drawer.open({
          id: `cost-day:${d.day}`,
          title: ovCostTx(`${ovCostDate(d.day)} 비용`, `Cost on ${ovCostDate(d.day)}`),
          badge: { text: d.amount === null ? ovCostTx("기록 없음", "No record") : ovCostText(d.amount), tone: "neutral" },
          summary: d.amount === null ? ovCostTx("이날의 비용 기록이 없습니다.", "There is no cost record for this day.")
            : d.incomplete ? ovCostTx("Azure가 이날 금액을 아직 모으고 있어 더 늘 수 있습니다.", "Azure is still collecting this day, so the amount can grow.")
              : ovCostTx(`서비스 ${fmtNum(used.length)}개에서 ${ovCostText(d.amount)}를 썼습니다.`, `${ovCostText(d.amount)} across ${fmtNum(used.length)} services.`),
          facts: [
            [ovCostTx("이날 비용", "Cost"), d.amount === null ? null : ovCostText(d.amount)],
            [ovCostTx("앞선 7일의 하루 평균", "Average of the 7 days before"), ovCostText(mean), ovCostTx("앞선 기록이 없습니다", "No earlier records")],
          ],
          sections: used.length ? [{ title: ovCostTx("서비스별", "By service"), count: ovCostTx(`${fmtNum(used.length)}개`, fmtNum(used.length)), list: ovPanelRows(used.map(({ r, amount }) => ({ title: r.name, sub: ovCostTx(`이번 달 ${ovCostText(r.month)}`, `${ovCostText(r.month)} this month`), end: ovCostText(amount), onOpen: (node) => ovCostOpenService(r, node) }))) }] : [],
          next: { text: ovCostTx("할 일은 없습니다.", "Nothing needs to be done."), links: [ovCostManage()] },
          context: { entity_kind: "cost_governance" },
        }, trigger);
      }

      function ovCostOpenFigure(kind, trigger) {
        const data = liveCostData || {};
        const s = data.spend;
        const id = `cost-kpi:${kind}`;
        const services = (s?.services || []).slice().sort((a, b) => b.month - a.month);
        if (kind === "unusual") {
          const items = ovCostUnusual(data.anomalies?.items);
          return window.FdaiParts.drawer.open({
            id,
            title: ovCostTx("평소보다 늘어난 비용", "Above the usual cost"),
            badge: { text: data.anomalies ? ovCostTx(`${fmtNum(items.length)}건`, fmtNum(items.length)) : ovCostTx("미측정", "Not measured"), tone: items.length ? "sre" : "neutral" },
            summary: !data.anomalies ? ovCostTx("비용 알림 기록을 불러오지 못했습니다.", "The cost alerts could not be read.")
              : items.length ? ovCostTx(`최근 30일에 서비스 ${fmtNum(items.length)}곳의 하루 비용이 평소보다 늘었습니다. 같은 서비스가 여러 날 늘어도 한 번만 셉니다.`, `${fmtNum(items.length)} services cost more than usual in the last 30 days. A service that rose on several days counts once.`)
                : ovCostTx("최근 30일에 평소보다 늘어난 비용이 없습니다.", "Nothing cost more than usual in the last 30 days."),
            facts: [
              [ovCostTx("기간", "Period"), ovCostTx("최근 30일", "Last 30 days")],
              [ovCostTx("알림 기록", "Alerts"), data.anomalies ? ovCostTx(`${fmtNum(data.anomalies.total)}건`, fmtNum(data.anomalies.total)) : null],
              [ovCostTx("늘어난 금액 합계", "Sum of the rises"), items.length ? ovCostText(items.reduce((sum, a) => sum + Math.max(0, a.rise), 0)) : null, ovCostTx("늘어난 비용이 없습니다", "Nothing rose")],
            ],
            sections: items.length ? [{ title: ovCostTx("늘어난 곳", "Where it rose"), count: ovCostTx(`${fmtNum(items.length)}건`, fmtNum(items.length)), list: ovPanelRows(items.map(ovCostUnusualItem)) }] : [],
            next: items.length ? { text: ovCostTx("금액이 가장 많이 늘어난 곳부터 확인하세요.", "Start where the amount rose the most."), links: [ovCostManage()] } : null,
            context: { entity_kind: "cost_governance" },
          }, trigger);
        }
        if (!s) {
          return window.FdaiParts.drawer.open({
            id, title: ovCostTx("비용 기록 없음", "No costs"), badge: { text: ovCostTx("미측정", "Not measured"), tone: "neutral" },
            summary: ovCostTx("Azure 비용 기록이 아직 없어 금액을 보여 드릴 수 없습니다.", "There are no Azure cost records yet, so no amount can be shown."),
            next: { text: ovCostTx("비용 수집기를 연결하면 다음 날부터 표시됩니다.", "Connect the cost collector and the amounts appear from the next day."), links: [{ label: ovCostTx("비용 수집기 연결 설정", "Connect the cost collector"), href: "/settings/integrations" }] },
          }, trigger);
        }
        const budget = (s.scopes || []).reduce((sum, x) => (sum === null || typeof x.budget !== "number" ? null : sum + x.budget), 0);
        const top = { title: ovCostTx("비용이 큰 서비스", "Services with the highest cost"), count: ovCostTx(`${fmtNum(s.service_count)}개`, fmtNum(s.service_count)), list: ovPanelRows(services.map(ovCostRowItem)) };
        const scopes = { title: ovCostTx("구독별", "By subscription"), count: ovCostTx(`${fmtNum(s.scopes.length)}개`, fmtNum(s.scopes.length)), list: ovPanelRows(s.scopes.map((r) => ovCostRowItem({ ...r, isScope: true }))) };
        const view = {
          month: {
            title: ovCostTx("이번 달 비용", "Cost of this month"),
            badge: ovCostText(s.month),
            summary: ovCostTx(`${ovCostMonthRange(s)}, ${fmtNum(s.month_days)}일 동안 쓴 Azure 비용입니다. ${ovCostSettledNote(s)}`, `Azure cost of ${fmtNum(s.month_days)} days, ${ovCostMonthRange(s)}. ${ovCostSettledNote(s)}`),
            facts: [
              [ovCostTx("이번 달", "This month"), ovCostText(s.month)],
              [ovCostTx("하루 평균", "Average day"), s.month_days ? ovCostText(s.month / s.month_days) : null],
              [ovCostTx("서비스", "Services"), ovCostTx(`${fmtNum(s.service_count)}개`, fmtNum(s.service_count))],
              [ovCostTx(`기록 전체 (${ovCostRange(s.from, s.to)})`, `All records (${ovCostRange(s.from, s.to)})`), ovCostText(s.total)],
              ...(s.other_currencies || []).map((o) => [ovCostTx(`${o.currency} 비용 (합계에서 뺌)`, `${o.currency} cost (not in the sum)`), ovCostMoney(o.total, o.currency)]),
            ],
            sections: [scopes, top],
            next: { text: ovCostTx("비용이 큰 서비스부터 확인하세요.", "Start with the most expensive services."), links: [ovCostManage()] },
          },
          expected: {
            title: ovCostTx("월말 예상 비용", "Expected cost at month end"),
            badge: ovCostText(s.month_expected) || ovCostTx("미측정", "Not measured"),
            tone: budget !== null && s.month_expected > budget ? "sre" : "neutral",
            summary: ovCostTx(`지금까지의 하루 평균이 월말(${fmtNum(s.days_in_month)}일)까지 이어진다고 보고 계산했습니다.`, `Assumes that the average day so far goes on until day ${fmtNum(s.days_in_month)}.`),
            facts: [
              [ovCostTx("월말 예상", "Expected"), ovCostText(s.month_expected), ovCostTx("이달 기록이 아직 적습니다", "Too few days of this month")],
              [ovCostTx("지금까지", "So far"), `${ovCostText(s.month)} (${ovCostMonthRange(s)})`],
              [ovCostTx("월 예산 합계", "Monthly budgets"), ovCostText(budget), ovCostTx("모든 구독에 정한 예산이 없습니다", "Not every subscription has a budget")],
            ],
            sections: [scopes],
            next: budget === null ? { text: ovCostTx("구독마다 예산을 정하면 넘을 것 같을 때 알려 드립니다.", "Set a budget for each subscription to hear about it before it is exceeded."), links: ovCostLinks(ovCostBudgetLink()) } : null,
          },
          week: {
            title: ovCostTx("최근 7일 비용", "Cost of the last 7 days"),
            badge: ovCostText(s.last_7_days),
            summary: ovCostTx(`${ovCostWeekRange(s)} 비용입니다. 그 전 7일보다 ${ovCostChangeText(s.last_7_days, s.previous_7_days)}.`, `${ovCostWeekRange(s)}. Against the 7 days before: ${ovCostChangeText(s.last_7_days, s.previous_7_days)}.`),
            facts: [
              [ovCostTx("최근 7일", "Last 7 days"), `${ovCostText(s.last_7_days)} (${ovCostWeekRange(s)})`],
              [ovCostTx("그 전 7일", "7 days before"), `${ovCostText(s.previous_7_days)} (${ovCostWeekRange(s, 7)})`],
              [ovCostTx("변화", "Change"), ovCostChangeText(s.last_7_days, s.previous_7_days)],
            ],
            sections: [{ title: ovCostTx("가장 많이 늘어난 서비스", "Services that rose the most"), list: ovPanelRows(services.slice().sort((a, b) => (b.last_7_days - b.previous_7_days) - (a.last_7_days - a.previous_7_days)).filter((r) => r.last_7_days > r.previous_7_days + 0.005).map((r) => ({ ...ovCostRowItem(r), sub: ovCostTx(`최근 7일 ${ovCostText(r.last_7_days)}`, `Last 7 days ${ovCostText(r.last_7_days)}`), end: `+${ovCostText(r.last_7_days - r.previous_7_days)}` }))) }],
            next: { text: ovCostTx("가장 많이 늘어난 서비스부터 확인하세요.", "Start with the service that rose the most."), links: [ovCostManage()] },
          },
        }[kind];
        return view ? window.FdaiParts.drawer.open({ ...view, id, badge: { text: view.badge, tone: view.tone || "neutral" }, context: { entity_kind: "cost_governance" } }, trigger) : false;
      }

      function ovCostOpenIdle(r, trigger) {
        const name = r.name || String(r.id || "").split("/").pop();
        return window.FdaiParts.drawer.open({
          id: `cost-idle:${r.id}`,
          title: name,
          badge: { text: ovCostTx("사용량 적음", "Low use"), tone: "neutral" },
          summary: ovCostTx("최근 측정값이 모두 5%보다 낮아 크기를 줄일 후보로 골랐습니다. 줄일 때 아낄 금액은 아직 계산하지 않습니다.", "All recent readings were below 5%, so this is a candidate for a smaller size. The saving is not estimated yet."),
          targets: [{ name, ref: r.id, sub: ovHumanize.resourceType(r.type || r.id), icon: window.fdaiResolveAzureIcon?.(r.type || "", name), href: ovBuildItemUrl("resources", r.id) }],
          facts: [
            [ovCostTx("본 지표", "Metric"), ovCostMetric(r.measure)],
            [ovCostTx("기준", "Rule"), ovCostTx("이어진 측정값 48개 이상이 모두 5% 미만", "At least 48 readings in a row below 5%")],
            [ovCostTx("예상 절감액", "Expected saving"), null, ovCostTx("아직 계산하지 않습니다", "Not estimated yet")],
          ],
          next: {
            text: ovCostTx("계속 쓰는 리소스인지 확인한 뒤 크기를 줄이거나 지우세요. 바쁜 시간이 따로 있으면 그대로 두세요.", "Check whether it is still needed, then make it smaller or delete it. Leave it as it is when it has busy hours."),
            links: ovCostLinks({ label: ovCostTx("리소스 상세 보기", "Show the resource"), href: ovBuildItemUrl("resources", r.id) }, ovCostQueueLink()),
          },
          refs: [[ovCostTx("리소스 ID", "Resource ID"), r.id]],
          context: { entity_kind: "azure_resource" },
        }, trigger);
      }
      const ovCostMetric = (raw) => {
        const id = String(raw || "").toLowerCase();
        if (/cpu/.test(id)) return ovCostTx("CPU 사용률", "CPU use");
        if (/mem/.test(id)) return ovCostTx("메모리 사용률", "Memory use");
        return raw || null;
      };

      function ovCostOpenRun(r, trigger) {
        const st = ovCostRunState(r);
        const off = String(r.status || "").toLowerCase() === "disabled";
        return window.FdaiParts.drawer.open({
          id: `cost-run:${r.run_id}`,
          title: ovCostTx("비용 분석 실행", "Cost analysis run"),
          badge: { text: ovCostTx(st[0], st[1]), tone: st[2] },
          meta: ovHumanize.timestamp(r.recorded_at),
          summary: off ? ovCostTx("비용 분석 기능이 꺼져 있어 아무것도 읽지 않았습니다.", "The cost analysis was turned off, so nothing was read.")
            : ovCostTx(`비용 기록 ${fmtNum(r.observation_count)}건을 읽고 절약 제안 ${fmtNum(r.recommendation_count)}건을 만들었습니다.`, `Read ${fmtNum(r.observation_count)} cost records and made ${fmtNum(r.recommendation_count)} suggestions.`),
          targets: r.scope_label ? [{ name: r.scope_label, sub: ovCostTx("Azure 구독", "Azure subscription"), icon: ovCostScopeIcon }] : [],
          facts: [
            [ovCostTx("읽은 비용 기록", "Cost records read"), ovCostTx(`${fmtNum(r.observation_count)}건`, fmtNum(r.observation_count))],
            [ovCostTx("하루 추이", "Days of trend"), ovCostTx(`${fmtNum(r.trend_point_count)}건`, fmtNum(r.trend_point_count))],
            [ovCostTx("사용량 기록", "Usage records"), ovCostTx(`${fmtNum(r.utilization_count)}건`, fmtNum(r.utilization_count))],
            [ovCostTx("절약 제안", "Suggestions"), ovCostTx(`${fmtNum(r.recommendation_count)}건`, fmtNum(r.recommendation_count))],
            [ovCostTx("실행한 곳", "Ran on"), r.venue === "local" ? ovCostTx("로컬 환경", "This computer") : r.venue],
            ...(r.failure_reason ? [[ovCostTx("실패 이유", "Why it failed"), r.failure_reason]] : []),
          ],
          next: String(r.status).toLowerCase() === "failed" ? { text: ovCostTx("비용 수집기의 연결과 권한을 확인하세요.", "Check the connection and the access of the cost collector."), links: [{ label: ovCostTx("비용 수집기 연결 설정", "Connect the cost collector"), href: "/settings/integrations" }] } : null,
          refs: [[ovCostTx("실행 ID", "Run ID"), r.run_id], [ovCostTx("분석 묶음", "Package"), r.package_id]],
          context: { entity_kind: "cost_governance" },
        }, trigger);
      }

      const OV_COST_CASE_STATES = {
        awaiting_approval: ["승인 대기", "Waiting for approval", "human"], approved: ["승인됨", "Approved", "live"], rejected: ["거절됨", "Rejected", "neutral"],
        denied: ["거절됨", "Rejected", "neutral"], executing: ["실행 중", "Running", "human"], dispatched: ["실행 중", "Running", "human"],
        succeeded: ["완료", "Done", "live"], verified: ["효과 확인됨", "Confirmed", "live"], failed: ["실패", "Failed", "sec"], rolled_back: ["되돌림", "Undone", "sre"],
        superseded: ["새 제안으로 바뀜", "Replaced", "neutral"], expired: ["기한 지남", "Expired", "neutral"], recorded: ["기록만 함", "Recorded only", "neutral"],
      };
      const ovCostCaseState = (c) => OV_COST_CASE_STATES[c.state] || ["진행 중", "In progress", "neutral"];
      function ovCostOpenCase(c, trigger) {
        const st = ovCostCaseState(c);
        const name = c.resource_name || String(c.resource_ref || "").split("/").pop();
        const why = fdaiAgentSentence(c.reason), ask = ovCostQueueLink();
        return window.FdaiParts.drawer.open({
          id: `cost-case:${c.run_id}`,
          title: ovActionName(c.action_type),
          badge: { text: ovCostTx(st[0], st[1]), tone: st[2] },
          meta: ovHumanize.timestamp(c.recorded_at),
          summary: ovCostTx(`비용을 줄이려고 ${name}에 제안한 변경입니다.`, `A change proposed for ${name} to lower its cost.`),
          targets: name ? [{ name, type: ovHumanize.resourceType(c.resource_ref), ref: c.resource_ref, href: ovBuildItemUrl("resources", c.resource_ref) }] : [],
          facts: [[ovCostTx("상태", "State"), ovCostTx(st[0], st[1])], [ovCostTx("이유", "Reason"), why ? ovCostTx(...why) : c.reason], [ovCostTx("마지막 기록", "Last record"), ovHumanize.timestamp(c.recorded_at)]],
          next: c.state === "awaiting_approval" ? { text: ovCostTx("줄여도 되는지 확인하고 승인하거나 거절하세요.", "Check that it can be made smaller, then approve or reject it."), links: ovCostLinks(ask && { ...ask, label: ovCostTx("승인 요청 열기", "Open the approval request"), href: ask.href + (c.correlation_id ? `?item=${encodeURIComponent(c.correlation_id)}` : "") }) } : null,
          refs: [[ovCostTx("실행 ID", "Run ID"), c.run_id]],
          context: { entity_kind: "cost_governance" },
        }, trigger);
      }

      /* ---- Drawing ---- */
      function ovCostPlot(days, open) {
        const top = Math.max(...days.map((d) => d.amount || 0), 0.01);
        const step = days.length > 7 ? Math.ceil(days.length / 6) : 1;
        const plot = createEl("div", "ov-llm-plot is-short");
        days.forEach((d, i) => {
          const bar = createEl(open ? "button" : "span", "ov-llm-bar");
          if (open) {
            bar.type = "button";
            bar.setAttribute("data-action-surface", "none");
            bar.addEventListener("click", () => open(d, bar));
          }
          const value = d.amount === null ? ovCostTx("기록 없음", "No record") : ovCostText(d.amount);
          const note = d.incomplete ? ovCostTx("아직 집계 중", "Still being counted") : "";
          if (open) bar.setAttribute("aria-label", [ovCostDate(d.day), value, note].filter(Boolean).join(", "));
          bar.setAttribute("data-ut-title", ovCostDate(d.day));
          bar.setAttribute("data-ut-val", value);
          if (note) bar.setAttribute("data-ut-body", note);
          const stack = createEl("span", "ov-llm-stack");
          if (d.amount > 0) {
            const fill = createEl("i", d.incomplete ? "is-open" : "");
            fill.style.height = `${Math.max(2, (d.amount / top) * 100)}%`;
            fill.style.background = "var(--sig-auto)";
            stack.append(fill);
          }
          bar.append(stack, createEl("small", "", (days.length - 1 - i) % step === 0 ? d.day.slice(5).replace(/^0/, "").replace("-0", "/").replace("-", "/") : ""));
          plot.append(bar);
        });
        return plot;
      }

      function ovCostDrawTrend(s) {
        const host = document.getElementById("ovCostTrendChart");
        const days = ovCostDays(s.daily);
        const sig = JSON.stringify([days, document.documentElement.lang]);
        if (host.dataset.sig === sig) return;
        host.dataset.sig = sig;
        const legend = createEl("div", "ov-llm-legend");
        [["", ovCostTx("하루 비용", "Cost of a day")], ...(days.some((d) => d.incomplete) ? [["is-open", ovCostTx("아직 집계 중", "Still being counted")]] : [])].forEach(([cls, label]) => {
          const dot = createEl("i", cls);
          dot.style.background = "var(--sig-auto)";
          const item = createEl("span", "", label);
          item.prepend(dot);
          legend.append(item);
        });
        legend.append(createEl("span", "is-end", ovCostTx(`최고 ${ovCostText(Math.max(...days.map((d) => d.amount || 0)))}`, `Highest: ${ovCostText(Math.max(...days.map((d) => d.amount || 0)))}`)));
        host.replaceChildren(legend, ovCostPlot(days, ovCostOpenDay));
      }

      function ovCostDrawList() {
        const data = liveCostData;
        if (!data || !window.FdaiParts) return;
        const s = data.spend;
        const input = document.getElementById("ovCostSpendSearch");
        document.getElementById("ovCostSpendSearchClear").hidden = !input.value.trim();
        document.getElementById("ovCostListChips").replaceChildren(window.FdaiParts.chips({
          label: ovCostTx("비용을 나누는 기준", "Group the cost by"),
          active: ovCostList,
          items: [
            { key: "service", label: ovCostTx("서비스별", "Services"), count: s ? s.service_count : undefined },
            { key: "scope", label: ovCostTx("구독별", "Subscriptions"), count: s ? s.scopes.length : undefined },
            { key: "group", label: ovCostTx("리소스 그룹", "Resource groups"), count: (data.inventory_groups || []).length },
          ],
          onChange: (key) => { ovCostList = key; ovCostDrawList(); },
        }));
        const isGroup = ovCostList === "group";
        const chip = document.getElementById("ovCostAnomalyChip");
        chip.hidden = isGroup;
        chip.setAttribute("aria-pressed", String(ovCostOnlyUnusual));
        document.getElementById("ovCostSpendWrap").hidden = isGroup;
        document.getElementById("ovCostGroupWrap").hidden = !isGroup;
        const filtered = input.value.trim() || ovCostOnlyUnusual;
        document.getElementById("ovCostSpendCount").textContent = isGroup ? ovCostTx("금액은 구독과 서비스 단위로만 수집", "Costs are collected per subscription and service only") : s ? ovCostMonthRange(s) : "";
        if (isGroup) ovCostGroupTable.set(ovCostGroups(data), filtered ? ovCostTx("조건에 맞는 리소스 그룹이 없습니다.", "No resource group matches.") : ovCostTx("수집한 리소스 그룹이 없습니다.", "No resource groups were collected."));
        else ovCostTable.set(ovCostShown(data), filtered && s ? ovCostTx("조건에 맞는 항목이 없습니다.", "Nothing matches.") : ovCostUnknown());
      }

      function ovCostDrawRuns() {
        const data = liveCostData;
        if (!data || !window.FdaiParts) return;
        const input = document.getElementById("ovCostRunSearch");
        const q = input.value.trim().toLowerCase();
        document.getElementById("ovCostRunSearchClear").hidden = !q;
        const rows = (Array.isArray(data.receipts) ? data.receipts : []).filter((r) => !q || [r.run_id, r.scope_label, ovCostTx(...ovCostRunState(r)), r.package_id].some((v) => String(v || "").toLowerCase().includes(q)));
        document.getElementById("ovCostRunCount").textContent = ovCostTx(`${fmtNum(data.receipt_count || 0)}건`, fmtNum(data.receipt_count || 0));
        ovCostRunTable.set(rows, q ? ovCostTx("조건에 맞는 실행이 없습니다.", "No run matches.") : ovCostTx("실행 이력이 없습니다.", "There are no runs yet."));
      }

      function ovCostDrawChrome() {
        document.querySelectorAll("[data-cost-surface]").forEach((b) => {
          const on = b.getAttribute("data-cost-surface") === ovCostPane();
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
          b.tabIndex = on ? 0 : -1;
        });
        document.querySelectorAll("[data-cost-pane]").forEach((p) => { p.hidden = p.getAttribute("data-cost-pane") !== ovCostPane(); });
        const chip = document.getElementById("ovCostScopeChip");
        const picked = liveCostData?.filters?.budget || "all";
        chip.hidden = picked === "all";
        if (!chip.hidden) {
          const name = (liveCostData.budget_options || []).find((o) => o.id === picked)?.name || ovCostTx("고른 구독", "One subscription");
          chip.textContent = `${name} ×`;
          chip.setAttribute("aria-label", ovCostTx(`${name} 필터 지우기`, `Clear the filter ${name}`));
        }
      }

      function ovCostDrawFigures(data) {
        const s = data.spend;
        const unusual = ovCostUnusual(data.anomalies?.items);
        const budget = (s?.scopes || []).reduce((sum, x) => (sum === null || typeof x.budget !== "number" ? null : sum + x.budget), 0);
        const over = s && budget !== null && s.month_expected > budget;
        const change = s ? ovCostChange(s.last_7_days, s.previous_7_days) : null;
        document.getElementById("ovCostFigures").replaceChildren(...[
          { label: ovCostTx("이번 달 비용", "Cost of this month"), value: s ? ovCostText(s.month) : null, note: s ? ovCostMonthRange(s) : ovCostUnknown(), onOpen: (n) => ovCostOpenFigure("month", n) },
          { label: ovCostTx("월말 예상", "Expected at month end"), value: s ? ovCostText(s.month_expected) : null, note: !s ? "" : budget === null ? ovCostTx("정한 예산 없음", "No budget set") : ovCostTx(`예산 ${ovCostText(budget)}`, `Budget ${ovCostText(budget)}`), alert: Boolean(over), onOpen: (n) => ovCostOpenFigure("expected", n) },
          { label: ovCostTx("최근 7일", "Last 7 days"), value: s ? ovCostText(s.last_7_days) : null, note: change ? ovCostTx(`그 전 7일보다 ${ovCostChangeText(s.last_7_days, s.previous_7_days)}`, `${ovCostChangeText(s.last_7_days, s.previous_7_days)} against the week before`) : "", onOpen: (n) => ovCostOpenFigure("week", n) },
          { label: ovCostTx("이상 비용", "Unusual costs"), value: data.anomalies ? unusual.length : null, unit: ovCostTx("건", ""), note: !data.anomalies ? "" : unusual.length ? ovCostTx(`최근 30일 · 가장 큰 증가 ${ovCostText(unusual[0].rise)}`, `Last 30 days · largest rise ${ovCostText(unusual[0].rise)}`) : ovCostTx("최근 30일", "Last 30 days"), alert: unusual.some((a) => a.budget), onOpen: (n) => ovCostOpenFigure("unusual", n) },
        ].map(window.FdaiParts.figure));
      }

      function ovCostDrawSide(data) {
        const parts = window.FdaiParts;
        const s = data.spend;
        const unusual = ovCostUnusual(data.anomalies?.items);
        document.getElementById("ovCostAnomalyCount").textContent = data.anomalies ? ovCostTx(`최근 30일 ${fmtNum(unusual.length)}건`, `${fmtNum(unusual.length)} in the last 30 days`) : "";
        document.getElementById("ovCostAnomalies").replaceChildren(data.anomalies ? parts.list(unusual.map(ovCostUnusualItem), { page: 5, empty: ovCostTx("평소보다 늘어난 비용이 없습니다", "Nothing cost more than usual") }) : parts.state("unavailable", {}));

        const ai = data.llm_cross_reference || {};
        const none = ovCostTx("미측정", "Not measured");
        document.getElementById("ovCostSummary").replaceChildren(
          ovKvRow(ovCostTx("사용량이 적은 리소스", "Resources with low use"), data.idle ? ovCostTx(`${fmtNum(data.idle.total)}개`, fmtNum(data.idle.total)) : none),
          ovKvRow(ovCostTx("예상 절감액", "Expected savings"), typeof data.summary?.savings_candidates === "number" ? ovCostText(data.summary.savings_candidates) : none),
          ovKvRow(ovCostTx("청구서로 확인한 절감액", "Savings confirmed by the bill"), typeof data.summary?.verified_savings === "number" ? ovCostText(data.summary.verified_savings) : none),
          ovKvRow(ovCostTx("예산을 넘을 구독", "Subscriptions over budget"), !s ? none : s.scopes.some((x) => typeof x.budget === "number") ? ovCostTx(`${fmtNum(s.scopes.filter((x) => typeof x.budget === "number" && x.expected > x.budget).length)}개`, fmtNum(s.scopes.filter((x) => typeof x.budget === "number" && x.expected > x.budget).length)) : ovCostTx("정한 예산 없음", "No budget set")),
          ovKvRow(ovCostTx("AI 호출 (30일)", "AI calls (30 days)"), typeof ai.invocations === "number" ? ovCostTx(`${fmtNum(ai.invocations)}회 · ${ovLlmCostText(ai.cost_usd, ai.priced_invocations, ai.invocations)}`, `${fmtNum(ai.invocations)} · ${ovLlmCostText(ai.cost_usd, ai.priced_invocations, ai.invocations)}`) : none),
        );

        const src = data.availability || {};
        const bad = src.latest_status && src.latest_status !== "healthy";
        document.getElementById("ovCostSource").replaceChildren(
          ovKvRow(ovCostTx("Azure 비용 수집기", "Azure cost collector"), src.available ? (bad ? ovCostTx("확인 필요", "Needs a check") : ovCostTx("정상", "Working")) : ovCostTx("비용 기록 없음", "No costs stored"), src.available && !bad ? "" : "sre"),
          ovKvRow(ovCostTx("마지막 확인", "Last check"), ovHumanize.timestamp(src.last_checked_at) || ovCostTx("기록 없음", "No record")),
          ovKvRow(ovCostTx("비용 기록 기간", "Days with costs"), s ? ovCostRange(s.from, s.to) : ovCostTx("없음", "None")),
          ovKvRow(ovCostTx("확정된 날", "Final up to"), s ? ovCostDate(s.settled_until) : ovCostTx("없음", "None")),
        );
      }

      function ovCostDrawTabs(data) {
        const parts = window.FdaiParts;
        const idle = data.idle?.items || [];
        document.getElementById("ovCostIdleCount").textContent = data.idle ? ovCostTx(`${fmtNum(data.idle.total)}개 · 사용률 5% 미만`, `${fmtNum(data.idle.total)} · use below 5%`) : "";
        document.getElementById("ovCostIdle").replaceChildren(!data.idle ? parts.state("unavailable", {}) : parts.list(idle.map((r) => ({
          title: parts.resource({ name: r.name || String(r.id).split("/").pop(), icon: window.fdaiResolveAzureIcon?.(r.type || "", r.name || "") }), sub: [parts.where.subscription(r.id), ovHumanize.resourceType(r.type || r.id), ovCostMetric(r.measure)].filter(Boolean).join(" · "), end: ovCostTx("절감액 미측정", "Saving not measured"), onOpen: (n) => ovCostOpenIdle(r, n),
        })), { empty: ovCostTx("사용량이 적은 리소스가 없습니다", "No resource has low use") }));

        const cases = Array.isArray(data.cases) ? data.cases : null;
        const settled = data.settlements;
        const unusual = ovCostUnusual(data.anomalies?.items).length;
        const count = (n, ko) => (typeof n === "number" ? ovCostTx(`${fmtNum(n)}${ko}`, fmtNum(n)) : ovCostTx("미측정", "Not measured"));
        document.getElementById("ovCostSteps").replaceChildren(...[
          [ovCostTx("1. 평소보다 늘어난 비용 찾기", "1. Find costs above the usual"), count(data.anomalies ? unusual : null, "건")],
          [ovCostTx("2. 사용량이 적은 리소스 고르기", "2. Pick resources with low use"), count(data.idle?.total, "개")],
          [ovCostTx("3. 절감 조치 제안하고 승인받기", "3. Propose a change and get approval"), count(cases ? cases.length : null, "건")],
          [ovCostTx("4. 청구서로 절감액 확인하기", "4. Confirm the saving on the bill"), count(settled?.finished, "건")],
        ].map(([label, value]) => ovKvRow(label, value)));
        document.getElementById("ovCostCaseCount").textContent = cases ? ovCostTx(`최근 30일 ${fmtNum(cases.length)}건`, `${fmtNum(cases.length)} in the last 30 days`) : "";
        const caseHost = document.getElementById("ovCostCases");
        if (!cases) caseHost.replaceChildren(parts.state("unavailable", {}));
        else if (!cases.length) caseHost.replaceChildren(parts.state("empty", { title: ovCostTx("비용을 줄이려고 제안한 조치가 없습니다", "No change was proposed to lower the cost"), text: ovCostTx("비용이 늘어난 구독에 사용량이 적은 리소스가 있으면 FDAI가 크기를 줄이자고 제안하고 승인을 요청합니다.", "When the cost of a subscription rises and it has a resource with low use, FDAI proposes a smaller size and asks for approval.") }));
        else caseHost.replaceChildren(parts.list(cases.map((c) => { const st = ovCostCaseState(c); return { badge: parts.badge(ovCostTx(st[0], st[1]), st[2]), title: ovActionName(c.action_type), sub: c.resource_name || String(c.resource_ref || "").split("/").pop(), end: ovHumanize.timestamp(c.recorded_at), onOpen: (n) => ovCostOpenCase(c, n) }; })));

        const host = document.getElementById("ovCostSettlement");
        if (!settled) host.replaceChildren(parts.state("unavailable", {}));
        else {
          const rows = [
            ovKvRow(ovCostTx("확인한 절감액", "Confirmed savings"), typeof data.summary?.verified_savings === "number" ? ovCostText(data.summary.verified_savings) : ovCostTx("미측정", "Not measured")),
            ovKvRow(ovCostTx("청구서와 대조한 조치", "Changes compared with the bill"), count(settled.records, "건")),
            ovKvRow(ovCostTx("확인을 마친 조치", "Finished"), count(settled.finished, "건")),
            ovKvRow(ovCostTx("서비스 품질이 나빠져 되돌린 조치", "Undone because the service got worse"), count(settled.rolled_back, "건")),
          ];
          host.replaceChildren(...(settled.records ? rows : [...rows, parts.state("empty", { title: ovCostTx("아직 대조할 절감 조치가 없습니다", "There is no change to compare yet"), text: ovCostTx("절감 조치를 실행하면 다음 청구 금액과 비교해 실제로 줄었는지 확인합니다.", "After a change runs, the next bill shows whether the cost really fell.") })]));
        }
        ovCostDrawRuns();
      }

      function applyLiveCostGovernance(data) {
        liveCostData = data;
        ovWithParts(() => {
          if (liveCostData !== data) return;
          const s = data.spend;
          ovCostDrawChrome();
          ovCostDrawFigures(data);
          document.getElementById("ovCostPeriod").textContent = s ? ovCostTx(`${ovCostDate(s.settled_until)}까지 확정된 비용`, `Final costs up to ${ovCostDate(s.settled_until)}`) : "";
          document.getElementById("ovCostTrendPeriod").textContent = s ? `${ovCostRange(s.from, s.to)} · ${ovCostText(s.total)}` : "";
          if (s) ovCostDrawTrend(s);
          else {
            const host = document.getElementById("ovCostTrendChart");
            delete host.dataset.sig;
            const box = window.FdaiParts.state("unavailable", { title: ovCostTx("Azure 비용 기록이 아직 없습니다", "No Azure costs are stored yet"), text: ovCostTx("비용 수집기를 연결하면 다음 날부터 표시됩니다.", "Connect the cost collector and the amounts appear from the next day.") });
            box.append(window.FdaiParts.button({ label: ovCostTx("비용 수집기 연결 설정", "Connect the cost collector"), kind: "main", href: "/settings/integrations" }));
            host.replaceChildren(box);
          }
          ovCostDrawList();
          ovCostDrawSide(data);
          ovCostDrawTabs(data);
          window.FdaiParts.drawer.onLink("cost-governance", (raw) => ovCostOpenLink(String(raw)));
        });
      }

      /** Opens the item that the address names. Older links used cost-scope for a resource group. */
      function ovCostOpenLink(raw) {
        const data = liveCostData;
        if (!data) return false;
        const at = raw.indexOf(":");
        const [kind, id] = at < 0 ? ["", raw] : [raw.slice(0, at), raw.slice(at + 1)];
        const same = (v) => String(v || "").toLowerCase() === id.toLowerCase();
        const s = data.spend;
        const open = (hit, how) => (hit ? how(hit) : false);
        if (kind === "cost-kpi") return ovCostOpenFigure(id);
        if (kind === "cost-day") return open(ovCostDays(s?.daily).find((d) => d.day === id), ovCostOpenDay);
        if (kind === "cost-idle") return open((data.idle?.items || []).find((r) => same(r.id)), ovCostOpenIdle);
        if (kind === "cost-run") return open((data.receipts || []).find((r) => same(r.run_id)), ovCostOpenRun);
        if (kind === "cost-case") return open((data.cases || []).find((c) => same(c.run_id)), ovCostOpenCase);
        const unusual = ovCostUnusual(data.anomalies?.items).find((a) => same(a.key) || a.days.some((d) => same(d.event_id)));
        if (kind === "cost-anomaly" || unusual) return open(unusual, ovCostOpenUnusual);
        const scope = (s?.scopes || []).find((r) => same(r.id) || same(r.name));
        if (scope) return ovCostOpenScope({ ...scope, isScope: true });
        const service = (s?.services || []).find((r) => same(r.name));
        if (service) return ovCostOpenService(service);
        return open((data.inventory_groups || []).find((g) => same(g.group)), ovCostOpenGroup);
      }

      /** The screen without figures: still loading, or not measured. */
      function resetCostGovernance(msg, waiting) {
        liveCostData = null;
        ovWithParts(() => {
          if (liveCostData) return;
          const parts = window.FdaiParts;
          ovCostDrawChrome();
          document.getElementById("ovCostFigures").replaceChildren(...[["이번 달 비용", "Cost of this month"], ["월말 예상", "Expected at month end"], ["최근 7일", "Last 7 days"], ["이상 비용", "Unusual costs"]].map(([ko, en]) => parts.figure({ label: parts.tx(ko, en) })));
          ["ovCostPeriod", "ovCostTrendPeriod", "ovCostSpendCount", "ovCostAnomalyCount", "ovCostIdleCount", "ovCostRunCount", "ovCostCaseCount"].forEach((id) => { document.getElementById(id).textContent = ""; });
          const chart = document.getElementById("ovCostTrendChart");
          delete chart.dataset.sig;
          const box = () => (waiting ? parts.loading(3) : parts.state("unavailable", { text: msg }));
          chart.replaceChildren(waiting ? parts.loading(3) : parts.state("unavailable", { text: msg, onRetry: () => hydrateActivePanel("cost-governance", { force: true }) }));
          ["ovCostAnomalies", "ovCostIdle", "ovCostSteps", "ovCostCases", "ovCostSettlement"].forEach((id) => document.getElementById(id).replaceChildren(box()));
          ["ovCostSummary", "ovCostSource"].forEach((id) => document.getElementById(id).replaceChildren(waiting ? parts.loading(2) : ovKvRow(parts.tx("상태", "State"), parts.tx("미측정", "Not measured"))));
          document.getElementById("ovCostListChips").replaceChildren();
          ovCostTable.set([], msg);
          ovCostGroupTable.set([], msg);
          ovCostRunTable.set([], msg);
        });
      }

      function ovCostPickScope(id) {
        activeCostBudget = id;
        window.FdaiUrlState?.set?.({ budget: id !== "all" ? id : null, sub: null });
        if (id === "all" && resState.sub !== "all") applySubFilter("all");
        else hydrateActivePanel("cost-governance", { force: true });
      }

      document.getElementById("ovCostScopeChip")?.addEventListener("click", () => ovCostPickScope("all"));
      document.querySelectorAll("[data-cost-surface]").forEach((btn, i, all) => {
        btn.addEventListener("click", () => {
          const next = btn.getAttribute("data-cost-surface");
          const changed = activeCostSurface !== next;
          activeCostSurface = next;
          saveOvViewPrefs({ costSurface: next });
          window.FdaiUrlState?.set?.({ tab: next !== "overview" ? next : null, surface: null }, { push: changed });
          ovCostDrawChrome();
        });
        btn.addEventListener("keydown", (ev) => {
          const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: all.length - 1 }[ev.key];
          if (to === undefined) return;
          ev.preventDefault();
          const target = all[(to + all.length) % all.length];
          target.focus();
          target.click();
        });
      });
      document.getElementById("ovCostAnomalyChip")?.addEventListener("click", () => { ovCostOnlyUnusual = !ovCostOnlyUnusual; ovCostDrawList(); });
      [["ovCostSpendSearch", ovCostDrawList], ["ovCostRunSearch", ovCostDrawRuns]].forEach(([id, draw]) => {
        const input = document.getElementById(id);
        input?.addEventListener("input", draw);
        document.getElementById(`${id}Clear`)?.addEventListener("click", () => { input.value = ""; draw(); input.focus(); });
      });

      const ovCostNothing = () => window.fdaiAnnounce?.(ovCostTx("아직 불러온 비용이 없습니다.", "No costs are loaded yet."));
      /** The rows of the list as they are shown, for the exports. */
      function ovCostExportRows() {
        if (!liveCostData?.spend) return null;
        const s = liveCostData.spend;
        if (ovCostList === "group") return ovCostGroups(liveCostData).map((g) => ({ kind: "resource_group", name: g.group, resources: g.resource_count, cost: null }));
        return ovCostShown(liveCostData).map((r) => ({
          kind: r.isScope ? "subscription" : "service", name: r.name, currency: s.currency, month_to_date: r.month, share_pct: r.share === null ? null : Number(r.share.toFixed(2)),
          last_7_days: r.last_7_days, previous_7_days: r.previous_7_days, unusual: r.alerts, from: `${s.settled_until.slice(0, 8)}01`, to: s.settled_until,
        }));
      }
      document.getElementById("ovCostSpendCsvBtn")?.addEventListener("click", () => {
        const rows = ovCostExportRows();
        if (!rows?.length) return ovCostNothing();
        const keys = Object.keys(rows[0]);
        ovSaveCsv([keys, ...rows.map((r) => keys.map((k) => r[k] ?? ""))], `fdai-cost-${ovCostList}.csv`);
        window.fdaiAnnounce?.(ovCostTx(`CSV로 ${rows.length}행을 내보냈습니다.`, `Exported ${rows.length} rows as CSV.`));
      });
      document.getElementById("ovCostSpendJsonlBtn")?.addEventListener("click", () => {
        const rows = ovCostExportRows();
        if (!rows?.length) return ovCostNothing();
        ovExportJsonlSafe(rows, `fdai-cost-${ovCostList}.jsonl`);
      });
      document.getElementById("ovCostRunCsvBtn")?.addEventListener("click", () => {
        const rows = liveCostData?.receipts || [];
        if (!rows.length) return ovCostNothing();
        const keys = ["recorded_at", "scope_label", "status", "observation_count", "trend_point_count", "utilization_count", "recommendation_count", "venue", "run_id", "package_id"];
        ovSaveCsv([keys, ...rows.map((r) => keys.map((k) => r[k] ?? ""))], "fdai-cost-analysis-runs.csv");
      });
      document.getElementById("ovCostChecklistBtn")?.addEventListener("click", () => {
        const s = liveCostData?.spend;
        if (!s) return ovCostNothing();
        const items = ovCostUnusual(liveCostData.anomalies?.items);
        ovAddChecklistItem(items.length
          ? ovCostTx(`[비용] ${ovCostUnusualTitle(items[0])} 등 늘어난 비용 ${fmtNum(items.length)}건 확인`, `[Cost] Check ${fmtNum(items.length)} costs above usual, first ${ovCostUnusualTitle(items[0])}`)
          : ovCostTx(`[비용] 이번 달 비용 ${ovCostText(s.month)} 확인`, `[Cost] Check the cost of this month: ${ovCostText(s.month)}`), "/overview/cost-governance");
      });
      window.addEventListener("fdai:i18n-ready", () => { if (liveCostData) applyLiveCostGovernance(liveCostData); });

