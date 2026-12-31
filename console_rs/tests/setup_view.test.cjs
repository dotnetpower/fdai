// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Rules of the deployment, scope, environment and diagnostics screens (00d-setup-view.js), run as shipped:
// what counts as confirmed, as a problem and as unknown, and what the detail panel says about it.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { sharedTime } = require("./shared_time.cjs");

const dir = path.join(__dirname, "../templates/settings/scripts");
function load(lang) {
  const window = { fdaiTime: sharedTime({ lang }), fdaiV1I18n: { t: (ko, en) => (lang === "en" ? en : ko) } };
  const document = { documentElement: { lang, getAttribute: () => "Asia/Seoul" } };
  for (const file of ["00c-settings-display-facts.js", "00d-setup-view.js"]) {
    vm.runInNewContext(fs.readFileSync(path.join(dir, file), "utf8"), { window, document, Intl, Date });
  }
  return window.fdaiSetupView;
}
const view = load("ko");
const NOW = Date.parse("2026-12-29T00:00:00Z");
const HOUR = 3600;
const probe = (probe_id, status = "passed", more = {}) => ({ probe_id, status, latency_ms: 2, ...more });
const provisioned = (more = {}) => ({
  data: {
    entitlement: { notice: "none", observed_at: "2026-12-28T23:00:00Z" },
    latest_progress_run: { run_id: "inventory.1", recorded_at: "2026-12-28T23:00:00Z", stage: "complete", state: "complete" },
    preflight: [{ key: "environment-profile", payload: { profile: null, revision: 380 }, updated_at: "2026-12-28T23:00:00Z" }],
    snapshots: [{ id: "s1", source: "ontology_resource", status: "promoted", resource_count: 10, link_count: 4, promoted_at: "2026-12-28T23:50:00Z" }],
    startup_readiness: { payload: { decision: "ready", missing_probe_ids: [], recorded_at_s: NOW / 1000 - HOUR, results: [probe("audit.chain"), probe("agent-events.store")] } },
    ...more,
  },
});
const stage = (result, n) => result.stages.find((s) => s.id.startsWith(`stage-${n}-`));

test("a step without a stored result is not called done and not called a problem", () => {
  const result = view.provision(provisioned(), "hub", NOW);
  assert.equal(result.stages.length, 7);
  // The preflight record exists but holds no profile, and an image signature is never stored.
  assert.deepEqual([2, 3].map((n) => stage(result, n).state), ["unknown", "unknown"]);
  assert.equal(result.attention, 0);
  assert.equal(result.confirmed, result.stages.filter((s) => s.state === "ok").length);
  assert.ok(result.confirmed < 7);
});

test("a probe that is missing from the startup check is a gap, not a pass", () => {
  const result = view.provision(provisioned({ startup_readiness: { payload: { decision: "not_ready", missing_probe_ids: ["postgres.state"], recorded_at_s: NOW / 1000, results: [probe("audit.chain")] } } }), "hub", NOW);
  assert.equal(`${result.checks.ok}/${result.checks.total}`, "1/2");
  assert.equal(stage(result, 4).state, "check");
  assert.ok(result.attention >= 1);
});

test("nothing recorded is unknown everywhere, never a success", () => {
  for (const payload of [null, {}, { data: {} }, { data: { startup_readiness: null, snapshots: null } }]) {
    const result = view.provision(payload, "offline", NOW);
    assert.equal(result.confirmed, 0);
    assert.equal(result.inventory, null);
    assert.equal(result.run, null);
    assert.equal(result.license.text, "");
  }
});

test("every step has its own detail, in both languages, without raw codes", () => {
  for (const lang of ["ko", "en"]) {
    for (const row of load(lang).provision(provisioned(), "hub", NOW).stages) {
      const { title, badge, summary, sections = [], next } = row.drawer;
      const text = JSON.stringify([title, badge.text, summary, sections, next]);
      assert.ok([].concat(summary).filter(Boolean).length >= 1, row.id);
      assert.ok(!/undefined|\[object|null_|promoted|ontology_resource/.test(text), text);
      if (lang === "en") assert.ok(!/[가-힣]/.test(text), text);
    }
  }
});

test("a list that the server did not send is unmeasured, not zero", () => {
  assert.equal(view.onboarding({ data: { onboarding: {} } }, NOW).missingResources, null);
  assert.equal(view.onboarding({ data: { onboarding: { missing_resources: [], missing_role_assignments: [{ role: "Reader" }] } } }, NOW).missingResources, 0);
  assert.equal(view.onboarding({ data: { onboarding: { missing_resources: [], missing_role_assignments: [{ role: "Reader" }] } } }, NOW).missingRoles, 1);
  assert.doesNotMatch(JSON.stringify(view.onboarding({ data: { onboarding: { missing_resources: [{}], missing_role_assignments: [{ role: "Reader" }] } } }, NOW).rows), /\[object/);
});

test("a failed collector is a failure, a collector that is not set up is only missing", () => {
  const result = view.collectors({ checked_at: "2026-12-28T23:00:00Z", collectors: [
    { id: "audit.chain", status: "live", probe_status: "passed", latency_ms: 1 },
    { id: "identity.config", status: "live", probe_status: "failed" },
    { id: "case-history-collector", status: "unmeasured", failure_class: "case_history_unconfigured" },
  ] });
  assert.deepEqual([result.ok, result.check, result.unknown], [1, 1, 1]);
  assert.equal(result.rows[0].id, "collector:identity.config", "the failure is first");
  assert.doesNotMatch(result.rows.map((r) => r.sub + r.raw.reason).join(), /_/);
});

test("a service without an address is left out; one that does not answer is a problem", () => {
  const result = view.services({ services: [
    { service: "fdai-isolated-executor", port: 8013, expected: false, measurement_state: "not-measured" },
    { service: "fdai-operator-service", port: 8010, expected: true, measurement_state: "measured", status: "healthy", http_status: 200, latency_ms: 2 },
    { service: "fdai-core-control-plane", port: 8014, expected: true, measurement_state: "not-measured" },
  ] }, "now");
  assert.deepEqual([result.ok, result.expected, result.outside], [1, 2, 1]);
  assert.deepEqual([...result.bad.map((r) => r.service)], ["fdai-core-control-plane"]);
  assert.equal(result.rows.at(-1).service, "fdai-isolated-executor");
});

test("blocked collection comes before partial, and every gap says what to do", () => {
  const result = view.readiness({ domains: [
    { domain: "inventory", status: "ready" },
    { domain: "cost", status: "partial", reasonCode: "collector_not_yet_observed", adminHandoffCli: "az example" },
    { domain: "rbac", status: "degraded", reasonCode: "something_new", adminHandoffCli: "az example" },
    { domain: "brand-new", label: "New", labelKo: "새 항목", status: "not_configured" },
  ] });
  assert.deepEqual([...result.rows.map((r) => r.domain)], ["rbac", "cost", "brand-new", "inventory"]);
  assert.deepEqual([result.ok, result.check, result.total], [1, 2, 4]);
  for (const row of result.rows.slice(0, 3)) assert.ok(row.drawer.next.steps[0], row.id);
  assert.equal(result.rows[2].title, "새 항목");
  assert.equal(result.rows[3].command, "");
});
