// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ── Path above the picture, list beside it, search ── */
      function renderCrumbs() {
        const box = $("oxCrumbs"), steps = [], tail = [];
        if (ox.tab === "flow") {
          const st = STAGES();
          steps.push([T("전체 흐름", "Whole flow"), () => { ox.one = null; drill([]); }]);
          ox.picks.forEach((p, i) => steps.push([labelOf(p.c, p.k), () => drill(ox.picks.slice(0, i + 1)), st[p.c]]));
          if (ox.stage !== null) steps.push([T(`${st[ox.stage]} 단계 목록`, `${st[ox.stage]}: full list`), null]);
          if (ox.one) {
            steps.push([itemName(ox.one), null, resName(ox.one.resource_id)]);
            const list = ox.around?.items || [], i = list.findIndex((x) => x.id === ox.one.id);
            const go = (d, t, s) => { const b = btn("ox-step-btn", () => followItem(list[i + d].id), s); b.title = t; b.setAttribute("aria-label", t); b.disabled = !list[i + d]; return b; };
            if (i >= 0 && list.length > 1) tail.push(go(-1, T("이전 위반", "Previous"), "‹"), h("span", "ox-count", `${N(i + 1)} / ${N(ox.around.total)}`), go(1, T("다음 위반", "Next"), "›"));
          }
        } else if (ox.tab === "resource") {
          const { byId, parent } = ox.net || {}, chain = [];
          if (byId) { for (let id = ox.item, n = 0; id && id !== "*" && n < 6; id = parent.get(id), n += 1) if (byId.has(id)) chain.unshift(id); if (chain.length && byId.get(chain[0]).type !== "subscription") { const s = subOf(chain[0]); if (s && s !== chain[0]) chain.unshift(s); } }
          steps.push([T("전체 구독", "All subscriptions"), () => setRoot("*")], ...chain.map((id) => [nameOf(byId.get(id)), () => setRoot(id), typeOf(byId.get(id))]));
          const n = ox.open.size + ox.unfolded.size;
          if (n) tail.push(btn("ox-link", () => { ox.open.clear(); ox.unfolded.clear(); address(true); drawRelations(resourceSource, { hold: ox.item }); }, T(`펼친 것 ${n}개 접기`, `Fold ${n} opened`)));
        } else {
          steps.push([T("전체 개념", "All concepts"), () => { ox.conceptMap = true; address(true); show(); }]);
          if (!ox.conceptMap && ox.graph) steps.push([cname(ox.concept), null, tr(cluster(ox.concept).label)]);
          const n = ox.open.size + ox.unfolded.size;
          if (n && !ox.conceptMap) tail.push(btn("ox-link", () => { ox.open.clear(); ox.unfolded.clear(); address(true); drawRelations(conceptSource, { hold: ox.concept }); }, T(`펼친 것 ${n}개 접기`, `Fold ${n} opened`)));
        }
        const back = ox.trail.length ? btn("ox-back", () => (drawerFree() ? leaveDrawer(() => history.back()) : history.back()), h("i", "", "‹"), T("이전 그림", "Back")) : "";
        if (back) back.title = T("바로 앞의 그림으로 돌아가기", "Return to the picture before this one");
        box.replaceChildren(back, ...steps.flatMap(([text, go, kind], i) => {
          const end = i === steps.length - 1, body = [kind && kind !== steps[i - 1]?.[2] ? h("small", "", kind) : null, h("strong", "", text)];
          const n = end || !go ? h("span", "ox-crumb", ...body) : btn("ox-crumb", go, ...body); if (end) n.setAttribute("aria-current", "location"); n.title = text; return i ? [h("i", "ox-crumb-gap", "›"), n] : [n];
        }), ...(tail.length ? [h("span", "ox-crumb-tail", ...tail)] : []));
        ox.up = steps.length > 1 ? steps[steps.length - 2][1] : null;
      }

      /* The list beside the picture holds what the chosen part of it holds. It comes in pages. */
      function sideFrame(title, sub, kids, close, tabs) {
        const x = btn("ox-side-x", close, "×"); x.setAttribute("aria-label", T("목록 닫기", "Close the list")); x.title = T("목록 닫기", "Close the list");
        const box = $("oxSide"), was = box.dataset.for === title ? box.querySelector(".ox-side-body")?.scrollTop || 0 : 0;
        box.replaceChildren(h("header", "", h("div", "", h("strong", "", title), h("span", "", sub)), x), tabs || "", h("div", "ox-side-body", ...kids)); box.dataset.for = title;
        const opens = box.hidden; box.hidden = false; box.setAttribute("aria-label", title); box.querySelector(".ox-side-body").scrollTop = was;
        if (opens) play(box, [{ opacity: 0, translate: "14px 0" }, { opacity: 1, translate: "0 0" }], 240);
      }
      const pages = new Map();
      /** The rows read so far and a button for the next ones. `read(page)` answers { items, total, next }. */
      function paged(key, read, make) {
        if (pages.size > 60) pages.clear();
        const p = pages.get(key) || { items: [], total: null, busy: false, failed: null }; pages.set(key, p);
        const step = async () => {
          if (p.busy) return;
          p.busy = true; p.failed = null;
          try { const d = await read(p); p.items.push(...d.items); p.total = d.total ?? null; p.next = d.next; p.end = d.next === undefined ? p.items.length >= d.total : !d.next; } catch (err) { p.failed = err; }
          p.busy = false; renderSide();
        };
        if (!p.items.length && !p.end && !p.failed) step();
        if (p.failed) return [P().failure(p.failed, step)];
        if (!p.items.length) return p.end ? [P().state("empty", { title: T("맞는 항목이 없습니다", "Nothing matches") })] : [P().loading(5)];
        const more = btn("ox-more", (b) => { b.disabled = true; step(); }, p.total ? T(`전체 ${N(p.total)}건 중 ${N(p.items.length)}건, 더 보기`, `${N(p.items.length)} of ${N(p.total)}, show more`) : T("더 보기", "Show more"));
        return [...p.items.map(make), ...(p.end ? [] : [more])];
      }
      const entries = (q) => (p) => ask("lineage/entries", { ...q, offset: p.items.length || "", limit: 100 }).then((d) => {
        d.entries.forEach((n) => { const c = Number(q.stage), x = partsOf(c, n.k); if (c === 1 && x.length === 3) learnThing(x[2], x[1], n.name); if (c === 2 && x.length === 2) learn(x[1], n); });
        return { items: d.entries, total: d.total };
      });
      const violations = (q) => (p) => askItems({ ...q, offset: p.items.length || "", limit: 100 });

      function renderSide() {
        const box = $("oxSide"), key = (name) => `${name}~${JSON.stringify(filter())}`;
        const close = (after) => () => { after(); address(false); drawFlow(); };
        if (ox.side) {
          const s = ox.side;
          return sideFrame(s.title, s.sub || "", s.rows(), () => { ox.side = null; renderSide(); if (ox.tab === "flow") drawFlow(); else fit(held); });
        }
        if (ox.tab !== "flow" || ox.follow || ox.shut || !ox.flow || (ox.stage === null && !ox.picks.length)) { box.hidden = true; box.dataset.for = ""; return; }
        if (ox.stage !== null) {
          const c = ox.stage;
          const tree = (up, deep) => paged(key(`tree~${c}~${up}`), entries({ ...filter(), stage: c, level: deep, under: up }), (n) => n).flatMap((n) => {
            if (n instanceof Node) return [n];
            const id = `${c}~${n.k}`, open = ox.tree.has(id), r = h("div", "ox-branch"), name = labelOf(c, n.k); r.style.setProperty("--deep", deep);
            const twist = n.more ? btn("ox-twist", () => { if (open) ox.tree.delete(id); else ox.tree.add(id); renderSide(); }, open ? "−" : "+") : h("i", "ox-twist");
            if (n.more) { twist.setAttribute("aria-expanded", String(open)); twist.setAttribute("aria-label", T(`${name} ${open ? "접기" : "펼치기"}`, `${open ? "Fold" : "Unfold"} ${name}`)); }
            const go = btn("ox-branch-go", () => enter(c, n.k, go), h("strong", "", name), h("span", "", c === 1 && deep === 2 ? (n.v ? T(`위반 ${N(n.v)}`, `${N(n.v)} violated`) : "") : N(n.n)));
            r.append(twist, go); return open ? [r, ...tree(n.k, deep + 1)] : [r];
          });
          return sideFrame(STAGES()[c], T("이름을 누르면 그 흐름만 보고, +를 누르면 안쪽을 펼칩니다.", "Select a name to see only its flow, or + to unfold it."), tree("", 0), close(() => { ox.stage = null; ox.shut = true; }));
        }
        const { violations: bad, resources } = ox.flow.totals, last = ox.picks[ox.picks.length - 1], lone = ox.picks.length === 1 && last.c === 0 ? last.k : "";
        const what = lone && ((!bad && !resources) || ox.what === "reads") ? "reads" : ox.what === "things" || !bad ? "things" : "items";
        const tabs = seg([["items", T(`위반과 알림 ${N(bad)}`, `Violations ${N(bad)}`)], ["things", T(`리소스 ${N(resources)}`, `Resources ${N(resources)}`)], ...(lone ? [["reads", T("읽은 기록", "Reads")]] : [])], what, (k) => { ox.what = k; renderSide(); }, T("목록", "List"));
        const itemRow = (i) => row(iconForResourceType(i.resource_type, i.resource_id), itemName(i), `${resName(i.resource_id)} · ${actName(i.action)}`, grade(i.severity), i.id === ox.follow, () => followItem(i.id));
        const under = (i) => row(iconForResourceType(i.resource_type, i.resource_id), resName(i.resource_id), `${P().where.groupOf(i.resource_id) || typeOf(i)} · ${actName(i.action)}`, grade(i.severity), false, () => followItem(i.id));
        let kids;
        if (what === "reads") {
          kids = paged(`reads~${lone}`, (p) => ask("lineage/reads", { source: lone, before: p.next, limit: 100 }).then((d) => ({ items: d.items, next: d.next_before || null })), (x) => { const r = row(iconForResourceType(x.type), resName(x.resource_id), hTimestamp(x.read_at), "", false, () => openRead(x, r)); return r; });
        } else if (what === "things") {
          kids = paged(key("things"), entries({ ...filter(), stage: 1, level: 2 }), (n) => { const [, type, id] = partsOf(1, n.k), r = row(iconForResourceType(type, id), resName(id), [typeOf({ id, resource_type: type }), P().where.groupOf(id)].filter(Boolean).join(" · "), n.v ? T(`위반 ${N(n.v)}`, `${N(n.v)} violated`) : "", false, () => openResource(thing(id), r)); return r; });
        } else {
          // The same rule many times over is one line that unfolds.
          const rules = bad > 12 ? pages.get(key("rules")) : null, bunched = bad > 12 && (!rules || rules.total === null || (rules.total > 1 && rules.total < bad));
          kids = bunched ? paged(key("rules"), entries({ ...filter(), stage: 2, level: 1 }), (n) => n).flatMap((n) => {
            if (n instanceof Node) return [n];
            const open = ox.tree.has(`r~${n.k}`), [origin, rule] = partsOf(2, n.k), b = btn("ox-bunch", () => { if (open) ox.tree.delete(`r~${n.k}`); else ox.tree.add(`r~${n.k}`); renderSide(); }, h("i", "", open ? "−" : "+"), h("strong", "", ruleName(rule)), h("span", "", cnt(n.n)));
            b.setAttribute("aria-expanded", String(open)); return [b, ...(open ? paged(key(`rule~${n.k}`), violations({ ...filter(), origin, rule }), under) : [])];
          }) : paged(key("items"), violations(filter()), rules?.total === 1 ? under : itemRow);
        }
        const sub = what === "items" ? T("하나를 고르면 그 경로를 단계별 기록으로 봅니다.", "Select one to follow it record by record.") : what === "reads" ? T("최근 순서입니다. 하나를 고르면 원본 기록을 엽니다.", "Latest first. Select one to open the original record.") : T("하나를 고르면 상세 정보를 엽니다.", "Select one to open its details.");
        sideFrame(labelOf(last.c, last.k), sub, kids, close(() => { ox.shut = true; }), tabs);
      }
      // A long list has a field that narrows it down.
      function searched(rows) {
        const box = h("input", "ox-narrow"), none = h("p", "ox-note", T("맞는 항목이 없습니다", "Nothing matches")); none.hidden = true;
        box.type = "search"; box.placeholder = T("이 목록에서 찾기", "Find in this list"); box.setAttribute("aria-label", box.placeholder);
        box.addEventListener("input", () => { const words = box.value.toLowerCase().split(/\s+/).filter(Boolean); let left = 0; rows.forEach((r) => { const t = r.textContent.toLowerCase(); r.hidden = !words.every((w) => t.includes(w)); if (!r.hidden) left += 1; }); none.hidden = left > 0; });
        return [box, none, ...rows];
      }
      function sideList(title, sub, list, make) {
        ox.side = { title, sub, rows: () => (list.length > 12 ? searched(list.map(make)) : list.length ? list.map(make) : [P().state("empty", { title: T("맞는 항목이 없습니다", "Nothing matches") })]) };
        renderSide(); if (ox.tab !== "flow") fit(held);
      }

      /* ── Finder: one search field for the tab in view ── */
      function closeFinder() { $("oxFind").hidden = true; }
      const row = (icon, name, sub, end, on, act) => { const b = btn("ox-item", () => { closeFinder(); act(); }, icon ? pic(icon) : h("i", "ox-rule-mark", "!"), h("span", "", h("strong", "", name), h("small", "", sub)), h("span", "", end || "")); b.title = name; if (on) b.setAttribute("aria-current", "true"); return b; };
      function fillFinder() {
        const box = $("oxFindList"), q = $("oxSearch").value.trim().toLowerCase(), words = q.split(/\s+/).filter(Boolean), hit = (...t) => { const s = t.join(" ").toLowerCase(); return words.every((w) => s.includes(w)); };
        const head = (a, b) => h("div", "ox-side-head", h("span", "", a), h("span", "", b || ""));
        const none = (t, x) => P().state("empty", { title: t, text: x });
        if (ox.tab === "resource") {
          if (!ox.net) return box.replaceChildren(P().loading(5));
          if (q && !ox.rights) loadRights().then(() => { if (!$("oxFind").hidden) fillFinder(); }, () => {});
          const real = (n) => linksOf(n.id).length;
          const list = [...ox.net.byId.values()].filter((n) => !isRight(n) && inSub(n)), make = (n) => { const g = P().where.groupOf(n.id); return row(iconOf(n), nameOf(n), [typeOf(n), g === nameOf(n) ? "" : g].filter(Boolean).join(" · "), isBox(n) ? T(`리소스 ${N(ox.net.things(n.id).length)}`, `${N(ox.net.things(n.id).length)} inside`) : real(n) ? T(`연결 ${real(n)}`, `${real(n)} links`) : "", n.id === ox.item, () => setRoot(n.id)); };
          if (q || ox.every) {
            const rows = list.filter((n) => hit(nameOf(n), typeOf(n), hResourceType(n.type), n.type, n.id));
            // An ID that is no resource, or the name of a person or an app: who it is and what they may do.
            const seen = new Set(), found = q ? (R().byId(q).length ? R().byId(q) : (ox.rights?.all || []).filter((r) => !r.holder && !seen.has(r.principal_id) && hit(R().whoOf(r), r.sign_in) && seen.add(r.principal_id))) : [];
            const rights = found.length ? [head(T("접근 권한", "Access rights"), cnt(found.length)), ...found.slice(0, 50).map((r) => { if (R().byId(q).length) return rightRow(r); const b = row(R().iconOf(r), R().whoOf(r), R().kindOf(r), cnt(R().heldBy(r).length), false, () => R().openWho(r, b)); return b; })] : [];
            if (rights.length && !rows.length) { box.replaceChildren(...rights); return; }
            box.replaceChildren(head(q ? T("검색 결과", "Results") : T("전체 리소스", "All resources"), cnt(rows.length)), ...(rows.length ? [...rows.slice(0, 500).map(make), rows.length > 500 ? h("p", "ox-note", T("앞의 500개입니다. 검색해서 좁히세요.", "The first 500. Search to narrow them down.")) : "", ...rights] : [none(T("맞는 리소스가 없습니다", "No resource matches"), T("이름의 일부나 '스토리지' 같은 유형으로 찾아보세요.", "Try part of the name, or a type such as storage."))])); return; }
          const things = list.filter((n) => !isBox(n)).sort((a, b) => real(b) - real(a)).slice(0, 8), groups = list.filter(isBox).sort((a, b) => ox.net.things(b.id).length - ox.net.things(a.id).length);
          box.replaceChildren(head(T("연결이 많은 리소스", "Most linked resources")), ...things.map(make), head(T("구독과 리소스 그룹", "Subscriptions and groups")), ...groups.slice(0, 8).map(make), btn("ox-more ox-every", () => { ox.every = true; fillFinder(); }, T(`전체 리소스 ${N(list.length)}개 보기`, `Show all ${N(list.length)} resources`)));
        } else if (ox.tab === "concept") {
          if (!ox.graph || !ox.states) return box.replaceChildren(P().loading(5));
          const groups = new Map(); ox.graph.nodes.filter((n) => hit(n.id, cname(n.id), humanizeSchemaTypeKo(n.id), ...formerNames(n.id))).forEach((n) => { const c = tr(cluster(n.id).label); groups.set(c, [...(groups.get(c) || []), n]); });
          box.replaceChildren(...(groups.size ? [...groups].flatMap(([c, l]) => [head(c, N(l.length)), ...l.sort((a, b) => amount(b.id) - amount(a.id)).map((n) => row(iconForSchemaType(n.id), cname(n.id), T(`다른 개념과 연결 ${clinks(n.id).length}`, `${clinks(n.id).length} links to concepts`), amount(n.id) ? cnt(amount(n.id)) : T("기록 없음", "No records"), n.id === ox.concept, () => { ox.conceptMap = false; setRoot(n.id); }))]) : [none(T("맞는 개념이 없습니다", "No concept matches"))]));
        } else {
          // The server searches in rules, messages and resources.
          const run = (ox.findRun = (ox.findRun || 0) + 1);
          if (!box.childElementCount) box.replaceChildren(P().loading(5));
          askItems({ ...filter(), q, limit: 100 }).then((d) => {
            if (run !== ox.findRun || ox.tab !== "flow") return;
            const rows = d.items.map((i) => row(iconForResourceType(i.resource_type, i.resource_id), itemName(i), `${resName(i.resource_id)} · ${actName(i.action)}`, grade(i.severity), i.id === ox.follow, () => followItem(i.id)));
            box.replaceChildren(head(ox.picks.length ? ox.picks.map((p) => labelOf(p.c, p.k)).join(" › ") : T("따라갈 위반과 알림", "Violations and alerts to follow"), cnt(d.total)), ...(rows.length ? rows : [none(T("맞는 위반이나 알림이 없습니다", "Nothing matches"))]), d.total > rows.length ? h("p", "ox-note", T("앞의 100건입니다. 검색해서 좁히세요.", "The first 100. Search to narrow them down.")) : "");
          }, (err) => { if (run === ox.findRun) box.replaceChildren(P().failure(err, fillFinder)); });
        }
      }

