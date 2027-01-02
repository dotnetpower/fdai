// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the causes that FDAI looked for by itself on the root cause screen: a finished study with
// its verdicts, one that failed, one that a person starts, and the switch. All data here is invented.
//
// Run: node console_rs/tests/incident_study_browser.check.cjs [folder for pictures]
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs infrastructure.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { invented, SECOND_ROUND } = require("./lite_drawers_browser.check.cjs");

const PICTURES = process.argv[2];
const incident = (number, target) => ({
  case_id: `INC-${number}`, canonical_incident_number: `INC-${number}`, canonical_incident_id: `inc-${number}`, case_kind: "incident", correlation_id: `corr-${number}`, title: "Azure Resource Health: unplanned outage",
  opened_at: `2027-01-01T0${number}:00:00Z`, state_at: `2027-01-01T0${number}:00:00Z`, projected_state: "open", projected_severity: "high", actor: "Forseti", target_ref: `scope-1/resource-group/rg/${target}`, target_short: target,
  causal_gates: [], changes_before: [], planned_work: [], evidence_citations: [], excluded_transitions: [], matched_transitions: [], matched_hypotheses: [], linked_hil: [], blast_radius: {},
});
const CASES = { measurement_state: "measured", data: { cases: [incident(3, "vm-shop"), incident(2, "vm-batch"), incident(1, "vm-old")], transitions: [], recent_hypotheses: [], summary: { latest_change_at: "2027-01-01T00:30:00Z" } } };

async function check(browser, origin, known, [lang, theme, width]) {
  const context = await browser.newContext({ viewport: { width, height: 1000 }, deviceScaleFactor: 2, locale: "ko-KR", serviceWorkers: "block" });
  await context.addInitScript(([l, t]) => { localStorage.setItem("fdai-v1-locale", l); localStorage.setItem("fdai-v1-theme", t); }, [lang, theme]);
  const ko = lang === "ko";
  const done = {
    incident: "corr-3", status: "succeeded", reason: "", by_person: false, lang, started_ms: Date.parse("2027-01-01T03:01:00Z"), ended_ms: Date.parse("2027-01-01T03:03:00Z"),
    summary: ko ? "vm-shop은 디스크가 가득 차서 멈췄습니다." : "vm-shop stopped because its disk was full.", answer: ko ? "**vm-shop은 디스크가 가득 차서 멈췄습니다.**\n\n| 시각 | 값 |\n|---|---|\n| 12:00 | 100% |" : "**vm-shop stopped because its disk was full.**",
    causes: [{ cause: ko ? "디스크 가득 참" : "Full disk", verdict: "yes", because: ko ? "OS 디스크 사용률이 11:58에 100%였습니다." : "The OS disk reached 100% at 11:58." },
      { cause: ko ? "Azure 호스트 장애" : "Fault of the Azure host", verdict: "no", because: ko ? "같은 호스트의 다른 VM은 정상이었습니다." : "Other VMs of the host were fine." },
      { cause: ko ? "배포" : "A release", verdict: "unknown", because: ko ? "배포 기록을 읽지 못했습니다." : "The release record could not be read." }],
    procedures: ["Disk 01"], lesson: { text: ko ? "vm-shop의 로그는 log-b에 있습니다." : "The logs of vm-shop are in log-b.", target: "vm-shop" },
  };
  const { answer, ...listed } = done;
  const studies = { on: true, per_day: 10, begun_today: 2, recovery: { days: 30, helped: { count: 3, seconds: 720 }, others: { count: 9, seconds: 4500 } }, cause_kinds: [{ kind: "capacity", count: 2 }, { kind: "change", count: 1 }], items: [listed, { incident: "corr-2", status: "failed", reason: "time_limit", by_person: true, causes: [], answer: "", summary: "", ended_ms: Date.parse("2027-01-01T02:11:00Z") }] };
  const sent = [], errors = [];
  await context.route("**/api/**", async (route) => {
    const req = route.request(), url = new URL(req.url());
    const json = (body, status = 200) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
    if (url.pathname.startsWith("/api/v1/incidents/studies")) {
      if (req.method() === "GET") return json(url.searchParams.has("incident") ? { incident: done.incident, answer } : studies);
      const body = req.postDataJSON();
      sent.push([url.pathname.split("/").pop(), body]);
      if (body.incident) studies.items.push({ incident: body.incident, status: "queued", causes: [] });
      else studies.on = body.on;
      return json({}, 202);
    }
    if (url.pathname === "/api/v1/evidence/rca") return json(CASES);
    if (/\/stream|\/pulse$/.test(url.pathname)) return route.fulfill({ contentType: "text/event-stream", body: ": ready\n\n" });
    if (req.method() !== "GET") return route.abort();
    const { status, contentType, body } = await known(url.href);
    return route.fulfill({ status, contentType, body }).catch(() => {});
  });
  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(`${origin}/evidence/rca${ko ? "" : "?lang=en"}`);
  const box = page.locator("#evRcaStudy");
  await box.locator(".rca-causes li").first().waitFor({ timeout: 15000 });
  assert.deepEqual(await box.locator(".rca-causes .cs-badge, .rca-causes .fp-badge").allInnerTexts(), ko ? ["맞음", "아님", "모름"] : ["Confirmed", "Ruled out", "Not known"]);
  assert.match(await page.locator("#evRcaBadges").innerText(), ko ? /원인 유력/ : /Likely cause/);
  assert.match(await page.locator("#evRcaFlow li").first().innerText(), ko ? /디스크 가득 참/ : /Full disk/);
  assert.equal(await page.locator("#evRcaStatTime").innerText(), ko ? "59분" : "59 min");
  assert.equal(await page.locator("#evRcaStatKind").innerText(), ko ? "용량 부족" : "Capacity");
  for (const [figure, words] of [["Time", ko ? /12분 \(3건\)[\s\S]*1시간 15분 \(9건\)/ : /12 min \(3 incidents\)[\s\S]*1 h 15 min \(9 incidents\)/], ["Kind", ko ? /용량 부족\s*2건[\s\S]*배포와 설정 변경\s*1건/ : /Capacity\s*2[\s\S]*Releases and settings\s*1/]]) {
    await page.locator(`#evRcaFigure${figure}`).click();
    await page.waitForFunction((source) => new RegExp(source).test(document.body.innerText), words.source, { timeout: 8000 });
    await page.keyboard.press("Escape");
    await page.waitForTimeout(400);
  }
  assert.match(await box.locator(".rca-sec-head").innerText(), ko ? /팀 절차 Disk 01/ : /Team procedure Disk 01/);
  assert.equal(await box.locator(".rca-lesson textarea").inputValue(), done.lesson.text);
  await box.locator("details summary").click();
  await box.locator(".chat-md strong").first().waitFor({ timeout: 8000 });
  if (PICTURES) await page.screenshot({ path: path.join(PICTURES, `study-${lang}-${theme}-${width}.png`) });
  if (!ko) assert.doesNotMatch(await page.locator('[data-panel-id="rca"]').innerText(), /[가-힣]/);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), "nothing is cut off");

  await page.locator("#evRcaCaseList").getByText("vm-batch").first().click();
  await page.waitForFunction((text) => document.getElementById("evRcaStudy").innerText.includes(text), ko ? "10분 안에" : "within 10 minutes");
  await page.locator("#evRcaCaseList").getByText("vm-old").first().click();
  await box.getByRole("button", { name: ko ? "원인 조사" : "Look for the cause" }).click();
  await page.waitForFunction((text) => document.getElementById("evRcaStudy").innerText.includes(text), ko ? "조사하고 있습니다" : "being looked for");
  await box.getByRole("switch").click();
  await page.waitForFunction(() => document.querySelector("#evRcaStudy [role=switch]").getAttribute("aria-checked") === "false");
  assert.deepEqual(sent, [["studies", { lang, incident: "corr-1" }], ["settings", { lang, on: false }]]);
  assert.deepEqual(errors, []);
  await context.close();
}

(async () => {
  const server = await startServer({ runtimeAssets: true });
  let browser;
  try { browser = await loadPlaywright().chromium.launch(); } catch (err) { console.error(`needs infrastructure: ${err.message}`); server.close(); process.exit(2); }
  const known = invented(SECOND_ROUND.answers);
  const views = [["ko", "light", 1440], ["en", "dark", 1440], ["ko", "dark", 390]];
  let failed = 0;
  for (const view of views) {
    try { await check(browser, `http://127.0.0.1:${server.address().port}`, known, view); console.log(`ok   ${view.join(" ")}`); } catch (error) { failed += 1; console.error(`FAIL ${view.join(" ")}\n${error.stack}`); }
  }
  await browser.close();
  server.close();
  process.exit(failed ? 1 : 0);
})();
