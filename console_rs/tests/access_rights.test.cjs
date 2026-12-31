// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Role assignments are shown as access rights with names: who holds which role, and where.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (rel) => fs.readFileSync(path.join(__dirname, "..", rel), "utf8");
const S = "scope-0123456789abcdef";
const VAULT = `${S}/resource-group/rg-shop/providers/microsoft.keyvault/vaults/kv-shop`;
const guid = (n) => `00000000-0000-0000-0000-${String(n).padStart(12, "0")}`;
const right = (at, n, more) => ({
  id: `${at}/providers/microsoft.authorization/roleassignments/${guid(n)}`, principal_id: guid(100), who: "id-shop", kind: "ManagedIdentity",
  state: "named", role: "Key Vault Secrets User", scope: "/subscriptions/x", power: 0, holder: `${S}/resource-group/rg-shop/providers/id-shop`, ...more,
});
const ITEMS = [
  right(`${VAULT}/secrets/db-password`, 1),
  right(`${VAULT}/secrets/api-key`, 2),
  right(`${S}/resource-group/rg-shop`, 3, { role: "Contributor", power: 1, who: "Team", kind: "Group", principal_id: guid(101), holder: "" }),
  right(S, 4, { role: "Owner", power: 2, who: "", state: "unread", kind: "User", principal_id: guid(102), holder: "" }),
  right(`${S}/inherited/providers/microsoft.management/managementgroups/mg-root`, 5, { scope: "/providers/Microsoft.Management/managementGroups/mg-root", role: "Owner", power: 2, who: "", state: "missing", principal_id: guid(103), holder: "" }),
];

function load({ lang = "ko", items = ITEMS, names = "read", fail = false } = {}) {
  const context = {
    window: {},
    FdaiParts: {
      tx: (ko, en) => (lang === "en" ? en : ko),
      where: { subscription: () => "Shop" },
      fetchJson: () => { context.reads += 1; return fail ? Promise.reject(new Error("offline")) : Promise.resolve({ data: { measurement_status: "measured", names, needs: [], items } }); },
    },
    reads: 0, setTimeout,
  };
  vm.runInNewContext(`${read("assets/js/shell/04d-access-rights.js")}\n;this.rights = FdaiRights;`, context);
  return { rights: context.rights, context };
}
const plain = (v) => JSON.parse(JSON.stringify(v));

test("a right names its holder, its role and its place, never its ID", async () => {
  const { rights, context } = load();
  await Promise.all([rights.load(), rights.load()]);
  assert.equal(context.reads, 1);
  const r = rights.find(ITEMS[0].id.toUpperCase());
  assert.equal(rights.titleOf(r), "id-shop · Key Vault 비밀 사용자");
  assert.equal(rights.scopeOf(r), "kv-shop · db-password");
  assert.equal(rights.scopeOf(rights.find(ITEMS[2].id)), "리소스 그룹 rg-shop");
  assert.equal(rights.scopeOf(rights.find(ITEMS[3].id)), "구독 Shop");
  assert.equal(rights.scopeOf(rights.find(ITEMS[4].id)), "관리 그룹 mg-root");
  ITEMS.forEach((i) => assert.doesNotMatch(rights.titleOf(rights.find(i.id)), /[0-9a-f]{8}-/));
});

test("an unread name says so and which permission helps, a missing principal is not called unread", async () => {
  const { rights } = load({ lang: "en" });
  await rights.load();
  const [unread, missing] = [3, 4].map((i) => rights.find(ITEMS[i].id));
  assert.equal(rights.whoOf(unread), "Name not read (user)");
  assert.match(rights.namesNote([unread, missing]), /User\.ReadBasic\.All/);
  assert.equal(rights.whoOf(missing), "Principal not found");
  assert.doesNotMatch(rights.namesNote([missing]), /ReadBasic/);
});

test("the rights of a resource are its own, those of its parts and what it inherits", async () => {
  const { rights } = load();
  await rights.load();
  const guids = (list) => plain(list.map((r) => Number(r.guid.slice(-3))));
  const vault = rights.on(VAULT);
  assert.deepEqual(guids(vault.own).sort(), [1, 2]);
  assert.deepEqual(guids(vault.above).sort(), [3, 4, 5]);
  const group = rights.on(`${S}/resource-group/rg-shop`);
  assert.deepEqual(guids(group.own), [3]);
  assert.equal(group.inside, 2);
  // A name that only begins the same is another resource.
  assert.equal(rights.on(`${VAULT}-2`).own.length, 0);
  assert.deepEqual(guids(rights.heldBy(ITEMS[0].holder)).sort(), [1, 2]);
});

test("the ID of an assignment or of a principal finds the rights", async () => {
  const { rights } = load();
  await rights.load();
  assert.equal(rights.byId(guid(3)).length, 1);
  assert.equal(rights.byId(` ${guid(100)} `).length, 2);
  assert.equal(rights.byId("kv-shop").length, 0);
  assert.equal(rights.nameOf(guid(101)), "Team");
  assert.equal(rights.nameOf(guid(102)), "");
  assert.ok(rights.is(ITEMS[0].id) && rights.is("authorization.role-assignment") && !rights.is(VAULT));
});

test("the section of a drawer joins the same right on several parts and one line per place above", async () => {
  const { rights } = load();
  const [section] = await rights.sections(VAULT);
  assert.equal(section.title, "접근 권한");
  assert.equal(section.count, "2건");
  assert.deepEqual(plain(section.list.map((l) => l.name)).sort(), ["id-shop", "관리 그룹 mg-root에서 상속", "구독 Shop에서 상속", "리소스 그룹 rg-shop에서 상속"].sort());
  assert.equal(section.list[0].name, "id-shop");
  assert.match(section.list[0].sub, /^Key Vault 비밀 사용자 · [\w-]+ 외 1곳$/);
});

test("a failed read is told and never looks like no right", async () => {
  const { rights } = load({ fail: true });
  const [section] = await rights.sections(VAULT);
  assert.match(section.text, /불러오지 못했습니다/);
  assert.equal(rights.isReady(), false);
});

test("an alert about a new right says who received it and which role", () => {
  const src = read("templates/shared/alert-text.js");
  const alert = {
    category: "fdai.mon.al-06", title: "[shadow] Azure role assigned: Reader", resource: `/subscriptions/${guid(9)}/resourceGroups/rg-shop/providers/Microsoft.Authorization/roleAssignments/${guid(1)}`,
    observation: `x [actor=${guid(101)}; role=Reader; target_principal=${guid(100)}]`,
  };
  const facts = (FdaiRights) => {
    const context = { window: { FdaiRights }, OPS_MONITOR_NAME_TEXT: {}, OPS_MONITOR_CHECK_TEXT: {} };
    vm.runInNewContext(`${src}\n;this.read = opsReadAlert;`, context);
    return plain(context.read(alert).facts.map(([label, value]) => `${label[0]}: ${value[0]}`));
  };
  const named = { isReady: () => true, nameOf: (id) => ({ [guid(100)]: "id-shop", [guid(101)]: "Team" })[id] || "", roleKo: () => "읽기 권한자" };
  assert.deepEqual(facts(named), ["실행한 주체: Team", "권한을 받은 주체: id-shop", "역할: 읽기 권한자"]);
  assert.deepEqual(facts(undefined), ["실행한 주체: 앱 또는 관리 ID (00000000...)", "권한을 받은 주체: 앱 또는 관리 ID (00000000...)", "역할: Reader"]);
});
