// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ── Managed scope: what FDAI reads and what it may change ─────────────── */
    const govScopeState = { payload: null, page: 1, size: 25, sort: null, empty: "" };
    const scopeTx = (ko, en) => window.FdaiParts.tx(ko, en);
    const scopeCount = (n, unit = "개") => scopeTx(`${Number(n || 0).toLocaleString()}${unit}`, Number(n || 0).toLocaleString());
    const scopeSubName = (id) => (id ? window.FdaiParts?.where.nameOf(id) || window.fdaiV1Humanize?.shortSubscription?.(id) || id : scopeTx("구독 확인 안 됨", "Unknown subscription"));
    const scopeEntriesOf = (axis) => (Array.isArray(govScopeState.payload?.[axis]?.entries) ? govScopeState.payload[axis].entries : []);
    const scopeAllowed = (axis) => scopeEntriesOf(axis).filter((e) => e.state !== "excluded");
    const scopeReadText = (g) => (g.monitored === true ? scopeTx("허용", "Allowed") : g.monitored === false ? scopeTx("제외", "Excluded") : scopeTx("등록 안 됨", "Not registered"));
    const scopeChangeText = (g) => (g.changeable === true ? scopeTx("승인 후 가능", "After approval") : scopeTx("허용 안 됨", "Not allowed"));
    const scopeEnvText = (g) => (g.environments || []).join(", ");

    /** Runs `draw` once the shared parts are there. They load after this script. */
    function scopeWithParts(draw) {
      if (window.FdaiParts) draw();
      else document.addEventListener("DOMContentLoaded", draw, { once: true });
    }

    /** Groups of the subscription picked at the top, or null when they could not be read. */
    function scopeGroups() {
      const all = govScopeState.payload?.observed_resource_groups;
      if (!Array.isArray(all)) return null;
      const sub = document.querySelector("select[data-sub-filter]")?.value || "all";
      return sub === "all" ? all : all.filter((g) => g.subscription === sub);
    }

    function openScopeGroup(g, trigger) {
      const types = g.types || [];
      const canChange = g.changeable === true;
      return window.FdaiParts.drawer.open({
        id: `scope:${g.key}`,
        title: g.resource_group,
        badge: { text: canChange ? scopeTx("변경할 수 있음", "Can be changed") : scopeTx("읽기만 함", "Read only"), tone: canChange ? "human" : "neutral" },
        summary: g.monitored === null || g.monitored === undefined
          ? scopeTx("지금 등록된 범위에 없는 그룹입니다. 예전에 읽은 기록만 남아 있습니다.", "This group is not in the registered scope. Only earlier records are left.")
          : g.monitored === false
            ? scopeTx("읽기에서 제외한 그룹입니다. 예전에 읽은 기록만 남아 있습니다.", "This group is excluded from reading. Only earlier records are left.")
            : canChange
              ? scopeTx("이 그룹의 상태를 읽고, 담당자가 승인하면 리소스를 바꿀 수 있습니다.", "FDAI reads this group and may change its resources after an approval.")
              : scopeTx("이 그룹의 상태를 읽기만 합니다. 리소스를 바꾸지는 않습니다.", "FDAI only reads this group. It does not change its resources."),
        targets: [{ name: g.resource_group, type: "resource-group", icon: "/azure-icons/resource-groups.svg", sub: scopeSubName(g.subscription), href: `/overview/resources?q=${encodeURIComponent(g.resource_group)}` }],
        facts: [
          [scopeTx("리소스", "Resources"), scopeCount(g.resource_count)],
          [scopeTx("환경", "Environment"), scopeEnvText(g) || null, scopeTx("환경 태그가 없습니다", "No environment tag")],
          [scopeTx("읽기", "Reading"), scopeReadText(g)],
          [scopeTx("변경", "Changes"), scopeChangeText(g)],
          [scopeTx("마지막 변경", "Last change"), g.last_observed_at ? hTimestamp(g.last_observed_at) : null, scopeTx("읽은 시각이 없습니다", "No time was recorded")],
        ],
        sections: types.length ? [{
          title: scopeTx("리소스 유형", "Resource types"),
          count: scopeCount(types.length),
          list: types.map((t) => ({ name: hResourceType(t.type), icon: safeAssetPath(iconForResourceType(t.type)), sub: scopeCount(t.count) })),
        }] : [],
        next: {
          text: canChange ? scopeTx("범위를 줄이려면 제외 초안을 만드세요.", "To narrow the scope, draft an exclusion.") : scopeTx("변경까지 맡기려면 범위 초안을 만들어 승인을 받으세요.", "To allow changes, draft the scope and get it approved."),
          links: [
            { label: scopeTx("이 그룹으로 초안 만들기", "Draft with this group"), onClick: () => pickScopeGroupForDraft(g) },
            { label: scopeTx("이 그룹의 리소스 보기", "Show the resources of this group"), href: `/overview/resources?q=${encodeURIComponent(g.resource_group)}` },
            { label: scopeTx("시스템 구성도 보기", "Open the system map"), href: `/governance/architecture?scope=${encodeURIComponent(`rg:${g.resource_group}`)}` },
          ],
        },
        refs: [[scopeTx("구독 ID", "Subscription ID"), g.subscription], [scopeTx("범위 식별자", "Scope key"), g.key]],
        context: { entity_kind: "azure_resource" },
      }, trigger);
    }

    function pickScopeGroupForDraft(g) {
      const rg = document.getElementById("scopeDraftRg");
      const sub = document.getElementById("scopeDraftSub");
      if (rg) rg.value = g.resource_group;
      if (sub && g.subscription && [...sub.options].some((o) => o.value === g.subscription)) sub.value = g.subscription;
      window.FdaiParts.drawer.close();
      setScopeFeedback(scopeTx("선택한 리소스 그룹을 넣었습니다. 권한을 고른 뒤 초안에 추가하세요.", "The group is filled in. Pick the permission, then add it to the draft."), false);
      document.getElementById("scopeDraftAddBtn")?.focus();
    }

    /** What stands behind one of the four figures. */
    // The total is the one of all screens. A subscription is a resource too, and belongs to no group.
    const scopeOutside = () => Number(govScopeState.payload?.resources_outside_groups) || 0;
    function scopeTotal(groups) {
      const out = scopeOutside(), all = (groups.reduce((n, g) => n + g.resource_count, 0) + out).toLocaleString();
      return out ? scopeTx(`리소스 ${all}개 (그룹 밖 ${out}개 포함)`, `${all} resources (${out} outside the groups)`) : scopeTx(`리소스 ${all}개`, `${all} resources`);
    }
    function openScopeFigure(key, trigger) {
      const groups = scopeGroups() || [];
      const subs = scopeAllowed("monitoring");
      const acts = scopeAllowed("action");
      const updated = govScopeState.payload?.updated_at ? hTimestamp(govScopeState.payload.updated_at) : null;
      const subRows = [...new Set(subs.map((e) => e.subscription || e.address))].map((id) => {
        const own = groups.filter((g) => g.subscription === id);
        return { name: scopeSubName(id), icon: "/azure-icons/subscriptions.svg", sub: scopeTx(`리소스 그룹 ${own.length}개, 리소스 ${own.reduce((n, g) => n + g.resource_count, 0).toLocaleString()}개`, `${own.length} groups, ${own.reduce((n, g) => n + g.resource_count, 0).toLocaleString()} resources`) };
      });
      const groupRow = (g) => ({ name: g.resource_group, icon: "/azure-icons/resource-groups.svg", sub: `${scopeCount(g.resource_count)} · ${scopeSubName(g.subscription)}`, onOpen: (el) => openScopeGroup(g, el instanceof Element ? el : trigger) });
      const views = {
        subs: {
          title: scopeTx("등록 구독", "Registered subscriptions"),
          summary: subRows.length ? scopeTx(`구독 ${subRows.length}개를 읽고 있습니다. 등록하지 않은 구독은 읽거나 바꾸지 않습니다.`, `FDAI reads ${subRows.length} subscriptions. It neither reads nor changes any other subscription.`) : scopeTx("등록한 구독이 없습니다. 구독을 등록해야 리소스를 읽을 수 있습니다.", "No subscription is registered. Register one so FDAI can read its resources."),
          facts: [[scopeTx("마지막 갱신", "Last updated"), updated, scopeTx("갱신한 기록이 없습니다", "No update was recorded")]],
          sections: [{ title: scopeTx("구독", "Subscriptions"), count: scopeCount(subRows.length), list: subRows }],
          links: [{ label: scopeTx("구독 연결 설정 열기", "Open the subscription settings"), href: "/settings/scope" }, { label: scopeTx("시스템 구성도 보기", "Open the system map"), href: "/governance/architecture" }],
        },
        groups: {
          title: scopeTx("읽는 리소스 그룹", "Resource groups being read"),
          summary: scopeTx(`리소스 그룹 ${groups.length}개에서 리소스 ${groups.reduce((n, g) => n + g.resource_count, 0).toLocaleString()}개를 읽었습니다. ${scopeOutside() ? `구독처럼 그룹에 속하지 않는 항목도 ${scopeOutside()}개 있습니다. ` : ""}읽기 권한만으로는 리소스를 바꿀 수 없습니다.`, `${groups.length} resource groups with ${groups.reduce((n, g) => n + g.resource_count, 0).toLocaleString()} resources were read. ${scopeOutside() ? `Outside the groups: ${scopeOutside()}, such as the subscriptions. ` : ""}Reading does not allow changes.`),
          sections: [{ title: scopeTx("리소스가 많은 그룹", "Groups with the most resources"), list: groups.slice(0, 10).map(groupRow) }],
          links: [{ label: scopeTx("리소스 관계 보기", "Show how resources connect"), href: "/governance/ontology" }],
        },
        change: {
          title: scopeTx("변경할 수 있는 범위", "Scope that may be changed"),
          summary: acts.length ? scopeTx(`변경할 수 있는 범위가 ${acts.length}개 있습니다. 사전 점검과 담당자 승인을 마쳐야 실행합니다.`, `${acts.length} scopes may be changed. Every change needs a check and an approval first.`) : scopeTx("변경할 수 있는 범위가 없습니다. 모든 구독을 읽기만 합니다.", "Nothing may be changed. Every subscription is read only."),
          sections: acts.length ? [{ title: scopeTx("변경할 수 있는 범위", "Scope that may be changed"), list: acts.map((e) => ({ name: e.resource_group || scopeSubName(e.subscription || e.address), icon: e.resource_group ? "/azure-icons/resource-groups.svg" : "/azure-icons/subscriptions.svg", sub: e.resource_group ? scopeSubName(e.subscription) : scopeTx("구독 전체", "Whole subscription") })) }] : [],
          links: [{ label: scopeTx("승인 요청 열기", "Open the approval requests"), href: "/operations/hil-queue" }],
        },
        outside: {
          title: scopeTx("범위 밖 변경 시도", "Changes outside the scope"),
          summary: scopeTx("허용하지 않은 범위의 변경 요청은 실행하기 전에 막습니다. 몇 번 막았는지는 아직 세지 않습니다.", "A change outside the allowed scope is blocked before it runs. The number of blocked changes is not counted yet."),
          facts: [[scopeTx("막은 횟수", "Blocked"), null, scopeTx("아직 세지 않습니다", "Not counted yet")]],
          links: [{ label: scopeTx("변경 정책 보기", "Open the change policies"), href: "/governance/change-policies" }],
        },
      };
      const { links, ...view } = views[key];
      return window.FdaiParts.drawer.open({ id: `scope-figure:${key}`, ...view, next: { text: key === "change" && !acts.length ? scopeTx("변경이 필요하면 이 화면에서 범위 초안을 만들어 승인을 받으세요.", "If changes are needed, draft a scope on this screen and get it approved.") : scopeTx("할 일은 없습니다.", "Nothing needs to be done."), links }, context: { entity_kind: "panel" } }, trigger);
    }

    const SCOPE_FIGURES = [["subs", "등록 구독", "Subscriptions"], ["groups", "읽는 리소스 그룹", "Groups being read"], ["change", "변경할 수 있는 범위", "Scope open to changes"], ["outside", "범위 밖 변경 시도", "Changes outside the scope"]];
    function drawScopeFigures(waiting) {
      const groups = scopeGroups();
      const acts = scopeAllowed("action").length;
      const none = scopeTx("미측정", "Not measured");
      const values = {
        subs: [scopeCount(new Set(scopeAllowed("monitoring").map((e) => e.subscription || e.address)).size), ""],
        groups: groups ? [scopeCount(groups.length), scopeTotal(groups)] : [none, ""],
        change: [scopeCount(acts), acts ? scopeTx("승인 후 실행", "After approval") : scopeTx("모두 읽기만 함", "Everything is read only")],
        outside: [none, scopeTx("실행 전에 막음", "Blocked before it runs")],
      };
      document.getElementById("scopeFigures")?.replaceChildren(...SCOPE_FIGURES.map(([key, ko, en]) => {
        const label = scopeTx(ko, en);
        if (waiting || !govScopeState.payload) return window.FdaiParts.figure({ label, value: waiting ? "" : none });
        return window.FdaiParts.figure({ label, value: values[key][0], note: values[key][1], onOpen: (el) => openScopeFigure(key, el instanceof Element ? el : null) });
      }));
    }

    function scopeFilters() {
      const q = (document.getElementById("govScopeSearch")?.value || "").trim().toLowerCase();
      const change = document.getElementById("govScopeActionFilter")?.value || "all";
      const unregistered = document.getElementById("scopeUnobservedChip")?.getAttribute("aria-pressed") === "true";
      return { q, change, unregistered, any: Boolean(q || change !== "all" || unregistered) };
    }

    const SCOPE_COLUMNS = {
      name: (g) => g.resource_group,
      env: (g) => scopeEnvText(g),
      count: (g) => g.resource_count,
      read: (g) => scopeReadText(g),
      change: (g) => scopeChangeText(g),
      seen: (g) => g.last_observed_at || "",
    };
    function scopeRows() {
      const f = scopeFilters();
      const rows = (scopeGroups() || []).filter((g) => {
        if (f.change === "included" && g.changeable !== true) return false;
        if (f.change === "excluded" && g.changeable === true) return false;
        if (f.unregistered && g.monitored === true) return false;
        return !f.q || `${g.resource_group} ${g.subscription || ""} ${scopeSubName(g.subscription)} ${scopeEnvText(g)}`.toLowerCase().includes(f.q);
      });
      const by = govScopeState.sort && SCOPE_COLUMNS[govScopeState.sort.key];
      if (!by) return rows;
      const dir = govScopeState.sort.dir === "ascending" ? 1 : -1;
      return [...rows].sort((a, b) => dir * (typeof by(a) === "number" ? by(a) - by(b) : String(by(a)).localeCompare(String(by(b)), undefined, { numeric: true })));
    }

    function clearScopeFilters() {
      const search = document.getElementById("govScopeSearch");
      if (search) search.value = "";
      const change = document.getElementById("govScopeActionFilter");
      if (change) change.value = "all";
      const chip = document.getElementById("scopeUnobservedChip");
      chip?.setAttribute("aria-pressed", "false");
      chip?.classList.remove("is-active");
      window.FdaiUrlState?.set({ q: null, scope_action: null, unobserved: null });
      govScopeState.page = 1;
      renderScopeRows();
    }

    function renderScopeRows() {
      const tbody = document.querySelector("#tbl-scope tbody");
      if (!tbody || !window.FdaiParts || !govScopeState.payload) return;
      const parts = window.FdaiParts;
      const total = scopeGroups();
      const rows = scopeRows();
      const pages = Math.max(1, Math.ceil(rows.length / govScopeState.size));
      govScopeState.page = Math.min(Math.max(1, govScopeState.page), pages);
      const start = (govScopeState.page - 1) * govScopeState.size;
      const status = document.getElementById("scopeFilterLiveStatus");
      if (status) status.textContent = !total ? "" : rows.length === total.length ? scopeCount(total.length) : scopeTx(`${total.length}개 중 ${rows.length}개`, `${rows.length} of ${total.length}`);
      const chip = document.getElementById("scopeUnobservedChip");
      if (chip) chip.hidden = !(total || []).some((g) => g.monitored !== true) && chip.getAttribute("aria-pressed") !== "true";

      const pager = document.getElementById("scopeTablePager");
      if (pager) pager.hidden = true;
      if (!rows.length) {
        const tr = document.createElement("tr");
        const td = document.createElement("td");
        td.colSpan = 6;
        td.append(!total ? parts.state("unavailable", { text: scopeTx("리소스 그룹을 불러오지 못했습니다.", "The resource groups could not be read."), onRetry: () => probeGovernanceApi("scope", true) })
          : total.length ? parts.state("empty", { title: scopeTx("조건에 맞는 리소스 그룹이 없습니다", "No resource group matches") })
            : parts.state("empty", { title: scopeTx("읽은 리소스 그룹이 없습니다", "No resource group was read yet"), text: scopeTx("구독을 등록하면 다음 수집 때 나타납니다.", "Register a subscription. Its groups appear after the next collection.") }));
        if (total?.length) td.append(parts.button({ label: scopeTx("필터 초기화", "Clear the filters"), onClick: clearScopeFilters }));
        tr.append(td);
        tbody.replaceChildren(tr);
        return;
      }
      tbody.replaceChildren(...rows.slice(start, start + govScopeState.size).map((g) => {
        const tr = document.createElement("tr");
        tr.setAttribute("data-scope-item", `scope:${g.key}`);
        const cell = (cls, ...kids) => { const td = document.createElement("td"); td.className = cls; td.append(...kids); tr.append(td); };
        const name = mkEl("span", { className: "gov-res-cell" });
        name.append(mkEl("img", { src: "/azure-icons/resource-groups.svg", width: "18", height: "18", alt: "" }));
        const text = mkEl("span", { className: "gov-scope-name" });
        text.append(mkEl("strong", null, g.resource_group), mkEl("span", { className: "cell-muted" }, scopeSubName(g.subscription)));
        name.append(text);
        cell("", name);
        cell("", scopeEnvText(g) || scopeTx("태그 없음", "No tag"));
        cell("", scopeCount(g.resource_count));
        cell("", parts.badge(scopeReadText(g), g.monitored === true ? "live" : "neutral"));
        cell("", parts.badge(scopeChangeText(g), g.changeable === true ? "human" : "neutral"));
        cell("cell-muted", g.last_observed_at ? window.fdaiTime.short(g.last_observed_at) : scopeTx("기록 없음", "No record"));
        return parts.drawer.bindRow(tr, () => openScopeGroup(g, tr));
      }));
      if (pager && typeof window.fdaiRenderTablePager === "function") {
        window.fdaiRenderTablePager(pager, {
          total: rows.length,
          page: govScopeState.page,
          pageSize: govScopeState.size,
          pageSizes: [25, 50, 100],
          itemUnit: scopeTx("개 리소스 그룹", "resource groups"),
          sticky: true,
          hideWhenSinglePage: true,
          ariaLabel: scopeTx("리소스 그룹 페이지 이동", "Resource group pages"),
          scrollTarget: () => pager.previousElementSibling,
          onPageChange: (next) => { govScopeState.page = next; renderScopeRows(); },
          onPageSizeChange: (next) => { govScopeState.size = next; govScopeState.page = 1; renderScopeRows(); },
        });
      }
    }

    function drawScopeMissing() {
      const missing = Array.isArray(govScopeState.payload?.unobserved_entries) ? govScopeState.payload.unobserved_entries : [];
      const card = document.getElementById("scopeMissingCard");
      if (!card) return;
      card.hidden = !missing.length;
      document.getElementById("scopeMissingCount").textContent = scopeCount(missing.length);
      document.getElementById("scopeMissingList").replaceChildren(window.FdaiParts.list(missing.map((e) => ({
        title: e.resource_group,
        sub: `${scopeSubName(e.subscription)} · ${scopeTx("등록했지만 읽은 리소스가 없습니다", "Registered, but no resource was read")}`,
      }))));
    }

    function drawScopeDraftSubs() {
      const sel = document.getElementById("scopeDraftSub");
      const subs = [...new Set(scopeEntriesOf("monitoring").map((e) => e.subscription || e.address).filter(Boolean))];
      if (!sel) return;
      if (subs.length) updateHeaderSubFilterFromScopes(subs);
      const prev = sel.value;
      sel.replaceChildren(...(subs.length ? subs.map((s) => mkEl("option", { value: s, title: s }, scopeSubName(s))) : [mkEl("option", { value: "" }, scopeTx("등록된 구독 없음", "No subscription"))]));
      if (subs.includes(prev)) sel.value = prev;
    }

    function drawScope() {
      drawScopeDraftSubs();
      drawScopeFigures(false);
      drawScopeMissing();
      renderScopeRows();
      renderScopeJson();
    }

    /** The groups as text, for the exports. */
    const scopeExportRows = () => scopeRows().map((g) => ({
      resource_group: g.resource_group, subscription: g.subscription || "", environments: scopeEnvText(g), observed_resources: g.resource_count,
      monitoring_allowed: g.monitored === true, action_allowed: g.changeable === true, last_observed_at: g.last_observed_at || "",
    }));

    function wireScopeScreen() {
      const panel = document.querySelector('.panel-view[data-panel-id="scope"]');
      if (!panel || panel.dataset.scopeWired) return;
      panel.dataset.scopeWired = "1";
      const again = (url) => {
        govScopeState.page = 1;
        if (!applyingGovernanceUrlState && activeGovernancePanelId() === "scope") window.FdaiUrlState?.set(url);
        renderScopeRows();
      };
      document.getElementById("govScopeSearch").addEventListener("input", govDebounce(() => again({ q: scopeFilters().q || null }), 220));
      document.getElementById("govScopeActionFilter").addEventListener("change", (ev) => again({ scope_action: ev.target.value === "all" ? null : ev.target.value }));
      document.getElementById("scopeUnobservedChip").addEventListener("click", (ev) => {
        const next = ev.currentTarget.getAttribute("aria-pressed") !== "true";
        ev.currentTarget.setAttribute("aria-pressed", String(next));
        ev.currentTarget.classList.toggle("is-active", next);
        again({ unobserved: next ? "1" : null });
      });
      const table = document.getElementById("tbl-scope");
      table.addEventListener("fdai:sort", (ev) => {
        ev.preventDefault();
        govScopeState.sort = { key: ev.detail.key, dir: ev.detail.dir };
        renderScopeRows();
      });
      window.fdaiV1Table?.initSortable(table);
      document.getElementById("scopeChecklistBtn").addEventListener("click", (ev) => {
        const missing = govScopeState.payload?.unobserved_entries?.length || 0;
        govAddChecklistItem(`[관리 대상 범위 점검] 리소스를 찾지 못한 그룹 ${missing}개 확인`, { unobserved_groups: missing }, ev.currentTarget);
      });
      document.getElementById("scopeCopySummaryBtn").addEventListener("click", (ev) => govCopyJsonSafe({
        subscriptions_count: scopeAllowed("monitoring").length,
        action_allowed_entries: scopeAllowed("action").length,
        observed_resource_groups: scopeExportRows(),
        unobserved_groups: (govScopeState.payload?.unobserved_entries || []).map((e) => e.resource_group),
      }, "관측 범위 요약 JSON", ev.currentTarget));
      document.getElementById("scopeExportJsonlBtn").addEventListener("click", (ev) => govExportJsonlSafe(scopeExportRows(), "governance-scope.jsonl", ev.currentTarget));
      document.getElementById("scopeCsvBtn").addEventListener("click", () => {
        const rows = scopeExportRows();
        const keys = ["resource_group", "subscription", "environments", "observed_resources", "monitoring_allowed", "action_allowed", "last_observed_at"];
        const safe = (v) => { const s = String(v ?? ""); return `"${(/^[=+\-@\t\r]/.test(s) ? `'${s}` : s).replace(/"/g, '""')}"`; };
        const url = URL.createObjectURL(new Blob([`\uFEFF${[keys, ...rows.map((r) => keys.map((k) => r[k]))].map((r) => r.map(safe).join(",")).join("\n")}`], { type: "text/csv;charset=utf-8" }));
        const a = mkEl("a", { href: url, download: "governance-scope.csv" });
        a.click();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
      });
      window.addEventListener("fdai:i18n-ready", () => { if (govScopeState.payload) drawScope(); });
      window.FdaiParts.drawer.onLink("scope", (raw) => {
        const id = String(raw);
        if (!govScopeState.payload) return false;
        if (id.startsWith("scope-figure:")) return SCOPE_FIGURES.some(([k]) => id === `scope-figure:${k}`) ? openScopeFigure(id.slice(13)) : false;
        const key = id.replace(/^scope:/, "").toLowerCase();
        // An older link names the group only.
        const hit = (govScopeState.payload.observed_resource_groups || []).find((g) => g.key.toLowerCase() === key || g.resource_group.toLowerCase() === key);
        return hit ? openScopeGroup(hit) : false;
      });
    }

    function hydrateLiveScope(payload) {
      if (!payload) return;
      govScopeState.payload = payload;
      scopeWithParts(() => {
        wireScopeScreen();
        drawScope();
        window.FdaiParts.drawer.syncLink();
      });
    }

    /** The screen without data: still loading, or not measured. */
    function resetScope(notMeasured) {
      govScopeState.payload = null;
      scopeWithParts(() => {
        if (govScopeState.payload) return;
        wireScopeScreen();
        drawScopeFigures(!notMeasured);
        document.getElementById("scopeMissingCard").hidden = true;
        if (notMeasured) document.getElementById("scopeDraftSub").replaceChildren(mkEl("option", { value: "" }, scopeTx("구독을 불러오지 못했습니다", "Subscriptions could not be read")));
        document.getElementById("scopeFilterLiveStatus").textContent = "";
        const td = document.createElement("td");
        td.colSpan = 6;
        td.append(notMeasured ? window.FdaiParts.state("unavailable", { text: scopeTx("관리 대상 범위를 불러오지 못했습니다.", "The managed scope could not be read."), onRetry: () => probeGovernanceApi("scope", true) }) : window.FdaiParts.loading(6));
        const tr = document.createElement("tr");
        tr.append(td);
        document.querySelector("#tbl-scope tbody").replaceChildren(tr);
      });
    }

