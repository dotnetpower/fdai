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
  const context = { window: { FdaiParts: { tx: (ko, en) => (lang === "en" ? en : ko) } }, OPS_MONITOR_NAME_TEXT: {}, OPS_MONITOR_CHECK_TEXT: {}, formatEventClockWithDate: (at) => at.slice(0, 10) };
  vm.runInNewContext(`${SRC}\n;this.read = opsReadAlert; this.sections = opsOwnChangeSections; this.others = opsOtherInstallationSections; this.other = opsOtherInstallation; this.missed = opsMissedAlertSections;`, context);
  const plain = (value) => JSON.parse(JSON.stringify(value));
  return { read: (a) => plain(context.read(a)), sections: (a) => plain(context.sections(a)), others: (a) => plain(context.others(a)), other: (a) => plain(context.other(a)), missed: (a) => plain(context.missed(a)) };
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

test("the acts of an installation are named, and readings alone have a title of their own", () => {
  const acts = (list) => load("ko").read({ category: "fdai_installation_acts", title: "x", resource: GROUP, observation: `Each act was checked [acts_done=2; acts=${list}]` });
  assert.equal(acts("app-secrets:2").title[0], "FDAI 설치·업데이트 중 앱의 비밀 값 조회");
  const mixed = JSON.stringify(acts("app-secrets:1,database:1,key-vault:1,network-rules:1,storage:2"));
  for (const text of ["FDAI 설치가 만든 리소스와 연결", "FDAI 앱의 비밀 값 조회", "데이터베이스 생성·설정", "Key Vault 생성·설정", "네트워크 보안 그룹 생성·설정", "저장소 생성·설정", "2건"]) assert.ok(mixed.includes(text), text);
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

const other = (confirmed, category = "fdai_other_installation") => ({ category, resource: GROUP, title: "Another FDAI is being installed in this subscription",
  observation: `x [actor=a@example.com; installation=0123456789abcdef01234567; confirmed=${confirmed}; roles=AcrPull:3,Key Vault Secrets User:7; acts=peering:1]` });

test("another installation asks for a confirmation until an owner gave it", () => {
  const { read, others, other: seen } = load("ko");
  assert.equal(read(other("no")).title[0], "이 구독에 다른 FDAI가 설치되고 있습니다");
  assert.match(read(other("no")).summary[0], /권한 10개.*아직 확인되지 않았습니다/);
  assert.match(read(other("no")).next[0], /모르는 설치면/);
  assert.equal(read(other("yes")).title[0], "우리가 설치한 다른 FDAI");
  const [roles, acts] = others(other("no"));
  assert.deepEqual([roles.count, roles.facts], ["10개", [["AcrPull", "3개"], ["Key Vault Secrets User", "7개"]]]);
  assert.deepEqual(acts.facts, [["네트워크 연결", "1건"]]);
  assert.equal(seen(other("no")).id, "0123456789abcdef01234567");
  assert.equal(seen(other("no", "activity_threat_hit")), null);
  assert.deepEqual(others({ category: "fdai_other_installation", observation: "x" }), []);
});

test("acts that an earlier version did not report are one alert with the gravest first", () => {
  const vault = "/subscriptions/s/resourcegroups/rg/providers/microsoft.keyvault/vaults/kv-shop";
  const alert = { category: "fdai_missed_alerts", resource: "/subscriptions/s", title: "31 acts",
    observation: `x [missed=31; from_ms=1767225600000; to_ms=1767312000000; checks=al-25:30,ex-12:1; items=ex-12|1767225600000|a@example.com|/subscriptions/s/resourcegroups/rg,al-25|1767312000000||${vault}]` };
  const { read, missed } = load("ko");
  const seen = read(alert);
  assert.equal(seen.title[0], "이전 버전이 알리지 못한 작업 31건");
  assert.deepEqual(seen.facts, [[["작업이 있었던 기간", "Time of the acts"], ["2026-01-01 ~ 2026-01-02", "2026-01-01 ~ 2026-01-02"]]]);
  const [kinds, acts] = missed(alert);
  assert.deepEqual([kinds.count, kinds.facts], ["31건", [["Key Vault 접근 정책 변경·삭제·영구 삭제", "30건"], ["짧은 시간에 많은 리소스 삭제", "1건"]]]);
  assert.deepEqual([acts.title, acts.list.length], ["먼저 확인할 작업", 2]);
  assert.match(acts.text, /나머지 29건/);
  assert.deepEqual(acts.list[1], { name: "kv-shop", ref: vault, sub: "Key Vault 접근 정책 변경·삭제·영구 삭제 · 실행한 계정 기록 없음 · 2026-01-02" });
  assert.match(acts.list[0].sub, /a@example\.com/);
  assert.deepEqual(missed(other("no")), []);
});

test("an alert about a threat reads the same with and without the account", () => {
  const { read } = load("ko");
  const op = "Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write";
  const seen = (more) => read({ category: "activity_threat_hit", resource: `${GROUP}/providers/microsoft.network/virtualnetworks/vnet-a/virtualnetworkpeerings/to-b`, title: "Activity Threat MITRE-CLOUD-NET-009: Virtual Network Peering or Transit Route Created or Changed", observation: `${op} on ${GROUP} (T1090.002 - External Proxy)${more}` });
  const [old, now] = [seen(""), seen(` [actor=ann@example.com; op=${op}]`)];
  assert.deepEqual([now.title, now.operation, old.operation], [old.title, op, op]);
  const labels = (alert) => alert.facts.map(([label]) => label[0]);
  assert.ok(labels(old).includes("보안 분류"));
  assert.deepEqual(labels(now).filter((label) => label !== "실행한 주체"), labels(old));
  assert.ok(labels(now).includes("실행한 주체"));
});
