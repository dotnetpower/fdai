// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* @include: shared/action-names.js */
      function split(d) {
        const byId = new Map(d.nodes.map((n) => [n.id, n]));
        const links = [], notes = [];
        const seen = new Set();
        d.edges.forEach((e) => {
          const dir = e.source === d.root.id ? "out" : e.target === d.root.id ? "in" : "";
          const node = dir && byId.get(dir === "out" ? e.target : e.source);
          const key = `${dir}|${e.link_type}|${node?.id}`;
          if (!node || isRight(node) || seen.has(key)) return; // the rights have a section of their own
          seen.add(key);
          (isRes(node) ? links : notes).push({ kind: e.link_type, dir, node });
        });
        return { links, notes };
      }

      const kvOf = (d) => (d.key_properties || []).map((k) => [T(k.key_ko, k.key_en || k.key_ko), k.value]);

      function openResource(n, trigger) {
        if (isRight(n)) return openRight(n.id, trigger);
        const identity = n.resource_type === "managed-identity";
        const build = ([d, bad3, reads, rights, past]) => {
          const { links, notes } = split(d), gov = d.governance_context || {}, rec = d.recorded_state || {}, r = { ...d.root, ...(d.nodes.find((x) => x.id === d.root.id) || {}) };
          const state = govStateKo(rec.operational?.value || r.operational_state);
          const seen = ago(rec.freshness_seconds);
          // The same open violations as on the card and in the lineage. An outage is no violated rule.
          const hits = bad3.items.filter((i) => i.origin !== "incident"), bad = bad3.total > bad3.items.length ? bad3.total : hits.length, linked = new Set(links.map((l) => l.node.id)).size;
          const changes = notes.filter((l) => l.node.object_type === "Change").length;
          return {
            checked: { label: T("마지막 확인", "Last read"), at: rec.observed_at || "" },
            badge: bad ? { text: broken(bad), tone: "sre" } : rec.stale ? { text: T("수집 지연", "Collection delayed"), tone: "neutral" } : undefined,
            summary: [T(`리소스 ${N(linked)}개와 연결되어 있습니다.`, `Linked to ${N(linked)} ${linked === 1 ? "resource" : "resources"}.`), bad ? T(`위반한 규칙이 ${N(bad)}건 있습니다.`, `${broken(bad)}.`) : gov.evaluated ? T("위반한 규칙은 없습니다.", "No rule is violated.") : T("아직 규칙으로 점검하지 않았습니다.", "No rule has checked it yet."), rec.stale && seen ? T(`상태는 ${seen}에 읽은 값이라 지금과 다를 수 있습니다.`, `The state was read ${seen} and may have changed.`) : ""].filter(Boolean).join(" "),
            facts: [
              [T("실행 상태", "State"), state && rec.stale ? T(`${state} (마지막으로 읽은 값)`, `${state} (last read)`) : state || null, T("Azure가 알려 주지 않는 유형입니다", "Azure does not report it for this type")],
              [T("배포 상태", "Provisioning"), govStateKo(rec.provisioning?.value) || null, T("읽은 값이 없습니다", "No value was read")],
              [T("마지막 확인", "Last read"), rec.observed_at ? window.fdaiV1Humanize.timestamp(rec.observed_at) : null, T("읽은 시각이 없습니다", "No time was recorded")],
              [T("위치", "Region"), r.location ? P().region(r.location) : null, T("위치가 없는 유형입니다", "This type has no region")],
              [T("연결된 리소스", "Linked resources"), T(`${N(linked)}개`, N(linked))],
              [T("변경 기록", "Changes"), cnt(changes)],
              ...kvOf(d),
              [T("수집한 곳", "Read by"), hActor(rec.source_identity) || null, ""],
            ].filter((f) => f[1] || f[2]),
            next: { text: bad ? T("위반한 규칙부터 확인하세요.", "Check the violated rules first.") : T("바꾸기 전에 영향받는 리소스를 확인하세요.", "Before a change, check what it affects."), links: [
              ...(bad && hits[0]?.rule_id ? [{ label: T("고치는 방법 보기", "See how to fix it"), href: window.fdaiRuleFixHref(hits[0].rule_id) }] : []),
              ...(n.id !== ox.item || ox.tab !== "resource" ? [{ label: T("이 리소스를 중심으로 보기", "Put it in the middle"), onClick: () => leaveDrawer(() => { ox.tab = "resource"; setRoot(n.id); }) }] : []),
              { label: T("변경 영향 보기", "Change impact"), href: `/governance/blast-radius?item=${enc(n.id)}` },
              { label: T("시스템 구성도에서 보기", "Show in the system map"), href: `/governance/architecture?item=${enc(n.id)}` } ] },
            sections: [
              ...(gov.evaluated ? [{ title: T("규칙 점검", "Rule results"), facts: [[T("위반", "Violated"), cnt(bad)], [T("준수", "Met"), cnt(gov.compliant_count)], [T("판단 보류", "Undecided"), cnt(gov.abstained_count)]], list: [] }] : []),
              ...(bad3.items.length ? [{ title: T("위반이 나온 과정", "How the violations came about"), count: cnt(bad3.total), list: bad3.items.map((i) => ({ name: itemName(i), sub: `${grade(i.severity)} · ${actName(i.action)}`, onOpen: () => leaveDrawer(() => openFlow({ follow: i.id })) })) }] : []),
              ...rights,
              ...settingHistory(past, n, trigger),
              ...(notes.length ? [{ title: T("변경 기록과 알림", "Changes and notices"), count: cnt(notes.length), list: notes.map((l) => l.node).sort((a, b) => String(b.updated_at).localeCompare(String(a.updated_at))).map((x) => ({ name: recordName(x), sub: hTimestamp(x.updated_at), onOpen: (t) => openRecord(x, t instanceof Element ? t : trigger) })) }] : []),
              ...(d.applicable_actions?.length ? [{ title: T("할 수 있는 조치", "Possible actions"), text: T("여기서 실행되지는 않습니다. 안전장치 확인과 담당자 승인이 필요합니다.", "Nothing runs from here. Safeguards and an approval are needed."), list: d.applicable_actions.map((a) => ({ name: ACTION_NAMES[a.action_type] ? T(...ACTION_NAMES[a.action_type]) : hAction(a.action_type), sub: T(...window.fdaiChangeAbility(true, a.proof)) })) }] : []),
              ...(reads.items.length ? [{ title: T("읽은 기록", "Reads"), count: latestOf(reads), list: reads.items.map((x) => ({ name: hTimestamp(x.read_at), sub: readerName(x.source), onOpen: (t) => openRead(x, again(t, trigger)) })) }] : []),
              { title: T("내보내기", "Export"), node: h("div", "ox-acts", P().button({ label: T("연결 목록 CSV", "Links as CSV"), onClick: () => save("links.csv", csv(links)) }), P().button({ label: T("연결 목록 JSONL", "Links as JSONL"), onClick: () => save("links.jsonl", links.map((l) => JSON.stringify({ direction: l.dir, relation: l.kind, id: l.node.id, name: nameOf(l.node), type: l.node.resource_type })).join("\n")) }), P().button({ label: T("리소스 ID 복사", "Copy the resource ID"), onClick: () => window.fdaiCopyText(n.id, T("리소스 ID", "Resource ID")) })) },
            ],
          };
        };
        const base = { id: n.id, title: nameOf(n), meta: typeOf(n), targets: [{ name: nameOf(n), type: n.resource_type, icon: safeAssetPath(iconOf(n)), sub: typeOf(n), ref: n.id }], refs: [[T("리소스 ID", "Resource ID"), n.id]], context: { entity_kind: "azure_resource" } };
        const read = () => Promise.all([
          get(`${API}/instances/explore?depth=1&limit=200&activity_limit=1&root=${enc(n.id)}`),
          askItems({ resource_id: n.id, limit: 100 }), ask("lineage/reads", { resource_id: n.id, limit: 30 }),
          R().sections(n.id, { identity }), ask("lineage/settings", { resource_id: n.id, limit: 30 }).catch(() => null),
        ]);
        const mark = ([d, bad]) => JSON.stringify([{ ...d.recorded_state, observed_at: "", freshness_seconds: 0 }, d.nodes, d.edges || d.links, bad.total]);
        let shown = "";
        openPanel({ ...base, checked: { label: T("마지막 확인", "Last read"), at: "" }, summary: T("연결과 상태를 불러오고 있습니다.", "Loading its links and state."), load: () => read().then((got) => { shown = mark(got); return build(got); }), again: () => read().then((got) => { if (mark(got) === shown) return null; shown = mark(got); return build(got); }), pending: [T("내용", "Content"), ...R().pending(identity)] }, trigger);
      }

      /* The settings before and after each change, as the collector read them. */
      const settingName = (path) => path.replace(/^properties\./, "").replaceAll("].properties.", "] ").replaceAll("].", "] ");
      const settingText = (v) => (v === null || v === undefined ? T("없음", "not set") : typeof v === "object" ? JSON.stringify(v) : String(v));
      const settingRow = (v) => ({ name: settingName(v.path), sub: v.part ? (v.part === "added" ? T("추가됨", "Added") : T("삭제됨", "Removed")) : T(`이전 ${settingText(v.from)} · 이후 ${settingText(v.to)}`, `Before ${settingText(v.from)} · after ${settingText(v.to)}`) });
      function settingHistory(past, n, trigger) {
        const title = T("설정 변경 이력", "History of settings");
        if (!past) return [{ title, text: T("이력을 불러오지 못했습니다. 새로고침해 보세요.", "The history could not be read. Try a refresh."), list: [] }];
        if (!past.items.length) return past.kept_since ? [{ title, text: T(`${hTimestamp(past.kept_since)}부터 바뀐 설정이 없습니다.`, `No setting changed since ${hTimestamp(past.kept_since)}.`), list: [] }] : [];
        return [{ title, count: latestOf(past), list: past.items.map((c) => ({
          name: c.count > 1 ? T(`${settingName(c.values[0].path)} 외 ${N(c.count - 1)}개`, `${settingName(c.values[0].path)} and ${N(c.count - 1)} more`) : settingName(c.values[0].path),
          sub: `${hTimestamp(c.seen_at)} · ${settingRow(c.values[0]).sub}`,
          onOpen: (t) => openPanel({
            id: `setting:${c.number}`, title: T(`설정 ${N(c.count)}개 변경`, `${N(c.count)} ${c.count === 1 ? "setting" : "settings"} changed`), meta: title,
            summary: T(`${hTimestamp(c.seen_at)}에 읽은 값이 그 전과 다릅니다.`, `The values read on ${hTimestamp(c.seen_at)} differ from the ones before.`),
            targets: [{ name: nameOf(n), type: n.resource_type, icon: safeAssetPath(iconOf(n)), sub: typeOf(n), ref: n.id }],
            facts: [[T("읽은 때", "Read at"), hTimestamp(c.seen_at)], [T("바뀐 설정", "Changed settings"), N(c.count)]], next: null, refs: [[T("기록 번호", "Record number"), String(c.number)]],
            sections: [{ title: T("이전 값과 이후 값", "Before and after"), count: c.values.length < c.count ? `${N(c.values.length)} / ${N(c.count)}` : N(c.count), list: c.values.map(settingRow) }],
          }, again(t, trigger)),
        })) }];
      }

      // The details of a right, with the violations of rules about it.
      function openRight(id, trigger) {
        return R().openById(id, trigger, {
          pending: [T("위반한 규칙", "Violated rules")],
          load: () => askItems({ resource_id: id, limit: 100 }).then((bad) => ({ sections: bad.items.length ? [{ title: T("위반한 규칙", "Violated rules"), count: cnt(bad.total), list: bad.items.map((i) => ({ name: itemName(i), sub: `${grade(i.severity)} · ${actName(i.action)}`, onOpen: () => leaveDrawer(() => openFlow({ follow: i.id })) })) }] : [] })),
        });
      }

      const csv = (links) => `\ufeff${[["direction", "relation", "name", "type", "id"], ...links.map((l) => [l.dir, l.kind, nameOf(l.node), l.node.resource_type, l.node.id])].map((r) => r.map((v) => `"${String(v ?? "").replace(/^([=+@-])/, "'$1").replace(/"/g, '""')}"`).join(",")).join("\r\n")}`;
      function save(name, text) { const a = h("a"); a.href = URL.createObjectURL(new Blob([text], { type: "text/plain" })); a.download = name; a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 2000); }

      function openRecord(n, trigger) {
        openPanel({
          id: n.id, title: recordName(n), meta: typeOf(n),
          summary: n.object_type === "Change" ? T(`${hTimestamp(n.updated_at)}에 읽은 변경입니다.`, `A change read on ${hTimestamp(n.updated_at)}.`) : humanizeSchemaTypeKo(n.object_type),
          facts: [[T("시각", "Time"), hTimestamp(n.updated_at)], [T("종류", "Kind"), typeOf(n)], [T("상태", "State"), govStateKo(n.status) || null, T("기록 없음", "Not recorded")]],
          next: null, refs: [[T("기록 ID", "Record ID"), n.id]],
          pending: [T("관련 리소스", "Related resources")],
          load: () => Promise.all([get(`${API}/instances/explore?depth=1&limit=50&root=${enc(n.id)}`), ask("original", { id: n.id }).then((r) => r.original, () => null)]).then(([d, orig]) => { const l = split(d).links; return { targets: l.slice(0, 5).map((x) => ({ name: nameOf(x.node), type: x.node.resource_type, icon: safeAssetPath(iconOf(x.node)), sub: typeOf(x.node), ref: x.node.id })), facts: [[T("시각", "Time"), hTimestamp(n.updated_at)], [T("종류", "Kind"), typeOf(n)], [T("상태", "State"), govStateKo(n.status) || null, T("기록 없음", "Not recorded")], ...kvOf(d)], ...(orig ? { sections: [rawPart(orig)] } : {}) }; }),
        }, trigger);
      }

      /* ── Original records, as they are kept ── */
      const KIND = { "control_loop.t0_evaluate": ["규칙으로 판정", "Judged by the rule"], "control_loop.compliant": ["다시 점검, 규칙 준수", "Checked again, rule met"], "agent.action_run.planned": ["조치 제안", "Action proposed"], "agent.action_run.awaiting_approval": ["승인 대기", "Waiting for approval"], "agent.action_run.superseded": ["다른 조치로 대체", "Replaced by another action"], "agent.action_run.expired": ["조치 만료", "Action expired"], "agent.action_run.recorded": ["조치 기록", "Action recorded"], "agent.rollback": ["되돌리기 준비", "Way back prepared"], "agent.prospective-lineage": ["예상 영향 기록", "Expected effect noted"], "agent.context-index": ["참고 자료 연결", "Context linked"], "agent.handoff-escalation": ["담당자에게 넘김", "Handed to a person"], "agent.issue": ["문제 등록", "Issue opened"], "hil.requested": ["승인 요청", "Approval requested"], "hil.timeout": ["승인 시간 초과", "Approval timed out"], "incident.open": ["장애 등록", "Outage opened"], "incident.transition": ["장애 상태 변경", "Outage state changed"] };
      const kindName = (k) => (KIND[k] ? T(...KIND[k]) : k);
      const rawNode = (o) => { const t = JSON.stringify(o, null, 2); return h("div", "ox-rawbox", h("pre", "ox-raw", t)); };
      const rawPart = (o, title = T("원본", "Original")) => ({ title, text: T("저장된 그대로입니다.", "Exactly as it is stored."), node: rawNode(o) });
      const again = (t, was) => (t instanceof Element ? t : was);

      function openAudit(x, log, i, trigger) {
        openPanel({
          id: `audit:${x.number}`, title: kindName(x.kind), meta: T("운영 이력 기록", "Operation history record"), summary: `${itemName(i)} · ${resName(i.resource_id)}`,
          facts: [[T("기록한 때", "Recorded at"), hTimestamp(x.at)], [T("기록한 곳", "Recorded by"), hActor(x.actor)], [T("기록 종류", "Kind"), x.kind]], next: null, refs: [[T("기록 번호", "Record number"), String(x.number)]],
          sections: [rawPart(x.entry), { title: T("이 건의 모든 기록", "Every record of this case"), count: cnt(log.length), list: log.map((y) => ({ name: kindName(y.kind), sub: `${hTimestamp(y.at)}${y.number === x.number ? T(" · 지금 보는 기록", " · shown now") : ""}`, onOpen: (t) => openAudit(y, log, i, again(t, trigger)) })) }],
        }, trigger);
      }
      const latestOf = (d) => (d.total > d.items.length ? T(`최근 ${N(d.items.length)}건 / 전체 ${N(d.total)}건`, `latest ${N(d.items.length)} of ${N(d.total)}`) : cnt(d.total));
      function openRead(r, trigger) {
        const name = resName(r.resource_id), title = T("이 리소스를 읽은 기록", "Reads of this resource");
        openPanel({
          id: `read:${r.number}`, title: readerName(r.source), meta: T("수집 기록", "Read record"), summary: T(`리소스 ${name} 읽기`, `A read of ${name}`),
          facts: [[T("읽은 때", "Read at"), hTimestamp(r.read_at)], [T("저장한 때", "Stored at"), hTimestamp(r.original?.recorded_at) || null, T("기록 없음", "Not recorded")], [T("읽은 곳", "Read by"), readerName(r.source)], [T("리소스", "Resource"), name]],
          next: null, refs: [[T("기록 번호", "Record number"), String(r.number)]], sections: [rawPart(r.original)], pending: [title],
          load: () => ask("lineage/reads", { resource_id: r.resource_id, limit: 100 }).then((d) => ({ sections: [{ title, count: latestOf(d), list: d.items.map((x) => ({ name: hTimestamp(x.read_at), sub: `${readerName(x.source)}${x.number === r.number ? T(" · 지금 보는 기록", " · shown now") : ""}`, onOpen: (t) => openRead(x, again(t, trigger)) })) }] })),
        }, trigger);
      }
      function openRule(id, trigger) {
        const LINKS = [{ label: T("규칙 화면에서 보기", "Open in rules"), href: `/governance/rules?item=${enc(id)}` }];
        openPanel({
          id: `rule:${id}`, title: ruleName(id), meta: T("규칙", "Rule"), summary: T("위반한 리소스를 불러오고 있습니다.", "Loading what breaks it."),
          next: { text: T("규칙의 내용과 조치 방법은 규칙 화면에 있습니다.", "The rules screen holds its text and the fix."), links: LINKS }, refs: [[T("규칙 ID", "Rule ID"), id]], pending: [T("위반한 리소스", "Resources that break it")],
          load: () => askItems({ rule: id, limit: 200 }).then((d) => {
            const places = new Set(d.items.map((i) => i.resource_id)).size;
            return {
              title: ruleName(id), badge: d.total ? { text: T(`열린 위반 ${N(d.total)}건`, `${N(d.total)} open violations`), tone: "sre" } : undefined,
              summary: d.total ? (d.total > d.items.length ? T(`열린 위반이 ${N(d.total)}건 있습니다.`, `${N(d.total)} violations are open.`) : T(`리소스 ${N(places)}개가 이 규칙을 어기고 있습니다.`, `${N(places)} ${places === 1 ? "resource breaks" : "resources break"} this rule.`)) : T("지금 이 규칙을 어기는 리소스는 없습니다.", "No resource breaks this rule now."),
              facts: [[T("심각도", "Severity"), d.items[0] ? grade(d.items[0].severity) : null, T("열린 위반이 없습니다", "No open violation")]],
              sections: d.total ? [{ title: T("위반한 리소스", "Resources that break it"), count: latestOf(d), list: d.items.map((i) => ({ name: resName(i.resource_id), icon: safeAssetPath(iconForResourceType(i.resource_type)), sub: `${typeOf(thing(i.resource_id))} · ${T("누르면 위반이 나온 과정을 봅니다", "select to follow the violation")}`, onOpen: () => leaveDrawer(() => openFlow({ follow: i.id })) })) }] : [],
            };
          }),
        }, trigger);
      }
      const recordRow = (y) => { const x = isRes(y) ? y : { ...y, resource_type: undefined, resource_type_ko: humanizeSchemaTypeKo(y.object_type) }; const r = row(isRes(x) ? iconOf(x) : iconForSchemaType(x.object_type), nameOf(x), hTimestamp(x.updated_at), "", false, () => (isRes(x) ? openResource(ox.net?.byId.get(x.id) || x, r) : openRecord(x, r))); return r; };
      const recordsOf = (type, from = 0, limit = 100) => ask("instances", { object_type: type, offset: from || "", limit }).then((d) => ({ total: d.total, items: d.items.map((x) => ({ ...x, object_type: x.object_type || type })) }));
      function listRecords(type, total) {
        ox.side = { title: T(`${cname(type)} 기록`, `Records: ${cname(type)}`), sub: T(`최근 순서 · 전체 ${N(total)}건`, `Latest first · ${N(total)} in all`), rows: () => paged(`records~${type}`, (p) => recordsOf(type, p.items.length), recordRow) };
        renderSide(); fit(held);
      }

      /* ── Concepts ── */
      const amount = (id) => Number(ox.states?.by_object_type?.find((t) => t.object_type === id)?.count || 0);
      const cname = (id) => tr(humanizeSchemaTypeKo(id));
      // People may still know a concept by the name it had before.
      const formerNames = (id) => FORMER_NAMES[id] || [];
      const clinks = (id) => (ox.graph?.edges || []).filter((e) => e.source === id || e.target === id);
      const cluster = (id) => { const c = classifySchemaCluster(id); return { ...c, label: c.label.replace(/^[①-⑥]\s*/, "") }; };


      function drawConceptMap() {
        const id = ox.concept, near = new Set(clinks(id).flatMap((e) => [e.source, e.target])), groups = new Map();
        ox.graph.nodes.forEach((n) => { const c = tr(cluster(n.id).label); groups.set(c, [...(groups.get(c) || []), n]); });
        const enter = ox.look === "map" ? null : cv.swap(); ox.look = "map"; point.reset(() => {});
        const world = dress("ox-allmap"), W = Math.max(1180, $("oxSheet").clientWidth - 44); world.style.width = `${W}px`; world.style.height = "auto";
        world.replaceChildren(...[...groups].sort((a, b) => (a[1].length > 30) - (b[1].length > 30)).map(([label, rows]) => h("section", rows.length > 30 ? "ox-area is-wide" : "ox-area", h("header", "", label, h("span", "", N(rows.length))), h("div", "ox-chips", ...rows.sort((a, b) => amount(b.id) - amount(a.id)).map((n) => btn(n.id === id ? "is-self" : near.has(n.id) ? "is-near" : amount(n.id) ? "" : "is-far", () => { ox.conceptMap = false; setRoot(n.id); }, cname(n.id), amount(n.id) ? h("span", "", N(amount(n.id))) : ""))))));
        cv.size(W, world.scrollHeight); fit(null, enter ? 0 : 85); enter?.({ deeper: false }); renderCrumbs();
      }

      // Whether FDAI writes records of a concept at all: "graph", "own" (kept in a table of its own) or "none".
      const usage = (id) => { const t = ox.states?.type_usage?.object_types || {}; return t.own_table?.[id] ? "own" : t.unused?.includes(id) ? "none" : "graph"; };
      function conceptSummary(id, have) {
        if (have) return T(`이 개념으로 정리한 기록이 ${N(have)}건 있습니다.`, `${N(have)} records are kept under this concept.`) + (usage(id) === "none" ? T(" 예전 버전이 남긴 기록이며, 지금은 새로 만들지 않습니다.", " An older version left them, and no new ones are made.") : "");
        return { own: T("기록은 해당 화면에서 따로 관리합니다. 여기에는 정의만 있습니다.", "Its records are kept apart, on their own screen. Only the definition is here."), none: T("정의만 있고, 지금은 이 종류의 기록을 만들지 않습니다.", "Only the definition exists. FDAI makes no record of this kind now.") }[usage(id)] || T("정의만 있고 아직 쌓인 기록은 없습니다.", "It is defined, but has no record yet.");
      }
      const differing = (id) => { const hit = ox.states?.object_check?.objects?.find((o) => o.type === id); return hit ? [...hit.missing, ...hit.wrong_kind].join(", ") : ""; };
      // The daily comparison of the stored records with the definition of their kind.
      function definitionCheck(id) {
        const check = ox.states?.object_check, hit = check?.objects?.find((o) => o.type === id);
        if (!check || !amount(id)) return [];
        if (!hit) return [[T("정의와 비교", "Compared with the definition"), T("모두 맞습니다", "All fit")]];
        const old = Date.now() - Date.parse(hit.newest) > 2 * 864e5;
        return [[T("정의와 비교", "Compared with the definition"), T(`${N(hit.objects)}건이 다릅니다`, `${N(hit.objects)} ${hit.objects === 1 ? "differs" : "differ"}`) + (old ? T(` (모두 ${hTimestamp(hit.newest)} 이전 기록)`, ` (all from before ${hTimestamp(hit.newest)})`) : "")]];
      }

      function openConcept(id, trigger) {
        const n = ox.graph.nodes.find((x) => x.id === id) || {}, links = clinks(id), have = amount(id);
        openPanel({
          id: `kg:${id}`, title: cname(id), meta: cluster(id).label,
          summary: conceptSummary(id, have),
          facts: [[T("기록", "Records"), !have && usage(id) === "own" ? T("따로 보관", "Kept apart") : cnt(have)], ...definitionCheck(id), [T("연결할 수 있는 개념", "Linked concepts"), N(new Set(links.map((e) => (e.source === id ? e.target : e.source))).size)], [T("속성", "Properties"), N(n.property_count)], [T("정의 버전", "Version"), n.version]],
          sections: [{ title: T("다른 개념과의 연결", "Links to other concepts"), count: N(links.length), list: links.map((e) => { const o = e.source === id ? e.target : e.source; return { name: cname(o), icon: iconForSchemaType(o), sub: `${e.source === id ? "→" : "←"} ${linkName(e.link_type)}`, onOpen: (t) => openConcept(o, t instanceof Element ? t : trigger) }; }) }],
          next: have ? { text: T("이 개념으로 쌓인 기록을 볼 수 있습니다.", "You can go through its records."), links: [{ label: T(`기록 ${N(have)}건 모두 보기`, `Show all ${N(have)} records`), onClick: () => leaveDrawer(() => { ox.conceptMap = false; if (ox.concept !== id || ox.tab !== "concept") { ox.tab = "concept"; ox.concept = id; ox.open.clear(); ox.unfolded.clear(); ox.spot = null; ox.side = null; address(true); show().then(() => listRecords(id, have)); } else listRecords(id, have); }) }] } : null, refs: [[T("개념 ID", "Concept ID"), id], [T("이전 이름", "Former name"), formerNames(id).join(", ")], [T("정의 원문", "Definition"), n.description], [T("정의와 다른 속성", "Properties that differ"), differing(id)]],
          ...(have ? { pending: [T("최근 기록", "Latest records")], load: () => recordsOf(id, 0, 20).then(({ items }) => ({ sections: [{ title: T("최근 기록", "Latest records"), count: `${N(items.length)} / ${N(have)}`, list: items.map((x) => ({ name: nameOf(x), icon: iconPath(isRes(x) ? iconOf(x) : iconForSchemaType(id)), sub: hTimestamp(x.updated_at), onOpen: (t) => (isRes(x) ? openResource : openRecord)(x, t instanceof Element ? t : trigger) })) }] })) } : {}),
        }, trigger);
      }


