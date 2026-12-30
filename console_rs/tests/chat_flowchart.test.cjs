// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const file = fs.readFileSync(path.join(__dirname, "..", "assets/js/chat-engine/01c-flowchart.js"), "utf8");
const pure = file.slice(file.indexOf("// <flowchart>"), file.indexOf("// </flowchart>"));
const { parseFlowchart, layoutFlowchart, flowWrap, flowLabelSpot } = new Function(`${pure}; return { parseFlowchart, layoutFlowchart, flowWrap, flowLabelSpot };`)();

test("boxes, labels, groups and all kinds of arrows are read", () => {
  const chart = parseFlowchart(`flowchart LR
    U(["사용자"]) -->|HTTPS 443| W["ca-web<br/>복제본 1~3"]
    subgraph vnet["VNet 10.0.0.0/24"]
      W --> O[ca-ops] & C["ca-core (내부)"]
      C -. 5432 .-> D[(ca-pg)]
    end
    O -- 읽기 --> D
    classDef red fill:#f00`);
  assert.deepEqual(chart.nodes.map((n) => n.id), ["U", "W", "O", "C", "D"]);
  assert.deepEqual(chart.nodes[1].lines, ["ca-web", "복제본 1~3"]);
  assert.equal(chart.nodes[3].lines[0], "ca-core (내부)");
  assert.equal(chart.nodes[4].group, "VNet 10.0.0.0/24");
  assert.deepEqual(chart.links.map((l) => [l.from, l.to, l.lines[0] || "", l.dashed]),
    [["U", "W", "HTTPS 443", false], ["W", "O", "", false], ["W", "C", "", false], ["C", "D", "5432", true], ["O", "D", "읽기", false]]);
});

test("an arrow to a whole group carries the title of the group", () => {
  const chart = parseFlowchart(`flowchart LR
    subgraph rg["group-a"]
      subgraph env["env-prd<br/>internal"]
        web
      end
    end
    subgraph vnet["a-network-with-a-long-name 10.157.201.0/24"]
      sub1 --> env
    end
    vnet --> hub["hub"]`);
  const by = (id) => chart.nodes.find((n) => n.id === id);
  assert.deepEqual([by("env").lines, by("env").group], [["env-prd internal"], "group-a"]);
  assert.deepEqual([by("vnet").lines[0], by("vnet").group], ["a-network-with-a-long-name 10.157.201.0/24", ""]);
  assert.equal(layoutFlowchart(chart).at.get("sub1").head.join(""), "a-network-with-a-long-name10.157.201.0/24");
});

test("a label moves along its line until it covers nothing", () => {
  const curve = [[0, 0], [200, 0], [200, 0], [400, 0]];
  const box = { x: 160, y: -20, w: 80, h: 40 };
  const taken = [box];
  const [x] = flowLabelSpot(curve, 60, 14, taken);
  assert.ok(x + 30 <= box.x || x - 30 >= box.x + box.w, String(x));
  const [next] = flowLabelSpot(curve, 60, 14, taken);
  assert.ok(Math.abs(next - x) >= 60, String(next));
});

test("what cannot be drawn completely stays text", () => {
  for (const text of ["sequenceDiagram\nA->>B: x", "flowchart LR\nA[\"x\" --> B", "flowchart LR\nA --> B what", "flowchart LR\nsubgraph x\nA", "flowchart LR", ""]) {
    assert.equal(parseFlowchart(text), null, text);
  }
});

test("a circle ends, nothing overlaps and an arrow goes on", () => {
  const { at } = layoutFlowchart(parseFlowchart("flowchart LR\nA --> B\nB --> C\nC --> A\nA --> C\nD --> C"));
  const all = [...at.values()];
  assert.ok(at.get("A").rank < at.get("B").rank && at.get("B").rank < at.get("C").rank);
  all.forEach((a, i) => all.slice(i + 1).forEach((b) => {
    assert.ok(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y, `${a.id} ${b.id}`);
  }));
});

test("a long name breaks at its hyphens and loses nothing", () => {
  const lines = flowWrap("sample-app-ca-core-prd--0000011-very-long", 25);
  assert.ok(lines.length > 1 && lines.every((l) => l.length <= 25));
  assert.equal(lines.join(""), "sample-app-ca-core-prd--0000011-very-long");
});
