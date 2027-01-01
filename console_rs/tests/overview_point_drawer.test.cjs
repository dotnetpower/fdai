// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Text of one chart point: what it means, what it does not mean and what to do next.
   The pure block is executed from the template source; nothing here touches a network or a DOM. */
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const FILE = path.join(__dirname, "../templates/overview/scripts/11-point-drawer.js");
const NAMES = ["OV_POINT_KIND", "ovIsSignalPoint", "ovPointReason", "ovPointTarget", "ovPointTitle", "ovPointBadge", "ovPointLead",
  "ovPointRepeats", "ovPointSolved", "ovFlowWindow", "ovPointNext"];

function load({ queueOff = false } = {}) {
  const block = fs.readFileSync(FILE, "utf8").split("// <ov-point-text>")[1].split("// </ov-point-text>")[0];
  // The shared words of a log signal, from the template as well.
  const shared = fs.readFileSync(path.join(__dirname, "../templates/shared/rule-text.js"), "utf8");
  const log = ["opsLogSignal", "opsLogReading"].map((name) => shared.match(new RegExp(`function ${name}\\([\\s\\S]*?\\n    \\}`))[0]).join("\n");
  const signals = fs.readFileSync(path.join(__dirname, "../templates/shared/signal-text.js"), "utf8");
  return vm.runInNewContext(`(() => { ${signals}; ${log}; ${block}; return { ${NAMES.join(", ")} }; })()`, {
    OV_ALERT_RULE_KO: { "fdai.alert.resource_health_outage": "Azure 쪽 문제로 리소스 중단" },
    opsReasonKo: () => "",
    opsRuleNameKo: (id) => (id === "storage.tls" ? "스토리지 TLS 버전" : ""),
    ovWholeSubscriptionKo: () => "Azure 구독 전체",
    ovBuildItemUrl: (panel, item) => `/${panel}?item=${item}`,
    ruleFixHref: (id) => `/governance/rules?item=${id}`,
    ovPanelOff: () => queueOff,
    ovHumanize: { ruleId: (id) => id, action: (kind) => `기록 ${kind}`, resourceType: (type) => type, remediationAction: (kind) => kind },
  });
}

const REF = "scope-0a1b/resource-group/rg-app/providers/microsoft.app/containerapps/ca-core";
const point = (kind, fields) => ({ id: "7", seq: 7, action_kind: kind, source_table: "audit_log", correlation_id: "flow-1", severity: "high", mode: "shadow", ...fields });
const labels = (next) => [...next.links].map((link) => link.label);

test("a point names what happened and never shows its internal code", () => {
  const f = load();
  const anomaly = "anomaly on scope-0a1b/resource-group/rg-app";
  assert.equal(f.ovPointTitle(point("control_loop.t0_evaluate", { reason: anomaly, rule_id: "signal.anomaly" })), "로그 오류가 평소보다 급증함: 확인 필요로 판정");
  assert.equal(f.ovPointTitle(point("agent.anomaly", { reason: "cpuPercentage is 93.1, usually 22.4" })), "CPU 사용률 93.1 (평소 22.4)");
  assert.equal(f.ovPointTitle(point("agent.anomaly", { reason: "log_error_rate_syslog is 0.0015, usually 0.0" })), "syslog 로그의 오류 비율 0.15%, 평소 0%");
  assert.equal(f.ovPointTitle(point("control_loop.compliant", { rule_id: "storage.tls" })), "문제 해소: 스토리지 TLS 버전");
  assert.equal(f.ovPointTitle(point("incident.open", { rule_id: "fdai.alert.resource_health_outage" })), "장애 등록: Azure 쪽 문제로 리소스 중단");
  assert.equal(f.ovPointTitle(point("agent.handoff-escalation", { correlation_id: "agent:Bragi" })), "Bragi 에이전트 상태를 사람에게 알림");
  for (const kind of Object.keys(f.OV_POINT_KIND)) {
    const title = f.ovPointTitle(point(kind, { reason: anomaly }));
    assert.ok(title && !title.includes(kind) && !/undefined|null/.test(title), `${kind}: ${title}`);
    assert.ok(f.ovPointLead(point(kind, {})), `${kind} has a first sentence`);
  }
});

test("a title without a recorded rule or reason does not end with a colon", () => {
  assert.equal(load().ovPointTitle(point("agent.prospective-lineage", {})), "예상 결과 기록");
});

test("the first sentence does not turn a record into an incident or a change", () => {
  const f = load();
  assert.match(f.ovPointLead(point("agent.drift", { correlation_id: "readiness" })), /Azure 설정이 바뀌었다는 뜻이 아닙니다/);
  assert.match(f.ovPointLead(point("agent.rollback", {}), { row: { idempotency_key: "x:prepared" } }), /실제로 되돌린 것은 아닙니다/);
  assert.match(f.ovPointLead(point("agent.action_run.awaiting_approval", {})), /관찰 전용이라 승인해도 리소스는 바뀌지 않습니다/);
  assert.doesNotMatch(f.ovPointLead(point("agent.action_run.awaiting_approval", { mode: "enforce" })), /관찰 전용/);
  assert.match(f.ovPointLead(point("agent.event", {}), { trace: { span_total: 1 } }), /알림은 없습니다/);
});

test("every kind of record an agent writes has plain words", () => {
  const f = load();
  const title = (kind, fields) => f.ovPointTitle(point(kind, fields));
  assert.equal(title("agent.cost-anomaly", { reason: "Foundry Models cost 0.67 USD, usually 0.00. Below the alert minimum of 10 USD a day" }), "Foundry Models 하루 비용 0.67달러, 평소 0.00달러 (알림 기준 10달러보다 적음)");
  assert.equal(title("agent.anomaly", { reason: "AverageResponseTime is at a critical level: 21980.88" }), "평균 응답 시간 21,980.88 ms, 위험 수준");
  assert.equal(title("hil.requested", { reason: "requested", rule_id: "storage.tls" }), "승인 요청: 스토리지 TLS 버전");
  assert.equal(title("pantheon.deliberation.sealed", {}), "에이전트들이 논의한 결과를 저장함");
  for (const kind of ["agent.cost-anomaly", "agent.issue", "agent.action_run.expired", "hil.requested", "hil.approved", "hil.timeout"]) assert.match(f.ovPointLead(point(kind, {})), /니다\.$/, kind);
});

test("an approval request of a problem that is over asks for nothing", () => {
  const over = { trace: { spans: [{ kind: "control_loop.compliant" }] }, queue: { items: [], total_count: 250 } };
  assert.match(load().ovPointNext(point("agent.action_run.awaiting_approval", { rule_id: "storage.tls" }), over, []).text, /할 일은 없습니다/);
});

test("the target comes from the point, then its trace, and is not guessed", () => {
  const f = load();
  const target = f.ovPointTarget(point("agent.anomaly", {}), { trace: { target_resource_ref: REF } });
  assert.deepEqual({ ...target }, { ref: REF, name: "ca-core", type: "microsoft.app/containerapps", group: "rg-app" });
  assert.equal(f.ovPointTarget(point("agent.anomaly", { reason: "anomaly on scope-0a1b" })).name, "Azure 구독 전체");
  assert.equal(f.ovPointTarget(point("agent.anomaly", { reason: "no resource here" }), {}), null);
  // An Azure name may hold spaces, but a sentence ends the reference at the first one.
  const spaced = f.ovPointTarget(point("inventory.upsert", { resource_ref: REF.replace("ca-core", "failure anomalies - ca-core") }));
  assert.equal(spaced.name, "failure anomalies - ca-core");
  assert.equal(f.ovPointTarget(point("agent.anomaly", { reason: `anomaly on ${REF} today` })).name, "ca-core");
});

test("the next step follows the current state of the approval, incident or problem", () => {
  const f = load();
  const ask = point("agent.action_run.awaiting_approval", { resource_ref: REF });
  const waiting = { correlation_id: "flow-1", status: "pending", expired: false, approval_id: "ap-1" };
  assert.equal(labels(f.ovPointNext(ask, { queue: { items: [waiting], total_count: 1 } }, []))[0], "승인 요청 열기");
  assert.match(f.ovPointNext(ask, { queue: { items: [], total_count: 0 } }, []).text, /할 일은 없습니다/);
  assert.match(f.ovPointNext(ask, { queue: { items: [], total_count: 250 } }, []).text, /현재 상태를 확인/, "a partly read queue proves nothing");
  assert.ok(!labels(load({ queueOff: true }).ovPointNext(ask, {}, [])).includes("승인 요청 화면 열기"));

  const opened = point("incident.open", {});
  const closed = { ...point("incident.transition", { reason: "resolved" }), seq: 9 };
  assert.match(f.ovPointNext(opened, null, [opened]).text, /현재 상태와 조치/);
  assert.match(f.ovPointNext(opened, null, [opened, closed]).text, /해결되었습니다/);

  const cleared = { trace: { spans: [{ kind: "control_loop.t0_evaluate" }, { kind: "control_loop.compliant" }] } };
  assert.match(f.ovPointNext(point("agent.action_run.planned", { rule_id: "storage.tls" }), cleared, []).text, /이후 해소되었습니다/);
  assert.ok(labels(f.ovPointNext(point("agent.anomaly", { resource_ref: REF }), {}, [])).length <= 3);
});

test("a long flow shows eight steps around the open one and counts the rest", () => {
  const f = load();
  const spans = Array.from({ length: 20 }, (_v, i) => ({ audit_seq: i }));
  const view = (seq) => { const w = f.ovFlowWindow(spans, seq); return [w.before, w.part.length, w.after]; };
  assert.deepEqual(view(0), [0, 8, 12]);
  assert.deepEqual(view(10), [6, 8, 6]);
  assert.deepEqual(view(19), [12, 8, 0]);
  assert.deepEqual([f.ovFlowWindow(spans.slice(0, 3), 1).part.length, f.ovFlowWindow([], 1).after], [3, 0]);
});
