// Rules of the live monitoring screen (18-live-monitor.js), its feed (07), its stream (09) and its cards (19), run as shipped.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => fs.readFileSync(path.join(__dirname, "../templates/operations/scripts", name), "utf8");
const between = (text, from, to) => {
  const start = text.indexOf(from);
  const end = text.indexOf(to, start);
  assert.ok(start >= 0 && end > start, `${from} exists`);
  return text.slice(start, end);
};
const monitor = read("18-live-monitor.js");
const logic = between(monitor, "// <fdai-ops-live-logic>", "// </fdai-ops-live-logic>");
const boardLogic = between(read("19-live-board.js"), "// <fdai-ops-live-board-logic>", "// </fdai-ops-live-board-logic>");
const plain = (v) => JSON.parse(JSON.stringify(v));

const NAMES = [
  "LIVE_SOURCES", "liveAgentRecord", "liveSignalReason", "liveSignalRule", "liveRefType", "liveRetrySeconds", "liveAgentId", "liveScopeKey", "liveSubOf", "liveScopedBuckets",
  "liveScopeTotals", "liveMergeBuckets", "liveHeatCuts", "liveHeatLevel", "liveFillFrame", "liveRises", "isOpenLiveIncident", "liveConnectionText",
];
const live = vm.runInNewContext(`(() => {${logic}\nreturn { ${NAMES.join(", ")} };})()`);

const SUB_A = "11111111-2222-3333-4444-555555555555";
const SUB_B = "66666666-7777-8888-9999-aaaaaaaaaaaa";
const SUBS = { "scope-aaaa": SUB_A, "scope-bbbb": SUB_B };

test("a resource reference leads to the subscription that owns it", () => {
  assert.equal(live.liveSubOf("scope-aaaa/resource-group/rg-example/providers/x/y", SUBS), SUB_A);
  assert.equal(live.liveSubOf("resource:scope-bbbb", SUBS), SUB_B);
  assert.equal(live.liveSubOf(`/subscriptions/${SUB_B.toUpperCase()}/resourceGroups/rg-example`, SUBS), SUB_B);
  assert.equal(live.liveSubOf("scope-cccc/resource-group/rg-example", SUBS), "", "an unknown scope is not guessed");
  assert.equal(live.liveSubOf("policies/**/*.rego", SUBS), "");
});

test("figures follow the selected subscription", () => {
  const buckets = [{ slot_utc: "2026-12-28T10:45:00Z", total: 10, hil: 1, deny: 0, collected: 6, by_scope: { "scope-aaaa": [5, 1, 0, 4], "scope-bbbb": [2, 0, 0, 2] } }];
  assert.equal(live.liveScopedBuckets(buckets, "all", SUBS), buckets);
  assert.deepEqual(plain(live.liveScopedBuckets(buckets, SUB_A, SUBS)), [{ slot_utc: "2026-12-28T10:45:00Z", total: 5, hil: 1, deny: 0, collected: 4 }]);
  const counts = { "": { open_incidents: 1 }, "scope-aaaa": { resources: 4, hil_pending: 2, open_incidents: 1 }, "scope-bbbb": { resources: 3 } };
  assert.deepEqual(plain(live.liveScopeTotals(counts, "all", SUBS)), { resources: 7, hil_pending: 2, open_incidents: 2 });
  assert.deepEqual(plain(live.liveScopeTotals(counts, SUB_B, SUBS)), { resources: 3, hil_pending: 0, open_incidents: 0 });
  assert.equal(live.liveScopeTotals(null, "all", SUBS), null);
});

test("a live update replaces whole slots, also with a lower count", () => {
  const base = [{ slot_utc: "2026-12-28T10:00:00Z", total: 9, hil: 0, deny: 0, collected: 9 }, { slot_utc: "2026-12-28T09:30:00Z", total: 4, hil: 0, deny: 0, collected: 4 }];
  const recent = [
    { slot_utc: "2026-12-28T10:00:00Z", total: 3, hil: 0, deny: 0, collected: 1, by_scope: { "scope-aaaa": [3, 0, 0, 1] } },
    { slot_utc: "2026-12-28T10:25:00Z", total: 4, hil: 1, deny: 0, collected: 1, by_scope: { "scope-aaaa": [1, 0, 0, 1] } },
  ];
  const merged = live.liveMergeBuckets(base, recent, 1800000);
  assert.equal(merged.changed, true);
  const slot = plain(merged.buckets.find((b) => b.slot_utc === "2026-12-28T10:00:00Z"));
  assert.equal(slot.total, 7);
  assert.deepEqual(slot.by_scope, { "scope-aaaa": [4, 0, 0, 2] });
  assert.equal(merged.buckets.length, 2);
  assert.equal(live.liveMergeBuckets(merged.buckets, recent, 1800000).changed, false);
});

test("heat levels spread over the active slots", () => {
  const totals = [0, 0, 100, 110, 120, 130, 140, 150, 160, 900];
  const cuts = live.liveHeatCuts(totals);
  assert.deepEqual([0, 100, 120, 140, 900].map((n) => live.liveHeatLevel(n, cuts)), [0, 1, 2, 3, 4]);
  assert.equal(live.liveHeatLevel(7, live.liveHeatCuts([7, 7, 7])), 2, "equal activity is neither low nor high");
  assert.equal(live.liveHeatLevel(0, live.liveHeatCuts([0])), 0);
});

test("a log error burst and other agent records get their own text", () => {
  const burst = live.liveAgentRecord("agent.event", "observability.log-error-burst");
  assert.deepEqual(plain(burst.badge), ["로그 오류 급증", "Log error burst"]);
  assert.equal(burst.tone, "sre");
  assert.match(burst.detail[0], /로그를 확인하세요/);
  assert.deepEqual(plain(live.liveAgentRecord("agent.rollback", "disk").badge), ["되돌리기 준비", "Rollback prepared"]);
  assert.equal(live.liveAgentRecord("control_loop.t0_evaluate", ""), null);
});

test("a reason that an agent wrote reads in both languages", () => {
  assert.deepEqual(plain(live.liveSignalRule("azure-policy.00000000-1111-2222-3333-444444444444")), ["Azure Policy 점검", "Azure Policy check"]);
  assert.deepEqual(plain(live.liveSignalReason("10 configuration changes within one hour")), ["1시간 안에 설정이 10번 바뀜", "10 configuration changes within one hour"]);
  assert.equal(live.liveSignalReason("delay is 95.2 s, usually 40.0 s")[0], "지연 시간 95.2초, 평소 40.0초");
  assert.doesNotMatch(live.liveSignalReason("anomaly on scope-aaaa/resource-group/rg-example/providers/x/y/z").join(" "), /scope-/);
  assert.equal(live.liveSignalReason("no_rule_denied"), null);
  assert.equal(live.liveSignalRule("signal.drift")[0], "짧은 시간에 반복된 변경");
  assert.equal(live.liveSignalRule("object-storage.public-access.deny"), null);
  assert.equal(live.liveRefType("scope-aaaa/resource-group/rg-example/providers/microsoft.app/containerapps/app-example"), "microsoft.app/containerapps");
});

test("agents and collectors have a name and an icon", () => {
  assert.equal(live.liveAgentId("fdai.pantheon.huginn"), "huginn");
  assert.equal(live.liveAgentId("Muninn"), "muninn");
  assert.equal(live.liveAgentId("fdai.delivery.azure"), "");
  const icons = Object.values(live.LIVE_SOURCES).map(([ko, en, icon]) => {
    assert.match(ko, /[가-힣]/);
    assert.doesNotMatch(en, /[가-힣]/);
    return icon;
  });
  assert.equal(new Set(icons).size, icons.length, "each collector has its own icon");
});

test("only a rise of a count is reported", () => {
  assert.deepEqual(plain(live.liveRises(null, { incidents: 4, approvals: 30 })), []);
  assert.deepEqual(plain(live.liveRises({ incidents: 4, approvals: 30 }, { incidents: 3, approvals: 30 })), []);
  assert.deepEqual(plain(live.liveRises({ incidents: 4, approvals: 30 }, { incidents: 5, approvals: 29 })), [["incidents", 4, 5]]);
});

test("an update without a list keeps the last known one", () => {
  const last = {};
  live.liveFillFrame({ incidents: [{ correlation_id: "a" }], hil_queue: [] }, last);
  const next = live.liveFillFrame({ incidents: null, hil_queue: [{ approval_id: "b" }] }, last);
  assert.deepEqual(plain(next.incidents), [{ correlation_id: "a" }]);
  assert.deepEqual(plain(next.hil_queue), [{ approval_id: "b" }]);
});

// ---- the feed ----
const feedSource = between(read("07-icon-for-resource-type.js"), "    function normalizeLiveIncidents(", "    function hydrateLivePanel(");
const same = (v) => String(v || "");
const feed = (payload) => {
  const context = {
    liveScopeSubs: SUBS, opsTx: (ko) => ko, hRes: same, hSev: same, hAct: same, hRule: same, hMode: same, hActor: same, hTime: same,
    humanizeIncidentText: same, formatScopeLabelKo: same, shortRef: same, opsIncidentStateKo: same,
    leafResourceName: (v) => same(v).split("/").pop(), iconForResourceType: () => "", safeTone: same,
    hSub: same, isOpenLiveIncidentTile: (t) => t.id.startsWith("inc:") && t.tone !== "live",
    humanizeAuditEventForTicker: (ev) => ({ badge: ev.action_kind, title: ev.target, tone: "live", id: `audit-${ev.seq}`, eventMs: 0 }),
  };
  return vm.runInNewContext(`(() => {${logic}\n${boardLogic}\n${feedSource}\nreturn buildLiveTilesFromPayload;})()`, context)(payload);
};

test("every open incident is in the feed, before newer records", () => {
  const incident = (n, state) => ({ correlation_id: `c${n}`, incident_number: `INC-${n}`, state, opened_at: "2026-12-01T00:00:00Z", resource: "scope-bbbb/x/y" });
  const tiles = feed({
    incidents: [...[1, 2, 3, 4, 5].map((n) => incident(n, "resolved")), ...[6, 7, 8, 9, 10].map((n) => incident(n, "open"))],
    realtime_resources: [{ resource_id: "scope-aaaa/x/vm", observed_at: new Date().toISOString() }],
  });
  assert.deepEqual(plain(tiles.map((t) => t.id)), ["inc:INC-6", "inc:INC-7", "inc:INC-8", "inc:INC-9", "inc:INC-10", "rt:scope-aaaa/x/vm"]);
  assert.equal(tiles[0].sub, SUB_B);
  assert.equal(tiles[5].sub, SUB_A);
});

test("a waiting request has one card and an agent record shows its own agent", () => {
  const tiles = feed({
    hil_queue: Array.from({ length: 12 }, (_, i) => ({ approval_id: `a${i}`, target: "scope-aaaa/x/y" })),
    latest_audit_events: [
      { seq: 1, action_kind: "hil.requested", actor: "Var", target: "scope-aaaa/x/y" },
      { seq: 2, action_kind: "agent.action_run.awaiting_approval", actor: "Thor", target: "scope-aaaa/x/y" },
      { seq: 3, action_kind: "agent.event", actor: "Huginn", resource_type: "observability.log-error-burst", target: "scope-aaaa/x/y" },
    ],
  });
  assert.equal(tiles.filter((t) => t.filter === "hil").length, 12);
  assert.deepEqual(plain(tiles.filter((t) => t.id.startsWith("audit:")).map((t) => t.agentIcon)), ["/agent-icons/huginn.svg"]);
});

test("one status tells the connection, the data time and unusual silence", () => {
  const clock = "10:00:00 KST";
  const say = (o) => plain(live.liveConnectionText({ clock, quietMinutes: 0, ...o }));
  assert.deepEqual(say({ state: "measured" }), ["live", "실시간 연결됨 · 10:00:00 KST 갱신", "Live, updated 10:00:00 KST"]);
  assert.deepEqual(say({ state: "measured", quietMinutes: 180 }).slice(0, 2), ["sre", "실시간 연결됨 · 마지막 활동 3시간 전 · 10:00:00 KST 갱신"]);
  assert.match(say({ state: "measured", quietMinutes: null })[1], /활동 기록 없음/);
  assert.equal(say({ state: "partial" })[0], "sre");
  assert.equal(say({ state: "interrupted", wait: 10 })[1], "실시간 연결 끊김 · 10초 뒤 다시 연결 · 10:00:00 KST까지 받은 내용");
  assert.equal(say({ state: "not-measured", clock: "" })[0], "neutral");
});

// ---- the stream ----
const streamSource = between(read("09-probe-summary-for-badges.js"), "    function closeLiveStream(", "    let opsProbeSeq = 0;");
function openScreen() {
  const seen = { streams: [], waits: [], timers: [], reloads: 0, down: [] };
  const context = {
    console, seen, document: { hidden: false, getElementById: () => null, querySelector: () => null },
    activePanelId: () => "live", setInterval: () => 1, clearInterval() {}, clearTimeout() {},
    setTimeout: (fn, ms) => { seen.waits.push(ms / 1000); seen.timers.push(fn); return 1; },
    window: { fdaiV1Live: { openSse(_url, _onMessage, onError) {
      const es = { closed: false, onError, on: {}, close() { this.closed = true; }, addEventListener(name, fn) { this.on[name] = fn; } };
      seen.streams.push(es);
      return es;
    } } },
  };
  const stubs = ["opsTx", "setStreamingVisual", "renderLiveConnection", "tickLiveRelativeAges", "shimmerPulse", "updateLiveActivity",
    "setLiveSources", "showToast", "notifyLiveRises", "replaceArray", "liveKeepTiles", "buildLiveTilesFromPayload"].map((n) => `function ${n}() { return []; }`).join("\n");
  vm.runInNewContext(`${logic}\n${stubs}
    let liveEventSource = null, sseErrorCount = 0, liveRetryTimer = null, liveAgeTimer = null, liveStreamDown = false;
    let draws = 0, liveDataAtMs = 0, lastLiveSseRxAt = 0, lastLiveSseLatencyMs = null, lastLiveSseFrameSig = "";
    const liveLastFrame = {}, liveTotals = {}, liveHeatmapState = { isLive: true }, liveLastDataFreshness = {}, LIVE_TILES = [], opsPanelFetchedAt = new Map();
    function normalizeLiveSourceHealth() { return []; }
    function normalizeLiveIncidents(raw) { return Array.isArray(raw) ? raw : []; }
    function renderLiveBoard() { draws += 1; }
    function showLiveStreamDown(wait) { seen.down.push(wait); }
    function probeActivePanelApi() { seen.reloads += 1; }
    ${streamSource}
    seen.start = startLiveSse; seen.stop = stopLiveSse; seen.state = () => ({ down: liveStreamDown, draws, failures: sseErrorCount });`, context);
  seen.last = () => seen.streams.at(-1);
  seen.frame = (state) => seen.last().on.tick({ data: JSON.stringify({ measurement_status: state, incidents: null }) });
  return seen;
}

test("the page keeps trying to reconnect and reads the whole screen again afterwards", () => {
  const screen = openScreen();
  screen.start();
  screen.frame("measured");
  assert.equal(screen.reloads, 0);
  for (let i = 0; i < 6; i += 1) {
    screen.last().onError();
    assert.equal(screen.state().down, true);
    screen.timers.at(-1)();
  }
  assert.deepEqual(screen.waits, [2, 5, 10, 20, 30, 30]);
  assert.equal(screen.streams.length, 7);
  assert.ok(screen.streams.slice(0, 6).every((es) => es.closed));
  screen.frame("measured");
  assert.equal(screen.state().down, false);
  assert.equal(screen.reloads, 1);
});

test("a planned end opens the next stream and is not a lost connection", () => {
  const screen = openScreen();
  screen.start();
  screen.frame("measured");
  const first = screen.last();
  first.on.rotate({ data: "{}" });
  assert.equal(first.closed, true);
  assert.equal(screen.streams.length, 2);
  assert.deepEqual(plain(screen.state()), { down: false, draws: 1, failures: 0 });
});

test("a partial update still refreshes the screen", () => {
  const screen = openScreen();
  screen.start();
  screen.frame("partial");
  assert.equal(screen.state().draws, 1);
  screen.frame("partial");
  assert.equal(screen.state().draws, 1, "an update without news does not draw again");
});

// ---- the cards ----
const board = vm.runInNewContext(`(() => {${logic}\n${boardLogic}\nreturn { ${["LIVE_TYPES", "liveTypeText", "liveGroupOf", "liveFeedItems", "liveKeepTiles", "liveFeedGroups", "livePeriod", "liveDayBars", "liveWeekRows", "liveAxisTop", "liveTypeName", "liveSourceProblem"].join(", ")} };})()`);
const NOW = Date.parse("2026-12-28T10:47:00Z");
const minutesAgo = (n) => NOW - n * 60000;
const tile = (id, min, more = {}) => ({ id, title: "t", target: "", status: "", filter: "x", eventMs: minutesAgo(min), raw: {}, rawTarget: "", ...more });

test("an incident has one line, and the record that opened it none", () => {
  const incidents = [
    { incident_number: "INC-1", state: "open", opened_at: new Date(minutesAgo(30)).toISOString(), last_updated_at: new Date(minutesAgo(2)).toISOString() },
    { incident_number: "INC-2", state: "resolved", opened_at: new Date(minutesAgo(90)).toISOString(), last_updated_at: new Date(minutesAgo(20)).toISOString() },
    { incident_number: "INC-3", state: "resolved", opened_at: new Date(minutesAgo(9000)).toISOString(), last_updated_at: new Date(minutesAgo(3000)).toISOString() },
  ];
  const tiles = [tile("inc:INC-1", 30), tile("audit:1", 30, { raw: { action_kind: "incident.opened" } })];
  const items = plain(board.liveFeedItems(tiles, incidents, NOW));
  assert.deepEqual(items.map((i) => [i.id, i.what, i.kind]), [["end:INC-2", "resolved", "alert"], ["open:INC-1", "opened", "alert"]]);
  assert.equal(items[1].tile.id, "inc:INC-1", "the line opens the incident card");
  assert.equal(items[0].tile, null);
});

test("records of the last day stay after an update that does not name them", () => {
  const before = [tile("rt:a", 5), tile("audit:1", 90), tile("audit:2", 1500), tile("hil:1", 5), tile("inc:INC-1", 5)];
  const after = board.liveKeepTiles([tile("rt:a", 1), tile("hil:2", 1)], before, NOW);
  assert.deepEqual(plain(after.map((t) => [t.id, (NOW - t.eventMs) / 60000])), [["rt:a", 1], ["hil:2", 1], ["audit:1", 90]]);
});

test("repeats share a line and each kind has its filter", () => {
  const rt = (n, min, status) => tile(`rt:${n}`, min, { status, rawTarget: `scope-aaaa/resource-group/rg-${n}/x` });
  const tiles = [
    rt(1, 1, "리소스 수정됨"), rt(2, 2, "리소스 수정됨"), rt(3, 2, "리소스 삭제됨"), rt(4, 25, "리소스 수정됨"),
    tile("audit:1", 3, { title: "로그 오류 급증 · app-1", target: "app-1", raw: { resource_type: "observability.log-error-burst" } }),
    tile("audit:2", 13, { title: "로그 오류 급증 · app-1", target: "app-1", raw: { resource_type: "observability.log-error-burst" } }),
    tile("audit:3", 4, { title: "a" }), tile("audit:4", 5, { title: "b" }),
    tile("hil:1", 6, { filter: "hil" }), tile("audit:5", 7, { filter: "deny", target: "x" }), tile("audit:6", 2000), tile("audit:7", 0, { eventMs: 0 }),
  ];
  const groups = plain(board.liveFeedGroups(board.liveFeedItems(tiles, [], NOW)));
  assert.deepEqual(groups.map((g) => [g.kind, g.what, g.items.length]), [
    ["change", "change", 2], ["change", "change", 1], ["signal", "signal", 2], ["check", "routine", 2], ["alert", "request", 1], ["alert", "blocked", 1], ["change", "change", 1],
  ]);
  assert.equal(groups[0].group, "rg-1");
});

test("the feed names its periods in the chosen time zone", () => {
  const seoul = (ms) => new Date(ms + 9 * 3600000).toISOString().slice(0, 10);
  const name = (min, dayOf = seoul) => board.livePeriod(minutesAgo(min), NOW, dayOf)[0];
  assert.deepEqual([1, 9.9, 10, 59, 60, 600].map((n) => name(n)), ["최근 10분", "최근 10분", "최근 1시간", "최근 1시간", "오늘", "오늘"]);
  assert.equal(name(21 * 60), "어제", "22:47 of the day before in Seoul");
  assert.equal(name(700, (ms) => new Date(ms).toISOString().slice(0, 10)), "어제", "23:07 of the day before in UTC");
});

test("a day has 96 bars that end with the current one", () => {
  const bars = plain(board.liveDayBars([
    { slot_utc: "2026-12-28T10:45:00Z", total: 3, collected: 1 }, { slot_utc: "2026-12-28T10:40:00Z", total: 2, hil: 1 },
    { slot_utc: "2026-12-27T11:00:00Z", total: 5 }, { slot_utc: "2026-12-27T10:55:00Z", total: 9 }, { slot_utc: "bad", total: 9 }, null,
  ], NOW));
  assert.equal(bars.length, 96);
  assert.deepEqual([bars[95].total, bars[94].total, bars[94].hil, bars[0].total], [3, 2, 1, 5]);
  assert.equal(bars.reduce((n, b) => n + b.total, 0), 10, "records outside the day are not counted");
});

test("a week puts each half hour on its calendar day", () => {
  const parts = (ms) => { const d = new Date(ms + 9 * 3600000); return { day: d.toISOString().slice(0, 10), minute: d.getUTCHours() * 60 + d.getUTCMinutes() }; };
  const { rows, nowSlot } = plain(board.liveWeekRows([
    { slot_utc: "2026-12-28T10:30:00Z", total: 4 }, { slot_utc: "2026-12-27T15:00:00Z", total: 6 }, { slot_utc: "2026-12-27T14:30:00Z", total: 1 }, { slot_utc: "2026-12-10T00:00:00Z", total: 50 },
  ], NOW, parts));
  assert.equal(nowSlot, 39);
  assert.deepEqual([rows[6].slots[39], rows[6].slots[0], rows[5].slots[47], rows[6].total], [4, 6, 1, 10]);
  assert.equal(rows.reduce((n, r) => n + r.total, 0), 11);
});

test("the scale has a round top at or above the highest value", () => {
  assert.deepEqual([0, 1, 3, 7, 11, 45, 120, 999].map(board.liveAxisTop), [1, 1, 4, 10, 20, 60, 200, 1000]);
});

test("a collector tells its problem and a raw type gets a plain name", () => {
  const say = (s) => board.liveSourceProblem(s)[0];
  assert.equal(say({ coverage: "unreachable", freshness_state: "expired" }), "연결 안 됨");
  assert.equal(say({ coverage: "unmeasured" }), "아직 수집 안 됨");
  assert.equal(say({ freshness_state: "stale" }), "늦어지고 있음");
  assert.equal(say({ status: "partial" }), "일부만 수집됨");
  assert.equal(say({ status: "odd" }), "확인 필요");
  assert.equal(plain(board.liveTypeText("network/privateDnsZones/A"))[0], "DNS 레코드");
  assert.equal(board.liveTypeText("constructor"), null);
  Object.values(board.LIVE_TYPES).forEach(([ko, en]) => { assert.ok(ko); assert.doesNotMatch(en, /[가-힣]/); });
});

test("a resource type is translated by its full name before the part in brackets is left out", () => {
  const english = { "가상 네트워크 (VNet)": "Virtual Network (VNet)", "관리 디스크": "Managed disk" };
  const say = (ko) => english[ko] || ko;
  assert.equal(board.liveTypeName("가상 네트워크 (VNet)", say), "Virtual Network");
  assert.equal(board.liveTypeName("관리 디스크", say), "Managed disk");
  assert.equal(board.liveTypeName("가상 네트워크 (VNet)", (ko) => ko), "가상 네트워크");
  assert.equal(board.liveTypeName(undefined, say), "");
});
