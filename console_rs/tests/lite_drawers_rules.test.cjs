// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The rules behind lite_drawers_browser.check.cjs, without a browser.
// Run: node --test console_rs/tests/lite_drawers_rules.test.cjs
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { moments, figures, named, wrongLanguage, writtenLines, azureNames, comparePanel, samePanels } = require("./lite_drawers.rules.cjs");
const { invent, FILE } = require("./lite_drawers.record.cjs");
const { SECOND_ROUND, invented } = require("./lite_drawers_browser.check.cjs");

const rulesOf = (item) => comparePanel(item).map((f) => f.rule);
const LONG = "이 항목에 대한 설명이 충분히 길게 적혀 있습니다.";

test("the same minute is recognised in every way the console writes it", () => {
  for (const text of ["2026-11-07 09:14:55", "2026. 11. 07. 09:14:55 KST", "11/07 09:14", "11월 7일 09:14:55", "11/07 오전 9:14"]) {
    assert.deepEqual(moments(text), ["11/07 09:14"], text);
  }
  assert.deepEqual(moments("11/07 오후 9:14"), ["11/07 21:14"]);
  assert.deepEqual(moments("버전 1.2.3, 포트 10:20"), []);
});

test("only numbers long enough to belong to one row are compared", () => {
  assert.deepEqual(figures("188,083 / 3,020 · 58회 · 17.92%"), ["188,083", "3,020", "17.92"]);
  assert.deepEqual(figures("2026-11-07 · v1.2.3 · 12"), []);
});

test("a labelled number of another row is found even when the right one is elsewhere in the panel", () => {
  const row = "모델 A\n1회\n2,635 / 196";
  const item = { row, siblings: [row, "모델 B\n58회\n188,083 / 3,020"], panel: `모델 A ${LONG} 2,635 입력/출력 188,083 / 3,020` };
  assert.deepEqual(rulesOf({ ...item, facts: [["입력/출력 토큰", "188,083 / 3,020"]] }), ["other-row-value"]);
  assert.deepEqual(rulesOf({ ...item, facts: [["입력/출력 토큰", "2,635 / 196"]] }), []);
});

test("the item's own time must be the time of the row", () => {
  const item = { row: "저장소 상태 변경\n2026. 11. 07. 09:14:55 KST", panel: `저장소 상태 변경 ${LONG} 2026. 11. 07. 09:14:55` };
  assert.deepEqual(rulesOf({ ...item, facts: [["근거 시각", "2026. 12. 29. 00:52:17 KST"]] }), ["other-time"]);
  assert.deepEqual(rulesOf({ ...item, facts: [["근거 시각", "2026. 11. 07. 09:14:55 KST"], ["처음 본 시각", "2026. 11. 01. 08:00:00 KST"]] }), []);
});

test("a panel about something else, or without content, is found", () => {
  assert.deepEqual(rulesOf({ row: "가상 머신 재시작", panel: `스토리지 암호화 설정 안내입니다. ${LONG}` }), ["other-subject"]);
  assert.deepEqual(rulesOf({ row: "가상 머신 재시작", panel: "기록 없음" }), ["empty"]);
  assert.ok(named("Azure 활동 로그 · 운영 리소스\n완전", "Azure 활동 로그 정상"));
});

test("codes an operator cannot read are found, names of files and packages are not", () => {
  const read = (readable) => rulesOf({ row: "", panel: `${LONG} ${readable}`, readable });
  for (const code of ["reported_by_the_cloud_provider", "object.drift", "azure policy 00000000 0000 0000 0000", "/subscriptions/x/resourceGroups/y", "값: undefined"]) {
    assert.deepEqual(read(code), ["raw-code"], code);
  }
  for (const fine of ["requirements.txt", "src/app_main/index.js", "필수 비용부서(cost_center) 태그", "example.com"]) assert.deepEqual(read(fine), [], fine);
});

test("names in Azure may look like codes, and other codes next to them are still found", () => {
  const names = azureNames({ items: [{ id: "/subscriptions/s/resourceGroups/AzureBackupRG_region_1/providers/Microsoft.Compute/disks/disk_one" }, { resource_group: "team_rg" }], reason: "missing_tag" });
  const read = (readable) => comparePanel({ row: "", panel: `${LONG} ${readable}`, readable, names }).filter((f) => f.rule === "raw-code").map((f) => f.detail);
  assert.deepEqual(read("azurebackuprg_region_1 disk_one team_rg, 필수 태그 cost_center 없음, Required tag cost_center is missing, the cost_center tag"), []);
  assert.deepEqual(read("team_rg missing_tag"), ["internal code: missing_tag"]);

  // Azure and policies put an ID into the names of the resources that they make.
  const made = "events00aa-00000000-0000-4000-8000-000000000001";
  const withId = (readable) => comparePanel({ row: "", panel: `${LONG} ${readable}`, readable, names: azureNames({ instances: [{ resource_name: made }] }) }).filter((f) => f.rule === "raw-code").length;
  assert.equal(withId(`리소스 ${made}`), 0);
  assert.equal(withId("정책 00000000-0000-4000-8000-000000000001"), 1, "the ID alone is still a code");
});

test("a row of one short word is named by that word, not by a part of another one", () => {
  const other = (panel) => comparePanel({ row: "rpm\n6", panel }).some((f) => f.rule === "other-subject");
  assert.equal(other(`${LONG} rpm 4.18.2`), false);
  assert.equal(other(`${LONG} librpmio 4.18.2`), true);
});

test("sentences in the other language are found, product names are not", () => {
  assert.ok(wrongLanguage("Azure no longer reports the outage that opened this incident.", "ko"));
  assert.equal(wrongLanguage("Microsoft Defender for Cloud 권장 조치", "ko"), "");
  assert.ok(wrongLanguage("Status 정상", "en"));
  const notice = writtenLines("/api/v1/advisor/overview", { service_health_events: [{ title: "Action required: move to the new version of this by May" }] });
  assert.equal(wrongLanguage("Action required: move to the new version of this by May", "ko", notice), "");
  assert.ok(wrongLanguage("The new version of this is needed for the old one", "ko", notice));
});

test("what a person wrote stays in its language, and every other Korean text on an English screen is found", () => {
  const written = writtenLines("/api/v1/governance/documents", { data: {
    documents: [{ title: "CPU 대응 절차", markdown: "# CPU 대응 절차\n\n- 노드 CPU 사용률을 대시보드에서 확인\n최근 배포 확인" }], items: [{ title: "서버가 쓴 제목" }] } });
  assert.deepEqual(written, ["CPU 대응 절차", "CPU 대응 절차", "노드 CPU 사용률을 대시보드에서 확인", "최근 배포 확인", "CPU 대응 절차 노드 CPU 사용률을 대시보드에서 확인 최근 배포 확인"]);
  const left = (text) => wrongLanguage(text, "en", written);
  for (const own of ["CPU 대응 절차", "Document: CPU 대응 절차", "노드 CPU 사용률을 대시보드에서…", "노드 CPU 사용률을 대시보드에서 확인 최근 배포 확인"]) assert.equal(left(own), "", own);
  for (const ours of ["확인", "서버가 쓴 제목", "CPU 대응 절차 · 정상", "작성자: CPU 대응 절차 문서"]) assert.equal(left(ours), ours);
  const people = writtenLines("/api/v1/agents/handover", { data: { steward_overrides: { Odin: { primary: "김예시 (Lead)", sla: "15분 이내" } } } });
  assert.equal(wrongLanguage("김예시 (Lead) is responsible.", "en", people), "");
  assert.equal(wrongLanguage("김예시 (Lead) 담당", "en", people), "김예시 (Lead) 담당");
  assert.equal(wrongLanguage("15분 이내", "en", people), "15분 이내");
  assert.deepEqual(writtenLines("/api/v1/labs/summary", { data: { title: "실험실 문장" } }), []);
});

test("a screen in English gets the invented answer that the server writes in English", async () => {
  const answer = invented(SECOND_ROUND.answers);
  const guide = async (lang) => JSON.parse((await answer(`http://127.0.0.1/api/v1/labs/agent-gateway/handoff-prompt?target=other&lang=${lang}`)).body).data.prompt_text;
  assert.doesNotMatch(await guide("en"), /[가-힣]/);
  assert.match(await guide("ko"), /[가-힣]/);
});

test("different rows of one kind may not open the same text", () => {
  const items = [{ kind: "tr", row: "원인", panel: LONG }, { kind: "tr", row: "결과", panel: LONG }, { kind: "li", row: "전파", panel: LONG }];
  assert.deepEqual(samePanels(items).map((f) => f.item.row), ["결과"]);
});

test("recorded answers lose every private word and keep their meaning", () => {
  const walk = invent(new Set(["name", "vm-prod-01", "running", "admin@contoso.com", "region", "secret", "mail", "at", "total", "shown", "ip", "id"]), Date.parse("2026-12-29T00:00:00Z"));
  const out = walk({ name: "vm-prod-01", secret: "zebra running", mail: "admin@contoso.com", at: "2026-12-28T00:00:00Z", total: 188083, shown: "188,083", ip: "10.1.2.3", id: "11111111-2222-3333-4444-555555555555" });
  const text = JSON.stringify(out);
  for (const word of ["vm-prod", "zebra", "contoso", "188", "10.1.2.3", "11111111"]) assert.ok(!text.includes(word), word);
  assert.match(text, /running/);
  assert.equal(out.at, "2026-11-03T03:00:00.000Z");
  assert.equal(Number(out.shown.replace(/,/g, "")), out.total);
});

for (const file of [FILE, SECOND_ROUND.answers]) test(`the stored answers of ${path.basename(file)} hold no real id, address or mail`, () => {
  const text = fs.readFileSync(file, "utf8");
  const others = (pattern, allowed) => [...new Set(text.match(pattern) || [])].filter((v) => !allowed.test(v));
  assert.deepEqual(others(/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/gi, /^00000000-0000-0000-0000-/), []);
  assert.deepEqual(others(/[\w.+-]+@[\w-]+\.[\w.]+/g, /@example\.com$/), []);
  assert.deepEqual(others(/\b\d{1,3}(?:\.\d{1,3}){3}\b/g, /^192\.0\.2\./), []);
});
