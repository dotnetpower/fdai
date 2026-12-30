// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Lays out one service as an architecture diagram. Pure: graph in, boxes, cards and lines out.
// The lanes are fixed and run from left to right like the installation picture of the Lifecycle Hub:
// people, apps inside the network, private endpoints, platform services, other networks and the internet.
// Only recorded links become lines. What has no record gets a flag instead.
const AG = { A: 284, P: 252, S: 284, O: 230, H: 62, step: 76, gap: 62, pad: 16, head: 50, user: 150 };
const AG_DATA = /postgres|mysql|sql-|sql$|cosmos|cache|redis|object-storage|storage-account|event-hub|service-bus/;
const AG_ENV = "compute.container-app-environment";

function agGraph(nodes, links) {
  const at = new Map(nodes.map((n) => [n.id, n]));
  const low = new Map(nodes.map((n) => [n.id.toLowerCase(), n.id]));
  const type = (id) => at.get(id)?.resource_type || "";
  const adj = new Map();
  const add = (a, b, k, out) => (adj.get(a) || adj.set(a, []).get(a)).push({ id: b, kind: k, out });
  for (const [a, k, b] of links) if (at.has(a) && at.has(b)) { add(a, b, k, true); add(b, a, k, false); }
  const near = (id, test, kind) => (adj.get(id) || []).filter((l) => (!kind || l.kind === kind) && test(type(l.id), l)).map((l) => l.id);
  const parentOf = (id) => { // the resource whose ID this ID continues
    let p = id.toLowerCase();
    while (p.includes("/providers/") && (p = p.slice(0, p.lastIndexOf("/")))) {
      if (low.has(p) && !/^(resource-group|subscription)$/.test(type(low.get(p)))) return low.get(p);
      if (p.endsWith("/providers")) break;
    }
    return "";
  };
  const vnetOf = new Map(), subnetOf = new Map(), host = new Map(), nsg = new Map();
  for (const n of nodes) {
    const t = n.resource_type, id = n.id;
    if (t === "network.subnet") { const v = parentOf(id); if (v) vnetOf.set(id, v); const g = near(id, (x) => x === "network.nsg")[0]; if (g) nsg.set(id, g); }
    else if (!/^(network\.(vnet|nsg|nat-gateway|route-table|public-ip)|authorization)/.test(t)) { const s = near(id, (x, l) => x === "network.subnet" && l.out)[0]; if (s) subnetOf.set(id, s); }
  }
  const first = (id, ...tests) => { for (const x of tests) { const f = near(id, (t) => x.test(t))[0]; if (f) return f; } return ""; };
  for (const n of nodes) {
    const id = n.id, t = n.resource_type;
    let h = "";
    if (t === "network.interface") h = first(id, /^compute\.vm$/, /private-endpoint/);
    else if (t === "disk") h = first(id, /^compute\.vm$/);
    else if (t === "network.nsg") h = first(id, /^network\.subnet$/, /^network\.interface$/);
    else if (t === "network.public-ip") h = first(id, /load-balancer|application-gateway|firewall|bastion/, /virtual-network-gateway|nat-gateway/, /^network\.interface$/, /container-app-environment/);
    else if (t === "app-service-plan") h = first(id, /^compute\./);
    else if (t === "compute.vm-shutdown-schedule") h = nodes.find((v) => v.resource_type === "compute.vm" && n.name.toLowerCase() === `shutdown-computevm-${v.name.toLowerCase()}` && agRg(v.id) === agRg(id))?.id || "";
    else if (!/^(network\.(subnet|vnet)|compute\.vm|resource-group|subscription|ai-project|authorization)/.test(t) || t === "compute.vm-run-command") h = parentOf(id);
    if (h && h !== id) host.set(id, h);
  }
  for (const [c, h] of host) if (subnetOf.has(c) && !subnetOf.has(h)) subnetOf.set(h, subnetOf.get(c));
  const root = (id) => { for (let i = 0; i < 5 && host.has(id); i++) id = host.get(id); return id; };
  return { at, type, name: (id) => at.get(id)?.name || id.split("/").pop(), adj, near, vnetOf, subnetOf, nsg, host, root, parentOf };
}

/** What the screen shows for a service without drawing it: the three cells of the map card. */
function agCells(g, ids) {
  const roots = ids.filter((i) => !g.host.has(i));
  const has = (re) => roots.filter((i) => re.test(g.type(i)));
  return {
    entry: has(/cdn-profile|application-gateway|load-balancer|virtual-network-gateway|firewall|bastion|api-management|front-door/),
    app: has(AG_APP),
    data: has(/postgres|mysql|sql|cosmos|cache|redis|object-storage|event-hub|service-bus|llm|^ai-|secret-store/),
    ips: ids.filter((i) => g.type(i) === "network.public-ip"),
  };
}

const agIsDb = (g, id) => /postgres|mysql|sql|cosmos|redis|cache/.test(g.type(id)) || (/container-app$/.test(g.type(id)) && /postgres|redis|mysql/i.test(g.at.get(id).tags?.["fdai:component"] || ""));

/** What a private endpoint opens. The group that holds it is no target. */
const agTarget = (g, pe) => g.near(pe, (t) => !/^network\.|^authorization|^resource-group$/.test(t))[0] || "";

/** Resources of a service whose use is not recorded, with the reason. */
function agUnknown(g, ids) {
  const mine = new Set(ids), out = new Map();
  const apps = ids.filter((i) => AG_APP.test(g.type(i)) && !agIsDb(g, i));
  for (const id of ids) {
    const t = g.type(id);
    if (g.host.has(id)) continue;
    if (t === "network.private-endpoint" && !agTarget(g, id)) out.set(id, "target");
    else if (/cdn-profile|front-door/.test(t) && !g.near(id, (x) => AG_APP.test(x) || /environment|load-balancer|storage/.test(x)).length) out.set(id, "origin");
    else if (apps.length && (agIsDb(g, id) || /object-storage|llm-endpoint/.test(t))) {
      const used = g.near(id, (x, l) => AG_APP.test(x) && !agIsDb(g, l.id)).length;
      if (!used) out.set(id, "user");
    }
  }
  return new Map([...out].filter(([i]) => mine.has(i)));
}

/**
 * @param g graph from agGraph
 * @param svc {id, ids, rgs, kind}
 * @param open keys of stacks that show every item
 * @returns {w, h, frames, cards, lines, placed: Map(resource id -> card id)}
 */
function agLayout(g, svc, open = new Set()) {
  const { type, name } = g;
  const mine = new Set(svc.ids);
  const frames = [], cards = [], lines = [], placed = new Map(), box = new Map();
  const unknown = agUnknown(g, svc.ids);
  const kids = new Map();
  for (const id of svc.ids) if (g.host.has(id)) { const r = g.root(id); (kids.get(r) || kids.set(r, []).get(r)).push(id); }
  const roots = svc.ids.filter((i) => !g.host.has(i));
  const left = new Set(roots);
  const byName = (a, b) => name(a).localeCompare(name(b), undefined, { numeric: true });

  const put = (id, x, y, w, more = {}) => {
    const c = { id, x, y, w, h: AG.H, kids: kids.get(id) || [], flag: unknown.get(id) || "", ...more };
    cards.push(c); box.set(id, c); placed.set(id, id); left.delete(id);
    for (const k of c.kids) placed.set(k, id);
    return c;
  };
  const frame = (o) => { frames.push(o); if (o.id) { box.set(o.id, o); placed.set(o.id, o.id); left.delete(o.id); for (const k of kids.get(o.id) || []) { placed.set(k, o.id); left.delete(k); } } return o; };
  /** Many items of one type become one stack until the person opens it. */
  const items = (key, ids, x, y, w, more) => {
    const list = [...ids].sort(byName);
    if (list.length >= 4 && !open.has(key)) {
      const c = { id: key, x, y, w, h: AG.H, stack: list, kids: [], flag: "" };
      cards.push(c); box.set(key, c);
      for (const i of list) { placed.set(i, key); left.delete(i); for (const k of kids.get(i) || []) placed.set(k, key); }
      return y + AG.step;
    }
    for (const id of list) { put(id, x, y, w, more); y += AG.step; }
    if (list.length >= 4) { cards.push({ id: `${key}:close`, x, y: y - 8, w, h: 28, close: key, kids: [], flag: "" }); y += 32; }
    return y;
  };

  // ---- Networks of this service, and those of others that its resources stand in.
  const nets = [...new Set(roots.map((i) => (type(i) === "network.vnet" ? i : type(i) === "network.subnet" ? g.vnetOf.get(i) : g.vnetOf.get(g.subnetOf.get(i)))).filter(Boolean))];
  const inside = (s) => roots.filter((i) => g.subnetOf.get(i) === s && type(i) !== "network.subnet");
  nets.sort((a, b) => (mine.has(b) - mine.has(a)) || svc.ids.filter((i) => g.vnetOf.get(g.subnetOf.get(i)) === b).length - svc.ids.filter((i) => g.vnetOf.get(g.subnetOf.get(i)) === a).length || byName(a, b));

  const APP = (i) => AG_APP.test(type(i));
  /** Callers first, by the recorded links between apps. Databases last. */
  const order = (ids) => {
    const set = new Set(ids);
    const score = (i) => (agIsDb(g, i) ? 100 : 0) + (/job/.test(type(i)) ? 50 : 0) + (g.adj.get(i) || []).filter((l) => set.has(l.id) && l.kind === "depends_on").reduce((s, l) => s + (l.out ? -1 : 1), 0);
    return [...ids].sort((a, b) => score(a) - score(b) || byName(a, b));
  };
  const linked = (a, b) => (g.adj.get(a) || []).some((l) => l.id === b);

  const userW = AG.user;
  const top = 58;
  const xF = userW + 20;              // service frame
  const xV = xF + 18;                 // network frame
  const xA = xV + AG.pad;             // app subnet frame
  const wA = AG.A + 2 * AG.pad + 2 * 14;
  const hasP = roots.some((i) => type(i) === "network.private-endpoint" || (g.subnetOf.has(i) && !APP(i) && type(i) !== AG_ENV && /postgres|mysql|sql|cache|redis/.test(type(i))));
  const hasA = nets.length > 0 || roots.some((i) => APP(i) || type(i) === AG_ENV);
  const xP = xA + wA + AG.gap;
  const wP = AG.P + 2 * 14;
  const vnetR = (hasP ? xP + wP : xA + wA) + AG.pad;
  const xS = hasA ? vnetR + AG.gap + 8 : xF + 24;

  // ---- Identities in a strip on top.
  let y = top + AG.head;
  const identities = roots.filter((i) => /managed-identity/.test(type(i))).sort(byName);
  let strip = null;
  if (identities.length) {
    strip = { y, h: 40 + AG.H + 12, ids: identities };
    y += strip.h + 18;
  }

  /** One environment or cluster with its apps. Returns the bottom. */
  const envBox = (env, x, yy, w) => {
    const apps = order(roots.filter((i) => left.has(i) && APP(i) && linked(i, env)));
    const lbs = roots.filter((i) => left.has(i) && /load-balancer/.test(type(i)) && linked(i, env));
    const f = frame({ id: env, kind: "env", x, y: yy, w, h: 0 });
    let q = yy + AG.head;
    for (const lb of lbs) { put(lb, x + 14, q, w - 28, { entry: true }); q += AG.step; }
    let prev = null;
    for (const a of apps) {
      put(a, x + 14, q, w - 28);
      if (prev && linked(prev, a)) lines.push({ kind: "use", from: prev, to: a, pts: [[x + w / 2, q - AG.step + AG.H], [x + w / 2, q]] });
      prev = a; q += AG.step;
    }
    if (!apps.length && !lbs.length) q += 4;
    f.h = q - yy - (apps.length || lbs.length ? AG.step - AG.H - 14 : 0);
    return yy + f.h;
  };

  let bottom = y, sY = y;
  const placedPe = [];
  const rowsS = [];
  for (const v of nets) {
    const vy = bottom === y ? y : bottom + 26;
    const own = roots.filter((i) => type(i) === "network.subnet" && g.vnetOf.get(i) === v);
    const subs = [...new Set([...own, ...roots.map((i) => g.subnetOf.get(i)).filter((s) => s && g.vnetOf.get(s) === v)])];
    const vf = frame({ id: v, kind: "vnet", x: xV, y: vy, w: vnetR - xV, h: 0, foreign: !mine.has(v) });
    const isP = (i) => type(i) === "network.private-endpoint" || (!APP(i) && type(i) !== AG_ENV && /postgres|mysql|sql|cache|redis/.test(type(i)));
    const parts = subs.map((s) => { const all = inside(s); return { s, a: all.filter((i) => !isP(i)), p: all.filter(isP) }; });
    const rank = (o) => (/gatewaysubnet|bastion|firewall/i.test(name(o.s)) ? 0 : o.a.length && o.p.length ? 1 : o.a.length ? 2 : o.p.length ? 3 : 4);
    parts.sort((a, b) => rank(a) - rank(b) || b.a.length - a.a.length || byName(a.s, b.s));
    let ya = vy + AG.head, yp = ya;
    const rowS = (pe, cy) => rowsS.push({ pe, y: cy });
    for (const o of parts) {
      const mixed = o.a.length && o.p.length;
      const onlyP = !o.a.length && o.p.length;
      const x = onlyP ? xP : xA;
      const sy = mixed ? Math.max(ya, yp) : onlyP ? yp : ya;
      const f = frame({ id: o.s, kind: "subnet", x, y: sy, w: mixed ? xP + wP - xA : onlyP ? wP : wA, h: 0, foreign: !mine.has(o.s), nsg: g.nsg.get(o.s) || "", empty: !o.a.length && !o.p.length });
      if (f.nsg) { placed.set(f.nsg, f.nsg); left.delete(f.nsg); }
      let qa = sy + AG.head, qp = qa;
      for (const env of o.a.filter((i) => type(i) === AG_ENV)) qa = envBox(env, xA + 14, qa, wA - 28) + 14;
      for (const [k, re] of [["lb", /load-balancer|application-gateway|firewall|bastion|gateway/], ["vm", /^compute\.vm$/], ["app", /./]]) {
        const list = o.a.filter((i) => left.has(i) && re.test(type(i)));
        if (list.length) qa = items(`${o.s}|${k}`, list, xA + 14, qa, wA - 28, k === "lb" ? { entry: true } : {});
      }
      for (const i of o.p.sort(byName)) {
        put(i, xP + 14, qp, AG.P);
        if (type(i) === "network.private-endpoint") { placedPe.push(i); rowS(i, qp); }
        qp += AG.step;
      }
      const end = f.empty ? sy + AG.head - 4 : Math.max(qa, qp) - (AG.step - AG.H) + 14;
      f.h = end - sy;
      if (mixed) { ya = yp = end + 14; } else if (onlyP) yp = end + 14; else ya = end + 14;
    }
    let vb = Math.max(ya, yp);
    // The way out: route tables and NAT gateways of the subnets.
    const outs = roots.filter((i) => left.has(i) && /nat-gateway|route-table/.test(type(i)) && g.near(i, (t, l) => t === "network.subnet" && subs.includes(l.id)).length);
    if (outs.length) {
      let ox = xA + 14;
      const oy = vb + 12;
      outs.sort((a, b) => type(b).localeCompare(type(a)));
      for (const o of outs) {
        put(o, ox, oy, AG.A, { out: true });
        const s = subs.filter((q) => linked(q, o));
        for (const q of s) {
          const b = box.get(q), cx = ox + 60;
          if (!b) continue;
          const over = frames.some((f) => f.kind === "subnet" && f !== b && f.y > b.y && f.y < oy && cx > f.x && cx < f.x + f.w);
          if (!over && cx > b.x && cx < b.x + b.w) lines.push({ kind: "out", from: q, to: o, pts: [[cx, b.y + b.h], [cx, oy]] });
          // Past a lower subnet the line runs down in the margin of the network.
          else if (b.x === xA) lines.push({ kind: "out", from: q, to: o, pts: [[b.x, b.y + b.h - 18], [xA - 8, b.y + b.h - 18], [xA - 8, oy + AG.H / 2], [ox, oy + AG.H / 2]] });
          else lines.push({ kind: "out", from: q, to: o, pts: [[b.x + 26, b.y + b.h], [b.x + 26, oy - 9], [cx + 24, oy - 9], [cx + 24, oy]] });
        }
        ox += AG.A + 26;
      }
      vb = oy + AG.H + 14;
      vf.outY = oy + AG.H / 2;
    }
    vf.h = vb - vy + (outs.length ? 2 : 0);
    if (parts.length === 0) vf.h = AG.head;
    bottom = vy + vf.h;
  }

  // ---- Apps that no network holds.
  let loose = nets.length ? bottom + 26 : y;
  for (const env of roots.filter((i) => left.has(i) && type(i) === AG_ENV)) loose = envBox(env, xA, loose, wA) + 20;
  const rest = roots.filter((i) => left.has(i) && (APP(i) || /load-balancer|application-gateway/.test(type(i))));
  if (rest.length) loose = items(`${svc.id}|loose`, order(rest), xA + 14, loose, wA - 28) + 8;
  if (loose > bottom + 26 || !nets.length) bottom = Math.max(bottom, loose - 14);

  // ---- Platform services, each in the row of its private endpoint.
  sY = y;
  const users = (id) => g.near(id, (t, l) => AG_APP.test(t) && mine.has(l.id));
  let sBottom = y;
  for (const { pe, y: ry } of rowsS) {
    const target = agTarget(g, pe);
    if (target && box.has(target)) { const b = box.get(target); lines.push({ kind: "pe", from: pe, to: target, pts: null, late: b }); continue; }
    const yy = Math.max(ry, sBottom);
    if (target) put(target, xS, yy, AG.S, { foreign: !mine.has(target) });
    else cards.push({ id: `${pe}|none`, x: xS, y: yy, w: AG.S, h: AG.H, ghost: pe, kids: [], flag: "" });
    if (!target) box.set(`${pe}|none`, cards[cards.length - 1]);
    lines.push({ kind: target ? "pe" : "none", from: pe, to: target || `${pe}|none`, pts: null });
    sBottom = yy + AG.step;
  }
  const free = roots.filter((i) => left.has(i) && !/managed-identity|private-dns-zone|log-workspace|application-insights|network\.(nsg|public-ip|interface|vnet|subnet|nat-gateway|route-table|virtual-network-gateway)|cdn|front-door|disk/.test(type(i)));
  const weight = (i) => { const t = type(i); return users(i).length ? 0 : /llm|registry|secret|storage|postgres/.test(t) ? 1 : 2; };
  free.sort((a, b) => weight(a) - weight(b) || type(a).localeCompare(type(b)) || byName(a, b));
  const underP = Math.max(0, ...frames.filter((f) => f.kind === "subnet" && f.x + f.w > xP).map((f) => f.y + f.h));
  let fy = free.length ? Math.max(sBottom, users(free[0]).length && hasP ? underP - 8 : sBottom) : sBottom;
  const many = !hasA && free.length > 4;
  free.forEach((i, n) => {
    if (many) { put(i, xS + (n % 3) * (AG.S + 18), y + Math.floor(n / 3) * AG.step, AG.S); fy = y + (Math.floor(n / 3) + 1) * AG.step; }
    else { put(i, xS, fy, AG.S); fy += AG.step; }
  });
  sBottom = fy;
  const zones = roots.filter((i) => type(i) === "network.private-dns-zone").sort(byName);
  const list = (key, ids, max) => {
    if (!ids.length) return;
    const h = 34 + Math.min(ids.length, max) * 18 + (ids.length > max ? 18 : 0) + 8;
    const c = { id: key, x: xS, y: sBottom + 4, w: AG.S, h, list: ids, max, kids: [], flag: "" };
    cards.push(c); box.set(key, c);
    for (const i of ids) { placed.set(i, key); left.delete(i); for (const k of kids.get(i) || []) placed.set(k, key); }
    sBottom += h + 16;
  };
  list(`${svc.id}|dns`, zones, 6);
  list(`${svc.id}|logs`, roots.filter((i) => /log-workspace|application-insights|data-collection/.test(type(i)) && left.has(i)), 4);

  const cols = many ? 3 : 1;
  const usesS = cards.some((c) => c.x >= xS);
  const frameR = usesS || !hasA ? xS + cols * AG.S + (cols - 1) * 18 + 18 : (nets.length ? vnetR : xA + wA) + 18;
  const cdn = roots.filter((i) => left.has(i) && /cdn-profile|front-door/.test(type(i)));
  const misc = roots.filter((i) => left.has(i) && !/managed-identity/.test(type(i)) && !cdn.includes(i));
  if (misc.length) list(`${svc.id}|misc`, misc.sort(byName), 6);
  const frameB = Math.max(bottom, sBottom - (AG.step - AG.H)) + 18;

  // ---- Identities now that the width is known.
  if (strip) {
    const x0 = xF + 18, w0 = frameR - xF - 36;
    const fit = Math.max(1, Math.floor((w0 - 16) / 232));
    const shown = strip.ids.length > fit ? strip.ids.slice(0, fit - 1) : strip.ids;
    const w = Math.min(300, (w0 - 28 - (fit - 1) * 12) / fit);
    frame({ kind: "ids", x: x0, y: strip.y, w: w0, h: strip.h });
    shown.forEach((i, n) => put(i, x0 + 14 + n * (w + 12), strip.y + 36, w, { identity: true }));
    const more = strip.ids.slice(shown.length);
    if (more.length) {
      const c = { id: `${svc.id}|ids`, x: x0 + 14 + shown.length * (w + 12), y: strip.y + 36, w, h: AG.H, stack: more, sheet: true, kids: [], flag: "" };
      cards.push(c); box.set(c.id, c);
      for (const i of more) { placed.set(i, c.id); left.delete(i); for (const k of kids.get(i) || []) placed.set(k, c.id); }
    }
  }
  const sf = { kind: "service", x: xF, y: top, w: frameR - xF, h: frameB - top };
  frames.unshift(sf);

  // ---- People and the way in.
  const entries = cards.filter((c) => c.entry && /load-balancer|application-gateway|virtual-network-gateway|bastion/.test(type(c.id)));
  const publicIp = (id) => (kids.get(id) || []).some((k) => type(k) === "network.public-ip");
  let cardUser = null;
  const ux = userW / 2;
  if (cdn.length) {
    // A content network stands in front of everything, above the people's line.
    const cy = (entries[0]?.y ?? y + 40) + 5;
    cards.push(cardUser = { id: "user", x: 0, y: cy, w: userW, h: 78, user: "internet", kids: [], flag: "" });
    let yy = cy + 130;
    for (const i of cdn) {
      put(i, 0, yy, userW, { tall: true });
      box.get(i).h = 96;
      lines.push({ kind: "inet", from: "user", to: i, pts: [[ux, cy + 78 + 4], [ux, yy]] });
      yy += 108;
    }
  }
  // A gateway or a public address is the way in. An internal load balancer counts only when nothing else is.
  const way = (c) => type(c.id) === "network.virtual-network-gateway" || publicIp(c.id);
  const real = entries.filter(way), ways = real.length || cdn.length ? real : svc.kind === "noapp" ? [] : entries;
  ways.forEach((c, n) => {
    const kind = type(c.id) === "network.virtual-network-gateway" ? "vpn" : publicIp(c.id) ? "internet" : "private";
    if (!cardUser) cards.push(cardUser = { id: "user", x: 0, y: c.y + c.h / 2 - 26, w: userW, h: 78, user: kind, kids: [], flag: "" });
    const cy = c.y + c.h / 2, uy = cardUser.y + 26;
    const pts = Math.abs(cy - uy) < 4 ? [[ux + 24, uy], [c.x, cy]] : [[ux + 24, uy], [userW - 4, uy], [userW - 4, cy], [c.x, cy]];
    lines.push({ kind: kind === "private" ? "in" : "inet", from: "user", to: c.id, pts, label: kind === "private" ? "private" : kind === "vpn" ? "vpn" : "public" });
  });

  // ---- Lines that need every card in place.
  const mid = (b) => b.y + (b.h > 120 && b.kind ? AG.head / 2 : b.h / 2);
  const envOf = (app) => frames.find((f) => f.kind === "env" && linked(app, f.id));
  let lane = 0;
  for (const l of lines) {
    if (l.pts) continue;
    const a = box.get(l.from), b = box.get(l.to);
    const y1 = a.y + a.h / 2, y2 = b.y + b.h / 2;
    const gx = a.x + a.w + 34 + (lane % 3) * 9;
    if (Math.abs(y1 - y2) > 2) lane++;
    l.pts = Math.abs(y1 - y2) <= 2 ? [[a.x + a.w, y1], [b.x, y2]] : [[a.x + a.w, y1], [gx, y1], [gx, y2], [b.x, y2]];
  }
  // Apps to private endpoints and to services without one, once per environment.
  const seen = new Set();
  const src = (app) => { const e = envOf(app); return e || box.get(placed.get(app)); };
  for (const app of roots.filter(APP)) {
    const from = src(app);
    if (!from) continue;
    for (const { id: t, out } of g.adj.get(app) || []) {
      if (!out || APP(t) || type(t) === AG_ENV || /managed-identity|log-workspace|subnet|vnet|interface|disk|plan/.test(type(t))) continue;
      const via = placedPe.filter((p) => linked(p, t) && (!g.subnetOf.has(app) && !envOf(app) || true));
      const goal = via.length ? via.find((p) => box.get(p)) : placed.get(t);
      const to = box.get(goal);
      if (!to || to === from) continue;
      const key = `${from.id}>${goal}`;
      const old = lines.find((l) => l.key === key);
      if (old) { old.apps.push(app); continue; }
      const y2 = to.y + to.h / 2, right = from.x + from.w;
      const fromTop = from.y + 20, fromEnd = from.y + from.h - 12;
      const y1 = y2 >= fromTop && y2 <= fromEnd ? y2 : from.kind ? Math.min(Math.max(y2, fromTop), fromEnd) : from.y + from.h / 2;
      const gx = right + 14 + 16;
      const pts = Math.abs(y1 - y2) <= 1 ? [[right, y1], [to.x, y2]] : [[right, y1], [gx, y1], [gx, y2], [to.x, y2]];
      lines.push({ kind: "use", key, from: from.id, to: goal, apps: [app], pts });
      seen.add(key);
    }
  }

  // ---- Outside: peered networks and the internet.
  const xO = frameR + AG.gap + 20;
  let oy = 0;
  const peers = [];
  for (const v of nets) for (const p of new Set(g.near(v, (t) => t === "network.vnet", "peered_with"))) if (!nets.includes(p)) peers.push([v, p]);
  const outside = [];
  for (const v of nets) {
    const f = box.get(v);
    if (f.outY == null) continue;
    const nat = cards.find((c) => c.out && type(c.id) === "network.nat-gateway" && c.y < f.outY && c.y + c.h > f.outY);
    if (nat) outside.push({ v, y: f.outY, nat });
  }
  for (const [v, p] of peers) {
    const f = box.get(v);
    const yy = Math.max(oy, f.y + 4);
    const c = { id: p, x: xO, y: yy, w: AG.O, h: AG.H, foreign: true, kids: [], flag: "" };
    cards.push(c); box.set(p, c); placed.set(p, p);
    // Above the subnets and the platform services there is always a free row.
    lines.push({ kind: "peer", from: v, to: p, pts: [[f.x + f.w, f.y + 22], [xO - 24, f.y + 22], [xO - 24, yy + AG.H / 2], [xO, yy + AG.H / 2]], label: "peering" });
    oy = yy + AG.step;
  }
  for (const o of outside) {
    const below = Math.max(o.y, 0);
    const c = { id: `${o.v}|internet`, x: xO, y: Math.max(oy, below - AG.H / 2), w: AG.O, h: AG.H, internet: true, kids: [], flag: "" };
    cards.push(c);
    const free2 = cards.some((k) => k.x === xS && k.y < o.y + 4 && k.y + k.h > o.y - 4);
    const start = o.nat.x + o.nat.w;
    const pts = free2 ? [[start, o.y], [xS - 26, o.y], [xS - 26, frameB - 8], [xO - 40, frameB - 8], [xO - 40, c.y + AG.H / 2], [xO, c.y + AG.H / 2]] : [[start, o.y], [xO, o.y]];
    lines.push({ kind: "inet", from: o.nat.id, to: c.id, pts });
    oy = c.y + AG.step;
  }

  // Without people on the left, the empty lane goes away.
  const shift = cardUser || cdn.length ? 0 : userW + 6;
  if (shift) { for (const b of [...frames, ...cards]) b.x -= shift; for (const l of lines) l.pts = l.pts.map(([a, b]) => [a - shift, b]); }
  const all = [...frames, ...cards], up = Math.min(...all.map((b) => b.y), ...lines.flatMap((l) => l.pts.map((p) => p[1]))) - 10;
  for (const b of all) b.y -= up;
  for (const l of lines) l.pts = l.pts.map(([a, b]) => [a, b - up]);
  return { w: Math.max(...all.map((b) => b.x + b.w)) + 4, h: Math.max(...all.map((b) => b.y + b.h)) + 10, frames, cards, lines, placed, unknown, lost: [...left] };
}
if (typeof module !== "undefined") module.exports = { agGraph, agLayout, agCells, agUnknown };

/** The way between two cards of the service map. It uses only the free rows and columns between the cards. */
function agRoute(a, b, k, last, wide) {
  const yb = b.y + 34 + k * 14, below = a.y + a.h + 11 + k * 2.5, out = a.x + a.w - 50 - k * 8;
  if (b.col === -1) {
    const gx = b.x - 40 - k * 9;
    // A name that is too long for the gap beside the shared base needs the free row.
    if (a.col === -1 || !last || wide > b.x - a.x - a.w - 8) return [[out, a.y + a.h], [out, below], [gx, below], [gx, yb], [b.x, yb]];
    return Math.abs(a.y + a.h / 2 - yb) < 30 ? [[a.x + a.w, yb], [b.x, yb]] : [[a.x + a.w, a.y + a.h / 2], [gx, a.y + a.h / 2], [gx, yb], [b.x, yb]];
  }
  const next = b.y > a.y && b.y - a.y - a.h < 100;
  if (next && a.col === b.col) return [[out, a.y + a.h], [out, b.y]];
  if (next || a.y === b.y) { const into = b.x + 50 + k * 8; return [[out, a.y + a.h], [out, below], [into, below], [into, next ? b.y : b.y + b.h]]; }
  const side = b.col > 0 ? b.x : b.x + b.w, gx = b.col > 0 ? side - 9 - k * 3 : side + 9 + k * 3;
  return [[out, a.y + a.h], [out, below], [gx, below], [gx, yb], [side, yb]];
}

/** Puts the name of each line at a free place next to its line: never on a card, a title or another name.
    A name without a free place stays away; the line itself remains. */
function agNames(lines, taken, frames, size) {
  const H = 14, GAP = 4, boxes = taken.map((b) => [b.x - GAP, b.y - GAP, b.x + b.w + GAP, b.y + b.h + GAP]);
  const legs = lines.flatMap((l) => l.pts.slice(1).map((p, i) => [Math.min(p[0], l.pts[i][0]), Math.min(p[1], l.pts[i][1]), Math.max(p[0], l.pts[i][0]), Math.max(p[1], l.pts[i][1])]));
  for (const f of frames) legs.push([f.x, f.y, f.x + f.w, f.y], [f.x, f.y + f.h, f.x + f.w, f.y + f.h], [f.x, f.y, f.x, f.y + f.h], [f.x + f.w, f.y, f.x + f.w, f.y + f.h]);
  const meets = (r, q) => r[0] < q[2] && r[2] > q[0] && r[1] < q[3] && r[3] > q[1];
  for (const l of lines) {
    if (!l.text) continue;
    const w = l.wide, e = l.pts[l.pts.length - 1];
    let best = null;
    const spot = (x, y, extra, over) => {
      const r = [x, y, x + w, y + H];
      if (x < 0 || y < 0 || r[2] > size.w || r[3] > size.h || boxes.some((b) => meets(r, b))) return;
      const cost = extra + 40 * legs.filter((q) => meets(r, [q[0] - 1, q[1] - 1, q[2] + 1, q[3] + 1])).length + Math.hypot(x + w / 2 - e[0], y + H / 2 - e[1]) / 20;
      if (!best || cost < best.cost) best = { cost, r, over };
    };
    l.pts.slice(1).forEach((p, i) => {
      const q = l.pts[i], flat = Math.abs(p[1] - q[1]) < 1, k = flat ? 0 : 1, from = Math.min(p[k], q[k]), to = Math.max(p[k], q[k]), len = flat ? w : H;
      // In a narrow row the name stands on its line. A leg shorter than the name still carries it in its middle.
      for (let at = Math.min(from, (from + to - len) / 2), end = Math.max(to - len, at); at <= end; at += 6) {
        if (flat) { spot(at, p[1] - H - 4, 0); spot(at, p[1] + 4, 3); spot(at, p[1] - H / 2, 60, true); } else { spot(p[0] - w - 6, at, 6); spot(p[0] + 6, at, 6); }
      }
    });
    l.at = null; l.over = !!best?.over;
    if (best) { l.at = [best.r[0] + w / 2, best.r[1] + 11]; boxes.push([best.r[0] - GAP, best.r[1] - GAP, best.r[2] + GAP, best.r[3] + GAP]); }
  }
}
