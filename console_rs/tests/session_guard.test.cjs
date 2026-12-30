// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// A background request without a session must not replace the sign-in cookie of another tab.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const source = fs.readFileSync(path.join(__dirname, "..", "assets/js/shell/00-session-guard.js"), "utf8");
const ENDED = () => new Response(null, { status: 403, headers: { "x-ms-middleware-request-id": "1" } });

function page(answer) {
  const sent = [];
  const opened = [];
  class Source extends EventTarget {
    static CLOSED = 2;
    readyState = 1;
    constructor(url) { super(); opened.push(url); }
    close() { this.readyState = 2; }
  }
  const window = Object.assign(new EventTarget(), {
    location: { origin: "https://console.example" },
    EventSource: Source,
    notified: 0,
    __fdaiNotifyAuthExpired: () => { window.notified += 1; },
    fetch: async (input, init) => { sent.push([input, init]); return answer(); }
  });
  new Function("window", "document", source)(window, { baseURI: "https://console.example/operations/live" });
  return { window, sent, opened };
}

test("requests of this origin name themselves and keep their own headers", async () => {
  const { window, sent } = page(() => new Response("{}"));
  await window.fetch("/api/v1/a", { method: "POST", headers: { Accept: "application/json" }, body: "x" });
  await window.fetch(new Request("https://console.example/b", { headers: { "X-Own": "1" } }));
  await window.fetch("https://other.example/c", { headers: { "X-Own": "1" } });
  assert.equal(sent[0][1].headers.get("x-requested-with"), "XMLHttpRequest");
  assert.equal(sent[0][1].headers.get("accept"), "application/json");
  assert.deepEqual([sent[0][1].method, sent[0][1].body], ["POST", "x"]);
  assert.equal(sent[1][1].headers.get("x-own"), "1");
  assert.equal(sent[1][1].headers.get("x-requested-with"), "XMLHttpRequest");
  assert.deepEqual(sent[2][1], { headers: { "X-Own": "1" } });
});

test("an ended session reads as signed out and opens no stream until a request succeeds", async () => {
  let answer = ENDED;
  const { window, opened } = page(() => answer());
  const early = new window.EventSource("/early");
  let failed = 0;
  early.addEventListener("error", () => { failed += 1; });
  assert.equal((await window.fetch("/api/v1/a")).status, 401);
  assert.equal(window.notified, 1);
  assert.deepEqual([early.readyState, failed], [2, 1]);
  const stream = new window.EventSource("/api/v1/live/pulse");
  assert.equal(stream.readyState, window.EventSource.CLOSED);
  await new Promise((done) => { stream.onerror = done; });
  stream.close();
  assert.deepEqual(opened, ["/early"]);

  // The pages open their streams again on this event, which comes once per ended session.
  let restored = 0;
  window.addEventListener("fdai:session-restored", () => { restored += 1; });
  answer = () => new Response("{}");
  await window.fetch("/api/v1/a");
  await window.fetch("/api/v1/a");
  assert.equal(restored, 1);
  new window.EventSource("/api/v1/live/pulse");
  assert.deepEqual(opened, ["/early", "/api/v1/live/pulse"]);
});

test("every page stream opens again when the session is back", () => {
  const root = path.join(__dirname, "..");
  for (const [file, open] of [
    ["assets/js/live/02-humanizers-and-ticker.js", "startGlobalLivePulse()"],
    ["templates/operations/scripts/09-probe-summary-for-badges.js", "startLiveSse()"],
    ["templates/agents/scripts/08-apply-live-activity.js", "openAgentsSse()"]
  ]) {
    const text = fs.readFileSync(path.join(root, file), "utf8");
    const handler = text.split('addEventListener("fdai:session-restored"')[1] || "";
    assert.ok(handler.slice(0, handler.indexOf("});")).includes(open), file);
  }
});

test("a refusal by the Console itself stays a refusal", async () => {
  const { window } = page(() => new Response("{}", {
    status: 403, headers: { "Content-Type": "application/json", "x-ms-middleware-request-id": "1" }
  }));
  assert.equal((await window.fetch("/api/v1/a")).status, 403);
  assert.equal(window.notified, 0);
});

test("the access page, which loads no guard, names its requests too", () => {
  const html = fs.readFileSync(path.join(__dirname, "..", "templates/access_required.html"), "utf8");
  const calls = html.split("await fetch(").slice(1).map((call) => call.slice(0, call.indexOf("});")));
  assert.equal(calls.length, 2);
  assert.ok(calls.every((call) => call.includes('"X-Requested-With": "XMLHttpRequest"')));
});
