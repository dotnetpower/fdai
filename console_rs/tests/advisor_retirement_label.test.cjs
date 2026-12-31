// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const src = fs.readFileSync(path.join(__dirname, "..", "assets/js/fdai-advisor-inline.js"), "utf8");
const block = src.slice(src.indexOf("function retirementLabel"), src.indexOf("// </adv-display-labels>"));
const retirementLabel = new Function(`${block}; return retirementLabel;`)();

test("a retirement date in the past is shown as overdue, not as a negative countdown", () => {
  assert.deepEqual(retirementLabel(16), ["16일 남음", "16 days left"]);
  assert.deepEqual(retirementLabel(0), ["오늘", "Today"]);
  assert.deepEqual(retirementLabel(-9), ["9일 지남", "9 days ago"]);
});

test("the expected score adds the gain of an area and never passes 100", () => {
  const part = src.slice(src.indexOf("// <adv-expected-score>"), src.indexOf("// </adv-expected-score>"));
  const expectedScore = new Function(`${part}; return expectedScore;`)();
  const areas = [{ pillar: "cost", measured: true, score_pct: 40 }, { pillar: "security", measured: true, score_pct: 90 }, { pillar: "performance", measured: false, score_pct: null }];
  assert.deepEqual(expectedScore(areas, []), { now: 65, then: 65 });
  assert.deepEqual(expectedScore(areas, [{ pillar: "cost", potential_score_increase_pct: 20 }, { pillar: "security", potential_score_increase_pct: 30 }]), { now: 65, then: 80 });
  assert.equal(expectedScore([areas[2]], []), null, "an unmeasured score stays unmeasured");
});

test("the settings found for a resource and its links read in plain words", () => {
  const part = src.slice(src.indexOf("  const ADV_LINK_KO = {"), src.indexOf("  /** What was read from Azure for one resource."));
  const { advEvidenceRows, linkRows } = new Function("tx", `${part}; return { advEvidenceRows, linkRows };`)((ko) => ko);
  assert.deepEqual(advEvidenceRows({ publicNetworkAccess: "Enabled", has_env_tag: false, zones: [], ri_term: "P3Y", unknown_key: 1 }),
    [["공용 네트워크 접근", "켜짐"], ["환경 태그", "없음"], ["가용성 영역", "지정 안 됨"]], "a term that no calculation uses is not shown as a finding");
  const disk = "scope-0123456789abcdef/resource-group/rg-example/providers/microsoft.compute/disks/disk-example";
  assert.deepEqual(linkRows([
    { link_type: "attached_to", direction: "in", target: disk },
    { link_type: "change_targets_resource", direction: "in", target: "change:inv:1" }, { link_type: "change_targets_resource", direction: "in", target: "change:inv:2" },
  ]), [["여기에 붙은 리소스", "disk-example"], ["변경 기록", "2건"]]);
});

test("the search, the alert shortcut and the advice stay within reach", () => {
  assert.match(src, /enhanceRecommendationSearch\(panel\);/);
  assert.match(src, /advisor\/workbooks\/query/);
  assert.match(src, /alert-quality\?adv_alert_rule=/);
  assert.match(src, /said\(rule\.odin_verdict_ko\)/);
});
