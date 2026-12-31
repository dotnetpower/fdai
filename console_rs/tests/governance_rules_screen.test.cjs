// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";
// What the operating rules screen makes of the answers of the server, run as shipped.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const dir = path.join(__dirname, "../templates/governance/scripts/rules");
const files = fs.readdirSync(dir).filter((f) => f.endsWith(".js")).sort();
const read = (f) => fs.readFileSync(path.join(dir, f), "utf8");
const shared = (f) => fs.readFileSync(path.join(__dirname, "../templates/shared", f), "utf8");
const SHARED = shared("rule-problems.js");
const SETUP = shared("monitoring-setup.js");

function screen(lang = "ko") {
  const names = ["indexOf", "addReference", "problems", "byResource", "muted", "packages", "settle", "csvCell", "resultOf", "cisName", "titleOf", "outcome", "st"];
  const document = { documentElement: { lang }, readyState: "loading", addEventListener() {} };
  // 05 to 09 only add functions, so the whole screen can be read without a page.
  const api = vm.runInNewContext(`(() => {${SHARED}\n${SETUP}\n${files.map(read).join("\n")}\nreturn { ${names.join(", ")} };})()`, {
    window: {}, document, addEventListener() {}, location: { search: "" }, URLSearchParams, setTimeout, clearTimeout, console, DOMParser: function DOMParser() {},
  });
  return api;
}
const plain = (v) => JSON.parse(JSON.stringify(v));
const RG = "scope-1/resource-group/rg-1/providers";
const hit = (kind, name) => ({ id: `${RG}/${kind}/${name}`, name, type: kind, group: "rg-1" });
const rule = (id, more) => ({ id, title_ko: `${id} 규칙`, title_en: `${id} rule`, type: "secret-store", source: "fdai", severity: "high", detect_only: true, exemption_allowed: true, on: true, judged: true, violated: 0, checked: 3, at_ms: 1, ...more });
const VAULTS = [hit("microsoft.keyvault/vaults", "kv-1"), hit("microsoft.keyvault/vaults", "kv-2")];
const answer = (rules, more) => ({ rules, findings: [], hits: {}, checked_at_ms: 1, scope: null, ...more });

test("a rule shows one state, and only a rule that found something needs work", () => {
  const { indexOf } = screen();
  const state = (more) => indexOf(answer([rule("a", more)])).rows[0].st;
  assert.equal(state({ violated: 2 }), "bad");
  assert.equal(state({}), "ok");
  assert.equal(state({ checked: 0 }), "none", "nothing was checked, so nothing is fine");
  assert.equal(state({ judged: false }), "none");
  assert.equal(state({ violated: 2, on: false }), "off");
});

test("a rule that FDAI does not evaluate is never shown as on, and never counts as a problem", () => {
  const { indexOf, addReference, problems } = screen();
  const ix = indexOf(answer([rule("a", { violated: 1 })], { hits: { a: [VAULTS[0]] } }));
  addReference(ix, [
    ["azure-builtin.1", "Key vaults should use a private link", "", "microsoft.keyvault.vaults", "azure_policy", "high"],
    ["kube-bench.cis-1.10.1-1-1.ensure-that-the-api-server-pod-file-is-safe-automated", "x", "", "kubernetes", "kube_bench", "medium"],
    ["kube-bench.cis-1.24.1-1-1.ensure-that-the-api-server-pod-file-is-safe-automated", "x", "", "kubernetes", "kube_bench", "medium"],
  ]);
  const more = ix.rows.filter((x) => x.id !== "a");
  assert.equal(more.length, 2, "the same rule of two CIS versions is one line");
  assert.ok(more.every((x) => !x.can && x.st === "ref"));
  assert.deepEqual(plain(problems(ix, []).map((o) => o.id)), ["a"]);
});

test("a finding of Azure Policy marks its catalog rule, and one without a catalog rule still gets a line", () => {
  const { indexOf, addReference } = screen();
  const finding = (id, title) => ({ id, title, source: "Azure Policy", severity: "medium", count: 1, at_ms: 1 });
  const ix = indexOf(answer([], { findings: [finding("azure-policy.1", "Key vaults should use a private link"), finding("azure-policy.2", "Something new")] }));
  addReference(ix, [["azure-builtin.1", "Key vaults should use a private link", "", "microsoft.keyvault.vaults", "azure_policy", "high"]]);
  assert.deepEqual(plain(ix.rows.map((x) => [x.id, x.st, x.by])), [["azure-builtin.1", "bad", "Azure Policy"], ["azure-policy.2", "bad", "Azure Policy"]]);
});

test("an exemption takes its resource out of the item, and the last one takes the item away", () => {
  const { indexOf, problems, st } = screen();
  const ix = indexOf(answer([rule("a", { violated: 2 })], { hits: { a: VAULTS } }));
  assert.equal(problems(ix, [])[0].n, 2);
  const exemption = (target, status = "active") => ({ rule_id: "a", status, target_node_id: target.id });
  st.exempt = [exemption(VAULTS[0])];
  assert.equal(problems(ix, [])[0].n, 1);
  st.exempt = VAULTS.map((v) => exemption(v));
  assert.equal(problems(ix, []).length, 0);
  st.exempt = VAULTS.map((v) => exemption(v, "revoked"));
  assert.equal(problems(ix, [])[0].n, 2, "an exemption that ended hides nothing");
});

test("a problem is hidden only when every rule behind it is off and nobody else reported it", () => {
  const { indexOf, problems, muted, st } = screen();
  st.ix = indexOf(answer([rule("a", { violated: 1, on: false })], { hits: { a: [VAULTS[0]] } }));
  const [item] = problems(st.ix, []);
  assert.equal(muted(item), true);
  assert.equal(muted({ ...item, az: [{}] }), false);
  st.ix.byId.get("a").on = true;
  assert.equal(muted(item), false);
});

test("the CVEs of one place are one item with the worst severity first", () => {
  const { packages } = screen();
  const cve = (id, product, severity, tier) => ({ cve_id: id, primary_product_name: product, severity, priority_tier: tier });
  const [item, ...rest] = packages([cve("CVE-1", "shop · lodash@4", "low", "P2"), cve("CVE-2", "shop · express@4", "critical", "P0"), cve("CVE-3", "shop · express@4", "low", "P2")]);
  assert.equal(rest.length, 0);
  assert.deepEqual([item.sev, item.n, item.cves, item.due], ["critical", 2, 3, 3]);
  assert.equal(item.pk[0].name, "express@4");
});

test("an answer counts as met only when it says so", () => {
  const { resultOf } = screen();
  const told = (satisfaction) => resultOf({ assessment_state: "operator_interviewed", satisfaction });
  assert.deepEqual(["satisfied", "violated", "mitigated", "unverified", "not_applicable", "unknown", undefined].map(told), ["ok", "bad", "bad", "bad", "out", "none", "none"]);
  assert.equal(resultOf({ assessment_state: "auto_violated" }), "bad");
  assert.equal(resultOf({ assessment_state: "awaiting_evidence" }), "wait");
  assert.equal(resultOf({}), "none");
});

test("a cell of an export cannot start a formula", () => {
  const { csvCell } = screen();
  assert.equal(csvCell("=1+1"), `"'=1+1"`);
  assert.equal(csvCell('a "b"'), '"a ""b"""');
});

test("every word table has Korean and English, and the English holds no Korean", () => {
  const source = read("02-words.js") + SHARED + SETUP;
  const pairs = [...source.matchAll(/\["((?:[^"\\]|\\.)*[가-힣](?:[^"\\]|\\.)*)", "((?:[^"\\]|\\.)*)"\]/g)];
  assert.ok(pairs.length > 150, String(pairs.length));
  for (const [, ko, en] of pairs) assert.ok(en && !/[가-힣]/.test(en), `${ko} -> ${en}`);
  for (const f of ["02-words.js", "03-names.js"]) assert.doesNotMatch(read(f), /[·—–“”]/, "plain punctuation only");
  assert.doesNotMatch(SHARED, /[·—–“”]/, "plain punctuation only");
});

test("every rule of the subscription guard has a short name, and every attack technique a name", () => {
  const catalog = (f) => JSON.parse(fs.readFileSync(path.join(__dirname, "../../rule-catalog/subscription-security", f), "utf8"));
  const names = read("03-names.js"), words = read("02-words.js"), rules = catalog("rules.json");
  const ids = (Array.isArray(rules) ? rules : rules.rules).map((x) => x.id);
  assert.equal(ids.length, 64);
  assert.deepEqual(ids.filter((id) => !names.includes(`"${id}": [`)), []);
  const techniques = new Set(catalog("mandatory-controls.json").controls.flatMap((c) => c.mitre_techniques));
  assert.deepEqual([...techniques].filter((id) => !words.includes(`"${id}": "`)), []);
});

test("values reach the page only through the function that takes out what could run", () => {
  for (const f of files) assert.doesNotMatch(read(f), /innerHTML|outerHTML|insertAdjacentHTML|document\.write/, f);
  assert.equal(files.map(read).join("").match(/new DOMParser/g).length, 1);
});
