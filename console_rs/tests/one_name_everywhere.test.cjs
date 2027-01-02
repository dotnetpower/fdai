// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";
// One action, one automation and one agent role have one name on every screen, in both languages.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ROOT = path.join(__dirname, "..");
const HANGUL = /[가-힣]/;
const read = (root, file) => fs.readFileSync(path.join(root, file), "utf8")
  .replace(/^\s*(?:\/\*|<!--) @include: (\S+) (?:\*\/|-->)\s*$/gm, (_, part) => read(root, part));

const PAGE_CATALOG = {
  overview: "overview/scripts/00-overview-i18n.js",
  operations: "operations/scripts/00-i18n-operations.js",
  agents: "agents/scripts/00-i18n.js",
  evidence: "evidence/scripts/00-evidence-i18n.js",
  governance: "governance/scripts/00-i18n-catalog.js",
  settings: "settings/scripts/00-settings-i18n.js",
  labs: "labs/scripts/00-labs-i18n.js",
  chat: "chat/scripts/00-chat-i18n.js",
};

// `languages` is what the browser asks for. `ready` and `timers` collect the start-up callbacks, for a test to run.
function loadEngine(page, { catalog = true, languages = [], ready = [], timers = [] } = {}) {
  const window = {
    location: { search: "" }, navigator: { languages }, addEventListener() {}, setTimeout: (run) => timers.push(run), requestAnimationFrame() {}, dispatchEvent() {},
    localStorage: { getItem: () => null, setItem() {} },
    document: {
      documentElement: { lang: "ko", setAttribute() {} }, readyState: "loading",
      addEventListener: (name, run) => { if (name === "DOMContentLoaded") ready.push(run); },
    },
    URLSearchParams, WeakMap, Node: {}, Element: function Element() {}, CustomEvent: function CustomEvent() {}, Event: function Event() {}, console,
  };
  window.window = window;
  vm.createContext(window);
  vm.runInContext(read(path.join(ROOT, "templates"), PAGE_CATALOG[page]), window);
  vm.runInContext(read(path.join(ROOT, "assets"), "js/fdai-console-i18n.js"), window);
  if (catalog) vm.runInContext(read(path.join(ROOT, "assets"), "js/fdai-console-i18n-catalog.js"), window);
  return Object.assign(window.fdaiV1I18n, { run: (code) => vm.runInContext(code, window) });
}

const file = (name) => fs.readFileSync(path.join(ROOT, name), "utf8");
const names = Object.fromEntries([...file("templates/shared/action-names.js").matchAll(/"([\w.-]+)": \["(.*?)", "(.*?)"\]/g)].map((m) => [m[1], [m[2], m[3]]]));

test("every action of the catalog has one name", () => {
  const catalog = fs.readdirSync(path.join(ROOT, "../rule-catalog/action-types")).filter((f) => f.endsWith(".yaml")).map((f) => f.slice(0, -5));
  assert.deepEqual(catalog.filter((id) => !names[id]), []);
});

test("every list of action names says the same", () => {
  const lists = {
    "templates/operations/scripts/16-readable-text.js": /^\s*"([\w.-]+)": \["([^"]*)", "([^"]*)"\]/gm,
    "templates/overview/scripts/17-control-assurance.js": /^\s*"([\w.-]+)": \["([^"]*)", "([^"]*)"\]/gm,
    "templates/overview/scripts/12-dashboard-home.js": /^\s*"([\w.-]+)": \["([^"]*)", "([^"]*)"\]/gm,
    "templates/agents/scripts/01-panel-fresh-ttl-ms.js": /^\s*"([\w.-]+)": \["([^"]*)", "[^"]*"\]/gm,
    "assets/js/live/01-hydration-and-pulse.js": /^\s*"([\w.-]+)": "([^"]*)",$/gm,
    "src/domains/chat/planned_orders.rs": /^\s*\("([\w.-]+)", "([^"]*)", "([^"]*)"\),$/gm,
  };
  for (const [name, pattern] of Object.entries(lists)) {
    const found = [...file(name).matchAll(pattern)].filter((m) => names[m[1]]);
    assert.ok(found.length >= 8, `${name} has ${found.length} names`);
    for (const [, id, ko, en] of found) assert.deepEqual([ko, en ?? names[id][1]], names[id], `${id} in ${name}`);
  }
});

test("the names of actions and automations have English", () => {
  const engine = loadEngine("agents");
  engine.setLang?.("en");
  const live = file("assets/js/live/01-hydration-and-pulse.js");
  const map = live.slice(live.indexOf("function humanizeWorkflowName"), live.indexOf("const PLAIN_KO_RULES"));
  const automations = [...map.matchAll(/^\s*"[\w-]+": "([^"]+)",$/gm)].map((m) => m[1]);
  assert.ok(automations.length > 25);
  assert.deepEqual(automations.filter((ko) => HANGUL.test(engine.translate(ko))), []);
  assert.deepEqual(Object.values(names).filter(([ko, en]) => engine.translate(ko) !== en), []);
});

test("titles of agent discussions carry no signal codes and no working titles", () => {
  const { title, signal } = vm.runInNewContext(`(() => {${file("templates/shared/signal-text.js")}\nreturn { title: fdaiDiscussionTitle, signal: fdaiSignalName };})()`);
  assert.equal(title("해결책이 없는 신호 검토: signal.anomaly.log_error_burst (app-1)"), "해결책을 찾는 신호: 로그 오류 급증 (app-1)");
  assert.equal(title("Unsolved signal: signal.cost-anomaly (Example)", true), "Signal without a solution: Unusual cost (Example)");
  assert.equal(title("[오전 스탠드업] 구독 취약점·외부 노출(해킹 차단) 선제 방어 토론"), "취약점과 외부 노출 점검");
  assert.equal(title("[Weekly Review] Capacity Right-Sizing & Scale-In Cost/Resilience Review", true), "Review of capacity and cost");
  assert.equal(title("PostgreSQL 연결 수 검토"), "PostgreSQL 연결 수 검토");
  assert.equal(signal("object-storage.https-only.required"), null);
});

test("every sentence that an agent writes as a reason has words in both languages", () => {
  const sentence = vm.runInNewContext(`(() => {${file("templates/shared/signal-text.js")}\nreturn fdaiAgentSentence;})()`);
  const written = {
    "cpupercentage is 97.6, usually 1.4": ["CPU 사용률 97.6%, 평소 1.4%", "CPU usage 97.6%, usually 1.4%"],
    "cpupercentage reaches 90% in 1 hours": ["약 1시간 뒤 CPU 사용률 90% 예상", "CPU usage expected to reach 90% in about 1 hour"],
    "dry_run_refused:azure_403:AuthorizationFailed:Microsoft.Compute/virtualMachines/write:Virtual Machine Contributor": ["FDAI 실행 ID에 권한이 없음. 이 리소스에 'Virtual Machine Contributor' 역할을 주세요 (필요한 권한: Microsoft.Compute/virtualMachines/write)", "The FDAI executor has no permission. Give it the role 'Virtual Machine Contributor' on this resource (needs Microsoft.Compute/virtualMachines/write)"],
    "executor_refused:azure_403:AuthorizationFailed": ["FDAI 실행 ID에 이 리소스를 바꿀 권한이 없음", "The FDAI executor may not change this resource"],
    "executor_refused:azure_work_failed:ProvisioningDisabled: Provisioning is not supported.": ["Azure가 이 구독이나 지역에서는 이 구성을 제공하지 않음", "Azure does not offer this to the subscription or in this region"],
    "dry_run_refused:cluster_not_reachable": ["클러스터의 API 서버에 연결하지 못함. 방화벽에서 '*.hcp.<지역>.azmk8s.io'의 443 포트를 허용했는지 확인하세요", "The API server of the cluster is not reachable. Check whether the firewall allows *.hcp.<region>.azmk8s.io on port 443"],
    "dry_run_refused:the_machine_does_not_run": ["가상 머신이 꺼져 있음", "The virtual machine does not run"],
    "dry_run_refused:no_healthy_standby_in_another_zone": ["다른 영역에 정상인 대기 서버가 없어 전환하지 않음", "No healthy standby runs in another zone"],
    "dry_run_refused:an_nfs_share_needs_this_setting": ["NFS 공유를 쓰는 저장소라 HTTPS 전용으로 바꾸면 연결이 끊김", "The account has an NFS share, which stops working with HTTPS only"],
    "Resilience score 16 of 100": ["복원력 점수 100점 중 16점", "Resilience score 16 of 100"],
    "3 of 40 verdicts would be different now": ["지난 판단 40건을 다시 확인해 3건이 달라짐", "3 of 40 earlier decisions would be different now"],
    "Monthly proof that a change can be undone. It adds one tag and removes it again": ["매달 하는 되돌리기 시험: 태그 하나를 붙였다가 되돌림", "Monthly test of the way back: adds one tag and removes it again"],
  };
  for (const [text, words] of Object.entries(written)) {
    assert.deepEqual([...sentence(text)], words);
  }
  for (const text of ["percentage_cpu stayed below 5% while cost rose", "9 configuration changes within one hour", "object-storage.rule 12", "a.rule could not be judged: error"]) {
    const words = sentence(text);
    if (text === "object-storage.rule 12") assert.equal(words, null);
    else assert.match(words[0], /[가-힣]/);
  }
});

test("the shared names are visible to every script of a page", () => {
  for (const page of ["operations", "agents", "governance", "evidence"]) {
    const html = file(`templates/${page}.html`);
    const at = html.indexOf("/* @include: shared/signal-text.js */");
    assert.ok(at > 0, `${page} loads the names`);
    // A script inside "(() => {" keeps its names to itself.
    assert.equal((html.slice(0, at).match(/^\s*\(\(\) => \{/gm) || []).length, (html.slice(0, at).match(/^\s*\}\)\(\);/gm) || []).length, `${page} loads them outside of a closed scope`);
  }
});
