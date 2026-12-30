// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Groups resources into services. Pure functions: data in, groups out, no page access.
// A resource group is the starting unit, and groups join on evidence in this order:
// what Azure or a policy made, a record of the parent, links, tags, names. The person's corrections win.
const AG_APP = /^(compute\.(vm|vmss|vm-scale-set|container-app|container-app-job|container-instance|function|web-app|app-service)$|kubernetes(-|\.)cluster|kubernetes-service|container-orchestration)/;
const AG_COMMON = /^(llm-endpoint|ai-project|network\.(dns-zone|registered-domain)|code-signing-account|backup-vault|workflow\.|action-group|log-workspace|api-management)/;
const AG_HUB = /^network\.(virtual-network-gateway|firewall|bastion|virtual-hub|virtual-wan|expressroute)/;
const AG_VM_PARTS = /^(compute\.vm|disk$|network\.(interface|nsg|public-ip)$)/;
const AG_ROLE = /^authorization\./;
const AG_BOX = /^(resource-group|subscription)$/;

const agRg = (id) => id.toLowerCase().split("/").slice(0, 3).join("/");

/** A short name from a resource group name: without `rg`, region, and stage words. */
function agStem(name) {
  const region = /^(krc|koreacentral|wus\d?|westus\d?|eus\d?|eastus\d?|aue|australiaeast|sec|swedencentral|jpe|japaneast|weu|neu)$/i;
  const words = name.split(/[-_]/).filter((w) => !/^(rg|prd|prod|dev)$/i.test(w) && !region.test(w) && !/^\d{8}$/.test(w));
  return words.join("-") || name;
}

/**
 * @param nodes [{id, name, resource_type, tags}]
 * @param links [[from, type, to]]
 * @param edits {names, moved, joined, kinds, made} corrections of the person
 * @returns {services: Map(id -> {id, name, kind, rgs, ids, why}), of: Map(resource id -> service id)}
 */
function agGroup(nodes, links, edits = {}) {
  const at = new Map(nodes.map((n) => [n.id, n]));
  const own = nodes.filter((n) => !AG_ROLE.test(n.resource_type) && !AG_BOX.test(n.resource_type));
  const rgs = new Map();
  for (const n of own) (rgs.get(agRg(n.id)) || rgs.set(agRg(n.id), []).get(agRg(n.id))).push(n);
  const rgLabel = new Map(nodes.filter((n) => n.resource_type === "resource-group").map((n) => [agRg(n.id), n.name]));
  const label = (g) => rgLabel.get(g) || g.split("/")[2] || g;
  const sub = (g) => g.split("/")[0];

  // Union of groups. The first name is the one that stays.
  const up = new Map([...rgs.keys()].map((g) => [g, g]));
  const top = (g) => { while (up.get(g) !== g) g = up.get(g); return g; };
  const why = new Map();
  const join = (g, into, reason) => {
    const a = top(g), b = top(into);
    if (a === b) return;
    up.set(a, b);
    why.set(a, reason);
  };

  const between = new Map();
  for (const [a, type, b] of links) {
    if (!at.has(a) || !at.has(b) || type === "contains" || type === "peered_with") continue;
    if (AG_ROLE.test(at.get(a).resource_type) || AG_ROLE.test(at.get(b).resource_type)) continue;
    const x = agRg(a), y = agRg(b);
    if (x === y || !rgs.has(x) || !rgs.has(y)) continue;
    for (const [p, q] of [[x, y], [y, x]]) (between.get(p) || between.set(p, new Set()).get(p)).add(q);
  }

  const kind = new Map();
  for (const [g, list] of rgs) {
    const types = list.map((n) => n.resource_type);
    const byPolicy = list.filter((n) => Object.keys(n.tags || {}).some((k) => /^createdbypolicy$/i.test(k))).length;
    if (/^(networkwatcherrg|defaultresourcegroup-|default-activitylogalerts)/.test(label(g).toLowerCase()) || byPolicy * 2 >= list.length) kind.set(g, "auto");
    else if (types.some((t) => AG_HUB.test(t))) kind.set(g, "shared");
    else if (types.every((t) => AG_COMMON.test(t))) kind.set(g, "shared");
    else kind.set(g, types.some((t) => AG_APP.test(t)) ? "service" : "noapp");
  }
  const is = (g, k) => kind.get(top(g)) === k;

  // A group that Azure made for an environment names the parent in a tag.
  for (const [g, list] of rgs) {
    for (const n of list) {
      const parent = Object.entries(n.tags || {}).find(([k]) => /^aca-managed-env-id$/i.test(k))?.[1] || "";
      const name = /resourcegroups\/([^/]+)/i.exec(parent)?.[1]?.toLowerCase();
      const target = name && [...rgs.keys()].find((x) => sub(x) === sub(g) && x.split("/")[2] === name);
      if (target && target !== g) join(g, target, "record");
    }
  }
  // Groups without an app follow their links. With exactly one partner that runs something, they join it.
  for (const g of rgs.keys()) {
    if (!is(g, "noapp") || top(g) !== g) continue;
    const partners = new Set([...(between.get(g) || [])].map(top).filter((x) => x !== top(g) && kind.get(x) !== "auto"));
    const running = [...partners].filter((x) => kind.get(x) === "service");
    if (running.length === 1) join(g, running[0], "link");
    else if (!running.length) for (const x of partners) if (kind.get(x) === "noapp") {
      const [small, big] = rgs.get(top(g)).length <= rgs.get(x).length ? [g, x] : [x, g];
      join(small, big, "link");
    }
  }
  // Jump hosts belong to the network that they stand in.
  for (const [g, list] of rgs) {
    if (!is(g, "service") || !/jump|bastion/i.test(label(g)) || !list.every((n) => AG_VM_PARTS.test(n.resource_type))) continue;
    const hub = [...(between.get(g) || [])].find((x) => is(x, "shared"));
    if (hub) join(g, hub, "link");
  }
  // One workload tag in one subscription. A value that spans running services and shared parts stays apart.
  const KEYS = ["application", "app", "project", "system", "service", "workload", "fdai:workload"];
  const tagOf = new Map();
  for (const [g, list] of rgs) {
    const count = new Map();
    for (const n of list) {
      const low = Object.fromEntries(Object.entries(n.tags || {}).map(([k, v]) => [k.toLowerCase(), v]));
      const v = KEYS.map((k) => low[k]).find((x) => typeof x === "string" && x && !/redacted/i.test(x));
      if (v) count.set(v.toLowerCase(), (count.get(v.toLowerCase()) || 0) + 1);
    }
    const best = [...count].sort((a, b) => b[1] - a[1])[0];
    if (best) tagOf.set(g, best[0]);
  }
  const running = [...rgs.keys()].filter((g) => is(g, "service"));
  // The same product can run several times in one subscription, for example a test beside production. Two groups
  // that each have their own network, no link between them and unlike names are two installations, not one service.
  const networks = (g) => [...rgs].some(([x, list]) => top(x) === top(g) && list.some((n) => n.resource_type === "network.vnet"));
  const linked = (g, h) => [...rgs.keys()].some((x) => top(x) === top(g) && [...(between.get(x) || [])].some((y) => top(y) === top(h)));
  const alike = (g, h) => { const [a, b] = [g, h].map((x) => agStem(label(x)).toLowerCase().split("-")).sort((x, y) => x.length - y.length); return b.slice(0, -1).every((w, i) => w === a[i]); };
  // The group with the network, or else the larger one, gives its name.
  const weight = (g) => rgs.get(top(g)).length + (rgs.get(top(g)).some((n) => n.resource_type === "network.vnet") ? 1e6 : 0);
  const both = (g, h) => (weight(h) > weight(g) ? join(g, h, "tag") : join(h, g, "tag"));
  const same = running.flatMap((g) => running.filter((h) => g < h && sub(g) === sub(h) && tagOf.get(g) && tagOf.get(g) === tagOf.get(h)).map((h) => [g, h]));
  for (const [g, h] of same) if (linked(g, h)) both(g, h); // what is linked first, so that parts find their own installation
  for (const [g, h] of same) if (!(networks(g) && networks(h)) || alike(g, h)) both(g, h);
  // The tag value of one service appears in the name of another group without a tag.
  for (const g of running) {
    const v = tagOf.get(g);
    if (!v || v.length < 6) continue;
    for (const h of running) if (h !== g && !tagOf.has(h) && sub(g) === sub(h) && label(h).toLowerCase().includes(v)) {
      const [small, big] = rgs.get(top(h)).length <= rgs.get(top(g)).length ? [h, g] : [g, h];
      join(small, big, "name");
    }
  }

  const services = new Map(), of = new Map();
  const make = (id, name, k) => services.get(id) || services.set(id, { id, name, kind: k, rgs: [], ids: [], why: [] }).get(id);
  const AUTO = "auto";
  for (const [g, list] of rgs) {
    const root = top(g);
    const auto = kind.get(root) === "auto";
    const into = edits.joined?.[auto ? AUTO : root] || (auto ? AUTO : root);
    const s = make(into, auto ? AUTO : agStem(label(root)), kind.get(into) || kind.get(root));
    s.rgs.push(g);
    if (why.get(g)) s.why.push([g, why.get(g)]);
    for (const n of list) of.set(n.id, into);
  }
  for (const s of services.values()) if (rgs.has(s.id)) { s.name = agStem(label(s.id)); s.kind = kind.get(s.id); s.rgs.sort((a, b) => (b === s.id) - (a === s.id)); }
  // A tag that only this service carries is a better name than the group.
  for (const s of services.values()) {
    const v = [...new Set(s.rgs.map((g) => tagOf.get(g)).filter(Boolean))];
    if (v.length === 1 && s.why.some(([, r]) => r === "name")) s.name = v[0];
  }
  for (const [id, name] of Object.entries(edits.made || {})) make(id, name, "service").made = true;
  for (const [id, to] of Object.entries(edits.moved || {})) if (of.has(id) && services.has(to)) of.set(id, to);
  for (const [id, to] of of) services.get(to).ids.push(id);
  for (const [id, name] of Object.entries(edits.names || {})) if (services.has(id) && name) services.get(id).name = name;
  for (const [id, k] of Object.entries(edits.kinds || {})) if (services.has(id)) services.get(id).kind = k;
  for (const s of [...services.values()]) if (!s.ids.length && !s.made) services.delete(s.id);
  return { services, of };
}
if (typeof module !== "undefined") module.exports = { agGroup, agStem, agRg };
