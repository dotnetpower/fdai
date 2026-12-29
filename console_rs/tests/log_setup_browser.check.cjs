// Real-browser check of the window that turns on logs (/setup/logs), with a stand-in for Azure and
// for the Microsoft sign-in. Nothing leaves the computer.
//
// Run: node console_rs/tests/log_setup_browser.check.cjs. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright } = require("./detail_panel_browser.check.cjs");

const file = (name) => fs.readFileSync(path.join(__dirname, "../templates/setup", name), "utf8");
const PAGE = file("logs.html").replace("/*FDAI_SETUP_STYLE*/", () => file("logs.css")).replace("/*FDAI_SETUP_SCRIPT*/", () => file("logs.js"));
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

async function openWindow(browser, { cloud, setup = plan(), query = "?item=entra&lang=en", login, recordFails }) {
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
