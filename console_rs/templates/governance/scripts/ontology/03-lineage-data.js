// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ── Data lineage: what the server counted, and the words for it ──
         Six columns. A key names an entry from its group down to the single thing, joined with "|". */
      const STAGES = () => [T("수집", "Read"), T("리소스", "Resources"), T("규칙", "Rules"), T("판정", "Verdict"), T("조치와 승인", "Action and approval"), T("결과", "Result")];
      const SRC = { fdai: ["FDAI 규칙", "FDAI rules"], azure_policy: ["Azure Policy", "Azure Policy"], defender_for_cloud: ["Microsoft Defender", "Microsoft Defender"], incident: ["장애 감지", "Outage detection"] };
      const READER = { "fdai.delivery.azure_log_observer": ["Azure 로그", "Azure logs"], "fdai.delivery.azure_inventory_observer": ["리소스 목록", "Resource list"], "inventory.reconciliation": ["리소스 목록 대조", "Resource list check"], "fdai.delivery.azure.arg_resource_changes": ["Azure 변경 기록", "Azure changes"], "fdai.delivery.inventory_delta": ["리소스 변경분", "Resource delta"], "fdai.delivery.rule_evaluator": ["규칙 평가 결과", "Rule results"] };
      const VERDICT = { hil: ["담당자 확인 필요", "Needs a person"], abstain: ["외부 판정 그대로 기록", "Kept as reported"], none: ["판정 기록 없음", "No verdict recorded"] };
      const ACT = {
        done: ["조치 실행", "Action run"], running: ["조치 실행 중", "Action running"], failed: ["조치 실패", "Action failed"], undone: ["조치 되돌림", "Action undone"],
        asked: ["승인 요청", "Approval requested"], refused: ["승인 거절", "Approval refused"], late: ["승인 시간 초과", "Approval timed out"],
        plan: ["조치 제안", "Action proposed"], gone: ["조치 대체됨", "Action replaced"], none: ["조치 없음", "No action"],
      };
      const DONE = {
        open: ["아직 열려 있음", "Still open"], passed: ["다시 점검해 해결 확인", "Checked again: solved"], closed: ["해결됨, 확인 기록 없음", "Solved, no check recorded"],
        deleted: ["리소스가 삭제됨", "Resource deleted"], unreported: ["Azure가 더는 알리지 않음", "No longer reported by Azure"], moved: ["장애가 아닌 위반으로 옮김", "Moved from outage to violation"],
      };
      const AREAS = { compute: ["컴퓨팅, 컨테이너, AI", "Compute, containers and AI", "compute.vm"], network: ["네트워크", "Network", "network.vnet"], data: ["저장소, 데이터베이스, 비밀", "Storage, databases and secrets", "object-storage"], access: ["ID와 접근 권한", "Identity and access", "managed-identity"], watch: ["로그와 알림", "Logs and alerts", "log-workspace"], rest: ["구독, 리소스 그룹, 그 밖", "Subscriptions, groups and others", "resource-group"] };
      const ORDER = [null, Object.keys(AREAS), Object.keys(SRC), Object.keys(VERDICT), Object.keys(ACT), Object.keys(DONE)];
      // How far a violation came decides the colour of its line.
      const DEPTH = { none: 0, gone: 1, plan: 1, asked: 2, late: 2, refused: 2, failed: 3, undone: 3, running: 3, done: 3 };
      const word = (map, k, other) => (map[k] ? T(map[k][0], map[k][1]) : other(k));
      const readerName = (k) => word(READER, k, hActor);
      const originName = (k) => word(SRC, k, hActor);
      const actName = (k) => word(ACT, k, (x) => x);
      const verdictName = (k) => word(VERDICT, k, (x) => tr(govStateKo(x)));
      const GRADE = { critical: ["긴급", "Critical"], high: ["높음", "High"], medium: ["보통", "Medium"], low: ["낮음", "Low"] };
      const grade = (v) => word(GRADE, v, (x) => x);

      const REST = "*rest", LAST_LEVEL = [0, 2, 1, 0, 1, 0];
      const partsOf = (c, k) => { const p = k.split("|"); return c === 1 && p.length > 3 ? [p[0], p[1], p.slice(2).join("|")] : p; };
      const depthOf = (c, k) => partsOf(c, k).length - 1;
      const inside = (up, k) => k.startsWith(`${up}|`);

      // Names of resources, also of those that are gone, from every answer that carries one.
      const names = new Map();
      const thing = (id) => ox.net?.byId.get(id) || names.get(id) || { id, resource_type: "", display_name: shortRefName(id), object_type: "Resource" };
      const learnThing = (id, type, name) => { if (id && name && !names.has(id)) names.set(id, { id, object_type: "Resource", resource_type: type === "?" ? "" : type, type, display_name: name }); };
      const resName = (id) => nameOf(thing(id));

      function labelOf(c, k) {
        if (k === REST) return T("그 밖", "Others");
        const p = partsOf(c, k), l = p.length - 1, last = p[l];
        if (c === 0) return readerName(k);
        if (c === 1) return l === 0 ? word(AREAS, k, (x) => x) : l === 1 ? (last === "?" ? T("유형 기록 없음", "Type not recorded") : typeOf({ resource_type: last })) : resName(last);
        if (c === 2) return l ? ruleName(last) : originName(k);
        if (c === 3) return verdictName(k);
        if (c === 4) return l ? hAction(last) : actName(k);
        return word(DONE, k, (x) => x);
      }
      const iconAt = (c, k) => { if (c !== 1 || k === REST) return ""; const p = partsOf(1, k); return iconForResourceType(p[1] && p[1] !== "?" ? p[1] : AREAS[p[0]]?.[2] || "resource-group"); };

      // The picks as the server takes them: the deepest pick of a column wins.
      const FILTER = [["source"], ["area", "resource_type", "resource_id"], ["origin", "rule"], ["verdict"], ["action", "action_type"], ["result"]];
      function filter(picks = ox.picks) {
        const q = { scope: ox.scope === "all" ? "all" : "", subscription: subscriptionNow() };
        picks.forEach(({ c, k }) => partsOf(c, k).forEach((v, i) => { q[FILTER[c][i]] = v; }));
        return q;
      }
      const askItems = (q) => ask("lineage/items", q).then((d) => { d.items.forEach((i) => { learn(i.rule_id, i); learnThing(i.resource_id, i.resource_type, i.resource_name); }); return d; });
      const itemName = (i) => ruleName(i.rule_id);

      // The picture without picks when one violation is followed, so that its way is seen among all others.
      function loadFlow(following) {
        return ask("lineage/flow", { ...filter(following ? [] : ox.picks), most: ox.as === "nodes" ? 8 : 9 }).then((f) => {
          f.columns.forEach((col, c) => col.nodes.forEach((n) => {
            const p = partsOf(c, n.k);
            if (c === 1 && p.length === 3) learnThing(p[2], p[1], n.name);
            if (c === 2 && p.length === 2) learn(p[1], n);
          }));
          return f;
        });
      }

      // Columns with their entries and the lines between them. Both views draw this.
      function model(f) {
        const cols = f.columns.map((col, c) => {
          const m = new Map(col.nodes.map((n) => [n.k, { ...n, c, v: n.v || 0, in: 0, out: 0 }])), rank = !col.level && ORDER[c];
          const at = (n) => (n.k === REST ? 99 : rank.indexOf(n.k) < 0 ? 50 : rank.indexOf(n.k));
          m.list = rank ? [...m.values()].sort((a, b) => at(a) - at(b)) : [...m.values()];
          return m;
        });
        const keys = f.columns.map((col) => col.nodes.map((n) => n.k));
        // Which sources read a resource comes as bits, in the order of the sources.
        const readers = (bits) => { const b = BigInt(bits); return f.sources.map((s, i) => ((b >> BigInt(i)) & 1n ? (cols[0].has(s.id) ? s.id : cols[0].has(REST) ? REST : "") : "")).filter(Boolean); };
        const groups = f.groups.map(([bits, i, n]) => ({ bits, k: keys[1][i], n, by: [...new Set(readers(bits))] }));
        const paths = f.paths.map(([bits, at, n]) => ({ bits, k: [null, ...at.map((i, j) => keys[j + 1][i])], n, by: readers(bits) }));
        paths.forEach((p) => { p.reach = p.k[4] === REST ? "plan" : partsOf(4, p.k[4])[0]; });
        const links = new Map();
        const link = (c, a, b, reach, v) => { const id = `${c}~${a}~${b}~${reach}`, x = links.get(id) || { id, c, a, b, reach, v: 0 }; x.v += v; links.set(id, x); };
        groups.forEach((g) => g.by.forEach((s) => link(0, s, g.k, "read", g.n)));
        paths.forEach((p) => { for (let c = 1; c < 5; c += 1) link(c, p.k[c], p.k[c + 1], p.reach, p.n); });
        links.forEach((x) => { cols[x.c].get(x.a).out += x.v; cols[x.c + 1].get(x.b).in += x.v; });
        return { cols, groups, paths, links: [...links.values()], totals: f.totals };
      }

      const sizeText = (c, n) => {
        if (c === 1) return depthOf(1, n.k) === 2 ? (n.v ? T(`위반 ${N(n.v)}`, `${N(n.v)} violations`) : T("위반 없음", "No violation")) : T(`${N(n.n)}개`, N(n.n)) + (n.v ? T(` · 위반 ${N(n.v)}`, ` · ${N(n.v)} violations`) : "");
        const mark = c === 4 && n.k !== REST && depthOf(4, n.k) && !ox.picks.some((p) => p.c === 4) ? ` · ${actName(partsOf(4, n.k)[0])}` : "";
        return `${cnt(n.n)}${n.many ? T(` · ${N(n.many)}종류`, ` · ${N(n.many)} kinds`) : ""}${mark}`;
      };
      const isGroup = (n) => n.k === REST || (depthOf(n.c, n.k) < LAST_LEVEL[n.c] && !(n.c === 4 && n.k === "none"));
      const hintOf = (n) => (n.k === REST ? T("목록으로 보기", "Show them as a list") : isGroup(n) ? T("누르면 이 안으로 들어갑니다", "Select to look inside") : T("누르면 이것이 지나는 흐름만 봅니다", "Select to see only what passes here"));

      function drill(picks) {
        ox.picks = picks; ox.follow = ""; ox.stage = null; ox.side = null; ox.shut = false;
        address(true); tools(); drawFlow();
      }
      // The deepest thing has nothing below it but its own record, so that one opens.
      function enter(c, k, from) {
        if (k === REST) return openStage(c);
        if (ox.picks.some((p) => p.c === c && p.k === k)) {
          const p = partsOf(c, k);
          if (c === 1 && p.length === 3) return openResource(thing(p[2]), from);
          if (c === 2 && p.length === 2) return openRule(p[1], from);
          ox.shut = false; ox.stage = null; return drawFlow();
        }
        drill([...ox.picks.filter((p) => p.c !== c || inside(p.k, k)), { c, k }]);
      }
      function openStage(c) { ox.follow = ""; ox.stage = c; ox.shut = false; address(true); drawFlow(); }
      function followItem(id) { ox.follow = id; ox.stage = null; ox.side = null; address(true); tools(); drawFlow(); }
      function openFlow({ picks = [], follow = "", what = "" }) {
        Object.assign(ox, { tab: "flow", scope: "open", shut: false, stage: null, side: null, picks, follow, what });
        address(true); show();
      }
