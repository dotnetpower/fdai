// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

import { compileDiagram } from "../src/compiler.js";
import type { Locale } from "../src/model/types.js";
import { parseDiagram } from "../src/model/validate.js";

const approvalsUrl = new URL(
  "../../../docs/diagrams/fdai-approvals-and-channels-01.diagram.yaml",
  import.meta.url,
);

test("an approval is given in the Console and checked again before a change runs", async () => {
  const spec = parseDiagram(await readFile(approvalsUrl, "utf8"));

  assert.deepEqual(
    spec.groups.map((group) => group.id),
    ["ask", "decide", "result", "close"],
  );
  assert.equal(spec.nodes.length, 7);
  assert.equal(spec.edges.length, 7);

  // Only the second check leads to the run; a decision never does so directly.
  assert.deepEqual(
    spec.edges.filter((edge) => edge.to === "executor").map((edge) => edge.from),
    ["recheck"],
  );
  assert.ok(
    spec.edges.some(
      (edge) => edge.from === "approver" && edge.to === "recheck" && edge.kind === "approval",
    ),
  );
  // Approvals are given in the Console; a messenger must not appear as a way to approve.
  assert.doesNotMatch(JSON.stringify(spec), /teams|slack|telegram|approve_hil/iu);
  assert.ok(
    spec.edges.every(
      (edge) => edge.label?.ko !== "yes" && edge.label?.ko !== "no",
    ),
  );

  const artifacts = await compileDiagram(spec);
  for (const locale of ["en", "ko"] satisfies Locale[]) {
    const svg = artifacts.find(
      (artifact) =>
        artifact.path === `fdai-approvals-and-channels-01.${locale}.svg`,
    );
    assert.ok(svg);
    const source = svg.content.toString("utf8");
    assert.equal([...source.matchAll(/data-node-id=/g)].length, spec.nodes.length);
    assert.equal([...source.matchAll(/data-edge-id=/g)].length, spec.edges.length);
    assert.equal(
      [...source.matchAll(/class="diagram-group\b/g)].length,
      spec.groups.length,
    );
    assert.match(source, /data-node-id="stored-request"/u);
    assert.match(source, /data-node-id="recheck"/u);
  }
});
