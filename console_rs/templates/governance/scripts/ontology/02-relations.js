// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ── Relations: cards in boxes, one named arrow for each kind ── */
      const CARD = { w: 240, h: 62 }, MANY = 12, ROW = 12;
      // [from the owner's side, from the other side]: both read from the start of the arrow to its end.
      const VERB = { depends_on: ["사용", "uses"], attached_to: ["연결", "attached to"], routes_to: ["트래픽", "traffic to"], emits_to: ["로그", "logs to"], peered_with: ["피어링", "peered with"], authorization_targets: ["접근 권한", "has access to"], violates: ["위반", "breaks"], contains: ["포함", "contains"] };
      const verb = (k) => (k === "right*" ? T("접근 권한", "Access rights") : byRole(k) ? k.slice(6) : VERB[k] ? T(...VERB[k]) : linkName(k));

      // Names of two short lines can meet in the gap between two cards: move both apart, each by half.
      function partNames(names) {
        const tags = [...names.children].map((n) => {
          const w = n.offsetWidth, h = n.offsetHeight, x = parseFloat(n.style.left), y = parseFloat(n.style.top);
          const l = n.classList.contains("is-end") ? x - w : n.classList.contains("is-start") ? x : x - w / 2;
          return { n, l, r: l + w, h, y, from: y };
        }).sort((p, q) => p.y - q.y);
        for (let round = 0, moved = true; moved && round < 12; round++) {
          moved = false;
          tags.forEach((p, i) => tags.slice(i + 1).forEach((q) => {
            const need = (p.h + q.h) / 2 + 2 - (q.y - p.y);
            if (need < 0.5 || p.l >= q.r || q.l >= p.r) return;
            p.y -= need / 2; q.y += need / 2; moved = true;
          }));
        }
        tags.forEach((t) => { if (t.y !== t.from) t.n.style.top = `${t.y}px`; });
      }

      function indexGraph(g) {
        Object.entries(g.rules || {}).forEach(([id, x]) => learn(id, x));
        const byId = new Map(g.nodes.map((n) => [n.id, { ...n, object_type: "Resource", resource_type: n.type, display_name: n.name, v: n.open || [], ch: n.changes || 0, no: n.notices || 0 }]));
        const links = g.links.map(([kind, from, to]) => [kind, g.nodes[from].id, g.nodes[to].id]), subs = new Map();
        // fdai-ignore: fdai-ql/hot-causal-zero-shot-redos reason=the names are only looked up; no pattern is built from them
        byId.forEach((n, id) => { if (n.type === "subscription") subs.set(P().where.keyOf(id), id); });
        const put = (map, key, value) => { const list = map.get(key); if (list) list.push(value); else map.set(key, [value]); };
        const near = new Map(), inside = new Map(), parent = new Map();
        const seen = new Set(), join = (kind, from, to) => { if (seen.has(`${kind}|${from}|${to}`)) return; seen.add(`${kind}|${from}|${to}`); const link = { kind, from, to }; [from, to].forEach((id) => put(near, id, link)); };
        // A VM and its network card name each other. One line says it, always from the VM.
        const both = new Set(links.filter((l) => l[0] === "attached_to" && byId.get(l[1])?.type === "compute.vm").map((l) => `${l[2]}|${l[1]}`));
        links.forEach(([kind, from, to]) => {
          if (kind === "contains") { parent.set(to, from); put(inside, from, to); if (!isBox(byId.get(from))) join(kind, from, to); return; }
          if (kind !== "attached_to" || !both.has(`${from}|${to}`)) join(kind, from, to);
        });
        // A part such as a run command of a VM names its owner in its own ID. Older records keep no link for it.
        byId.forEach((_, id) => { const own = id.replace(/\/[^/]+\/[^/]+$/, ""); if (own !== id && byId.has(own) && !isBox(byId.get(own)) && parent.get(id) !== own) join("contains", own, id); });
        // All that a box or a resource holds, parts of parts too. A part hangs on its resource, not on the group.
        const held = new Map();
        const all = (id, way = new Set([id])) => {
          if (!held.has(id)) held.set(id, (inside.get(id) || []).flatMap((x) => (way.has(x) ? [] : [byId.get(x), ...all(x, new Set(way).add(x))])));
          return held.get(id);
        };
        const things = (id) => all(id).filter((n) => !isBox(n) && !isRight(n) && !n.part);
        return { byId, near, inside, all, things, parent, subs, at: Date.now(), truncated: g.truncated, counted: g.counted };
      }
      // A part without a problem waits behind "딸린 항목". Subnets stay: they say which network a machine is in.
      const isFolded = (n) => Boolean(n?.part) && n.type !== "network.subnet";
      const foldsParts = (n) => isFolded(n) && !ox.layers.has("parts") && n.id !== ox.item && !ox.open.has(n.id);
      const shows = (n) => Boolean(n) && !isRight(n) && !foldsParts(n);
      // The links of a card without the rights. A folded part that joins two resources, such as a DNS link, is one line between them.
      function linksOf(id) {
        const { byId, near } = ox.net, far = (l, me) => (l.from === me ? l.to : l.from), out = [];
        (near.get(id) || []).forEach((l) => {
          const n = byId.get(far(l, id)); if (!n || isRight(n)) return;
          if (!foldsParts(n)) { out.push(l); return; }
          (near.get(n.id) || []).forEach((m) => { const end = far(m, n.id), kind = l.kind === "contains" ? m.kind : l.kind; if (end !== id && kind !== "contains" && shows(byId.get(end))) out.push(m.from === n.id ? { kind, from: id, to: end } : { kind, from: end, to: id }); });
        });
        return out;
      }
      const foldedOf = (n) => (!n ? 0 : isBox(n) ? ox.net.all(n.id).filter(isFolded).length : (ox.net.near.get(n.id) || []).filter((l) => isFolded(ox.net.byId.get(l.from === n.id ? l.to : l.from))).length);
      const subOf = (id) => ox.net.subs.get(P().where.keyOf(id)) || "";
      const isBox = (n) => /^(subscription|resource-group)$/.test(n?.type || "");
      const AT = [/^network\.(vnet|nsg|nat-gateway|route-table|public-ip|private-dns|dns|registered|virtual-network-gateway|firewall)|^microsoft\.cdn|^network\.cdn/, /^network\.subnet/, /^network\./, /^(compute\.vm-(run|ext|shut))/, /^(compute\.|workflow\.|app-service|kubernetes)/, /^(log-workspace|application-insights|observability|action-group)/];
      const COLUMN = [0, 1, 2, 4, 3, 5]; // VM parts stand to the right of the VM, together with disks and stores

      const WORST = ["critical", "high", "medium", "low", "info"];
      const worse = (a, b) => (WORST.indexOf(a) + 9) % 9 - (WORST.indexOf(b) + 9) % 9;
      const severityOf = (rule) => (ox.net.byId.get(ox.item)?.v || []).filter((v) => v[1] === rule).map((v) => String(v[2] || "").toLowerCase()).sort(worse)[0] || "";
      const resourceSource = {
        look: "rel:resource",
        root: () => ox.item,
        node(id) {
          const { byId, parent } = ox.net;
          if (id.startsWith("rule:")) {
            const rule = id.slice(5), severity = severityOf(rule), box = isBox(byId.get(ox.item));
            return { id, name: ruleName(rule), sub: [T("위반한 규칙", "Violated rule"), grade(severity)].filter(Boolean).join(" · "), severity, icon: "", band: "rules", bandName: T("위반한 규칙", "Violated rules"), group: `rule:${severity}`, sup: box ? P().where.keyOf(ox.item) : "", supName: box ? P().where.nameOf(ox.item) || "" : "" };
          }
          if (id.startsWith("who:")) return whoCard(id);
          if (id.startsWith(HERE)) { const one = whoCard(rightsHere().find((l) => l.to === id)?.from) || {}; return { ...this.node(ox.item), id, group: id, band: `rights:${P().where.keyOf(ox.item)}`, bandName: T("접근 권한을 가진 주체", "Who has access"), bandId: "", sup: P().where.keyOf(ox.item), supName: one.supName || P().where.nameOf(ox.item) || "", bad: 0, raw: null }; }
          const n = byId.get(id); if (!n || isRight(n)) return null;
          const inner = isBox(n) ? ox.net.all(id).reduce((s, x) => s + x.v.length, 0) : 0;
          let up = parent.get(id); while (up && !isBox(byId.get(up))) up = parent.get(up);
          const p = isBox(n) ? null : byId.get(up), place = P().where.keyOf?.(id) || id.split("/")[0];
          return { id, raw: n, name: nameOf(n), sub: [typeOf(n), n.location].filter(Boolean).join(" · "), icon: iconOf(n), group: n.type, band: isBox(n) ? (n.type === "subscription" ? "top" : `sub:${place}`) : p ? p.id : `sub:${place}`, bandName: p && p.type !== "subscription" ? nameOf(p) : "", bandId: p?.id, sup: place, supName: P().where.nameOf(id) || "", bad: n.v.length + inner, count: isBox(n) ? ox.net.things(id).length : 0 };
        },
        links(id) {
          const n = ox.net.byId.get(id);
          const real = [...linksOf(id), ...rightsHere().filter((l) => l.from === id || l.to === id)];
          return n && ox.layers.has("rules") ? [...real, ...n.v.map((v) => ({ kind: "violates", from: id, to: `rule:${v[1]}` }))] : real;
        },
        verb,
        inside(id) { if (id === "*") {
            const t = this, groups = [...ox.net.byId.values()].filter((n) => n.type === "resource-group" && inSub(n));
            // Dozens of subscriptions: first the subscriptions, then what is in one.
            if (groups.length > 60 && ox.net.subs.size > 1 && !subscriptionNow()) return [...ox.net.subs.values()].map((x) => [x, t.node(x).bad]).sort((a, b) => b[1] - a[1]).map((x) => x[0]);
            return groups.map((n) => [n.id, t.node(n.id).bad]).sort((a, b) => b[1] - a[1]).map((x) => x[0]);
          }
          const n = ox.net.byId.get(id); if (!isBox(n)) return null;
          const all = [], ok = (x) => { const m = ox.net.byId.get(x); return shows(m); }, walk = (x) => (ox.net.inside.get(x) || []).filter(ok).forEach((y) => { all.push(y); if (!isBox(ox.net.byId.get(y))) walk(y); });
          walk(id);
          // A subnet of another group is shown too, or the machines in it would seem to hang in the air.
          if (n.type === "resource-group") { const own = new Set(all); all.slice().forEach((x) => (ox.net.near.get(x) || []).forEach((l) => { const o = l.from === x ? l.to : l.from; if (!own.has(o) && ox.net.byId.get(o)?.type === "network.subnet") { own.add(o); all.push(o); } })); }
          // Who may do what here, and the group or subscription itself when the right is given on all of it.
          rightsHere().forEach((l) => [l.from, l.to].forEach((x) => { if (!all.includes(x)) all.push(x); }));
          return ox.layers.has("rules") ? [...all, ...new Set(n.v.map((v) => `rule:${v[1]}`))] : all; },
        column(id) { if (id.startsWith("who:")) return 0; if (id.startsWith(HERE)) return 1; const t = ox.net.byId.get(id)?.type || ""; if (t === "resource-group") return null; const i = AT.findIndex((x) => x.test(t)); return i < 0 ? 4 : COLUMN[i]; },
        info: (id, b) => (id.startsWith("rule:") ? openRule(id.slice(5), b) : id.startsWith("who:") ? R().openWho(whoCard(id).rights[0], b) : openResource(ox.net.byId.get(id.startsWith(HERE) ? id.slice(5) : id), b)),
      };

      const conceptSource = {
        look: "rel:concept",
        root: () => ox.concept,
        node(id) { const c = cluster(id), n = amount(id); return { id, name: cname(id), sub: n ? T(`기록 ${N(n)}건`, `${N(n)} ${n === 1 ? "record" : "records"}`) : T("기록 없음", "No records"), icon: iconForSchemaType(id), band: c.label, bandName: tr(c.label), group: n ? id : "none", quiet: !n }; },
        links: (id) => clinks(id).filter((e) => e.source !== e.target).map((e) => ({ kind: e.link_type, from: e.source, to: e.target })),
        verb: (k) => linkName(k), inside: () => null, column: () => 0,
        info: (id, b) => openConcept(id, b),
      };

      // Cards of a column stand near the cards they are linked with, so that lines cross little. Cards without a line go last.
      function sorted(shown, links) {
        const near = new Map(); links.forEach((l) => [[l.from, l.to], [l.to, l.from]].forEach(([a, b]) => { if (shown.has(a) && shown.has(b) && shown.get(a).col !== shown.get(b).col) near.set(a, [...(near.get(a) || []), b]); }));
        const same = new Set(links.filter((l) => shown.get(l.from)?.col === shown.get(l.to)?.col).flatMap((l) => [l.from, l.to]));
        const cols = new Map(); [...shown.values()].sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true })).forEach((n) => cols.set(n.col, [...(cols.get(n.col) || []), n]));
        const at = new Map(), mark = (list) => list.forEach((n, i) => at.set(n.id, (i + 0.5) / list.length)); cols.forEach(mark);
        const keys = [...cols.keys()].sort((a, b) => a - b);
        for (let turn = 0; turn < 8; turn += 1) for (const c of turn % 2 ? [...keys].reverse() : keys) {
          const list = cols.get(c), want = new Map(list.map((n) => { const o = near.get(n.id); return [n.id, o ? o.reduce((s, x) => s + at.get(x), 0) / o.length : same.has(n.id) ? 1.5 : 2]; }));
          list.sort((a, b) => want.get(a.id) - want.get(b.id)); mark(list);
        }
        return new Map(keys.flatMap((c) => cols.get(c)).map((n) => [n.id, n]));
      }

      // The violations of the whole box have no line in it. They stand in rows below it, the gravest first.
      function graveFirst(shown, rows) {
        const broken = [...shown.values()].filter((n) => /^rule:/.test(n.group)).sort((a, b) => worse(a.severity, b.severity) || (b.fold || 1) - (a.fold || 1));
        broken.forEach((n, i) => { shown.delete(n.id); shown.set(n.id, rows ? { ...n, col: i % 4 } : n); });
        return shown;
      }

      // Which cards are on the sheet, where they stand, and which are folded into one card.
      function arrange(src) {
        const root = src.root(), shown = new Map(), hubs = [], links = new Map();
        const add = (id, col, hub) => { if (!shown.has(id)) { const n = src.node(id); if (n) shown.set(id, { ...n, col, hub }); } };
        const inner = src.inside(root);
        const lane = (l) => `${l.kind}|${l.from}|${l.to}`;
        if (inner) {
          if (!inner.length) add(root, 0, "");
          inner.forEach((id, i) => add(id, src.column(id) ?? i % 4, root));
          inner.forEach((id) => src.links(id).forEach((l) => { if (shown.has(l.from) && shown.has(l.to)) links.set(lane(l), { ...l, hub: l.from }); }));
        } else { add(root, 0, ""); hubs.push(root); }
        ox.open.forEach((id) => { if (shown.has(id) || hubs.length) hubs.push(id); });
        hubs.forEach((hub) => {
          const me = shown.get(hub); if (!me) return;
          src.links(hub).forEach((l) => {
            const out = l.from === hub, other = out ? l.to : l.from;
            add(other, me.col + (out ? 1 : -1), hub);
            if (shown.has(other) && !links.has(lane(l))) links.set(lane(l), { ...l, hub });
          });
        });
        const all = [...shown.keys()];
        all.forEach((id) => { if (!hubs.includes(id)) src.links(id).forEach((l) => { if (shown.has(l.from) && shown.has(l.to) && !links.has(lane(l))) links.set(lane(l), { ...l, hub: "", faint: true }); }); });
        // Four or more of the same type, in the same box and on the same side, become one card.
        const folds = new Map(), rep = new Map();
        shown.forEach((n, id) => { if (id === root || root === "*" || hubs.includes(id)) return; const key = `fold|${n.hub}|${n.col}|${n.band}|${n.group}`; folds.set(key, [...(folds.get(key) || []), n]); });
        folds.forEach((list, key) => {
          // In a box, what has relations stays open while it fits, so that each line can be followed.
          const tied = inner && !/^network\.private-dns/.test(list[0].group) && list.some((n) => src.links(n.id).some((l) => shown.has(l.from) && shown.has(l.to)));
          const right = /^right:/.test(list[0].group);
          if (list.length < (list[0].group === "none" || right ? 2 : tied ? 13 : 4)) return;
          if (ox.unfolded.has(key)) { list.forEach((n) => { n.foldKey = key; }); return; }
          const f = list[0], rule = /^rule:/.test(f.group), what = f.group === "none" ? T(`기록 없는 개념 ${list.length}개`, `${list.length} concepts without records`) : rule ? T(`위반한 규칙 ${list.length}건`, `${list.length} violated rules`) : T(`${f.sub.split(" · ")[0]} ${list.length}개`, `${f.sub.split(" · ")[0]} × ${list.length}`);
          list.forEach((n) => { rep.set(n.id, key); shown.delete(n.id); });
          const own = right ? rightsCard(list) : rule && f.severity ? { sub: T(`심각도 ${grade(f.severity)}`, `Severity ${grade(f.severity)}`) } : {};
          if (rule) list.sort((a, b) => a.name.localeCompare(b.name));
          shown.set(key, { ...f, ...(f.group === "none" ? { icon: "/concept-icons/empty.svg" } : {}), id: key, name: what, sub: list.length > MANY ? T("눌러서 목록 보기", "Select for the list") : T("눌러서 펼치기", "Select to unfold"), fold: list.length, members: list, right, ...own, bad: list.reduce((s, n) => s + (n.bad || 0), 0), quiet: f.quiet });
        });
        const merged = new Map();
        links.forEach((l) => {
          const from = rep.get(l.from) || l.from, to = rep.get(l.to) || l.to;
          if (from === to) return;
          const into = l.hub && l.hub === l.to, k = `${from}|${to}|${rep.has(l.from) || rep.has(l.to) ? "*" : l.kind}`;
          const m = merged.get(k) || { kinds: new Map(), from, to, hub: l.hub, faint: l.faint, into };
          m.kinds.set(l.kind, (m.kinds.get(l.kind) || 0) + 1); m.faint = m.faint && l.faint; merged.set(k, m);
        });
        const out = [...merged.values()].map((m) => ({ ...m, kind: m.kinds.size === 1 ? [...m.kinds.keys()][0] : [...m.kinds.keys()].every(byRole) ? "right*" : "*", n: [...m.kinds.values()].reduce((a, b) => a + b, 0) }));
        const plan = { shown: inner ? graveFirst(sorted(shown, out), true) : graveFirst(shown), rep, links: out, root, hubs, boxed: Boolean(inner) };
        if (!plan.boxed) plan.sides = sidesOf(plan, src);
        return plan;
      }

      const relText = (kind, total, src) => (kind === "*" ? T(`관계 ${N(total)}개`, `${N(total)} relations`) : `${src.verb(kind)}${total > 1 ? ` ${N(total)}` : ""}`);
      let ruler = null;
      const nameWidth = (text) => { ruler = ruler || document.createElement("canvas").getContext("2d"); ruler.font = `600 12px ${getComputedStyle(document.body).fontFamily}`; return Math.ceil(ruler.measureText(text).width) + 20; };

      // Around one card, every line has a place of its own on both of its cards. Its name stands on the straight
      // part next to a card, and lines turn only between these parts, so that no name covers another line.
      function sidesOf(plan, src) {
        const { shown } = plan, slots = new Map(), zone = new Map(), runs = new Map(), middle = Math.max(...[...shown.values()].map((n) => n.col)) + Math.min(...[...shown.values()].map((n) => n.col));
        const put = (card, right, key, tall, toward) => { const k = `${card.id}|${right}`, list = slots.get(k) || slots.set(k, new Map()).get(k), at = list.get(key) || { key, tall, toward: [] }; at.toward.push(toward); list.set(key, at); };
        const outer = (n) => n.col * 2 >= middle;
        const ends = (l) => [shown.get(l.from), shown.get(l.to)];
        plan.links.filter((l) => !l.faint).forEach((l) => {
          const [a, b] = ends(l); if (!a || !b) return;
          const own = l.hub === l.to ? b : a, far = own === a ? b : a, same = own.col === far.col, right = same ? outer(own) : far.col > own.col;
          const key = `${own.id}|${right}|${l.kind}|${own === a}|${same}`, run = runs.get(key) || { key, own, right, same, kind: l.kind, out: own === a, list: [] };
          run.list.push({ l, far, key: `${key}|${far.id}` }); runs.set(key, run);
        });
        runs.forEach((run) => {
          run.text = relText(run.kind, run.list.reduce((sum, x) => sum + x.l.n, 0), src); run.near = run.same || run.list.length > 1;
          const width = nameWidth(run.text) + 26, mark = (col, right) => { const k = `${col}|${right}`; zone.set(k, Math.max(zone.get(k) || 0, width)); };
          run.farRight = run.same ? run.right : !run.right;
          if (run.near) mark(run.own.col, run.right);
          run.list.forEach((x) => { put(run.own, run.right, run.key, run.near ? 24 : 12, x.far); put(x.far, run.farRight, x.key, run.near ? 12 : 24, run.own); if (!run.near) mark(x.far.col, run.farRight); });
        });
        const loops = new Set([...runs.values()].filter((r) => r.same).map((r) => `${r.own.col}|${r.right}`));
        const faint = plan.links.filter((l) => l.faint && ends(l).every(Boolean)).map((l) => {
          const [a, b] = ends(l), same = a.col === b.col, right = same ? outer(a) : b.col > a.col, farRight = same ? right : !right;
          put(a, right, "~", 12, b); put(b, farRight, "~", 12, a); if (same) loops.add(`${a.col}|${right}`);
          return { l, a, b, same, right, farRight };
        });
        const tall = (n) => Math.max(...[true, false].map((r) => [...(slots.get(`${n.id}|${r}`)?.values() || [])].reduce((s, x) => s + x.tall, 14)));
        const reach = (col, right) => zone.get(`${col}|${right}`) || 18, loop = (col, right) => (loops.has(`${col}|${right}`) ? 40 : 0);
        // Known only after the cards have their places: the lines of a side stand in the order of their other ends.
        const settle = () => shown.forEach((n) => [true, false].forEach((r) => {
          const list = [...(slots.get(`${n.id}|${r}`)?.values() || [])], mid = (x) => x.toward.reduce((s, c) => s + c.y + c.h / 2, 0) / x.toward.length;
          list.sort((x, y) => mid(x) - mid(y) || (x.key < y.key ? -1 : 1));
          let y = n.y + (n.h - list.reduce((s, x) => s + x.tall, 0)) / 2; list.forEach((x) => { x.y = y + x.tall / 2; y += x.tall; });
        }));
        return { runs: [...runs.values()], faint, tall, reach, loop, settle, at: (n, right, key) => slots.get(`${n.id}|${right}`).get(key).y };
      }

      function place(plan, src) {
        const { shown, root } = plan;
        const cols = [...shown.values()].map((n) => n.col), lo = Math.min(...cols), hi = Math.max(...cols);
        const bands = new Map();
        shown.forEach((n) => { const b = bands.get(n.band) || { id: n.band, name: n.bandName, item: n.bandId, sup: n.sup || "", supName: n.supName || "", cols: new Map() }; b.cols.set(n.col, [...(b.cols.get(n.col) || []), n]); bands.set(n.band, b); });
        const home = shown.get(root) || [...shown.values()][0];
        const sides = plan.sides, starts = new Map();
        const high = (n) => Math.max(n.id === root ? 92 : CARD.h, sides ? sides.tall(n) : 0);
        for (let c = lo, x = 30 + (sides?.loop(lo, false) ? sides.reach(lo, false) + 40 : 0); c <= hi; c += 1) { starts.set(c, x); x += CARD.w + (sides ? Math.max(150, sides.reach(c, true) + sides.reach(c + 1, false) + 76 + sides.loop(c, true) + sides.loop(c + 1, false)) : 104); }
        // The box of the chosen card stays in the middle. Its neighbours go below and above in turn.
        const sups = new Map(); bands.forEach((b) => sups.set(b.sup, [...(sups.get(b.sup) || []), b]));
        const turn = (list, first) => { const out = first ? [first] : []; list.filter((x) => x !== first).forEach((x, i) => (i % 2 ? out.unshift(x) : out.push(x))); return out; };
        const order = turn([...sups.values()], sups.get(home?.sup || ""));
        let y = 0; const x0 = (c) => starts.get(c);
        const frames = [];
        order.forEach((list) => {
          const named = list[0].supName; const top = y; if (named) y += 34;
          turn(list, list.find((b) => b.id === home?.band)).forEach((b) => {
            const bt = y; y += b.name ? 36 : 12;
            const tall = Math.max(...[...b.cols.values()].map((c) => c.reduce((s, n) => s + high(n) + ROW, -ROW)));
            b.cols.forEach((c) => { let cy = y + (tall - c.reduce((s, n) => s + high(n) + ROW, -ROW)) / 2; c.forEach((n) => { n.x = x0(n.col); n.y = cy; n.w = CARD.w; n.h = high(n); cy += n.h + ROW; }); });
            y += tall + 14;
            const cs = [...b.cols.keys()], l = Math.min(...cs), r = Math.max(...cs);
            if (b.name) frames.push({ name: b.name, item: b.item, x: x0(l) - 12, y: bt, w: x0(r) + CARD.w - x0(l) + 24, h: y - bt });
            y += 14;
          });
          if (named) { frames.unshift({ name: named, sup: true, item: src === resourceSource ? subOf(list[0].cols.values().next().value[0].id) : "", x: 6, y: top, w: x0(hi) + CARD.w + 18, h: y - top }); y += 16; }
        });
        sides?.settle();
        return { w: x0(hi) + CARD.w + 30 + (sides?.loop(hi, true) ? sides.reach(hi, true) + 40 : 0), h: Math.max(CARD.h, y), frames };
      }

      // Cards in view, the one in the middle first.
      function nearest() {
        const b = $("oxSheet").getBoundingClientRect(), x = b.left + b.width / 2, y = b.top + b.height / 2;
        return [...cv.world().querySelectorAll(".ox-node")].map((n) => { const r = n.getBoundingClientRect(); return { id: n.dataset.id, far: Math.hypot(r.left + r.width / 2 - x, r.top + r.height / 2 - y) }; }).sort((p, q) => p.far - q.far).map((n) => n.id);
      }
      // A change inside the picture is a step of its own: "back" takes it away again.
      function redraw(src, hold) { address(true); drawRelations(src, { fit: false, hold }); }

      function drawRelations(src, { fit: whole = true, hold = "" } = {}) {
        const plan = arrange(src);
        // The picture stays where it is around the card that was used, or around the nearest one that is still there.
        if (!whole && ox.look === src.look && !(plan.shown.has(hold) && ox.spot?.has(hold))) hold = nearest().find((id) => plan.shown.has(id) && ox.spot?.has(id)) || hold;
        const stays = Boolean(hold) && ox.look === src.look, held = stays && ox.spot?.get(hold);
        const enter = stays ? null : cv.swap(), before = held, old = stays ? cv.places() : null; ox.look = src.look;
        const size = place(plan, src), { shown, root } = plan;
        const wires = svgEl("svg", { width: size.w, height: size.h, "aria-hidden": "true" }, "ox-wires");
        const tip = svgEl("marker", { id: "oxA", viewBox: "0 0 8 8", refX: 7.4, refY: 4, markerWidth: 9, markerHeight: 9, markerUnits: "userSpaceOnUse", orient: "auto-start-reverse" }), defs = svgEl("defs");
        tip.append(svgEl("path", { d: "M.6.8L7.4 4L.6 7.2z" })); defs.append(tip); wires.append(defs);
        const names = h("div", "ox-names");
        const title = (id) => shown.get(id)?.name || "";
        const listLinks = (list) => {
          // A right is read as "who, which role, where", not as a link between two names.
          if (list.every((l) => byRole(l.kind))) {
            const end = (id) => (plan.rep || new Map()).get(id) || id;
            return listRights(T("접근 권한", "Access rights"), rightsHere().filter((r) => list.some((l) => end(r.from) === l.from && end(r.to) === l.to && (l.kind === "right*" || l.kind === r.kind))).map((r) => r.r));
          }
          const back = new Map(); (plan.rep || new Map()).forEach((key, id) => back.set(key, [...(back.get(key) || []), id]));
          const ends = list.flatMap((l) => { const own = (list.length > 1 || l.hub ? l.hub : l.from) || l.from, far = own === l.from ? l.to : l.from, out = far === l.to; return (back.get(far) || [far]).map((id) => ({ id, out, kind: l.kind })); });
          const own = list[0].hub || list[0].from;
          sideList(`${title(own)} · ${list[0].kind === "*" ? T("관계", "relations") : src.verb(list[0].kind)}`, T(`연결 ${N(ends.length)}개. 하나를 고르면 상세 정보를 엽니다.`, `${N(ends.length)} links. Select one to open its details.`), ends, (e) => { const n = src.node(e.id) || {}, r = row(n.icon, n.name || e.id, `${e.out ? "→" : "←"} ${n.sub || ""}`, n.bad ? T(`위반 ${N(n.bad)}`, `${N(n.bad)} violated`) : "", false, () => src.info(e.id, r)); return r; });
        };
        const line = (d, l, faint, ends) => { const g = svgEl("path", { d, ...ends }, faint ? "is-faint" : ""); g.dataset.a = l.from; g.dataset.b = l.to; wires.append(g); if (faint) return; const grip = svgEl("path", { d, "data-click": "" }, "ox-grip"); const t = svgEl("title"); t.textContent = `${title(l.from)} → ${title(l.to)}: ${l.kind === "*" ? T("여러 관계", "several relations") : src.verb(l.kind)}`; grip.append(t); grip.addEventListener("click", () => listLinks([l])); wires.append(grip); };
        const tag = (text, x, y, l) => { const t = btn("ox-name", () => listLinks(l.list || [l]), text); t.title = T("이 연결들을 목록으로 보기", "Show these links as a list"); t.style.left = `${x}px`; t.style.top = `${y}px`; t.dataset.a = l.from; t.dataset.b = l.to; names.append(t); return t; };
        const arrow = (out) => (out ? { "marker-end": "url(#oxA)" } : { "marker-start": "url(#oxA)" }), edge = (n, right) => (right ? n.x + n.w : n.x);
        if (plan.boxed) drawBoxed(); else drawAround();
        function drawAround() {
          const at = plan.sides, cols = new Map();
          shown.forEach((n) => cols.set(n.col, [...(cols.get(n.col) || []), n])); cols.forEach((c) => c.sort((p, q) => p.y - q.y));
          // A line to a card two or more columns away passes the columns between them where no card stands.
          const lanes = new Map(), used = new Set();
          cols.forEach((c, col) => { let top = 0; const free = []; [...c, { y: size.h, h: 0 }].forEach((n) => { for (let y = top + 4; y <= n.y - 4; y += 4) free.push(y); top = n.y + n.h; }); lanes.set(col, free); });
          const lane = (col, want) => {
            const near = (lanes.get(col) || []).slice().sort((p, q) => Math.abs(p - want) - Math.abs(q - want)), y = near.find((v) => !used.has(`${col}|${v}`)) ?? near[0];
            used.add(`${col}|${y}`); return y;
          };
          const way = (a, ra, ya, b, rb, yb, same) => {
            const s = ra ? 1 : -1, x1 = edge(a, ra) + s * at.reach(a.col, ra), t = rb ? 1 : -1, x2 = edge(b, rb) + t * at.reach(b.col, rb);
            if (same) return `M${edge(a, ra)} ${ya}H${x1}C${x1 + s * 40} ${ya} ${x2 + s * 40} ${yb} ${x2} ${yb}H${edge(b, rb)}`;
            let d = `M${edge(a, ra)} ${ya}H${x1}`, x = x1, y = ya;
            const to = (nx, ny) => { const q = (nx - x) / 2; d += `C${x + q} ${y} ${nx - q} ${ny} ${nx} ${ny}`; x = nx; y = ny; };
            for (let c = a.col + s; c !== b.col; c += s) {
              const n = cols.get(c)?.[0]; if (!n) continue;
              const ly = lane(c, y + (yb - y) / (Math.abs(b.col - c) + 1)); if (ly === undefined) continue;
              to(edge(n, !ra) - s * at.reach(c, !ra), ly); x = edge(n, ra) + s * at.reach(c, ra); d += `H${x}`;
            }
            to(x2, yb); return `${d}H${edge(b, rb)}`;
          };
          at.faint.forEach((f) => line(way(f.a, f.right, at.at(f.a, f.right, "~"), f.b, f.farRight, at.at(f.b, f.farRight, "~"), f.same), f.l, true, arrow(true)));
          at.runs.forEach((run) => {
            const y = at.at(run.own, run.right, run.key), name = (n, right, ty, l) => { const t = tag(run.text, edge(n, right) + (right ? 14 : -14), ty, l); t.classList.add(right ? "is-start" : "is-end"); return t; };
            run.list.forEach(({ l, far, key }) => {
              const fy = at.at(far, run.farRight, key);
              line(way(run.own, run.right, y, far, run.farRight, fy, run.same), l, false, arrow(run.out));
              if (!run.near) name(far, run.farRight, fy, l);
            });
            if (run.near) name(run.own, run.right, y, { from: run.own.id, to: run.own.id, list: run.list.map((x) => x.l) }).dataset.many = run.list.map((x) => x.far.id).join("\n");
          });
        }
        // In a box, lines of one kind leave the card together, so the name is written once.
        // The end with more lines of a kind carries it, so nine cards on one subnet read "9" once.
        function drawBoxed() {
          const ports = new Map(), fan = new Map(), sides = new Map();
          plan.links.forEach((l) => [`${l.from}|${l.kind}|o`, `${l.to}|${l.kind}|i`].forEach((k) => fan.set(k, (fan.get(k) || 0) + 1)));
          plan.links.filter((l) => !l.faint).forEach((l) => { const a = shown.get(l.from), b = shown.get(l.to); if (!a || !b) return; const own = fan.get(`${l.to}|${l.kind}|i`) > fan.get(`${l.from}|${l.kind}|o`) ? b : a, far = own === a ? b : a, right = far.x >= own.x, key = `${own.id}|${right}|${l.kind}|${own === a}`, p = ports.get(key) || { own, right, kind: l.kind, out: own === a, list: [] }; p.list.push({ l, far }); ports.set(key, p); });
          ports.forEach((p) => { const k = `${p.own.id}|${p.right}`; sides.set(k, [...(sides.get(k) || []), p]); });
          const mean = (p) => p.list.reduce((sum, x) => sum + x.far.y, 0) / p.list.length;
          sides.forEach((list) => list.sort((p, q) => mean(p) - mean(q)).forEach((p, i) => {
            const o = p.own, s = p.right ? 1 : -1, x = edge(o, p.right), y = o.y + (o.h * (i + 1)) / (list.length + 1);
            p.list.forEach(({ l, far }) => {
              const fy = far.y + far.h / 2; let d;
              if (far.col === o.col) { const ox1 = o.x + o.w, ex = far.x + far.w; d = `M${ox1} ${y}C${ox1 + 34} ${y} ${ex + 34} ${fy} ${ex} ${fy}`; }
              else { const back = edge(far, !p.right), trunk = x + s * 10, mid = (trunk + back) / 2; d = `M${x} ${y}H${trunk}C${mid} ${y} ${mid} ${fy} ${back} ${fy}`; }
              line(d, l, false, arrow(p.out));
            });
            const t = tag(relText(p.kind, p.list.reduce((sum, q) => sum + q.l.n, 0), src), x + s * 8, y, { from: o.id, to: o.id, list: p.list.map((q) => q.l) }); t.classList.add(p.right ? "is-start" : "is-end"); t.dataset.many = p.list.map((q) => q.far.id).join("\n");
          }));
          plan.links.filter((l) => l.faint).forEach((l) => { const a = shown.get(l.from), b = shown.get(l.to); if (!a || !b) return; const r = b.col > a.col, same = a.col === b.col, x1 = edge(a, r || same), x2 = edge(b, same || !r), y1 = a.y + a.h / 2, y2 = b.y + b.h / 2, q = same ? 40 : (x2 - x1) / 2; line(`M${x1} ${y1}C${x1 + q} ${y1} ${same ? x2 + q : x2 - q} ${y2} ${x2} ${y2}`, l, true, arrow(true)); });
        }
        const boxes = size.frames.map((f) => { const n = h("div", f.sup ? "ox-frame is-sup" : "ox-frame"); Object.assign(n.style, { left: `${f.x}px`, top: `${f.y}px`, width: `${f.w}px`, height: `${f.h}px` }); n.append(f.item && f.item !== root && ox.net.byId.has(f.item) ? btn("ox-frame-name", () => setRoot(f.item), f.name) : h("span", "ox-frame-name", f.name)); if (n.firstChild.tagName === "BUTTON") n.firstChild.title = T("이 안의 리소스 모두 보기", "Show everything inside"); return n; });
        const cards = [...shown.values()].map((n) => card(n, plan, src));
        boxes.forEach((n, i) => { const f = size.frames[i]; n.dataset.key = `f:${f.sup ? "s" : ""}${f.item || f.name}`; }); cards.forEach((c) => { c.dataset.key = c.dataset.id; });
        const world = dress(""); world.replaceChildren(...boxes, wires, names, ...cards);
        if (plan.boxed) partNames(names);
        point.reset(() => { world.classList.remove("is-lit"); world.querySelectorAll(".is-on").forEach((n) => n.classList.remove("is-on")); });
        ox.spot = new Map([...shown].map(([id, n]) => [id, { x: n.x, y: n.y }]));
        cv.size(size.w, size.h);
        const main = shown.get(root) || [...shown.values()][0], now = hold && ox.spot.get(hold);
        // Either the whole picture glides to its new fit, or it is moved so that the held card stays where it is.
        if (whole || !before || !now || fitsWhole(size)) { fit(main && { x: main.x + main.w / 2, y: main.y + main.h / 2 }, stays ? 85 : 0); if (stays) cv.settle(old); }
        else { const by = { x: before.x - now.x, y: before.y - now.y }; cv.shift(by.x, by.y); cv.settle(old, by); cv.reveal(cards.find((c) => c.dataset.id === hold)); }
        enter?.({ deeper: true });
        ox.plan = plan; renderCrumbs();
        return plan;
      }

      function card(n, plan, src) {
        const isRoot = n.id === plan.root, el = h("div", `ox-node${isRoot ? " is-root" : ""}${n.fold ? " is-fold" : ""}${n.quiet ? " is-quiet" : ""}`);
        el.dataset.id = n.id;
        Object.assign(el.style, { left: `${n.x}px`, top: `${n.y}px`, width: `${n.w}px`, height: `${n.h}px` });
        const more = n.fold || isRoot ? 0 : src.links(n.id).filter((l) => !plan.shown.has(l.from) || !plan.shown.has(l.to)).filter((l) => ![l.from, l.to].every((x) => x === n.id)).length;
        const open = ox.open.has(n.id), into = src === resourceSource && isBox(n.raw);
        const face = btn("ox-face", () => {
          if (n.right) return listRights(n.name, n.members.flatMap((m) => m.rights));
          if (n.fold > MANY) return sideList(n.name, T("하나를 고르면 상세 정보를 엽니다.", "Select one to open its details."), n.members, (m) => { const r = row(m.icon, m.name, m.sub, m.bad ? T(`위반 ${N(m.bad)}`, `${N(m.bad)} violated`) : "", false, () => src.info(m.id, r)); return r; });
          if (n.fold) { ox.unfolded.add(n.id); return redraw(src, n.id); }
          if (into && !isRoot) return setRoot(n.id);
          if (isRoot && src === conceptSource && amount(n.id)) return listRecords(n.id, amount(n.id));
          if (isRoot || (!open && !more)) return src.info(n.id, face);
          if (open) ox.open.delete(n.id); else ox.open.add(n.id);
          redraw(src, n.id);
        }, n.icon ? pic(n.icon) : h("i", "ox-rule-mark", "!"), h("span", "", h("strong", "", n.name), h("small", "", n.sub)));
        face.title = n.fold > MANY || n.right ? T("목록으로 보기", "Show them as a list") : n.fold ? T("눌러서 하나씩 보기", "Select to list them") : into && !isRoot ? T("이 안의 리소스 보기", "Show what is inside") : open ? T("펼친 연결 접기", "Fold its links") : more ? T(`숨은 연결 ${more}개 펼치기`, `Unfold ${more} more links`) : isRoot && src === conceptSource && amount(n.id) ? T("쌓인 기록 보기", "Show its records") : T("상세 보기", "Details");
        if (!n.fold && !into) face.setAttribute("aria-expanded", String(open || isRoot));
        el.append(face);
        if (n.bad) { const bad = btn("ox-bad", () => { if (n.fold) return face.click(); if (into) { if (isRoot) return src.info(n.id, bad); return setRoot(n.id); } openFlow({ picks: [{ c: 1, k: [n.raw.area, n.raw.type || "?", n.id].join("|") }], what: "items" }); }, T(`위반 ${N(n.bad)}`, `${N(n.bad)} violated`)); bad.title = n.fold ? T("눌러서 하나씩 보기", "Select to list them") : into ? T("이 안의 리소스 보기", "Show what is inside") : T("이 위반이 나온 과정 보기", "See how these violations came about"); el.append(bad); }
        if (into && n.count) el.append(h("span", "ox-more-tag", N(n.count)));
        else if (open) el.append(h("span", "ox-more-tag", "−")); else if (more) el.append(h("span", "ox-more-tag", `+${more}`));
        if (isRoot && n.raw) { const c = Number(n.raw.ch); const extra = [c ? T(`변경 ${N(c)}`, `${N(c)} changes`) : "", n.raw.no ? T(`Azure 알림 ${N(n.raw.no)}`, `${N(n.raw.no)} Azure ${n.raw.no === 1 ? "notice" : "notices"}`) : ""].filter(Boolean).join(" · "); if (extra) { const b = btn("ox-root-line", async () => { const l = (await ask("relations/changes", { id: n.id })).items; sideList(T(`${n.name}의 변경과 알림`, `Changes and notices: ${n.name}`), T(`최근 순서 · ${N(l.length)}건`, `Latest first · ${N(l.length)}`), l, recordRow); }, extra); b.title = T("변경 기록과 알림 목록 보기", "List the changes and notices"); el.append(b); } }
        if (!n.fold) { const i = btn("ox-i", (b) => src.info(n.id, b)); i.append(drawing(INFO)); i.dataset.open = n.id; i.title = T("상세 보기", "Details"); i.setAttribute("aria-label", T(`${n.name} 상세 보기`, `Details of ${n.name}`)); el.append(i); }
        const light = (on) => {
          const w = cv.world(); w.classList.toggle("is-lit", on);
          const touch = new Set([n.id]);
          w.querySelectorAll("[data-a]").forEach((l) => { const hit = l.dataset.a === n.id || l.dataset.b === n.id || (l.dataset.many || "").split("\n").includes(n.id); l.classList.toggle("is-on", on && hit); if (hit) { touch.add(l.dataset.a); touch.add(l.dataset.b); } });
          w.querySelectorAll(".ox-node").forEach((c) => c.classList.toggle("is-on", on && touch.has(c.dataset.id)));
        };
        point.on(el, () => light(true));
        return el;
      }

      function setRoot(id, push = true) {
        ox.open.clear(); ox.unfolded.clear(); ox.spot = null; ox.side = null;
        if (ox.tab === "concept") ox.concept = id; else ox.item = id;
        address(push); show();
      }

