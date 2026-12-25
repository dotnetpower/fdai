const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../assets/js/fdai-subscription-shield-inline.js"), "utf8");

function load(lang) {
  const names = ["tUi", "tShield", "alertTitle", "alertBody", "crossPathCount", "coverageNotes"];
  const code = names.map((name) => {
    const start = SRC.indexOf(`  function ${name}(`);
    assert.notEqual(start, -1, name);
    return SRC.slice(start, SRC.indexOf("\n  }\n", start) + 5);
  }).join("\n");
  const window = { fdaiV1I18n: { t: (ko, en) => (lang === "en" ? en : ko) } };
  return vm.runInNewContext(`${code}\n;({ alertTitle, alertBody, crossPathCount, coverageNotes })`, { window });
}

test("every alert has a readable title in both languages", () => {
  const full = { title_ko: "공격 경로", title_en: "Attack path", body_ko: "본문", body_en: "Body" };
  assert.equal(load("ko").alertTitle(full), "공격 경로");
  assert.equal(load("en").alertTitle(full), "Attack path");
  assert.equal(load("en").alertBody(full), "Body");
  const plain = { title: "Stale subscription" };
  assert.equal(load("ko").alertTitle(plain), "Stale subscription");
  assert.equal(load("ko").alertBody(plain), "");
});

test("the card says what the path search left out", () => {
  const { coverageNotes } = load("ko");
  assert.equal(coverageNotes({}).length, 0);
  assert.equal(coverageNotes({ truncated: true }).length, 1);
  assert.equal(coverageNotes({ truncated: true, unread_role_count: 1, shortened_role_count: 1 }).length, 3);
  const [note] = coverageNotes({ unread_role_count: 3 });
  assert.match(note, /역할 할당 3개/);
  assert.match(load("en").coverageNotes({ unread_role_count: 3 })[0], /3 role assignments/);
});

test("the path count is the total, not the length of the shortened list", () => {
  const { crossPathCount } = load("ko");
  assert.equal(crossPathCount({ cross_subscription_paths: [1, 2], cross_subscription_path_count: 200 }), 200);
  assert.equal(crossPathCount({ cross_subscription_paths: [1, 2] }), 2);
  assert.equal(crossPathCount({}), 0);
});
