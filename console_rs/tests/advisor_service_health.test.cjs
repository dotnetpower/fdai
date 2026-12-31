// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { sharedTime } = require("./shared_time.cjs");

const src = fs.readFileSync(path.join(__dirname, "..", "assets/js/fdai-advisor-inline.js"), "utf8");
const escapeBlock = src.slice(src.indexOf("const esc ="), src.indexOf("// <adv-display-labels>"));
const timeBlock = src.slice(src.indexOf("function advLocalTime"), src.indexOf("function retirementLabel"));
const block = src.slice(src.indexOf("// <adv-service-health>"), src.indexOf("// </adv-service-health>"));
const render = new Function("window", `${escapeBlock}; ${timeBlock}; ${block}; return serviceHealthSection;`)({ fdaiTime: sharedTime() });

const event = {
  event_id: "SEC-1",
  type_label_en: "Security advisory",
  type_label_ko: "보안 권고",
  title: '<img src=x onerror="alert(1)">',
  observed_at: "2026-12-25T03:50:00Z",
  subscriptions: ["scope-a", "scope-b"],
};

test("active events show the localized type and an escaped title", () => {
  const data = {
    service_health_events: [event],
    service_health_status: { state: "measured", message: "one", message_ko: "1건", active_count: 1 },
  };
  const en = render(data, "en");
  assert.ok(en.includes("Security advisory") && !en.includes("보안 권고"));
  assert.ok(en.includes("&lt;img src=x onerror=&quot;alert(1)&quot;&gt;"));
  assert.ok(!en.includes("<img"));
  assert.ok(render(data, "ko").includes("보안 권고"));
  assert.ok(en.includes("2 subscriptions · resources not known"));
  const known = { ...data, service_health_events: [{ ...event, affected: { resource_count: 1 } }] };
  assert.ok(render(known, "ko").includes("구독 2개 · 리소스 1개"));
});

test("an unmeasured state keeps its note instead of an empty healthy list", () => {
  const data = {
    service_health_events: [],
    service_health_status: { state: "degraded", message: "Reads are incomplete.", message_ko: "조회가 완전하지 않습니다." },
  };
  const html = render(data, "en");
  assert.ok(html.includes("Partly missing") && html.includes("Reads are incomplete."));
  assert.ok(!html.includes("<table"));
});
