// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Pure texts and rules of the settings screens (00c-settings-display-facts.js), run as shipped.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const dir = path.join(__dirname, "../templates/settings/scripts");
const window = {};
vm.runInNewContext(fs.readFileSync(path.join(dir, "00c-settings-display-facts.js"), "utf8"), { window });
const facts = window.fdaiSettingsFacts;
const plain = (v) => JSON.parse(JSON.stringify(v));

test("a probe is named after the check that ran, not after its id", () => {
  assert.match(facts.probeText("agent-events.store", { backend: "postgres" })[0][0], /이벤트 저장소/);
  assert.match(facts.probeText("audit.chain", {})[1][0], /해시 연결은 확인하지 않습니다/);
  assert.match(facts.probeText("audit.chain", { check: "hash_links" })[0][0], /해시 연결/);
  assert.equal(facts.probeText("postgres.state", {}), null);
});

test("no readiness reason shows a raw code", () => {
  for (const code of ["collector_not_yet_observed", "graph_permission_not_checked", "metrics_query_failed", "something_new"]) {
    const [ko, en] = facts.readinessReason(code);
    assert.ok(ko && en && !ko.includes("_") && !en.includes("_"), code);
  }
  assert.match(facts.readinessReason("aks_private_cluster_outbound_connector_required (2 clusters)")[0], /2개/);
});

test("the active T1 model is the bound one, and an unmeasured model is not healthy", () => {
  const payload = {
    bound_deployment: "luna",
    routing: {
      selected_deployment: "verifier",
      candidates: [
        { deployment: "verifier", status: "unmeasured", samples: 0, total_p50_ms: null },
        { deployment: "luna", status: "measured", samples: 8, total_p50_ms: 700 },
      ],
    },
  };
  const active = facts.activeT1Model(payload);
  assert.equal(active.deployment, "luna");
  assert.equal(active.isProbePick, false);
  assert.deepEqual(plain(facts.t1PoolCounts(payload.routing.candidates)), { healthy: 1, unmeasured: 1, total: 2 });
  assert.equal(facts.activeT1Model({ bound_deployment: null, routing: payload.routing }).deployment, null);
});

test("a service without an address is left out of the health ratio", () => {
  assert.equal(facts.serviceHealthText({ services_total: 6, services_expected: 2, services_healthy: 2, services_measured: 2 }), "2 / 2 정상 · 주소 미설정 4개");
});

test("a license without a record is not measured", () => {
  assert.equal(facts.licenseText({ notice: "none", observed_at: "" })[0], "미측정");
  assert.equal(facts.licenseText({ notice: "none", observed_at: "2026-12-24T00:00:00Z" })[0], "정상 (특이사항 없음)");
});

test("a source build does not claim a Hub signature check", () => {
  assert.doesNotMatch(facts.signatureStage("source").label, /Hub/);
});

test("the storage summary reads the fields that the shell's storage doctor returns", () => {
  const settings = fs.readFileSync(path.join(dir, "07-provision-and-delivery_parts/part02.js"), "utf8");
  const shell = fs.readFileSync(path.join(__dirname, "../assets/js/shell/09-extensions.js"), "utf8");
  assert.match(settings, /info\.local\.bytes/);
  assert.match(settings, /fdaiStorageDoctor\.clearTransientCaches\(\)/);
  assert.match(shell, /local: loc/);
  assert.match(shell, /clearTransientCaches\(\) \{/);
});

test("a failed delivery states only the cause that the record shows", () => {
  const failed = { state: "failed", channel_kind: "teams", conversation_id: "alert:abc", last_error_code: "http_403" };
  const off = facts.deliveryText({ ...failed, error_detail: "WorkflowTriggerIsNotEnabled" });
  assert.equal(off.title, "Teams 경보 알림 · 전달 실패");
  assert.match(off.summary[0], /워크플로가 꺼져/);
  assert.match(off.next[0], /워크플로 앱에서[\s\S]*켜기/);
  const teams = (last_error_code) => facts.deliveryText({ ...failed, last_error_code });
  assert.match(teams("http_404").summary[0], /찾을 수 없습니다/);
  assert.match(teams("http_403").next[0], /채널에 웹후크 경고 보내기/);
  assert.match(teams("webhook_transport_error").summary[0], /연결하지 못했습니다/);

  const unknown = facts.deliveryText({ ...failed, last_error_code: "circuit_open" });
  assert.match(unknown.summary[0], /기록된 오류/);
  assert.doesNotMatch(unknown.summary[0] + unknown.next[0], /circuit|워크플로/);
  assert.match(facts.deliveryText({ state: "failed" }).summary[0], /기록되지 않았습니다/);

  const done = facts.deliveryText({ state: "delivered", channel_kind: "slack" });
  assert.equal(done.title, "Slack 알림 · 전달 완료");
  assert.equal(done.next, null);
});

test("a storage size of 1024 MB or more is shown in GB", () => {
  assert.equal(facts.sizeText("1848 MB"), "1.8 GB");
  assert.equal(facts.sizeText("364.5 MB"), "364.5 MB");
  assert.equal(facts.sizeText(null), "");
});
