// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../templates/shared/alert-text.js"), "utf8");
const GROUP = "scope-0123456789abcdef/resource-group/rg-example";

function load(lang) {
  const context = { window: { FdaiParts: { tx: (ko, en) => (lang === "en" ? en : ko) } }, OPS_MONITOR_NAME_TEXT: {}, OPS_MONITOR_CHECK_TEXT: {} };
  vm.runInNewContext(`${SRC}\n;this.read = opsReadAlert; this.sections = opsOwnChangeSections;`, context);
  const plain = (value) => JSON.parse(JSON.stringify(value));
  return { read: (a) => plain(context.read(a)), sections: (a) => plain(context.sections(a)) };
}

const alert = (category, items) => ({ category, title: "FDAI was updated", resource: GROUP, observation: `The account that installed FDAI made these changes. Checked [items=${items}]` });
const ITEMS = "create:microsoft.app/jobs/job-a,delete:microsoft.app/jobs/job-a,update:microsoft.app/containerapps/app-a";

test("the title counts the resources and not their changes", () => {
  const { read } = load("ko");
  assert.deepEqual(read(alert("fdai_installation_update", ITEMS)).title, ["FDAI 업데이트로 바뀐 리소스 2개", "Resources changed by an FDAI update: 2"]);
  assert.deepEqual(read(alert("fdai_installation_changes", ITEMS)).title, ["FDAI 설치가 만들거나 바꾼 리소스 2개", "Resources made or changed by the FDAI installation: 2"]);
  assert.equal(read(alert("fdai_installation_changes", ITEMS)).next[0], "할 일이 없습니다. 읽었으면 확인 처리하세요.");
});

test("the drawer lists every resource with its place and what happened to it", () => {
  const [section] = load("ko").sections(alert("fdai_installation_update", ITEMS));
  assert.equal(section.count, "리소스 2개");
  assert.deepEqual(section.list, [
    { name: "job-a", ref: `${GROUP}/providers/microsoft.app/jobs/job-a`, sub: "생성 · 삭제" },
    { name: "app-a", ref: `${GROUP}/providers/microsoft.app/containerapps/app-a`, sub: "변경" },
  ]);
  assert.equal(load("en").sections(alert("fdai_installation_update", ITEMS))[0].list[0].sub, "Created · Deleted");
});

test("another alert and an unreadable list have no such section", () => {
  const { sections } = load("ko");
  assert.deepEqual(sections(alert("unauthorized_change", ITEMS)), []);
  assert.deepEqual(sections(alert("fdai_installation_update", "")), []);
  assert.deepEqual(sections(alert("fdai_installation_update", "<b>,drop:x")), []);
});

test("a return to an older version says so and names both versions", () => {
  const one = { ...alert("fdai_installation_downgrade", ITEMS), observation: `FDAI went back from version 0.7.24 to 0.7.18. Checked [items=${ITEMS}]` };
  const reading = load("ko").read(one);
  assert.deepEqual(reading.title, ["FDAI를 예전 버전으로 되돌렸습니다", "FDAI was returned to an older version"]);
  assert.deepEqual(reading.facts.map(([label, value]) => [label[0], value[0]]), [["되돌리기 전 버전", "0.7.24"], ["되돌린 버전", "0.7.18"]]);
  assert.match(reading.next[0], /모르는 일이면/);
  assert.equal(load("ko").sections(one)[0].list.length, 2);
});
