// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";
// Title, status and evaluation logic of the incident and chart point drawer, run as shipped.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ROOT = path.join(__dirname, "..");
const read = (file) => fs.readFileSync(path.join(ROOT, file), "utf8");
const block = (name, file) => {
  const m = read(file).match(new RegExp(`// <${name}>([\\s\\S]*?)// </${name}>`));
  assert.ok(m, `${name} block exists`);
  return m[1];
};
const NAMES = [
  "ovFindingTitleKo", "ovFindingProblemKo", "ovIncidentStatusKo", "ovCleanRuleText", "ovSameRuleViolations",
  "ovApprovalState", "ovFixCorrelationId", "ovIsViolationPoint", "ovFindingFromPoint",
  "ovIsEventIncident", "opsAlertEvidence", "opsReadAlert",
];
const code = block("fdai-rule-text", "templates/shared/rule-text.js") + block("fdai-alert-text", "templates/shared/alert-text.js") + block("ov-finding-text", "templates/overview/scripts/10-finding-drawer.js");
const ov = vm.runInNewContext(`(() => {
  const ovHumanize = { ruleId: (id) => "규칙:" + id };
  const extractRgFromArmPath = () => "";
  ${code}
  return { ${NAMES.join(", ")} };
})()`);
const plain = (v) => JSON.parse(JSON.stringify(v));

test("a title says what is wrong and where, for every kind of recorded incident", () => {
  assert.equal(ov.ovFindingTitleKo({ rule_id: "object-storage.https-only.required", affected_resource: "stfdai", affected_count: 1 }).endsWith("미준수 · stfdai"), true);
  assert.equal(ov.ovFindingTitleKo({ rule_id: "azure-policy.e71308d3-144b-4262-b144-efdc3cc90517", affected_resource: "workers", affected_count: 13 }), "서브넷 NSG 연결 미준수 · workers 외 12개");
  assert.equal(ov.ovFindingTitleKo({ rule_id: "azure-policy.00000000-0000-0000-0000-000000000000", affected_resource: "vm-a", affected_count: 1 }), "Azure Policy (00000000) 미준수 · vm-a");
  assert.equal(ov.ovFindingTitleKo({ statement: "Microsoft Defender for Key Vault should be enabled", resource_type: "subscription", affected_count: null }), "Key Vault용 Microsoft Defender 보호 플랜 비활성화 · Azure 구독 전체");
});

test("a Defender rule id without its sentence is never shown as a raw id", () => {
  assert.equal(ov.ovFindingProblemKo({ rule_id: "defender.assessment.authentication-should-be-enabled-on-azure-container-apps" }), "Container Apps 인증 비활성화");
  assert.equal(ov.ovFindingProblemKo({ rule_id: "defender.assessment.some-new-check" }), "Some new check");
});

test("an outage is something that happened, and a setting finding is not", () => {
  const incident = (rule_id) => ov.ovIsEventIncident({ rule_id, observation_class: "incident" });
  assert.equal(incident("fdai.alert.resource_health_outage"), true);
  assert.equal(incident(""), false);
  assert.equal(ov.ovIsEventIncident({ statement: "Container restart spike", observation_class: "incident" }), true);
  assert.equal(incident("defender.assessment.some-new-check"), false);
  assert.equal(ov.ovIsEventIncident({ rule_id: "fdai.alert.resource_health_outage" }), false);
  assert.ok(ov.opsAlertEvidence("fdai.alert.attack_stage_chain"));
  assert.equal(ov.opsAlertEvidence("object-storage.https-only.required"), null);
  assert.equal(ov.opsAlertEvidence("toString"), null);
});

test("an altered audit entry and the AI account checks have readable titles in both languages", () => {
  const read = (alert) => plain(ov.opsReadAlert(alert));
  const altered = read({ title: "Audit entry 143816 was changed after it was written", category: "agent_issue" });
  assert.deepEqual(altered.title, ["감사 기록 143816번의 무결성 확인 실패", "Audit entry 143816 failed its integrity check"]);
  const removed = read({ title: "Audit entry 143816 was removed after it was written", category: "agent_issue" });
  assert.deepEqual(removed.title, ["감사 기록 143816번이 지워짐", "Audit entry 143816 was removed"]);
  const oldest = read({ title: "The oldest audit entries were removed after they were written", category: "agent_issue" });
  assert.deepEqual(oldest.title, ["가장 오래된 감사 기록이 지워짐", "The oldest audit entries were removed"]);
  assert.match(read({ title: "raw", category: "fdai.mon.al-08" }).title[0], /^승인되지 않은 구독·리전/);
  assert.match(read({ title: "raw", category: "fdai.mon.al-20" }).title[0], /^승인되지 않은 AI 모델/);
});

test("an incident without a rule or sentence says so and invents nothing", () => {
  assert.equal(ov.ovFindingProblemKo({}), "");
  assert.equal(ov.ovFindingTitleKo({}), "내용이 기록되지 않은 장애");
  assert.equal(ov.ovFindingTitleKo({ affected_resource: "gpu-validation", affected_count: 1 }), "내용이 기록되지 않은 장애 · gpu-validation");
});

test("an open incident is unresolved, and any other state keeps its recorded name", () => {
  assert.equal(ov.ovIncidentStatusKo({ raw_status: "open", status: "진행 중" }), "미해결");
  assert.equal(ov.ovIncidentStatusKo({ raw_status: "resolved", status: "해결됨" }), "해결됨");
});

test("catalog text loses code marks, the evaluation snapshot and the template id", () => {
  assert.equal(ov.ovCleanRuleText("`remediate.storage-https-only` 템플릿을 통해 HTTPS 전용으로 전환"), "HTTPS 전용으로 전환");
  assert.equal(ov.ovCleanRuleText("HIL 승인을 거치는 `remediate.aks-private` 조치로 프라이빗 전환"), "프라이빗 전환");
  assert.equal(ov.ovCleanRuleText("공용 API 서버 [실제 운영 평가 현황: 위반 2]"), "공용 API 서버");
});

test("a target missing from an incomplete sample is unknown, not compliant", () => {
  const complete = { violated: 2, sample_violated_resources: ["resource:s/a", "resource:s/b"] };
  assert.deepEqual(plain(ov.ovSameRuleViolations(complete, "s/a")), { others: ["resource:s/b"], violated: 2, complete: true, targetViolates: true });
  assert.equal(ov.ovSameRuleViolations(complete, "s/c").targetViolates, false);
  assert.equal(ov.ovSameRuleViolations({ violated: 9, sample_violated_resources: ["s/a"] }, "s/c").targetViolates, null);
});

test("an approval counts only while it waits, and a partial queue never proves there is none", () => {
  const finding = { rule_id: "r", target_ref: "resource:s/a" };
  const item = { rule_id: "r", target_resource_ref: "s/a", expired: false, status: "pending" };
  assert.equal(ov.ovApprovalState({ items: [item], total_count: 1 }, finding), "pending");
  assert.equal(ov.ovApprovalState({ items: [], total_count: 0 }, finding), "none");
  assert.equal(ov.ovApprovalState({ items: [], total_count: 5 }, finding), "");
  // An approval that ended is not "none": it was asked for, and it is over.
  assert.equal(ov.ovApprovalState({ items: [{ ...item, expired: true }], total_count: 1 }, finding), "closed");
  for (const status of ["rejected", "closed", "cancelled", "completed"]) {
    assert.equal(ov.ovApprovalState({ items: [{ ...item, status }], total_count: 1 }, finding), "closed", status);
  }
  assert.equal(ov.ovApprovalState(null, finding), "");
});

test("only a rule evaluation with a violation reason opens as a violation", () => {
  const pt = { rule_id: "r", reason: "missing_required_tag:owner", action_kind: "control_loop.t0_evaluate" };
  assert.equal(ov.ovIsViolationPoint(pt), true);
  assert.equal(ov.ovIsViolationPoint({ ...pt, reason: "resolved" }), false);
  assert.equal(ov.ovIsViolationPoint({ ...pt, action_kind: "inventory.upsert" }), false);
  assert.equal(ov.ovIsViolationPoint({ ...pt, rule_id: "" }), false);
});

test("a finding without recorded details is not called an incident", () => {
  assert.equal(ov.ovFindingTitleKo({ observation_class: "finding" }), "내용이 기록되지 않은 발견 사항");
});

test("fix requests for two resources of one rule have different trace IDs", () => {
  const id = (target_ref) => ov.ovFixCorrelationId({ rule_id: "object-storage.https-only.required", target_ref });
  assert.match(id("s/g/a"), /^finding-object-storage-https-only-required-[0-9a-f]{8}$/);
  assert.notEqual(id("s/g/a"), id("s/g/b"));
  assert.equal(id("resource:S/G/a/"), id("s/g/a"));
  // The server accepts at most 128 characters.
  assert.ok(ov.ovFixCorrelationId({ rule_id: "r".repeat(300), target_ref: "s/a" }).length <= 128);
});
