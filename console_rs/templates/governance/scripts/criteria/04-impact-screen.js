// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---- change impact: which resources a change of one resource can reach, in up to three steps ---- */
    const IM_RISK = {
      A1: { tone: "live", name: ["변경 위험 낮음", "Low change risk"] },
      A2: { tone: "sre", name: ["변경 위험 보통", "Medium change risk"] },
      A3: { tone: "human", name: ["변경 위험 높음", "High change risk"] },
      A4: { tone: "sec", name: ["변경 위험 매우 높음", "Very high change risk"] },
    };
    const IM_STEPS = {
      1: { tone: "sre", name: ["1단계", "Step 1"], what: ["바로 연결됨", "Connected directly"], say: ["변경 대상과 바로 연결되어 있어 가장 먼저 영향을 받을 수 있습니다.", "These are connected to the target directly, so a change can reach them first."] },
      2: { tone: "auto", name: ["2단계", "Step 2"], what: ["한 개를 거쳐 연결됨", "Through one other"], say: ["다른 리소스 하나를 거쳐 영향을 받을 수 있습니다.", "A change can reach these through one other resource."] },
      3: { tone: "soft", name: ["3단계", "Step 3"], what: ["두 개를 거쳐 연결됨", "Through two others"], say: ["다른 리소스 두 개를 거쳐 영향을 받을 수 있습니다.", "A change can reach these through two other resources."] },
    };
    /** How one resource hangs on the one before it, read from the affected resource. */
    const IM_LINKS = {
      contains: ["상위 리소스에 포함됨", "Inside its parent"],
      attached_to: ["붙어 있음", "Attached"],
      depends_on: ["의존함", "Depends on it"],
      workload_depends_on: ["의존함", "Depends on it"],
      runtime_calls: ["실행 중 호출함", "Calls it"],
      routes_to: ["트래픽을 보냄", "Sends traffic to it"],
      emits_to: ["로그를 보냄", "Sends logs to it"],
      peered_with: ["네트워크 피어링", "Network peering"],
      workload_runs_on: ["그 위에서 실행됨", "Runs on it"],
      kubernetes_scheduled_on: ["그 노드에서 실행됨", "Runs on that node"],
      kubernetes_owned_by: ["컨트롤러가 관리함", "Managed by a controller"],
      kubernetes_backed_by: ["그 위에서 실행됨", "Runs on it"],
    };
    const IM_API = "/api/v1/governance/blast-radius";
    const im = { target: "", hop: 3, q: "", step: "all", high: false, page: 1, whole: null, loading: null, moreTargets: false, search: null, table: null };

    const imAll = () => {
      const data = imScreen.state.data;
      const whole = im.whole?.target_id === data.target_id && im.whole.total_affected === data.total_affected ? im.whole : data;
      return whole.affected_resources || [];
    };
    const imCount = (data, hop) => Number(data[`hop_${hop}`] || 0);
    const imReach = (data) => [1, 2, 3].filter((h) => h <= im.hop).reduce((sum, h) => sum + imCount(data, h), 0);
    const imRisk = (data) => IM_RISK[String(data.risk_class || "").toUpperCase()] || null;
    const imName = (r) => String(r.display_name || r.name || "").trim() || shortRefName(r.id);
    const imType = (r) => gcTypeName(r.resource_type || r.object_type);
    const imGroup = (id) => (String(id || "").match(/\/resource-?groups?\/([^/]+)/i) || [])[1] || "";
    /** The resource group, unless the resource is the group itself. */
    const imOtherGroup = (id, name) => (imGroup(id).toLowerCase() === String(name || "").toLowerCase() ? "" : imGroup(id));
    /** The name of a subscription, which the answer holds only for those that are resources of it. */
    function imSub(id) {
      const data = imScreen.state.data;
      if (!id) return "";
      if (id === data.target_id) return String(data.target);
      const known = (data.candidates || []).find((c) => c.id === id) || imAll().find((r) => r.id === id);
      return known ? imName(known) : hShortSub(id);
    }
    const imLink = (type) => gcT(IM_LINKS[String(type || "").toLowerCase()]) || gcNamed(hLinkType(type), type);
    /** Resources that carry others, or that this change reaches at once. */
    const imIsHigh = (r) => Number(r.hop) === 1 || /^(depends_on|routes_to|peered_with)$/.test(r.link_type || "")
      || /kubernetes|managedclusters|postgres|sql|key-?vault|secret-store|gateway|firewall|vnet|subnet|storage/i.test(r.resource_type || "");
    const imKids = (id) => imAll().filter((r) => r.parent_id === id);
    const imNum = (n) => gcTx(`${gcNum(n)}개`, gcNum(n));
    const imNamedCount = (n) => gcTx(`리소스 ${gcNum(n)}개`, `${gcNum(n)} ${Number(n) === 1 ? "resource" : "resources"}`);
    const imContext = (kind, id) => ({ source_domain: "governance", source_panel: "blast-radius", entity_kind: kind, entity_id: id });
    const imMaps = (id) => gcLinks(
      { panel: "ontology", label: gcTx("연결된 리소스 보기", "See connected resources"), href: selBuildUrl("ontology", id) },
      { panel: "architecture", label: gcTx("시스템 구성도에서 경로 보기", "View in the system map"), href: selBuildUrl("architecture", id) });
    const imAffId = (r) => `blast-aff:${r.id}`;

    const imScreen = gcScreen({
      id: "blast-radius",
      url: () => `${IM_API}?hop=3${im.target ? `&target=${encodeURIComponent(im.target)}` : ""}`,
      usable: (body) => {
        if (!body.data || body.measurement_state === "not-measured" || body.data.measurement_status !== "measured") return null;
        // An access right on the way is named as one. Its ID says nothing.
        (body.data.affected_resources || []).forEach((r) => { if (window.FdaiRights.is(r.parent_id)) r.parent_name = gcTx("접근 권한", "an access right"); });
        return body.data;
      },
      restore: () => {
        const get = (key) => window.FdaiUrlState?.getParam?.(key, "") || "";
        const item = get("item");
        // Links of other screens name the resource to change as the item.
        const target = item && !/^(blast-aff:|impact-)/.test(item) ? item : "";
        if (target) window.FdaiUrlState.set({ target, item: null });
        const hop = Number(get("hop"));
        const step = get("aff_hop");
        Object.assign(im, {
          target: target || get("target"), hop: [1, 2, 3].includes(hop) ? hop : 3, q: get("q"),
          step: IM_STEPS[step] ? step : "all", high: /^(1|true)$/.test(get("high_impact")),
        });
      },
      draw: imDraw,
      openLinked: imOpenLinked,
    });

    function imChoose(values) {
      Object.assign(im, values, { page: 1 });
      window.FdaiUrlState?.set({ hop: im.hop === 3 ? null : String(im.hop), q: im.q || null, aff_hop: im.step === "all" ? null : im.step, high_impact: im.high ? "1" : null });
      if ("hop" in values) imDrawGraph();
      imDrawList();
      // A search in a part of the list would say that something is not affected when it only is not loaded.
      if (im.q || im.high || im.step !== "all") imLoadWhole();
    }
    function imReset() {
      const input = document.getElementById("blastAffSearch");
      if (input) input.value = "";
      imChoose({ hop: 3, q: "", step: "all", high: false });
    }
    function imPick(id) {
      if (!id) return;
      gcAfterClose(() => {
        Object.assign(im, { target: id, q: "", step: "all", high: false, page: 1 });
        window.FdaiUrlState?.set({ target: id, item: null, q: null, aff_hop: null, high_impact: null }, { push: true });
        gcRefresh("blast-radius", false);
      });
    }
    /** Everyone who needs the whole list waits for the same answer. */
    const imLoadWhole = () => (im.loading ||= imReadWhole().finally(() => { im.loading = null; if (imScreen.state.data) imDrawList(); }));
    async function imReadWhole() {
      const data = imScreen.state.data;
      if (!data?.target_id || imAll().length >= data.total_affected || im.failed === data.target_id) return;
      if (im.whole?.target_id === data.target_id && im.whole.total_affected === data.total_affected) return;
      // The list says that it waits, once this call is known as the one that is running.
      await null;
      imDrawList();
      const res = await govFetchAbortable("criteria:blast-radius:all", `${IM_API}?hop=3&list=all&target=${encodeURIComponent(data.target_id)}`);
      const whole = res?.ok ? imScreen.usable(res.data || {}) : null;
      if (whole) im.whole = whole;
      else if (!res?.aborted) im.failed = data.target_id;
    }

    /* ---- details ---- */
    const imAsList = (rows) => rows.slice(0, 8).map((r) => ({ name: imName(r), sub: `${imType(r)} · ${imLink(r.link_type)}`, onOpen: (node) => imOpenResource(r, node) }));
    const imKinds = (data, keep) => {
      const sums = new Map();
      (data.type_breakdown || []).filter(keep).forEach((k) => sums.set(k.resource_type, (sums.get(k.resource_type) || 0) + Number(k.count || 0)));
      return [...sums].map(([type, count]) => ({ type, count })).sort((a, b) => b.count - a.count);
    };
    const imKindFacts = (kinds) => (kinds.length ? { title: gcTx("종류별 개수", "Count by kind"), facts: kinds.slice(0, 6).map((k) => [gcTypeName(k.type), imNum(k.count)]) } : null);
    const imGuards = () => ({ title: gcTx("변경 전에 확인할 안전장치", "Safeguards to check before the change"), list: Object.entries(PL_GUARDS).map(([, def]) => ({ name: gcT(def.name), sub: gcT(def.short) })) });
    const imApprovals = () => gcLinks({ panel: "change-requests", label: gcTx("변경 요청 열기", "Open the change requests"), href: "/operations/change-requests" }, { panel: "hil-queue", label: gcTx("승인 요청 열기", "Open the approval requests"), href: "/operations/hil-queue" });

    function imOpenTarget(trigger) {
      const data = imScreen.state.data;
      const total = Number(data.total_affected || 0);
      const risk = imRisk(data);
      const subs = data.affected_subscription_breakdown || [];
      return window.FdaiParts.drawer.open({
        id: "impact-target",
        title: gcTx("변경 영향 전체", "Everything a change can reach"),
        badge: risk ? { text: gcT(risk.name), tone: risk.tone } : null,
        meta: String(data.target || ""),
        summary: [total
          ? gcTx(`이 리소스를 변경하면 연결된 리소스 ${gcNum(total)}개가 영향을 받을 수 있습니다. 바로 연결된 ${gcNum(imCount(data, 1))}개부터 확인하세요.`, `Changing this resource can affect ${gcNum(total)} connected resources. Check the ${gcNum(imCount(data, 1))} connected directly first.`)
          : gcTx("연결이 확인된 리소스가 없어, 다른 리소스에 미치는 영향이 확인되지 않았습니다.", "No connected resource is known, so no effect on others was found.")],
        targets: [{ name: String(data.target || ""), icon: data.target_icon || gcIcon(data.target_type), sub: [gcTypeName(data.target_type), imOtherGroup(data.target_id, data.target)].filter(Boolean).join(" · ") }],
        facts: [
          ...Object.entries(IM_STEPS).map(([hop, def]) => [`${gcT(def.name)} · ${gcT(def.what)}`, imNum(imCount(data, hop))]),
          [gcTx("영향을 받는 구독", "Subscriptions affected"), subs.length ? imNum(subs.length) : "", gcTx("구독을 알 수 있는 리소스가 없습니다", "No affected resource names its subscription")],
          [gcTx("위치", "Location"), window.FdaiParts.region(data.target_location || ""), gcTx("이 종류의 리소스는 위치를 보고하지 않을 수 있습니다", "This kind of resource may not report a location")],
        ],
        sections: [
          subs.length > 1 ? { title: gcTx("구독별 개수", "Count by subscription"), facts: subs.slice().sort((a, b) => b.count - a.count).slice(0, 10).map((s) => [imSub(s.subscription_id), imNum(s.count)]) } : null,
          imKindFacts(imKinds(data, () => true)),
          imGuards(),
          gcDrawerTools(imSummary(data), gcTx("변경 영향 분석", "Change impact"), gcTx(`변경 전 영향 확인: ${data.target}`, `Check the impact before changing ${data.target}`), { target: data.target_id }),
        ],
        next: { text: total ? gcTx("변경하기 전에 1단계 리소스의 담당자에게 알리고, 승인을 받은 뒤 진행하세요.", "Before the change, tell the owners of the step 1 resources and get an approval.") : gcTx("할 일은 없습니다.", "Nothing needs to be done."), links: [...imMaps(data.target_id), ...imApprovals()] },
        refs: [[gcTx("리소스 ID", "Resource ID"), data.target_id], [gcTx("위험 등급 코드", "Risk code"), data.risk_class], [gcTx("구독", "Subscription"), data.target_subscription]],
        context: imContext("azure_resource", data.target_id),
      }, trigger);
    }
    function imOpenStep(hop, trigger) {
      const data = imScreen.state.data;
      const def = IM_STEPS[hop];
      const count = imCount(data, hop);
      const rows = imAll().filter((r) => Number(r.hop) === Number(hop));
      return window.FdaiParts.drawer.open({
        id: `impact-step-${hop}`,
        title: `${gcT(def.name)} · ${gcT(def.what)}`,
        meta: String(data.target || ""),
        summary: [count ? gcT(def.say) : gcTx("이 단계에 연결된 리소스가 없습니다.", "No resource is connected at this step.")],
        facts: [
          [gcTx("영향을 받을 수 있는 리소스", "Resources it can affect"), imNum(count)],
          [gcTx("전체 중 비율", "Share of all"), gcPct(count, data.total_affected), gcTx("영향을 받는 리소스가 없습니다", "No resource is affected")],
        ],
        sections: [imKindFacts(imKinds(data, (k) => Number(k.hop) === Number(hop))), rows.length ? { title: gcTx("먼저 확인할 리소스", "Resources to check first"), list: imAsList(rows) } : null],
        next: count ? { text: gcTx("목록에서 이 단계만 골라 전체를 확인하세요.", "Choose this step in the list to see all of them."), links: [{ label: gcTx("이 단계만 목록에서 보기", "Show this step in the list"), onClick: () => gcAfterClose(() => { imChoose({ hop: 3, step: String(hop) }); imScreen.host().querySelector(".gc-impact-list")?.scrollIntoView({ block: "start" }); }) }] } : { text: gcTx("할 일은 없습니다.", "Nothing needs to be done.") },
        context: imContext("azure_resource", data.target_id),
      }, trigger);
    }
    /** The resources between the target and this one, the nearest to the target first. */
    function imPath(r) {
      const byId = new Map(imAll().map((x) => [x.id, x]));
      const path = [];
      for (let at = byId.get(r.parent_id); at && path.length < 3; at = byId.get(at.parent_id)) path.unshift(at);
      return path;
    }
    function imOpenResource(r, trigger) {
      const data = imScreen.state.data;
      const hop = Number(r.hop);
      const def = IM_STEPS[hop] || IM_STEPS[1];
      const kids = imKids(r.id);
      const parent = r.parent_name || data.target;
      return window.FdaiParts.drawer.open({
        id: imAffId(r),
        title: imName(r),
        badge: { text: gcT(def.name), tone: "neutral" },
        meta: imType(r),
        summary: [
          hop <= 1 ? gcTx("변경 대상과 바로 연결되어 있어 가장 먼저 영향을 받을 수 있습니다.", "It is connected to the target directly, so a change can reach it first.")
            : gcTx(`${parent}에 연결되어 있어 변경 영향이 ${hop}단계를 거쳐 올 수 있습니다.`, `It is connected to ${parent}, so a change can reach it in ${hop} steps.`),
          kids.length ? gcTx(`이 리소스를 거쳐 ${gcNum(kids.length)}개가 더 영향을 받을 수 있습니다.`, `Through it, ${gcNum(kids.length)} more can be affected.`) : "",
        ],
        targets: [{ name: imName(r), icon: r.icon || gcIcon(r.resource_type), sub: [imType(r), imOtherGroup(r.id, imName(r))].filter(Boolean).join(" · ") }],
        facts: [
          [gcTx("연결 관계", "Connection"), imLink(r.link_type)],
          [gcTx("리소스 그룹", "Resource group"), imGroup(r.id), gcTx("리소스 그룹에 속하지 않는 리소스입니다", "It does not belong to a resource group")],
          [gcTx("구독", "Subscription"), imSub(r.subscription_id), gcTx("구독을 알 수 없습니다", "The subscription is not known")],
        ],
        sections: [
          { title: gcTx("영향이 오는 경로", "How the change reaches it"), list: [
            { name: String(data.target || ""), sub: gcTx("변경 대상", "Resource to change"), onOpen: imOpenTarget },
            ...imPath(r).map((x) => ({ name: imName(x), sub: `${imType(x)} · ${imLink(x.link_type)}`, onOpen: (node) => imOpenResource(x, node) })),
            { name: imName(r), sub: `${imType(r)} · ${imLink(r.link_type)}` }] },
          kids.length ? { title: gcTx("이 리소스를 거쳐 영향을 받는 리소스", "Affected through this resource"), count: kids.length, list: imAsList(kids) } : null,
          imGuards(),
        ],
        next: {
          text: gcTx("대상을 변경하기 전에 이 리소스가 멈춰도 되는지 확인하세요.", "Before the change, check whether this resource may be interrupted."),
          links: [{ label: gcTx("이 리소스를 변경 대상으로 다시 분석", "Analyze a change of this resource"), onClick: () => imPick(r.id) }, ...imMaps(r.id)],
        },
        refs: [[gcTx("리소스 ID", "Resource ID"), r.id], [gcTx("종류 코드", "Kind code"), r.resource_type], [gcTx("연결 코드", "Connection code"), r.link_type]],
        context: imContext("azure_resource", String(r.id)),
      }, trigger);
    }
    function imOpenLinked(id) {
      const data = imScreen.state.data;
      if (!data?.target_id) return false;
      if (id === "impact-target") return imOpenTarget();
      const step = String(id).match(/^impact-step-([123])$/);
      if (step) return imOpenStep(step[1]);
      if (!String(id).startsWith("blast-aff:")) return false;
      const found = imAll().find((r) => imAffId(r) === id);
      if (found) return imOpenResource(found);
      if (imAll().length < data.total_affected && im.failed !== data.target_id) imLoadWhole().then(() => { if (imAll().some((r) => imAffId(r) === id)) window.FdaiParts.drawer.syncLink(); });
      return false;
    }

    /* ---- graph ---- */
    /** Nodes to draw: resources that lead on to others come first, and each one hangs on a drawn parent. */
    function imNodes(narrow) {
      const all = imAll();
      const caps = narrow ? { 1: [6], 2: [4, 6], 3: [4, 6, 5] }[im.hop] : { 1: [12], 2: [6, 12], 3: [6, 11, 10] }[im.hop];
      const kids = new Map();
      all.forEach((r) => kids.set(r.parent_id, [...(kids.get(r.parent_id) || []), r]));
      const weight = (r, depth = 0) => (kids.get(r.id) || []).reduce((sum, k) => sum + (Number(k.hop) === Number(r.hop) + 1 && depth < 2 ? 1 + 4 * weight(k, depth + 1) : 0), 0);
      const best = (rows) => rows.map((r) => [weight(r), r]).sort((a, b) => b[0] - a[0]).map(([, r]) => r);
      const rings = [];
      let parents = [imScreen.state.data.target_id];
      caps.forEach((cap, i) => {
        const queues = parents.map((id) => best((kids.get(id) || []).filter((r) => Number(r.hop) === i + 1)));
        const taken = queues.map(() => []);
        let left = Math.min(cap, queues.reduce((n, q) => n + q.length, 0));
        for (let at = 0; left > 0; at = (at + 1) % queues.length) if (queues[at].length) { taken[at].push(queues[at].shift()); left -= 1; }
        rings.push(taken.flat());
        parents = rings[i].map((r) => r.id);
      });
      return rings;
    }
    const imShort = (text, max) => (text.length > max ? `${text.slice(0, Math.ceil(max / 2) - 1)}…${text.slice(-(Math.floor(max / 2)))}` : text);
    function imDrawGraph() {
      const host = document.getElementById("blastGraph");
      const data = imScreen.state.data;
      if (!host || !data?.target_id) return;
      const parts = window.FdaiParts;
      const width = Math.min(1000, Math.max(220, Math.round(host.clientWidth || 720)));
      const narrow = width < 560;
      im.drawnWidth = width;
      const rings = imNodes(narrow);
      const depth = rings.length;
      const height = narrow ? Math.min(330, width + 10) : 440;
      const cx = width / 2;
      const cy = height / 2 - 6;
      const reach = narrow ? [cx - (depth === 1 ? 34 : 16), cy - 18] : [cx - 62, cy - 36];
      const at = depth === 1 ? [0.92] : depth === 2 ? [0.5, 1] : [0.4, 0.71, 1];
      const svg = mkSvgEl("svg", { class: "gc-graph", viewBox: `0 0 ${width} ${height}`, width: String(width), height: String(height), role: "group", "aria-label": gcTx("변경 대상에서 단계별로 퍼지는 영향", "Impact spreading from the target, step by step") });
      const links = mkSvgEl("g", { class: "gc-graph-links", "aria-hidden": "true" });
      const spots = new Map([[data.target_id, [cx, cy]]]);
      for (let i = depth; i > 0; i -= 1) svg.append(mkSvgEl("ellipse", { class: `gc-ring is-${i}`, cx, cy, rx: reach[0] * at[i - 1], ry: reach[1] * at[i - 1], "aria-hidden": "true" }));
      svg.append(links);
      const node = (r, x, y, ring) => {
        const name = ring ? imName(r) : String(data.target);
        const size = ring ? 28 : 44;
        const label = ring ? `${name}, ${imType(r)}, ${gcT(IM_STEPS[ring].name)}` : `${name}, ${gcTx("변경 대상", "Resource to change")}`;
        const open = (ev) => (ring ? imOpenResource(r, ev.currentTarget) : imOpenTarget(ev.currentTarget));
        const g = mkSvgEl("g", { class: `gc-node is-${ring}`, tabindex: "0", role: "button", "aria-label": label, transform: `translate(${x.toFixed(1)} ${y.toFixed(1)})`, "data-gc-id": ring ? r.id : "target", "data-action-surface": "none" });
        const title = mkSvgEl("title", {}, label);
        g.append(title, mkSvgEl("circle", { r: size / 2 }), mkSvgEl("image", { href: safeAssetPath(ring ? r.icon || gcIcon(r.resource_type) : data.target_icon || gcIcon(data.target_type)), x: -size / 4, y: -size / 4, width: size / 2, height: size / 2, "aria-hidden": "true" }));
        if (!ring || !narrow || depth === 1) g.append(mkSvgEl("text", { y: size / 2 + 13, "text-anchor": "middle" }, imShort(name, ring ? (narrow ? 11 : 15) : 22)));
        g.addEventListener("click", open);
        g.addEventListener("keydown", (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); open(ev); } });
        return g;
      };
      const nodes = [];
      let before = null;
      rings.forEach((rows, i) => {
        // Ordered by the place of the parent, so that few lines cross.
        const place = (r) => (before ? before.indexOf(r.parent_id) : 0);
        const sorted = rows.slice().sort((a, b) => place(a) - place(b));
        const step = (2 * Math.PI) / Math.max(sorted.length, 1);
        const spot = (n, turn) => [cx + Math.cos(turn + step * n) * reach[0] * at[i], cy + Math.sin(turn + step * n) * reach[1] * at[i]];
        // Turned so that the resources of a ring lie close to what they hang on. The first ring keeps the sides free for the name in the middle.
        const strain = (turn) => sorted.reduce((sum, r, n) => { const from = spots.get(r.parent_id) || [cx, cy]; const [x, y] = spot(n, turn); return sum + (x - from[0]) ** 2 + (y - from[1]) ** 2; }, 0);
        const turn = before ? sorted.flatMap((_, n) => [n, n + 0.5]).map((n) => -Math.PI / 2 + step * n).reduce((a, b) => (strain(b) < strain(a) ? b : a), -Math.PI / 2) : -Math.PI / 2;
        sorted.forEach((r, n) => {
          const [x, y] = spot(n, turn);
          spots.set(r.id, [x, y]);
          const from = spots.get(r.parent_id);
          if (from) links.append(mkSvgEl("line", { class: `is-${i + 1}`, x1: from[0].toFixed(1), y1: from[1].toFixed(1), x2: x.toFixed(1), y2: y.toFixed(1) }));
          nodes.push(node(r, x, y, i + 1));
        });
        before = sorted.map((r) => r.id);
      });
      svg.append(node(null, cx, cy, 0), ...nodes);
      const legend = gcEl("ul", { className: "gc-legend" }, rings.map((rows, i) => gcEl("li", null, gcEl("i", { className: `gc-dot is-${i + 1}`, "aria-hidden": "true" }), `${gcT(IM_STEPS[i + 1].name)} · ${imNum(imCount(data, i + 1))}${rows.length < imCount(data, i + 1) ? gcTx(` 중 ${rows.length}개 표시`, `, ${rows.length} drawn`) : ""}`)));
      host.replaceChildren(imReach(data) ? svg : parts.state("empty", { title: gcTx("연결된 리소스가 없습니다", "No resource is connected"), text: gcTx("이 리소스를 변경해도 다른 리소스에 미치는 영향이 확인되지 않았습니다.", "No effect of a change on other resources was found.") }), imReach(data) ? legend : "");
    }

    /* ---- list ---- */
    const imRows = () => {
      const q = im.q.trim().toLowerCase();
      return imAll().filter((r) => Number(r.hop) <= im.hop && (im.step === "all" || String(r.hop) === im.step) && (!im.high || imIsHigh(r))
        && (!q || [imName(r), imType(r), imGroup(r.id), r.parent_name, r.id, imLink(r.link_type)].some((v) => String(v || "").toLowerCase().includes(q))));
    };
    const imEffect = (r) => (Number(r.hop) <= 1 ? gcTx("변경 대상과 바로 연결됨", "Connected to the target") : gcTx(`${r.parent_name || "다른 리소스"} 거쳐 연결됨`, `Through ${r.parent_name || "another resource"}`));
    const imColumns = () => [gcTx("영향 리소스", "Affected resource"), gcTx("단계", "Step"), gcTx("연결 관계", "Connection"), gcTx("영향 경로", "Reached through")];
    function imDrawList() {
      const host = document.getElementById("blastList");
      const data = imScreen.state.data;
      if (!host || !data) return;
      const parts = window.FdaiParts;
      const all = imAll();
      const rows = imRows();
      const total = Number(data.total_affected || 0);
      const missing = total - all.length;
      // The steps are counted by the server, so their numbers are right even before every resource is loaded.
      const match = im.q || im.high ? rows.length : im.step !== "all" ? imCount(data, im.step) : imReach(data);
      document.getElementById("blastListCount").textContent = im.loading && (im.q || im.high) ? "" : match < total ? gcTx(`${gcNum(total)}개 중 ${gcNum(match)}개`, `${gcNum(match)} of ${gcNum(total)}`) : imNum(total);
      const high = document.getElementById("blastHighImpactChip");
      high.setAttribute("aria-pressed", String(im.high));
      high.classList.toggle("is-active", im.high);
      document.getElementById("blastAffHopFilter").value = im.step;
      document.querySelectorAll("#blastHops [data-gc-hop]").forEach((b) => b.setAttribute("aria-pressed", String(Number(b.dataset.gcHop) === im.hop)));
      const more = document.getElementById("blastListNote");
      more.replaceChildren(...(im.loading ? [gcEl("span", { role: "status" }, gcTx("나머지 리소스를 불러오는 중입니다…", "Loading the other resources…"))]
        : missing > 0 ? [gcEl("span", null, im.failed === data.target_id
          ? gcTx(`나머지 ${gcNum(missing)}개를 불러오지 못했습니다.`, `The other ${gcNum(missing)} could not be loaded.`)
          : gcTx(`중요한 ${gcNum(all.length)}개를 먼저 표시했습니다.`, `The ${gcNum(all.length)} most important ones are shown first.`)),
        gcButton(im.failed === data.target_id ? gcTx("다시 시도", "Try again") : gcTx(`나머지 ${gcNum(missing)}개도 보기`, `Show the other ${gcNum(missing)}`), () => { im.failed = ""; imLoadWhole(); }, { id: "blastLoadAllBtn" })] : []));
      if (!rows.length) {
        if (im.loading) { host.replaceChildren(parts.loading(4)); return; }
        const none = parts.state("empty", { title: total ? gcTx("조건에 맞는 리소스가 없습니다", "No resource matches") : gcTx("영향을 받는 리소스가 없습니다", "No resource is affected") });
        if (total) none.append(parts.button({ label: gcTx("필터 초기화", "Reset filters"), onClick: imReset }));
        host.replaceChildren(none);
        return;
      }
      im.page = gcPageIn(im.page, rows.length);
      const columns = imColumns();
      host.replaceChildren(gcTable({
        id: "tbl-blast-affected",
        label: gcTx("영향을 받는 리소스", "Affected resources"),
        columns,
        rows: gcSlice(rows, im.page).map((r) => ({
          id: imAffId(r),
          cells: [gcEl("div", { className: "gc-name" }, gcEl("img", { src: safeAssetPath(r.icon || gcIcon(r.resource_type)), alt: "" }), gcEl("div", null, gcEl("strong", null, imName(r)), gcEl("small", null, [imType(r), imOtherGroup(r.id, imName(r))].filter(Boolean).join(" · ")))),
            gcEl("span", { className: "gc-step" }, gcEl("i", { className: `gc-dot is-${r.hop}`, "aria-hidden": "true" }), gcT(IM_STEPS[r.hop]?.name)), imLink(r.link_type), imEffect(r)],
          open: (node) => imOpenResource(r, node),
        })),
      }), gcPager(rows.length, im.page, (page) => { im.page = page; imDrawList(); }));
      const picker = document.getElementById("blastColPickerHost");
      window.fdaiAttachColumnPicker?.(document.getElementById("tbl-blast-affected"), "gov-blast-affected", picker);
    }

    /* ---- copy and export ---- */
    const imSummary = (data) => ({
      target: data.target, target_id: data.target_id, target_type: data.target_type, risk_class: data.risk_class,
      steps: { 1: imCount(data, 1), 2: imCount(data, 2), 3: imCount(data, 3) }, total_affected: data.total_affected,
      subscriptions: data.affected_subscription_breakdown || [], kinds: data.type_breakdown || [],
    });
    const imCsv = () => [[...imColumns(), gcTx("종류", "Kind"), gcTx("리소스 그룹", "Resource group"), gcTx("리소스 ID", "Resource ID")],
      ...imRows().map((r) => [imName(r), gcT(IM_STEPS[r.hop]?.name), imLink(r.link_type), imEffect(r), imType(r), imGroup(r.id), String(r.id)])];

    /* ---- choice of the target ---- */
    const IM_NOT_RESOURCES = new Set(["resourcetype", "resourceclass", "property", "change", "causalhypothesis", "costobservation", "benchmarkvalidation", "diagnosticmechanism", "frameworkcontrol", "policyartifact", "rule", "framework", "controlobjective", "ruleobjectivebinding", "signaltype", "actiontype", "reviewcase", "reviewcheck", "evidenceartifact", "auditevent", "conversation", "conversationturn"]);
    const imIsResource = (it) => ![it?.object_type, it?.rawType || it?.resource_type, it?.typeLabel].some((v) => IM_NOT_RESOURCES.has(String(v || "").trim().toLowerCase()));
    function imSuggestion(c) {
      const id = String(c.id || "");
      const type = String(c.rawType || c.resource_type || c.object_type || "Resource");
      const name = String(c.display_name || c.name || shortRefName(id));
      const sub = String(c.subHint || c.subscription || (id.match(/^(scope-[^/]+)/i) || [])[1] || "");
      return {
        id, name, rawType: type, typeLabel: gcTypeName(type), resourceGroup: String(c.resourceGroup || c.resource_group || imGroup(id)),
        subHint: [sub && sub !== "global" ? hShortSub(sub) : "", c.degree != null ? gcTx(`바로 연결 ${c.degree}개`, `${c.degree} connected`) : ""].filter(Boolean).join(" · "),
        icon: c.icon || gcIcon(type), degree: c.degree ?? null,
      };
    }
    /** One search field for the life of the page, because its suggestions are bound to the field. */
    function imSearch() {
      if (!im.search) {
        im.search = gcSearch({ id: "blastTargetSearch", label: "", placeholder: "", value: "", onInput: () => {} });
        const input = im.search.querySelector("input");
        const offered = () => (imScreen.state.data?.candidates || []).map(imSuggestion);
        window.fdaiMountResourceAutocomplete?.({
          input,
          emptyText: gcTx("일치하는 리소스가 없습니다.", "No resource matches."),
          fetchSync: (q) => {
            const text = String(q || "").trim();
            if (!text) return { items: offered(), notMeasured: false, needsRemote: false };
            const res = window.fdaiSearchAutocompleteSync?.(text, { limit: 16 });
            return res ? { heading: res.heading, items: res.notMeasured ? [] : (res.items || []).filter(imIsResource).map(imSuggestion), notMeasured: Boolean(res.notMeasured), needsRemote: Boolean(res.needsRemote) } : null;
          },
          fetchItems: async (q, opts) => {
            const text = String(q || "").trim();
            if (!text) return offered();
            const known = await window.fdaiFetchAutocompleteResources?.(text, { limit: 16, signal: opts?.signal });
            const items = (known?.items || []).filter(imIsResource).map(imSuggestion);
            if (items.length || known?.notMeasured) return { heading: known.heading || "", items, notMeasured: Boolean(known.notMeasured) };
            const words = window.fdaiNormalizeResourceSearchQuery?.(text) || text;
            const res = await govFetchAbortable("blast:target-search", `/api/v1/governance/ontology/instances?search=${encodeURIComponent(words)}&limit=16`);
            if (res?.aborted) throw Object.assign(new Error("Aborted"), { name: "AbortError" });
            const found = res?.data?.data;
            return (found?.resources || found?.items || []).filter(imIsResource).map(imSuggestion);
          },
          onSelect: (it) => { input.value = ""; imPick(it?.id); },
          onClear: () => {},
        });
      }
      const input = im.search.querySelector("input");
      input.placeholder = gcTx("변경할 리소스 검색", "Search for the resource to change");
      input.setAttribute("aria-label", gcTx("변경 영향 분석 대상 리소스 검색", "Search for the resource to change"));
      return im.search;
    }

    function imTargets(data) {
      const parts = window.FdaiParts;
      const list = data.candidates || [];
      const most = Math.max(1, ...list.map((c) => Number(c.degree || 0)));
      const shown = im.moreTargets ? list : list.slice(0, 6);
      const row = (c) => gcEl("li", null, gcEl("button", { type: "button", className: `gc-kind${c.id === data.target_id ? " is-current" : ""}`, "aria-pressed": String(c.id === data.target_id), "data-action-surface": "none", "data-no-float-open": "true", "data-gc-target": c.id, on: { click: () => imPick(c.id) } },
        parts.resource({ name: String(c.name || shortRefName(c.id)), type: gcTypeName(c.resource_type), icon: c.icon || gcIcon(c.resource_type) }),
        gcEl("span", null, gcTx(`바로 연결 ${gcNum(c.degree)}개`, `${gcNum(c.degree)} connected`)),
        gcEl("div", { className: "gc-bar", "aria-hidden": "true" }, gcEl("span", { className: "tone-sre", style: `flex:0 0 ${Math.max(2, (Number(c.degree || 0) / most) * 100)}%` }))));
      return gcCard(gcTx("연결이 많은 리소스", "Most connected resources"), {},
        list.length ? gcEl("ul", { className: "fp-list", id: "blastTargetListHost" }, shown.map(row)) : parts.state("empty", { title: gcTx("연결된 리소스가 없습니다", "No connected resource") }),
        list.length > shown.length ? gcEl("button", { type: "button", className: "fp-more", "data-action-surface": "none", "data-no-float-open": "true", on: { click: () => { im.moreTargets = true; imDraw(imScreen.state); document.querySelectorAll("#blastTargetListHost button")[6]?.focus(); } } }, gcTx(`${list.length - shown.length}개 더 보기`, `Show ${list.length - shown.length} more`)) : null);
    }

    function imDraw(st) {
      const host = imScreen.host();
      const parts = window.FdaiParts;
      const search = imSearch();
      const typing = search.contains(document.activeElement);
      const head = gcEl("div", { className: "fp-toolbar gc-impact-pick" }, search);
      const back = () => { if (typing) search.querySelector("input").focus(); };
      const wait = gcWaiting(imScreen, st, gcTx("변경 영향을 불러오지 못했습니다", "The change impact could not be read"));
      if (wait) { host.replaceChildren(head, wait); back(); return; }
      const data = st.data;
      if (!data.target_id) {
        host.replaceChildren(head, parts.state("empty", im.target
          ? { title: gcTx("찾는 리소스가 없습니다", "The resource was not found"), text: gcTx("삭제되었거나 아직 수집되지 않은 리소스입니다. 다른 리소스를 고르세요.", "It was deleted or has not been collected yet. Choose another one.") }
          : { title: gcTx("연결 정보가 아직 없습니다", "There is no connection data yet"), text: gcTx("Azure 리소스를 수집하면 여기에서 변경 영향을 볼 수 있습니다.", "Once Azure resources are collected, the impact of a change shows here.") }), data.candidates?.length ? imTargets(data) : "");
        back();
        return;
      }
      const total = Number(data.total_affected || 0);
      const risk = imRisk(data);
      const subs = (data.affected_subscription_breakdown || []).length;
      head.append(
        gcMore([
          { id: "blastCopyJsonBtn", label: gcTx("분석 결과 복사", "Copy the result"), surface: "copy", run: (btn) => govCopyJsonSafe(imSummary(data), gcTx("변경 영향 분석", "Change impact"), btn) },
          { id: "blastExportCsvBtn", label: gcTx("목록 CSV", "List as CSV"), surface: "download", run: async (btn) => { await imLoadWhole(); govExportRowsCsv(imCsv(), "governance-blast-radius.csv", btn); } },
          { id: "blastExportJsonlBtn", label: gcTx("목록 JSONL", "List as JSONL"), surface: "download", run: async (btn) => { await imLoadWhole(); govExportJsonlSafe(imRows().map((r) => ({ target_id: data.target_id, id: r.id, name: imName(r), hop: r.hop, link_type: r.link_type, resource_type: r.resource_type, parent_id: r.parent_id })), `governance-blast-radius-hop${im.hop}.jsonl`, btn); } },
          { id: "blastChecklistBtn", label: gcTx("체크리스트에 추가", "Add to checklist"), run: (btn) => govAddChecklistItem(gcTx(`변경 전 영향 확인: ${data.target} (리소스 ${gcNum(total)}개)`, `Check the impact before changing ${data.target} (${gcNum(total)} resources)`), { target: data.target_id, risk_class: data.risk_class, total_affected: total }, btn) },
        ]));
      const target = gcEl("section", { className: "fp-card gc-impact-target", "aria-label": gcTx("변경 대상", "Resource to change") },
        gcEl("div", { className: "fp-card-body" }, gcEl("ul", { className: "fp-list" }, gcEl("li", null, parts.row({
          badge: gcEl("img", { src: safeAssetPath(data.target_icon || gcIcon(data.target_type)), alt: "" }),
          title: String(data.target),
          sub: [gcTx("변경 대상", "Resource to change"), gcTypeName(data.target_type), imOtherGroup(data.target_id, data.target), data.target_location].filter(Boolean).join(" · "),
          end: risk ? gcT(risk.name) : "",
          onOpen: imOpenTarget,
        })))));
      const figures = parts.figures([
        { label: gcTx("영향을 받을 수 있는 리소스", "Resources it can affect"), value: total, unit: gcTx("개", ""), note: subs > 1 ? gcTx(`구독 ${subs}개에 걸침`, `Across ${subs} subscriptions`) : "", onOpen: imOpenTarget },
        ...Object.entries(IM_STEPS).map(([hop, def]) => ({ label: gcT(def.name), value: imCount(data, hop), unit: gcTx("개", ""), note: gcT(def.what), onOpen: (n) => imOpenStep(hop, n) })),
      ]);
      const hops = gcEl("div", { className: "fp-chips", id: "blastHops", role: "group", "aria-label": gcTx("영향 범위 깊이", "Depth of the impact") }, [["1", "1단계만", "Step 1"], ["2", "2단계까지", "Up to step 2"], ["3", "3단계까지", "Up to step 3"]].map(([hop, ko, en]) => gcEl("button", { type: "button", className: "fp-chip", "data-gc-hop": hop, "aria-pressed": String(im.hop === Number(hop)), "data-action-surface": "none", "data-no-float-open": "true", on: { click: () => imChoose({ hop: Number(hop), step: im.step !== "all" && Number(im.step) > Number(hop) ? "all" : im.step }) } }, gcTx(ko, en))));
      const graph = gcCard(gcTx("영향 경로", "Paths of the impact"), {}, gcEl("div", { className: "gc-tools" }, hops), gcEl("div", { id: "blastGraph", className: "gc-graph-host" }));
      const list = gcCard(gcTx("영향을 받는 리소스", "Affected resources"), { cls: "gc-impact-list" },
        gcEl("div", { className: "gc-tools" }, gcEl("div", { className: "fp-toolbar" },
          gcSearch({ id: "blastAffSearch", label: gcTx("영향 리소스 검색", "Search the affected resources"), placeholder: gcTx("이름, 종류, 리소스 그룹 검색", "Search name, kind or group"), value: im.q, onInput: (q) => imChoose({ q }) }),
          gcSelect({ id: "blastAffHopFilter", label: gcTx("영향 깊이 필터", "Filter by step"), value: im.step, options: [["all", gcTx("모든 단계", "All steps")], ...Object.entries(IM_STEPS).map(([hop, def]) => [hop, `${gcT(def.name)} · ${gcT(def.what)}`])], onChange: (step) => imChoose({ step, ...(Number(step) > im.hop ? { hop: 3 } : {}) }) }),
          gcEl("button", { type: "button", className: "fp-chip", id: "blastHighImpactChip", "aria-pressed": String(im.high), title: gcTx("바로 연결되었거나 다른 리소스가 의존하는 데이터베이스, 네트워크, 키 자격 증명 모음, 저장소, 클러스터", "Connected directly, or a database, network, key vault, storage or cluster that others depend on"), "data-action-surface": "none", "data-no-float-open": "true", on: { click: () => imChoose({ high: !im.high }) } }, gcTx("먼저 확인할 리소스만", "Only the ones to check first")),
          gcEl("span", { id: "blastColPickerHost", className: "gc-columns" }))),
        gcEl("div", { id: "blastList" }),
        gcEl("p", { className: "gc-note gc-list-note", id: "blastListNote" }));
      list.querySelector(".fp-card-head").append(gcEl("span", { className: "fp-count", id: "blastListCount", role: "status" }));
      const links = gcEl("div", { className: "fp-toolbar" }, [
        ...gcLinks({ panel: "ontology", label: gcTx("온톨로지 탐색", "Explore the ontology"), href: "/governance/ontology" }, { panel: "change-policies", label: gcTx("변경 정책", "Change policies"), href: "/governance/change-policies" }), ...imApprovals()].map((l) => parts.button(l)));
      host.replaceChildren(head, target, figures, gcEl("div", { className: "fp-split" }, graph, imTargets(data)), list, links);
      back();
      imDrawGraph();
      imDrawList();
      if (im.q || im.high || im.step !== "all") imLoadWhole();
    }
    // The graph is drawn at its real size, so that its text stays readable in every window.
    new ResizeObserver(() => {
      const host = document.getElementById("blastGraph");
      if (host?.clientWidth && Math.abs(host.clientWidth - (im.drawnWidth || 0)) > 24 && imScreen.state.data) imDrawGraph();
    }).observe(document.querySelector('.panel-view[data-panel-id="blast-radius"]'));
