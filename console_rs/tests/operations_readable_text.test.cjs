// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Readable text and list rules of the operations screens (16-readable-text.js and shared/rule-text.js), run as shipped.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { sharedTime } = require("./shared_time.cjs");

const source = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/16-readable-text.js"), "utf8");
const shared = fs.readFileSync(path.join(__dirname, "../templates/shared/rule-text.js"), "utf8");
const block = (name, from = source) => {
  const m = from.match(new RegExp(`// <${name}>([\\s\\S]*?)// </${name}>`));
  assert.ok(m, `${name} block exists`);
  return m[1];
};
const NAMES = [
  "opsRuleNameKo", "opsReasonKo", "opsIncidentStateKo", "opsAlertTitleKo", "maskSubscriptionIds", "normalizeAuditItemId",
  "opsRuleTitleKo", "isSecurityBaselineRule", "baselineVersionText", "baselineCompliantText", "baselineAbstainedText", "groupBaselinesByRule",
  "compareBaselineRows", "compareVulnRiskRows", "matchesOpsScope", "opsPresentFilterOptions", "opsPolicyNameFromTitle", "isHashedResourceName",
  "opsPlanForEdition", "opsInspectOnlyTexts", "isHiddenLinkedIncident", "opsUnmetPolicyKo", "opsAgentNotes", "opsPersonReason",
  "opsStillOpenNote", "opsChecksNote", "opsDecisionRefused", "OPS_ROLLBACK_WAYS", "OPS_OTHER_ACTION_NAMES", "OPS_ACTION_NAMES", "opsStopText", "opsRollbackText", "opsImpactText", "OPS_INCIDENT_ENDINGS", "opsStateSetByPerson", "opsIncidentEnding", "opsIncidentPhases", "opsClosedChecklist",
];
const code = [block("fdai-rule-text", shared), ...["fdai-ops-readable-text", "fdai-ops-list-logic", "fdai-ops-incident-plan"].map((n) => block(n))].join("\n");
const ops = vm.runInNewContext(`(() => {${fs.readFileSync(path.join(__dirname, "../templates/shared/signal-text.js"), "utf8")}\n${code}\nreturn { ${NAMES.join(", ")} };})()`);
const plain = (v) => JSON.parse(JSON.stringify(v));
const SUB = "11111111-2222-3333-4444-555555555555";

test("an approval request shows what the agent saw and what the change does", () => {
  const notes = ops.opsAgentNotes({
    reason: "percentage_cpu is 95.0, usually 40.0",
    summary: "Shadow mode: no resource changes. Changes instance count from 2 to 3. Costs about 86 USD more each month at list price.",
  }, () => "CPU 사용률");
  assert.equal(notes.reason[0], "CPU 사용률 값이 95.0입니다. 평소에는 40.0입니다.");
  assert.equal(notes.reason[1], "CPU usage 95%, usually 40%");
  assert.deepEqual(plain(notes.effect), ["인스턴스 수: 2 → 3 · 정가 기준 월 약 86 USD 증가", "instance count: 2 → 3 · about 86 USD more each month at list price"]);
  assert.deepEqual(plain(ops.opsAgentNotes({ reason: "log_error_rate_syslog is 0.0015, usually 0.0" }).reason),
    ["syslog 로그의 오류 비율 0.15%, 평소 0%", "Error rate in the log syslog 0.15%, usually 0%"]);
  assert.deepEqual(plain(ops.opsAgentNotes({ reason: "other" })), { reason: ["other", "other"], effect: null });
  assert.deepEqual(plain(ops.opsAgentNotes(null)), { reason: null, effect: null });
});

test("what chat wrote into a request is also English", () => {
  const files = ["planned_orders.rs", "revision_orders.rs", "waf_orders.rs", "retention_orders.rs"]
    .map((name) => fs.readFileSync(path.join(__dirname, "../src/domains/chat", name), "utf8")).join("\n");
  // Every fixed text of the chat forms, read from the source, so that a new one cannot stay Korean.
  const texts = [...files.matchAll(/"(rollback_ref|stop_condition|blast_radius)": (.+),\n/g)]
    .flatMap(([, key, value]) => [...value.matchAll(/"([^"]*[가-힣][^"]*)"/g)].map((m) => [key, m[1].replace(/\{\w+\}/, "ops.start-vm")]));
  assert.ok(texts.length >= 10, `${texts.length} texts`);
  const show = { rollback_ref: ops.opsRollbackText, stop_condition: ops.opsStopText, blast_radius: (summary) => ops.opsImpactText({ summary }) };
  for (const [key, text] of texts) {
    const [ko, en] = show[key](text);
    assert.ok(ko.includes(text) && !/[가-힣]/.test(en), `${text}: ${en}`);
  }
});

test("a decision that did not settle a request says why", () => {
  const note = (text) => ops.opsStillOpenNote({ note: text });
  assert.match(note("Another person than the one who asked must approve.")[0], /다른 사람이 승인해야 합니다/);
  assert.match(note("Another person must approve too.")[0], /다시 승인했습니다/);
  assert.match(note("1 of 2 people approved. Another person must approve.")[0], /^2명 중 1명이 승인했습니다/);
  assert.equal(ops.opsStillOpenNote({}), null);
  // The notes come from the Core. A new wording there must not reach the page untranslated.
  const core = fs.readFileSync(path.join(__dirname, "../../services_rs/core-control-plane/src/agent_runtime/agents/people.rs"), "utf8");
  for (const known of ["Another person than the one who asked must approve.", "Another person must approve too.", "This decision is not known.", "The checks before the approval are not done yet.", "{} of {needed} people approved."]) {
    assert.ok(core.includes(known), known);
  }
});

test("the change of an app in a cluster reads as a sentence", () => {
  const effect = (text) => ops.opsAgentNotes({ summary: `Changes one resource after your approval. The dry run shows: ${text}.` }).effect[0];
  assert.equal(effect("replica count from 2 to 3"), "복제본 수: 2 → 3");
  assert.equal(effect("running replicas from running_since_before_the_request to restarted"), "실행 중인 복제본을 새것으로 바꿈");
  assert.equal(effect("the revision that serves the requests from web--b to the settings of web--a"), "요청을 처리하는 리비전: web--b → web--a의 설정으로 만든 새 리비전");
  assert.equal(effect("the application gateway in front of the web servers from none to one in the new subnet 10.61.0.0/24, closed to the internet"),
    "웹 서버 앞의 Application Gateway: 없음 → 새 서브넷 10.61.0.0/24에 1개, 인터넷에는 닫힌 상태");
  assert.equal(effect("the logs from not sent, audit off to sent to the workspace log-central, charged by amount, audit on"),
    "로그: 보내지 않음, 감사 꺼짐 → 작업 영역 log-central에 보냄(보낸 양만큼 요금 발생), 감사 켜짐");
  assert.equal(effect("the size of the app from 0.5 CPU and 1Gi to 0.25 CPU and 0.5Gi"), "앱 크기: CPU 0.5, 메모리 1Gi → CPU 0.25, 메모리 0.5Gi");
  assert.equal(effect("the version of the app from web:1.3 to web:1.2"), "앱 이미지: web:1.3 → web:1.2");
  assert.equal(effect("retentionInDays from 90 to 30"), "로그 보관 일수: 90 → 30");
  assert.equal(effect("the disk from 4 GB that no machine uses to deleted, with a snapshot of it kept"), "디스크: 쓰는 곳이 없는 4 GB → 삭제하고 스냅샷은 보관");
  assert.equal(effect("the security rule web from no such rule to Deny Inbound Tcp, source Internet, destination *, port 8080, priority 1000"),
    "보안 규칙 web: 없음 → 차단, 들어오는 연결, Tcp, 출발지 Internet, 목적지 *, 포트 8080, 우선순위 1000");
  assert.equal(effect("the role of the identity from Contributor on the whole subscription to not assigned"), "ID의 구독 역할: 구독 전체에 Contributor → 없음");
  assert.equal(effect("zone redundancy from off to on"), "영역 이중화: 꺼짐 → 켜짐");
  assert.equal(effect("the firewall rules from CVE-2026-105519: a rule that only logs to CVE-2026-105519: a rule that blocks"),
    "WAF 규칙: CVE-2026-105519 기록만 하는 규칙 → CVE-2026-105519 차단하는 규칙");
  assert.equal(ops.opsAgentNotes({ reason: "Another change waits until somebody has seen this undo work: the firewall rules" }).reason[0],
    "같은 종류의 변경이 기다리고 있습니다. 되돌리기가 되는지 먼저 시험합니다. 시험 대상: WAF 규칙");
});

test("a request of a person can be approved only after its checks", () => {
  const now = Date.parse("2026-12-29T07:00:30Z");
  const note = (more, origin = "incident-action-launchpad") => ops.opsChecksNote({ status: "pending", parked_at: "2026-12-29T07:00:00Z", approval_context: { origin }, ...more }, now);
  assert.match(note({ checks: "running" })[0], /한 번만 승인/);
  assert.match(note({ checks: "running", checks_wait_for: "undo_not_tested" })[0], /fdai-drill=allowed/);
  assert.match(note({})[0], /미리 실행/); // the Core has not seen it yet
  assert.equal(note({ parked_at: "2026-12-29T06:00:00Z" }), null); // an older Core never marks it
  for (const checks of ["ready", "none"]) assert.equal(note({ checks }), null);
  assert.equal(note({ checks: "running", status: "rejected" }), null);
  assert.equal(note({}, "agent"), null);
});

test("a refused decision names the real reason", () => {
  const ko = (status, code) => ops.opsDecisionRefused(status, code)[0];
  assert.match(ko(403, "own_request"), /본인이 요청한/);
  assert.match(ko(403, "own_restart"), /소유자가 운영 정책에서/);
  assert.match(ko(403), /소유자 역할이 없어/);
  assert.match(ko(401), /로그인/);
  assert.match(ko(409), /이미 다른 결정/);
  assert.match(ko(503), /연결하지 못해/);
});

test("Enter presses the focused control, and a deadline is not shown as a past time", () => {
  const list = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/04-filtered-hil.js"), "utf8");
  assert.match(list, /if \(e\.key === "Enter" && onRow\)/);
  assert.doesNotMatch(list, /"data-live-reltime": it\.expiresAt/);
});

test("an approval queue that was not read yet is not shown as an empty one", () => {
  const list = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/04b-approval-screen.js"), "utf8");
  const render = list.slice(list.indexOf("function renderHilQueue()"));
  assert.ok(render.indexOf("if (hilUnread())") > 0);
  assert.ok(render.indexOf("if (hilUnread())") < render.indexOf("지금은 승인 요청이 없습니다"));
  const unread = (read, items) => vm.runInNewContext(
    `(() => { const hydratedPanels = new Set(${JSON.stringify(read)}); const HIL_ITEMS = ${JSON.stringify(items)}; ${list.match(/const hilUnread = .*;/)[0]} return hilUnread(); })()`);
  assert.equal(unread([], []), true);
  assert.equal(unread(["hil-queue"], []), false);
  assert.equal(unread([], [{ id: "a" }]), false);
});

test("the approver sees why a person asked, and an agent's note is not called a person's reason", () => {
  assert.equal(ops.opsPersonReason({ origin: "incident-action-launchpad", reason: " audit finding " }), "audit finding");
  assert.equal(ops.opsPersonReason({ origin: "agent", reason: "cpu is 91" }), "");
  assert.equal(ops.opsPersonReason(null), "");
});

test("the number of an approval request stays as it is stored", () => {
  const live = fs.readFileSync(path.join(__dirname, "../assets/js/live/01-hydration-and-pulse.js"), "utf8");
  const rules = vm.runInNewContext(`(${live.match(/const PLAIN_KO_RULES = (\[[\s\S]*?\n  \]);/)[1]})`);
  const plainKo = (text) => rules.reduce((out, [form, ko]) => out.replace(form, ko), text);
  assert.equal(plainKo("HIL-INC-4d2db93f7ef061ad"), "HIL-INC-4d2db93f7ef061ad");
  assert.equal(plainKo("HIL 대기"), "담당자 승인 대기");
});

test("an audit link uses the form the audit screen opens, and a resource id is not an audit id", () => {
  assert.equal(ops.normalizeAuditItemId("audit-138"), "audit:138");
  assert.equal(ops.normalizeAuditItemId("138"), "audit:138");
  assert.equal(ops.normalizeAuditItemId(`/subscriptions/${SUB}/resourceGroups/rg/providers/x/y`), "");
});

test("a catalog rule has its own name, so two tag rules do not look the same", () => {
  const cost = ops.opsRuleNameKo("rule:object-storage.cost-center-tag.required");
  const owner = ops.opsRuleNameKo("rule:object-storage.owner-tag.required");
  assert.ok(cost && owner && cost !== owner);
  assert.equal(ops.opsRuleNameKo("unknown.rule"), "");
  assert.equal(ops.opsRuleNameKo("defender.cve.cve-2026-124851"), "CVE-2026-124851 취약점");
  assert.equal(ops.opsRuleTitleKo("Policy violation: defender.cve.cve-2026-124851"), "CVE-2026-124851 취약점");
});

test("an open incident is in progress, not a circuit breaker state", () => {
  assert.equal(ops.opsIncidentStateKo("open"), "진행 중");
  assert.equal(ops.opsIncidentStateKo(""), "미측정");
});

test("alert text is translated and hides the full subscription id", () => {
  assert.equal(ops.opsAlertTitleKo("Unauthorized ARM delete detected"), "리소스 삭제 감지 (승인 기록 없음)");
  assert.equal(ops.maskSubscriptionIds(`/subscriptions/${SUB}/x`).includes(SUB), false);
});

test("a resolved incident names its rule", () => {
  assert.match(ops.opsRuleTitleKo("Resolved: object-storage.https-only.required"), /HTTPS.* · 해결됨$/);
});

test("a policy title gives the name and never the id", () => {
  assert.equal(ops.opsPolicyNameFromTitle("Azure Policy NonCompliant: Storage must be private (3 resources)"), "Storage must be private");
  assert.equal(ops.opsPolicyNameFromTitle("Azure Policy NonCompliant: fc9b3da7-8347-4380-8e70-0a0361d8dedd (3 resources)"), "");
  assert.equal(ops.opsUnmetPolicyKo("Linux 기준선 준수"), "Linux 기준선 미준수");
});

test("transport and key rules are security baselines, tags are not", () => {
  assert.equal(ops.isSecurityBaselineRule("rule:object-storage.https-only.required"), true);
  assert.equal(ops.isSecurityBaselineRule("rule:object-storage.owner-tag.required"), false);
});

test("the fallback snapshot name is not a version", () => {
  assert.equal(ops.baselineVersionText("ontology-live"), "미수집");
  assert.equal(ops.baselineVersionText(""), "미수집");
});

test("passed checks are not called compliant resources, and a missing count is not zero", () => {
  assert.equal(ops.baselineCompliantText({ compliant_checks: 20 }).includes("준수 리소스"), false);
  assert.match(ops.baselineCompliantText({}), /미측정/);
  assert.match(ops.baselineCompliantText({ compliant_count: null }), /미측정/);
  assert.match(ops.baselineAbstainedText({ abstained_count: null }), /미측정/);
  assert.equal(ops.baselineAbstainedText({ abstained_count: 3 }), "보류 3건");
});

const row = (rule, res, outcome, time) => ({
  id: `${res}-${rule}`, rawRuleRef: rule, ruleLabel: rule, resourceLeaf: res, outcome, tone: outcome === "violated" ? "sre" : "live",
  label: outcome, ver: "v", time: String(time), timeMs: time, countNum: outcome === "violated" ? 1 : 0, count: "x",
});

test("active baselines list one row per rule", () => {
  const groups = ops.groupBaselinesByRule([row("r1", "a", "violated", 1), row("r1", "b", "compliant", 2), row("r2", "a", "violated", 3)]);
  assert.equal(groups.length, 2);
  assert.match(groups.find((g) => g.ruleLabel === "r1").count, /이탈 1건 · 일치 1건/);
});

test("sorting covers the whole list and follows the direction", () => {
  const rows = [row("r", "b", "violated", 2), row("r", "c", "violated", 3), row("r", "a", "violated", 1)];
  const order = (dir) => [...rows].sort((x, y) => ops.compareBaselineRows(x, y, { key: "time", dir })).map((r) => r.resourceLeaf).join("");
  assert.equal(order("ascending"), "abc");
  assert.equal(order("descending"), "cba");
});

test("a risk list sorts by urgency and time over the whole list", () => {
  const rows = [
    { id: "a", tone: "sre", exposure: "internal", timeMs: 2 },
    { id: "b", tone: "sec", exposure: "exposed", timeMs: 3 },
    { id: "c", tone: "neutral", exposure: "unknown", timeMs: 1 },
  ];
  const order = (key, dir) => [...rows].sort((x, y) => ops.compareVulnRiskRows(x, y, { key, dir })).map((r) => r.id).join("");
  assert.equal(order("tier", "ascending"), "bac");
  assert.equal(order("exp", "ascending"), "bac");
  assert.equal(order("time", "ascending"), "cab");
  assert.equal(order("time", "descending"), "bac");
});

test("a scope filter finds a row by subscription or by resource", () => {
  const values = [SUB, `/subscriptions/${SUB}/resourceGroups/rg/providers/Microsoft.App/containerApps/ca-web`];
  assert.equal(ops.matchesOpsScope("ca-web", values), true);
  assert.equal(ops.matchesOpsScope(SUB, values), true);
  assert.equal(ops.matchesOpsScope("other", values), false);
  assert.equal(ops.matchesOpsScope("", values), true);
});

test("a filter only offers values that exist in the rows", () => {
  assert.deepEqual(plain(ops.opsPresentFilterOptions(["low", "high", "", "high"], { high: "높음", medium: "보통", low: "낮음" })), [["high", "높음"], ["low", "낮음"]]);
});

test("a hashed name is not used to search for a resource", () => {
  assert.equal(ops.isHashedResourceName("scope-49c6c38785e230d1"), true);
  assert.equal(ops.isHashedResourceName("ca-fdai-console-v1"), false);
});

test("Lite plans drop approval wording, and read-only plans promise no rollback", () => {
  const fix = ops.opsPlanForEdition({ riskClass: "A3 · 대량 정책 점검 (승인 필수 · 유지보수 창 권장)", rollback: "az vm start", after: ["+ fix"] }, true);
  assert.equal(fix.riskClass, "A3 · 대량 정책 점검 (유지보수 창 권장)");
  assert.equal(fix.rollback, "az vm start");
  assert.equal(ops.opsPlanForEdition({ riskClass: "A2 · 적용 (무중단 · 승인 권장)" }, true).riskClass, "A2 · 적용 (무중단)");
  assert.equal(ops.opsPlanForEdition({ riskClass: "A3 · 변경 (승인 필수)" }, true).riskClass, "A3 · 변경");
  for (const lite of [true, false]) {
    const check = ops.opsPlanForEdition({ inspectOnly: true, riskClass: "A3 · 승인 필수 변경", rollback: "스냅샷 자동 복원", after: ["+ 해결"], cliCmd: "az resource show" }, lite);
    assert.equal(/승인|자동 복원|해결/.test(JSON.stringify(check)), false);
    assert.equal(check.cliCmd, "az resource show");
  }
  assert.equal(ops.opsPlanForEdition({ riskClass: "A3 · 변경 (승인 필수)" }, false).riskClass, "A3 · 변경 (승인 필수)");
  assert.equal(/Lite/.test(JSON.stringify(ops.opsInspectOnlyTexts({}, false))), false);
});

test("the address moves only when a filter hides the linked incident", () => {
  const a = { id: "INC-1", correlationId: "c1" };
  const b = { id: "INC-2", correlationId: "c2" };
  assert.equal(ops.isHiddenLinkedIncident("INC-1", [a, b], [b]), true);
  assert.equal(ops.isHiddenLinkedIncident("c1", [a, b], [b]), true);
  assert.equal(ops.isHiddenLinkedIncident("INC-2", [a, b], [b]), false);
  assert.equal(ops.isHiddenLinkedIncident("INC-9", [a, b], [b]), false);
  assert.equal(ops.isHiddenLinkedIncident("", [a, b], [b]), false);
});

test("a control that needs setup still counts as detecting", () => {
  const mm = fs.readFileSync(path.join(__dirname, "../templates/components/mandatory-monitoring.js"), "utf8");
  const { watchOf, detects, canImprove } = vm.runInNewContext(`(() => {${block("fdai-mandatory-counts", mm)}\nreturn { watchOf, detects, canImprove };})()`);
  const count = (test) => ["on", "tune", "part", "gap", "check"].filter((watch) => test({ watch })).join();
  assert.equal(count(detects), "on,tune,part", "an empty setting or a few undecided records do not stop a control");
  assert.equal(count(canImprove), "tune,part");
  assert.equal(watchOf({}), "check", "a control without a verdict is never shown as detecting or as blind");
});

const detailSource = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/17-detail-panels.js"), "utf8");
const alertText = fs.readFileSync(path.join(__dirname, "../templates/shared/alert-text.js"), "utf8");
const detail = vm.runInNewContext(`(() => {${block("fdai-alert-text", alertText)}\n${block("fdai-ops-detail-text", detailSource)}\nreturn { opsAlertTarget, opsReadAlert, opsReadCodeFinding };})()`);
const texts = (value) => JSON.stringify(plain(value));

test("an alert names the affected resource, not its full path", () => {
  const rg = `/subscriptions/${SUB}/resourceGroups/rg-a`;
  assert.deepEqual(plain(detail.opsAlertTarget(`${rg}/providers/Microsoft.KeyVault/vaults/kv-a`)), ["kv-a", "kv-a"]);
  assert.deepEqual(plain(detail.opsAlertTarget(rg)), ["리소스 그룹 rg-a", "Resource group rg-a"]);
  assert.equal(detail.opsAlertTarget(`/subscriptions/${SUB}`)[0], "구독 11111111");
  assert.equal(detail.opsAlertTarget(`/subscriptions/${SUB}/providers/Microsoft.KeyVault/locations/koreacentral/deletedVaults/kv-a`)[0], "kv-a");
  assert.equal(detail.opsAlertTarget(""), null);
});

test("an alert summary keeps recorded values out of its sentences and does not repeat its title", () => {
  const resource = `/subscriptions/${SUB}/resourceGroups/rg-a/providers/Microsoft.Network/publicIPAddresses/pip-a`;
  const read = detail.opsReadAlert({ category: "fdai.mon.pq-02", title: "[SHADOW] Public IP created", observation: "created", resource });
  assert.equal(read.title[0], "공용 IP 신규 생성");
  assert.equal(read.summary[0], "공용 IP가 새로 만들어졌습니다. 대상은 pip-a입니다.");
  assert.ok(read.next[1].length > 0);
  assert.equal(texts([read.title, read.summary, read.next, read.facts]).includes(SUB), false);
});

test("a threat with an operation that has no plain name does not show the rule's English name", () => {
  const read = detail.opsReadAlert({ category: "activity_threat_hit", title: "[shadow] Correlated enumeration (T1552)", observation: "Microsoft.Unknown/things/odd/action on /r/a (T1552 - Unsecured Credentials)", resource: "/r/a" });
  assert.equal(read.title[0], "공격에 쓰이는 방법과 비슷한 작업");
  assert.doesNotMatch(texts([read.title, read.summary, read.next]), /Correlated|T1552|Microsoft\./);
});

test("an alert names what other controls found in the same operation", () => {
  const read = detail.opsReadAlert({ category: "fdai.mon.al-08", title: "New account", observation: "x [actor=a; also_controls=pq-02,zz]", resource: "/r/a" });
  assert.match(texts(read.facts), /같은 작업에서 함께 확인됨.*네트워크 노출 설정 변경/);
});

test("an alert names the rules one write opened and who changed the same setting before", () => {
  const read = detail.opsReadAlert({ category: "fdai.mon.al-10", title: "x", observation: "x [actor=a; rules=ssh,rdp; also_changed_by=policy-app]", resource: "/r/a" });
  assert.match(texts(read.facts), /실행한 주체.*a/);
  assert.doesNotMatch(texts(detail.opsReadAlert({ category: "fdai.mon.al-10", title: "x", observation: "x [actor=unknown-caller]" }).facts), /실행한 주체/);
  assert.match(texts(read.facts), /함께 열린 보안 규칙.*ssh, rdp/);
  assert.match(texts(read.facts), /Changed the same setting just before.*policy-app/);
});

test("an alert about a mass deletion names where the same person went on deleting", () => {
  const read = detail.opsReadAlert({ category: "fdai.mon.ex-12", title: "x", observation: "x [actor=a; also_deleted_in=rg-b,rg-c; most_deletes_10m=40]", resource: "/r/a" });
  assert.match(texts(read.facts), /이어서 삭제한 리소스 그룹.*rg-b, rg-c/);
  assert.match(texts(read.facts), /Most deletions in 10 minutes.*40/);
});

test("an alert about an act that goes on names all of it", () => {
  const facts = (more) => texts(detail.opsReadAlert({ category: "fdai.mon.ex-12", title: "x", observation: `x [actor=a; ${more}]`, resource: "/r/a" }).facts);
  const deletion = facts("total_deletes=485; also_deleted_by=00000000-0000-0000-0000-0000000000d1; production_groups=shop,pay");
  for (const part of [/모두 합한 수.*485개/, /Deletions in all.*485/, /서비스 계정.*1개/, /marked as production.*shop, pay/]) assert.match(deletion, part);
  assert.doesNotMatch(deletion, /d1/);
  const refused = facts("also_attempted_on=b,c; most_calls_10m=9; total_calls=31");
  for (const part of [/이어서 시도한 리소스.*b, c/, /Most calls in 10 minutes.*9/, /Calls in all.*31/]) assert.match(refused, part);
  assert.doesNotMatch(facts("distinct_deletes_10m=24"), /in all|서비스 계정|production/);
});

test("an alert about an unknown target says so and still has a next step", () => {
  const read = detail.opsReadAlert({ category: "something_new", title: "Unmapped alert", observation: "" });
  assert.equal(read.title, null);
  assert.equal(read.target, null);
  assert.ok(read.next[0].length > 0 && read.next[1].length > 0);
});

test("a code finding never invents a fixed version, and points at the code where it is shown", () => {
  const base = { kind: "dependency", repo: "shop", pkg: "vite", version: "8.1.5", cvss: 9.8 };
  assert.match(detail.opsReadCodeFinding({ ...base, fixed: "8.1.6" }).steps[0][0], /8\.1\.6 이상/);
  const unknown = detail.opsReadCodeFinding(base);
  assert.match(unknown.summary[0][0], /shop 저장소의 vite 8\.1\.5 패키지에 알려진 취약점이 있습니다 \(CVSS 9\.8\)/);
  assert.match(unknown.steps[0][0], /수집되지 않았습니다/);
  assert.equal(unknown.summary.length, 1);
  const notice = detail.opsReadCodeFinding({ ...base, unmaintained: true });
  assert.match(notice.summary[0][1], /nobody maintains/);
  assert.doesNotMatch(notice.summary.flat().join(" "), /CVSS|known vulnerability/);
  assert.equal(detail.opsReadCodeFinding({ ...base, exploited: true }).summary.length, 2);
  const code = { kind: "sast", repo: "shop", place: "a.js:3", weakness: ["명령 주입", "Command injection"] };
  assert.match(detail.opsReadCodeFinding(code).steps[0][0], /코드 보안 화면/);
  assert.match(detail.opsReadCodeFinding({ ...code, here: true }).steps[0][0], /아래 코드/);
});

test("a service health notice that asks for a change is not called an outage", () => {
  const read = (event) => detail.opsReadAlert({ category: "service_health_outage", title: `Azure Service Health Active Outage: ${event}`, observation: "" });
  assert.equal(read("Action required: Move to managed identity by 2027").title[0], "Azure 조치 요청: Move to managed identity by 2027");
  assert.equal(read("Allocation failures in West US 2").title[0], "Azure 서비스 장애: Allocation failures in West US 2");
});

test("a failed backup names its item, and a slow resource is not called stopped", () => {
  const read = (category, title, observation = "") => detail.opsReadAlert({ category, title, observation, resource: `/subscriptions/${SUB}/resourceGroups/rg-a/providers/Microsoft.RecoveryServices/vaults/rsv-a` });
  const job = (name, what) => read("backup_job_failure", `Azure Backup job failed: ${name}`, `Last failed job of ${name} (rg-b): ${what}, started 2026-12-02T01:00:00Z.`);
  assert.deepEqual([...job("vm-a", "Backup").title], ["백업 실패: vm-a", "Backup failed: vm-a"]);
  assert.match(job("vm-a", "Backup").summary[0], /저절로 끝납니다/);
  assert.equal(job("vm-a", "Backup").facts[0][1][0], "rg-b");
  assert.equal(job("vm-a", "Restore").title[0], "복원 실패: vm-a");
  assert.match(read("backup_vault_failed", "Backup vault is in a failed state").summary[0], /rsv-a/);
  assert.match(read("resource_health_degraded", "Azure Resource Health: degraded").summary[0], /멈춘 것은 아닙니다/);
});

test("a quota, a subnet or outbound ports that run out say how much is used and what fails", () => {
  const read = (title, observation) => detail.opsReadAlert({ category: "capacity_running_out", title, observation, resource: `/subscriptions/${SUB}/resourceGroups/rg-a/providers/Microsoft.Network/virtualNetworks/vnet-a` });
  const subnet = read("Almost used up: snet-a", "snet-a (vnet-a): subnet, 56 of 59 used (94%).");
  assert.deepEqual([...subnet.title], ["거의 다 씀: snet-a", "Almost used up: snet-a"]);
  assert.match(subnet.summary[0], /새 리소스가 들어가지 못해.*저절로 끝납니다/);
  assert.deepEqual([...subnet.facts].map(([label, value]) => [label[0], value[0]]), [["종류", "서브넷 주소"], ["가상 네트워크", "vnet-a"], ["사용량", "59 중 56 (94%)"]]);
  assert.match(read("Almost used up: fw-a", "fw-a (rg-a): firewall, 92% used.").summary[1], /outbound connections fail/);
  const app = read("Outbound connections fail: web-a", "web-a (rg-a): App Service, 83 failed in an hour.");
  assert.deepEqual([...app.facts].map(([label, value]) => [label[0], value[0]]), [["종류", "App Service 앱의 연결 포트"], ["리소스 그룹", "rg-a"], ["실패한 연결", "한 시간에 83번"]]);
  const model = read("Almost used up: chat", "chat (ai-a): AI model of FDAI, 180000 of 200000 tokens a minute used (90%).");
  assert.match(model.summary[0], /FDAI의 채팅과 판단이 멈춥니다/);
  assert.deepEqual([...model.facts].map(([label, value]) => [label[0], value[0]]), [["종류", "FDAI가 쓰는 AI 모델"], ["AI 계정", "ai-a"], ["사용량", "분당 토큰 200000 중 180000 (90%)"]]);
  const refused = read("Requests are refused: chat", "chat (ai-a): AI model, 30 of 100 refused in an hour.");
  assert.equal(refused.title[0], "AI 모델이 요청을 거절함: chat");
  assert.equal([...refused.facts].at(-1)[1][0], "한 시간에 100번 중 30번");
  assert.equal(read("Outbound connections fail: nat-a", "nat-a (rg-a): NAT gateway, 120 failed in an hour.").title[0], "밖으로 나가는 연결 실패: nat-a");
});

test("a certificate, secret or key that ends names its vault, its end and what to do", () => {
  const read = (title, observation) => detail.opsReadAlert({ category: "credential_expiring", title, observation, resource: `/subscriptions/${SUB}/resourceGroups/rg-a/providers/Microsoft.KeyVault/vaults/kv-a` });
  const soon = read("The secret ends soon: api-key", "The secret api-key (kv-a) ends at 2027-01-03T09:00:00Z.");
  assert.deepEqual([...soon.title], ["비밀 만료 예정: api-key", "The secret ends soon: api-key"]);
  assert.match(soon.summary[0], /kv-a에 있는 비밀 api-key.*저절로 끝납니다/);
  assert.deepEqual([...soon.facts].map(([label]) => label[0]), ["만료 대상", "보관 위치", "끝나는 시각"]);
  const over = read("The certificate has ended: shop", "The certificate shop (rg-web) ended at 2026-12-30T09:00:00Z.");
  assert.equal(over.title[0], "인증서 만료됨: shop");
  assert.match(over.summary[1], /can fail/);
});

test("an open network rule names the rule, its ports and what to do", () => {
  const read = (rule, summary) => detail.opsReadAlert({
    category: "nsg_risky_port", title: `Risky port open to the internet: rule ${rule}`, observation: summary,
    resource: `/subscriptions/${SUB}/resourceGroups/rg-a/providers/Microsoft.Network/networkSecurityGroups/nsg-a`,
  });
  const two = read("allow-admin", "Inbound rule allow-admin (priority 200) lets any internet address reach port 22, 3389 over TCP.");
  assert.deepEqual([...two.title], ["위험 포트 인터넷 개방: allow-admin", "Risky port open to the internet: allow-admin"]);
  assert.match(two.summary[0], /nsg-a.*allow-admin 규칙이 .*22 \(SSH\), 3389 \(RDP\) 포트를/);
  assert.deepEqual([...two.facts].map((fact) => fact[1][1]).slice(0, 4), ["allow-admin", "22 (SSH), 3389 (RDP)", "TCP", "200"]);
  assert.match(two.next[0], /원본을 꼭 필요한 주소로 제한/);
  const all = read("without a name", "Inbound rule without a name (priority 4096) lets any internet address reach every port over any protocol.");
  assert.match(all.summary[1], /a rule without a name opens every port/);
  assert.equal(all.title[0], "위험 포트 인터넷 개방: 이름 없는 규칙");
});

test("a sign says that nothing is confirmed, and every evidence kind has its own title", () => {
  const read = (category, title = "") => detail.opsReadAlert({ category, title, resource: `/subscriptions/${SUB}/resourceGroups/rg-a/providers/Microsoft.Compute/virtualMachines/vm-a` });
  assert.match(read("defender_security_signal", "Suspicious login").summary[0], /vm-a.*침해는 확인되지 않았습니다/);
  assert.equal(read("defender_security_signal", "Suspicious login").facts[0][1][0], "Suspicious login");
  assert.match(read("two_layer_rca", "Two-Layer RCA: a -> b").summary[0], /원인으로 확인된 것은 아닙니다/);
  const kinds = ["resource_health_outage", "defender_security_alert", "honeytoken_touched", "attack_stage_chain", "log_error_burst"];
  const titles = kinds.map((kind) => read(kind).title[0]);
  assert.equal(new Set(titles).size, kinds.length);
});

const incidentText = new Function(`${fs.readFileSync(path.join(__dirname, "../templates/shared/incident-text.js"), "utf8")}\nreturn { incidentWords, incidentStateWords };`)();

/** Runs the shipped mapping of the incident list; helpers of other fragments return plain text. */
function mapIncidents(items, lite = false) {
  const file = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/07-icon-for-resource-type.js"), "utf8");
  const start = file.indexOf("function hydrateIncidentsPanel(d) {");
  const end = file.indexOf("\n    }\n", start) + 6;
  assert.ok(start > 0 && end > start, "hydrateIncidentsPanel exists");
  const out = [];
  const known = {
    INCIDENTS: out, opsLinkedIncident: { item: null, list: null }, selectedIncId: "", incidentListIsPartial: false,
    isLiteOperationsMode: () => lite, replaceArray: (target, next) => target.splice(0, target.length, ...next),
    parseIncidentSummaryParts: () => ({ summaryKo: "s", ruleLabelKo: "r", affectedText: "a" }),
    ...ops,
  };
  const scope = new Proxy(known, {
    has: (t, k) => k in t || !(k in globalThis),
    get: (t, k) => (k === Symbol.unscopables ? undefined : k in t ? t[k] : (v) => String(v ?? "")),
    set: (t, k, v) => { t[k] = v; return true; },
  });
  const cut = (name) => { const at = file.indexOf(`function ${name}(`); return file.slice(at, file.indexOf("\n    }\n", at) + 6); };
  Object.assign(known, incidentText, { opsTx: (ko) => ko, opsEnOf: (ko) => ko });
  const screen = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/03b-incident-screen.js"), "utf8");
  known.INC_STATES = new Function(`return (${screen.match(/const INC_STATES = (\{[\s\S]*?\n    \});/)[1]})`)();
  known.shortIncidentTime = sharedTime().short;
  known.opsIncidentEvent = new Function("scope", `with (scope) { return (${cut("opsIncidentEvent")}); }`)(scope);
  known.window = {};
  known.personName = new Function("scope", `with (scope) { return (${fs.readFileSync(path.join(__dirname, "../templates/shared/person-name.js"), "utf8").replace(/^[\s\S]*?(?=function personName)/, "")}); }`)(known);
  known.payload = { items };
  new Function("scope", `with (scope) { (${file.slice(start, end)})(payload); }`)(scope);
  return out;
}

test("a reclassified record is not shown as fixed or verified, and a changed one is", () => {
  const record = (reason) => ({
    correlation_id: "inc-corr-1", state: "closed", severity: "high", title: "t", opened_at: "2026-12-24T00:00:00Z",
    history: [{ entry: { kind: "incident.transition", reason, title: reason === "verified" ? "Resolved: a change worked" : "" } }],
  });
  const [moved] = mapIncidents([record("reclassified_as_finding")]);
  assert.equal(moved.status, "발견 사항으로 재분류");
  assert.notEqual(moved.elapsed, "종결됨");
  assert.ok(moved.phases.every((p) => p.badge !== "검증됨") && moved.phases.at(-1).st === "wait");
  assert.ok(moved.checklist.some((c) => !c.done));
  const [resolved] = mapIncidents([record("verified")]);
  assert.equal(resolved.status, "해결됨");
  assert.equal(resolved.phases.at(-1).badge, "조치 효과 확인");
});

const closedIncident = (last, over = {}) => ({
  correlation_id: "inc-evi-1", state: "resolved", severity: "high", title: "t", opened_at: "2026-12-28T15:52:17Z",
  history: [
    { created_at: "2026-12-28T15:52:17Z", entry: { kind: "incident.open", title: "Azure Resource Health: unplanned outage" } },
    { created_at: "2026-12-28T15:58:31Z", entry: { kind: "incident.transition", ...last } },
  ], ...over,
});
const stateRecord = (target_status, recorded_at) => ({ action: "triage_status", target_status, recorded_at });

test("a closed incident only names steps that a record proves", () => {
  const provider = closedIncident({ title: "Resolved: the provider reports recovery", reason: "resolved" });
  const cases = [
    [provider, "provider", ["done", "wait", "wait", "done"]],
    [closedIncident({ title: "Resolved: a change worked", resolved_by: "verified_change" }), "change", ["done", "wait", "done", "done"]],
    [closedIncident({ title: "Resolved: some.rule", summary: "Compliance verified for rule some.rule" }), "rule", ["done", "wait", "wait", "done"]],
    [closedIncident({ title: "Configuration baseline drift reconciled" }), "unknown", ["done", "wait", "wait", "wait"]],
    [closedIncident({ title: "Resolved: some.rule" }, { interventions: [stateRecord("resolved", "2026-12-29T00:00:00Z")] }), "person", ["done", "wait", "wait", "wait"]],
    // The record of a person before the last event does not decide the end.
    [{ ...provider, interventions: [stateRecord("resolved", "2026-12-28T15:55:00Z")] }, "provider", ["done", "wait", "wait", "done"]],
  ];
  for (const [item, ending, steps] of cases) {
    const [shown] = mapIncidents([item]);
    assert.equal(shown.ending, ending);
    assert.deepEqual(plain(shown.phases.map((p) => p.st)), steps, ending);
    assert.equal(shown.phases[1].badge, "기록 없음", ending);
    assert.equal(shown.checklist.every((c) => c.done), ops.OPS_INCIDENT_ENDINGS[ending].verified, ending);
    assert.doesNotMatch(JSON.stringify([shown.checklist, shown.recommendedAction]), /효과 검증기|기준선 유지/, ending);
  }
  const [asked] = mapIncidents([{ ...provider, linked_hil: "ap-1" }]);
  assert.equal(asked.phases[1].badge, "요청됨", "a linked request is not an approval");
  const [lite] = mapIncidents([provider], true);
  assert.deepEqual(plain(lite.phases.map((p) => p.st)), ["done", "wait", "done"]);
});

test("a state that a person sets claims no approval and names no executor", () => {
  for (const state of ["responding", "verifying"]) {
    const item = { ...closedIncident({ title: "x" }), state, interventions: [stateRecord(state, "2026-12-29T00:00:00Z")] };
    const [shown] = mapIncidents([item]);
    assert.equal(shown.phases[1].badge, "기록 없음", state);
    assert.equal(shown.phases[2].who, "운영자", state);
  }
});

test("every action of the catalog and every way back has a plain name", () => {
  const root = path.join(__dirname, "../..");
  const dir = path.join(root, "rule-catalog/action-types");
  const names = new Set([...Object.keys(ops.OPS_ACTION_NAMES), ...Object.keys(ops.OPS_OTHER_ACTION_NAMES)].map((n) => n.toLowerCase()));
  const human = fs.readFileSync(path.join(root, "console_rs/assets/js/live/01-hydration-and-pulse.js"), "utf8") + shared + source;
  for (const file of fs.readdirSync(dir).filter((f) => f.endsWith(".yaml"))) {
    const name = file.replace(/\.yaml$/, "");
    assert.ok(names.has(name) || human.includes(`"${name}"`), `${name} has a plain name`);
    const way = fs.readFileSync(path.join(dir, file), "utf8").match(/^rollback_contract:\s*(\S+)/m)?.[1];
    if (way) assert.ok(ops.OPS_ROLLBACK_WAYS[way], `${way} has plain words`);
  }
  const evidence = fs.readFileSync(path.join(root, "console_rs/templates/evidence/scripts/01b-record-words.js"), "utf8");
  const theirs = vm.runInNewContext(`(${evidence.match(/EV_ROLLBACK_WAYS = (\{[\s\S]*?\});/)[1]})`);
  assert.deepEqual(JSON.parse(JSON.stringify(ops.OPS_ROLLBACK_WAYS)), JSON.parse(JSON.stringify(theirs)));
});

test("the stop condition of the Core is read without internal codes", () => {
  const core = fs.readFileSync(path.join(__dirname, "../../crates/core/fdai-agents/src/safeguard.rs"), "utf8");
  for (const piece of ["provider errors in a row", "no result after {seconds} seconds", "a serious anomaly on a dependent resource", ". Nothing measures: "]) assert.ok(core.includes(piece), piece);
  const [ko, en] = ops.opsStopText("FDAI stops and restores the resource after: 3 provider errors in a row, no result after 600 seconds. Nothing measures: slo_burn_pct, error_rate_above");
  assert.equal(ko, "멈추고 원래대로 되돌림: Azure 오류가 3번 이어짐, 600초 안에 결과가 없음. 측정하지 않는 조건: 서비스 목표 소진 속도, 오류율");
  assert.doesNotMatch(en, /_/);
});

test("a change line names the Azure setting and its value in words", () => {
  const effect = (text) => plain(ops.opsAgentNotes({ summary: `Shadow mode: no resource changes. Changes ${text}. The monthly cost stays the same.` }).effect);
  assert.deepEqual(effect("supportsHttpsTrafficOnly from false to true"),
    ["HTTPS 연결만 허용: 꺼짐 → 켜짐 · 월 비용은 그대로", "HTTPS connections only: off → on · the monthly cost stays the same"]);
  assert.equal(effect('deleteRetentionPolicy from {"days":7,"enabled":true} to {"days":14,"enabled":true}')[0], "삭제한 데이터 보관: 7일 → 14일 · 월 비용은 그대로");
  assert.equal(effect('deleteRetentionPolicy from {"enabled":false} to {"days":14,"enabled":true}')[0], "삭제한 데이터 보관: 하지 않음 → 14일 · 월 비용은 그대로");
  assert.equal(effect("publicNetworkAccess from nothing to Disabled")[0], "공용 네트워크 접근: 없음 → 꺼짐 · 월 비용은 그대로");
});
