// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the screens about the criteria of automation: the share of each way of judging,
// change policies and change impact. The API is a fixture, and nothing but GET may leave the page.
//
// Run: node console_rs/tests/criteria_screens_browser.check.cjs
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs infrastructure.
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { invented, SECOND_ROUND } = require("./lite_drawers_browser.check.cjs");

const SUB = "scope-1";
const group = (i) => `${SUB}/resource-group/rg-${i}`;
const vm = (i) => `${group(i % 60)}/providers/microsoft.compute/virtualmachines/vm-${i}`;
const row = (id, hop, parent, link, type) => ({ id, hop, parent_id: parent, parent_name: parent.split("/").pop(), link_type: link, object_type: "Resource", name: id.split("/").pop(), display_name: id.split("/").pop(), resource_type: type, icon: "/azure-icons/virtual-machine.svg", subscription_id: SUB });
const GROUPS = Array.from({ length: 60 }, (_, i) => row(group(i), 1, SUB, "contains", "resource-group"));
const VMS = Array.from({ length: 600 }, (_, i) => row(vm(i), 2, group(i % 60), "contains", "compute.vm"));
const NIC = row(`${group(7)}/providers/microsoft.network/networkinterfaces/nic-far`, 3, vm(599), "attached_to", "network.interface");
const envelope = (data) => ({ measurement_state: "measured", source: "postgres-direct", data: { measurement_status: "measured", ...data } });
const impact = (rows, extra) => envelope({
  target: "sub-one", target_id: SUB, target_type: "subscription", target_icon: "/azure-icons/subscriptions.svg", target_location: "", target_subscription: SUB, risk_class: "A3",
  hop_1: 60, hop_2: 600, hop_3: 1, total_affected: 661, affected_resources: rows, affected_resources_truncated: rows.length < 661,
  // Many subscriptions must fit as well as one.
  affected_subscription_breakdown: Array.from({ length: 55 }, (_, i) => ({ subscription_id: `scope-${i + 1}`, count: 55 - i })),
  type_breakdown: [{ resource_type: "resource-group", hop: 1, count: 60 }, { resource_type: "compute.vm", hop: 2, count: 600 }, { resource_type: "network.interface", hop: 3, count: 1 }],
  candidates: Array.from({ length: 12 }, (_, i) => ({ id: i ? group(i) : SUB, name: i ? `rg-${i}` : "sub-one", resource_type: i ? "resource-group" : "subscription", icon: "/azure-icons/resource-groups.svg", degree: 60 - i })),
  ...extra,
});
const SHORT = [...GROUPS.slice(0, 45), ...VMS.slice(0, 45)];
const WHOLE = [...GROUPS, ...VMS, NIC];

const results = [];
const check = (name, ok, detail) => { results.push(ok); if (!ok) console.log(`not ok - ${name}${detail === undefined ? "" : `: ${JSON.stringify(detail).slice(0, 300)}`}`); };

async function main() {
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try { browser = await loadPlaywright().chromium.launch(); } catch (err) { console.error(`needs infrastructure: ${err.message}`); server.close(); return 2; }
  const known = invented(SECOND_ROUND.answers);
  /** Opens a screen. answer(url) gives [status, body], or nothing for the invented answer. */
  const open = async (address, answer, { width = 1440, lang = "ko" } = {}) => {
    const context = await browser.newContext({ viewport: { width, height: 1000 }, locale: "ko-KR", serviceWorkers: "block", acceptDownloads: true });
    await context.addInitScript((l) => localStorage.setItem("fdai-v1-locale", l), lang);
    const seen = { asked: [], sent: [], errors: [] };
    await context.route("**/api/**", async (route) => {
      const req = route.request();
      const url = new URL(req.url());
      if (req.method() !== "GET") { seen.sent.push(`${req.method()} ${url.pathname}`); return route.abort(); }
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
    return { page, seen, panel, text, until, drawer, fits, param: (key) => new URL(page.url()).searchParams.get(key), done: async (name) => { check(`${name}: no script error`, !seen.errors.length, seen.errors); check(`${name}: only reads`, !seen.sent.length, seen.sent); await context.close(); } };
  };
  const impactAnswer = (state = {}) => (url) => {
    if (url.pathname !== "/api/v1/governance/blast-radius") return null;
    if (url.searchParams.get("list") === "all") { if (state.fail) return [503, { error: "x" }]; return [200, impact(WHOLE)]; }
    const target = url.searchParams.get("target");
    if (target && target !== SUB) return [200, impact([row(vm(1), 1, target, "contains", "compute.vm")], { target: target.split("/").pop(), target_id: target, target_type: "resource-group", hop_1: 1, hop_2: 0, hop_3: 0, total_affected: 1, risk_class: "A1", affected_subscription_breakdown: [{ subscription_id: SUB, count: 1 }] })];
    return [200, impact(SHORT)];
  };
  const count = "#blastListCount";

  const scenarios = {
    async "impact: whole list"() {
      const s = await open("/governance/blast-radius", impactAnswer());
      check("impact: the total is the measured one", (await s.text(count)).includes("661"), await s.text(count));
      check("impact: the note says how many are shown", /90개를 먼저.*571개도 보기/s.test(await s.text("#blastListNote")), await s.text("#blastListNote"));
      check("impact: the graph draws every step it knows", (await s.page.locator(".gc-node.is-1").count()) > 0 && (await s.page.locator(".gc-node.is-2").count()) > 0);
      await s.page.fill("#blastAffSearch", "nic-far");
      check("impact: a search loads the rest before it answers", await s.until(() => document.querySelectorAll("#tbl-blast-affected tbody tr").length === 1));
      check("impact: the search result is counted", /661개 중 1개/.test(await s.text(count)), await s.text(count));
      check("impact: the search is in the address", s.param("q") === "nic-far", s.page.url());
      await s.page.click("#tbl-blast-affected tbody tr");
      const text = await s.drawer();
      check("impact: the drawer shows the path to the resource", /sub-one[\s\S]*rg-59[\s\S]*vm-599[\s\S]*nic-far/.test(text) && text.includes("붙어 있음"), text);
      const back = await s.page.url();
      await s.done("impact: whole list");
      const again = await open(back.slice(origin.length), impactAnswer());
      await again.until(() => [...document.querySelectorAll("[role=dialog]")].some((d) => d.innerText.includes("nic-far")));
      check("impact: the address opens the same drawer, although its resource was not in the short list", (await again.drawer()).includes("nic-far"));
      await again.done("impact: link");
    },
    async "impact: filters"() {
      const s = await open("/governance/blast-radius", impactAnswer());
      await s.page.click('#blastHops [data-gc-hop="1"]');
      check("impact: step 1 counts what the server counted", /661개 중 60개/.test(await s.text(count)), await s.text(count));
      check("impact: step 1 draws no other ring", (await s.page.locator(".gc-node.is-2").count()) === 0 && s.param("hop") === "1");
      await s.page.selectOption("#blastAffHopFilter", "3");
      check("impact: a later step widens the depth", await s.until(() => document.querySelector("#tbl-blast-affected tbody")?.innerText.includes("nic-far")) && s.param("hop") === null);
      await s.page.locator(`${s.panel} .fp-figure`).nth(1).click();
      await s.page.getByRole("button", { name: "이 단계만 목록에서 보기" }).click();
      check("impact: a step is shown in the list from its drawer", await s.until(() => new URL(location.href).searchParams.get("aff_hop") === "1" && document.querySelector("#blastAffHopFilter").value === "1"), s.page.url());
      await s.page.selectOption("#blastAffHopFilter", "all");
      await s.page.click("#blastHighImpactChip");
      check("impact: the ones to check first", await s.until(() => /60개$/.test(document.querySelector("#blastListCount").textContent)), await s.text(count));
      await s.page.fill("#blastAffSearch", "nothing-like-this");
      await s.page.getByRole("button", { name: "필터 초기화" }).click();
      check("impact: reset shows all again", /^661개$/.test(await s.text(count)) && (await s.page.inputValue("#blastAffSearch")) === "", await s.text(count));
      await s.page.click("#blastColPickerHost button");
      await s.page.locator("#blastColPickerHost input").nth(2).click();
      check("impact: a column can be hidden", (await s.page.locator("#tbl-blast-affected th:visible").count()) === 3);
      for (const [id, label] of [["blastExportCsvBtn", ".csv"], ["blastExportJsonlBtn", ".jsonl"]]) {
        await s.page.click(".gc-impact-pick .gc-more summary");
        const [file] = await Promise.all([s.page.waitForEvent("download", { timeout: 6000 }).catch(() => null), s.page.click(`#${id}`)]);
        const body = file ? require("node:fs").readFileSync(await file.path(), "utf8") : "";
        check(`impact: ${label} holds the whole list`, file?.suggestedFilename().endsWith(label) && body.includes("nic-far") && body.trim().split("\n").length >= 661, body.length);
      }
      await s.done("impact: filters");
    },
    async "impact: other target"() {
      const s = await open(`/governance/blast-radius?item=${encodeURIComponent(group(3))}`, impactAnswer());
      check("impact: a link of another screen names the target", (await s.text(".gc-impact-target")).includes("rg-3") && s.param("target") === group(3) && s.param("item") === null, s.page.url());
      check("impact: a low risk reads low", (await s.text(".gc-impact-target")).includes("위험 낮음"));
      await s.page.click(`[data-gc-target="${SUB}"]`);
      check("impact: choosing a connected resource analyzes it", await s.until(() => document.querySelector(".gc-impact-target")?.innerText.includes("sub-one")) && s.param("target") === SUB, [s.page.url(), await s.text(".gc-impact-target")]);
      await s.page.goBack();
      check("impact: back shows the previous target", await s.until(() => document.querySelector(".gc-impact-target")?.innerText.includes("rg-3")));
      await s.page.locator(".gc-node.is-1").first().focus();
      await s.page.keyboard.press("Enter");
      check("impact: a graph node opens with the keyboard", (await s.drawer()).includes("vm-1"));
      await s.page.getByRole("button", { name: "이 리소스를 변경 대상으로 다시 분석" }).click();
      check("impact: a resource becomes the target from its drawer", await s.until((id) => new URL(location.href).searchParams.get("target") === id, vm(1)), s.page.url());
      await s.done("impact: other target");
    },
    async "impact: unread, empty and partly unread"() {
      let down = true;
      const s = await open("/governance/blast-radius", (url) => (url.pathname.endsWith("/blast-radius") ? (down ? [503, { error: "x" }] : impactAnswer()(url)) : null));
      check("impact: an unread answer is not an empty one", /읽지 못했습니다[\s\S]*없다는 뜻이 아닙니다/.test(await s.text(`${s.panel} [data-gc-host]`)));
      down = false;
      await s.page.getByRole("button", { name: "다시 시도" }).first().click();
      check("impact: the retry reads it", await s.until(() => document.querySelector("#blastListCount")?.textContent.includes("661")));
      await s.done("impact: unread");
      const none = await open("/governance/blast-radius?target=gone", (url) => (url.pathname.endsWith("/blast-radius") ? [200, envelope({ target: "gone", hop_1: 0, hop_2: 0, hop_3: 0, affected_resources: [], candidates: [] })] : null));
      check("impact: an unknown target says so", (await none.text(`${none.panel} [data-gc-host]`)).includes("찾는 리소스가 없습니다"));
      await none.done("impact: unknown");
      const zero = await open("/governance/blast-radius", (url) => (url.pathname.endsWith("/blast-radius") ? [200, impact([], { hop_1: 0, hop_2: 0, hop_3: 0, total_affected: 0, risk_class: "A1", type_breakdown: [], affected_subscription_breakdown: [], affected_resources_truncated: false })] : null));
      check("impact: no connection is a plain zero", /연결된 리소스가 없습니다[\s\S]*영향을 받는 리소스가 없습니다/.test(await zero.text(`${zero.panel} [data-gc-host]`)));
      await zero.done("impact: zero");
      const part = await open("/governance/blast-radius?q=nic-far", impactAnswer({ fail: true }));
      check("impact: a rest that could not be read is not hidden", await part.until(() => /571개를 불러오지 못했습니다[\s\S]*다시 시도/.test(document.querySelector("#blastListNote").innerText)));
      await part.done("impact: part");
    },
    async "one menu for copying and downloading"() {
      const menus = {
        "/governance/promotion-gates": { promoExportJsonlBtn: "file", promoPrintBtn: "" },
        "/governance/change-policies": { govChgCopyMdBtn: "copy", govChgExportJsonlBtn: "file", govChgCopySummaryBtn: "copy", govChgPrintBtn: "" },
        "/governance/trust-routing": { trustCopyMdBtn: "copy", trustListCsvBtn: "file", trustMetricsCsvBtn: "file", trustExportJsonlBtn: "file" },
        "/governance/blast-radius": { blastCopyJsonBtn: "copy", blastExportCsvBtn: "file", blastExportJsonlBtn: "file" },
      };
      for (const [address, items] of Object.entries(menus)) {
        const s = await open(address, impactAnswer());
        await s.page.evaluate(() => { window.copied = []; Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text) => { window.copied.push(text); } } }); });
        const menu = s.page.locator(`${s.panel} details.gc-more`);
        check(`${address}: there is one menu`, (await menu.count()) === 1, await menu.count());
        const loose = await s.page.locator(`${s.panel} [data-action-surface=copy]:visible, ${s.panel} [data-action-surface=download]:visible`).count();
        check(`${address}: no copy or download button outside it`, loose === 0, loose);
        for (const [id, kind] of Object.entries(items)) {
          await menu.locator("summary").click();
          check(`${address}: ${id} is in the menu`, await menu.locator(`#${id}`).isVisible());
          if (kind === "file") {
            const [file] = await Promise.all([s.page.waitForEvent("download", { timeout: 6000 }).catch(() => null), s.page.click(`#${id}`)]);
            check(`${address}: ${id} gives a file`, Boolean(file));
          } else if (kind === "copy") {
            const before = await s.page.evaluate(() => window.copied.length);
            await s.page.click(`#${id}`);
            check(`${address}: ${id} copies text`, await s.until((n) => window.copied.length > n && window.copied.at(-1).length > 20, before));
          } else await s.page.keyboard.press("Escape");
          check(`${address}: the menu closes after ${id}`, await s.until((sel) => !document.querySelector(sel).open, `${s.panel} details.gc-more`));
        }
        await s.done(address);
      }
    },
    async "small window and English"() {
      for (const address of ["/governance/blast-radius", "/governance/trust-routing", "/governance/change-policies"]) {
        const s = await open(address, impactAnswer(), { width: 390, lang: "en" });
        await s.page.waitForTimeout(400);
        const left = await s.page.evaluate((sel) => { const host = document.querySelector(sel).querySelector("[data-gc-host]"); return [...host.querySelectorAll("*")].flatMap((e) => [e.getAttribute("aria-label"), e.title, e.placeholder, ...[...e.childNodes].filter((n) => n.nodeType === 3).map((n) => n.data)]).filter((t) => /[가-힣]/.test(t || "")); }, s.panel);
        check(`${address}: no Korean in English`, !left.length, left.slice(0, 5));
        check(`${address}: no sideways scroll at 390`, await s.fits());
        await s.done(address);
      }
    },
    async "shares"() {
      const s = await open("/governance/trust-routing?tier=T1", null);
      check("shares: the filter of the address is applied", (await s.page.locator("#trustChips [aria-pressed=true]").first().innerText()).includes("비슷한 지난 사례"));
      await s.page.locator("#trustChips button", { hasText: "모든 방식" }).click();
      const rows = await s.page.locator("#tbl-trust-routing tbody tr").count();
      check("shares: the list has rows again", rows > 0, rows);
      await s.page.locator("#tbl-trust-routing tbody tr").first().click();
      check("shares: a judgment opens", (await s.drawer()).length > 80);
      const link = s.page.url();
      await s.done("shares");
      const again = await open(link.slice(origin.length), null);
      check("shares: its address opens it again", (await again.drawer()).length > 80);
      await again.done("shares: link");
      const down = await open("/governance/trust-routing", (url) => (url.pathname.endsWith("/trust-routing") ? [503, {}] : null));
      check("shares: unread is not zero", (await down.text(`${down.panel} [data-gc-host]`)).includes("읽지 못했습니다") && (await down.page.locator(`${down.panel} .fp-figure`).count()) === 0);
      await down.done("shares: unread");
      const zero = await open("/governance/trust-routing", (url) => (url.pathname.endsWith("/trust-routing") ? [200, envelope({ total_events: 0, tiers: {}, routes: {}, domain_breakdown: [], recent_events: [] })] : null));
      check("shares: a period without judgments says so", (await zero.text(`${zero.panel} [data-gc-host]`)).includes("이 기간에 판단"));
      await zero.done("shares: zero");
    },
    async "policies"() {
      const s = await open("/governance/change-policies?mode=shadow", null);
      const list = () => s.text(`${s.panel} [data-gc-host]`);
      check("policies: the filter of the address is applied", (await s.page.locator(".gc-tools [aria-pressed=true]").innerText()).includes("관찰만"));
      check("policies: no internal name on the screen", !/std\.|rb\.|\bA[1-4]\b/.test(await list()), await list());
      await s.page.locator("#govStdTemplateList button").first().click();
      check("policies: a standard change opens and says who approves", /사람이 승인/.test(await s.drawer()));
      const link = s.page.url();
      await s.done("policies");
      const again = await open(link.slice(origin.length), null);
      check("policies: its address opens it again", /사람이 승인/.test(await again.drawer()));
      await again.done("policies: link");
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
