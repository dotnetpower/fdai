// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const root = path.join(__dirname, "..");
const source = fs.readFileSync(path.join(root, "assets/js/shell/02b-agent-mentions.js"), "utf8");
const window = { addEventListener() {} };
new Function("window", "document", "tUi", source)(window, { addEventListener() {} }, (ko) => ko);
const { inText } = window.fdaiAgentMentions;

test("an agent is asked by its English or Korean name, also with a particle", () => {
  assert.deepEqual(inText("@Thor 최근 뭐 했어?"), ["Thor"]);
  assert.deepEqual(inText("어제 @thor가 한 일을 @비다르에게 물어봐"), ["Thor", "Vidar"]);
  assert.deepEqual(inText("(@Var) @Thor. @Thor"), ["Var", "Thor"]);
});

test("an address, a host and another word are no agent", () => {
  for (const text of ["ops@thor.com", "@thor.com", "@thorium", "@variable", "@var-1", "Thor", "@", "@비용"]) {
    assert.deepEqual(inText(text), [], text);
  }
});

test("one question asks three agents at most", () => {
  assert.deepEqual(inText("@Thor @Var @Saga @Odin"), ["Thor", "Var", "Saga"]);
});

test("the list has the agents of the server", () => {
  const catalog = fs.readFileSync(path.join(root, "src/domains/agents/part1_pantheonagentmeta.rs"), "utf8");
  const names = [...catalog.matchAll(/^\s+name: "([A-Z][a-z]+)",$/gm)].map((m) => m[1]);
  assert.equal(names.length, 15);
  for (const name of names) assert.deepEqual(inText(`@${name}`), [name]);
});

test("only a resource that was picked from the list is sent with its ID", () => {
  assert.deepEqual(window.fdaiAgentMentions.resourcesIn("#vm-web-1 상태 #12"), []);
});
