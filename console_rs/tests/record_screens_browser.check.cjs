// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the screens about owners and records: agent owners, tools, functions, past
// conversations, collected web pages and reports. The API is a fixture. Nothing is really saved or sent:
// every request that writes gets an invented answer.
//
// Run: node console_rs/tests/record_screens_browser.check.cjs
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs infrastructure.
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { invented, SECOND_ROUND } = require("./lite_drawers_browser.check.cjs");

const results = [];
const check = (name, ok, detail) => { results.push(ok); if (!ok) console.log(`not ok - ${name}${detail === undefined ? "" : `: ${JSON.stringify(detail).slice(0, 300)}`}`); };

async function main() {
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try { browser = await loadPlaywright().chromium.launch(); } catch (err) { console.error(`needs infrastructure: ${err.message}`); server.close(); return 2; }
  const known = invented(SECOND_ROUND.answers);
  /** Opens a screen. answer(url) gives [status, body], or nothing for the invented answer. */
  const open = async (address, answer, { width = 1440, lang = "ko", write } = {}) => {
    const context = await browser.newContext({ viewport: { width, height: 1000 }, locale: "ko-KR", serviceWorkers: "block", acceptDownloads: true });
    await context.addInitScript((l) => localStorage.setItem("fdai-v1-locale", l), lang);
    const seen = { asked: [], sent: [], errors: [] };
    await context.route("**/api/**", async (route) => {
      const req = route.request();
      const url = new URL(req.url());
      if (req.method() !== "GET") {
        seen.sent.push([req.method(), url.pathname, req.postDataJSON?.() ?? null]);
        const said = write?.(req.method(), url.pathname, req.postDataJSON?.() ?? {}, seen.sent.length);
        return said ? route.fulfill({ status: said[0], contentType: "application/json", body: JSON.stringify(said[1]) }) : route.abort();
      }
      seen.asked.push(url.pathname + url.search);
      if (/\/stream|\/pulse$/.test(url.pathname)) return route.fulfill({ contentType: "text/event-stream", body: ": ready\n\n" });
      const own = await answer?.(url);
      if (own) return route.fulfill({ status: own[0], contentType: "application/json", body: JSON.stringify(own[1]) }).catch(() => {});
      const { status, contentType, body } = await known(url.href);
      return route.fulfill({ status, contentType, body }).catch(() => {});
    });
    const page = await context.newPage();
    page.on("pageerror", (err) => seen.errors.push(err.message));
    await page.goto(`${origin}${address}${lang === "en" ? `${address.includes("?") ? "&" : "?"}lang=en` : ""}`);
    const panel = `.panel-view[data-panel-id="${address.split("?")[0].split("/").pop()}"]`;
    await page.waitForFunction((sel) => { const p = document.querySelector(sel); return p && !p.hidden && (!p.querySelector("[data-gc-host]") || p.querySelector("[data-gc-host]").childElementCount) && p.getAttribute("aria-busy") !== "true"; }, panel, { timeout: 15000 });
    const text = (sel) => page.locator(sel).first().innerText({ timeout: 4000 });
    const until = (fn, arg) => page.waitForFunction(fn, arg, { timeout: 8000 }).then(() => true, () => false);
    const drawer = () => page.locator("[role=dialog]:visible").first().innerText({ timeout: 6000 }).catch(() => "");
    const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1);
    return { page, seen, panel, text, until, drawer, fits, param: (key) => new URL(page.url()).searchParams.get(key), done: async (name) => { check(`${name}: no script error`, !seen.errors.length, seen.errors); if (!write) check(`${name}: only reads`, !seen.sent.length, seen.sent); await context.close(); } };
  };

  const OWNERS = "/api/v1/agents/handover/stewards";
  const saved = [200, { ok: true, persisted: true }];
  const scenarios = {
    async "owners: list and drawer"() {
      const s = await open("/agents/handover?filter=unassigned");
      check("owners: the old filter address still works", (await s.page.locator(`${s.panel} [aria-pressed=true]`).first().innerText()).includes("담당자 없음"));
      const rows = await s.page.locator("#hoTable tbody tr").count();
      check("owners: the list holds only agents without an owner", rows > 0 && (await s.page.locator("#hoTable tbody tr", { hasText: "담당자 없음" }).count()) === rows, rows);
      await s.page.locator("#hoTable tbody tr").first().click();
      check("owners: the drawer says that nobody is responsible", (await s.drawer()).includes("맡은 사람이 없습니다"));
      check("owners: the contact rule says that it sends nothing", /FDAI가 대신 연락하지 않습니다/.test(await s.text(s.panel)));
      const link = s.page.url();
      await s.done("owners");
      const again = await open(link.slice(origin.length));
      await again.until(() => [...document.querySelectorAll("[role=dialog]")].some((d) => d.innerText.includes("맡은 사람이 없습니다")));
      check("owners: its address opens it again", (await again.drawer()).includes("맡은 사람이 없습니다"));
      await again.done("owners: link");
    },
    async "owners: saving"() {
      const refusals = [
        [[401, { error: "authentication_required" }], /다시 로그인/], [[403, { error: "insufficient_role" }], /승인 권한/],
        [[403, { error: "db_writes_disabled" }], /보기 전용/], [[500, {}], /저장하지 못했습니다/], [[200, { ok: true, persisted: false }], /저장하지 못했습니다/],
      ];
      let answer = refusals[0][0];
      const s = await open("/agents/handover", null, { write: () => answer });
      await s.page.locator("[data-ho-edit=Huginn]").click();
      await s.page.fill("#hoEditPrimary", "a");
      await s.page.click("#hoEditApply");
      check("saving: a name that is too short never leaves the page", !s.seen.sent.length && /두 글자/.test(await s.text("#hoEditError")));
      await s.page.fill("#hoEditPrimary", "person-one");
      await s.page.fill("#hoEditBackup", "Person-One");
      await s.page.click("#hoEditApply");
      check("saving: the backup has to be somebody else", !s.seen.sent.length && /서로 달라야/.test(await s.text("#hoEditError")));
      await s.page.fill("#hoEditBackup", "person-two");
      for (const [reply, text] of refusals) {
        answer = reply;
        await s.page.click("#hoEditApply");
        check(`saving: ${reply[0]} ${reply[1].error || ""} says why`, await s.until((source) => new RegExp(source).test(document.querySelector("#hoEditError").innerText), text.source), await s.text("#hoEditError"));
        check(`saving: ${reply[0]} keeps what was typed`, (await s.page.inputValue("#hoEditPrimary")) === "person-one");
      }
      answer = saved;
      await s.page.click("#hoEditApply");
      check("saving: a saved owner is confirmed", await s.until(() => document.body.innerText.includes("Huginn 담당자를 저장했습니다")));
      const [method, path, body] = s.seen.sent.at(-1);
      check("saving: it sends the agent and both people", method === "POST" && path === OWNERS && body.agent === "Huginn" && body.primary === "person-one" && body.backup === "person-two" && Boolean(body.sla), body);
      await s.done("saving");
    },
    async "owners: many at once"() {
      const s = await open("/agents/handover", null, { write: (_m, _p, _b, n) => (n <= 2 ? saved : [500, {}]) });
      await s.page.locator(`${s.panel} button`, { hasText: "담당자가 없는 에이전트" }).first().click();
      await s.page.fill("#hoEditPrimary", "person-one");
      await s.page.click("#hoEditApply");
      check("many: a stop in the middle says how many are saved", await s.until(() => /2개는 저장했고 나머지는/.test(document.querySelector("#hoEditError")?.innerText || "")));
      check("many: it stops at the first failure and saves each agent once", s.seen.sent.length === 3 && new Set(s.seen.sent.map((x) => x[2].agent)).size === 3, s.seen.sent.length);
      await s.done("many");
    },
    async "tools and functions"() {
      const s = await open("/agents/skills?risk=A4");
      check("tools: the old risk address still filters", (await s.page.inputValue("#skillEffectSelect")) === "A4");
      await s.page.selectOption("#skillEffectSelect", "all");
      await s.page.locator(`${s.panel} tbody tr`).first().click();
      check("tools: a tool says whether a person approves it", /승인/.test(await s.drawer()));
      check("tools: no agent is guessed from the name", !/관련 에이전트/.test(await s.drawer()) && !(await s.page.locator("#skillAgentSelect").count()));
      await s.done("tools");
      const f = await open("/agents/capabilities?effect=mutating");
      check("functions: the filter of the address is applied", (await f.page.inputValue("#capEffectSelect")) !== "all", await f.page.inputValue("#capEffectSelect"));
      await f.page.locator(`${f.panel} tbody tr`).first().click();
      check("functions: a function does not claim to work right now", (await f.drawer()).includes("이 화면에서는 확인하지 않습니다"));
      await f.done("functions");
    },
    async "conversations"() {
      const s = await open("/evidence/conversation-search");
      const all = await s.page.locator("#evConvTable tbody tr").count();
      check("conversations: chats and messages are both listed", all > 4, all);
      await s.page.locator("#evConvTable tbody tr", { hasText: "담당자에게 알렸습니다" }).click();
      check("conversations: a message says where it went", (await s.drawer()).includes("Microsoft Teams"));
      await s.page.keyboard.press("Escape");
      await s.page.locator("#evConvTable tbody tr", { hasText: "콘솔에서" }).first().click().catch(() => s.page.locator("#evConvTable tbody tr", { hasText: "운영 규칙" }).first().click());
      check("conversations: a chat shows its question and answer", await s.until(() => [...document.querySelectorAll("[role=dialog]")].some((d) => d.innerText.includes("연결 수를 확인하세요"))), await s.drawer());
      await s.done("conversations");
      const down = await open("/evidence/conversation-search", (url) => (/chat\/sessions|evidence\/conversations/.test(url.pathname) ? [503, {}] : null));
      check("conversations: unread is not empty", (await down.text(`${down.panel} [data-gc-host]`)).includes("불러오지 못했습니다"));
      await down.done("conversations: unread");
    },
    async "what people did"() {
      const base = { area: "alerts", count: 1, is_chained: false, is_named: true, actor: "11111111-2222-3333-4444-555555555555", actor_name: "김운영" };
      const act = (n, more) => ({ id: `console-audit:${n}`, at_ms: 1767000000000 - n * 1000, what: { ko: `CPU 알림 ${n}`, en: `CPU alert ${n}` }, resource: "", reason: "", seq: null, ...more });
      const row = (n, more, acts) => ({ id: String(n).padStart(32, "0"), cursor: `${n}~${String(n).padStart(32, "0")}`, at_ms: 1767000000000 - n * 1000, from_ms: 1767000000000 - n * 1000, kind: "operations.alert.acknowledge", title: { ko: "알림 확인", en: "Checked an alert" }, ...base, ...more, acts: acts || [act(n)] });
      const rows = [
        row(1, { count: 3, from_ms: 1766999990000 }, [act(1), act(2), act(3)]),
        row(4, { area: "agents", kind: "governance.changes_stopped", title: { ko: "모든 자동 변경 멈춤", en: "Stopped all automatic changes" }, is_chained: true }, [act(4, { what: { ko: "", en: "" }, reason: "점검", seq: 77 })]),
        row(5, { actor: "console-v1-operator", actor_name: undefined, is_named: false }),
        row(6, {}, [act(6, { reason: null, reason_hidden: true, what: { ko: "=1+1", en: "=1+1" } })]),
      ];
      const answer = (url) => {
        if (url.pathname !== "/api/v1/evidence/person-actions") return null;
        const p = url.searchParams;
        const found = rows.filter((r) => (!p.get("area") || r.area === p.get("area")) && (!p.get("q") || r.title.ko.includes(p.get("q")) || r.title.en.includes(p.get("q"))));
        const page = p.get("each") ? found : p.get("before") ? found.slice(2) : found.slice(0, 2);
        return [200, { measurement_state: "measured", data: { rows: page, next: page.length < found.length && !p.get("before") ? page.at(-1).cursor : null, total: found.length + 2, areas: { alerts: 5, agents: 1 }, people: [{ actor: base.actor, actor_name: "김운영", is_named: true, count: 5 }, { actor: "console-v1-operator", is_named: false, count: 1 }] } }];
      };
      const s = await open("/evidence/audit", answer);
      check("people: the tab says how many there are", await s.until(() => /사람이 한 작업 6/.test(document.querySelector("#evRecordTabs").innerText)), await s.text("#evRecordTabs"));
      check("people: the audit log is what opens first", await s.page.locator("#evAuditLog").isVisible() && !(await s.page.locator("#evPeopleHost").isVisible()));
      await s.page.click('[data-records="people"]');
      check("people: the list shows", await s.until(() => document.querySelectorAll("#evPeopleTable tbody tr").length === 2) && !(await s.page.locator("#evAuditLog").isVisible()) && s.param("records") === "people");
      const table = await s.text("#evPeopleTable");
      check("people: who, what and how it is protected", ["김운영", "알림 확인", "CPU 알림 1 등 3건", "위변조 방지", "일반 기록"].every((t) => table.includes(t)), table);
      await s.page.click("#evPeopleMore");
      check("people: earlier ones follow", await s.until(() => document.querySelectorAll("#evPeopleTable tbody tr").length === 4));
      check("people: an old record without a name says so", (await s.text("#evPeopleTable")).includes("이름 기록 없음"));
      await s.page.locator("#evPeopleTable tbody tr").first().click();
      const many = await s.drawer();
      check("people: a group lists each act", ["CPU 알림 1", "CPU 알림 2", "CPU 알림 3", "김운영"].every((t) => many.includes(t)), many);
      await s.page.keyboard.press("Escape");
      await s.page.locator("#evPeopleTable tbody tr", { hasText: "자동 변경 멈춤" }).click();
      const one = await s.drawer();
      check("people: a chained act leads to its entry", one.includes("감사 기록 #77 보기") && one.includes("점검"), one);
      await s.page.keyboard.press("Escape");
      const [file] = await Promise.all([s.page.waitForEvent("download", { timeout: 8000 }), s.page.locator("#evPeopleHost details.gc-more summary").click().then(() => s.page.click("#evPeopleCsv"))]);
      const csv = require("fs").readFileSync(await file.path(), "utf8");
      check("people: the file has every act, and no cell starts a formula", csv.trim().split("\n").length === 5 && csv.includes("'=1+1"), csv);
      await s.page.locator("#evPeopleHost .fp-chip", { hasText: "에이전트" }).click();
      check("people: an area narrows the list", await s.until(() => document.querySelectorAll("#evPeopleTable tbody tr").length === 1) && s.param("area") === "agents");
      await s.page.fill("#evPeopleSearch", "없는 말");
      check("people: no match offers a way back", await s.until(() => /조건에 맞는 작업이 없습니다/.test(document.querySelector("#evPeopleHost").innerText)) && (await s.page.inputValue("#evPeopleSearch")) === "없는 말");
      await s.page.click('[data-records="log"]');
      check("people: the search goes along to the audit log", await s.page.locator("#evAuditLog").isVisible() && (await s.page.inputValue("#evAuditSearch")) === "없는 말" && !s.param("records"));
      check("people: it fits", await s.fits());
      await s.done("people");
      const en = await open("/evidence/audit?records=people", answer, { lang: "en", width: 390 });
      check("people: English and a phone", await en.until(() => /What people did/.test(document.querySelector("#evPeopleHost").innerText) && document.querySelector("#evPeopleTable")) && !/[가-힣]/.test((await en.text("#evPeopleHost")).replaceAll("김운영", "")) && await en.fits(), await en.text("#evPeopleHost"));
      await en.done("people: English");
      const down = await open("/evidence/audit?records=people", (url) => (url.pathname === "/api/v1/evidence/person-actions" ? [200, { measurement_state: "not-measured", data: null }] : null));
      check("people: unread is not empty", await down.until(() => document.querySelector("#evPeopleHost").innerText.trim() && !document.querySelector("#evPeopleTable") && !/아직 없습니다/.test(document.querySelector("#evPeopleHost").innerText) && document.querySelector("#evPeopleHost button")), await down.text("#evPeopleHost"));
      await down.done("people: unread");
    },
    async "web pages"() {
      const s = await open("/evidence/browser-evidence?finding=present");
      const rows = await s.page.locator("#evBeTable tbody tr").count();
      check("web: the old filter address shows pages with a hidden instruction", rows === 1, rows);
      await s.page.locator("#evBeTable tbody tr").first().click();
      check("web: the drawer explains the hidden instruction", /숨은 지시문/.test(await s.drawer()));
      await s.done("web");
    },
    async "web pages: no way leads to them, but the address works"() {
      const s = await open("/evidence/browser-evidence");
      check("web: the address opens the screen", await s.page.locator('.panel-view[data-panel-id="browser-evidence"]').isVisible());
      await s.done("web: address");
      const trace = await open("/evidence/trace");
await trace.page.locator("[data-toggle-explorer]:visible").first().click();
      const menu = () => trace.page.evaluate(() => document.querySelector(".explorer-link")?.closest("aside, nav, [class*=explorer]")?.parentElement?.innerText || "");
      check("web: the menu lists the other screens and not this one", await trace.until(() => [...document.querySelectorAll(".explorer-link")].some((l) => /원인 분석/.test(l.innerText)) && ![...document.querySelectorAll(".explorer-link")].some((l) => /웹 수집/.test(l.innerText))), await menu());
      check("web: no link", (await trace.page.locator('a[href*="browser-evidence"]:visible').count()) === 0);
      await trace.page.keyboard.press("Control+k");
      await trace.page.fill("#fdaiCmdInput", "웹 수집");
      await trace.page.waitForTimeout(400);
      const words = () => trace.page.evaluate(() => document.querySelector("#fdaiCmdInput").closest("[role=dialog], .cmd-dialog, #fdaiCmdBackdrop, .cmd-backdrop")?.innerText || document.querySelector("#fdaiCmdInput").parentElement.parentElement.innerText);
      check("web: the search does not find it", !/웹 수집 기록/.test(await words()), await words());
      await trace.page.fill("#fdaiCmdInput", "실행 추적");
      await trace.page.waitForTimeout(400);
      check("web: the search finds other screens", /실행 추적/.test(await words()), await words());
      await trace.page.evaluate(() => { const a = document.createElement("a"); a.href = "/evidence/browser-evidence"; a.id = "lateLink"; a.textContent = "x"; document.body.append(a); });
      await trace.page.waitForTimeout(100);
      check("web: a link drawn later is hidden too", !(await trace.page.locator("#lateLink").isVisible()));
      await trace.done("web: no way");
    },
    async "reports"() {
      const s = await open("/evidence/reports?view=report");
      await s.page.locator("#evRepList button", { hasText: "보관 정책" }).click();
      check("reports: retention policies have names", await s.until(() => /리소스 관계 기록|전체 조회 기록|시험용 조회 기록/.test(document.querySelector("#evRepTable").innerText) && !/_observation|partition_purge/.test(document.querySelector("#evRepTable").innerText)), await s.text("#evRepTable"));
      await s.page.click("#evRepExportMenuBtn");
      check("reports: every other format is in one menu", (await s.page.locator("#evRepExportMenuPop [role=menuitem]:visible").count()) === 9);
      await s.done("reports");
    },
    async "reports: scheduled mail"() {
      let refuse = true;
      const s = await open("/evidence/reports?view=mail", null, { write: (method) => (refuse ? [403, { ok: false, error: "insufficient_role" }] : [200, method === "POST" ? { ok: true, schedule: { name: "x" }, receipt: { status: "dry_run_unconfigured", attachments: [1] } } : { ok: true }]) });
      const said = (text) => s.until((t) => document.querySelector("#evRepSchedFeedback").innerText.includes(t), text);
      const row = s.page.locator("#evRepSchedTableBody tr").first();
      await row.getByRole("button", { name: "지금 발송" }).click();
      check("mail: a refused sending says who can do it", await said("승인 권한"));
      refuse = false;
      await row.getByRole("button", { name: "지금 발송" }).click();
      check("mail: a mail that was not sent is not called sent", await said("보내지 않았습니다"));
      await row.getByRole("button", { name: "일시정지" }).click();
      check("mail: pausing is confirmed", await said("일시정지했습니다"));
      const before = s.seen.sent.length;
      await row.getByRole("button", { name: "삭제" }).click();
      check("mail: one press does not delete", s.seen.sent.length === before);
      await row.getByRole("button", { name: "정말 삭제" }).click();
      check("mail: the second press deletes", await said("삭제했습니다") && s.seen.sent.at(-1)[0] === "DELETE");
      await s.page.fill("#evRepSchedRecipients", "lead@example.com");
      await s.page.click("#evRepSchedSubmitBtn");
      check("mail: a new schedule is saved", await said("등록되었습니다") && s.seen.sent.at(-1)[2].recipients[0] === "lead@example.com");
      await s.done("mail");
    },
    async "reports: a recipient outside and a creator who left"() {
      const LEFT = "00000000-0000-4000-8000-000000000014";
      const schedule = (id, by) => ({ id, name: `일정 ${id}`, enabled: true, report_id: "operations-security-live", window: "7d", scope: "all", lang: "ko", pdf_variant: "detailed", hide_names: false, attachments: ["pdf"], recipients: ["lead@example.com"], cadence: "weekly", weekday: 1, day_of_month: 1, hour: 9, minute: 0, timezone: "Asia/Seoul", created_by: by, next_run_at_utc: "2027-01-04T00:00:00Z", last_run_status: "sent" });
      let creators = [200, { ok: true, closed: { [LEFT]: "deleted" } }];
      const answer = (url) => (url.pathname.endsWith("/schedules/creators") ? creators
        : url.pathname.endsWith("/reports/schedules") ? [200, { items: [schedule("a", LEFT.toUpperCase()), schedule("b", "someone")], recent_runs: [], mail_transport: { configured: true, active_transport: "graph_mail" } }]
          : url.pathname.endsWith("/auth/self") ? [200, { authenticated: true, principal: { username: "me@example.com", roles: ["Owner"] }, session: {} }] : null);
      const s = await open("/evidence/reports?view=mail", answer, { write: () => [200, { ok: true, schedule: { name: "x" } }] });
      check("mail: a creator who left is marked", await s.until(() => document.querySelector("#evRepSchedTableBody").innerText.includes("만든 계정이 삭제됨")));
      check("mail: only that schedule is marked", (await s.page.locator("#evRepSchedTableBody tr", { hasText: "만든 계정" }).count()) === 1);
      await s.page.locator("#evRepSchedTableBody tr").first().locator("strong").click();
      check("mail: the drawer says that the mails go on", (await s.drawer()).includes("메일은 계속 나갑니다"));
      await s.page.keyboard.press("Escape");
      const hint = s.page.locator("#evRepSchedOutsideHint");
      await s.page.selectOption("#evRepSchedReportId", "operations-security-live");
      await s.page.fill("#evRepSchedRecipients", "lead@example.com, a@kr.example.com");
      await s.page.waitForTimeout(200);
      check("mail: recipients of the own domain need no hint", !(await hint.isVisible()));
      await s.page.fill("#evRepSchedRecipients", "lead@example.com, audit@partner.example");
      check("mail: another domain gives a hint", await s.until(() => { const h = document.querySelector("#evRepSchedOutsideHint"); return !h.hidden && h.innerText.includes("partner.example") && h.innerText.includes("이름 가림"); }));
      check("mail: the hint fits", await s.fits());
      await s.page.click("#evRepSchedSubmitBtn");
      check("mail: the hint does not stop the schedule", await s.until(() => document.querySelector("#evRepSchedFeedback").innerText.includes("등록되었습니다")) && s.seen.sent.at(-1)[2].hide_names === false);
      await s.page.check("#evRepSchedHideNames");
      check("mail: hidden names need no hint", await s.until(() => document.querySelector("#evRepSchedOutsideHint").hidden));
      await s.page.uncheck("#evRepSchedHideNames");
      await s.page.selectOption("#evRepSchedReportId", "security-posture-live");
      check("mail: a report that cannot hide names gives no hint", await s.until(() => document.querySelector("#evRepSchedOutsideHint").hidden));
      await s.done("mail: outside");
      creators = [500, {}];
      const none = await open("/evidence/reports?view=mail", answer);
      await none.until(() => document.querySelector("#evRepSchedTableBody").innerText.includes("일정 a"));
      await none.page.waitForTimeout(300);
      check("mail: without an answer nobody is called gone", !(await none.text("#evRepSchedTableBody")).includes("만든 계정"));
      await none.done("mail: no directory");
      creators = [200, { ok: true, closed: { [LEFT]: "disabled" } }];
      const en = await open("/evidence/reports?view=mail", answer, { lang: "en", width: 390 });
      check("mail: in English", await en.until(() => document.querySelector("#evRepSchedTableBody").innerText.includes("Creator's account disabled")));
      await en.done("mail: English");
    },
    async "the hint of the page badge says how much was checked"() {
      const block = (audit_integrity, integrity_alert = false) => (url) => (/evidence\/(reports|audit)$/.test(url.pathname) ? [200, { measurement_state: "measured", audit_integrity, integrity_alert }] : null);
      const cases = [
        ["newest", { status: "verified", checked_window: 25, current_record_count: 4000 }, "최신 25건 점검 이상 없음"],
        ["all", { status: "verified", checked_window: 12, current_record_count: 12 }, "전체 12건 점검 이상 없음"],
        ["no range", { status: "verified" }, "점검 범위 미확인"],
        ["no check", { status: "not-measured" }, "기록 점검 안 됨"],
      ];
      for (const [name, integrity, text] of cases) {
        const s = await open("/evidence/reports?view=report", block(integrity));
        check(`badge: ${name}`, await s.until((t) => document.querySelector("#evLiveBridgeBadge").getAttribute("data-ut-body")?.includes(t), text));
        await s.done(`badge: ${name}`);
      }
      const bad = await open("/evidence/reports?view=report", block({ status: "tampered", checked_window: 25 }, true));
      check("badge: a problem is a warning", await bad.until(() => document.querySelector("#evLiveBridgeBadge").innerText.includes("경고")));
      await bad.done("badge: problem");
      const en = await open("/evidence/reports?view=report", block(cases[0][1]), { lang: "en" });
      check("badge: English", await en.until(() => /newest 25 records checked, no problem/.test(document.querySelector("#evLiveBridgeBadge").getAttribute("data-ut-body"))));
      await en.done("badge: English");
    },
    async "reports: login pages"() {
      const s = await open("/evidence/reports?view=login", null, { write: () => [403, { error: "insufficient_role" }] });
      await s.page.click("#evSiteLoginScanBtn");
      check("login: a refused check says who can do it", await s.until(() => document.querySelector("#evSiteLoginStatus").innerText.includes("승인 권한")));
      await s.done("login");
    },
    async "small window and English"() {
      for (const address of ["/agents/handover", "/agents/skills", "/agents/capabilities", "/evidence/browser-evidence", "/evidence/reports", "/evidence/reports?view=mail", "/evidence/reports?view=login"]) {
        const s = await open(address, null, { width: 390, lang: "en" });
        await s.page.waitForTimeout(600);
        check(`${address}: no sideways scroll at 390`, await s.fits());
        // The invented report itself is the Korean one, so only the parts around it are read.
        const left = await s.page.evaluate((sel) => [...document.querySelector(sel).querySelectorAll("h2, h3, button, th, label, .rp-note, option")].filter((e) => e.checkVisibility() && !e.closest("#evRepList, #evRepSchedTableBody") && /[가-힣]/.test(e.innerText)).map((e) => e.innerText), s.panel);
        check(`${address}: no Korean in English`, !left.filter((t) => !/한국어|sample-/.test(t)).length, left.slice(0, 5));
        await s.done(address);
      }
    },
  };
  await Promise.all(Object.entries(scenarios).map(([name, run]) => run().catch((err) => check(name, false, err.message))));
  await browser.close();
  server.closeAllConnections();
  server.close();
  console.log(`${results.filter(Boolean).length} passed, ${results.filter((ok) => !ok).length} failed`);
  return results.every(Boolean) ? 0 : 1;
}
main().then((code) => process.exit(code));
