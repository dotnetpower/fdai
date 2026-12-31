// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Chat start card counts, the resource focus card and the answer check label.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const root = path.join(__dirname, "..");
const block = (file, tag) => {
  const found = fs.readFileSync(path.join(root, file), "utf8").split(`// <${tag}>`)[1]?.split(`// </${tag}>`)[0];
  assert.ok(found, `${tag} block missing in ${file}`);
  return found;
};
const PART = "templates/chat/scripts/01-chat-api_parts/part02.js";
const plain = (value) => JSON.parse(JSON.stringify(value));

test("the open incident card is never filled from the total", () => {
  const merge = vm.runInNewContext(`(() => { ${block(PART, "welcome-metrics")}; return mergeWelcomeMetrics; })()`);
  assert.equal(merge(null, { incidents_total: 39, hil_pending: 0 }).open_incidents, undefined);
  assert.deepEqual(plain(merge({ open_incidents: 5 }, { open_incidents: 0, incidents_total: 39 })), { open_incidents: 0 });
  assert.equal(merge({ open_incidents: 5 }, { open_incidents: null }).open_incidents, 5);
});

test("only a cited resource can fill the focus resource card", () => {
  const first = vm.runInNewContext(`(() => { ${block(PART, "focus-resource")}; return firstResourceCitation; })()`);
  const vm1 = { item_id: "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-1", panel_id: "ontology" };
  const incident = { item_id: "inc-corr-123", panel_id: "incidents" };
  assert.equal(first([incident]), null);
  assert.equal(first([{ item_id: "inc-corr-123", panel_id: "ontology" }]), null);
  assert.equal(first([{ item_id: "138", panel_id: "audit" }, incident, vm1]), vm1);
  assert.equal(first(undefined), null);
});

test("an answer that was not checked is not called measured", () => {
  const code = block("assets/js/chat-engine/02-trajectory-and-telemetry.js", "verify-status");
  const label = vm.runInNewContext(`(() => { const tx = (k) => k; const uiLocale = () => "ko"; ${code}; return humanizeVerifyStatus; })()`);
  assert.equal(label("unverified"), "대조하지 않음");
  assert.equal(label("v_claim_passed"), "vfPassed");
  assert.equal(label("partial_records"), "일부 기록만 봄");
  assert.equal(label("not-measured"), "notMeasured");
});

test("a scope is found by its key, its id or its name, and a stored key is never its label", () => {
  const code = block("templates/chat/scripts/03-refresh-health-and-context.js", "chat-scope-names");
  const key = "scope-0123456789abcdef";
  const where = {
    keyOf: (id) => (/^scope-/.test(id) ? id.split("/")[0] : ""),
    groupOf: (id) => id.split("/resource-group/")[1] || "",
    wholeName: (id) => (id === key ? "shop-1" : "unknown subscription"),
  };
  const options = [
    { id: key, label: "shop-1", kind: "subscription", keys: ["00000001-0000-0000-0000-000000000000"] },
    { id: `${key}/resource-group/rg-a`, label: "rg-a", kind: "group" },
    { id: "scope-2/resource-group/rg-a", label: "rg-a", kind: "group" },
  ];
  const find = vm.runInNewContext(`(() => { ${code}; return resolveChatScope; })()`, { window: { FdaiParts: { where } }, state: { scopeOptions: options } });
  for (const asked of [key, "shop-1", "00000001-0000-0000-0000-000000000000"]) assert.equal(find(asked).id, key, asked);
  assert.equal(find(`${key}/resource-group/rg-a`).label, "rg-a");
  // Two groups have this name, so none of them is taken for the other.
  assert.equal(find("rg:rg-a").id, "rg:rg-a");
  assert.equal(find("scope-fedcba9876543210").label, "unknown subscription");
});
