const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../assets/js/fdai-subscription-shield-inline.js"), "utf8");

function load(lang) {
  const names = ["tUi", "tShield", "alertTitle", "alertBody", "crossPathCount", "coverageNotes", "worstPostureGrade", "entryCount"];
  const code = names.map((name) => {
    const start = SRC.indexOf(`  function ${name}(`);
    assert.notEqual(start, -1, name);
    return SRC.slice(start, SRC.indexOf("\n  }\n", start) + 5);
  }).join("\n");
  const window = { fdaiV1I18n: { t: (ko, en) => (lang === "en" ? en : ko) } };
  return vm.runInNewContext(`${code}\n;({ alertTitle, alertBody, crossPathCount, coverageNotes, worstPostureGrade, entryCount })`, { window });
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

test("the grade is the worst one, whatever the order of the subscriptions", () => {
  const { worstPostureGrade } = load("ko");
  const subs = (...grades) => grades.map((posture_grade) => ({ posture_grade }));
  assert.equal(worstPostureGrade(subs("HARDENED", "ELEVATED_RISK"), 0), "ELEVATED_RISK");
  assert.equal(worstPostureGrade(subs("IRONCLAD", "ABSTAINED"), 0), "ABSTAINED");
  assert.equal(worstPostureGrade(subs("IRONCLAD"), 0), "IRONCLAD");
  assert.equal(worstPostureGrade(subs("IRONCLAD"), 1), "ELEVATED_RISK");
  assert.equal(worstPostureGrade(subs("CRITICAL_EXPOSURE"), 1), "CRITICAL_EXPOSURE");
  assert.equal(worstPostureGrade([], 0), "NOT_MEASURED");
});

test("a shortened list keeps the count of everything found", () => {
  const { entryCount } = load("ko");
  assert.equal(entryCount({ alerts: [1, 2], alert_count: 900 }, "alerts", "alert_count"), 900);
  assert.equal(entryCount({ alerts: [1, 2] }, "alerts", "alert_count"), 2);
  assert.equal(entryCount({}, "alerts", "alert_count"), 0);
});

// Runs the read part of the card with a server that answers when the test says so.
function loadReader(answers, { panelOff = false } = {}) {
  const part = (from, to) => {
    const start = SRC.indexOf(from);
    assert.notEqual(start, -1, from);
    return SRC.slice(start, SRC.indexOf(to, start));
  };
  const asked = [];
  const waiting = [];
  const window = { fdaiIsPanelDisabled: () => panelOff };
  const code = [
    part("  const st = {", "\n  };") + "\n  };",
    "function mountIntoVisiblePanels() {} function activeTargetPanelVisible() { return true; }",
    part("  async function readAnswers()", "\n  document.addEventListener"),
    part("  function ensureLoadedWhenVisible()", "\n  function init()"),
    "({ st, refreshAll, ensureLoadedWhenVisible });",
  ].join("\n");
  const fetchJson = (url) => {
    const name = url.replace("/api/v1/subscription-shield/", "");
    asked.push(name);
    return new Promise((resolve) => waiting.push(() => resolve(answers[name] ?? null)));
  };
  const card = vm.runInNewContext(code, { window, fetchJson });
  return { ...card, asked, window, answer: () => waiting.splice(0).forEach((fn) => fn()) };
}

const plain = (value) => JSON.parse(JSON.stringify(value));
const ANSWERS = {
  overview: { data: { measurement_status: "measured", total_resources: 9, subscriptions: [{ id: "s" }], alert_count: 1 } },
  "choke-points": { data: { measurement_status: "measured", choke_points: [{ node_id: "n" }], choke_point_count: 120 } },
  "inbox-alerts": { data: { measurement_status: "measured", alerts: [{ title: "a" }], alert_count: 900 } },
};

test("another screen gets the answers of the card without a second read", async () => {
  const card = loadReader(ANSWERS);
  card.ensureLoadedWhenVisible();
  const waiting = card.window.fdaiSubscriptionShieldAnswers();
  card.answer();
  assert.deepEqual(plain(await waiting), {
    measurement_status: "measured", total_resources: 9, subscriptions: [{ id: "s" }],
    choke_points: [{ node_id: "n" }], choke_point_count: 120, alerts: [{ title: "a" }], alert_count: 900,
  });
  assert.equal(card.asked.filter((name) => name === "overview").length, 1);
});

test("the card does not read again while a read is in progress", async () => {
  const card = loadReader(ANSWERS);
  card.ensureLoadedWhenVisible();
  card.ensureLoadedWhenVisible();
  assert.equal(card.asked.length, 6);
  card.answer();
  await new Promise(setImmediate);
  card.ensureLoadedWhenVisible();
  assert.equal(card.asked.length, 6);
});

test("a refresh during a read gives the newest answers", async () => {
  const card = loadReader(ANSWERS);
  card.refreshAll();
  const waiting = card.window.fdaiSubscriptionShieldAnswers();
  const first = card.st.shared;
  card.refreshAll();
  assert.notEqual(card.st.shared, first);
  card.answer();
  assert.equal((await waiting).alert_count, 900);
});

test("a screen must ask on its own when the card has no complete measured answer", async () => {
  assert.equal(await loadReader(ANSWERS).window.fdaiSubscriptionShieldAnswers(), null);
  const refused = { measurement_status: "not-measured", error: "HTTP 503" };
  for (const [answers, options] of [
    [{ ...ANSWERS, overview: refused }],
    [{ ...ANSWERS, "choke-points": refused }],
    [{ ...ANSWERS, "inbox-alerts": null }],
    [ANSWERS, { panelOff: true }],
  ]) {
    const card = loadReader(answers, options);
    card.refreshAll();
    const waiting = card.window.fdaiSubscriptionShieldAnswers();
    card.answer();
    assert.equal(await waiting, null);
  }
});
