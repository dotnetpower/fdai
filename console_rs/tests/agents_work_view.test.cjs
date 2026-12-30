// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// What the agent screens say about recorded work: what still needs a person, and which record an
// address opens.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const source = fs.readFileSync(path.join(__dirname, "../templates/agents/scripts/02b-detail-drawers.js"), "utf8");
const copy = fs.readFileSync(path.join(__dirname, "../templates/agents/scripts/01b-work-copy.js"), "utf8");
const repo = fs.readFileSync(path.join(__dirname, "../src/repos/agents/part2_actor_summary.rs"), "utf8");

function block(name, text = source) {
  const found = text.match(new RegExp(`// <${name}>([\\s\\S]*?)// </${name}>`));
  assert.ok(found, `${name} is marked in the script`);
  return found[1];
}

const { openChecks, findStepByToken } = new Function(`${block("agent-step-lookup")}; return { openChecks, findStepByToken };`)();
const { mergeTopWork } = new Function("workTitleText", `${block("agent-top-work")}; return { mergeTopWork };`)(
  (kind) => ({ "control_loop.t0_evaluate": "Rule check", "control_loop.t0": "Rule check" })[kind] || kind
);

const step = (kind, more = {}) => ({ id: kind, view: { kind, check: false, waits: false, ...more } });

test("an approval request needs a person only until a later record answers it", () => {
  const asked = step("hil.requested", { check: true, waits: true });
  assert.equal(openChecks([asked]).length, 1);
  assert.equal(openChecks([asked, step("hil.approved")]).length, 0);
  assert.equal(openChecks([asked, step("hil.approved"), step("hil.requested", { check: true, waits: true })]).length, 1);
});

test("an answered approval does not hide a severe finding", () => {
  const found = step("analyzer.finding.detected", { check: true });
  assert.deepEqual(openChecks([found, step("hil.rejected")]), [found]);
});

test("an address finds its record by event id, by number and by seq-number, and never guesses", () => {
  const steps = [{ id: "a", eventId: "EVT-1", seq: 12 }, { id: "b", eventId: "evt-2", seq: 1 }];
  assert.equal(findStepByToken(steps, "evt-1").id, "a");
  assert.equal(findStepByToken(steps, "seq-1").id, "b");
  assert.equal(findStepByToken(steps, "12").id, "a");
  assert.equal(findStepByToken(steps, "seq-2"), null);
  assert.equal(findStepByToken(steps, ""), null);
});

test("the chat learns the number of an audit record only, because other numbers name several records", () => {
  const { workChatContext } = new Function("isAuditRecord", `${block("agent-chat-context")}; return { workChatContext };`)((r) => Boolean(r.entry_hash));
  const raw = { correlation_id: "corr-1", action_kind: "agent.event", seq: 7, created_at: "2026-12-29T00:00:00Z" };
  assert.equal(workChatContext(raw, { agent: "Thor" }, "t").audit_seq, undefined);
  const audit = workChatContext({ ...raw, entry_hash: "ab" }, { agent: "Thor" }, "t");
  assert.equal(audit.audit_seq, 7);
  assert.equal(audit.entity_id, "corr-1");
  assert.equal(audit.event_type, "agent.event");
  assert.equal(audit.actor, "Thor");
});

test("a generated id leaves a resource name, and a name that is only an id stays", () => {
  const { withoutGeneratedId } = new Function(`${block("agent-short-name", copy)}; return { withoutGeneratedId };`)();
  const id = "11111111-2222-3333-4444-555555555555";
  assert.equal(withoutGeneratedId(`pep-kv.nic.${id}`), "pep-kv");
  assert.equal(withoutGeneratedId(`vault-${id}`), "vault");
  assert.equal(withoutGeneratedId(id), id);
  assert.equal(withoutGeneratedId("vm-web-01"), "vm-web-01");
});

test("work with the same plain name is counted once, most frequent first", () => {
  assert.deepEqual(
    mergeTopWork([{ action_kind: "x", count: 5 }, { action_kind: "control_loop.t0", count: 4 }, { action_kind: "control_loop.t0_evaluate", count: 3 }, { action_kind: "y", count: 0 }, null]),
    [["Rule check", 7], ["x", 5]]
  );
});

test("the Console and Core call an agent stopped after the same time", () => {
  const core = fs.readFileSync(path.join(__dirname, "../../services_rs/core-control-plane/src/agent_runtime/mod.rs"), "utf8");
  const limit = core.match(/STALE_AFTER_S: i64 = (\d+);/)[1];
  assert.ok(repo.includes(`last_seen_at > now() - interval '${limit} seconds'`));
});
