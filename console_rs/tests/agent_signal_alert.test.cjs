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
const read = (title, observation, resource) => JSON.parse(JSON.stringify(context.read({ category: "agent_verdict", title, observation, resource })));

const APP = "scope-0123456789abcdef/resource-group/rg-example/providers/microsoft.app/containerapps/app-example";
// The sentences are the ones that Core writes in heimdall.rs, domain.rs and cost.rs.
const CASES = [
  ["signal.detection-not-ready", "The last resource check was 42 minutes ago", "", /리소스 확인이 멈춤/, /42분/, /42 minutes/],
  ["signal.detection-not-ready", "The resource check has not run yet", "", /리소스 확인이 멈춤/, /아직 확인하지 못했/, /not checked/],
  ["signal.cost-anomaly", "Azure Container Apps cost 78.06 USD, usually 1.20", "scope-0123456789abcdef", /Azure Container Apps/, /78\.06 USD.*1\.20 USD/, /78\.06 USD.*1\.20 USD/],
  ["signal.budget", "The cost of 2026-12 is 120 USD, over the budget of 100", "scope-0123456789abcdef", /예산을 넘음/, /120 USD.*100 USD/, /120 USD.*100 USD/],
  ["signal.budget", "At this rate, 2026-12 costs 130 USD, over the budget of 100", "scope-0123456789abcdef", /예상됨/, /130 USD/, /At this rate/],
  ["signal.drift", "12 configuration changes within one hour", APP, /반복된 변경/, /12번/, /12 times/],
  ["signal.anomaly.cpu_percent", "cpu_percent is 91, usually 12", APP, /CPU 사용률/, /91.*12/, /CPU usage.*91.*12/],
  ["signal.forecast.error_count", "error_count doubles in about 6 hours", APP, /계속 늘어남/, /6시간/, /6 hours/],
  ["signal.capacity", "storage_percent reaches 90% in 11 hours", APP, /곧 가득 참/, /11시간.*90%/, /90% in 11 hours/],
  ["signal.anomaly.anomaly", `anomaly on ${APP}`, APP, /평소와 다른 신호/, /app-example/, /app-example/],
];

test("a signal that the agents could not judge is told in the reader's language", () => {
  for (const [signal, observation, resource, title, ko, en] of CASES) {
    const got = read(`The agents need help: ${signal}`, observation, resource);
    assert.match(got.title[0], title);
    assert.match(got.summary[0], ko);
    assert.match(got.summary[1], en);
    assert.doesNotMatch(got.title.concat(got.summary, got.next).join(" "), /agents need help|signal\./);
    assert.doesNotMatch(got.summary[0], /\b(?:ago|usually|within|reaches|doubles)\b/);
  }
});

test("security events name the account", () => {
  const got = read("Security events by person@example.com: signal.security.defender_threat", "", APP);
  assert.match(got.title[0], /한 계정의 보안 이벤트/);
  assert.match(got.title[0], /person@example\.com/);
});
