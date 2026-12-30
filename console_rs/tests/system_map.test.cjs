// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The system map groups resources into services and draws each one: nothing gets lost and no card covers another.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const code = ["01-group.js", "02-layout.js"]
  .map((f) => fs.readFileSync(path.join(__dirname, "../templates/governance/scripts/system-map", f), "utf8")).join("\n");
const { agGraph, agGroup, agLayout, agRoute, agNames } = vm.runInNewContext(`${code}\n({ agGraph, agGroup, agLayout, agRoute, agNames })`);

// `FDAI_SYSTEM_MAP` names a saved answer of the API, to check real data that never enters the repository.
const answer = () => {
  if (process.env.FDAI_SYSTEM_MAP) { const d = JSON.parse(fs.readFileSync(process.env.FDAI_SYSTEM_MAP, "utf8")); return d.data || d; }
  const find = (o) => { for (const [k, v] of Object.entries(o || {})) { const hit = k.includes("architecture/map") ? v.data : typeof v === "object" && find(v); if (hit) return hit; } };
  return find(require("./round_two_drawers.fixtures.json"));
};
const named = (d) => d.links.map(([a, t, b]) => [d.nodes[a].id, t, d.nodes[b].id]);
// How a complete collection stores a part: its parent holds it, not the group.
const atParent = (nodes, links) => {
  const ids = new Set(nodes.map((n) => n.id));
  return links.map(([a, t, b]) => { const up = b.split("/").slice(0, -2).join("/"); return t === "contains" && /\/providers\//.test(up) && ids.has(up) ? [up, t, b] : [a, t, b]; });
};
const problems = (nodes, links) => {
  const g = agGraph(nodes, links), bad = [];
  for (const s of agGroup(nodes, links).services.values()) {
    const closed = agLayout(g, s);
    for (const l of [closed, agLayout(g, s, new Set(closed.cards.filter((c) => c.stack).map((c) => c.id)))]) {
      for (const id of s.ids) if (!l.placed.has(id)) bad.push(`${s.name} lost ${g.type(id)} ${g.name(id)}`);
      l.cards.forEach((a, i) => l.cards.slice(i + 1).forEach((b) => {
        if (a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h) bad.push(`${s.name}: ${g.name(a.id)} covers ${g.name(b.id)}`);
      }));
      if (![...l.frames, ...l.cards].every((b) => [b.x, b.y, b.w, b.h].every(Number.isFinite))) bad.push(`${s.name}: a box has no place`);
    }
  }
  return bad;
};

test("every resource has a place and no card covers another", () => {
  const d = answer();
  assert.ok(d.nodes.length > 40);
  assert.deepEqual(problems(d.nodes, named(d)), []);
  assert.deepEqual(problems(d.nodes, atParent(d.nodes, named(d))), []);
});

test("two installations of one product stay apart, and the parts of one stay together", () => {
  const nodes = [], links = [];
  const add = (rg, type, name) => {
    const id = `s/resource-group/${rg}/providers/x/${type}/${name}`;
    nodes.push({ id, name, resource_type: type, location: "koreacentral", tags: { service: "shop" } }); return id;
  };
  for (const name of ["blue-shop", "red-store-web"]) {
    const rg = `rg-${name}`;
    nodes.push({ id: `s/resource-group/${rg}`, name: rg, resource_type: "resource-group", location: "koreacentral", tags: { service: "shop" } });
    const vnet = add(rg, "network.vnet", `vnet-${name}`), app = add(rg, "compute.container-app", `ca-${name}`), db = add(rg, "database.postgresql", `pg-${name}`);
    links.push([app, "depends_on", db], [app, "attached_to", vnet]);
  }
  const made = [...agGroup(nodes, links).services.values()].filter((s) => s.kind === "service");
  assert.deepEqual(made.map((s) => s.ids.length).sort(), [3, 3]);
});

test("a line between two services runs beside the cards, and its name never covers one", () => {
  const W = 300, H = 158, cards = [];
  for (let i = 0; i < 9; i += 1) cards.push({ x: (i % 3) * (W + 22), y: 38 + Math.floor(i / 3) * (H + 30), w: W, h: H, col: i % 3 });
  for (let i = 0; i < 4; i += 1) cards.push({ x: 1040, y: 38 + i * 148, w: 300, h: 118, col: -1 });
  const inside = (r, c) => r[0] < c.x + c.w && r[2] > c.x && r[1] < c.y + c.h && r[3] > c.y;
  const all = [];
  for (const one of cards) for (const two of cards) {
    if (one === two) continue;
    const [a, b] = one.col === -1 || (two.col !== -1 && one.x > two.x) ? [two, one] : [one, two];
    for (let k = 0; k < 4; k += 1) for (const wide of [36, 150]) {
      const pts = agRoute(a, b, k, a.col === 2, wide);
      pts.slice(1).forEach((p, i) => {
        const q = pts[i], r = [Math.min(p[0], q[0]), Math.min(p[1], q[1]), Math.max(p[0], q[0]), Math.max(p[1], q[1])];
        for (const c of cards) assert.ok(!inside(r, c), `the line from ${a.x},${a.y} to ${b.x},${b.y} runs behind ${c.x},${c.y}`);
      });
      const line = { pts, text: "x", wide };
      agNames([line], cards, [], { w: 1340, h: 640 });
      if (line.at) { const [x, y] = line.at; for (const c of cards) assert.ok(!inside([x - wide / 2, y - 11, x + wide / 2, y + 3], c)); }
      all.push(!!line.at);
    }
  }
  assert.ok(all.every(Boolean), `${all.filter((x) => !x).length} of ${all.length} names have no place`);
});

test("names of lines keep apart, and a name without a free place stays away", () => {
  const line = (y) => ({ pts: [[0, y], [200, y]], text: "x", wide: 60 });
  const two = [line(40), line(44)];
  agNames(two, [], [], { w: 200, h: 100 });
  assert.ok(Math.abs(two[0].at[0] - two[1].at[0]) >= 60 || Math.abs(two[0].at[1] - two[1].at[1]) >= 14);
  const shut = [line(40)];
  agNames(shut, [{ x: 0, y: 0, w: 200, h: 100 }], [], { w: 200, h: 100 });
  assert.equal(shut[0].at, null);
});
