// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../templates/shared/alert-text.js"), "utf8");
const context = {
  window: { FdaiParts: { tx: (ko) => ko } },
  OPS_MONITOR_NAME_TEXT: {},
  OPS_MONITOR_CHECK_TEXT: {},
};
vm.runInNewContext(`${SRC}\n;this.read = opsReadAlert;`, context);
const read = (title, observation) => JSON.parse(JSON.stringify(context.read({
  category: "agent_verdict", title, observation,
  resource: "scope-0123456789abcdef/resource-group/rg-example/providers/microsoft.web/sites/web-example",
})));

// The sentences are the ones that Core writes in objectives.rs, response_times.rs, recovery_times.rs and recovery_points.rs.
const CASES = [
  ["The newest backup is older than the objective", "The newest backup is 30 hours old. The owner accepts the loss of 24 hours", /30시간 전.*최대 24시간/, /30 hours old.*at most 24 hours/],
  ["The newest backup is older than the objective", "There is no recovery point. The owner accepts the loss of 24 hours", /복구 지점이 없습니다/, /no recovery point/],
  ["An incident lasts longer than its objective", "An incident has lasted 5.2 hours. The owner accepts 4 hours until the recovery", /5\.2시간째.*4시간 안/, /lasted 5\.2 hours.*within 4 hours/],
  ["A service answers slower than its objective", "The service was slower than 800 ms in 92% of the measurements of the last six hours. The objective allows 5%", /최근 6시간.*92%.*800 ms/, /800 ms in 92%.*six hours/],
  ["A service has more errors than its objective allows", "The last hour used the error budget 100 times faster than the objective of 99.9% allows", /최근 1시간.*99\.9%.*100배/, /last hour.*100 times/],
  ["A service has more errors than its objective allows", "The error budget of 28 days for the objective of 99.9% is used up", /99\.9%.*다 썼습니다/, /used up/],
];

test("an alert about an objective names the service, the measurement and the next step", () => {
  for (const [title, observation, ko, en] of CASES) {
    const got = read(title, observation);
    assert.match(got.summary[0], ko);
    assert.match(got.summary[1], en);
    assert.match(got.summary[0], /web-example/);
    assert.notEqual(got.title[0], title);
    assert.match(got.next[0], /저절로 끝납니다/);
  }
});
