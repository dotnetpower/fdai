// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the window that turns on logs (/setup/logs), with a stand-in for Azure and
// for the Microsoft sign-in. Nothing leaves the computer.
//
// Run: node console_rs/tests/log_setup_browser.check.cjs. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright } = require("./detail_panel_browser.check.cjs");

const file = (name) => fs.readFileSync(path.join(__dirname, "../templates/setup", name), "utf8");
const PAGE = file("logs.html").replace("/*FDAI_SETUP_STYLE*/", () => file("logs.css")).replace("/*FDAI_SETUP_SCRIPT*/", () => ["budget.js", "defender.js", "policy.js", "access.js", "software.js", "logs.js"].map(file).join(""));
const HOME = "https://console.example.com";
const WORKSPACE = "/subscriptions/s/resourceGroups/rg/providers/microsoft.operationalinsights/workspaces/log";
const PATH = "/providers/microsoft.aadiam/diagnosticSettings";
const NAME = "fdai-entra-logs";
const plan = (more = {}) => ({
  item: "entra", setting_name: NAME, api_version: "2017-04-01", workspace_configured: true,
  groups: [
    { name: "audit", categories: ["AuditLogs"], licence: "free" },
    { name: "sign_in", categories: ["SignInLogs", "ServicePrincipalSignInLogs"], licence: "p1" },
    { name: "risk", categories: ["RiskyUsers", "UserRiskEvents"], licence: "p2" },
  ],
  workspaces: [{ id: WORKSPACE, name: "log", customer_id: "aaaaaaaa-0000-0000-0000-000000000000" }],
  targets: [{ path: PATH, name: "Microsoft Entra ID", kind: "entra" }], target_total: 1,
  sign_in: null, cli_sign_in: true, may_change: true, last: null, ...more,
});
const setting = (workspaceId, ...categories) => ({ properties: { workspaceId, logs: categories.map((category) => ({ category, enabled: true })) } });

function azure(settings = {}, refuse = 0) {
  const calls = [];
  const run = (method, url, body) => {
    calls.push(method);
    if (refuse) return { status: refuse, body: { error: { code: "AuthorizationFailed" } } };
    const name = url.slice(PATH.length + 1);
    const named = ([key, value]) => ({ name: key, ...value });
    if (method === "PUT") settings[name] = body;
    if (method === "DELETE") { delete settings[name]; return { status: 200, body: null }; }
    if (!name) return { status: 200, body: { value: Object.entries(settings).map(named) } };
    return settings[name] ? { status: 200, body: named([name, settings[name]]) } : { status: 404, body: null };
  };
  return { settings, calls, run };
}

async function openWindow(browser, { cloud, setup = plan(), query = "?item=entra&lang=en", login, recordFails, result }) {
  const context = await browser.newContext();
  const page = await context.newPage();
  const records = [];
  page.on("pageerror", (error) => { throw error; });
  await context.route("**/*", (route) => {
    const request = route.request(), url = new URL(request.url()), cors = { "access-control-allow-origin": "*", "access-control-allow-headers": "*", "access-control-allow-methods": "*" };
    if (url.host === "management.azure.com") {
      if (request.method() === "OPTIONS") return route.fulfill({ headers: cors });
      assert.equal(request.headers().authorization, "Bearer TOKEN");
      const answer = cloud.run(request.method(), url.pathname, request.postDataJSON());
      return route.fulfill({ status: answer.status, headers: cors, json: answer.body });
    }
    if (url.host === "login.microsoftonline.com") return login(route, url, cors);
    if (url.pathname === "/setup/logs") return route.fulfill({ contentType: "text/html", body: PAGE });
    if (url.pathname.endsWith("/azure")) { const { method, path: to, body } = request.postDataJSON(); return route.fulfill({ json: cloud.run(method, to, body) }); }
    if (url.pathname.endsWith("/record")) {
      if (recordFails) return route.fulfill({ status: 503, json: { error: { code: "log_setup_not_recorded" } } });
      const { phase, changed } = request.postDataJSON();
      records.push(`${phase}:${changed}`);
      return route.fulfill({ json: { persisted: true } });
    }
    if (result && url.pathname.endsWith("/result")) return route.fulfill({ json: result(request.postDataJSON()) });
    return url.pathname.startsWith("/api/") ? route.fulfill({ json: setup }) : route.fulfill({ status: 404, body: "" });
  });
  await page.goto(`${HOME}/setup/logs${query}`);
  await page.waitForSelector("[data-act]");
  const text = () => page.textContent("#ls");
  const go = async () => { await page.click('[data-act="go"]'); await page.waitForSelector(".ls-note"); };
  const check = async () => { await page.click('[data-act="check"]'); await page.waitForSelector('[data-act="go"], [data-act="close"], .ls-note'); };
  return { page, records, text, go, check };
}

const SCENARIOS = {
  async "the software of a machine is read once after an approval, page by page, and a failure keeps its reason"(browser) {
    const at = "/subscriptions/s/resourceGroups/rg/providers", vm = `${at}/Microsoft.Compute/virtualMachines/vm-1`, app = `${at}/Microsoft.Web/sites/app-1`;
    const row = (key, path, kind, more = {}) => ({ key, path, kind, os: "linux", name: path.split("/").pop(), subscription: "Shop", group: "rg", running: true, ...more });
    const script = (...lines) => ({ commandId: "RunShellScript", script: lines });
    const bodies = { vm: { linux: [script("PAGE=1", "list"), script("PAGE=1", "rest")] }, app: { linux: { command: "list-app" } } };
    const setup = plan({ item: "software", workspaces: [], groups: [], poll_ms: 1, bodies, targets: [row("a", vm, "vm"), row("b", app, "app"), row("c", vm.replace("vm-1", "vm-2"), "vm", { running: false })] });
    const ran = [], sent = [];
    const run = (method, url, body) => {
      if (method === "GET") return { status: 200, body: { properties: {} } };
      ran.push([url, body]);
      if (url === `${app}/extensions/api/command`) return { status: 404, body: null };
      const page = Number(body.script[0].slice(5));
      return { status: 200, body: { value: [{ message: `[stdout]\nFDAI ${page} 5000 ${"AB"[page - 1].repeat(4)} IADF` }] } };
    };
    const result = (body) => { sent.push(body); return { packages: 12, compared: true, issues: 3 }; };
    for (const [lang, asks, read, foreign] of [["en", /names and versions of the installed software once/, /The software list of 1 target/, /[가-힣]/], ["ko", /설치된 소프트웨어의 이름과 버전을 한 번 읽습니다/, /1개의 소프트웨어 목록을 읽었습니다/, null]]) {
      ran.length = sent.length = 0;
      const all = await openWindow(browser, { cloud: { run }, setup, result, query: `?item=software&lang=${lang}` });
      assert.match(await all.text(), asks);
      await all.page.click('[data-act="check"]');
      await all.page.waitForSelector('[data-act="review"]');
      assert.deepEqual(ran, [], "nothing runs before the approval");
      assert.equal(await all.page.locator("[data-pick]").count(), 2, "a machine that is off cannot be picked");
      for (const path of [vm, app]) await all.page.check(`[data-pick="${path}"]`);
      await all.page.click('[data-act="review"]');
      assert.deepEqual([ran, all.records], [[], []]);
      await all.go();
      await all.page.waitForFunction(() => !document.querySelector('[aria-busy="true"]'));
      assert.deepEqual(ran.map(([url, body]) => [url.split("/").slice(-2).join("/"), body.command || body.script.join(" ")]).sort(), [["api/command", "list-app"], ["vm-1/runCommand", "PAGE=1 list"], ["vm-1/runCommand", "PAGE=2 rest"]]);
      assert.deepEqual(sent.sort((a, b) => a.key.localeCompare(b.key)), [{ key: "a", listing: "AAAABBBB" }, { key: "b", failure: "not_supported" }]);
      assert.equal(all.records[0], "started:0");
      assert.match(await all.text(), read);
      if (foreign) assert.doesNotMatch(await all.text(), foreign);
    }
  },
  async "a machine that is off is read from a copy of its disks, and the copy is gone afterwards whatever happens"(browser) {
    const vm = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-1", copy = "/subscriptions/s/resourceGroups/rg-fdai-read-k";
    const script = (...lines) => ({ commandId: "RunShellScript", script: lines });
    const tags = { "fdai:purpose": "software-list" }, at = "/providers/Microsoft.Resources/deployments/x", reader = "/providers/Microsoft.Compute/virtualMachines/reader";
    const bodies = { versions: { vm: "1", web: "1" }, copy: { linux: [script("PAGE=1", "LEFT=0", "list"), script("PAGE=2", "rest")], deployment: { properties: { template: { resources: [] } } }, sizes: ["small", "other"], most: 3, tags, group_version: "1", deployment_path: at, reader_path: reader } };
    const target = (path, key) => ({ key, path, kind: "vm", os: "linux", name: path.split("/").pop(), subscription: "Shop", group: "rg", region: "here", running: false, copy: copy.replace(/k$/, key) });
    const setup = plan({ item: "software", workspaces: [], groups: [], poll_ms: 1, bodies, targets: [target(vm, "k"), target(vm.replace("vm-1", "vm-2"), "m")] });
    const world = ({ group = null, prints = "FDAI 1 8 QUJDRA== IADF", stays = false, refuse = "" } = {}) => {
      const seen = [];
      const run = (method, url, body) => {
        if (url === vm || url.endsWith("vm-2")) return { status: 200, body: { properties: { instanceView: { statuses: [{ code: "PowerState/deallocated" }] }, storageProfile: { dataDisks: [{}, {}, {}, {}, {}] } } } };
        assert.ok(url.startsWith(copy), url);
        const rest = url.slice(copy.length);
        if (method !== "GET") seen.push([method, rest.split("/").pop(), body?.properties?.parameters?.size.value || body?.script?.[1] || ""].join(" ").trim());
        if (!rest && method === "GET") return group ? { status: 200, body: { tags: group } } : { status: 404, body: null };
        if (!rest && method === "PUT") { assert.deepEqual(body, { location: "here", tags }); group = tags; return { status: 201, body: {} }; }
        if (!rest && method === "DELETE") { if (!stays) group = null; return { status: 202, body: null }; }
        if (rest === at) {
          if (refuse) return { status: 200, body: { properties: { provisioningState: "Failed", error: { details: [{ code: refuse }] } } } };
          const { size, data, vm: of } = body?.properties.parameters || {};
          if (size) assert.deepEqual([data.value, of.value], [3, vm]);
          return size?.value === "small" ? { status: 400, body: { error: { code: "SkuNotAvailable" } } } : { status: 201, body: { properties: { provisioningState: "Succeeded" } } };
        }
        assert.equal(rest, `${reader}/runCommand`);
        return { status: 200, body: { value: [{ message: prints }] } };
      };
      return { seen, run, group: () => group };
    };
    const sent = [];
    const result = (body) => { sent.push(body); return { packages: 12, compared: true, issues: 3 }; };
    const read = async (cloud, query = "&plan=k", lang = "en") => {
      sent.length = 0;
      const all = await openWindow(browser, { cloud, setup, result, query: `?item=software&lang=${lang}${query}` });
      await all.page.click('[data-act="check"]');
      await all.page.waitForSelector('[data-act="go"], .ls-note');
      return all;
    };
    const full = ["PUT rg-fdai-read-k".replace(" rg-fdai-read-k", ""), "PUT x small", "PUT x other", "POST runCommand LEFT=2", "DELETE"];
    let cloud = world(), all = await read(cloud);
    assert.deepEqual(cloud.seen, [], "nothing is made before the approval");
    assert.match(await all.text(), /It is off, so its disks are copied and read[\s\S]*rg-fdai-read-k[\s\S]*Azure is asked whether it is gone/);
    await all.go();
    assert.deepEqual([cloud.seen, cloud.group()], [full, null]);
    assert.deepEqual(sent, [{ key: "k", copied: true, listing: "QUJDRA==" }]);
    assert.deepEqual(all.records, ["started:0", "undone:1", "applied:1"]);
    assert.match(await all.text(), /Azure no longer lists them/);
    // What a run before left behind goes first.
    cloud = world({ group: tags }); all = await read(cloud, "&plan=k", "ko");
    assert.match(await all.text(), /꺼져 있어 디스크를 복사해서 읽습니다/);
    await all.go();
    assert.deepEqual(cloud.seen, ["DELETE", ...full]);
    // A copy that cannot be read or made is deleted as well, and its reason is kept.
    for (const [more, failure, says] of [[{ prints: "FDAI locked IADF" }, "disk_locked", /encrypted/], [{ refuse: "RequestDisallowedByPolicy" }, "copy_failed", /Azure policy/], [{ prints: "nothing" }, "not_readable", /did not arrive/]]) {
      cloud = world(more); all = await read(cloud);
      await all.go();
      assert.deepEqual([cloud.seen.at(-1), cloud.group(), sent], ["DELETE", null, [{ key: "k", copied: true, failure }]]);
      assert.match(await all.text(), says);
      assert.deepEqual(all.records, ["started:0", "undone:1", "failed:0"]);
    }
    // A group of somebody else is never touched, and one that stays is never called deleted.
    cloud = world({ group: { owner: "x" } }); all = await read(cloud);
    await all.go();
    assert.deepEqual([cloud.seen, all.records], [[], ["started:0", "failed:0"]]);
    assert.match(await all.text(), /FDAI did not make it/);
    cloud = world({ stays: true }); all = await read(cloud);
    await all.page.click('[data-act="go"]');
    await all.page.waitForSelector(".ls-note", { timeout: 60000 });
    assert.ok(!all.records.some((r) => r.startsWith("undone")) && sent[0].listing);
    assert.match(await all.text(), /not confirmed that the temporary resources are deleted/);
    // The notice on the screen leads here, and only the deletion is offered.
    cloud = world({ group: tags }); all = await read(cloud, "&plan=k&do=undo");
    assert.match(await all.text(), /still exists/);
    await all.go();
    assert.deepEqual([cloud.seen, all.records], [["DELETE"], ["undo_started:0", "undone:1"]]);
    // Two copies need two approvals.
    all = await openWindow(browser, { cloud: world(), setup, result, query: "?item=software&lang=en" });
    await all.page.click('[data-act="check"]');
    await all.page.waitForSelector('[data-act="review"]');
    for (const box of await all.page.locator("[data-pick]").all()) await box.check();
    await all.page.click('[data-act="review"]');
    assert.match(await all.text(), /one at a time/);
  },
  async "a missing permission is given exactly as planned, and one that is not needed is taken back"(browser) {
    const scope = "/subscriptions/s", me = "11111111-0000-0000-0000-000000000001", base = `${scope}/providers/Microsoft.Authorization/roleAssignments`;
    const part = (role) => ({ principal: me, path: `${base}/${role}`, list_path: base, list_query: `api-version=2022-04-01&$filter=${role}`, body: { properties: { roleDefinitionId: `/providers/x/${role}`, principalId: me } } });
    const row = (key, change, role, more = {}) => ({ path: key, key, change, reason: change === "grant" ? "pending" : "extra", component: "core", name: "id-core", role, role_id: role, scope, place: { ko: "구독 s", en: "Subscription s" }, effect: { ko: "비용이 보이지 않습니다.", en: "The cost is not shown." }, parts: [part(role)], command: `az role ${change} ${role}`, ...more });
    const found = new Map([[`${base}/old`, { principalId: me, roleDefinitionId: "/x/old", scope }], [`${base}/kept`, { principalId: "someone", roleDefinitionId: "/x/kept", scope }]]);
    const writes = [];
    let refuse = false;
    const run = (method, url, body) => {
      if (method !== "GET") { writes.push([method, url, body]); if (refuse) return { status: 403, body: { error: { code: "AuthorizationFailed" } } }; }
      if (method === "PUT") found.set(url, { ...body.properties, scope });
      if (method === "DELETE") { found.delete(url); return { status: 200, body: null }; }
      if (url === base) return { status: 200, body: { value: [...found.values()].filter((p) => p.principalId === me).map((properties) => ({ properties })) } };
      return found.has(url) ? { status: 200, body: { properties: found.get(url) } } : { status: 404, body: null };
    };
    const setup = plan({ item: "access", workspaces: [], groups: [], targets: [row("a1", "grant", "cost"), row("a2", "grant", "logs", { reason: "taken" }), row("r1", "revoke", "old"), row("r2", "revoke", "kept"), row("r3", "revoke", "wide", { blocked: true, reason: "narrow" })], poll_ms: 1 });
    const open = (query) => openWindow(browser, { cloud: { run }, setup, query: `?item=access&lang=en${query}` });

    const all = await open("");
    await all.page.click('[data-act="check"]');
    await all.page.waitForSelector('[data-act="review"]');
    assert.equal(await all.page.isChecked('[data-pick="a1"]'), true);
    assert.equal(await all.page.isChecked('[data-pick="a2"]'), false, "what somebody took back is a choice");
    await all.page.click('[data-act="review"]');
    assert.match(await all.text(), /Missing → Given[\s\S]*The cost is not shown/);
    assert.deepEqual(writes, []);
    refuse = true;
    await all.go();
    await all.page.waitForSelector('[data-act="back"]');
    assert.match(await all.text(), /does not have the needed role[\s\S]*az role grant cost/);
    assert.deepEqual(all.records, ["started:0", "failed:0"]);
    refuse = false;

    const single = await open("&scope=&plan=a1");
    await single.page.click('[data-act="check"]');
    await single.page.waitForSelector('[data-act="go"]');
    await single.go();
    assert.deepEqual(writes.pop(), ["PUT", `${base}/cost`, part("cost").body]);
    assert.deepEqual(single.records, ["started:0", "applied:1"]);
    assert.doesNotMatch(await single.text(), /[가-힣]/);

    const off = await open("&scope=&plan=r1&do=undo");
    assert.match(await off.text(), /Take back a permission/);
    await off.check();
    await off.go();
    assert.ok(!found.has(`${base}/old`) && found.has(`${base}/kept`));
    assert.deepEqual(off.records, ["undo_started:0", "undone:1"]);

    writes.length = 0;
    for (const [key, words] of [["r2", /not the one on the screen/], ["r3", /four narrow permissions/]]) {
      const no = await open(`&scope=&plan=${key}&do=undo`);
      await no.page.click('[data-act="check"]');
      await no.page.waitForSelector(".ls-note.bad");
      assert.match(await no.text(), words);
    }
    assert.deepEqual(writes, []);
  },
  async "a role can be given for some hours, and without that function of Azure the owners are reminded"(browser) {
    const scope = "/subscriptions/s", base = `${scope}/roleAssignments`, timed = `${scope}/requests`;
    const part = { principal: "p", path: `${base}/one`, list_path: base, list_query: "q", body: { normal: true }, timed_path: timed, timed_query: "v", timed_body: { properties: { scheduleInfo: { expiration: { type: "AfterDuration", duration: "" } } } } };
    const target = { path: "a1", key: "a1", change: "grant", reason: "asked", name: "id-core", role: "Reader", role_id: "role", scope, place: { ko: "구독 s", en: "Subscription s" }, effect: { ko: "읽지 못합니다.", en: "Not read." }, parts: [part], command: "az role" };
    const setup = plan({ item: "access", workspaces: [], groups: [], targets: [target], poll_ms: 1 });
    for (const [lang, licensed] of [["ko", true], ["en", false]]) {
      const writes = [];
      let given = false;
      const run = (method, url, body) => {
        if (method !== "PUT") return { status: 200, body: { value: given ? [{ properties: { roleDefinitionId: "/x/role" } }] : [] } };
        writes.push([url.slice(0, timed.length) === timed ? "timed" : url, body]);
        if (url.startsWith(timed) && !licensed) return { status: 400, body: { error: { code: "AadPremiumLicenseRequired" } } };
        given = true;
        return { status: 201, body: {} };
      };
      const on = await openWindow(browser, { cloud: { run }, setup, query: `?item=access&lang=${lang}&scope=&plan=a1` });
      const sent = on.page.waitForRequest((request) => request.url().endsWith("/record") && request.postDataJSON().phase === "applied");
      await on.page.click('[data-act="check"]');
      await on.page.selectOption("[data-hours]", "8");
      if (process.argv[2]) await on.page.screenshot({ path: `${process.argv[2]}/timed-${lang}.png`, fullPage: true });
      await on.go();
      const [detail] = (await sent).postDataJSON().details;
      assert.deepEqual([detail.access, detail.hours, detail.reminds], ["a1", 8, !licensed]);
      assert.equal(writes[0][0], "timed");
      assert.equal(writes[0][1].properties.scheduleInfo.expiration.duration, "PT8H");
      assert.deepEqual(writes.slice(1), licensed ? [] : [[`${base}/one`, { normal: true }]]);
      assert.match(await on.text(), licensed ? /8시간 뒤에 Azure가 이 권한을 없앱니다/ : /Owners are told to take it back/);
      if (lang === "en") assert.doesNotMatch(await on.text(), /[가-힣]/);
    }
  },
  async "a role for one change is taken back when that change has ended, or on a click"(browser) {
    const scope = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-1", base = `${scope}/roleAssignments`;
    const part = { principal: "p", path: `${base}/one`, list_path: base, list_query: "q", body: { normal: true } };
    const words = { place: { ko: "vm-1", en: "vm-1" }, effect: { ko: "변경하지 못합니다.", en: "No change." }, name: "id-executor", role: "Virtual Machine Contributor", role_id: "role", scope, command: "az role" };
    const grant = { ...words, path: "a1", key: "a1", change: "grant", reason: "asked", once_hours: 4, parts: [part] };
    const back = { ...words, path: "r1", key: "r1", change: "revoke", reason: "once", parts: [{ principal: "p", path: part.path.toUpperCase().replace("/SUBSCRIPTIONS", "/subscriptions") }] };
    const setup = plan({ item: "access", workspaces: [], groups: [], targets: [grant, back], poll_ms: 1 });
    for (const [lang, ends] of [["ko", "change"], ["en", "click"], ["en", "refused"]]) {
      const writes = [], asked = [];
      let given = false, refuse = ends === "refused";
      const run = (method, url, body) => {
        if (method === "PUT") { writes.push([method, body]); given = true; return { status: 201, body: {} }; }
        if (method === "DELETE") { writes.push([method]); if (refuse) return { status: 401, body: {} }; given = false; return { status: 200, body: {} }; }
        if (url !== base) return given ? { status: 200, body: {} } : { status: 404, body: null };
        return { status: 200, body: { value: given ? [{ properties: { roleDefinitionId: "/x/role" } }] : [] } };
      };
      const on = await openWindow(browser, { cloud: { run }, setup, query: `?item=access&lang=${lang}&scope=&plan=a1` });
      let now = "none";
      await on.page.context().route("**/logs/access/change**", (route) => {
        const query = new URL(route.request().url()).searchParams;
        asked.push([query.get("scope"), query.get("since")]);
        return route.fulfill({ json: query.has("since") ? { state: now, made: true } : { state: "none", since: 12345 } });
      });
      await on.page.click('[data-act="check"]');
      assert.equal(await on.page.inputValue("[data-hours]"), "4", "the shortest time is offered first");
      if (process.argv[2]) await on.page.screenshot({ path: `${process.argv[2]}/once-${lang}.png`, fullPage: true });
      await on.page.click('[data-act="go"]');
      await on.page.waitForSelector('[data-act="takeBack"]');
      assert.deepEqual([on.records, writes.map(([m]) => m)], [["started:0", "applied:1"], ["PUT"]]);
      for (const [state, text] of [["waiting", /승인을 기다리고|waits for its approval/], ["running", /실행하고 있습니다|is running/]]) {
        now = state;
        await on.page.waitForFunction((t) => new RegExp(t).test(document.getElementById("ls").textContent), text.source);
      }
      if (process.argv[2]) await on.page.screenshot({ path: `${process.argv[2]}/once-waits-${lang}.png`, fullPage: true });
      assert.equal(writes.length, 1, "nothing is taken back while the change runs");
      if (ends === "change") now = "ended"; else await on.page.click('[data-act="takeBack"]');
      await on.page.waitForSelector(ends === "refused" ? 'a[href*="do=undo"]' : '[data-act="close"]');
      assert.deepEqual([writes.map(([m]) => m), on.records.slice(2)], [["PUT", "DELETE"], ends === "refused" ? ["undo_started:0", "failed:0"] : ["undo_started:0", "undone:1"]]);
      assert.deepEqual(asked.slice(0, 2), [[scope, null], [scope, "12345"]], "the time comes from the server");
      assert.match(await on.text(), ends === "change" ? /변경이 끝났습니다. 권한을 회수하고/ : ends === "click" ? /taken back, as read back from Azure/ : /not taken back/);
      if (lang === "en") assert.doesNotMatch(await on.text(), /[가-힣]/);
    }
  },
  async "every missing permission shows the own role, and only what that role allows can be picked"(browser) {
    const row = (key, scope) => ({ path: key, key, change: "grant", reason: "pending", component: "core", name: "id-core", role: "Reader", role_id: key, scope, place: { ko: `구독 ${key}`, en: `Subscription ${key}` }, effect: { ko: "비용이 보이지 않습니다.", en: "The cost is not shown." },
      own_rights: `${scope}/own`, own_eligible: `${scope}/later`, own_eligible_query: "q", parts: [{ principal: "p", path: `${scope}/a/${key}`, list_path: `${scope}/a`, list_query: "l", body: {} }], command: `az role grant ${key}` });
    const given = [];
    const rights = { "/s1": [{ actions: ["*/read"], notActions: [] }, { actions: ["*"], notActions: [] }], "/s2": [{ actions: ["*"], notActions: ["Microsoft.Authorization/*/Delete", "Microsoft.Authorization/*/Write"] }], "/s3": [{ actions: ["*/read", "Microsoft.Authorization/*"], notActions: [] }] };
    const run = (method, url) => {
      const at = url.slice(0, 3);
      if (method === "PUT") { given.push(url); return { status: 201, body: {} }; }
      if (url.endsWith("/own")) return rights[at] ? { status: 200, body: { value: rights[at] } } : { status: 500, body: null };
      if (url.endsWith("/later")) return { status: 200, body: { value: [{ properties: { expandedProperties: { roleDefinition: { displayName: "Owner" } } } }] } };
      return { status: 200, body: { value: given.filter((one) => one.startsWith(url)).map((one) => ({ properties: { roleDefinitionId: `/x/${one.split("/").pop()}` } })) } };
    };
    const setup = plan({ item: "access", workspaces: [], groups: [], targets: [row("one", "/s1"), row("two", "/s2"), row("three", "/s3"), row("four", "/s4")], poll_ms: 1 });
    for (const [lang, owner, change, access] of [["ko", "내 역할: 소유자", "내 역할: 기여자 · Owner 역할을 켤 수 있음", "내 역할: 사용자 액세스 관리자"], ["en", "My role: Owner", "My role: Contributor · Owner can be switched on", "My role: User Access Administrator"]]) {
      given.length = 0;
      const all = await openWindow(browser, { cloud: { run }, setup, query: `?item=access&lang=${lang}` });
      await all.page.click('[data-act="check"]');
      await all.page.waitForSelector('[data-act="review"]');
      const text = await all.text();
      for (const words of [owner, change, access, "az role grant two"]) assert.ok(text.includes(words), `${words}: ${text}`);
      assert.ok(!text.includes("az role grant one"), "a command only for what the person cannot give");
      assert.deepEqual(await Promise.all(["one", "two", "three", "four"].map((key) => all.page.isEnabled(`[data-pick="${key}"]`))), [true, false, true, true], "an unknown role does not block");
      assert.match(await all.page.getAttribute('a[target="_blank"]', "href"), /^https:\/\/portal\.azure\.com\//);
      if (process.env.SHOTS) await all.page.screenshot({ path: `${process.env.SHOTS}/own-role-${lang}.png`, fullPage: true });
      await all.page.click('[data-act="review"]');
      await all.go();
      await all.page.waitForFunction(() => document.querySelector(".ls-note.ok"));
      assert.deepEqual(given.sort(), ["/s1/a/one", "/s3/a/three", "/s4/a/four"]);
    }
    const single = await openWindow(browser, { cloud: { run }, setup, query: "?item=access&lang=en&scope=&plan=two" });
    await single.page.click('[data-act="check"]');
    await single.page.waitForSelector(".ls-note.bad");
    assert.match(await single.text(), /Your role \(Contributor\) does not allow[\s\S]*Switch on the role Owner in PIM[\s\S]*az role grant two/);
  },
  async "turning on keeps every other setting, and undo deletes only the own one"(browser) {
    const cloud = azure({ theirs: setting("/other", "AuditLogs") });
    const on = await openWindow(browser, { cloud });
    await on.check();
    assert.deepEqual([...new Set(cloud.calls)], ["GET"]);
    await on.go();
    assert.equal(cloud.settings[NAME].properties.logs.length, 5);
    assert.deepEqual(on.records, ["started:0", "applied:1"]);
    assert.doesNotMatch(await on.text(), /[가-힣]/);
    const again = await openWindow(browser, { cloud });
    await again.check();
    assert.match(await again.text(), /Everything is on already/);
    const off = await openWindow(browser, { cloud, query: "?item=entra&do=undo&lang=en" });
    await off.check();
    await off.go();
    assert.deepEqual(Object.keys(cloud.settings), ["theirs"]);
    assert.deepEqual(off.records, ["undo_started:0", "undone:1"]);
  },
  async "a name that another FDAI uses is left alone, and logs that arrive already are not sent twice"(browser) {
    const cloud = azure({ [NAME]: setting("/other"), theirs: setting(WORKSPACE.toUpperCase(), "AuditLogs") });
    const on = await openWindow(browser, { cloud });
    await on.page.uncheck('[data-group="risk"]');
    await on.check();
    await on.go();
    assert.equal(cloud.settings[NAME].properties.workspaceId, "/other");
    assert.deepEqual(cloud.settings[`${NAME}-aaaaaaaa`].properties.logs.map((l) => l.category), ["SignInLogs", "ServicePrincipalSignInLogs"]);
  },
  async "without the role or without a record nothing changes"(browser) {
    const refused = azure({}, 403);
    const on = await openWindow(browser, { cloud: refused });
    await on.check();
    assert.match(await on.text(), /does not have the needed role/);
    const cloud = azure();
    const blind = await openWindow(browser, { cloud, recordFails: true });
    await blind.check();
    await blind.go();
    assert.ok(!cloud.calls.includes("PUT"));
  },
  async "the Microsoft sign-in stays in the window and only its own answer counts"(browser) {
    for (const mode of ["good", "refused", "forged"]) {
      const cloud = azure();
      const login = (route, url, headers) => {
        if (url.pathname.endsWith("/token")) {
          assert.match(route.request().postData(), /code_verifier=[\w-]{43}/);
          return route.fulfill({ headers, json: { access_token: "TOKEN", id_token: `x.${Buffer.from('{"preferred_username":"admin@example.com"}').toString("base64url")}.y` } });
        }
        assert.equal(url.searchParams.get("code_challenge_method"), "S256");
        const state = mode === "forged" ? "other" : url.searchParams.get("state");
        const answer = mode === "refused" ? "error=access_denied&error_description=AADSTS65001" : "code=CODE";
        return route.fulfill({ contentType: "text/html", body: `<script>location = "${url.searchParams.get("redirect_uri")}#${answer}&state=${state}"</script>` });
      };
      const on = await openWindow(browser, { cloud, login, setup: plan({ cli_sign_in: false, sign_in: { tenant_id: "t", client_id: "c" } }) });
      await on.page.uncheck('[data-group="risk"]');
      await on.page.click('[data-act="sign"]');
      if (mode !== "good") {
        await on.page.waitForSelector(".ls-note.bad");
        assert.equal(cloud.calls.length, 0);
        continue;
      }
      await on.page.waitForSelector('[data-act="go"]');
      assert.match(await on.text(), /admin@example\.com/);
      assert.doesNotMatch(on.page.url(), /CODE/);
      await on.go();
      assert.equal(cloud.settings[NAME].properties.logs.length, 3);
      assert.doesNotMatch(await on.page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }])), /TOKEN|CODE/);
    }
  },
  async "a role for one change says until when the sign-in works, and offers a new one before its end"(browser) {
    const scope = "/subscriptions/s/rg/vm-1", base = `${scope}/roles`, words = { place: { ko: "vm-1", en: "vm-1" }, effect: { ko: "변경하지 못합니다.", en: "No change." }, name: "id-executor", role: "Virtual Machine Contributor", role_id: "role", scope, command: "az role" };
    const grant = { ...words, path: "a1", key: "a1", change: "grant", reason: "asked", once_hours: 4, parts: [{ principal: "p", path: `${base}/one`, list_path: base, list_query: "q", body: {} }] };
    for (const [lasts, said, silent] of [[3600, /This sign-in works until/, /ends soon/], [240, /ends soon or has ended/, /works until/]]) {
      let given = false;
      const run = (method) => { if (method === "PUT") { given = true; return { status: 201, body: {} }; } return { status: 200, body: { value: given ? [{ properties: { roleDefinitionId: "/x/role" } }] : [] } }; };
      const login = (route, url, headers) => (url.pathname.endsWith("/token") ? route.fulfill({ headers, json: { access_token: "TOKEN", expires_in: lasts } })
        : route.fulfill({ contentType: "text/html", body: `<script>location = "${url.searchParams.get("redirect_uri")}#code=CODE&state=${url.searchParams.get("state")}"</script>` }));
      const setup = plan({ item: "access", workspaces: [], groups: [], targets: [grant], poll_ms: 1, cli_sign_in: false, sign_in: { tenant_id: "t", client_id: "c" } });
      const on = await openWindow(browser, { cloud: { run }, login, setup, query: "?item=access&lang=en&scope=&plan=a1" });
      await on.page.context().route("**/logs/access/change**", (route) => route.fulfill({ json: { state: "waiting", since: 5 } }));
      await on.page.click('[data-act="sign"]');
      await on.page.waitForSelector('[data-act="go"]');
      await on.page.click('[data-act="go"]');
      await on.page.waitForSelector('[data-act="takeBack"]');
      await on.page.waitForFunction(() => /waits for its approval/.test(document.getElementById("ls").textContent));
      assert.match(await on.text(), said);
      assert.doesNotMatch(await on.text(), silent);
      assert.equal(await on.page.locator('a[href*="do=undo"]').count(), lasts === 240 ? 1 : 0);
    }
  },
  async "many subscriptions get the activity log at once, and one that sends it to a central workspace is not picked"(browser) {
    const base = (id) => `/subscriptions/${id}/providers/Microsoft.Insights/diagnosticSettings`;
    const settings = { a: {}, b: { old: setting(WORKSPACE.toUpperCase(), "Administrative") }, c: { team: setting("/subscriptions/x/resourceGroups/y/providers/z/workspaces/central", "Administrative", "Policy") }, d: {}, e: {} };
    const writes = [];
    const run = (method, url, body) => {
      const id = url.split("/")[2], name = url.slice(base(id).length + 1);
      if (id === "e") return { status: 403, body: { error: { code: "AuthorizationFailed" } } };
      if (method !== "GET") writes.push(`${method} ${id} ${name}`);
      if (method === "PUT") settings[id][name] = body;
      if (method === "DELETE") { delete settings[id][name]; return { status: 200, body: null }; }
      if (!name) return { status: 200, body: { value: Object.entries(settings[id]).map(([key, value]) => ({ name: key, ...value })) } };
      return settings[id][name] ? { status: 200, body: { name, ...settings[id][name] } } : { status: 404, body: null };
    };
    const setup = plan({
      item: "activity", setting_name: "fdai-activity-log", groups: [{ name: "subscription", categories: ["Administrative"], licence: "free" }],
      targets: Object.keys(settings).map((id) => ({ path: base(id), name: `Subscription ${id}`, kind: "subscription" })), target_total: 5,
    });
    const open = (query = "") => openWindow(browser, { cloud: { run }, setup, query: `?item=activity&lang=en${query}` });
    const on = await open();
    await on.check();
    const shown = await on.text();
    assert.match(shown, /2 subscription\(s\) will be connected[\s\S]*Sent to: central[\s\S]*1 subscription\(s\) could not be checked[\s\S]*Monitoring Contributor[\s\S]*Expected cost: \$0/);
    assert.match(shown, /Log Analytics Reader" --scope "[^"]*\/workspaces\/central"/);
    assert.equal((shown.match(/az rest --method put/g) || []).length, 3, "one command for each picked subscription, and one for the person with the role");
    assert.equal(await on.page.locator("[data-pick]").count(), 3);
    assert.equal(await on.page.isChecked(`[data-pick="${base("c")}"]`), false);
    assert.deepEqual(writes, []);
    await on.page.check("[data-all]");
    assert.equal(await on.page.isChecked(`[data-pick="${base("c")}"]`), true);
    await on.page.uncheck(`[data-pick="${base("c")}"]`);
    await on.go();
    assert.deepEqual(writes.sort(), ["PUT a fdai-activity-log", "PUT d fdai-activity-log"]);
    assert.deepEqual(settings.a["fdai-activity-log"].properties, { workspaceId: WORKSPACE, logs: [{ category: "Administrative", enabled: true }] });
    assert.deepEqual(on.records, ["started:0", "applied:2"]);
    assert.doesNotMatch(await on.text(), /[가-힣]/);
    const off = await open("&do=undo");
    await off.check();
    await off.go();
    assert.deepEqual(Object.values(settings).map((s) => Object.keys(s).join()), ["", "old", "team", "", ""]);
    assert.deepEqual(off.records, ["undo_started:0", "undone:2"]);
  },
  async "flow logs are made only for picked networks, and undo keeps what others use"(browser) {
    const NET = "/subscriptions/s/resourceGroups/rg/providers/microsoft.network/virtualnetworks/";
    const WATCHER = "/subscriptions/s/resourceGroups/NetworkWatcherRG/providers/Microsoft.Network/networkWatchers/w";
    const STORAGE = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Storage/storageAccounts/fdaiflow";
    const target = (name, region = "koreacentral") => ({ path: NET + name, name, kind: "microsoft.network/virtualnetworks", region, log_name: `fdai-flow-${name}` });
    const setup = plan({
      item: "flow", setting_name: "fdai-flow", groups: [], poll_ms: 5, target_total: 4,
      targets: [target("app"), target("data"), target("taken"), target("far", "eastus")],
      workspaces: [{ id: WORKSPACE, name: "log", customer_id: "aaaaaaaa-0000-0000-0000-000000000000", region: "westus2", storage: { koreacentral: STORAGE } }],
    });
    const things = { [`${WATCHER}/flowLogs/theirs`]: { properties: { targetResourceId: NET.toUpperCase() + "TAKEN", enabled: true, storageId: "/other" } } };
    const writes = [];
    let slow = 2;
    const run = (method, url, body) => {
      if (method !== "GET") writes.push(`${method} ${url.split("/").pop()}`);
      if (url.endsWith("/networkWatchers")) return { status: 200, body: { value: [{ id: WATCHER, location: "Korea Central" }] } };
      if (url.endsWith("/flowLogs")) return { status: 200, body: { value: Object.entries(things).filter(([id]) => id.startsWith(WATCHER)).map(([id, v]) => ({ name: id.split("/").pop(), ...v })) } };
      if (method === "PUT") { things[url] = body; slow = 2; return { status: 201, body }; }
      if (method === "DELETE") { delete things[url]; return { status: 202, body: null }; }
      const thing = things[url];
      return thing ? { status: 200, body: { ...thing, properties: { ...thing.properties, provisioningState: slow-- > 0 ? "Updating" : "Succeeded" } } } : { status: 404, body: null };
    };
    const open = (query) => openWindow(browser, { cloud: { run }, setup, query: `?item=flow&lang=en${query}` });
    const on = await open("");
    await on.check();
    assert.equal(await on.page.locator("[data-pick]").count(), 2);
    assert.equal(await on.page.locator('[data-act="go"]').count(), 0);
    assert.match(await on.text(), /Another flow log exists[\s\S]*No Network Watcher/);
    assert.deepEqual(writes, []);
    await on.page.check(`[data-pick="${NET}app"]`);
    await on.page.check(`[data-pick="${NET}data"]`);
    await on.go();
    assert.deepEqual(writes, ["PUT fdaiflow", "PUT fdai-flow-app", "PUT fdai-flow-data"]);
    assert.deepEqual(on.records, ["started:0", "applied:2"]);
    assert.equal(things[STORAGE].properties.networkAcls.defaultAction, "Deny");
    assert.doesNotMatch(await on.text(), /[가-힣]/);
    const some = await open("&do=undo");
    await some.check();
    await some.page.uncheck(`[data-pick="${NET}data"]`);
    await some.page.check("[data-storage]");
    await some.go();
    assert.ok(things[STORAGE], "the other flow log still uses the account");
    assert.deepEqual(some.records, ["undo_started:0", "applied:1"]);
    const rest = await open("&do=undo");
    await rest.check();
    await rest.page.check("[data-storage]");
    await rest.go();
    assert.deepEqual(Object.keys(things), [`${WATCHER}/flowLogs/theirs`]);
    assert.deepEqual(rest.records, ["undo_started:0", "undone:1"]);
  },
  async "a budget is made only after a review, others stay, and undo deletes only the own one"(browser) {
    const base = (id) => `/subscriptions/${id}/providers/Microsoft.Consumption/budgets`;
    const budgets = { a: {}, b: { team: { properties: { amount: 900 } } }, c: {} }, writes = [];
    const run = (method, url, body) => {
      const id = url.split("/")[2], name = url.slice(base(id).length + 1);
      if (id === "c") return { status: 403, body: { error: { code: "RBACAccessDenied" } } };
      if (method === "POST") return { status: 200, body: { properties: { columns: [{ name: "Cost" }, { name: "Currency" }], rows: [[id === "a" ? 1234.5 : 40, "USD"]] } } };
      if (method !== "GET") writes.push(`${method} ${id} ${name}`);
      if (method === "PUT") { budgets[id][name] = { eTag: "1", ...body }; return { status: 201, body }; }
      if (method === "DELETE") { delete budgets[id][name]; return { status: 200, body: null }; }
      if (!url.endsWith("/budgets")) return budgets[id][name] ? { status: 200, body: { name, ...budgets[id][name] } } : { status: 404, body: null };
      return { status: 200, body: { value: Object.entries(budgets[id]).map(([key, value]) => ({ name: key, ...value })) } };
    };
    const NAMED = "fdai-console-budget";
    const setup = plan({ item: "budget", setting_name: NAMED, groups: [], workspaces: [], workspace_configured: false, cost_question: { type: "ActualCost" }, target_total: 3,
      targets: Object.keys(budgets).map((id) => ({ path: base(id), cost_path: `/subscriptions/${id}/providers/Microsoft.CostManagement/query`, name: `Subscription ${id}`, kind: "subscription" })) });
    const open = async (query = "") => {
      const w = await openWindow(browser, { cloud: { run }, setup, query: `?item=budget&lang=en${query}` });
      await w.page.click('[data-act="check"]');
      await w.page.waitForSelector(query ? '[data-act="go"]' : '[data-act="review"]');
      return w;
    };
    const on = await open(), amount = (id) => on.page.locator(`[data-amount="${base(id)}"]`);
    assert.equal(await amount("a").inputValue(), "1500");
    assert.match(await on.text(), /Last month 1,234\.5 USD[\s\S]*1 other budget\(s\): team[\s\S]*Not readable/);
    assert.equal(await on.page.locator("[data-pick]:checked").count(), 0);
    await on.page.click('[data-act="review"]');
    assert.match(await on.text(), /Pick a subscription/);
    await amount("a").fill("2,000");
    await on.page.click('[data-act="review"]');
    assert.match(await on.text(), /correct e-mail addresses/);
    assert.equal(await amount("a").inputValue(), "2,000");
    await on.page.fill("[data-people]", "Ops@example.com; finance@example.com");
    await on.page.click('[data-act="review"]');
    assert.match(await on.text(), /New budget fdai-console-budget[\s\S]*2,000 USD a month[\s\S]*finance@example\.com, ops@example\.com/);
    assert.deepEqual(writes, []);
    await on.go();
    assert.deepEqual(writes, [`PUT a ${NAMED}`]);
    const made = budgets.a[NAMED].properties;
    assert.equal(made.amount, 2000);
    assert.match(made.timePeriod.startDate, /^\d{4}-\d\d-01T00:00:00Z$/);
    assert.deepEqual(Object.values(made.notifications).map((n) => `${n.thresholdType} ${n.threshold}`), ["Forecasted 50", "Forecasted 80", "Forecasted 100", "Actual 100"]);
    assert.deepEqual(on.records, ["started:0", "applied:1"]);
    assert.doesNotMatch(await on.text(), /[가-힣]/);
    const again = await open();
    assert.match(await again.page.inputValue("[data-people]"), /finance@example\.com/);
    await again.page.check(`[data-pick="${base("a")}"]`);
    await again.page.click('[data-act="review"]');
    assert.match(await again.text(), /nothing to change/);
    await again.page.fill(`[data-amount="${base("a")}"]`, "3000");
    await again.page.click('[data-act="review"]');
    assert.match(await again.text(), /Now 2,000 USD[\s\S]*3,000 USD a month/);
    await again.go();
    assert.equal(budgets.a[NAMED].properties.amount, 3000);
    assert.equal(budgets.a[NAMED].properties.timePeriod.startDate, made.timePeriod.startDate);
    const off = await open("&do=undo");
    await off.go();
    assert.deepEqual(budgets, { a: {}, b: { team: { properties: { amount: 900 } } }, c: {} });
    assert.deepEqual(off.records, ["undo_started:0", "undone:1"]);
  },
  async "one Defender plan is turned on after its cost is shown, and only the own one goes off"(browser) {
    const SUB = "00000000-0000-0000-0000-00000000000a", base = `/subscriptions/${SUB}/providers/Microsoft.Security/pricings`;
    const FREE = { pricingTier: "Free", freeTrialRemainingTime: "P29DT4H" }, ON = { properties: { pricingTier: "Standard", subPlan: "PerKeyVault" } }, OFF = { properties: { pricingTier: "Free" } };
    const state = { KeyVaults: FREE, Containers: FREE }, writes = [];
    const run = (method, url, body) => {
      const name = url.slice(base.length + 1);
      if (method === "PUT") { writes.push([name, body]); state[name] = body.properties.pricingTier === "Free" ? FREE : { ...body.properties, enablementTime: new Date().toISOString(), extensions: [{ name: "Extra", isEnabled: "True" }] }; }
      return { status: 200, body: { name, properties: state[name] } };
    };
    const costs = [{ name: "KeyVaults", unit: "resource", unit_usd: 0.25, units: 3, usd: 0.75 }, { name: "Containers", unit: "vcore", unit_usd: null }];
    const open = async ({ lang = "en", plan: name = "KeyVaults", records = [], undo = "", next = "go" } = {}) => {
      const setup = plan({ item: "defender", setting_name: "defender-plan", groups: [], workspaces: [], workspace_configured: false, bodies: { on: { KeyVaults: ON, Containers: ON }, off: OFF },
        targets: [{ path: base, scope: SUB, name: "Payments", kind: "subscription", plans: costs, records }] });
      const w = await openWindow(browser, { cloud: { run }, setup, query: `?item=defender&scope=${SUB}&plan=${name}&lang=${lang}${undo}` });
      await w.page.click('[data-act="check"]');
      await w.page.waitForSelector(next === "go" ? '[data-act="go"]' : next);
      return w;
    };
    const blind = await open({ plan: "Containers", next: ".ls-note.bad" });
    assert.match(await blind.text(), /expected cost is not known yet/);
    const ko = await open({ lang: "ko" });
    assert.match(await ko.text(), /꺼짐 → 켜짐[\s\S]*월 \$0\.75[\s\S]*대상 3개[\s\S]*30일 남음/);
    const on = await open();
    assert.match(await on.text(), /Key Vault[\s\S]*Payments[\s\S]*\$0\.75 a month[\s\S]*30 left/);
    assert.deepEqual(writes, []);
    await on.go();
    assert.deepEqual(writes, [["KeyVaults", ON]]);
    assert.match(await on.text(), /The plan is on[\s\S]*Azure also turned on: Extra/);
    assert.deepEqual(on.records, ["started:0", "applied:1"]);
    assert.doesNotMatch(await on.text(), /[가-힣]/);
    const again = await open({ next: ".ls-note.ok" });
    assert.match(await again.text(), /on already/);
    const made = (ago) => [{ scope: SUB, plan: "KeyVaults", made: true, turned_on_ms: Date.now() - ago }];
    // Without a record, or when somebody turned it on again an hour later, it is not the one of FDAI.
    for (const records of [[], made(3600e3)]) {
      const theirs = await open({ undo: "&do=undo", records, next: '[data-act="close"]' });
      assert.match(await theirs.text(), /was not turned on with FDAI/);
      assert.equal(await theirs.page.locator('[data-act="go"]').count(), 0);
    }
    const off = await open({ undo: "&do=undo", records: made(1000) });
    await off.go();
    assert.deepEqual(writes[1], ["KeyVaults", OFF]);
    assert.deepEqual(off.records, ["undo_started:0", "undone:1"]);
  },
  async "policies only report, are made only after a review, and undo deletes only the own ones"(browser) {
    const SUFFIX = "/providers/Microsoft.Authorization/policyAssignments", base = (id) => `/subscriptions/${id}${SUFFIX}`;
    const body = (key) => ({ properties: { displayName: key, policyDefinitionId: `/providers/Microsoft.Authorization/policyDefinitions/${key}`, enforcementMode: "Default", parameters: { effect: { value: "Audit" } } } });
    const checks = ["storage-public", "app-ftp", "kv-purge"].map((key) => ({ key, name: `fdai-audit-${key}`, in_benchmark: key === "storage-public", body: body(key) }));
    const benchmark = { properties: { enforcementMode: "Default", policyDefinitionId: "/providers/Microsoft.Authorization/policySetDefinitions/1f3afdf9-d0c9-4c3d-847f-89da613e70a8" } };
    const store = { a: {}, b: { SecurityCenterBuiltIn: benchmark }, c: {}, d: {} }, writes = [];
    let broken = false;
    const run = (method, url, sent) => {
      const id = url.split("/")[2], name = url.slice(base(id).length + 1);
      if (id === "c") return { status: 403, body: { error: { code: "AuthorizationFailed" } } };
      if (method !== "GET") writes.push(`${method} ${id} ${name}`);
      if (method === "PUT" && broken && name.endsWith("kv-purge")) return { status: 409, body: { error: { code: "Conflict" } } };
      if (method === "PUT") { store[id][name] = sent; return { status: 201, body: sent }; }
      if (method === "DELETE") { delete store[id][name]; return { status: 200, body: null }; }
      const row = (key) => ({ name: key, id: `${base(id)}/${key}`, ...store[id][key] });
      if (name) return store[id][name] ? { status: 200, body: row(name) } : { status: 404, body: null };
      return { status: 200, body: { value: Object.keys(store[id]).map(row) } };
    };
    const setup = plan({ item: "policy", setting_name: "fdai-audit", groups: [], workspaces: [], workspace_configured: false, checks, list_query: "x=1", target_total: 4,
      targets: Object.keys(store).map((id) => ({ path: base(id), name: `Subscription ${id}`, kind: "subscription" })) });
    const open = async (query = "", lang = "en") => {
      const w = await openWindow(browser, { cloud: { run }, setup, query: `?item=policy&lang=${lang}${query}` });
      await w.page.click('[data-act="check"]');
      await w.page.waitForSelector(query ? '[data-act="go"]' : '[data-act="review"]');
      return w;
    };
    const on = await open();
    assert.match(await on.text(), /1 already covered by the Microsoft cloud security benchmark[\s\S]*Not readable/);
    await on.page.uncheck(`[data-pick="${base("d")}"]`);
    await on.page.uncheck('[data-policy="kv-purge"]');
    await on.page.click('[data-act="review"]');
    assert.match(await on.text(), /2 new assignment\(s\)[\s\S]*1 new assignment\(s\)[\s\S]*does not block a deployment/);
    assert.deepEqual(writes, []);
    await on.go();
    assert.deepEqual([...writes].sort(), ["PUT a fdai-audit-app-ftp", "PUT a fdai-audit-storage-public", "PUT b fdai-audit-app-ftp"]);
    assert.deepEqual(store.a["fdai-audit-app-ftp"], body("app-ftp"));
    assert.deepEqual(on.records, ["started:0", "applied:2"]);
    assert.doesNotMatch(await on.text(), /[가-힣]/);
    // A subscription gets all of its checks or none of them.
    broken = true;
    const half = await open();
    await half.page.uncheck(`[data-pick="${base("a")}"]`);
    await half.page.uncheck(`[data-pick="${base("b")}"]`);
    await half.page.click('[data-act="review"]');
    await half.go();
    assert.deepEqual(store.d, {});
    assert.deepEqual(half.records, ["started:0", "failed:0"]);
    const off = await open("&do=undo", "ko");
    assert.match(await off.text(), /FTP 기본 인증을 허용한 웹 앱/);
    await off.go();
    assert.deepEqual(store, { a: {}, b: { SecurityCenterBuiltIn: benchmark }, c: {}, d: {} });
    assert.deepEqual(off.records, ["undo_started:0", "undone:2"]);
  },
};

(async () => {
  const browser = await loadPlaywright().chromium.launch();
  let failures = 0;
  for (const [name, run] of Object.entries(SCENARIOS)) {
    try { await run(browser); console.log(`ok   ${name}`); } catch (error) { failures += 1; console.error(`FAIL ${name}\n${error.stack}`); }
  }
  await browser.close();
  process.exit(failures ? 1 : 0);
})();
