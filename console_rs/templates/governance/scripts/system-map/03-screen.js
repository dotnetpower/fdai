// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The system map: a map of services, and one architecture diagram per service.
// 01-group.js decides what belongs together, 02-layout.js decides where it stands, this file draws and reacts.
(() => {
  const PANEL = "architecture", READ = "/api/v1/governance/architecture/map", SAVE = "/api/v1/governance/architecture/groups";
  const $ = (i) => document.getElementById(i);
  const NS = "http://www.w3.org/2000/svg";
  let P, T, D, g, R, view = null, ready = false;
  const S = { service: "", item: "", path: false, src: "", dst: "", mark: "", edit: false, picked: new Set(), open: new Set() };
  let E = {}, past = [];

  // ---- Small helpers
  const el = (t, c, ...k) => { const e = document.createElement(t); if (c) e.className = c; e.append(...k.filter((x) => x != null && x !== "" && x !== false)); return e; };
  const btn = (c, f, ...k) => { const b = el("button", c, ...k); b.type = "button"; b.onclick = f; return b; };
  const img = (src) => { const i = el("img"); i.src = src; i.alt = ""; i.decoding = "sync"; i.draggable = false; return i; };
  const type = (id) => g.type(id), name = (id) => g.name(id);
  const ICON = { "network.route-table": "route-table", "compute.vm-shutdown-schedule": "virtual-machine", "network.dns-zone": "dns-zones", "network.registered-domain": "dns-zones", "app-service-plan": "app-service-plans" };
  // Neutral line symbols for types without an official icon.
  const symbol = (d) => img(`data:image/svg+xml,${encodeURIComponent(`<svg xmlns="${NS}" viewBox="0 0 24 24" fill="none" stroke="#7b8798" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`)}`);
  const GLOBE = '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18"/>', BOX = '<path d="M12 3 20 7.5v9L12 21 4 16.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9"/>', SEAL = '<path d="M12 3 20 6v6c0 5-3.5 7.500-8 9-4.500-1.500-8-4-8-9V6zM8.500 12l2.500 2.500 4.500-5"/>';
  const SYMBOL = [[/^internet$/, GLOBE], [/signing/, SEAL], [/^$/, BOX]];
  const icon = (t) => { const s = SYMBOL.find(([re]) => re.test(t)); return s ? symbol(s[1]) : officialIcon(t); };
  // The product of another company on this resource, such as the firewall that a virtual machine runs.
  const product = (id) => window.fdaiProducts?.of(id);
  const officialIcon = (t) => img(ICON[t] ? `/azure-icons/${ICON[t]}.svg` : iconForResourceType(t));
  const dbApp = (id) => /container-app/.test(type(id)) && agIsDb(g, id);
  const iconOf = (id) => (dbApp(id) ? img("/azure-icons/postgresql.svg") : product(id) ? img(window.fdaiProducts.icon(product(id))) : icon(type(id)));
  const KIND_NAME = {
    "workflow.api-connection": ["API 연결", "API connection"], "network.virtual-network-gateway": ["VPN 게이트웨이", "VPN gateway"],
    "compute.container-app-environment": ["Container Apps 환경", "Container Apps environment"], "network.private-endpoint": ["Private Endpoint", "Private endpoint"],
    "network.route-table": ["라우팅 테이블", "Route table"], "compute.web-app": ["웹 앱", "Web app"], "data-collection-rule": ["데이터 수집 규칙", "Data collection rule"],
    "data-collection-endpoint": ["데이터 수집 엔드포인트", "Data collection endpoint"], "network.registered-domain": ["등록된 도메인", "Registered domain"],
    "network.cdn-profile": ["Front Door · CDN", "Front Door or CDN"], "network.load-balancer": ["Load Balancer", "Load balancer"], "llm-endpoint": ["Azure OpenAI", "Azure OpenAI"], "compute.function": ["함수 앱", "Function app"], "observability.network-monitor": ["Network Watcher", "Network Watcher"], "action-group": ["작업 그룹 (알림)", "Action group"], "event-grid-topic": ["Event Grid 토픽", "Event Grid topic"], "code-signing-account": ["코드 서명 계정", "Code signing account"], "workflow.logic-app": ["Logic App", "Logic App"], "compute.vm-shutdown-schedule": ["VM 자동 종료 일정", "VM shutdown schedule"],
  };
  const kindName = (t) => (KIND_NAME[t] ? T(...KIND_NAME[t]) : hResourceType(t));
  const kindOf = (id) => window.fdaiProducts?.withProduct(kindName(type(id)), id) ?? kindName(type(id));
  const rgName = (id) => { const k = agRg(id); return D.nodes.find((n) => n.resource_type === "resource-group" && agRg(n.id) === k)?.name || id.split("/")[2] || ""; };
  const subName = (id) => P.where.nameOf(id) || T("구독 확인 안 됨", "Unknown subscription");
  const subSel = () => document.querySelector("select[data-sub-filter]")?.value || "all";
  const subOk = (id) => { const s = subSel(); return s === "all" || id.startsWith(s) || P.where.idOf(id) === s || P.where.nameOf(id) === s; };
  // Addresses. A network has ranges. Anything else has the private addresses of its own or of its network
  // interfaces, and the public addresses attached to it.
  const net = (id) => g.at.get(id)?.net || [];
  const RANGE = /^network\.(vnet|subnet)$/, ADDRESSED = /^network\.(private-endpoint|load-balancer|interface|public-ip|nat-gateway|application-gateway|virtual-network-gateway|firewall)$|^compute\.vm$/;
  const parts = (id) => [id, ...(R.services.get(homeOf(id))?.ids || []).filter((i) => i !== id && g.host.has(i) && g.root(i) === id)];
  function ips(id) {
    const all = parts(id), pub = [...new Set(all.flatMap((i) => (type(i) === "network.public-ip" ? [i] : g.near(i, (x) => x === "network.public-ip"))))];
    return { priv: [...new Set(all.filter((i) => type(i) !== "network.public-ip").flatMap(net))], pub };
  }
  const few = (list, n = 1) => list.slice(0, n).join(", ") + (list.length > n ? T(` 외 ${list.length - n}개`, ` +${list.length - n}`) : "");
  /** One short line for a card: ranges, or private and public addresses. */
  function address(id) {
    const t = type(id);
    if (RANGE.test(t)) return few(net(id)) || T("주소 범위 확인 안 됨", "Range not known");
    if (t === "compute.container-app-environment") return few(net(id));
    if (!ADDRESSED.test(t)) return "";
    const a = ips(id), pub = a.pub.flatMap(net);
    if (!a.priv.length && !a.pub.length) return T("주소 확인 안 됨", "Address not known");
    return [few(a.priv, a.pub.length ? 1 : 2), a.pub.length ? `${T("공용", "Public")} ${few(pub) || T("주소 확인 안 됨", "not known")}` : ""].filter(Boolean).join(" · ");
  }
  const count = (n) => T(`리소스 ${n}개`, n === 1 ? "1 resource" : `${n} resources`);
  const isRole = (id) => /^authorization\./.test(type(id));
  const region = (ids) => { const m = new Map(); ids.forEach((i) => { const l = g.at.get(i).location; if (l && l !== "global") m.set(l, (m.get(l) || 0) + 1); }); return [...m].sort((a, b) => b[1] - a[1]).map(([l]) => l); };
  const svcName = (s) => (s.id === "auto" && !E.names?.auto ? T("자동으로 만들어진 리소스", "Created automatically") : s.name);
  const SORT = [
    ["service", "서비스", "Services"], ["shared", "공용 기반", "Shared base"], ["noapp", "앱이 없는 묶음", "Groups without an app"], ["auto", "자동 생성", "Created automatically"],
  ];
  const WHY = {
    target: ["대상 확인 안 됨", "Target not known"], origin: ["연결된 앱 확인 안 됨", "Connected app not known"], user: ["쓰는 앱 확인 안 됨", "App that uses it not known"],
  };
  const services = (kind) => [...R.services.values()].filter((s) => (!kind || s.kind === kind) && (s.made && !s.ids.length || s.ids.some(subOk)));

  // ---- Corrections of people. Everyone in this Console sees the same groups.
  const regroup = () => { R = agGroup(D.nodes, D.links, E); if (S.service && !R.services.has(S.service)) S.service = ""; };
  /** Shows the new groups at once and saves them. What could not be saved is taken back. */
  function apply(next, text) {
    E = next; regroup(); S.picked.clear(); draw(true); said(text);
    saving = saving.then(() => send(next));
  }
  let saving = Promise.resolve(), saved = {}, revision = 0, waiting = 0;
  async function send(edits) {
    if (edits !== E) return; // A newer correction holds this one, or it was taken back.
    waiting += 1;
    let status = 0, body = null;
    try {
      const res = await fetch(SAVE, { method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json" }, body: JSON.stringify({ revision, edits }) });
      status = res.status; body = await res.json().catch(() => null);
    } catch (e) { window.__fdaiReportDiag?.("governance", e); }
    waiting -= 1;
    if (status === 200 && body?.persisted) { revision = body.revision; saved = edits; return; }
    past = [];
    if (status === 409) { await refresh(true); said(T("다른 사람이 먼저 고쳤습니다. 새 묶음을 불러왔으니 다시 고쳐 주세요.", "Someone else changed the groups first. The new groups are loaded, please correct them again.")); return; }
    E = saved; S.edit = true; regroup(); S.picked.clear(); draw(true);
    said(status === 401 || status === 403 ? T("묶음을 고칠 권한이 없어 저장하지 못했습니다.", "Not saved: your role cannot correct groups.") : T("저장하지 못해 이전 묶음으로 되돌렸습니다. 다시 시도해 주세요.", "Not saved, so the earlier groups are back. Please try again."));
  }
  function change(f, text) { past.push(JSON.stringify(E)); const next = structuredClone(E); f(next); apply(next, text); }
  function undo() { if (past.length) apply(JSON.parse(past.pop()), T("되돌렸습니다", "Undone")); }
  let note = "";
  const said = (t) => { note = t; bar(); if (t) window.fdaiAnnounce?.(t); };
  const rename = (id, v) => change((e) => { (e.names ||= {})[id] = v; }, T("이름을 바꿨습니다", "Renamed"));
  const joinAll = (ids) => {
    const list = ids.map((i) => R.services.get(i)).sort((a, b) => !!a.made - !!b.made || b.ids.length - a.ids.length), to = list[0].id;
    change((e) => {
      for (const s of list.slice(1)) {
        for (const [k, v] of Object.entries(e.joined || {})) if (v === s.id) e.joined[k] = to;
        for (const [k, v] of Object.entries(e.moved || {})) if (v === s.id) e.moved[k] = to;
        if (s.made) delete e.made[s.id]; else (e.joined ||= {})[s.id] = to;
      }
    }, T(`${svcName(list[0])}에 합쳤습니다`, `Joined into ${svcName(list[0])}`));
  };
  const moveTo = (ids, to) => {
    let id = to;
    change((e) => {
      if (to === "new") { id = `new-${Date.now().toString(36)}`; (e.made ||= {})[id] = T("새 서비스", "New service"); }
      for (const i of ids) (e.moved ||= {})[i] = id;
    }, T(`리소스 ${ids.length}개를 옮겼습니다`, `Moved ${ids.length} resources`));
    if (to === "new") { go(id); S.edit = true; draw(); setTimeout(() => { const n = document.querySelector(".ag-name"); n?.focus(); n?.select(); }, 60); }
  };

  // ---- Address
  function put(push) {
    const u = new URL(location);
    ["scope", "service", "item", "view", "src", "dst", "node"].forEach((k) => u.searchParams.delete(k));
    if (S.path) { u.searchParams.set("view", "netpath"); if (S.src) u.searchParams.set("src", S.src); if (S.dst) u.searchParams.set("dst", S.dst); }
    else { if (S.service) u.searchParams.set("service", S.service); if (S.item) u.searchParams.set("item", S.item); }
    history[push ? "pushState" : "replaceState"](history.state, "", u);
  }
  /** The stored ID behind a link: a stored ID, an Azure resource ID, or a name that only one resource has. */
  function resolve(raw) {
    const id = raw.replace(/^arch:/, "");
    if (!id || g.at.has(id)) return id;
    const low = id.toLowerCase();
    if (g.at.has(low)) return low;
    const tail = /\/resourcegroups\/(.+)$/.exec(low)?.[1], hit = D.nodes.filter((n) => (tail ? n.id.endsWith(`/resource-group/${tail}`) : n.name.toLowerCase() === low));
    return hit.length === 1 ? hit[0].id : "";
  }
  function read() {
    const p = new URL(location).searchParams, sc = p.get("scope") || "", it = resolve(p.get("item") || p.get("node") || "");
    S.path = p.get("view") === "netpath"; S.src = p.get("src") || ""; S.dst = p.get("dst") || "";
    S.item = it;
    let s = p.get("service") || "";
    if (!s && S.item) s = homeOf(S.item);
    if (!s && sc.startsWith("rg:")) s = [...R.services.values()].find((x) => x.rgs.some((r) => r.split("/")[2] === sc.slice(3).toLowerCase()))?.id || "";
    if (!s && g.at.has(sc)) { s = homeOf(sc); if (type(sc) !== "resource-group") S.item = sc; }
    S.service = R.services.has(s) ? s : "";
  }
  const homeOf = (id) => R.of.get(id) || [...R.services.values()].find((s) => s.rgs.includes(agRg(id)))?.id || "";
  function go(service, item = "") { S.service = R.services.has(service) ? service : ""; S.item = item; S.path = false; S.picked.clear(); S.open.clear(); note = ""; put(true); draw(); }

  // ---- Canvas
  let cv;
  const world = () => cv.world(), calm = matchMedia("(prefers-reduced-motion: reduce)");
  const at = (e, x, y, w, h) => Object.assign(e.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px` });
  const put1 = (e, id) => { IX.set(id, e); e.dataset.key = id; return e; };
  /** Nothing chosen, no panel open. */
  let emptied = -1e9;
  function calmDown() {
    const panel = $("fdaiDrawerBackdrop"); if (panel && !panel.hidden && S.item) { emptied = performance.now(); $("fdaiDrawerClose")?.click(); }
    S.item = ""; if (!S.path) put(false); light("");
  }
  const canvas = () => P.canvas($("agCanvas"), {
    item: ".ag-c[data-id], .ag-s", frame: ".ag-f", lines: ".ag-lines",
    pointing: () => !S.item && !S.edit && !S.mark, onPoint: (e) => light(e?.dataset.id || "", !!e),
    onEmpty: calmDown, onEscape: () => !!S.item && (calmDown(), true),
  });

  // ---- Lines
  const svg = (t, a) => { const e = document.createElementNS(NS, t); for (const [k, v] of Object.entries(a)) e.setAttribute(k, v); return e; };
  const round = (pts) => pts.map(([x, y], i) => {
    if (!i) return `M${x} ${y}`;
    const n = pts[i + 1];
    if (!n) return `L${x} ${y}`;
    const p = pts[i - 1], r = Math.min(8, Math.hypot(x - p[0], y - p[1]) / 2, Math.hypot(n[0] - x, n[1] - y) / 2);
    const to = (q) => { const d = Math.hypot(q[0] - x, q[1] - y) || 1; return `${x + (q[0] - x) / d * r} ${y + (q[1] - y) / d * r}`; };
    return `L${to(p)}Q${x} ${y} ${to(n)}`;
  }).join("");
  let ruler;
  const wide = (text, font) => { ruler ||= document.createElement("canvas").getContext("2d"); ruler.font = `${font} ${getComputedStyle(world()).fontFamily}`; return Math.ceil(ruler.measureText(text).width); };
  function lineLayer(lines) {
    const s = svg("svg", { class: "ag-lines", width: view.w, height: view.h, "aria-hidden": "true" }), defs = svg("defs", {});
    for (const [k, c] of [["use", "var(--ag-line)"], ["inet", "var(--ag-inet)"], ["on", "var(--sig-live)"], ["peer", "var(--ag-net)"]]) {
      const m = svg("marker", { id: `ag-a-${k}`, viewBox: "0 0 8 8", refX: 7, refY: 4, markerWidth: k === "on" ? 5 : 6.5, markerHeight: k === "on" ? 5 : 6.5, orient: "auto-start-reverse" });
      m.append(svg("path", { d: "M0 .6 7.4 4 0 7.4z", fill: c })); defs.append(m);
    }
    s.append(defs);
    for (const l of lines) {
      const mk = l.kind === "inet" ? "inet" : l.kind === "peer" ? "peer" : "use";
      l.el = svg("path", { class: `l ${l.kind}`, d: round(l.pts), ...(l.kind === "none" ? {} : { "marker-end": `url(#ag-a-${mk})` }) });
      l.end = mk; s.append(l.el);
      if (l.text && l.at) { const t = svg("text", { x: l.at[0], y: l.at[1], "text-anchor": "middle", class: l.over ? "over" : "" }); t.textContent = l.text; s.append(t); }
    }
    return s;
  }
  const near = (id) => [...new Set((g.adj.get(id) || []).filter((l) => !isRole(l.id)).map((l) => l.id))];
  /** Shows every recorded link of one card, also those that the calm picture leaves out. */
  function light(id, soft) {
    const w = world(); w.classList.toggle("soft", !!soft);
    w.querySelectorAll(".sel,.near").forEach((e) => e.classList.remove("sel", "near"));
    w.querySelectorAll(".ag-lines path.x:not(.off)").forEach((e) => { e.classList.add("off"); setTimeout(() => e.remove(), calm.matches ? 0 : 160); });
    view?.lines.forEach((l) => { if (l.el) { l.el.classList.remove("on"); if (l.kind !== "none") l.el.setAttribute("marker-end", `url(#ag-a-${l.end})`); } });
    const card = id && (S.service ? view.placed.get(id) || id : id), me = card && find(card);
    w.classList.toggle("has-sel", !!me && !me.classList.contains("ag-f"));
    if (!me) return;
    me.classList.add("sel");
    const on = (l) => { l.el.classList.add("on"); l.el.setAttribute("marker-end", "url(#ag-a-on)"); };
    if (!S.service) { view.lines.forEach((l) => { if (l.from === card || l.to === card) { on(l); find(l.from === card ? l.to : l.from)?.classList.add("near"); } }); return; }
    const c = view.cards.find((x) => x.id === card), ids = c ? [...(c.stack || c.list || [card]), ...c.kids] : [card];
    const goals = new Set(ids.flatMap(near).map((x) => view.placed.get(x)).filter((x) => x && x !== card));
    const drawn = new Set();
    view.lines.forEach((l) => {
      if (l.from === card || l.to === card || ids.some((i) => l.apps?.includes(i))) { on(l); for (const x of [l.from, l.to]) if (x !== card) { drawn.add(x); goals.add(x); } }
    });
    // Behind a private endpoint stands its service: the way through the endpoint replaces a direct line.
    view.lines.forEach((l) => { if (l.kind === "pe" && drawn.has(l.from) && (goals.has(l.to) || type(card) === "network.private-endpoint")) { on(l); drawn.add(l.to); } });
    const layer = w.querySelector(".ag-lines"), box = (x) => view.cards.find((k) => k.id === x) || view.frames.find((k) => k.id === x);
    for (const x of goals) {
      const e = find(x), b = box(x), a = box(card);
      e?.classList.add("near");
      if (!e || !b || !a || drawn.has(x) || b.kind || a.kind) continue;
      const strip = (k) => k.identity || k.sheet;
      if (strip(a) !== strip(b) && (strip(a) || strip(b))) { // up to the strip of identities, between the lanes
        const [f, i] = strip(b) ? [a, b] : [b, a], x0 = f.x + f.w, y0 = f.y + f.h / 2, x1 = i.x + i.w / 2, y1 = i.y + i.h, gx = x0 + 26;
        layer.append(svg("path", { class: "l x on id", d: round([[x0, y0], [gx, y0], [gx, y1 + 9], [x1, y1 + 9], [x1, y1]]) }));
        continue;
      }
      const [p, q] = a.x <= b.x ? [a, b] : [b, a], y1 = p.y + p.h / 2, y2 = q.y + q.h / 2;
      const same = Math.abs(p.x - q.x) < 40;
      const x1 = p.x + p.w, x2 = same ? q.x + q.w : q.x, m = same ? 44 : Math.max(30, (x2 - x1) / 2);
      layer.append(svg("path", { class: "l x on", d: `M${x1} ${y1}C${x1 + m} ${y1} ${same ? x2 + m : x2 - m} ${y2} ${x2} ${y2}` }));
    }
  }
  let IX = new Map(), shown = null;
  const find = (id) => IX.get(id);

  // ---- The map of services
  const typeIcons = (ids, max = 7) => {
    const m = new Map();
    ids.filter((i) => !g.host.has(i)).forEach((i) => { const k = kindOf(i), o = m.get(k) || m.set(k, { id: i, n: 0 }).get(k); o.n += 1; });
    const b = el("span", "ag-ics"), all = [...m].sort((x, y) => y[1].n - x[1].n);
    all.slice(0, max).forEach(([kind, { id, n }]) => { const s = el("span", "", iconOf(id), n > 1 ? String(n) : ""); s.title = `${kind} ${n}`; b.append(s); });
    if (all.length > max) b.append(el("span", "", `+${all.length - max}`));
    return b;
  };
  function mapCard(s, x, y, w, h) {
    const c = btn(`ag-s ${s.kind}`, () => (S.edit && s.kind !== "auto" ? pick(s.id) : go(s.id)));
    at(c, x, y, w, h);
    const subs = [...new Set(s.ids.map((i) => i.split("/")[0]))];
    const where = s.kind === "auto" ? T("Azure와 정책이 만든 것", "Made by Azure and policies") : [subs.length === 1 ? subName(s.ids[0]) : T(`구독 ${subs.length}개`, `${subs.length} subscriptions`), region(s.ids)[0]].filter(Boolean).join(" · ");
    const sub = s.ids.length ? where : T("리소스 없음", "No resources");
    const cells = agCells(g, s.ids);
    let body;
    if (s.kind === "service") {
      const cell = (ids, ko, en) => { const t = [...new Set(ids.map((i) => (dbApp(i) ? "db" : type(i))))]; const src = ids.find((i) => t[0] === (dbApp(i) ? "db" : type(i))); return el("span", "c", el("span", "i", ...(ids.length ? [iconOf(src), ids.length > 1 ? String(ids.length) : ""] : ["–"])), el("small", "", T(ko, en))); };
      const apps = cells.app.filter((i) => !dbApp(i)), data = [...cells.app.filter(dbApp), ...cells.data];
      body = el("span", "ag-flow", cell(cells.entry, "진입점", "Entry"), el("span", "ar"), cell(apps, "앱", "Apps"), el("span", "ar"), cell(data, "데이터", "Data"));
    } else body = typeIcons(s.ids);
    const un = agUnknown(g, s.ids).size;
    c.append(el("span", "t", el("b", "", svcName(s)), el("small", "", sub)), body, el("span", "f", el("span", "", count(s.ids.length)),
      s.kind !== "auto" && cells.ips.length ? el("span", "ip", T(`공용 IP ${cells.ips.length}`, `Public IPs ${cells.ips.length}`)) : "", un ? el("span", "", T(`연결 확인 안 됨 ${un}`, `Links not known ${un}`)) : "",
      s.kind === "shared" && s.ids.filter((i) => type(i) === "network.vnet").length === 1 ? el("span", "", address(s.ids.find((i) => type(i) === "network.vnet"))) : ""));
    c.title = s.rgs.map((r) => rgName(r)).join("\n");
    c.dataset.id = s.id; put1(c, s.id);
    if (S.picked.has(s.id)) c.classList.add("picked");
    return c;
  }
  function links() { // recorded links between services, one line per pair
    const m = new Map();
    for (const [a, k, b] of D.links) {
      const x = R.of.get(a), y = R.of.get(b);
      if (!x || !y || x === y || isRole(a) || isRole(b)) continue;
      const key = [x, y].sort().join("|"), o = m.get(key) || m.set(key, { a: x, b: y, kinds: new Set() }).get(key);
      o.kinds.add(k === "peered_with" ? "peer" : /private-endpoint/.test(type(a) + type(b)) ? "pe" : "use");
    }
    return [...m.values()];
  }
  function drawMap() {
    const narrow = innerWidth <= 900, W = narrow ? Math.max(290, $("agCanvas").clientWidth - 24) : Math.max(1080, Math.min(1720, $("agCanvas").clientWidth - 40)), G = 22, H = 158, h = 118;
    const size = (s) => -s.ids.length, by = (a, b) => size(a) - size(b) || svcName(a).localeCompare(svcName(b));
    const svc = services("service").sort(by), shared = services("shared").sort(by), noapp = services("noapp").sort(by), auto = services("auto");
    const pairs = links().filter((l) => R.services.get(l.a) && R.services.get(l.b)), pos = new Map(), nodes = [], frames = [], taken = [];
    const beside = shared.length && !narrow, right = beside ? 300 : 0, gut = beside ? 96 : 0, inner = W - right - gut;
    const cols = Math.max(1, Math.floor((inner + G) / (300 + G))), w = (inner - (cols - 1) * G) / cols;
    const head = (t, n, x, y) => { const e = el("div", "ag-f sec", el("span", "h one", el("b", "", `${t} ${n}`))); at(e, x - 12, y, 300, 34); e.dataset.key = `head:${t}`; frames.push(e); taken.push({ x, y, w: wide(`${t} ${n}`, "700 15px"), h: 34 }); };
    const grid = (list, y, hh) => { list.forEach((s, i) => { const x = (i % cols) * (w + G), yy = y + Math.floor(i / cols) * (hh + G + 8); pos.set(s.id, { x, y: yy, w, h: hh, col: i % cols }); nodes.push(mapCard(s, x, yy, w, hh)); }); return y + Math.ceil(list.length / cols) * (hh + G + 8); };
    // Services that use the shared base stand next to it, so that their lines stay short.
    const partner = (s) => pairs.some((l) => (l.a === s.id && R.services.get(l.b).kind === "shared") || (l.b === s.id && R.services.get(l.a).kind === "shared"));
    const near = svc.filter(partner), far = svc.filter((s) => !partner(s)), order = [];
    while (near.length || far.length) order.push(((order.length + 1) % cols === 0 || !far.length) && near.length ? near.shift() : far.shift() || near.shift());
    let y = 0;
    const many = order.length > 12 && new Set(order.map((s) => s.ids[0]?.split("/")[0])).size > 1;
    if (many) {
      const bySub = new Map();
      order.forEach((s) => { const k = s.ids.length ? subName(s.ids[0]) : T("새 서비스", "New services"); (bySub.get(k) || bySub.set(k, []).get(k)).push(s); });
      for (const [k, list] of [...bySub].sort((a, b) => b[1].length - a[1].length)) { head(k, list.length, 0, y); y = grid(list, y + 38, H) + 16; }
    } else { head(T("서비스", "Services"), svc.length, 0, y); y = grid(order, 38, H) + 16; }
    let yr = 0;
    if (shared.length && narrow) { head(T("공용 기반", "Shared base"), shared.length, 0, y); y = grid(shared, y + 38, h) + 16; }
    if (beside) { head(T("공용 기반", "Shared base"), shared.length, W - right, 0); yr = 38; shared.forEach((s) => { pos.set(s.id, { x: W - right, y: yr, w: right, h, col: -1 }); nodes.push(mapCard(s, W - right, yr, right, h)); yr += h + 30; }); }
    if (noapp.length) { head(T("앱이 없는 묶음", "Groups without an app"), noapp.length, 0, y); y = grid(noapp, y + 38, h) + 16; }
    if (auto.length) { head(T("자동 생성", "Created automatically"), auto.reduce((n, s) => n + s.ids.length, 0), 0, y); y = grid(auto, y + 38, 96); }
    view = { w: W, h: Math.max(y, yr), lines: [], placed: new Map(), cards: [], frames: [] };
    let lane = 0;
    for (const l of narrow ? [] : pairs) {
      let a = pos.get(l.a), b = pos.get(l.b), from = l.a, to = l.b;
      if (!a || !b) continue;
      if (a.col === -1 || (b.col !== -1 && a.x > b.x)) { [a, b] = [b, a]; [from, to] = [to, from]; }
      const k = lane++ % 4, kind = l.kinds.has("peer") ? "peer" : "use";
      const text = (l.kinds.has("peer") ? ["peer"] : [...l.kinds]).map((x) => ({ peer: T("피어링", "Peering"), pe: "Private Link", use: T("사용", "Uses") })[x]).join(" · ");
      const long = wide(text, "11.5px");
      view.lines.push({ kind, from, to, text, wide: long, pts: agRoute(a, b, k, a.col === cols - 1, long) });
    }
    agNames(view.lines, [...pos.values(), ...taken], [], view);
    world().replaceChildren(...frames, lineLayer(view.lines), ...nodes);
  }

  // ---- One service as an architecture diagram
  function drawService() {
    const s = R.services.get(S.service), l = agLayout(g, s, S.open), primary = s.rgs[0];
    view = l;
    const W = world(), out = [], taken = [...l.cards];
    const tagOf = (id) => {
      const home = R.of.get(id);
      if (home && home !== s.id) return T(`다른 묶음 · ${svcName(R.services.get(home))}`, `Other group: ${svcName(R.services.get(home))}`);
      return primary && s.id !== "auto" && agRg(id) !== primary && !g.vnetOf.has(id) ? rgName(id) : "";
    };
    for (const f of l.frames) {
      const e = el("div", `ag-f ${f.kind}${f.foreign ? " foreign" : ""}${f.empty ? " empty" : ""}`);
      at(e, f.x, f.y, f.w, f.h);
      let title, sub = "", ic;
      if (f.kind === "service") {
        title = s.rgs.length ? `${T("리소스 그룹", "Resource group")} ${rgName(s.rgs[0])}` : svcName(s); ic = icon("resource-group");
        sub = [region(s.ids)[0], s.rgs.length > 1 ? T(`외 ${s.rgs.length - 1}개 그룹의 리소스 포함`, `with resources of ${s.rgs.length - 1} more groups`) : ""].filter(Boolean).join(" · ");
        if (s.id === "auto") { title = svcName(s); sub = T(`리소스 그룹 ${s.rgs.length}개`, `${s.rgs.length} resource groups`); }
      } else if (f.kind === "ids") { title = T("관리 ID", "Managed identities"); ic = icon("managed-identity"); }
      else {
        title = f.kind === "env" ? kindOf(f.id) : name(f.id); ic = iconOf(f.id);
        sub = f.kind === "env" ? [name(f.id), address(f.id)].filter(Boolean).join(" · ") : f.kind === "vnet" ? [kindName("network.vnet"), address(f.id), tagOf(f.id) || (agRg(f.id) !== primary ? rgName(f.id) : "")].filter(Boolean).join(" · ") : [f.empty ? T("비어 있는 서브넷", "Empty subnet") : T("서브넷", "Subnet"), address(f.id)].join(" · ");
      }
      const h = f.id ? btn("h", () => show(f.id, h)) : el("div", "h");
      if (!sub) h.classList.add("one");
      h.append(ic, el("b", "", title), sub ? el("small", "", sub) : ""); h.title = [title, sub, f.id && net(f.id).length > 1 ? net(f.id).join("\n") : ""].filter(Boolean).join("\n"); e.append(h);
      taken.push({ x: f.x + 12, y: f.y + 9, w: Math.min(f.w - 24, 28 + Math.max(wide(title, "700 13px"), wide(sub, "11.5px"))), h: 36 });
      if (f.kind === "subnet" && !/^gatewaysubnet$/i.test(name(f.id))) {
        const b = f.nsg ? btn("ag-nsg", () => show(f.nsg, b), icon("network.nsg"), "NSG") : el("span", "ag-nsg", T("NSG 없음", "No NSG"));
        taken.push({ x: f.x + f.w - 90, y: f.y + 10, w: 82, h: 20 });
        if (f.nsg) { b.title = name(f.nsg); IX.set(f.nsg, b); }
        e.append(b);
      }
      if (f.id) put1(e, f.id); else e.dataset.key = f.kind;
      out.push(e);
    }
    const LABEL = { private: [T("공용 IP 없음", "No public IP")], vpn: ["VPN"], public: [T("공용 IP", "Public IP")], peering: [T("VNet 피어링", "VNet peering")] };
    for (const x of l.lines) if (x.label) { x.text = LABEL[x.label][0]; x.wide = wide(x.text, "11.5px"); }
    agNames(l.lines, taken, l.frames, view);
    out.push(lineLayer(l.lines));
    for (const c of l.cards) out.push(cardOf(c, s, tagOf));
    W.replaceChildren(...out);
  }
  const APPISH = (t) => AG_APP.test(t);
  function cardOf(c, s, tagOf) {
    const place = (e) => { at(e, c.x, c.y, c.w, c.h); return put1(e, c.id); };
    if (c.user) {
      const t = { internet: ["인터넷 사용자", "Internet users", ""], private: ["사설망 사용자", "Private network users", ""], vpn: ["VPN 사용자", "VPN users", ""] }[c.user];
      return place(el("div", "ag-c user", img("/azure-icons/users.svg"), el("b", "", T(t[0], t[1]))));
    }
    if (c.close) return place(btn("ag-c close", () => { S.open.delete(c.close); draw(true); }, T("접기", "Show less")));
    if (c.internet) return place(el("div", "ag-c ghost", icon("internet"), el("b", "", T("인터넷", "Internet")), el("small", "", T("나가는 통신", "Outbound traffic"))));
    if (c.ghost) return place(el("div", "ag-c ghost flag", icon(""), el("b", "", T(...WHY.target)), el("small", "", T("Private Endpoint가 가리키는 곳", "Where the endpoint leads"))));
    if (c.stack) {
      const t = type(c.stack[0]), same = c.stack.every((i) => kindOf(i) === kindOf(c.stack[0]));
      const b = btn("ag-c stack", () => { if (S.edit) return pick(...c.stack); if (c.sheet) return showList(c.stack, b); S.open.add(c.id); draw(true); cv.reveal(find(c.stack[0])); }, iconOf(c.stack[0]),
        el("b", "", c.sheet ? T(`관리 ID ${c.stack.length}개 더 보기`, `${c.stack.length} more identities`) : `${same ? kindOf(c.stack[0]) : c.stack.every((i) => type(i) === t) ? kindName(t) : T("리소스", "Resources")} ${T(`${c.stack.length}대`, `× ${c.stack.length}`)}`), el("small", "", c.sheet ? name(c.stack[0]) + " …" : T("눌러서 모두 펼치기", "Click to show all")));
      return finish(b, c.stack);
    }
    if (c.list) {
      const t = type(c.list[0]), dns = /dns/.test(t), logs = /log|insight|collection/.test(t);
      const b = btn("ag-c list", () => (S.edit ? pick(...c.list) : c.list.length === 1 ? show(c.list[0], b) : showList(c.list, b)), icon(t), el("b", "", dns ? T("Private DNS 영역", "Private DNS zones") : logs ? T("로그 · 모니터링", "Logs and monitoring") : T("그 밖의 리소스", "Other resources")),
        ...c.list.slice(0, c.max).map((i) => el("small", "", name(i))), c.list.length > c.max ? el("small", "", T(`외 ${c.list.length - c.max}개`, `and ${c.list.length - c.max} more`)) : "");
      return finish(b, c.list);
    }
    const t = type(c.id), app = APPISH(t) || c.identity;
    const where = address(c.id);
    const title = app ? name(c.id) : t === "network.vnet" ? name(c.id) : kindOf(c.id);
    const plain = app ? (dbApp(c.id) ? T("PostgreSQL · 컨테이너 앱", "PostgreSQL in a container app") : c.identity ? usedBy(c.id) : kindOf(c.id)) : t === "network.vnet" ? T("피어링된 네트워크", "Peered network") : name(c.id);
    const open = g.at.get(c.id).open_to_internet === true && T("인터넷에 열림", "Open to the internet");
    const extra = c.flag || open ? el("small", "un", [where, c.flag && T(...WHY[c.flag]), open].filter(Boolean).join(" · ")) : where ? el("small", "ad", where) : "";
    const b = btn(`ag-c${c.flag ? " flag" : ""}${c.tall ? " tall" : ""}`, () => {
      if (S.edit && R.of.get(c.id) === s.id) return pick(c.id);
      if (t === "network.vnet" && c.foreign && !S.edit) { const h = homeOf(c.id); if (h && h !== s.id) return go(h, c.id); }
      show(c.id, b);
    }, iconOf(c.id), el("b", "", title), el("small", "", plain), extra);
    const tag = t === "network.vnet" ? "" : tagOf(c.id);
    if (tag) { b.append(el("span", "ag-tag", T("다른 그룹", "Other group"))); }
    b.title = [name(c.id), kindOf(c.id), where, tag && T(`리소스 그룹 ${tag}`, `Resource group ${tag}`)].filter(Boolean).join("\n");
    return finish(b, R.of.get(c.id) === s.id ? [c.id] : []);
    function finish(e, ids) {
      e.dataset.id = c.id;
      if (S.edit && ids.length) { e.classList.add("pickable"); const on = ids.every((i) => S.picked.has(i)); e.classList.toggle("picked", on); e.setAttribute("aria-pressed", String(on)); }
      return place(e);
    }
  }
  const usedBy = (id) => { const a = g.near(id, (t) => APPISH(t)); return a.length ? T(`${name(a[0])}${a.length > 1 ? ` 외 ${a.length - 1}개` : ""}가 사용`, `Used by ${name(a[0])}${a.length > 1 ? ` and ${a.length - 1} more` : ""}`) : T("쓰는 앱 기록 없음", "No app on record"); };

  // ---- Correcting the groups
  function pick(...ids) {
    const all = ids.every((i) => S.picked.has(i));
    ids.forEach((i) => (all ? S.picked.delete(i) : S.picked.add(i)));
    note = ""; paintPicked(); bar();
  }
  const paintPicked = () => IX.forEach((e, k) => { if (!e.matches(".pickable,.ag-s")) return; const c = view.cards.find((x) => x.id === k), on = (c?.stack || c?.list || [k]).every((i) => S.picked.has(i)); e.classList.toggle("picked", on); e.setAttribute("aria-pressed", String(on)); });
  const withKids = (ids) => { const s = R.services.get(S.service); const set = new Set(ids); s.ids.forEach((i) => { if (set.has(g.root(i))) set.add(i); }); return [...set]; };
  function bar() {
    const b = $("agBar"); b.hidden = !S.edit || S.path;
    if (b.hidden) return;
    const n = S.picked.size, out = [], keep = document.activeElement?.closest("#agBar") ? document.activeElement.dataset.k : "";
    const sel = (label, opts, f) => { const x = el("select", "cs-input cs-select"); x.setAttribute("aria-label", label); x.append(new Option(label, "")); opts.forEach(([v, t]) => x.append(new Option(t, v))); x.onchange = () => x.value && f(x.value); return x; };
    if (S.service) {
      const s = R.services.get(S.service);
      out.push(el("span", "", n ? T(`${n}개 선택`, `${n} selected`) : note || T("옮길 리소스를 고르세요", "Pick the resources to move")));
      if (s.rgs.length > 1 && !n) out.push(sel(T("리소스 그룹으로 고르기", "Pick by resource group"), s.rgs.map((r) => [r, rgName(r)]), (r) => { S.picked = new Set(s.ids.filter((i) => agRg(i) === r && !g.host.has(i))); paintPicked(); bar(); }));
      if (n) out.push(sel(T("옮길 곳", "Move to"), [["new", T("+ 새 서비스", "+ New service")], ...services().filter((x) => x.id !== S.service && x.id !== "auto").sort((a, c) => svcName(a).localeCompare(svcName(c))).map((x) => [x.id, svcName(x)])], (v) => moveTo(withKids(S.picked), v)));
    } else {
      out.push(el("span", "", n ? T(`${n}개 선택`, `${n} selected`) : note || T("이름을 바꾸거나 합칠 묶음을 고르세요", "Pick groups to rename or join")));
      if (n === 1) { const id = [...S.picked][0], i = el("input", "cs-input"); i.value = svcName(R.services.get(id)); i.maxLength = 60; i.setAttribute("aria-label", T("이름", "Name")); i.onchange = () => i.value.trim() && rename(id, i.value.trim()); out.push(i); }
      if (n > 1) out.push(btn("cs-btn cs-btn-sm cs-btn-primary", () => joinAll([...S.picked]), T("하나로 합치기", "Join into one")));
      if (n) out.push(sel(T("구분 바꾸기", "Change kind"), SORT.slice(0, 3).map(([k, a, c]) => [k, T(a, c)]), (k) => { const ids = [...S.picked]; change((e) => ids.forEach((i) => { (e.kinds ||= {})[i] = k; }), T("구분을 바꿨습니다", "Kind changed")); }));
    }
    out.push(el("span", "sp"));
    const u = btn("cs-btn cs-btn-sm", undo, T("실행 취소", "Undo")); u.disabled = !past.length; out.push(u);
    if (Object.values(E).some((v) => Object.keys(v).length)) out.push(btn("cs-btn cs-btn-sm", () => change((e) => { for (const k of Object.keys(e)) delete e[k]; }, T("자동으로 묶은 상태로 돌아갔습니다", "Back to the automatic groups")), T("모두 자동으로", "Reset all")));
    out.push(btn("cs-btn cs-btn-sm cs-btn-primary", () => { S.edit = false; S.picked.clear(); note = ""; draw(true); }, T("마침", "Done")));
    b.replaceChildren(...out); b.setAttribute("role", "status");
    if (keep) b.querySelector(`[data-k="${keep}"]`)?.focus();
  }

  // ---- Details
  const word = (me, l) => {
    const o = type(l.id), m = type(me);
    if (l.kind === "contains") return l.out ? T("안에 있음", "Inside this") : T("들어 있는 곳", "Contains this");
    if (l.kind === "peered_with") return T("피어링", "Peering");
    if (l.kind === "routes_to") return l.out ? T("보내는 곳", "Routes to") : T("보내 오는 곳", "Routes here");
    if (l.kind === "emits_to") return T("기록을 보냄", "Sends logs");
    if (o === "network.subnet") return T("들어 있는 서브넷", "Its subnet");
    if (l.kind === "depends_on") return l.out ? T("이 리소스가 사용", "Used by this") : T("이 리소스를 사용", "Uses this");
    if (/private-endpoint/.test(m + o)) return "Private Link";
    return T("연결됨", "Attached");
  };
  const row = (id, sub) => ({ name: name(id), type: type(id), ref: id, sub, onOpen: () => show(id, document.activeElement) });
  function show(id, trigger) {
    if (type(id) === "resource-group") return go(homeOf(id));
    const home = homeOf(id);
    if (!S.service || !view.placed.has(id)) { if (home) go(home, id); }
    // The panel writes itself into the address. Behind it stays the picture without a choice, for the way back.
    S.item = ""; put(false); S.item = id; light(id);
    const m = new Map();
    (g.adj.get(id) || []).filter((l) => !isRole(l.id) && l.id !== id).forEach((l) => { const o = m.get(l.id) || m.set(l.id, new Set()).get(l.id); o.add(word(id, l)); });
    const t = type(id), sn = t === "network.subnet" ? "" : g.subnetOf.get(id) || g.near(id, (x) => x === "compute.container-app-environment").map((e) => g.subnetOf.get(e))[0], v = t === "network.vnet" ? "" : g.vnetOf.get(sn || id);
    const own = parts(id).slice(1), at = ips(id), range = RANGE.test(t);
    const s = R.services.get(home), un = s && agUnknown(g, s.ids).get(id), order = (i) => (/subnet|vnet/.test(type(i)) ? 0 : g.host.has(i) ? 2 : type(i) === "resource-group" ? 3 : 1);
    const list = [...m].filter(([i]) => !own.includes(i)).sort((a, b) => order(a[0]) - order(b[0]) || name(a[0]).localeCompare(name(b[0])));
    const close = () => $("fdaiDrawerClose")?.click();
    const identity = /managed-identity/.test(t), rights = window.FdaiRights;
    P.drawer.open({
      pending: rights.pending(identity), load: async () => ({ sections: await rights.sections(id, { identity }) }),
      id: `arch:${id}`, title: name(id), badge: { text: kindOf(id), tone: "neutral" },
      summary: [s ? T(`${svcName(s)} 묶음에 속합니다.`, `Belongs to ${svcName(s)}.`) : "", list.length ? T(`기록된 연결은 ${list.length}개입니다.`, `It has ${list.length} recorded links.`) : T("기록된 연결은 없습니다.", "No link is recorded."), un ? `${T(...WHY[un])}: ${T("Azure 설정에서 읽은 연결이 없습니다.", "the Azure settings that were read name none.")}` : ""].filter(Boolean).join(" "),
      targets: [{ name: name(id), type: t, ref: id }],
      facts: [
        [T("서비스", "Service"), s ? svcName(s) : null, T("기록 없음", "Not recorded")],
        [T("위치", "Region"), g.at.get(id).location && g.at.get(id).location !== "global" ? window.FdaiParts.region(g.at.get(id).location) : null, T("지역 구분이 없는 리소스입니다", "Not tied to a region")],
        [T("가상 네트워크", "Virtual network"), v ? name(v) : null, t === "network.vnet" ? T("이 리소스입니다", "This resource") : T("네트워크에 속한 기록이 없습니다", "Nothing places it in a network")],
        [T("서브넷", "Subnet"), sn ? name(sn) : null, t === "network.subnet" ? T("이 리소스입니다", "This resource") : T("서브넷에 속한 기록이 없습니다", "Nothing places it in a subnet")],
        ...(range ? [[T("주소 범위 (CIDR)", "Address range (CIDR)"), net(id).join(", ") || null, T("Azure에서 읽은 주소 범위가 없습니다", "No range was read from Azure")]] : [
          ...(at.priv.length || ADDRESSED.test(t) && !/public-ip|nat-gateway/.test(t) ? [[T("사설 IP", "Private IP"), at.priv.join(", ") || null, T("Azure에서 읽은 사설 IP가 없습니다", "No private address was read from Azure")]] : []),
          [T("공용 IP", "Public IP"), at.pub.length ? at.pub.map((i) => [net(i).join(", ") || T("주소 확인 안 됨", "Address not known"), i === id ? "" : `(${name(i)})`].filter(Boolean).join(" ")).join(", ") : null, T("붙은 공용 IP가 없습니다", "None attached")],
        ]),
        ...(typeof g.at.get(id).open_to_internet === "boolean" ? [[T("인터넷 접근", "Internet access"), g.at.get(id).open_to_internet ? T("모든 인터넷 주소에서 접속할 수 있습니다", "Any internet address can connect") : T("모든 주소에 열려 있지는 않습니다", "Not open to every address")]] : []),
        [T("기록된 연결", "Recorded links"), T(`${list.length}개`, String(list.length))],
      ],
      sections: [
        { title: T("연결된 리소스", "Linked resources"), count: T(`${list.length}개`, String(list.length)), empty: T("기록된 연결이 없습니다.", "No link is recorded."), list: list.map(([i, k]) => row(i, [kindOf(i), [...k].join(", "), address(i)].filter(Boolean).join(" · "))) },
        ...(own.length ? [{ title: T("딸린 리소스", "Its parts"), count: T(`${own.length}개`, String(own.length)), list: own.map((i) => row(i, [kindOf(i), address(i)].filter(Boolean).join(" · "))) }] : []),
      ],
      next: { text: T("할 일은 없습니다.", "Nothing needs to be done."), links: [{ label: T("온톨로지에서 관계 보기", "See relations in the ontology"), href: `/governance/ontology?item=${encodeURIComponent(id)}` }, { label: T("변경 영향 분석에서 보기", "Open in change impact"), href: `/governance/blast-radius?item=${encodeURIComponent(id)}` }] },
      foot: el("div", "fp-toolbar",
        btn("cs-btn cs-btn-sm", () => { S.src = id; S.dst = ""; S.path = true; put(true); draw(); close(); setTimeout(() => $("agDst")?.focus(), 50); }, T("여기서 연결 경로 찾기", "Find a path from here")),
        btn("cs-btn cs-btn-sm", () => { const r = g.root(id); close(); S.edit = true; S.item = ""; S.picked = new Set([r]); draw(true); setTimeout(() => $("agBar").querySelector("select")?.focus(), 60); }, T("소속 옮기기", "Move to another group"))),
      refs: [[T("리소스 ID", "Resource ID"), id]],
      ask: T(`시스템 구성도의 '${name(id)}'(${kindOf(id)})에 연결된 리소스와, 이 리소스가 멈추면 영향을 받는 곳을 알려줘.`, `What is connected to '${name(id)}' (${kindOf(id)}) on the system map, and what is affected if it stops?`),
    }, trigger || document.body);
    cv.reveal(find(view.placed.get(id)));
  }
  function showList(ids, trigger) {
    const t = type(ids[0]);
    P.drawer.open({ id: `arch-list:${S.service}:${t}`, title: T(`${kindName(t)} ${ids.length}개`, `${kindName(t)} (${ids.length})`), badge: { text: svcName(R.services.get(S.service)), tone: "neutral" }, summary: T(`이 묶음에 있는 ${ids.length}개입니다.`, `${ids.length} in this group.`), next: null, facts: [], sections: [{ title: T("목록", "List"), count: T(`${ids.length}개`, String(ids.length)), list: ids.map((i) => row(i, [kindOf(i), address(i)].filter(Boolean).join(" · "))) }] }, trigger || document.body);
  }

  // ---- Search
  function search(q) {
    const w = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (!w.length) return [];
    const hit = (text) => w.every((x) => text.toLowerCase().includes(x));
    const s = services().filter((x) => hit([svcName(x), ...x.rgs.map(rgName)].join(" "))).map((x) => ({ s: x }));
    const n = D.nodes.filter((x) => R.of.has(x.id) && subOk(x.id) && hit([x.name, x.resource_type, kindOf(x.id), rgName(x.id), x.location, ...(x.net || [])].join(" ")));
    n.sort((a, b) => b.name.toLowerCase().startsWith(w[0]) - a.name.toLowerCase().startsWith(w[0]) || g.host.has(a.id) - g.host.has(b.id) || a.name.localeCompare(b.name));
    return [...s, ...n.map((x) => ({ id: x.id }))];
  }
  const hitRow = (h, f) => (h.s ? btn("ag-pl", f, icon("resource-group"), el("b", "", svcName(h.s)), el("small", "", `${T(...SORT.find(([k]) => k === h.s.kind).slice(1))} · ${count(h.s.ids.length)}`))
    : btn("ag-pl", f, iconOf(h.id), el("b", "", name(h.id)), el("small", "", [kindOf(h.id), address(h.id), svcName(R.services.get(homeOf(h.id)))].filter(Boolean).join(" · "))));
  function combo(inp, box, rows, choose) {
    const fill = () => { const r = rows(inp.value); box.replaceChildren(...r.slice(0, 60).map((h) => { const b = hitRow(h, () => { box.hidden = true; choose(h); }); b.onmousedown = (e) => e.preventDefault(); return b; }), ...(r.length ? r.length > 60 ? [el("p", "ag-empty", T("검색어를 더 넣어 줄이세요.", "Type more to narrow this down."))] : [] : [el("p", "ag-empty", T("일치하는 항목이 없습니다.", "Nothing matches."))])); box.hidden = !inp.value && !r.length; inp.setAttribute("aria-expanded", String(!box.hidden)); };
    inp.onfocus = () => { inp.select(); if (inp.value || inp.dataset.all) fill(); }; inp.oninput = fill;
    inp.onblur = () => setTimeout(() => { if (!box.contains(document.activeElement)) { box.hidden = true; inp.setAttribute("aria-expanded", "false"); } }, 120);
    inp.onkeydown = (e) => { if (e.key === "Enter") box.querySelector("button")?.click(); if (e.key === "ArrowDown") { e.preventDefault(); box.querySelector("button")?.focus(); } if (e.key === "Escape") box.hidden = true; };
    box.onkeydown = (e) => { const a = document.activeElement; if (e.key === "ArrowDown") { e.preventDefault(); a.nextElementSibling?.focus?.(); } if (e.key === "ArrowUp") { e.preventDefault(); (a.previousElementSibling || inp).focus(); } if (e.key === "Escape") { box.hidden = true; inp.focus(); } };
  }

  // ---- Path between two resources
  const SKIP = /identity|log-workspace|nsg|dns|route-table|application-insights/, NEVER = /^(resource-group|subscription|authorization)/;
  function route(a, b) {
    const prev = new Map([[a, null]]), q = [a];
    while (q.length) { const x = q.shift(); if (x === b) break; if (x !== a && SKIP.test(type(x))) continue; (g.adj.get(x) || []).forEach((l) => { if (prev.has(l.id) || NEVER.test(type(l.id))) return; prev.set(l.id, { x, l }); q.push(l.id); }); }
    if (!prev.has(b)) return null;
    const w = []; let c = b; while (c) { const p = prev.get(c); w.unshift({ id: c, l: p?.l }); c = p?.x; } return w;
  }
  const step = (a, l) => (/private-endpoint/.test(type(a) + type(l.id)) ? "Private Link" : { contains: T("포함", "contains"), peered_with: T("VNet 피어링", "VNet peering"), depends_on: T("사용", "uses"), routes_to: T("경로", "routes") }[l.kind] || T("붙어 있음", "attached"));
  function drawPath() {
    const h = $("agPath");
    const picker = (id, label, key) => {
      const i = el("input", "cs-input"), box = el("div", "ag-sug"); i.type = "search"; i.id = id; i.autocomplete = "off"; i.placeholder = T("이름이나 유형으로 검색", "Search by name or type"); i.value = S[key] ? name(S[key]) : ""; i.dataset.all = "1"; box.hidden = true;
      const base = () => D.nodes.filter((n) => R.of.has(n.id) && subOk(n.id) && !g.host.has(n.id) && /^compute\.(vm|container-app|function|web-app)$|gateway|postgres/.test(n.resource_type)).map((n) => ({ id: n.id }));
      combo(i, box, (q) => (q && !(S[key] && q === name(S[key])) ? search(q).filter((x) => x.id) : base()), (x) => { S[key] = x.id; put(false); drawPath(); if (key === "src" && !S.dst) $("agDst").focus(); });
      return el("label", "", label, i, box);
    };
    h.replaceChildren(el("div", "ag-pick", picker("agSrc", T("출발 리소스", "From"), "src"), btn("cs-btn", () => { [S.src, S.dst] = [S.dst, S.src]; put(false); drawPath(); }, T("서로 바꾸기", "Swap")), picker("agDst", T("도착 리소스", "To"), "dst")));
    if (!g.at.has(S.src) || !g.at.has(S.dst)) return h.append(el("p", "ag-tip", T("두 리소스를 고르면 사이에 있는 연결을 순서대로 보여 줍니다.", "Pick two resources to see the connections between them in order.")));
    const w = S.src === S.dst ? null : route(S.src, S.dst);
    if (!w) return h.append(P.state("empty", { title: S.src === S.dst ? T("같은 리소스입니다", "Both are the same resource") : T("이어지는 연결 기록이 없습니다", "No recorded connection links them"), text: S.src === S.dst ? "" : T("실제 통신이 막혀 있다는 뜻은 아닙니다.", "This does not prove that traffic is blocked.") }));
    const ol = el("ol", "ag-way");
    w.forEach((s, i) => { if (i) ol.append(el("li", "st", step(w[i - 1].id, s.l))); const b = hitRow({ id: s.id }, () => { go(homeOf(s.id), s.id); show(s.id, document.body); }); ol.append(el("li", "", b)); });
    h.append(el("p", "ag-tip", T(`기록된 연결 ${w.length - 1}개로 이어집니다. NSG 규칙이 통신을 허용하는지는 확인하지 않았습니다.`, `Linked through ${w.length - 1} recorded connections. Whether NSG rules allow the traffic was not checked.`)), ol);
  }

  // ---- Frame of the screen
  const MARK = {
    pip: ["공용 IP", "Public IPs", (i) => type(i) === "network.public-ip"],
    pe: ["Private Endpoint", "Private endpoints", (i) => type(i) === "network.private-endpoint"],
    nonsg: ["NSG 없는 서브넷", "Subnets without NSG", (i) => type(i) === "network.subnet" && !g.nsg.has(i) && !/^(gatewaysubnet|azurefirewall|azurebastion|routeserver)/i.test(name(i))],
    open: ["인터넷에 열림", "Open to the internet", (i) => g.at.get(i).open_to_internet === true],
    unknown: ["연결 확인 안 됨", "Links not known", (i, s) => s.un.has(i)],
  };
  const marked = (k) => { const out = []; for (const s of S.service ? [R.services.get(S.service)] : services()) { if (s.kind === "auto") continue; s.un = agUnknown(g, s.ids); for (const i of s.ids) if (MARK[k][2](i, s)) out.push(i); } return out; };
  function paintMark() {
    world().classList.toggle("has-mark", !!S.mark); IX.forEach((e) => e.classList.remove("mark"));
    const on = S.mark ? new Set(marked(S.mark).map((i) => find(S.service ? view.placed.get(i) : R.of.get(i))).filter(Boolean)) : new Set();
    on.forEach((e) => e.classList.add("mark"));
    const lead = $("agMarks").querySelector(".ag-lead"); if (lead) lead.toggleAttribute("data-on", !!S.mark), lead.textContent = S.mark ? T(`카드 ${on.size}개에 표시`, on.size === 1 ? "Shown on 1 card" : `Shown on ${on.size} cards`) : T("강조 표시", "Highlight");
  }
  function marks() {
    const h = $("agMarks"); h.hidden = S.path; if (S.path) return;
    const items = Object.keys(MARK).map((k) => ({ key: k, label: T(MARK[k][0], MARK[k][1]), count: marked(k).length })).filter((i) => i.count || i.key === S.mark);
    const bar = P.chips({ label: T("강조해서 보기", "Highlight"), items, active: S.mark, onChange: (k) => { S.mark = S.mark === k ? "" : k; if (!S.mark) bar.querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", "false")); S.item = ""; light(""); paintMark(); cv.reveal(world().querySelector(".mark")); } });
    const key = el("div", "ag-key"), used = new Set(view.lines.map((l) => l.kind));
    const line = (c, ko, en) => { const s = svg("svg", { class: "ag-lines-key", viewBox: "0 0 26 8" }); const p = svg("path", { d: "M0 4H26", fill: "none", "stroke-width": 2, stroke: c[0], "stroke-dasharray": c[1] }); s.append(p); key.append(el("span", "", s, T(ko, en))); };
    if (["use", "pe", "in", "out"].some((k) => used.has(k))) line(["var(--ag-line)", ""], "기록된 연결", "Recorded link");
    if (used.has("inet")) line(["var(--ag-inet)", "6 4"], "인터넷", "Internet");
    if (used.has("peer")) line(["var(--ag-net)", "7 4"], "VNet 피어링", "VNet peering");
    h.replaceChildren(...(items.length ? [el("span", "ag-lead", T("강조 표시", "Highlight")), bar] : []), key);
  }
  function head() {
    const c = $("agCrumb"), s = R.services.get(S.service);
    if (S.path) c.replaceChildren(btn("up", () => { S.path = false; put(true); draw(); }, s ? svcName(s) : T("서비스 지도", "Service map")), "›", " ", T("두 리소스의 연결 경로", "Path between two resources"));
    else if (!s) c.replaceChildren(T("서비스 지도", "Service map"), el("small", "", T(`서비스 ${services("service").length}개 · 리소스 ${services().reduce((n, x) => n + x.ids.length, 0)}개(딸린 항목 포함)${D.as_of ? ` · ${hTimestamp(D.as_of)} 기준` : ""}`, `${services("service").length} services · ${services().reduce((n, x) => n + x.ids.length, 0)} resources with their parts${D.as_of ? ` · as of ${hTimestamp(D.as_of)}` : ""}`)));
    else {
      const i = el("input", "ag-name"); i.value = svcName(s); i.maxLength = 60; i.readOnly = !D.may_change; i.size = Math.max(8, svcName(s).length); i.setAttribute("aria-label", T("서비스 이름", "Service name")); if (D.may_change) i.title = T("눌러서 이름 바꾸기", "Click to rename");
      i.onkeydown = (e) => { if (e.key === "Enter") i.blur(); if (e.key === "Escape") { i.value = svcName(s); i.blur(); } }; i.onblur = () => { const v = i.value.trim(); if (v && v !== svcName(s)) rename(s.id, v); else i.value = svcName(s); };
      c.replaceChildren(btn("up", () => go(""), T("서비스 지도", "Service map")), "›", i, el("small", "", [T(...SORT.find(([k]) => k === s.kind).slice(1)), count(s.ids.length), [...new Set(s.ids.map(subName))].slice(0, 2).join(", ")].filter(Boolean).join(" · ")));
    }
    const f = $("agFind"); f.placeholder = T("이름, IP, 주소 범위 검색", "Search names, IPs, ranges"); f.setAttribute("aria-label", f.placeholder);
    const e = btn(`cs-btn cs-btn-sm${S.edit ? " is-active" : ""}`, () => { S.edit = !S.edit; S.item = ""; S.picked.clear(); note = ""; draw(true); }, T("묶음 고치기", "Correct groups")); e.setAttribute("aria-pressed", String(S.edit));
    const p = btn("cs-btn cs-btn-sm", () => { S.path = !S.path; S.edit = false; put(true); draw(); }, S.path ? T("구성도로 돌아가기", "Back to the map") : T("연결 경로 찾기", "Find a path"));
    const m = el("details", "gov-filter-popover", el("summary", "", T("더 보기", "More")));
    const copy = (b, t) => navigator.clipboard?.writeText(t).then(() => { const o = b.textContent; b.textContent = T("복사했습니다", "Copied"); setTimeout(() => { b.textContent = o; }, 1400); });
    const rows = () => (s ? s.ids : services().flatMap((x) => x.ids)).map((i) => `- ${name(i)} (${kindOf(i)}): ${svcName(R.services.get(R.of.get(i)))}, ${rgName(i)}`).join("\n");
    const b1 = btn("cs-btn cs-btn-sm", () => copy(b1, rows()), T("리소스 목록 복사", "Copy the resource list"));
    m.append(el("div", "gov-filter-popover-menu", b1));
    $("agTools").replaceChildren(...(S.path ? [p] : [D.may_change && e, p, m].filter(Boolean)));
    $("agZoom").replaceChildren(cv.buttons());
  }
  let drawn = "";
  const frameOf = () => [document.documentElement.lang, subSel(), $("agCanvas").clientWidth].join("|");
  function draw(stay) {
    $("agCanvas").setAttribute("aria-label", T("시스템 구성도 그림. 화살표로 움직이고 + - 0으로 크기를 바꿉니다.", "System map picture. Arrow keys move it, + - 0 change its size."));
    $("agStage").hidden = S.path; $("agPath").hidden = !S.path; head(); bar();
    if (S.path) { marks(); return drawPath(); }
    const other = shown !== null && shown !== S.service, deeper = !shown && !!S.service, from = shown;
    const enter = other ? cv.swap(deeper ? find(S.service) : null) : null, before = !other && shown !== null ? cv.places() : null;
    IX = new Map(); world().className = `fp-canvas-world${S.edit ? " edit" : ""}`;
    if (S.service) drawService(); else drawMap();
    cv.size(view.w, view.h);
    drawn = frameOf();
    if (S.mark && !marked(S.mark).length) S.mark = "";
    marks(); paintMark(); if (!stay || other) cv.fit({ top: true, ms: before ? 85 : 0 });
    if (S.item && S.service) { light(S.item); cv.reveal(find(view.placed.get(S.item)), before ? 85 : 0); }
    shown = S.service; enter?.({ deeper, at: deeper ? null : find(from) }); if (before) cv.settle(before);
  }
  const active = () => activeGovernancePanelId() === PANEL;
  const status = (state) => { panelStates.set(PANEL, state); updateLiveStatusBadge(PANEL, state, "postgres-direct"); };
  /** Once, with the first answer. Later answers only change what is on the canvas. */
  function build() {
    const c = $("agCanvas");
    cv = canvas();
    combo($("agFind"), $("agHits"), search, (h) => { $("agFind").value = ""; if (h.s) go(h.s.id); else { go(homeOf(h.id), h.id); show(h.id, document.body); } });
    addEventListener("popstate", () => {
      if (!active() || !D) return;
      // The detail panel goes one step back in the history when it closes. The picture itself is the same then.
      const was = S.service, path = S.path; read();
      if (performance.now() - emptied < 600 && S.service === was) { S.item = ""; if (!S.path) put(false); }
      if (S.service === was && S.path === path && !path && view) light(S.item); else draw();
    });
    let w = c.clientWidth;
    new ResizeObserver(() => { const n = c.clientWidth; if (D && !S.path && n && Math.abs(n - w) > 4) { w = n; draw(); } }).observe(c);
    document.querySelector("select[data-sub-filter]")?.addEventListener("change", () => setTimeout(() => active() && D && draw(), 50));
    new MutationObserver(() => active() && D && draw(true)).observe(document.documentElement, { attributes: true, attributeFilter: ["lang"] });
  }
  let answer = "", asked = 0;
  const waits = (on) => { $("agWait").hidden = !on; $("agStage").hidden = on || S.path; $("agMarks").hidden = on || S.path; };
  /** Reads the resources. `quiet` is a refresh in the background: it never disturbs someone who is at work. */
  async function refresh(force, opts) {
    const quiet = !!opts?.fromPulse;
    if (quiet && (S.edit || waiting)) return;
    P = window.FdaiParts; T = (a, b) => P.tx(a, b);
    if (D && !force) { enter(); return status("measured"); }
    const mine = ++asked, wait = $("agWait");
    if (!D) { wait.replaceChildren(P.loading(6)); waits(true); }
    const res = await govFetchAbortable(`panel:${PANEL}`, READ);
    if (res?.aborted || mine !== asked) return;
    const data = res?.ok ? res.data?.data : null;
    if (!Array.isArray(data?.nodes)) {
      if (quiet && D) return;
      D = null; status("not-measured");
      wait.replaceChildren(P.failure(res, () => refresh(true))); return waits(true);
    }
    await P.where.load().catch((e) => window.__fdaiReportDiag?.("governance", e));
    status("measured");
    const text = JSON.stringify([data.nodes, data.links, data.groups, data.may_change]);
    if (D && text === answer) { D.as_of = data.as_of; return active() && head(); }
    const first = !D; answer = text;
    D = { ...data, links: data.links.map(([a, t, b]) => [data.nodes[a].id, t, data.nodes[b].id]) };
    g = agGraph(D.nodes, D.links); revision = D.groups.revision; saved = E = D.groups.edits; regroup();
    waits(false); if (first && !ready) { ready = true; build(); }
    if (!active()) return;
    if (first) enter(); else { if (S.item && !g.at.has(S.item)) S.item = ""; draw(true); }
  }
  /** The person comes to this screen, or a link leads to one resource. */
  function enter() {
    const service = S.service, path = S.path; read();
    // Closing the detail panel comes here too: the picture then stays where it is.
    if (drawn === frameOf() && S.service === service && S.path === path && !path) light(S.item); else draw();
    if (S.item) show(S.item, document.body);
  }
  window.fdaiSystemMap = {
    refresh,
    redraw: () => D && draw(true),
    /** What the chat should know about the picture. */
    title: () => (!D ? "" : S.item ? name(S.item) : S.service ? svcName(R.services.get(S.service)) : ""),
  };
})();
