// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The lists "작업 실행": running work, regular jobs, background work, automations and GPUs.
// They must never call old, unknown or stopped work "running" or "done".
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (rel) => fs.readFileSync(path.join(__dirname, "..", rel), "utf8");
const SCRIPT = `${read("templates/shared/signal-text.js")}\n${read("templates/operations/scripts/22-task-screens.js")}`;
const answers = JSON.parse(read("tests/round_two_drawers.fixtures.json"));
const data = (name) => JSON.parse(JSON.stringify(answers[`/api/v1/operations/${name}`].data));
const NOW = Date.parse("2026-11-04T03:00:00Z");
const HANGUL = /[가-힣]/;
const ago = (minutes) => new Date(NOW - minutes * 60000).toISOString();

/** The reading side of the screens: rows, figures and what a drawer would say. */
function load(lang) {
  const say = (ko, en) => (lang === "en" ? en : ko);
  const label = (v) => say(String(v || ""), `Name ${String(v || "").replace(/[^\x20-\x7e]/g, "")}`);
  const sandbox = {
    window: { FdaiParts: null, addEventListener() {} },
    document: { getElementById: () => null, querySelectorAll: () => [], addEventListener() {} },
    opsTx: say, opsEnOf: label, domEl: () => ({}), opsAgeText: (sec) => `${Math.round(sec / 60)} min`, opsDebounce: (fn) => fn, opsArrowRows() {}, opsArrowTabs() {},
    opsPlaceName: String, humanizeWorkflowSlug: String, hAct: String, hActor: String, hRes: String, hMode: String, opsRuleText: (v) => `Rule ${v}`, opsReasonText: (v) => `Reason ${v}`, opsRollbackText: () => null,
    formatEventClockWithDate: (ms) => new Date(ms).toISOString(), opsDrawerTools: () => null, liveTypeText: () => null, liveRefType: () => "", iconForResourceType: () => "", opsGpuDriverText: () => "",
    buildPanelItemUrl: (panel, id) => `/${panel}?item=${id}`, buildAuditSearchUrl: () => "/audit", matchesDeepLinkToken: (id, ids) => ids.includes(id), matchesSub: () => true,
    OPS_REASON_TEXT: {}, OPS_ACTION_NAMES: {}, OPS_OTHER_ACTION_NAMES: {}, OPS_SEVERITY_TEXT: {}, OPS_LOADING_REASON: "loading",
    Date: class extends Date { static now() { return NOW; } }, Number, String, Math, Object, Array, Set, Map,
  };
  const screens = vm.runInNewContext(`(() => {${SCRIPT}\nreturn { TASK_SCREENS, openTaskLink };})()`, sandbox);
  let opened = null;
  sandbox.window.FdaiParts = { region: (code) => code, button: (b) => b, drawer: { open: (d) => { opened = d; return d; } } };
  const rows = (panel, d) => screens.TASK_SCREENS[panel].read(d);
  const drawer = (row) => { opened = null; row.open(null); return opened; };
  const figures = (panel, d) => screens.TASK_SCREENS[panel].figures(d, rows(panel, d));
  return { ...screens, rows, drawer, figures };
}
const KO = load("ko");
const EN = load("en");

test("a process that stopped weeks ago is an old record and not running work", () => {
  const d = data("processes");
  d.action_runs = { counts: { running: 0, queued: 0, waiting: 0, ended: 0, ended_24h: 0 }, items: [] };
  assert.ok(d.processes.length > 0);
  for (const row of KO.rows("processes", d)) {
    assert.equal(row.group, "old");
    const panel = KO.drawer(row);
    assert.match(panel.summary[0], /일 전에 남긴 기록입니다\. 지금 실행 중인 작업이 아닙니다/);
    assert.match(panel.badge.text, /멈춘 기록|끝난 기록/);
    assert.equal(panel.badge.tone, "neutral");
  }
  const [running, , , old] = KO.figures("processes", d);
  assert.equal(running.value, 0);
  assert.equal(old.value, d.processes.length);
});

test("a running action that writes nothing for an hour may be stuck", () => {
  const rows = KO.rows("processes", data("processes"));
  assert.equal(rows.filter((row) => row.group === "running").map((row) => row.stuck).join(), "false,true");
  const stuck = rows.find((row) => row.stuck);
  assert.match(KO.drawer(stuck).summary.join(" "), /멈췄을 수 있습니다/);
});

test("a change that waits for the return of its action says why, and what to do", () => {
  const run = (over) => ({ ...data("processes"), action_runs: { counts: {}, items: [{ run_id: "w", group: "queued", mode: "enforce", action_type: "ops.scale-out", updated_at: ago(1), ...over }] } });
  const open = (side, over) => side.drawer(side.rows("processes", run(over)).find((row) => row.id === "w"));
  const late = { state: "held", hold_reason: "a_change_that_went_wrong_is_not_handled_yet" };
  const ko = open(KO, late);
  assert.match(ko.summary.join(" "), /앞선 변경이 잘못되었습니다.*관찰 전용/);
  assert.match(ko.next.steps.join(" "), /처리하지 못한 이벤트를 다시 시도하세요/);
  assert.equal(ko.next.links[0].href, "/governance/promotion-gates");
  const en = open(EN, late);
  assert.doesNotMatch(JSON.stringify([en.summary, en.next]), HANGUL);
  const ended = open(KO, { state: "superseded", group: "ended", reason: "the_action_type_went_back_to_shadow_mode" });
  assert.match(ended.summary[0], /관찰 전용으로 돌아가 시작하지 않고/);
});

test("a change that nobody was asked about is counted apart from the open requests", () => {
  const d = data("processes");
  d.action_runs = { counts: { waiting: 20, waiting_practice: 20, lined_up: 155 }, items: [
    { run_id: "l", group: "lined_up", state: "awaiting_approval", mode: "shadow", action_type: "ops.scale-out", updated_at: ago(1) },
  ] };
  const figures = KO.figures("processes", d).map((one) => [one.label, one.value]);
  assert.equal(JSON.stringify(figures.slice(1, 3)), JSON.stringify([["승인 대기", 20], ["요청 순서 대기", 155]]));
  const row = KO.rows("processes", d).find((one) => one.group === "lined_up");
  const panel = KO.drawer(row);
  assert.equal(panel.badge.text, "요청 순서 대기");
  assert.doesNotMatch(JSON.stringify(panel), /승인 요청 열기/, "it is on no list yet");
});

test("practice work says that nothing changes, and real work does not", () => {
  const rows = KO.rows("processes", data("processes")).filter((row) => !row.old);
  for (const row of rows.filter((r) => r.group === "waiting")) assert.match(KO.drawer(row).summary.join(" "), /실제 리소스는 바뀌지 않습니다/);
  for (const row of rows.filter((r) => !r.practice)) assert.doesNotMatch(KO.drawer(row).summary.join(" "), /연습/);
});

test("a regular job is late only after several missed runs", () => {
  const job = (minutes, over = {}) => KO.rows("scheduler-runs", { regular_jobs: [{ id: "logs", interval_seconds: 60, status: "healthy", last_run: ago(minutes), ...over }] })[0].result;
  assert.equal(job(1), "ok");
  assert.equal(job(14), "ok", "one slow run is not a stop");
  assert.equal(job(16), "late");
  assert.equal(job(60 * 15, { interval_seconds: 14400 }), "ok");
  assert.equal(job(60 * 21, { interval_seconds: 14400 }), "late");
  assert.equal(job(60 * 24 * 30, { interval_seconds: 0 }), "ok", "a job of the server start has no interval");
});

test("the success rate of a job never rounds a failure away, and without a record there is none", () => {
  const facts = (screens, record) => JSON.stringify(screens.drawer(screens.rows("scheduler-runs", { regular_jobs: [{ id: "logs", interval_seconds: 60, status: "healthy", last_run: ago(1), record }] })[0]).facts);
  const seen = { ok: 9999, partial: 0, failed: 1, since: "2026-10-05", last_failure: "2026-11-01T00:00:00Z" };
  assert.match(facts(KO, seen), /성공률","99\.9% \(최근 30일 .*실패 1회/);
  assert.match(facts(EN, { ...seen, since: "2026-11-02", failed: 0, last_failure: null }), /Success rate","100% \(Last 3 d: .*Last failure","None"/);
  assert.doesNotMatch(facts(KO, undefined), /성공률/);
  const partly = facts(KO, { ...seen, ok: 0, failed: 0, partial: 13, last_failure: null });
  assert.ok(/실행 결과","최근 30일 13회 중 실패 0회, 일부 완료 13회"/.test(partly) && !partly.includes("성공률"), partly);
});

test("the state of a job keeps its meaning, and an unknown state is never called done", () => {
  const result = (over) => KO.rows("scheduler-runs", { regular_jobs: [{ id: "logs", interval_seconds: 60, last_run: ago(1), ...over }] })[0].result;
  assert.equal(result({ status: "failed" }), "failed");
  assert.equal(result({ status: "failed", last_run: ago(900) }), "failed");
  assert.equal(result({ status: "degraded" }), "partial");
  assert.equal(result({ status: "ok", decision: "blocked" }), "failed");
  assert.equal(result({ status: "disabled" }), "off");
  for (const status of ["", undefined, "something-new"]) assert.equal(result({ status }), "unknown", String(status));
  const old = (status) => KO.rows("scheduler-runs", { inventory_runs: [{ id: "x", status, started_at: ago(9000) }] })[0].state[0];
  assert.equal(old("active"), "완료");
  assert.equal(old("collecting"), "끝나지 않음");
  assert.equal(old("something-new"), "상태 기록 없음");
});

test("when every regular job stopped, the screen names the server", () => {
  const screen = KO.TASK_SCREENS["scheduler-runs"];
  const note = (minutes) => { const d = { regular_jobs: ["logs", "metrics"].map((id) => ({ id, interval_seconds: 60, status: "healthy", last_run: ago(minutes) })) }; return screen.note(d, screen.read(d)); };
  assert.match(note(500), /모두 멈춰 있습니다/);
  assert.equal(note(1), "");
  assert.match(screen.note({}, []), /불러오지 못했습니다/);
});

test("a resource list of the earlier version is not the current one", () => {
  const row = KO.rows("scheduler-runs", data("scheduler-runs")).find((r) => r.old && r.raw.resource_count);
  const text = KO.drawer(row).summary.join(" ");
  assert.match(text, /지금 실행 중인 작업이 아닙니다/);
  assert.match(text, /지금 쓰지 않습니다/);
});

test("a discussion without one opinion is a result and not a failure", () => {
  const rows = KO.rows("background-tasks", data("background-tasks"));
  const of = (status) => rows.find((row) => row.raw.status === status);
  assert.equal(of("held").failed, false);
  assert.equal(of("held").tone, "neutral");
  assert.equal(of("aborted").failed, true);
  assert.doesNotMatch(of("held").name, /signal\./);
  assert.equal(rows.at(-1).old, true, "old records come last");
});

test("an investigation tells its state, its reason and its answer", () => {
  const task = (over) => ({ operator_tasks: [{ task_id: "t1", status: "running", resource: "vm-1", request_summary: "why", created_ms: NOW - 60000, started_ms: NOW - 50000, session_id: "investigation-t1", ...over }] });
  const row = (over, side = KO) => side.rows("background-tasks", task(over))[0];
  const running = KO.drawer(row({}));
  assert.match(running.summary[0], /지금 조사하고 있습니다/);
  assert.equal(running.next.links[0].label, "조사 취소");
  assert.equal(KO.figures("background-tasks", { ...task({ status: "queued" }), deliberations: [] })[0].value, 1);
  const lost = row({ status: "failed", reason: "process_lost", ended_ms: null });
  assert.equal(lost.failed, true);
  assert.match(KO.drawer(lost).summary[0], /다시 시작되어/);
  assert.equal(KO.drawer(lost).next, null);
  assert.equal(row({ status: "cancelled", reason: "cancelled_by_person" }).failed, false);
  const done = row({ status: "succeeded", ended_ms: NOW, answer: "## A", evidence_count: 2 });
  assert.equal(done.result, "답변 있음", "an answer without a first sentence is still an answer");
  const panel = KO.drawer(done);
  assert.equal(panel.sections[0].title, "답변");
  assert.equal(panel.next.links[0].href, "/chat/sessions/investigation-t1");
  for (const status of ["queued", "running", "succeeded", "failed", "timed_out", "cancelled"]) assert.doesNotMatch(row({ status }).state[0], /기록 없음/, status);
});

test("a stored automation is never shown as running", () => {
  const d = data("workflow-apps");
  d.workflows[0].lifecycle = "enforce";
  const running = KO.figures("workflow-apps", d)[1];
  assert.equal(running.value, 0);
  const row = KO.rows("workflow-apps", d)[0];
  assert.equal(row.mode, "enforce");
  assert.match(KO.drawer(row).summary.join(" "), /지금은 아무것도 바꾸지 않습니다/);
});

test("an old GPU measurement is neither normal nor counted", () => {
  const node = { gpu_id: "g1", model: "NVIDIA A10", resource_ref: "scope/x", observed_at: ago(60), collector_status: "ready", vram_pct: 40, utilization_pct: 20 };
  const read1 = (over) => KO.rows("gpu", { nodes: [{ ...node, ...over }] })[0];
  assert.equal(read1({}).key, "ok");
  assert.equal(read1({ vram_pct: 91 }).key, "alert");
  assert.equal(read1({ collector_status: "stale", vram_pct: 91 }).key, "old");
  assert.equal(read1({ power_state: "VM deallocated" }).key, "off");
  assert.equal(read1({ power_state: "VM deallocated", state_late: true }).key, "late");
  assert.equal(read1({ collector_status: "not-connected", vram_pct: null, utilization_pct: null }).key, "unread");
  const [measured, memory, look] = KO.figures("gpu", { nodes: [{ ...node, collector_status: "stale", vram_pct: 91 }] });
  assert.deepEqual([measured.value, memory.value, look.value], [0, null, null]);
});

test("a link opens a job, one of its runs, or the action of a finding", () => {
  const S = KO.TASK_SCREENS;
  const jobs = data("scheduler-runs");
  S["scheduler-runs"].rows = S["scheduler-runs"].read(jobs);
  assert.equal(KO.openTaskLink("scheduler-runs", "inventory").id, "inventory");
  assert.equal(KO.openTaskLink("scheduler-runs", jobs.cve_sync_runs[1].run_id).id, jobs.cve_sync_runs[1].run_id);
  const runs = data("processes");
  S.processes.rows = S.processes.read(runs);
  assert.equal(KO.openTaskLink("processes", runs.action_runs.items[3].correlation_id).id, runs.action_runs.items[3].run_id);
  assert.equal(KO.openTaskLink("processes", "nothing"), false);
});

test("the English lists and drawers hold no Korean text", () => {
  for (const panel of Object.keys(EN.TASK_SCREENS)) {
    const d = data(panel);
    for (const p of d.processes || []) Object.assign(p, { target_resource_id: "x" });
    const rows = EN.rows(panel, d);
    assert.ok(rows.length > 0, panel);
    for (const row of [...rows, ...rows.flatMap((r) => r.runs || [])]) {
      const panelText = JSON.stringify(EN.drawer(row), (key, v) => (key === "refs" ? undefined : v));
      assert.doesNotMatch(panelText, HANGUL, `${panel} ${row.id}`);
    }
    assert.doesNotMatch(JSON.stringify(EN.figures(panel, d)), HANGUL, panel);
  }
});
