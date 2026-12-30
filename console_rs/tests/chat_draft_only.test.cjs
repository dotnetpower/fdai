// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Ask buttons only draft a question. Sending costs a model call and saves a conversation, so nothing
// outside the chat itself may send on a click.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const read = (p) => fs.readFileSync(path.join(__dirname, "..", p), "utf8");

test("the shared ask helper drafts the question with its focus instead of sending it", () => {
  const src = read("assets/js/shell/04-panels-and-settings.js");
  const start = src.indexOf("window.fdaiAskChatWithContext = ");
  const end = src.indexOf("\n  };\n", start);
  assert.ok(start > 0 && end > start);
  const calls = [];
  const window = { fdaiOpenChatWithPrompt: (text, opts) => calls.push([text, opts]) };
  new Function("window", "currentPanelId", "activeDomain", "inferFocusEntityKind", src.slice(start, end + 5))(
    window, "incidents", "operations", () => "incident");

  window.fdaiAskChatWithContext("q1", { entity_id: "INC-1" });
  window.fdaiAskChatWithContext({ prompt: "q2", title: "T", entity_id: "INC-2" });
  window.fdaiAskChatWithContext("  ");

  assert.equal(calls.length, 2);
  assert.deepEqual(calls[0], ["q1", { focusContext: { entity_id: "INC-1" } }]);
  assert.equal(calls[1][0], "q2");
  assert.equal(calls[1][1].focusContext.entity_id, "INC-2");
  assert.ok(calls.every(([, opts]) => !opts.autoSend));
});

test("detail drawers never send a chat turn themselves", () => {
  for (const p of ["assets/js/shell/03-ontology-graph.js", "assets/js/shell/04-panels-and-settings.js"]) {
    assert.ok(!read(p).includes("appendUserAndAgentTurn("), p);
  }
});
