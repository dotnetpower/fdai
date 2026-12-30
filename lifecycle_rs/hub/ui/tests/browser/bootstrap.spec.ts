// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

// The setup wizard assets are located from this file, not from the working directory, so the
// suite runs the same from the repository root and from the UI directory. This spec sits five
// levels below the repository root in both UI trees (`<tree>/hub/ui/tests/browser`), and the
// served assets live only under `lifecycle_rs`.
const assets = fileURLToPath(
  new URL("../../../../../lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui/", import.meta.url),
);
const origin = "https://setup.test";
const account = { id: "00000000-0000-0000-0000-000000000001", name: "Test subscription", tenant_id: "test-tenant" };
const guidedProfile = {
  region: "westus3",
  monthly_cost_ceiling: 1200,
  artifact_source: "hub",
  // The Hub reports the default pair for a new session: Container Apps with PostgreSQL beside it.
  runtime_platform: "container-apps",
  database_placement: "postgres-aca",
  approval_mode: "continuous",
  trust_configured: true,
  release_hub_url: "https://hub.msfdai.com",
};
const idle = () => ({
  phase: "idle", request_id: null, action: null, message: "Local setup is ready for a request.",
  error_code: null, accounts: [account], review: null, deployment_ready: false,
  console_url: null, csrf_token: "fixture-csrf", guided_profile: guidedProfile,
});
const exactReview = () => ({
  id: "review-foundation", digest: "sha256:0123456789abcdef", title: "Apply exact Foundation plan",
  details: ["Create only the resources in the retained plan.", "<img src=x onerror=alert(1)>"],
  confirmation_required: "APPLY exact plan", expires_at: "2099-01-01T00:00:00Z",
});

// The complete first-install request for untouched fields. Empty values keep the Hub's own choice.
const defaultInstallPayload = {
  runtime_platform: "container-apps", database_placement: "postgres-aca", subscription_id: account.id,
  edition: "lite-observe-alert", default_lang: "en", region: "westus3",
  resource_tags: "env=prd, service=fdai",
  network_access_mode: "public", vnet_name: "", vnet_cidr: "",
  private_dns_mode: "auto", private_dns_resource_group: "",
  egress_mode: "", egress_next_hop_ip: "", hub_vnet_id: "", hub_peering_name: "", fdai_peering_name: "",
  observe_scope: "management-group", observe_management_group: "", observe_resource_groups: "", observe_targets: "", observe_reader_group: "", ai_model: "auto",
  console_allowed_cidrs: "", console_entra_app_id: "", console_owner_id: "",
};

// The wizard has two radiogroups (runtime platform and database hosting); scope
// runtime assertions to the runtime group so database labels cannot match.
const runtimePlatform = (page: Page) =>
  page.locator('[role="radiogroup"][data-i18n-aria-label="runtimePlatformAria"]');

const noObserveOptions = { state: "ready", truncated: false, resource_groups: [], installed_state: "none", installed: null };

async function fixture(
  page: Page,
  initial: Record<string, unknown> = idle(),
  preflightData: Record<string, unknown> = { schema_version: "fdai.bootstrap-preflight.v1", toolchain: {}, checks: [] },
) {
  let state = initial;
  let stateAfterPost: Record<string, unknown> | null = null;
  let hubNetworks: Record<string, unknown> = { state: "empty", truncated: false, hub_vnets: [] };
  const vnetSubnets: Record<string, unknown> = {};
  let observeOptions: Record<string, unknown> | null = noObserveOptions;
  let ownerLookup: Record<string, unknown> = { state: "unknown" };
  let logs: Record<string, unknown>[] = [];
  let statusFails = false;
  let actionFails = false;
  let rejection = "";
  const posts: { path: string; body: Record<string, unknown>; headers: Record<string, string>; pageUrl: string }[] = [];
  const requests: string[] = [];
  let globalNames: Record<string, unknown>[] = [];
  const availabilityAsks: Record<string, unknown>[] = [];
  let consoleAccess: Record<string, unknown> = { state: "not_ready" };
  let consoleOpens = false;
  await page.route("**/*", async route => {
    const request = route.request();
    const url = new URL(request.url());
    // Only the hidden frame may ask the new installation, and only for its health.
    if (url.origin === "https://console.example.invalid") {
      expect([url.pathname, new URL(request.frame().url()).pathname]).toEqual(["/healthz", "/setup/console-probe"]);
      return consoleOpens ? route.fulfill({ status: 200, body: "ok" }) : route.abort("namenotresolved");
    }
    requests.push(url.pathname);
    expect(url.origin).toBe(origin);
    if (url.pathname === "/setup/api/console-access") return route.fulfill({ json: consoleAccess });
    if (url.pathname === "/setup/console-probe") {
      return route.fulfill({
        body: '<!doctype html><body data-origin="https://console.example.invalid"><script src="/setup/console-probe.js"></script></body>', contentType: "text/html",
        headers: { "Content-Security-Policy": "default-src 'none'; script-src 'self'; connect-src https://console.example.invalid; frame-ancestors 'self'" },
      });
    }
    if (url.pathname === "/setup/api/naming/preview") {
      if (statusFails) return route.abort("connectionfailed");
      return route.fulfill({ json: { valid: true, invalid_count: 0, planned_resources: [], fixed_resources: [] } });
    }
    if (url.pathname === "/setup/api/releases") {
      if (statusFails) return route.abort("connectionfailed");
      return route.fulfill({ json: { releases: [] } });
    }
    if (url.pathname === "/setup/api/naming/availability") {
      if (statusFails) return route.abort("connectionfailed");
      availabilityAsks.push(request.postDataJSON());
      return route.fulfill({ json: { names: globalNames } });
    }
    if (request.method() === "POST") {
      posts.push({ path: url.pathname, body: request.postDataJSON(), headers: request.headers(), pageUrl: page.url() });
      if (actionFails) return route.abort("connectionfailed");
      if (url.pathname === "/setup/api/console-owner") return route.fulfill({ json: ownerLookup });
      if (rejection) return route.fulfill({ status: 409, json: { error: rejection } });
      if (stateAfterPost) [state, stateAfterPost] = [stateAfterPost, null];
      return route.fulfill({ json: { authenticated: true } });
    }
    if (url.pathname === "/setup/api/status") {
      if (statusFails) return route.abort("connectionfailed");
      return route.fulfill({ json: state });
    }
    if (url.pathname === "/setup/api/hub-networks") {
      if (statusFails) return route.abort("connectionfailed");
      return route.fulfill({ json: hubNetworks });
    }
    if (url.pathname === "/setup/api/vnet-subnets") {
      return route.fulfill({ json: vnetSubnets[url.searchParams.get("vnet_id")?.split("/").pop() || ""] || { state: "not_found", subnets: [] } });
    }
    if (url.pathname === "/setup/api/observe-options") {
      if (statusFails || !observeOptions) return route.abort("connectionfailed");
      return route.fulfill({ json: observeOptions });
    }
    // Read-only diagnostics the wizard reads beside status: preflight checklist, masked support log,
    // and bounded logs. A Hub without a support log answers 404, and the wizard says so.
    if (url.pathname === "/setup/api/support-log") {
      if (statusFails) return route.abort("connectionfailed");
      return route.fulfill({ status: 404, json: { error: "not_found" } });
    }
    if (url.pathname === "/setup/api/preflight") {
      if (statusFails) return route.abort("connectionfailed");
      return route.fulfill({ json: preflightData });
    }
    if (url.pathname === "/setup/api/logs") {
      if (statusFails) return route.abort("connectionfailed");
      const level = url.searchParams.get("level") ?? "all";
      return route.fulfill({ json: { entries: logs.filter(entry => level === "all" || entry.level === level) } });
    }
    const file = url.pathname === "/setup" || url.pathname === "/setup/" ? "index.html" : url.pathname.split("/").pop();
    // The product page policy allows images, so the browser also asks for the logo.
    if (file === "fdai-logo.png") return route.fulfill({ status: 204 });
    expect(["index.html", "setup.css", "setup.js", "network-diagram.js", "install-document.js", "console-probe.js"]).toContain(file);
    return route.fulfill({
      body: await readFile(resolve(assets, file!)),
      contentType: file!.endsWith(".js") ? "text/javascript" : file!.endsWith(".css") ? "text/css" : "text/html",
      headers: { "Content-Security-Policy": "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; frame-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'" },
    });
  });
  return {
    posts, requests, availabilityAsks, set: (value: Record<string, unknown>) => { state = value; },
    /** The answer to the next command. Before it arrives, a background refresh still sees the current state. */
    setAfterPost: (value: Record<string, unknown>) => { stateAfterPost = value; },
    setLogs: (value: Record<string, unknown>[]) => { logs = value; },
    setHubNetworks: (value: Record<string, unknown>) => { hubNetworks = value; },
    setVnetSubnets: (vnet: string, subnets: unknown[]) => { vnetSubnets[vnet] = { state: "ready", subnets }; },
    setObserveOptions: (value: Record<string, unknown> | null) => { observeOptions = value; },
    setGlobalNames: (value: Record<string, unknown>[]) => { globalNames = value; },
    setConsoleAccess: (value: Record<string, unknown>, opens: boolean) => { consoleAccess = value; consoleOpens = opens; },
    setOwnerLookup: (value: Record<string, unknown>) => { ownerLookup = value; },
    failStatus: (fails = true) => { statusFails = fails; }, failAction: () => { actionFails = true; },
    reject: (message: string) => { rejection = message; },
    open: async (fragment = "") => {
      await page.goto(`${origin}/setup${fragment}`);
      await expect(page.locator("#phase")).not.toHaveText("Connecting");
    },
    refresh: async () => {
      await page.locator("#refresh").click();
      await expect(page.locator("#refresh")).toBeEnabled();
    },
  };
}

test("fragment session is exchanged once, removed before exchange, and never persisted", async ({ page }) => {
  const app = await fixture(page);
  await app.open("#session=fixture-session-token");
  expect(app.posts).toHaveLength(1);
  expect(app.posts[0].body).toEqual({ token: "fixture-session-token" });
  expect(app.posts[0].headers["x-fdai-csrf"]).toBeUndefined();
  expect(app.posts[0].headers.origin).toBe(origin);
  expect(app.posts[0].pageUrl).toBe(`${origin}/setup`);
  expect(await page.evaluate(() => [location.hash, localStorage.length, sessionStorage.length])).toEqual(["", 0, 0]);
  await page.locator("#wizard-prev-btn").click();
  await page.getByRole("button", { name: "Refresh active subscription" }).click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].body).toEqual({ action: "accounts", payload: {} });
  expect(app.posts[1].headers["x-fdai-csrf"]).toBe("fixture-csrf");
  expect(app.posts[1].headers["content-type"]).toBe("application/json");
  await page.locator(".signin-options:not(#signin-blocked) summary").click();
  await page.locator("#tenant").fill("contoso.onmicrosoft.com");
  await page.locator("#login").click();
  await expect.poll(() => app.posts.length).toBe(3);
  expect(app.posts[2].body).toEqual({ action: "login", payload: { tenant_id: "contoso.onmicrosoft.com" } });
  await app.refresh();
  expect(app.posts).toHaveLength(3);
});

const lang = (page: Page, locale: string) => page.addInitScript(value => { localStorage.setItem("fdai-lifecycle-hub-locale", value); }, locale);
const shot = async (page: Page, name: string, selector: string) => {
  if (process.env.FDAI_HUB_SHOTS) await page.locator(selector).screenshot({ path: `${process.env.FDAI_HUB_SHOTS}/${name}.png` });
};
const fitsThePage = async (page: Page) =>
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);

for (const locale of ["en", "ko"]) {
  test(`missing rights are listed before the installation, with a request to copy (${locale})`, async ({ page }) => {
    await lang(page, locale);
    const app = await fixture(page, {
      ...idle(),
      telemetry: { operator_user: "operator@example.com", permissions: {
        probed: true, subscription_role: "verified", rbac_delegation: "verified", entra_directory: "handoff_required",
        policy_and_providers: "missing", can_register_providers: false, missing_providers: ["Microsoft.App"], registered_providers: 11, total_providers: 12,
      } },
    });
    await app.open();
    await expect(page.locator("#rights-guide")).toBeVisible();
    await expect(page.locator("#rights-before li")).toHaveCount(1);
    await expect(page.locator("#rights-before")).toContainText("Microsoft.App");
    await expect(page.locator("#rights-later")).toBeVisible();
    await expect(page.locator("#rights-now")).toBeVisible();
    await page.locator("#rights-request > summary").click();
    await expect(page.locator("#rights-request-text")).toContainText("az provider register --namespace Microsoft.App");
    await expect(page.locator("#rights-request-text")).toContainText(account.id);
    await expect(page.locator("#rights-request-text")).toContainText("Entra");
    await shot(page, `rights-${locale}`, "#rights-guide");
    await page.setViewportSize({ width: 390, height: 844 });
    await fitsThePage(page);
  });

  test(`a sign-in that a policy refuses opens the ways that stay inside the policy (${locale})`, async ({ page }) => {
    await lang(page, locale);
    const app = await fixture(page, { ...idle(), phase: "failed", action: "login", accounts: [], error_code: "azure_login_blocked", message: "AADSTS53003: blocked by Conditional Access" });
    await app.open();
    if (!(await page.locator("#step-panel-1").isVisible())) await page.locator("#step-1 .step-trigger").click();
    await expect(page.locator("#signin-blocked")).toHaveAttribute("open", "");
    await expect(page.locator("#signin-blocked li")).toHaveCount(3);
    await shot(page, `blocked-${locale}`, "#account-section");
    await page.locator("#signin-blocked-mi").click();
    await expect(page.locator('input[name="auth-mode"][value="uami"]')).toBeChecked();
    await page.setViewportSize({ width: 390, height: 844 });
    await fitsThePage(page);
  });

  test(`an installation without a sign-in app says what is left and takes the app ID (${locale})`, async ({ page }) => {
    await lang(page, locale);
    const app = await fixture(page, {
      ...idle(), phase: "ready", action: "install", deployment_ready: true, console_url: "https://console.example.invalid/",
      console_owner_handoff: { assigned: false, app_setup_required: true, continue_required: true, entra_app_id: null, grant_cli: "az ad app create --display-name fdai-console" },
    });
    await app.open();
    await expect(page.locator("#console-sign-in-finish")).toBeVisible();
    await shot(page, `finish-${locale}`, "#ready-section");
    await page.locator("#console-sign-in-app-id").fill("not an id");
    await page.locator("#console-sign-in-apply").click();
    await expect(page.locator("#console-sign-in-app-error")).toBeVisible();
    const before = app.posts.length;
    await page.locator("#console-sign-in-app-id").fill(account.id);
    await page.locator("#console-sign-in-apply").click();
    await expect.poll(() => app.posts.length).toBe(before + 1);
    expect(JSON.stringify(app.posts.at(-1)?.body)).toContain(account.id);
  });
}

test("the reader identities can use one Entra group", async ({ page }) => {
  const app = await fixture(page);
  await app.open();
  await page.locator("#observe-reader-group").selectOption("existing");
  await expect(page.locator("#observe-reader-group-id")).toBeVisible();
  await expect(page.locator("#observe-scope-error")).toContainText("object ID");
  await page.locator("#observe-reader-group-id").fill(account.id);
  await expect(page.locator("#observe-scope-error")).toBeHidden();
  await shot(page, "reader-group", "#observe-scope-field");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body.payload).toMatchObject({ observe_scope: "management-group", observe_reader_group: account.id });
});

const signedIn = { principal: "ops@example.com", tenant_id: "11111111-1111-1111-1111-111111111111", tenant_label: "Example", is_default: true };

test("the only account of az login connects by itself, and can be changed", async ({ page }) => {
  const app = await fixture(page, { ...idle(), accounts: [], detected_accounts: [signedIn] });
  app.setAfterPost({ ...idle(), accounts: [{ ...account, user: "ops@example.com" }], detected_accounts: [signedIn] });
  await app.open();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({ action: "login", payload: {
    workstation_account: { principal: signedIn.principal, tenant_id: signedIn.tenant_id }, check_sign_in: true,
  } });
  // The operator lands on the target step and still sees who will install.
  await expect(page.locator("#step-panel-2")).toBeVisible();
  await expect(page.locator("#perm-heading")).toHaveText("Connected with the Azure sign-in on this computer");
  await expect(page.locator("#perm-summary-text")).toContainText("ops@example.com");
  await page.locator("#perm-switch-account").click();
  await expect(page.locator("#perm-switch-account")).toBeHidden();
  await expect(page.locator("#login")).toBeFocused();
  await expect(page.locator("#login")).toHaveText("Switch account");
  await app.refresh();
  expect(app.posts).toHaveLength(1);
});

test("an expired az login asks for a new sign-in once", async ({ page }) => {
  const app = await fixture(page, { ...idle(), accounts: [], detected_accounts: [signedIn] });
  app.reject("workstation_sign_in_expired");
  await app.open();
  await expect(page.getByRole("alert")).toContainText("has expired or cannot reach Azure");
  await expect(page.locator("#step-panel-1")).toBeVisible();
  await expect(page.locator("#login")).toBeEnabled();
  await expect(page.locator("#perm-switch-account")).toBeHidden();
  await app.refresh();
  expect(app.posts).toHaveLength(1);
});

test("nothing connects by itself when the account is not clear or a session is open", async ({ page }) => {
  const other = { ...signedIn, principal: "other@example.com", is_default: false };
  const app = await fixture(page, { ...idle(), accounts: [], detected_accounts: [signedIn, other] });
  await app.open();
  await expect(page.locator("#workstation-accounts-list li")).toHaveCount(2);
  // Azure CLI uses a managed identity here, so the remembered person is not the active sign-in.
  app.set({ ...idle(), accounts: [], detected_accounts: [other] });
  await app.open();
  await expect(page.locator("#workstation-accounts-list li")).toHaveCount(1);
  app.set({ ...idle(), phase: "interrupted", request_id: "req-1", accounts: [], detected_accounts: [signedIn] });
  await app.open();
  await app.refresh();
  expect(app.posts).toHaveLength(0);
});

test("same-document launcher navigation exchanges a new fragment and strips denied tokens", async ({ page }) => {
  const app = await fixture(page);
  await app.open();
  await page.goto(`${origin}/setup#session=fixture-session-token`);
  await expect(page).toHaveURL(`${origin}/setup`);
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({ token: "fixture-session-token" });
  expect(app.posts[0].pageUrl).toBe(`${origin}/setup`);
  await expect(page.locator("#login")).toBeEnabled();
  app.reject("Invalid launch token.");
  await page.goto(`${origin}/setup#session=invalid-synthetic-launch-token`);
  await expect(page).toHaveURL(`${origin}/setup`);
  await expect(page.getByRole("alert")).toContainText("Setup authentication failed");
  await expect(page.locator("#login")).toBeDisabled();
  expect(app.posts.map(item => item.path)).toEqual(["/setup/api/session", "/setup/api/session"]);
});

test("guided installation sends the selected runtime with its edition and language and preserves it on failure", async ({ page }) => {
  const app = await fixture(page);
  await app.open();
  await page.locator("#card-runtime-aca").click();
  await expect(page.locator('#card-db-self-hosted input[name="database-mode"]')).toBeChecked();
  app.failAction();
  await page.locator("#install").click();
  await expect(page.getByRole("alert")).toContainText("outcome is unknown");
  expect(app.posts).toHaveLength(1);
  expect(app.posts[0].body).toEqual({
    action: "install",
    payload: defaultInstallPayload,
  });
  await app.refresh();
  expect(app.posts).toHaveLength(1);
  await expect(runtimePlatform(page).getByRole("radio", { name: /ACA/ })).toBeChecked();
});

test("launcher defaults are read-only and trust material is absent from the browser", async ({ page }) => {
  const app = await fixture(page);
  await app.open();
  await page.locator("#guided-summary").locator("..").locator("summary").click();
  await expect(page.locator("#guided-subscription")).toContainText(account.name);
  await expect(page.locator("#guided-region")).toHaveText("westus3");
  await expect(page.locator("#guided-cost")).toHaveText("1200 USD");
  await expect(page.getByText("Signed prebuilt images", { exact: true })).toBeVisible();
  await expect(page.locator("#card-runtime-aca")).toContainText("observation-only");
  const acaBox = await page.locator("#card-runtime-aca").boundingBox();
  const aksBox = await page.locator("#card-runtime-aks").boundingBox();
  expect(acaBox && aksBox && acaBox.x < aksBox.x).toBe(true);
  await expect(page.locator("#perm-heading")).toHaveText("Azure account connected");
  await expect(page.locator("#perm-heading")).toHaveAttribute("data-verified", "false");
  await expect(page.locator("#subscription, #cost, #public-key, #key-file, #source-root")).toHaveCount(0);
  await expect(page.locator("#region")).toBeVisible();
  await expect(page.locator("#region")).toHaveValue("westus3");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({
    action: "install",
    payload: {
      runtime_platform: "container-apps", subscription_id: account.id,
      edition: "lite-observe-alert", default_lang: "en",
      database_placement: "postgres-aca",
      region: "westus3",
    },
  });
});

test("region selector updates target summaries, auto resource group, and install payload", async ({ page }) => {
  const app = await fixture(page, {
    ...idle(),
    guided_profile: { ...guidedProfile, region: "koreacentral" },
    supported_matrix: {
      regions: ["koreacentral", "koreasouth", "japaneast", "eastus", "westus3"],
    },
  });
  await app.open();
  const regionSelect = page.locator("#region");
  await expect(regionSelect).toBeVisible();
  await expect(regionSelect).toHaveValue("koreacentral");
  await expect(page.locator("#rail-region-val")).toHaveText("koreacentral");

  await regionSelect.selectOption("japaneast");
  await expect(regionSelect).toHaveValue("japaneast");
  await expect(page.locator("#rail-region-val")).toHaveText("japaneast");
  await expect(page.locator("#guided-region")).toHaveText("japaneast");
  await expect(page.locator("#resource-group")).toHaveAttribute("placeholder", /japaneast/);

  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect((app.posts[0].body as { action: string; payload: Record<string, unknown> }).payload.region).toBe("japaneast");
});

test("runtime cards expose keyboard focus and arrow-key selection", async ({ page }) => {
  const app = await fixture(page);
  await app.open();
  const aca = runtimePlatform(page).getByRole("radio", { name: /ACA/ });
  const aks = runtimePlatform(page).getByRole("radio", { name: /AKS/ });
  await aca.focus();
  await expect(page.locator("#card-runtime-aca")).toHaveCSS("outline-style", "solid");
  await page.keyboard.press("ArrowRight");
  await expect(aks).toBeChecked();
  await expect(page.locator("#card-runtime-aks")).toHaveClass(/is-selected/);
  await expect(page.locator("#card-runtime-aks")).toHaveCSS("outline-style", "solid");
  await expect(page.locator('#card-db-managed input[name="database-mode"]')).toBeChecked();
});

test("exact plan remains inert text and binds exact digest and confirmation internally", async ({ page }) => {
  const review = exactReview();
  const app = await fixture(page, { ...idle(), phase: "review", request_id: "request-1", action: "install", review });
  await app.open();
  await expect(page.locator("#review-heading")).toBeFocused();
  await expect(page.locator("#confirmation")).toHaveCount(0);
  await expect(page.locator("#review-tech-details")).not.toHaveAttribute("open", "");
  await page.locator("#review-tech-details > summary").click();
  await expect(page.locator("#review-details")).toContainText("<img src=x onerror=alert(1)>");
  await expect(page.locator("#review-details img")).toHaveCount(0);
  await expect(page.locator("#dryrun-start")).toBeEnabled();
  const firstDetail = await page.locator("#review-details li").first().elementHandle();
  await app.refresh();
  expect(await firstDetail!.evaluate(node => node === document.querySelector("#review-details li"))).toBe(true);
  await page.locator("#dryrun-start").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({
    request_id: "request-1", review_id: review.id, digest: review.digest,
    approved: true, confirmation: review.confirmation_required,
  });
});

test("a revised plan closes the open question, and an expired plan can be made again or edited", async ({ page }) => {
  const review = exactReview();
  const liveState = { ...idle(), telemetry: { execute_live_enabled: true }, phase: "review", request_id: "request-1", review };
  const app = await fixture(page, liveState);
  await app.open();
  await expect(page.locator("#decision-form")).toBeHidden();
  await page.locator("#deploy-open").click();
  await expect(page.locator("#deploy-ask-title")).toBeFocused();
  await expect(page.locator("#approve")).toBeEnabled();
  await app.refresh();
  await expect(page.locator("#decision-form")).toBeVisible();
  app.set({ ...liveState, review: { ...review, digest: "sha256:changed" } });
  await app.refresh();
  await expect(page.locator("#decision-form")).toBeHidden();
  expect(app.posts).toHaveLength(0);

  // The plan runs out while the page is open: the question closes without a request to the server.
  app.set({ ...liveState, review: { ...review, digest: "sha256:short", expires_at: new Date(Date.now() + 4000).toISOString() } });
  await app.refresh();
  await page.locator("#deploy-open").click();
  await expect(page.locator("#expired")).toBeVisible({ timeout: 10_000 });
  await expect(page.locator("#decision-form")).toBeHidden();
  await expect(page.locator("#review-heading")).toHaveText("The installation plan has expired");
  for (const id of ["#deploy-open", "#dryrun-start"]) await expect(page.locator(id)).toBeDisabled();
  await expect(page.locator("#deploy-note")).toHaveText("You can deploy after you create the plan again.");

  app.setAfterPost({ ...liveState, review: { ...review, id: "review-again" } });
  await page.locator("#replan").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({ action: "install", payload: { replaces_review_id: review.id } });
  await expect(page.locator("#expired")).toBeHidden();
  await expect(page.locator("#review-heading")).toBeFocused();
  await expect(page.locator("#deploy-open")).toBeEnabled();

  app.set({ ...liveState, review: { ...review, expires_at: "2000-01-01T00:00:00Z" } });
  await app.refresh();
  app.setAfterPost(idle());
  await page.locator("#expired-edit").click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].body).toMatchObject({ approved: false, review_id: review.id });
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
});

test("decline has no confirmation requirement and is bound to the exact review", async ({ page }) => {
  const review = exactReview();
  const app = await fixture(page, { ...idle(), phase: "review", request_id: "request-1", review });
  await app.open();
  await page.locator("#decline").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({
    request_id: "request-1", review_id: review.id, digest: review.digest, approved: false, confirmation: "",
  });
});

for (const phase of ["blocked", "failed", "interrupted"]) {
  test(`${phase} exposes explicit inspect and resume without replaying the job`, async ({ page }) => {
    const app = await fixture(page, { ...idle(), phase, request_id: "request-1", error_code: "example_failure" });
    await app.open();
    await expect(page.locator("#recovery-section")).toBeVisible();
    await expect(page.locator("#install")).toBeDisabled();
    await expect(page.locator("#login")).toBeEnabled();
    await expect(page.locator("#accounts")).toBeDisabled();
    await expect(page.locator("#console-link")).not.toHaveAttribute("href");
    await page.locator("#recovery-section > summary").click();
    await page.locator("#inspect").click();
    await expect.poll(() => app.posts.length).toBe(1);
    await expect(page.locator("#resume")).toBeEnabled();
    await page.locator("#resume").click();
    await expect.poll(() => app.posts.length).toBe(2);
    await expect(page.locator("#reset")).toBeEnabled();
    await page.locator("#reset").click();
    await expect.poll(() => app.posts.length).toBe(3);
    expect(app.posts.map(item => item.body)).toEqual([
      { action: "inspect", payload: {} }, { action: "resume", payload: {} }, { action: "reset", payload: {} },
    ]);
  });
}

test("Console requires both verified readiness and an absolute safe HTTPS URL", async ({ page }) => {
  const app = await fixture(page, { ...idle(), phase: "working", console_url: "https://console.example.invalid/" });
  await app.open();
  await expect(page.locator("#console-link")).not.toHaveAttribute("href");
  app.set({ ...idle(), phase: "ready", deployment_ready: false, console_url: "https://console.example.invalid/" });
  await app.refresh();
  await expect(page.locator("#phase")).toHaveText("Readiness not verified");
  await expect(page.locator("#console-link")).not.toHaveAttribute("href");
  for (const url of ["javascript:alert(1)", "http://console.example.invalid/", "//console.example.invalid/", "https://user:password@console.example.invalid/"]) {
    app.set({ ...idle(), phase: "ready", deployment_ready: true, console_url: url });
    await app.refresh();
    await expect(page.locator("#console-link")).not.toHaveAttribute("href");
    await expect(page.locator("#console-unavailable")).toBeVisible();
  }
  app.set({ ...idle(), phase: "ready", deployment_ready: true, console_url: "https://console.example.invalid/" });
  await app.refresh();
  await expect(page.locator("#console-link")).toBeVisible();
  await expect(page.locator("#console-link")).toHaveAttribute("href", "https://console.example.invalid/");
  await expect(page.locator("#recovery-section")).toBeHidden();
});

test("the completion page shows the commands that are still missing for sign-in and name resolution", async ({ page }) => {
  const ready = { ...idle(), phase: "ready", deployment_ready: true, console_url: "https://console.example.invalid/",
    guided_profile: { ...idle().guided_profile, network_access_mode: "private-backends", console_exposure: "private" } };
  const app = await fixture(page, { ...ready,
    console_owner_handoff: { assigned: false, app_setup_required: true, grant_cli: "az rest --method PATCH" },
    console_dns_link_cli: "az network private-dns link vnet create",
    console_pending_access_cli: "# fdai-id-core: Reader\naz role assignment create" });
  await app.open();
  await expect(page.locator("#console-owner-handoff-heading")).toHaveText("Finish the Console sign-in setup");
  await expect(page.locator("#console-owner-handoff-desc")).not.toContainText("USER_OBJECT_ID");
  await expect(page.locator("#console-dns-link-cli")).toHaveText("az network private-dns link vnet create");
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#console-owner-handoff-heading")).toHaveText("콘솔 로그인 설정 마치기");
  await expect(page.locator("#console-pending-access")).toContainText("빠진 권한 주기");
  await expect(page.locator("#console-pending-access-cli")).toContainText("az role assignment create");
  await expect(page.locator("#ready-card .run-step-num:visible")).toHaveText(["1", "2", "3", "4"]);

  app.set({ ...ready, console_owner_handoff: { assigned: false, app_setup_required: false, grant_cli: "az rest <USER_OBJECT_ID>" } });
  await app.refresh();
  await expect(page.locator("#console-owner-handoff-heading")).toHaveText("관리자가 될 계정에 Owner 역할 부여");
  await expect(page.locator("#console-owner-handoff-desc")).toContainText("<USER_OBJECT_ID>");
  await expect(page.locator("#console-dns-link")).toBeHidden();
  await expect(page.locator("#console-pending-access")).toBeHidden();
  // The tasks are numbered without a gap, and a single task needs no number.
  await expect(page.locator("#ready-title")).toHaveText("두 가지만 하면 시작할 수 있습니다");
  await expect(page.locator("#ready-card .run-step-num:visible")).toHaveText(["1", "2"]);
  app.set(ready);
  await app.refresh();
  await expect(page.locator("#ready-title")).toHaveText("Console을 열어 시작하세요");
  await expect(page.locator("#ready-card .run-step-num:visible")).toHaveCount(0);
});

test("the completion page checks the new address and shows only the guidance that is needed", async ({ page }) => {
  const zone = "example-env.koreacentral.azurecontainerapps.io", host = `ca-console.${zone}`;
  const app = await fixture(page, { ...idle(), phase: "ready", deployment_ready: true, console_url: "https://console.example.invalid/",
    message: "Deployment verified ready. It has no public address: open it from an internal network.",
    guided_profile: { ...idle().guided_profile, network_access_mode: "private-backends", egress_mode: "udr" } });
  const check = { state: "checked", host, port: 443, ip: "10.20.0.12", zone, vnet_cidr: "10.20.0.0/24", private: true, same_computer: true, wsl: false, dns_link_cli: null };
  app.setConsoleAccess({ ...check, dns: "missing", resolved: [], used_ip: "10.20.0.12", tcp: "timeout", https: "skipped", http_status: 0, problems: ["path", "name"] }, false);
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (value: string) => { document.documentElement.dataset.copied = value; } } });
  });
  await app.open();
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#console-access-title")).toHaveText("이 PC에서는 아직 열리지 않습니다");
  await expect(page.locator("#console-link")).toBeVisible();
  await expect(page.locator("#console-access-needed h4")).toHaveText(["방화벽과 경로 열기", "회사 DNS에 이 주소 등록하기"]);
  await expect(page.locator("#console-access-needed")).toContainText("10.20.0.12");
  await expect(page.locator("#console-access-steps li")).toHaveCount(4);
  await expect(page.locator("#console-access-rest")).toBeHidden();
  await page.locator("#copy-console-access-request").click();
  await expect.poll(() => page.evaluate(() => document.documentElement.dataset.copied)).toContain(`*.${zone}  A  10.20.0.12`);
  if (process.env.FDAI_SHOTS) await page.locator("#ready-section").screenshot({ path: `${process.env.FDAI_SHOTS}/blocked.png` });
  await page.locator("#console-access-more-title").click();
  await expect(page.locator("#console-access-rest h4")).toHaveCount(3);

  // The network team opened the path. Only the name is missing now.
  app.setConsoleAccess({ ...check, dns: "missing", resolved: [], used_ip: "10.20.0.12", tcp: "ok", https: "ok", http_status: 200, problems: ["name"] }, false);
  await page.locator("#console-access-again").click();
  await expect(page.locator("#console-access-needed h4")).toHaveText(["회사 DNS에 이 주소 등록하기", "DNS 설정 전까지 이 PC에서만 열기 (임시)"]);
  if (process.env.FDAI_SHOTS) await page.locator("#ready-section").screenshot({ path: `${process.env.FDAI_SHOTS}/name.png` });

  app.setConsoleAccess({ ...check, dns: "ok", resolved: ["10.20.0.12"], used_ip: "10.20.0.12", tcp: "ok", https: "ok", http_status: 200, problems: [] }, true);
  await page.locator("#console-access-again").click();
  await expect(page.locator("#console-access-title")).toHaveText("이 PC에서 열립니다");
  await expect(page.locator("#console-access-needed .access-guide")).toHaveCount(0);
  await expect(page.locator("#console-access-steps")).toBeHidden();
  await expect(page.locator("#copy-console-access-request")).toBeHidden();
  if (process.env.FDAI_SHOTS) await page.locator("#ready-section").screenshot({ path: `${process.env.FDAI_SHOTS}/ok.png` });
  // A status refresh does not close the guidance or repeat the check.
  await page.locator("#console-access-more-title").click();
  await expect(page.locator("#copy-console-access-request")).toBeVisible();
  const asked = app.requests.filter(path => path === "/setup/api/console-access").length;
  await app.refresh();
  await expect(page.locator("#console-access-more")).toHaveAttribute("open", "");
  expect(app.requests.filter(path => path === "/setup/api/console-access")).toHaveLength(asked);
  if (process.env.FDAI_SHOTS) {
    await page.setViewportSize({ width: 390, height: 844 });
    app.setConsoleAccess({ ...check, dns: "missing", resolved: [], used_ip: "10.20.0.12", tcp: "timeout", https: "skipped", http_status: 0, problems: ["path", "name"] }, false);
    await page.locator("#console-access-again").click();
    await expect(page.locator("#console-access-title")).toHaveText("이 PC에서는 아직 열리지 않습니다");
    await page.locator("#ready-section").screenshot({ path: `${process.env.FDAI_SHOTS}/phone.png` });
  }
});

test("lost status disables approval and invalid status cannot become readiness", async ({ page }) => {
  const review = exactReview();
  const app = await fixture(page, { ...idle(), phase: "review", request_id: "request-1", review });
  await app.open();
  await expect(page.locator("#dryrun-start")).toBeEnabled();
  app.set({ phase: "ready", deployment_ready: true, console_url: "https://console.example.invalid/" });
  await app.refresh();
  await expect(page.getByRole("alert")).toContainText("invalid status");
  await expect(page.locator("#dryrun-start")).toBeDisabled();
  await expect(page.locator("#console-link")).not.toHaveAttribute("href");
  app.set({ ...idle(), phase: "review", request_id: "request-1", review });
  await app.refresh();
  app.failStatus();
  await app.refresh();
  await expect(page.locator("#dryrun-start")).toBeDisabled();
  await expect(page.locator("#phase")).toHaveText("Status unavailable");
  expect(app.posts).toHaveLength(0);
});

test("safe API errors are explicit inert text and never retried", async ({ page }) => {
  const app = await fixture(page);
  await app.open();
  await page.locator("#wizard-prev-btn").click();
  app.reject("Exact approval required. <strong>Not applied.</strong>");
  await page.locator("#login").click();
  await expect(page.getByRole("alert")).toHaveText("Exact approval required. <strong>Not applied.</strong>");
  await expect(page.locator("#notice strong")).toHaveCount(0);
  await page.locator("#locale").selectOption("ko");
  await expect(page.getByRole("alert")).toContainText("Exact approval required.");
  await expect(runtimePlatform(page)).toHaveAttribute("aria-label", "배포 런타임 플랫폼");
  await expect(page.locator("#guided-summary")).toHaveAttribute("aria-label", "읽기 전용 배포 대상");
  expect(app.posts).toHaveLength(1);
});

test("region blockers point to launcher restart in English and Korean", async ({ page }) => {
  const message = "Existing FDAI resource groups already occupy region 'eastus'. Choose another Azure region or remove unused test resource groups first.";
  const app = await fixture(page, {
    ...idle(),
    phase: "blocked",
    request_id: "request-1",
    action: "install",
    message,
  });
  await app.open();
  await expect(page.locator("#recovery-section")).toContainText("restart with reviewed launcher options");
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#message")).toContainText("--region");
  await expect(page.locator("#message")).not.toContainText("Choose another Azure region");
});

test("visible status polling pauses while hidden and never submits a job", async ({ page }) => {
  const app = await fixture(page, { ...idle(), phase: "working", request_id: "request-1", action: "install" });
  await app.open();
  await expect(page.locator("#skeleton")).toBeVisible();
  await expect(page.locator("#status-live")).toHaveAttribute("aria-busy", "true");
  const count = app.requests.filter(path => path === "/setup/api/status").length;
  await page.evaluate(() => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await page.waitForTimeout(2200);
  expect(app.requests.filter(path => path === "/setup/api/status")).toHaveLength(count);
  await page.evaluate(() => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => false });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await expect.poll(() => app.requests.filter(path => path === "/setup/api/status").length).toBeGreaterThan(count);
  expect(app.posts).toHaveLength(0);
});

test("English fallback, Korean selector, long content, keyboard and desktop geometry", async ({ page }) => {
  await page.addInitScript(() => { Object.defineProperty(navigator, "language", { get: () => "fr-FR" }); });
  const app = await fixture(page);
  await app.open();
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await expect(page.getByRole("heading", { name: "FDAI Setup Wizard" })).toBeVisible();
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("html")).toHaveAttribute("lang", "ko");
  await expect(page.getByRole("heading", { name: "FDAI 설치 마법사" })).toBeVisible();
  await page.locator("#wizard-prev-btn").focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("#account-connected-badge")).toBeVisible();
  await expect(page.locator("#login")).toHaveClass(/secondary/);
  await page.getByRole("button", { name: "다른 계정으로 로그인", exact: true }).focus();
  await expect(page.locator("#login")).toBeFocused();
  expect(await page.locator("#login").evaluate(node => getComputedStyle(node).outlineStyle)).not.toBe("none");
  await page.keyboard.press("Enter");
  await expect.poll(() => app.posts.length).toBe(1);
  app.set({ ...idle(), phase: "review", request_id: "opaque".repeat(40), review: {
    ...exactReview(), title: "실제 계획 검토 ".repeat(20), details: ["긴 식별자와 한국어 설명 ".repeat(50), "a".repeat(400)],
  } });
  await app.refresh();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)).toBe(true);
  for (const selector of ["#review-details", "#review-digest", "#message"]) {
    expect(await page.locator(selector).evaluate(node => node.scrollWidth <= node.clientWidth)).toBe(true);
  }
});

test("constrained and mobile viewports retain controls, Korean scope and no overflow", async ({ page }) => {
  const app = await fixture(page, { ...idle(), phase: "review", request_id: "x".repeat(180), review: exactReview() });
  await app.open();
  await page.locator("#locale").selectOption("ko");
  await page.locator("#advanced-diag-details > summary").click();
  for (const size of [{ width: 993, height: 641 }, { width: 390, height: 844 }, { width: 320, height: 844 }]) {
    await page.setViewportSize(size);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)).toBe(true);
    await expect(page.locator("#review-section")).toBeVisible();
    await expect(page.locator(".scope-notes")).toBeVisible();
    await expect(page.locator("#dryrun-start")).toBeEnabled();
    for (const selector of ["#dryrun-start", "#decline", "#refresh", "#locale"]) {
      const box = await page.locator(selector).boundingBox();
      expect(box!.height).toBeGreaterThanOrEqual(44);
    }
  }
});

test("minimal wizard displays operator permissions, read-only defaults, runtime selector, and timings", async ({ page }) => {
  const stageTimings = Array.from({ length: 15 }, (_, idx) => ({
    index: idx + 1,
    start_time: idx === 0 ? "03:54:04" : idx === 1 ? "03:54:05" : null,
    end_time: idx === 0 ? "03:54:05" : idx === 1 ? "03:56:15" : null,
    duration: idx === 0 ? "1s" : idx === 1 ? "2m 10s" : null,
  }));
  const app = await fixture(page, {
    ...idle(),
    accounts: [account],
    telemetry: {
      operator_user: "operator@example.com",
      runtime_platform: "aks",
      database_placement: "postgres-flex",
      region: "westus3",
      workload: "fdaiboot",
      ops_rg: "rg-fdaiboot-ops",
      dev_rg: "rg-fdaiboot-dev",
      started_at: "03:54:04",
      completed_at: "06:09:42",
      total_duration: "2h 15m 38s",
      permissions: {
        subscription_role: "verified",
        rbac_delegation: "verified",
        entra_directory: "verified",
        policy_and_providers: "verified",
        registered_providers: 18,
      },
      stage_timings: stageTimings,
    },
  });
  await app.open();
  await expect(page.locator("#operator-pill")).toBeVisible();
  await expect(page.locator("#operator-user")).toHaveText("operator@example.com");
  await expect(page.locator("#perm-heading")).toContainText("verified");
  await expect(page.locator("#perm-heading")).toHaveAttribute("data-verified", "true");
  await expect(page.locator("#perm-drawer")).toBeHidden();
  await page.locator("#toggle-perm-btn").click();
  await expect(page.locator("#perm-drawer")).toBeVisible();
  await expect(page.locator('#provision-stages [title^="03:54:04 ~ 03:54:05"]')).toHaveCount(1);
  await expect(page.locator("#provision-stages")).toContainText("2m 10s");

  await page.locator("#card-runtime-aca").click();
  await expect(page.locator("#header-arch-tag")).toHaveText("ACA · Self-hosted PG");
  await expect(page.locator("#rail-runtime-val")).toHaveText("ACA");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBeGreaterThanOrEqual(1);
  expect(app.posts.at(-1)?.body).toEqual({
    action: "install",
    payload: defaultInstallPayload,
  });
});

test("shared Hub locale and theme carry into the wizard and back, with Korean status sentences", async ({ page }) => {
  await page.addInitScript(() => {
    if (sessionStorage.getItem("seeded")) return;
    sessionStorage.setItem("seeded", "1");
    localStorage.setItem("fdai-lifecycle-hub-locale", "ko");
    localStorage.setItem("fdai-hub-theme", "dark");
  });
  const app = await fixture(page, { ...idle(), message: "Sign in to Azure to begin first installation." });
  await app.open();
  await expect(page.locator("html")).toHaveAttribute("lang", "ko");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await expect(page.locator("#locale")).toHaveValue("ko");
  await expect(page.locator("#message")).toContainText("1단계에서");
  await expect(page.locator("#message")).not.toContainText("Sign in to Azure");
  await expect(page.locator("a.back-hub-link")).toHaveAttribute("href", "/installations");
  await expect(page.locator("a.back-hub-link")).toContainText("설치 현황");

  await page.locator("#theme-toggle").click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await page.locator("#locale").selectOption("en");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await expect(page.locator("#message")).toHaveText("Sign in to Azure to begin first installation.");
  expect(await page.evaluate(() => [
    localStorage.getItem("fdai-lifecycle-hub-locale"),
    localStorage.getItem("fdai-hub-theme"),
  ])).toEqual(["en", "light"]);
  expect(app.posts).toHaveLength(0);
});

test("compact widths fold the step rail into a summary strip under a sticky masthead", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const app = await fixture(page, idle());
  await app.open();
  const toggle = page.locator("#rail-summary-toggle");
  const read = () => page.evaluate(() => {
    const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
    const doc = document.documentElement;
    return {
      position: getComputedStyle(document.querySelector(".masthead")!).position,
      mastheadTop: box(".masthead").top, mastheadHeight: box(".masthead").height,
      headingTop: box("main h1").top, railHeight: box(".step-rail").height,
      railPosition: getComputedStyle(document.querySelector(".step-rail-inner")!).position,
      termWidth: box("#rail-summary dt").width,
      stepTops: [...document.querySelectorAll("#stepper .step-item")].map(item => Math.round(item.getBoundingClientRect().top)),
      stepHeights: [...document.querySelectorAll("#stepper .step-item")].map(item => item.getBoundingClientRect().height),
      overflow: doc.scrollWidth - doc.clientWidth,
    };
  });

  // Phone: one masthead row, one row of steps, and the summary as a single strip of values.
  await expect(toggle).toBeVisible();
  await expect(toggle).toHaveAttribute("aria-expanded", "false");
  await expect(toggle).toHaveAttribute("aria-controls", "rail-summary");
  await expect(toggle).toHaveAccessibleName("Show summary details");
  const phone = await read();
  expect(phone.position).toBe("sticky");
  expect(phone.mastheadHeight).toBeLessThanOrEqual(64);
  expect(phone.headingTop).toBeLessThanOrEqual(130);
  expect(phone.railHeight).toBeLessThanOrEqual(140);
  expect(phone.termWidth).toBeLessThanOrEqual(1);
  expect(new Set(phone.stepTops).size).toBe(1);
  for (const height of phone.stepHeights) expect(height).toBeGreaterThanOrEqual(44);
  expect(phone.overflow).toBeLessThanOrEqual(0);
  const toggleBox = (await toggle.boundingBox())!;
  expect(toggleBox.width).toBeGreaterThanOrEqual(44);
  expect(toggleBox.height).toBeGreaterThanOrEqual(44);
  await expect(page.locator("#rail-runtime-val")).toBeVisible();
  // Inline disclosure controls and links on the first step keep the touch height too.
  const shortControls = await page.evaluate(() => [...document.querySelectorAll("button, summary, select, a")]
    .filter(node => {
      const box = node.getBoundingClientRect();
      return box.width > 0 && box.height > 0 && box.height < 44 && getComputedStyle(node).visibility !== "hidden";
    })
    .map(node => `${node.tagName.toLowerCase()}#${node.id}:${Math.round(node.getBoundingClientRect().height)}`));
  expect(shortControls).toEqual([]);

  // Expanding shows the labelled list, and the control follows the page language.
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  await expect(toggle).toHaveAccessibleName("Hide summary details");
  await expect(page.locator("#rail-summary")).toHaveAttribute("data-expanded", "true");
  const expanded = await read();
  expect(expanded.termWidth).toBeGreaterThan(1);
  expect(expanded.overflow).toBeLessThanOrEqual(0);
  await page.locator("#locale").selectOption("ko");
  await expect(toggle).toHaveAccessibleName("요약 상세 접기");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-expanded", "false");
  await expect(toggle).toHaveAccessibleName("요약 상세 보기");
  await page.locator("#locale").selectOption("en");

  // The masthead stays at the top while the form scrolls under it.
  await page.evaluate(() => window.scrollTo(0, 400));
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBeGreaterThan(0);
  expect((await read()).mastheadTop).toBe(0);
  await page.evaluate(() => window.scrollTo(0, 0));

  // Tablet: the same strip, with every step label on one row.
  await page.setViewportSize({ width: 900, height: 800 });
  const tablet = await read();
  expect(tablet.mastheadHeight).toBeLessThanOrEqual(64);
  expect(tablet.headingTop).toBeLessThanOrEqual(150);
  expect(new Set(tablet.stepTops).size).toBe(1);
  expect(tablet.overflow).toBeLessThanOrEqual(0);
  await expect(toggle).toBeVisible();
  await expect(page.locator("#stepper .step-item").last().locator("span").last()).toBeVisible();

  // Desktop: horizontal LR stepper bar on one row with full labelled summary and no toggle.
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(toggle).toBeHidden();
  const desktop = await read();
  expect(desktop.termWidth).toBeGreaterThan(1);
  expect(new Set(desktop.stepTops).size).toBe(1);
  expect(desktop.overflow).toBeLessThanOrEqual(0);
  expect(app.posts).toHaveLength(0);
});

test("LR stepper, previous/next navigation, editable auto resource group, and reassuring review UX", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const app = await fixture(page, {
    ...idle(),
    guided_profile: {
      ...idle().guided_profile,
      resource_group: "rg-fdai-aca-westus3-a1b2c3",
      default_resource_group: "rg-fdai-aca-westus3-a1b2c3",
      resource_group_mode: "auto",
    },
  });
  await app.open();

  // Horizontal LR stepper lays out steps 1..4 strictly left-to-right on a single row.
  const stepLefts = await page.evaluate(() =>
    [...document.querySelectorAll("#stepper .step-item")].map(el => Math.round(el.getBoundingClientRect().left)),
  );
  expect(stepLefts).toHaveLength(4);
  expect(stepLefts[0] < stepLefts[1] && stepLefts[1] < stepLefts[2] && stepLefts[2] < stepLefts[3]).toBe(true);

  // Connected account starts on Step 2 and navigates cleanly back to Step 1 and forward again.
  await expect(page.locator("#step-panel-2")).toBeVisible();
  await expect(page.locator("#step-panel-1")).toBeHidden();
  await page.locator("#wizard-prev-btn").click();
  await expect(page.locator("#step-panel-1")).toBeVisible();
  await expect(page.locator("#step-panel-2")).toBeHidden();
  await page.locator("#wizard-next-btn").click();
  await expect(page.locator("#step-panel-2")).toBeVisible();

  // Auto-generated resource group updates on runtime switch and allows custom override + validation.
  await expect(page.locator("#resource-group")).toHaveValue("rg-fdai-aca-westus3-a1b2c3");
  await expect(page.locator("#rg-mode-badge")).toHaveAttribute("data-mode", "auto");
  await page.locator("#card-runtime-aks").click();
  await expect(page.locator("#resource-group")).toHaveValue("rg-fdai-aks-westus3-a1b2c3");
  await page.locator("#card-runtime-aca").click();
  await expect(page.locator("#resource-group")).toHaveValue("rg-fdai-aca-westus3-a1b2c3");

  await page.locator("#resource-group").fill("invalid rg!");
  await expect(page.locator("#rg-error")).toBeVisible();
  await expect(page.locator("#install")).toBeDisabled();

  await page.locator("#resource-group").fill("rg-fdai-custom-prod");
  await expect(page.locator("#rg-error")).toBeHidden();
  await expect(page.locator("#rg-mode-badge")).toHaveAttribute("data-mode", "custom");
  await expect(page.locator("#rg-reset-btn")).toBeVisible();
  await expect(page.locator("#rail-rg-val")).toHaveText("rg-fdai-custom-prod");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({
    action: "install",
    payload: { ...defaultInstallPayload, resource_group: "rg-fdai-custom-prod" },
  });

  // Step 3 review shows target blueprint with resource group, hides fake 60% progress, localizes in KO, and Previous returns to Step 2.
  const rev = {
    ...exactReview(),
    title: "Deploy FDAI Console (container-apps / postgres-aca)",
    details: [
      "Subscription: Contoso Dev",
      "Resource group: rg-fdai-custom-prod (custom name; created automatically if absent)",
      "Runtime: container-apps (same-region co-located in westus3)",
    ],
    target: {
      subscription_id: account.id,
      subscription_name: account.name,
      resource_group: "rg-fdai-custom-prod",
      resource_group_mode: "custom",
      region: "westus3",
      runtime_platform: "container-apps",
      database_placement: "postgres-aca",
      edition: "lite-observe-alert",
    },
  };
  app.set({
    ...idle(),
    phase: "review",
    request_id: "req-rg-1",
    action: "install",
    message: "Review the exact same-region deployment plan (container-apps + postgres-aca in westus3 / rg-fdai-custom-prod) before approval.",
    review: rev,
  });
  await app.refresh();
  await expect(page.locator("#step-panel-3")).toBeVisible();
  await expect(page.locator("#run-now")).toBeHidden();
  await expect(page.locator("#dryrun-live-hint")).toBeVisible();
  await expect(page.locator("#review-target-rg")).toHaveText("rg-fdai-custom-prod");

  // Korean mode fully localizes review heading/details, hides redundant status/perm chrome, and keeps digest collapsed.
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#header-arch-tag")).toHaveText("ACA · 자체 호스팅 PG");
  await expect(page.locator("#wizard-nav-bar")).toHaveAttribute("aria-label", "설치 마법사 단계 이동");
  await expect(page.locator("#stepper")).toHaveAttribute("aria-label", "설치 단계");
  await expect(page.locator("#status-section")).toBeHidden();
  await expect(page.locator("#perm-strip")).toBeHidden();
  await expect(page.locator("#review-title")).toContainText("FDAI Console 배포 계획");
  await expect(page.locator(".rail-summary-strip")).toBeHidden();
  await expect(page.locator("#review-tech-details")).not.toHaveAttribute("open", "");
  await expect(page.locator("#confirmation")).toHaveCount(0);
  await expect(page.locator("#review-target-edition")).not.toContainText("—");
  await expect(page.locator("#review-target-resources .resource-chip")).toHaveCount(7);
  await expect(page.locator("#review-target-resources")).toContainText("Key Vault");
  const typographyAndLayout = await page.evaluate(() => {
    const isMono = (sel: string) => /mono|consolas|cascadia|jetbrains/i.test(getComputedStyle(document.querySelector(sel)!).fontFamily);
    const connectors = [...document.querySelectorAll("#stepper .step-item:not(:last-child)")].map(el => parseFloat(getComputedStyle(el, "::after").width));
    const railPos = getComputedStyle(document.querySelector(".step-rail")!).position;
    return {
      headerMono: isMono("#header-arch-tag"),
      runtimeMono: isMono("#review-target-runtime"),
      editionMono: isMono("#review-target-edition"),
      rgMono: isMono("#review-target-rg"),
      regionMono: isMono("#review-target-region"),
      connectors,
      railPos,
      overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    };
  });
  expect(typographyAndLayout.headerMono).toBe(false);
  expect(typographyAndLayout.runtimeMono).toBe(false);
  expect(typographyAndLayout.editionMono).toBe(false);
  expect(typographyAndLayout.rgMono).toBe(true);
  expect(typographyAndLayout.regionMono).toBe(true);
  expect(typographyAndLayout.railPos).toBe("sticky");
  for (const w of typographyAndLayout.connectors) expect(w).toBeGreaterThan(16);
  expect(typographyAndLayout.overflow).toBeLessThanOrEqual(0);

  // Clicking Previous in Step 3 review cancels review cleanly and returns to Step 2 with custom RG preserved.
  app.setAfterPost({
    ...idle(),
    phase: "idle",
    request_id: null,
    action: null,
    review: null,
    guided_profile: {
      ...idle().guided_profile,
      resource_group: "rg-fdai-custom-prod",
      default_resource_group: "rg-fdai-aca-westus3-a1b2c3",
      resource_group_mode: "custom",
    },
  });
  await page.locator("#wizard-prev-btn").click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].path).toBe("/setup/api/decisions");
  expect(app.posts[1].body).toEqual({
    request_id: "req-rg-1",
    review_id: rev.id,
    digest: rev.digest,
    approved: false,
    confirmation: "",
  });
  await expect(page.locator("#step-panel-2")).toBeVisible();

  // Clicking "Restore auto default" when server still holds a custom RG must NOT snap back,
  // and submitting sends resource_group: "" to clear the server override.
  const rgInput = page.locator("#resource-group");
  await expect(rgInput).toHaveValue("rg-fdai-custom-prod");
  await expect(page.locator("#rg-reset-btn")).toBeVisible();
  await page.locator("#rg-reset-btn").click();
  await expect(rgInput).toHaveValue("rg-fdai-aca-westus3-a1b2c3");
  await expect(page.locator("#rg-mode-badge")).toHaveAttribute("data-mode", "auto");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(3);
  expect(app.posts[2].body.payload.resource_group).toBe("");

  // Clearing the resource group field while focused must not snap back mid-typing;
  // leading hyphens fail validation with aria-invalid, and blurring empty restores default.
  await rgInput.focus();
  await rgInput.fill("");
  await expect(rgInput).toHaveValue("");
  await rgInput.fill("-bad-rg");
  await expect(rgInput).toHaveAttribute("aria-invalid", "true");
  await expect(page.locator("#rg-error")).toBeVisible();
  await expect(page.locator("#install")).toBeDisabled();
  await rgInput.fill("");
  await rgInput.blur();
  await expect(rgInput).toHaveValue("rg-fdai-aca-westus3-a1b2c3");
  await expect(rgInput).toHaveAttribute("aria-invalid", "false");
  await expect(page.locator("#install")).toBeEnabled();
});

test("a finished dry run keeps the plan on screen instead of crash-recovery UI", async ({ page }) => {
  const dryRunState = {
    ...idle(),
    phase: "unverified",
    request_id: "req-dryrun-1",
    action: "install",
    message: "Dry-run plan verified (container-apps + postgres-aca in westus3). No Azure resources were modified.",
    telemetry: {
      operator_user: "admin@example.com",
      execute_live_enabled: false,
      region: "westus3",
      runtime_platform: "container-apps",
      database_placement: "postgres-aca",
    },
    execution: {
      job_id: "job-dry-1",
      status: "succeeded",
      dry_run: true,
      runtime_platform: "container-apps",
      database_placement: "postgres-aca",
      region: "westus3",
      resource_group: "rg-fdai-aca-westus3-demo",
    },
  };
  const app = await fixture(page, dryRunState);
  await app.open();
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#review-section")).toBeVisible();
  await expect(page.locator("#dryrun-row")).toHaveAttribute("data-state", "done");
  await expect(page.locator("#dryrun-stat")).toHaveText("문제 없음 · Azure 변경 0건");
  await expect(page.locator("#recovery-section")).toBeHidden();
  await expect(page.locator("#status-section")).toBeHidden();
  await expect(page.locator("#perm-strip")).toBeHidden();
  await expect(page.locator("#dryrun-live-hint")).toBeVisible();
  await expect(page.locator("#deploy-open")).toBeHidden();

  // "Inspect verification logs" opens the masked support log, which says when no log is available.
  await page.locator("#dryrun-view-logs").click();
  await expect(page.locator("#support-log-drawer")).toBeVisible();
  await expect(page.locator("#support-log-preview")).not.toBeEmpty();
  expect(app.requests).toContain("/setup/api/support-log");
  await page.locator("#support-log-close").click();
  await expect(page.locator("#support-log-drawer")).toBeHidden();

  // The diagnostics panel has a single-row compact toolbar, the live log keeps its own compact level
  // filter, and the scope notes use the full width (no stretched select or premature 76ch Korean wrap).
  await page.locator("#advanced-diag-details > summary").click();
  const diagLayout = await page.evaluate(() => {
    const heading = document.getElementById("diagnostics-heading")?.getBoundingClientRect();
    const filter = document.getElementById("log-level-filter")?.getBoundingClientRect();
    const copy = document.getElementById("copy-diagnostics")?.getBoundingClientRect();
    const scopeCard = document.querySelector(".scope-notes")?.getBoundingClientRect();
    const scopePara = document.querySelector(".scope-notes p")?.getBoundingClientRect();
    return { heading, filter, copy, scopeCard, scopePara };
  });
  expect(diagLayout.heading && diagLayout.filter && diagLayout.copy).toBeTruthy();
  expect(diagLayout.filter!.width).toBeLessThan(160);
  expect(diagLayout.filter!.height).toBeLessThanOrEqual(36);
  expect(Math.abs(diagLayout.heading!.y - diagLayout.copy!.y)).toBeLessThanOrEqual(16);
  expect(diagLayout.scopeCard && diagLayout.scopePara).toBeTruthy();
  expect(diagLayout.scopePara!.width).toBeGreaterThanOrEqual(diagLayout.scopeCard!.width - 48);

  // When server live execution is enabled, the deploy button replaces the CLI restart hint.
  app.set({ ...dryRunState, telemetry: { ...dryRunState.telemetry, execute_live_enabled: true } });
  await app.refresh();
  await expect(page.locator("#deploy-open")).toBeVisible();
  await expect(page.locator("#dryrun-live-hint")).toBeHidden();
});

test("preflight renders Korean details with optional tool badges and review flags stale-backend naming mismatch", async ({ page }) => {
  const preflightPayload = {
    schema_version: "fdai.bootstrap-preflight.v1",
    toolchain: { az: true, curl: true, jq: true, openssl: true, kubectl: true, psql: false, docker: false },
    toolchain_meta: [
      { tool: "az", present: true, required: true, status: "pass", reason: "Azure CLI", reason_ko: "Azure CLI (필수)" },
      { tool: "docker", present: false, required: false, status: "optional", reason: "Optional", reason_ko: "선택 (소스 빌드 시에만 필요)" },
      { tool: "psql", present: false, required: false, status: "optional", reason: "Optional", reason_ko: "선택 (자체 호스팅 PG는 컨테이너 내부에서 실행)" },
    ],
    checks: [
      {
        id: "target-resource-group",
        label: "Target Azure resource group",
        label_ko: "대상 Azure 리소스 그룹",
        status: "pass",
        detail: "contoso-fdai-rg-prd (custom · created automatically if absent)",
        detail_ko: "contoso-fdai-rg-prd (사용자 지정 · 없으면 자동 생성)",
      },
    ],
  };
  const app = await fixture(page, idle(), preflightPayload);
  await app.open();
  await page.locator("#locale").selectOption("ko");

  // Configure custom org naming in Step 2 (idle() with an account opens directly on Step 2)
  // while backend lacks naming support (stale binary simulation).
  await page.locator('button[data-naming-preset="org"]').click();
  await page.locator("#naming-org").fill("contoso");
  await page.locator("#naming-env").fill("prd");

  // Backend responds with legacy review (no planned_resources, default CAF RG).
  app.set({
    ...idle(),
    phase: "review",
    request_id: "req-stale-1",
    review: {
      ...exactReview(),
      target: {
        runtime_platform: "container-apps",
        database_placement: "postgres-aca",
        region: "koreacentral",
        resource_group: "rg-fdai-aca-koreacentral-ddcc51",
        resource_group_mode: "auto",
      },
    },
  });
  await app.refresh();
  await expect(page.locator("#review-version-mismatch")).toBeVisible();
  await expect(page.locator("#review-version-mismatch")).toContainText("contoso-fdai-rg-prd");
  await expect(page.locator("#review-version-mismatch")).toContainText("rg-fdai-aca-koreacentral-ddcc51");

  // Preflight panel shows Korean detail_ko and optional tool tags instead of warning dots.
  await page.locator("#advanced-diag-details summary").click();
  await expect(page.locator("#preflight-list")).toContainText("contoso-fdai-rg-prd (사용자 지정 · 없으면 자동 생성)");
  await expect(page.locator('#toolchain-chips .tool-chip[data-optional="true"]')).toHaveCount(2);
  await expect(page.locator("#toolchain-chips")).toContainText("선택");
});

test("network whitelist UI renders PE table, subnet/overlay tiles, filters, and one-click copy in steps 2, 3, and 4", async ({ page }) => {
  const sampleWhitelist = (stage: "pre-deploy" | "post-deploy") => ({
    schema_version: "fdai.network-whitelist.v1",
    stage,
    install_target: "console",
    runtime_platform: "container-apps",
    database_placement: "postgres-aca",
    region: "koreacentral",
    resource_group: "contoso-fdai-rg-prd",
    network_access_mode: "full-private",
    private_dns_mode: "auto",
    private_dns_rg: "contoso-fdai-rg-prd",
    subnet_plan: {
      vnet_enabled: true,
      vnet_name: "contoso-fdai-vnet-prd",
      vnet_cidr: "10.20.0.0/24",
      vnet_cidr_resolved: true,
      subnets: [
        { key: "subnet_aca", name: "contoso-fdai-sbn-aca", cidr: "10.20.0.0/26", purpose: "ACA", purpose_ko: "ACA 인프라 전용" },
        { key: "subnet_pe", name: "contoso-fdai-sbn-pe", cidr: "10.20.0.64/26", purpose: "PE", purpose_ko: "Private Endpoint 전용" },
      ],
      aks_overlay: null,
    },
    private_endpoints: [
      {
        key: "pe_acr",
        pe_name: "pep-contoso-acr",
        target_resource: "contosofdaiprdacr",
        target_type: "ACR",
        target_type_ko: "컨테이너 레지스트리 (ACR)",
        subnet_name: "contoso-fdai-sbn-pe",
        subnet_cidr: "10.20.0.64/26",
        ip_count: 2,
        assigned_ips: stage === "post-deploy" ? ["10.20.0.68", "10.20.0.69"] : [],
        dns_zone: "privatelink.azurecr.io",
        dns_rg: "contoso-fdai-rg-prd",
        dns_link_name: "link-contoso-acr",
        fqdns: ["contosofdaiprdacr.azurecr.io", "contosofdaiprdacr.koreacentral.data.azurecr.io"],
        ports: "TCP 443",
        public_access_disabled: true,
      },
    ],
    rules: [
      {
        id: "console-inbound-https",
        direction: "inbound",
        source_group: "operator",
        source: "Corporate VPN",
        source_ko: "사내 VPN",
        target_resource: "contoso-fdai-ca-con",
        purpose: "Console HTTPS",
        purpose_ko: "FDAI Console HTTPS 접속",
        fqdns: ["contoso-fdai-ca-con.salmon-1234.koreacentral.azurecontainerapps.io"],
        ip_or_cidr: stage === "post-deploy" ? "10.20.0.12" : "10.20.0.0/26 (ACA internal staticIp)",
        service_tag: "VirtualNetwork",
        protocol_ports: "TCP 443 -> 5290",
        lifecycle: "always-on",
        resolution: stage === "post-deploy" ? "observed" : "dynamic-at-deploy",
        notes: "Internal only",
        notes_ko: "내부 전용 ACA 환경",
      },
      {
        id: "deploy-host-release-hub",
        direction: "outbound",
        source_group: "deploy-host",
        source: "Deploy host",
        source_ko: "배포 호스트",
        target_resource: "Release Hub",
        purpose: "Signed catalog",
        purpose_ko: "서명 카탈로그 검증",
        fqdns: ["hub.msfdai.com"],
        ip_or_cidr: "Public HTTPS",
        service_tag: "Internet",
        protocol_ports: "TCP 443",
        lifecycle: "deploy-only",
        resolution: "deterministic",
        notes: "Deploy time only",
        notes_ko: "배포 시점에만 필요",
      },
    ],
    resource_endpoints: {
      acr: { fqdn: "contosofdaiprdacr.azurecr.io", ports: "TCP 443", via_pe: true },
    },
    dns_notes: [{ en: "Forward privatelink.* to 168.63.129.16", ko: "사내 DNS에서 privatelink.* 조건부 전달자 설정 필요" }],
  });

  const copiedTexts: string[] = [];
  await page.addInitScript(() => {
    const store: string[] = [];
    (window as unknown as Record<string, unknown>).__copied = store;
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: async (t: string) => { store.push(t); } },
      configurable: true,
    });
  });

  const baseState = {
    ...idle(),
    guided_profile: {
      ...guidedProfile,
      region: "koreacentral",
      resource_group: "contoso-fdai-rg-prd",
      network_access_mode: "full-private",
      network_whitelist: sampleWhitelist("pre-deploy"),
    },
  };
  const app = await fixture(page, baseState);
  await app.open();
  await page.locator("#locale").selectOption("ko");

  // Step 2: summary pills and collapsible whitelist preview
  await expect(page.locator("#step2-wl-summary-pills")).toContainText("PE 1건");
  await expect(page.locator("#step2-wl-summary-pills")).toContainText("규칙 2건");
  await page.locator("#step2-whitelist-disclosure summary").click();
  await expect(page.locator("#step2-whitelist-card")).toContainText("10.20.0.0/26");
  await expect(page.locator("#step2-whitelist-card")).toContainText("privatelink.azurecr.io");
  await expect(page.locator("#step2-whitelist-card")).toContainText("contosofdaiprdacr.koreacentral.data.azurecr.io");

  // Filter pill narrows table rows
  await page.locator('#step2-whitelist-card .wl-filter-pill', { hasText: "배포 시점만" }).click();
  await expect(page.locator("#step2-whitelist-card")).toContainText("hub.msfdai.com");
  await expect(page.locator("#step2-whitelist-card")).not.toContainText("FDAI Console HTTPS 접속");

  // Copy for Network Team & Excel TSV buttons
  await page.locator('#step2-whitelist-card button[data-wl-action="copy-handoff"]').click();
  await page.locator('#step2-whitelist-card button[data-wl-action="copy-tsv"]').click();
  const captured = await page.evaluate(() => (window as unknown as { __copied: string[] }).__copied);
  copiedTexts.push(...captured);
  expect(copiedTexts.length).toBe(2);
  expect(copiedTexts[0]).toContain("[사전 협의용 · 배포 전 계획]");
  expect(copiedTexts[0]).toContain("privatelink.azurecr.io");
  expect(copiedTexts[1]).toContain("\t");
  expect(copiedTexts[1]).toContain("hub.msfdai.com");

  // The architecture diagram follows the network preview, and its large view closes on its own.
  const diagram = page.locator("#step2-whitelist-card .wl-diagram svg[role=img]");
  await expect(diagram).toBeVisible();
  await expect(diagram).toContainText("Azure Container Apps");
  expect(await diagram.locator("image").count()).toBeGreaterThan(5);
  await page.locator('#step2-whitelist-card button[data-wl-action="enlarge-diagram"]').click();
  await expect(page.locator(".wl-diagram-dialog svg[role=img]")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".wl-diagram-dialog")).toHaveCount(0);
  const [picture] = await Promise.all([
    page.waitForEvent("download"),
    page.locator('#step2-whitelist-card button[data-wl-action="save-diagram"]').click(),
  ]);
  expect(picture.suggestedFilename()).toMatch(/^fdai-architecture-.*\.png$/);

  // Step 4: the plan details move to the finished installation and show the observed IPs
  app.set({
    ...baseState,
    phase: "ready",
    deployment_ready: true,
    console_url: "https://contoso-fdai-ca-con.salmon-1234.koreacentral.azurecontainerapps.io",
    guided_profile: {
      ...baseState.guided_profile,
      network_whitelist: sampleWhitelist("post-deploy"),
    },
  });
  await app.refresh();
  if (!(await page.locator("#review-whitelist-card").isVisible())) await page.locator("#review-whitelist-details > summary").click();
  await expect(page.locator("#ready-section #review-whitelist-card")).toBeVisible();
  await expect(page.locator("#review-whitelist-card")).toContainText("최종 확정본");
  await expect(page.locator("#review-whitelist-card .wl-mono-chip--observed").first()).toContainText("10.20.0.68");
});

test("the network document is offered before the deployment with the chosen features and never blocks it", async ({ page }) => {
  await page.addInitScript(() => {
    const store: string[] = [];
    (window as unknown as Record<string, unknown>).__copied = store;
    Object.defineProperty(navigator, "clipboard", { value: { writeText: async (t: string) => { store.push(t); } }, configurable: true });
  });
  const copied = () => page.evaluate(() => (window as unknown as { __copied: string[] }).__copied.at(-1) || "");
  const outbound = (id: string, fqdns: string[], over: Record<string, unknown> = {}) => ({
    id, direction: "outbound", source_group: "runtime-outbound", source: "App", source_ko: "앱", target_resource: id, purpose: id, purpose_ko: id,
    fqdns, ip_or_cidr: "", service_tag: "Internet", protocol_ports: "TCP 443", lifecycle: "always-on", resolution: "deterministic", notes: "", notes_ko: "",
    phases: ["install", "operate", "update"], ...over,
  });
  const feature = (id: string, name: string, name_ko: string, default_on = false) => ({ id, rule: `feature-${id}`, group: "messages", name, name_ko, default_on });
  const plan = (vnet_cidr: string) => ({
    schema_version: "fdai.network-whitelist.v1", stage: "pre-deploy", install_target: "console", runtime_platform: "container-apps",
    database_placement: "postgres-container", region: "koreacentral", resource_group: "rg-spoke", network_access_mode: "private-backends", console_ingress: "internal",
    egress: { mode: "udr", hub_vnet_id: "/subscriptions/s/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub", next_hop_ip: "10.0.0.4" },
    subnet_plan: { vnet_enabled: true, vnet_name: "vnet-spoke", vnet_cidr, vnet_cidr_resolved: true, subnets: [{ key: "subnet_aca", name: "snet-app", cidr: "10.20.0.0/26" }], aks_overlay: null },
    private_endpoints: [], resource_endpoints: {}, dns_notes: [], resource_names: {},
    rules: [
      outbound("sign-in", ["login.example.com"]),
      outbound("feature-chat", ["chat.example.com"], { feature: "chat", lifecycle: "optional", phases: ["operate"] }),
      outbound("feature-lists", ["lists.example.com"], { feature: "lists", lifecycle: "optional", phases: ["operate"] }),
    ],
    features: [feature("chat", "Chat", "대화"), feature("lists", "Lists", "목록", true)],
    feature_groups: [{ id: "messages", name: "Messages", name_ko: "메시지" }],
  });
  const state = (vnet_cidr: string) => ({
    ...idle(), telemetry: { execute_live_enabled: true }, phase: "review", request_id: "request-1", action: "install",
    review: { ...exactReview(), network_whitelist: plan(vnet_cidr) },
  });
  const app = await fixture(page, state("auto /24 (selected at deploy)"));
  await app.open();
  await page.locator("#locale").selectOption("en");
  const card = page.locator("#document-card");
  await expect(card).toContainText("Recommended before the installation");
  await expect(page.locator("#document-range")).toBeVisible();
  app.set(state("10.20.0.0/24"));
  await app.refresh();
  await expect(page.locator("#document-range")).toBeHidden();

  // Only the chosen features go into the request, and the choice survives a reload.
  await page.locator("#document-copy-request").click();
  await expect.poll(copied).toContain("lists.example.com");
  expect(await copied()).not.toContain("chat.example.com");
  await page.locator("#document-features > summary").click();
  await page.getByRole("checkbox", { name: "Chat" }).check();
  await page.getByRole("checkbox", { name: "Lists" }).uncheck();
  await page.locator("#document-copy-request").click();
  await expect.poll(copied).toContain("chat.example.com");
  expect(await copied()).not.toContain("lists.example.com");
  await page.reload();
  await expect(page.locator("#document-features-count")).toContainText("1");

  await page.locator("#locale").selectOption("ko");
  await expect(card).toContainText("설치 전에 받기 권장");
  const [file] = await Promise.all([page.waitForEvent("download"), page.locator("#document-download").click()]);
  expect(file.suggestedFilename()).toBe("fdai-network-document-rg-spoke.html");
  const html = await readFile(await file.path(), "utf8");
  expect(html).toContain('<html lang="ko">');
  expect(html).toContain("<svg");
  expect(html).toContain("chat.example.com");
  await expect(page.getByRole("button", { name: "배포 시작", exact: true })).toBeEnabled();
});

test("the initial Console Owner shows the signed-in account, stays editable, and is checked before a plan", async ({ page }) => {
  const signedIn = { ...account, user: "me@example.com" };
  const app = await fixture(page, { ...idle(), accounts: [signedIn] });
  await app.open();
  const owner = page.locator("#console-owner-id");
  const installs = () => app.posts.filter(post => post.body.action === "install").map(post => (post.body.payload as Record<string, unknown>).console_owner_id);
  await expect(owner).toHaveValue("me@example.com");

  // An operator edit survives a status refresh, also when the field is cleared.
  await owner.fill("");
  await app.refresh();
  await expect(owner).toHaveValue("");

  app.setOwnerLookup({ state: "not_found" });
  await owner.fill("nobody@example.com");
  await page.locator("#install-form").evaluate((form: HTMLFormElement) => form.requestSubmit());
  await expect(page.locator("#console-owner-id-error")).toContainText("not in the tenant");
  expect(installs()).toEqual([]);

  app.setOwnerLookup({ state: "found", display_name: "Ops Lead" });
  await owner.fill("lead@example.com");
  await owner.blur();
  await expect(page.locator("#console-owner-id-status")).toHaveText("Found: Ops Lead");
  await expect(page.locator("#console-owner-id-error")).toBeHidden();
  await page.locator("#install-form").evaluate((form: HTMLFormElement) => form.requestSubmit());
  await expect.poll(installs).toEqual(["lead@example.com"]);
});

test("a managed identity is never suggested as the Console Owner", async ({ page }) => {
  const app = await fixture(page, { ...idle(), accounts: [{ ...account, user: "systemAssignedIdentity", is_managed_identity: true }] });
  await app.open();
  await expect(page.locator("#console-owner-id")).toHaveValue("");
  await expect(page.locator("#console-owner-id-help")).toContainText("VM managed identity");
});

test("short naming codes use compact fields, and side-by-side fields do not stretch", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  const app = await fixture(page);
  await app.open();
  await page.locator("#naming-disclosure > summary").click();
  await page.locator('input[name="naming-mode"][value="custom"]').check();
  const height = async (id: string) => (await page.locator(id).boundingBox())!.height;
  for (const id of ["#naming-workload", "#naming-delimiter"]) expect(await height(id)).toBe(32);
  await page.locator('input[name="network-access-mode"][value="private-backends"]').evaluate((el: HTMLInputElement) => el.click());
  await page.locator("#egress-mode").selectOption("existing");
  await expect(page.locator("#console-allowed-cidrs")).toBeVisible();
  expect(await height("#private-dns-mode")).toBe(await height("#console-allowed-cidrs"));
  const gap = async () => (await page.locator("#step2-whitelist-disclosure").boundingBox())!.y -
    await page.locator("#naming-disclosure").evaluate(el => el.getBoundingClientRect().bottom);
  expect(await gap()).toBeGreaterThanOrEqual(8);
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await height("#naming-workload")).toBe(44);
});

test("vnet cidr persists on blur and setup UI layout/validation stay consistent", async ({ page }) => {
  const baseState = {
    ...idle(),
    guided_profile: {
      ...guidedProfile,
      region: "koreacentral",
      vnet_cidr: "",
      network_access_mode: "public",
    },
  };
  const app = await fixture(page, baseState);
  await app.open();

  // 1. VNet CIDR must survive blur and subsequent status refreshes
  const cidrInput = page.locator("#vnet-cidr");
  await expect(cidrInput).toBeHidden();
  await page.locator("#vnet-disclosure > summary").click();
  await cidrInput.fill("10.20.0.0/24");
  await cidrInput.blur();
  await page.locator("#resource-group").click();
  await app.refresh();
  await expect(cidrInput).toHaveValue("10.20.0.0/24");
  await expect(page.locator("#vnet-mode-badge")).toHaveAttribute("data-mode", "custom");
  await expect(page.locator("#vnet-reset-btn")).toBeVisible();

  // Reset button clears custom CIDR cleanly
  await page.locator("#vnet-reset-btn").click();
  await expect(cidrInput).toHaveValue("");
  await expect(page.locator("#vnet-mode-badge")).toHaveAttribute("data-mode", "auto");

  // 2. Network isolation cards toggle .is-selected and inline-validate allowlist CIDRs
  const netCards = page.locator(".net-card");
  await expect(netCards.nth(0)).toHaveClass(/is-selected/);
  await netCards.nth(1).click();
  await expect(netCards.nth(0)).not.toHaveClass(/is-selected/);
  await expect(netCards.nth(1)).toHaveClass(/is-selected/);
  await expect(page.locator("#private-network-options")).toBeVisible();

  // The allowlist applies only to an existing installation that still has a public Console.
  const cidrsInput = page.locator("#console-allowed-cidrs");
  await expect(cidrsInput).toBeHidden();
  await expect(page.locator("#install")).toBeDisabled();
  await page.locator("#egress-mode").selectOption("existing");
  await cidrsInput.fill("not-a-cidr");
  await expect(cidrsInput).toHaveAttribute("aria-invalid", "true");
  await expect(page.locator("#private-net-error")).toBeVisible();
  await expect(page.locator("#install")).toBeDisabled();

  await cidrsInput.fill("203.0.113.0/24");
  await expect(cidrsInput).toHaveAttribute("aria-invalid", "false");
  await expect(page.locator("#private-net-error")).toBeHidden();
  await expect(page.locator("#install")).toBeEnabled();

  // 3. AKS + Private Backends rejects /25 inline
  await page.locator('label.seg-card:has(input[name="runtime-platform"][value="aks"])').click();
  await cidrInput.fill("10.20.0.0/25");
  await cidrInput.blur();
  await expect(cidrInput).toHaveValue("10.20.0.0/25");
  await expect(cidrInput).toHaveAttribute("aria-invalid", "true");
  await expect(page.locator("#vnet-error")).toBeVisible();
  await expect(page.locator("#install")).toBeDisabled();

  // Fix CIDR back to /24
  await cidrInput.fill("10.20.0.0/24");
  await cidrInput.blur();
  await expect(cidrInput).toHaveAttribute("aria-invalid", "false");
  await expect(page.locator("#install")).toBeEnabled();

  // 4. Always-on Lifecycle Hub keeps the network fields, hides naming, and preserves rg-fdai-hub-* across refresh
  await page.locator("#card-target-hub").click();
  await expect(page.locator("#vnet-name-field")).toBeVisible();
  await expect(page.locator("#vnet-cidr-field")).toBeVisible();
  await expect(page.locator("#network-access-field")).toBeVisible();
  await expect(page.locator("#org-prefix-card")).toBeHidden();
  await app.refresh();
  await expect(page.locator("#resource-group")).toHaveValue(/^rg-fdai-hub-/);

  // 5. Step 3 review-target-grid aligns .rt-rg, .rt-vnet, .rt-net cleanly on one 3-up row with zero overflow
  app.set({
    ...baseState,
    phase: "review",
    request_id: "req-grid-check",
    review: {
      ...exactReview(),
      target: {
        subscription_id: "00000000-0000-0000-0000-00000000a060",
        subscription_name: "Demo Sub",
        resource_group: "rg-fdai-aca-koreacentral",
        resource_group_mode: "auto",
        region: "koreacentral",
        runtime_platform: "container-apps",
        database_placement: "postgres-aca",
        edition: "lite-observe-alert",
        vnet_name: "vnet-fdai-aca-krc",
        vnet_cidr: "10.20.0.0/24",
        network_access_mode: "private-backends",
        egress_mode: "udr",
        egress_next_hop_ip: "10.9.0.4",
      },
    },
  });
  await app.refresh();
  await expect(page.locator("#launch-network")).toHaveText("10.20.0.0/24 · Hub route, no public IP");
  await expect(page.locator("#review-target-grid")).toBeHidden();
  await page.locator("#review-target-details > summary").click();
  await expect(page.locator("#review-target-grid")).toBeVisible();
  const geometry = await page.evaluate(() => {
    const rg = document.querySelector("#review-target-grid .rt-rg")?.getBoundingClientRect();
    const vnet = document.querySelector("#review-target-grid .rt-vnet")?.getBoundingClientRect();
    const net = document.querySelector("#review-target-grid .rt-net")?.getBoundingClientRect();
    const reg = document.querySelector("#review-target-grid .rt-region")?.getBoundingClientRect();
    const rt = document.querySelector("#review-target-grid .rt-runtime")?.getBoundingClientRect();
    const ed = document.querySelector("#review-target-grid .rt-edition")?.getBoundingClientRect();
    const overflowX = document.documentElement.scrollWidth - document.documentElement.clientWidth;
    return {
      row2TopDelta: rg && vnet && net ? Math.max(Math.abs(rg.top - vnet.top), Math.abs(rg.top - net.top)) : 999,
      row2WidthDelta: rg && vnet && net ? Math.max(Math.abs(rg.width - vnet.width), Math.abs(rg.width - net.width)) : 999,
      row3TopDelta: reg && rt && ed ? Math.max(Math.abs(reg.top - rt.top), Math.abs(reg.top - ed.top)) : 999,
      overflowX,
    };
  });
  expect(geometry.row2TopDelta).toBeLessThanOrEqual(2);
  expect(geometry.row2WidthDelta).toBeLessThanOrEqual(3);
  expect(geometry.row3TopDelta).toBeLessThanOrEqual(2);
  expect(geometry.overflowX).toBeLessThanOrEqual(1);
});

test("failed installation surfaces stage checkpoint and resumes in place without returning to Step 2", async ({ page }) => {
  const deployStages = [
    { id: "providers_rg", title: "Providers & Resource Group", title_ko: "리소스 공급자 및 리소스 그룹", desc: "Register providers", desc_ko: "공급자 등록" },
    { id: "acr_images", title: "ACR & Container Images", title_ko: "ACR 및 컨테이너 이미지 준비", desc: "Import images", desc_ko: "이미지 가져오기" },
    { id: "identities_rbac", title: "Managed Identities & RBAC", title_ko: "관리 ID 및 RBAC 권한 부여", desc: "Assign RBAC", desc_ko: "RBAC 부여" },
    { id: "database", title: "Database Provisioning", title_ko: "데이터베이스 프로비저닝", desc: "Provision DB", desc_ko: "DB 준비" },
    { id: "entra_app", title: "Entra ID Authentication", title_ko: "Entra ID 인증 앱 구성", desc: "Configure Entra", desc_ko: "Entra 구성" },
    { id: "runtime_infra", title: "Network & Runtime Infrastructure", title_ko: "네트워크 및 런타임 인프라", desc: "Provision runtime", desc_ko: "인프라 구성" },
    { id: "db_migrations", title: "Database Schema Migrations", title_ko: "데이터베이스 마이그레이션", desc: "Run migrations", desc_ko: "마이그레이션" },
    { id: "workloads_verify", title: "Workloads & Readiness Verification", title_ko: "워크로드 배포 및 정상 동작 검증", desc: "Verify console", desc_ko: "검증" },
  ];
  const stageTimings = [
    { id: "providers_rg", status: "completed", started_at: "2026-12-22T06:00:00Z", finished_at: "2026-12-22T06:00:10Z" },
    { id: "acr_images", status: "completed", started_at: "2026-12-22T06:00:10Z", finished_at: "2026-12-22T06:00:40Z" },
    { id: "identities_rbac", status: "failed", started_at: "2026-12-22T06:00:40Z", finished_at: "2026-12-22T06:00:50Z" },
    { id: "database", status: "pending", started_at: null, finished_at: null },
    { id: "entra_app", status: "pending", started_at: null, finished_at: null },
    { id: "runtime_infra", status: "pending", started_at: null, finished_at: null },
    { id: "db_migrations", status: "pending", started_at: null, finished_at: null },
    { id: "workloads_verify", status: "pending", started_at: null, finished_at: null },
  ];
  const failedState = {
    ...idle(),
    phase: "failed",
    request_id: "req-resume-1",
    action: "install",
    error_code: "executor_exit_1",
    message: "Bootstrap execution failed at stage 'Managed Identities & RBAC'.",
    telemetry: {
      operator_user: "admin@example.com",
      execute_live_enabled: true,
      region: "koreacentral",
      runtime_platform: "container-apps",
      deploy_stages: deployStages,
      resume_checkpoint: {
        can_resume_in_place: true,
        install_target: "console",
        resume_from_stage: "identities_rbac",
        resume_from_stage_title: "Managed Identities & RBAC",
        resume_from_stage_title_ko: "관리 ID 및 RBAC 권한 부여",
        completed_stages: ["providers_rg", "acr_images"],
        completed_count: 2,
        total_stages: 8,
        failed_stage: "identities_rbac",
        live_apply: true,
      },
    },
    execution: {
      job_id: "job-fail-1",
      request_id: "req-resume-1",
      review_id: "rev-resume-1",
      status: "failed",
      dry_run: false,
      install_target: "console",
      runtime_platform: "container-apps",
      database_placement: "postgres-aca",
      region: "koreacentral",
      resource_group: "rg-fdai-aca-krc",
      started_at: "2026-12-22T06:00:00Z",
      finished_at: "2026-12-22T06:00:50Z",
      exit_code: 1,
      command_preview: "deploy-console-azure.sh --runtime aca",
      console_url: null,
      error_code: "executor_exit_1",
      log_tail: "ERROR: failed in identities_rbac",
      current_stage: "identities_rbac",
      completed_stages: ["providers_rg", "acr_images"],
      skipped_stages: [],
      failed_stage: "identities_rbac",
      resume_from_stage: null,
      stage_timings: stageTimings,
    },
  };

  const app = await fixture(page, failedState);
  await app.open();

  // English checkpoint summary and button label
  await expect(page.locator("#recovery-section")).toBeVisible();
  await expect(page.locator("#run-heading")).toHaveText("The installation stopped at stage 3");
  await expect(page.locator("#run-meta")).toHaveText("2 of 8 stages complete · 50s");
  await expect(page.locator("#resume-checkpoint-detail")).toHaveText("The 2 completed stages are only checked, then skipped.");
  await expect(page.locator("#resume")).toHaveText("Resume from stage 3");
  await expect(page.locator("#status-section")).toBeHidden();
  await expect(page.locator("#provision-stages li")).toHaveCount(8);
  await expect(page.locator("#provision-stages li").nth(0)).toHaveClass(/provision-stage--completed/);
  await expect(page.locator("#provision-stages li").nth(2)).toHaveClass(/provision-stage--failed/);

  // Korean localization
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#run-heading")).toHaveText("설치가 3단계에서 멈췄습니다");
  await expect(page.locator("#run-meta")).toHaveText("8단계 중 2단계 완료 · 50초");
  await expect(page.locator("#resume")).toHaveText("3단계부터 다시 시작");

  // Simulate in-place resume response keeping phase="working" on Step 3
  app.setAfterPost({
    ...failedState,
    phase: "working",
    action: "resume",
    error_code: null,
    execution: {
      ...failedState.execution,
      job_id: "job-resume-2",
      status: "running",
      failed_stage: null,
      resume_from_stage: "identities_rbac",
      skipped_stages: ["providers_rg", "acr_images"],
      stage_timings: stageTimings.map((t, i) =>
        i < 2 ? { ...t, status: "skipped" } : i === 2 ? { ...t, status: "active" } : t
      ),
    },
  });
  await page.locator("#resume").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({ action: "resume", payload: {} });
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "3");
  await expect(page.locator("#provision-stages li").nth(0)).toHaveClass(/provision-stage--skipped/);
  await expect(page.locator("#provision-stages li").nth(2)).toHaveClass(/provision-stage--active/);
});

test("an Entra handoff takes the App ID on the paused card and keeps the checkpoint", async ({ page }) => {
  const APP_ID = "44444444-4444-4444-4444-444444444444";
  const paused = {
    ...idle(),
    phase: "failed",
    request_id: "req-entra-1",
    action: "install",
    error_code: "entra_app_permission_denied",
    message: "Admin handoff required (entra_app_permission_denied at stage 'Entra ID Authentication'): Ask an administrator.",
    telemetry: { resume_checkpoint: { can_resume_in_place: true, resume_from_stage: "entra_app", completed_count: 4, total_stages: 8 } },
    last_failure_diagnosis: {
      category: "entra_app_permission_denied",
      is_handoff: true,
      retryable: false,
      remediation: "Run the commands.",
      handoff_commands: "az ad app create --display-name console",
    },
  };
  const app = await fixture(page, paused);
  await app.open();
  const field = page.locator("#recovery-entra-app-id");
  await expect(field).toBeVisible();

  await field.fill("not-an-id");
  await expect(page.locator("#resume")).toBeHidden();
  await page.locator("#verify-handoff-btn").click();
  await expect(page.locator("#recovery-entra-app-id-error")).toBeVisible();
  await expect(field).toBeFocused();
  expect(app.posts).toHaveLength(0);

  // A failed check keeps the installation waiting and offers to continue without it.
  const checked = (verified: boolean) => ({ ...paused, handoff_verification: { verified, summary: verified ? "Ready." : "Not found yet.", summary_ko: "x",
    items: [{ label: "Entra app", verified, required: true }] } });
  app.setAfterPost(checked(false));
  await field.fill(APP_ID);
  await page.locator("#verify-handoff-btn").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({ action: "verify_handoff", payload: { console_entra_app_id: APP_ID } });
  await expect(page.locator("#recovery-entra-app-id-error")).toBeHidden();
  await expect(page.locator("#handoff-verify-list li")).toHaveText(["○ Entra apprequired"]);
  await expect(page.locator("#resume")).toHaveText("Continue without the check");

  // A passed check continues the installation without another click.
  app.setAfterPost(checked(true));
  await page.locator("#verify-handoff-btn").click();
  await expect.poll(() => app.posts.length).toBe(3);
  expect(app.posts[2].body).toEqual({ action: "resume", payload: { console_entra_app_id: APP_ID } });
});

test("UAMI vs User Entra ID cards, live progress indicators, and read-only step inspection while working", async ({ page }) => {
  const uamiAccount = {
    id: "00000000-0000-0000-0000-000000000099",
    name: "ME-MngEnv-Test",
    tenant_id: "11111111-1111-1111-1111-111111111111",
    user: "userAssignedIdentity",
    is_managed_identity: true,
    assigned_identity_info: "MSI@50342",
    state: "Enabled",
  };
  const stageTimings = [
    { id: "providers_rg", index: 1, title: "Providers & Resource Group", title_ko: "리소스 공급자 및 리소스 그룹", status: "completed", start_time: "20:00:00", end_time: "20:00:20", duration: "20s" },
    { id: "acr_images", index: 2, title: "ACR & Container Images", title_ko: "ACR 및 컨테이너 이미지 준비", status: "completed", start_time: "20:00:20", end_time: "20:02:00", duration: "1m 40s" },
    { id: "identities_rbac", index: 3, title: "Managed Identities & RBAC", title_ko: "관리 ID 및 RBAC 권한 부여", status: "completed", start_time: "20:02:00", end_time: "20:02:30", duration: "30s" },
    { id: "database", index: 4, title: "Database Provisioning", title_ko: "데이터베이스 프로비저닝", status: "completed", start_time: "20:02:30", end_time: "20:04:00", duration: "1m 30s" },
    { id: "entra_app", index: 5, title: "Entra ID Authentication", title_ko: "Entra ID 인증 앱 구성", status: "completed", start_time: "20:04:00", end_time: "20:04:20", duration: "20s" },
    { id: "runtime_infra", index: 6, title: "Network & Runtime Infrastructure", title_ko: "네트워크 및 런타임 인프라", status: "active", start_time: "20:04:20", end_time: null, duration: null },
    { id: "db_migrations", index: 7, title: "Database Schema Migrations", title_ko: "데이터베이스 마이그레이션", status: "pending", start_time: null, end_time: null, duration: null },
    { id: "workloads_verify", index: 8, title: "Workloads & Readiness Verification", title_ko: "워크로드 배포 및 정상 동작 검증", status: "pending", start_time: null, end_time: null, duration: null },
  ];
  const deployStages = stageTimings.map((t) => ({
    id: t.id,
    title: t.title,
    title_ko: t.title_ko,
    desc: t.title,
    desc_ko: t.title_ko,
  }));
  const app = await fixture(page, {
    ...idle(),
    accounts: [],
    guided_profile: { ...idle().guided_profile, default_lang: "ko" },
  });
  await app.open();

  // Step 1: FDAI branding + explicit User Entra ID vs VM UAMI mode cards
  await expect(page.getByRole("heading", { name: "FDAI 설치 마법사" })).toBeVisible();
  await expect(page.locator("#card-auth-user")).toHaveClass(/is-selected/);
  await expect(page.locator("#uami-guidance-box")).toBeHidden();
  await page.locator("#card-auth-uami").click();
  await expect(page.locator("#card-auth-uami")).toHaveClass(/is-selected/);
  await expect(page.locator("#uami-guidance-box")).toBeVisible();
  await expect(page.locator("#managed-identity-id")).toBeVisible();
  await expect(page.locator("#login")).toHaveText("VM 관리 ID(UAMI)로 연결");

  // Transition to active deployment running at stage 6/8 via UAMI
  app.set({
    ...idle(),
    phase: "working",
    request_id: "req-live-uami",
    action: "install",
    accounts: [uamiAccount],
    guided_profile: { ...idle().guided_profile, default_lang: "ko" },
    message: "[6/8] Network & Runtime Infrastructure (job-live-1)",
    telemetry: {
      operator_user: "userAssignedIdentity",
      is_managed_identity: true,
      azure_account_type: "managed_identity",
      execute_live_enabled: true,
      region: "koreacentral",
      runtime_platform: "container-apps",
      total_duration: "4m 20s",
      deploy_stages: deployStages,
      permissions: {
        verified: false,
        probed: true,
        split_privilege_mode: true,
        subscription_role: "verified",
        rbac_delegation: "verified",
        entra_directory: "handoff_required",
        policy_and_providers: "verified",
        registered_providers: 12,
        total_providers: 12,
        detail_ko: "분리 권한(협업 설치) 모드 감지됨: 설치 중 Entra CLI 1회 실행이 필요합니다",
      },
      stage_timings: stageTimings,
    },
    execution: {
      job_id: "job-live-1",
      request_id: "req-live-uami",
      review_id: "rev-live-1",
      status: "running",
      dry_run: false,
      install_target: "console",
      runtime_platform: "container-apps",
      database_placement: "postgres-aca",
      region: "koreacentral",
      resource_group: "rg-fdai-aca-krc",
      current_stage: "runtime_infra",
      completed_stages: ["providers_rg", "acr_images", "identities_rbac", "database", "entra_app"],
      skipped_stages: [],
      failed_stage: null,
      stage_timings: stageTimings,
    },
  });
  await page.locator("#refresh").click();

  // Friendly UAMI identity pill ("MI" avatar, never raw "userAssignedIdentity" / "US")
  await expect(page.locator("#operator-user")).toHaveText("VM 관리 ID (UAMI)");
  await expect(page.locator("#operator-avatar")).toHaveText("MI");

  // Live in-progress cues: no leftover skeleton, heartbeat and one meter cell per stage
  await expect(page.locator("#skeleton")).toBeHidden();
  await expect(page.locator("#live-heartbeat")).toHaveText(/방금 갱신|초 전 갱신/);
  await expect(page.locator("#provision-meter")).toHaveAttribute("aria-valuenow", "5");
  await expect(page.locator("#provision-meter i[data-state=done]")).toHaveCount(5);
  await expect(page.locator("#provision-meter i[data-state=now]")).toHaveCount(1);
  await expect(page.locator("#status-section")).toBeHidden();

  // Step count arithmetic matches total (5 + 1 + 2 = 8), and the list has every stage once
  await expect(page.locator("#stages-summary")).toHaveText("전체 8단계 중 5단계 완료 · 1단계 진행 중 · 2단계 남음");
  await expect(page.locator("#provision-stages > li")).toHaveCount(8);
  await expect(page.locator(".provision-stage--active")).toContainText("네트워크 및 런타임 인프라");

  // Permission banner updates dynamically once Identity/DB/Entra stages completed
  await expect(page.locator("#perm-heading")).toContainText("권한 · Entra 단계 완료됨");
  await expect(page.locator("#perm-summary-text")).not.toContainText("userAssignedIdentity");
  await expect(page.locator("#perm-summary-text")).toContainText("권한·DB·Entra 단계가 완료되어");

  // Read-only Step 1/2 inspection during active deployment + return to live progress
  await page.locator("#wizard-prev-btn").click();
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(page.locator("#working-readonly-banner")).toBeVisible();
  await expect(page.locator("#install")).toBeHidden();
  await page.locator("#working-return-btn").click();
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "3");
  await expect(page.locator("#working-readonly-banner")).toBeHidden();
});

/** A finished installation that allowed one address range, and the empty setup that follows a reset. */
function finishedWithRange() {
  const ready = {
    ...idle(), phase: "ready", request_id: "req-done-1", deployment_ready: true, console_url: "https://old-console.example.invalid/",
    guided_profile: { ...guidedProfile, network_access_mode: "private-backends", console_allowed_cidrs: "203.0.113.10/32" },
  };
  return { ready, cleared: { ...idle(), guided_profile: { ...guidedProfile, network_access_mode: "private-backends" } } };
}

/** Holds the answers of one endpoint until `release`, and tells when a request is waiting. */
async function hold(page: Page, pattern: string, answer: () => Record<string, unknown>) {
  let release!: () => void;
  let arrived!: () => void;
  const released = new Promise<void>(done => { release = done; });
  const waiting = new Promise<void>(done => { arrived = done; });
  await page.route(pattern, async route => {
    const json = answer();
    arrived();
    await released;
    await route.fulfill({ json });
  });
  return { release, waiting };
}

test("a late answer during a reset does not bring back the allowed range of the previous environment", async ({ page }) => {
  const { ready, cleared } = finishedWithRange();
  const app = await fixture(page, ready);
  const options = await hold(page, "**/setup/api/observe-options*", () => noObserveOptions);
  const reset = await hold(page, "**/setup/api/actions", () => { app.set(cleared); return { authenticated: true }; });
  await app.open();
  await page.locator("#step-2 .step-trigger").click();
  await options.waiting;
  const range = page.locator("#console-allowed-cidrs");
  await expect(range).toHaveValue("203.0.113.10/32");
  await page.locator("#step-4 .step-trigger").click();
  await page.locator("#ready-new-install").click();
  await reset.waiting;
  await expect(range).toHaveValue("");
  const answered = page.waitForResponse(/observe-options/);
  options.release();
  await (await answered).finished();
  await page.evaluate(() => new Promise(done => setTimeout(done, 100)));
  await expect(range).toHaveValue("");
  reset.release();
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(range).toHaveValue("");
});

test("a status answer from before a reset neither undoes it nor hides its result", async ({ page }) => {
  const { ready, cleared } = finishedWithRange();
  const app = await fixture(page, ready);
  await app.open();
  await expect(page.locator("#ready-new-install")).toBeEnabled();
  const before = await hold(page, "**/setup/api/status", () => ready);
  await page.locator("#refresh").click();
  await before.waiting;
  await page.unroute("**/setup/api/status");
  const posted = page.waitForResponse(/setup\/api\/actions/);
  app.set(cleared);
  await page.locator("#ready-new-install").click();
  await (await posted).finished();
  before.release();
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(page.locator("#console-allowed-cidrs")).toHaveValue("");
});

test("reinstalling after a completed deployment works from Step 2, ready CTA (console & hub), and ?fresh=1", async ({ page }) => {
  const readyState = {
    ...idle(),
    phase: "ready",
    request_id: "req-done-1",
    deployment_ready: true,
    console_url: "https://old-console.example.invalid/",
    guided_profile: {
      ...guidedProfile,
      install_target: "lifecycle-hub",
      region: "koreacentral",
      resource_group: "rg-fdai-hub-old",
      resource_group_mode: "custom",
      console_allowed_cidrs: "203.0.113.10/32",
    },
  };
  const app = await fixture(page, readyState);
  await app.open();

  // 1. Even for an Always-on Lifecycle Hub completion, "Install Another Environment" is visible.
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "4");
  await expect(page.locator("#console-ready-handoff")).toBeHidden();
  await expect(page.locator("#ready-new-install")).toBeVisible();
  await expect(page.locator("#ready-new-install")).toBeEnabled();

  // 2. Navigating directly to Step 2 while `phase === "ready"` keeps form controls & #install enabled,
  //    allows switching region + target back to Console, and submits a new install plan.
  await page.locator('#step-2 .step-trigger').click();
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(page.locator("#configuration-fields")).toBeEnabled();
  await expect(page.locator("#install")).toBeEnabled();
  await page.locator("#card-target-console").click();
  await page.locator("#region").selectOption("japaneast");
  await expect(page.locator("#region")).toHaveValue("japaneast");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body.action).toBe("install");
  expect((app.posts[0].body.payload as Record<string, unknown>).install_target).toBe("console");
  expect((app.posts[0].body.payload as Record<string, unknown>).region).toBe("japaneast");

  // 3. Clicking #ready-new-install sends reset with clear_target: true and transitions to Step 2.
  await page.locator('#step-4 .step-trigger').click();
  await expect(page.locator("#ready-new-install")).toBeVisible();
  app.setAfterPost({
    ...idle(),
    guided_profile: { ...guidedProfile, install_target: "console", region: "koreacentral" },
  });
  await page.locator("#ready-new-install").click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].body).toEqual({ action: "reset", payload: { clear_target: true } });
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(page.locator("#configuration-fields")).toBeEnabled();
  await expect(page.locator("#console-allowed-cidrs")).toHaveValue("");
  await expect(page.locator("#card-target-console")).toHaveClass(/is-selected/);
  await expect(page.locator("#console-runtime-field")).toBeVisible();
  await expect(page.locator("#hub-entra-config-card")).toBeHidden();

  // 3b. Clicking #reset while `phase === "ready"` (Step 3 recovery box when console_url is absent)
  //     also sends `clear_target: true` and clears stale target inputs.
  app.set({ ...readyState, console_url: null });
  await page.locator("#refresh").click();
  await page.locator('#step-3 .step-trigger').click();
  await page.locator("#recovery-section > summary").click();
  await expect(page.locator("#reset")).toBeVisible();
  await expect(page.locator("#reset")).toBeEnabled();
  app.setAfterPost({
    ...idle(),
    guided_profile: { ...guidedProfile, install_target: "console", region: "koreacentral" },
  });
  await page.locator("#reset").click();
  await expect.poll(() => app.posts.length).toBe(3);
  expect(app.posts[2].body).toEqual({ action: "reset", payload: { clear_target: true } });
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(page.locator("#console-allowed-cidrs")).toHaveValue("");

  // 4. Opening /setup?fresh=1&runtime=aks&database=managed&region=japaneast when server is `ready`
  //    auto-resets into Step 2 while preserving the requested launch defaults.
  let freshResetSeen = false;
  await page.unroute("**/*");
  await page.route("**/*", async route => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.pathname === "/setup/api/naming/availability") {
      return route.fulfill({ json: { names: [] } });
    }
    if (url.pathname === "/setup/api/naming/preview") {
      return route.fulfill({ json: { valid: true, invalid_count: 0, planned_resources: [], fixed_resources: [] } });
    }
    if (url.pathname === "/setup/api/releases") {
      return route.fulfill({ json: { releases: [] } });
    }
    if (url.pathname === "/setup/api/observe-options") {
      return route.fulfill({ json: noObserveOptions });
    }
    if (url.pathname === "/setup/api/preflight") {
      return route.fulfill({ json: { schema_version: "fdai.bootstrap-preflight.v1", toolchain: {}, checks: [] } });
    }
    if (url.pathname === "/setup/api/logs") {
      return route.fulfill({ json: { entries: [] } });
    }
    if (request.method() === "POST" && url.pathname === "/setup/api/actions") {
      const body = request.postDataJSON();
      if (body.action === "reset") {
        freshResetSeen = true;
      }
      return route.fulfill({ json: idle() });
    }
    if (url.pathname === "/setup/api/status") {
      return route.fulfill({
        json: freshResetSeen
          ? { ...idle(), guided_profile: { ...guidedProfile, install_target: "console", region: "koreacentral" } }
          : readyState,
      });
    }
    if (url.pathname === "/setup/api/console-access") return route.fulfill({ json: { state: "not_ready" } });
    if (url.pathname === "/setup/console-probe") return route.fulfill({ status: 404, body: "" });
    if (url.pathname.startsWith("/brand/")) {
      return route.fulfill({ status: 204, body: "" });
    }
    const file = url.pathname === "/setup" || url.pathname === "/setup/" ? "index.html" : url.pathname.split("/").pop();
    return route.fulfill({
      body: await readFile(resolve(assets, file!)),
      contentType: file!.endsWith(".js") ? "text/javascript" : file!.endsWith(".css") ? "text/css" : "text/html",
    });
  });
  await page.goto(`${origin}/setup?fresh=1&runtime=aks&database=managed&region=japaneast`);
  await expect.poll(() => freshResetSeen).toBe(true);
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(page.locator("#configuration-fields")).toBeEnabled();
  await expect(page.locator('input[name="runtime-platform"][value="aks"]')).toBeChecked();
  await expect(page.locator('input[name="database-mode"][value="managed"]')).toBeChecked();
  await expect(page.locator("#region")).toHaveValue("japaneast");
  // One-shot `fresh=1` must be stripped from standalone URL so a later browser reload
  // after completing the new install never wipes Step 4.
  const strippedSearch = await page.evaluate(() => window.location.search);
  expect(strippedSearch).not.toContain("fresh=1");
  expect(strippedSearch).toContain("region=japaneast");

  // 5. Verified dry-run (`phase: "unverified"`, `execution.dry_run: true`):
  //    (a) deploying after it asks for the same plan again and never sends an empty RG
  //    (b) opening /setup?fresh=1 also resets a finished dry-run cleanly into Step 2.
  const dryRunCustomRgState = {
    ...idle(),
    phase: "unverified",
    request_id: "req-dryrun-1",
    deployment_ready: false,
    message: "Dry-run plan verified (container-apps + postgres-aca in koreacentral).",
    telemetry: { ...idle().telemetry, execute_live_enabled: true },
    execution: {
      job_id: "job-dry-1",
      status: "succeeded",
      dry_run: true,
      runtime_platform: "container-apps",
      database_placement: "postgres-aca",
      region: "koreacentral",
      resource_group: "rg-corp-custom-prod",
    },
    guided_profile: {
      ...guidedProfile,
      install_target: "console",
      region: "koreacentral",
      resource_group: "rg-corp-custom-prod",
      resource_group_mode: "custom",
    },
  };
  const dryRunActions: Array<Record<string, unknown>> = [];
  let dryRunFreshResetSeen = false;
  await page.unroute("**/*");
  await page.route("**/*", async route => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.pathname === "/setup/api/naming/availability") {
      return route.fulfill({ json: { names: [] } });
    }
    if (url.pathname === "/setup/api/naming/preview") {
      return route.fulfill({ json: { valid: true, invalid_count: 0, planned_resources: [], fixed_resources: [] } });
    }
    if (url.pathname === "/setup/api/releases") {
      return route.fulfill({ json: { releases: [] } });
    }
    if (url.pathname === "/setup/api/observe-options") {
      return route.fulfill({ json: noObserveOptions });
    }
    if (url.pathname === "/setup/api/preflight") {
      return route.fulfill({ json: { schema_version: "fdai.bootstrap-preflight.v1", toolchain: {}, checks: [] } });
    }
    if (url.pathname === "/setup/api/logs") {
      return route.fulfill({ json: { entries: [] } });
    }
    if (request.method() === "POST" && url.pathname === "/setup/api/actions") {
      const body = request.postDataJSON();
      dryRunActions.push(body);
      if (body.action === "reset") {
        dryRunFreshResetSeen = true;
      }
      return route.fulfill({ json: idle() });
    }
    if (url.pathname === "/setup/api/status") {
      return route.fulfill({ json: dryRunFreshResetSeen ? idle() : dryRunCustomRgState });
    }
    if (url.pathname === "/setup/api/console-access") return route.fulfill({ json: { state: "not_ready" } });
    if (url.pathname === "/setup/console-probe") return route.fulfill({ status: 404, body: "" });
    if (url.pathname.startsWith("/brand/")) {
      return route.fulfill({ status: 204, body: "" });
    }
    const file = url.pathname === "/setup" || url.pathname === "/setup/" ? "index.html" : url.pathname.split("/").pop();
    return route.fulfill({
      body: await readFile(resolve(assets, file!)),
      contentType: file!.endsWith(".js") ? "text/javascript" : file!.endsWith(".css") ? "text/css" : "text/html",
    });
  });
  await page.goto(`${origin}/setup`);
  await expect(page.locator("#deploy-open")).toBeVisible();
  await page.locator("#deploy-open").click();
  await expect.poll(() => dryRunActions.length).toBe(1);
  expect(dryRunActions[0]).toEqual({ action: "install", payload: {} });

  await page.goto(`${origin}/setup?fresh=1&region=eastus`);
  await expect.poll(() => dryRunFreshResetSeen).toBe(true);
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(page.locator("#region")).toHaveValue("eastus");
});

const hubVnetId = "/subscriptions/22222222-2222-2222-2222-222222222222/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub";
const udr = { egress_mode: "udr", hub_vnet_id: hubVnetId, egress_next_hop_ip: "10.9.0.4" };

test("private network setup needs an outbound path and sends only the fields of the selected path", async ({ page }) => {
  const checks = [
    { id: "network:hub-vnet", label: "Hub VNet", label_ko: "허브 VNet", status: "pass", detail: "Found." },
    { id: "network:next-hop", label: "Next hop", label_ko: "다음 홉", status: "unverified", detail: "Cannot read it." },
  ];
  const app = await fixture(page, idle(), { schema_version: "fdai.bootstrap-preflight.v1", toolchain: {}, checks });
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await expect(page.locator("#install")).toBeDisabled();
  await expect(page.locator("#private-net-error")).toHaveText("Choose an outbound path for the private network.");
  await expect(page.locator("#hub-vnet-id-field")).toBeHidden();

  await page.locator("#egress-mode").selectOption("udr");
  await page.locator("#hub-vnet-id").fill(hubVnetId);
  await page.locator("#egress-next-hop-ip").fill("20.1.2.3");
  await expect(page.locator("#egress-next-hop-ip")).toHaveAttribute("aria-invalid", "true");
  await expect(page.locator("#check-network")).toBeDisabled();
  await page.locator("#egress-next-hop-ip").fill("10.9.0.4");
  await expect(page.locator("#install")).toBeEnabled();
  await expect(page.locator("#network-check-list li")).toHaveCount(0);

  const names = {
    fdai_peering_name: await page.locator("#fdai-peering-name").inputValue(),
    hub_peering_name: await page.locator("#hub-peering-name").inputValue(),
  };
  app.setAfterPost({ ...idle(), guided_profile: { ...guidedProfile, network_access_mode: "private-backends", ...udr, ...names } });
  await page.locator("#check-network").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({ action: "configure", payload: { network_access_mode: "private-backends", ...udr, ...names } });
  await expect(page.locator("#network-check-list li")).toHaveText([/Hub VNet · Passed/, /Next hop · Not verified/]);
  await expect(page.locator("#check-network")).toHaveText("Check again");
  await expect(page.locator("#check-network")).toHaveClass(/secondary/);
  // An edited value no longer matches the checked one.
  await page.locator("#egress-next-hop-ip").fill("10.9.0.5");
  await expect(page.locator("#network-check-list li")).toHaveCount(0);

  await page.locator("#egress-mode").selectOption("nat");
  await expect(page.locator("#egress-next-hop-field")).toBeHidden();
  await expect(page.locator("#hub-vnet-id-label")).toHaveText("Hub VNet resource ID (optional)");
  await page.locator("#hub-vnet-id").fill("");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].body).toMatchObject({
    action: "install",
    payload: { network_access_mode: "private-backends", egress_mode: "nat", hub_vnet_id: "", egress_next_hop_ip: "", console_allowed_cidrs: "" },
  });
});

test("a running hub check shows its results and commands as they arrive", async ({ page }) => {
  const row = (id: string, label: string, status: string, detail: string) => ({ id: `network:${id}`, label, label_ko: label, status, detail, detail_ko: detail });
  const hub = row("hub-vnet", "Hub VNet", "pass", "Found.");
  const range = row("address-range", "VNet address range", "warn", "The installation assigns a free /24 automatically: now 10.42.0.0/24.");
  const app = await fixture(page, idle());
  await app.open();
  let finish = () => {};
  const finished = new Promise<void>(done => { finish = done; });
  await page.route("**/setup/api/preflight?refresh=network", async route => {
    await finished;
    await route.fulfill({ json: { schema_version: "fdai.bootstrap-preflight.v1", toolchain: {}, checks: [hub, range] } });
  });
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  await page.locator("#hub-vnet-id").fill(hubVnetId);
  await page.locator("#egress-next-hop-ip").fill("10.9.0.4");
  const button = page.locator("#check-network");
  await expect(button).not.toHaveClass(/secondary/);
  const names = { fdai_peering_name: await page.locator("#fdai-peering-name").inputValue(), hub_peering_name: await page.locator("#hub-peering-name").inputValue() };
  const state = (check: Record<string, unknown>) => ({
    ...idle(), guided_profile: { ...guidedProfile, network_access_mode: "private-backends", ...udr, ...names }, network_test: { check },
  });
  const commands = ["az network vnet show --ids hub", "az network lb list"];
  app.setAfterPost(state({ running: true, commands: commands.slice(0, 1), checks: [hub] }));
  await button.click();
  await expect(button).toHaveText("Checking...");
  await expect(page.locator("#network-check-now")).toHaveText(/Reading the hub and Azure · \d+s · 1 result/);
  await expect(page.locator("#network-check-list li")).toHaveText([/Hub VNet · Passed/]);
  await expect(page.locator("#network-check-commands-text")).toBeVisible();
  await expect(page.locator("#network-check-commands-text")).toHaveText("$ az network vnet show --ids hub");

  app.set(state({ running: false, commands, checks: [hub, range] }));
  finish();
  await expect(button).toHaveText("Check again");
  await expect(page.locator("#network-check-live")).toBeHidden();
  await expect(page.locator("#network-check-list li")).toHaveText([/Hub VNet · Passed/, /VNet address range · Warning.*automatically/]);
  await expect(page.locator("#network-check-commands-title")).toHaveText("Commands that the Hub ran (2, read-only)");
  await expect(page.locator("#network-check-commands-text")).toBeHidden();
  await page.locator("#network-check-commands-title").click();
  await expect(page.locator("#network-check-commands-text")).toContainText("$ az network lb list");
  // The commands belong to the checked values.
  await page.locator("#egress-next-hop-ip").fill("10.9.0.5");
  await expect(page.locator("#network-check-commands")).toBeHidden();
  await expect(button).toHaveText("Check hub connection");
});

test("the hub connection check is sent with the names that the operator entered", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  await page.locator("#hub-vnet-id").fill(hubVnetId);
  await page.locator("#egress-next-hop-ip").fill("10.9.0.4");
  await page.locator("#preset-org").click();
  await page.locator("#naming-org").fill("demo9");
  await page.locator("#naming-env").fill("prod");
  await expect(page.locator("#resource-group")).toHaveValue("demo9-fdai-rg-prod");
  await page.locator("#check-network").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({
    action: "configure",
    payload: { runtime_platform: "container-apps", naming: { org_code: "demo9", env_code: "prod" }, ...udr },
  });
});

test("abbreviations in the naming card produce an organization's names without manual edits", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await expect(page.locator("#naming-abbr")).toBeHidden();
  await page.locator("#preset-org").click();
  await page.locator("#naming-org").fill("acme");
  await expect(page.locator("#naming-abbr")).toBeVisible();
  for (const [id, code] of [["#tc-subnet", "sbn"], ["#tc-pe", "pe"], ["#tc-psc", "ps"], ["#tc-storage", "sa"]]) await page.locator(id).fill(code);
  await page.locator("#naming-disclosure > summary").click();
  const name = (key: string) => page.locator(`#naming-preview-body input[data-resource-key="${key}"]`);
  for (const [key, value] of [
    ["subnet_aca", "acme-fdai-sbn-app-pri"], ["subnet_pe", "acme-fdai-sbn-pe-pri"], ["subnet_probe", "acme-fdai-sbn-probe-pri"], ["pe_acr", "acme-fdai-pe-acr"], ["pe_key_vault", "acme-fdai-pe-kv"],
    ["pe_file", "acme-fdai-pe-file"], ["pe_acr_psc", "acme-fdai-ps-acr"], ["pe_key_vault_psc", "acme-fdai-ps-kv"], ["pe_file_psc", "acme-fdai-ps-file"],
    ["storage_account", "acmefdaisa"],
  ]) await expect(name(key)).toHaveValue(value);
  await expect(page.locator("#naming-reset-overrides")).toBeHidden();
  await page.locator("#open-naming-abbr-btn").click();
  await expect(page.locator("#tc-acr")).toBeVisible();
});

test("the values of the custom rules return after the CAF default was selected", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await page.locator("#preset-org").click();
  // The system code alone is already a custom rule.
  await page.locator("#naming-system").fill("ops");
  await expect(page.locator("#preset-org")).toHaveClass(/is-active/);
  await page.locator("#naming-org").fill("acme");
  await page.locator("#naming-env").fill("stg");
  await page.locator("#tc-storage").fill("sa");
  await page.locator("#resource-group").fill("rg-acme-shared");
  await page.locator("#naming-disclosure > summary").click();
  const vault = page.locator('#naming-preview-body input[data-resource-key="key_vault"]');
  await vault.fill("acme-ops-kv-one");
  await vault.blur();

  const custom = async () => {
    for (const [id, value] of [["org", "acme"], ["system", "ops"], ["env", "stg"]]) await expect(page.locator(`#naming-${id}`)).toHaveValue(value);
    await expect(page.locator("#tc-storage")).toHaveValue("sa");
    await expect(page.locator("#resource-group")).toHaveValue("rg-acme-shared");
    await expect(vault).toHaveValue("acme-ops-kv-one");
  };
  const caf = async () => {
    await expect(page.locator("#preset-caf")).toHaveClass(/is-active/);
    await expect(page.locator("#naming-org")).toHaveValue("");
    await expect(page.locator("#naming-system")).toHaveValue("fdai");
    await expect(page.locator("#resource-group")).toHaveValue(/^rg-fdai-/);
    await expect(vault).toHaveValue(/^kv-fdai-/);
  };
  await custom();
  await page.locator("#preset-caf").click();
  await caf();
  await page.locator("#preset-caf").click();
  await page.locator("#preset-org").click();
  await custom();

  // The mode buttons in the details do the same, and a template keeps its text.
  await page.locator("#preset-template").click();
  await page.locator("#tpl-default").fill("{org}-{type}-{system}-{env}");
  await page.locator("#preset-org").click();
  await expect(page.locator("#tpl-default")).toHaveValue("");
  await custom();
  await page.locator("#preset-template").click();
  await expect(page.locator("#tpl-default")).toHaveValue("{org}-{type}-{system}-{env}");
  await page.locator('input[name="naming-mode"][value="caf"]').check();
  await caf();
  await page.locator('input[name="naming-mode"][value="custom"]').check();
  await custom();
  await expect(page.locator("#preset-template")).toHaveClass(/is-active/);
  await expect(page.locator("#tpl-default")).toHaveValue("{org}-{type}-{system}-{env}");
});

test("names of the last plan are shown, sent again, and can be forgotten", async ({ page }) => {
  const defaults = idle();
  const profile = defaults.guided_profile as Record<string, unknown>;
  const saved = {
    ...defaults,
    guided_profile: {
      ...profile, names_restored: true, region: "japaneast", vnet_name: "vnet-acme-shared", vnet_name_mode: "custom",
      naming: { mode: "custom", org_code: "acme", system_code: "ops", env_code: "stg", type_codes: { subnet: "sbn" }, templates: {}, overrides: {} },
    },
  };
  const app = await fixture(page, saved);
  await app.open();
  await expect(page.locator("#names-restored")).toContainText("your last plan");
  await expect(page.locator("#naming-org")).toHaveValue("acme");
  await expect(page.locator("#tc-subnet")).toHaveValue("sbn");
  await expect(page.locator("#region")).toHaveValue("japaneast");
  await expect(page.locator("#vnet-name")).toHaveValue("vnet-acme-shared");
  await expect(page.locator('#naming-preview-body input[data-resource-key="vnet"]')).toHaveValue("vnet-acme-shared");
  await expect(page.locator("#naming-disclosure")).not.toHaveAttribute("open", "");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({
    action: "install",
    payload: { region: "japaneast", vnet_name: "vnet-acme-shared", naming: { org_code: "acme", system_code: "ops", env_code: "stg", type_codes: { subnet: "sbn" } } },
  });

  app.set(saved);
  await app.refresh();
  app.set(defaults);
  await page.locator("#names-forget").click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].body).toEqual({ action: "forget_names", payload: {} });
  await app.refresh();
  await expect(page.locator("#names-restored")).toBeHidden();
  await expect(page.locator("#naming-org")).toHaveValue("");
  await expect(page.locator("#region")).toHaveValue("westus3");
  await page.locator("#preset-org").click();
  await expect(page.locator("#naming-org")).toHaveValue("");
});

test("the always-on Hub takes no name of the FDAI plan, and each target keeps its own", async ({ page }) => {
  const base = idle();
  const naming = { mode: "custom", org_code: "acme", system_code: "ops", type_codes: {}, templates: {}, overrides: {} };
  const app = await fixture(page, {
    ...base,
    guided_profile: {
      ...base.guided_profile, install_target: "console", region: "koreacentral", naming,
      resource_group: "rg-acme-fdai", resource_group_mode: "custom", vnet_name: "vnet-acme-fdai", vnet_name_mode: "custom",
      other_target_names: { resource_group: null, vnet_name: null, naming: { mode: "caf" } },
    },
  });
  await app.open();
  const group = page.locator("#resource-group");
  const vnet = page.locator("#vnet-name");
  await expect(group).toHaveValue("rg-acme-fdai");
  await expect(vnet).toHaveValue("vnet-acme-fdai");

  await page.locator("#card-target-hub").click();
  await expect(group).toHaveValue(/^rg-fdai-hub-krc/);
  await expect(vnet).toHaveValue("vnet-fdai-hub-krc");
  await group.fill("rg-ops-hub");

  await page.locator("#card-target-console").click();
  await expect(group).toHaveValue("rg-acme-fdai");
  await expect(vnet).toHaveValue("vnet-acme-fdai");
  await expect(page.locator("#naming-org")).toHaveValue("acme");

  await page.locator("#card-target-hub").click();
  await expect(group).toHaveValue("rg-ops-hub");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body.payload).toMatchObject({ install_target: "lifecycle-hub", resource_group: "rg-ops-hub", vnet_name: "" });
  expect(app.posts[0].body.payload).not.toHaveProperty("naming");

  // After the Hub plan, the names of FDAI are the ones of the other target.
  app.set({
    ...base,
    guided_profile: {
      ...base.guided_profile, install_target: "lifecycle-hub", region: "koreacentral", naming: { mode: "caf" },
      resource_group: "rg-ops-hub", resource_group_mode: "custom", vnet_name: null, vnet_name_mode: "auto",
      other_target_names: { resource_group: "rg-acme-fdai", vnet_name: "vnet-acme-fdai", naming },
    },
  });
  await page.reload();
  await expect(group).toHaveValue("rg-ops-hub");
  await expect(vnet).toHaveValue("vnet-fdai-hub-krc");
  await page.locator("#card-target-console").click();
  await expect(group).toHaveValue("rg-acme-fdai");
  await expect(vnet).toHaveValue("vnet-acme-fdai");
  await expect(page.locator("#naming-org")).toHaveValue("acme");
});

test("a name that is reset stays reset for its own target", async ({ page }) => {
  const base = idle();
  const app = await fixture(page, {
    ...base,
    guided_profile: {
      ...base.guided_profile, install_target: "lifecycle-hub", region: "koreacentral",
      resource_group: null, resource_group_mode: "auto", vnet_name: null, vnet_name_mode: "auto",
      other_target_names: { resource_group: "rg-acme-fdai", vnet_name: "vnet-acme-fdai", naming: { mode: "caf" } },
    },
  });
  await app.open();
  await page.locator("#card-target-console").click();
  await page.locator("#vnet-disclosure > summary").click();
  await page.locator("#rg-reset-btn").click();
  await page.locator("#vnet-reset-btn").click();
  const names = async () => {
    await expect(page.locator("#resource-group")).toHaveValue("rg-fdai-aca-koreacentral");
    await expect(page.locator("#vnet-name")).not.toHaveValue("vnet-acme-fdai");
  };
  await names();
  await app.refresh();
  await names();
  await page.locator("#card-target-hub").click();
  await page.locator("#card-target-console").click();
  await names();
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body.payload).toMatchObject({ install_target: "console", resource_group: "", vnet_name: "" });
});

test("the always-on Hub shows its image, and no edition, owner or release of the Console", async ({ page }) => {
  const app = await fixture(page);
  await app.open();
  const consoleOnly = ["#group-access", "#release-version-field", "#rail-edition-val"];
  await page.locator("#optional-fields-disclosure > summary").click();
  for (const id of consoleOnly) await expect(page.locator(id)).toBeVisible();
  await page.locator("#card-target-hub").click();
  for (const id of consoleOnly) await expect(page.locator(id)).toBeHidden();

  const target = { install_target: "lifecycle-hub", runtime_platform: "container-apps", database_placement: "postgres-aca", region: "koreacentral", resource_group: "rg-fdai-hub-krc" };
  const review = (hubImage: string | null) => ({
    ...idle(), phase: "review", request_id: "req-hub", guided_profile: { ...guidedProfile, install_target: "lifecycle-hub" },
    review: { ...exactReview(), target: { ...target, hub_image: hubImage }, planned_resources: [{ key: "key_vault", name: "kv-fdai-hub-krc", label: "Hub Key Vault", valid: true }] },
  });
  app.set(review(null));
  await app.open();
  await expect(page.locator("#launch-version")).toHaveText("Newest signed Hub image");
  await expect(page.locator("#review-target-resources")).toHaveText("Hub Key Vault");
  app.set(review(`reg.example.com/fdai-lifecycle-hub@sha256:${"a".repeat(64)}`));
  await app.open();
  await expect(page.locator("#launch-version")).toHaveText("fdai-lifecycle-hub@sha256:aaaaaaaaaaaa");
});

test("private endpoints are the default, and the plan button says what it waits for", async ({ page }) => {
  const app = await fixture(page, { ...idle(), guided_profile: { ...idle().guided_profile, network_access_mode: "private-backends" } });
  await app.open();
  await expect(page.locator('input[name="network-access-mode"][value="private-backends"]')).toBeChecked();
  const reason = page.locator("#install-reason");
  await expect(page.locator("#install")).toBeDisabled();
  await expect(reason).toHaveText("Choose an outbound path for the private network.");
  await reason.click();
  await expect(page.locator("#egress-mode")).toBeFocused();

  await page.locator("#egress-mode").selectOption("udr");
  await expect(reason).toHaveText("Select the hub VNet, or enter its resource ID.");
  await page.locator("#egress-mode").selectOption("nat");
  await expect(reason).toBeHidden();
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body.payload).toMatchObject({ network_access_mode: "private-backends", egress_mode: "nat" });
});

test("public access needs no outbound path", async ({ page }) => {
  const app = await fixture(page, { ...idle(), guided_profile: { ...idle().guided_profile, network_access_mode: "private-backends" } });
  await app.open();
  await page.locator('.net-card:has(input[value="public"])').click();
  await expect(page.locator("#install-reason")).toBeHidden();
  await expect(page.locator("#install")).toBeEnabled();
});

test("a global name that Azure refuses stops the plan at its field", async ({ page }) => {
  const app = await fixture(page, idle());
  const answer = (key: string, name: string, state: string, detail = "") => ({ key, name, state, detail, detail_ko: detail });
  app.setGlobalNames([
    answer("acr", "acmefdaicr", "shared", "The registry already exists in resource group rg-other."),
    answer("key_vault", "acme-fdai-kv", "taken", "Another Azure customer already uses this name."),
  ]);
  await app.open();
  await page.locator("#preset-org").click();
  await page.locator("#naming-org").fill("acme");
  const box = page.locator("#global-names");
  await expect(box).toContainText("Azure cannot create these names");
  await expect(box.locator("li")).toHaveCount(1);
  await expect(box).toContainText("acme-fdai-kv — Another Azure customer already uses this name.");
  expect(app.availabilityAsks.at(-1)).toMatchObject({ resource_group: "acme-fdai-rg", region: "westus3", names: { acr: "acmefdaicr", key_vault: "acme-fdai-kv" } });
  expect(Object.keys(app.availabilityAsks.at(-1)!.names as object)).not.toContain("ai_account");

  await page.locator("#install").click();
  const vault = page.locator('#naming-preview-body input[data-resource-key="key_vault"]');
  await expect(vault).toBeFocused();
  await expect(vault.locator("xpath=ancestor::tr")).toContainText("✕ In use");
  expect(app.posts).toHaveLength(0);

  app.setGlobalNames([answer("acr", "acmefdaicr", "shared", "The registry already exists in resource group rg-other."), answer("key_vault", "acme-fdai-kv2", "available")]);
  await vault.fill("acme-fdai-kv2");
  await expect(box).toContainText("2 names that must be unique in Azure can be used.");
  await expect(box.locator("li")).toContainText("acmefdaicr");
  await expect(vault.locator("xpath=ancestor::tr").locator(".naming-global-tag")).toHaveText("Global · usable");
  await expect(vault.locator("xpath=ancestor::tr").locator(".naming-status-ok")).toHaveText("✓ OK");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({ action: "install", payload: { naming: { overrides: { key_vault: "acme-fdai-kv2" } } } });
});

test("a name that was freed in Azure is asked again, and one plan is sent while Azure answers", async ({ page }) => {
  const app = await fixture(page, idle());
  const vault = (state: string) => [{ key: "key_vault", name: "kv", state, detail: "In use.", detail_ko: "In use." }];
  app.setGlobalNames(vault("taken"));
  await app.open();
  await expect(page.locator("#global-names")).toContainText("Azure cannot create these names");
  expect(app.availabilityAsks.at(-1)).not.toHaveProperty("renew");

  const asks: Record<string, unknown>[] = [];
  const answer = await hold(page, "**/setup/api/naming/availability", () => ({ names: vault("available") }));
  page.on("request", request => { if (request.url().endsWith("/naming/availability")) asks.push(request.postDataJSON()); });
  await page.locator("#install").click();
  await answer.waiting;
  await expect(page.locator("#install")).toBeDisabled();
  await expect(page.locator("#install")).toHaveText("Checking with Azure...");
  await expect(page.locator("#configuration-fields")).toHaveAttribute("disabled", "");
  await page.locator("#install-form").evaluate((form: HTMLFormElement) => form.requestSubmit());
  answer.release();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(asks).toHaveLength(1);
  expect(asks[0]).toMatchObject({ renew: true });
  await expect(page.locator("#install")).toHaveText("Next: Review plan →");
  expect(app.posts).toHaveLength(1);
});

test("a plan continues when Azure cannot answer about global names", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await expect(page.locator("#global-names")).toContainText("Azure did not answer");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({ action: "install" });
});

test("a changed abbreviation in one name can be used for all names of that type", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#preset-org").click();
  await page.locator("#naming-org").fill("acme");
  await page.locator("#naming-disclosure > summary").click();
  const name = (key: string) => page.locator(`#naming-preview-body input[data-resource-key="${key}"]`);
  const offer = page.locator(".naming-abbr-offer");

  // Another change than the abbreviation gives no offer.
  await name("pe_key_vault").fill("acme-fdai-pep-vault");
  await name("pe_key_vault").blur();
  await expect(offer).toHaveCount(0);

  await name("pe_acr").fill("acme-fdai-pe-acr");
  await name("pe_acr").blur();
  await expect(offer).toContainText('"pep" to "pe"');
  await offer.getByRole("button", { name: "Only this name" }).click();
  await expect(offer).toHaveCount(0);
  await expect(name("pe_file")).toHaveValue("acme-fdai-pep-file");

  await name("pe_file").fill("acme-fdai-pe-file");
  await name("pe_file").blur();
  await offer.getByRole("button", { name: "Use for all" }).click();
  await expect(offer).toHaveCount(0);
  await expect(page.locator("#tc-pe")).toHaveValue("pe");
  await name("pe_file").blur();
  await expect(name("pe_ai")).toHaveValue("acme-fdai-pe-ai");
  await expect(name("pe_key_vault")).toHaveValue("acme-fdai-pep-vault");
  // Only the name that no rule makes stays a manual edit.
  await page.locator("#egress-mode").selectOption("udr");
  await page.locator("#hub-vnet-id").fill(hubVnetId);
  await page.locator("#egress-next-hop-ip").fill("10.9.0.4");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body.payload.naming).toMatchObject({ type_codes: { pe: "pe" }, overrides: { pe_key_vault: "acme-fdai-pep-vault" } });
  expect(Object.keys(app.posts[0].body.payload.naming.overrides)).toEqual(["pe_key_vault"]);
});

test("the operator can name both sides of the peering", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  await expect(page.locator("#fdai-peering-name")).toBeHidden();
  await page.locator("#hub-vnet-id").fill(hubVnetId);
  await page.locator("#egress-next-hop-ip").fill("10.9.0.4");
  await page.locator("#fdai-peering-name").fill("vnet fdai");
  await expect(page.locator("#fdai-peering-name")).toHaveAttribute("aria-invalid", "true");
  await expect(page.locator("#hub-peering-name")).toHaveAttribute("aria-invalid", "false");
  await expect(page.locator("#private-net-error")).toContainText("Enter a peering name");
  await expect(page.locator("#install")).toBeDisabled();
  const names = { fdai_peering_name: "fdai-vnet_to_hub-vnet", hub_peering_name: "hub-vnet_to_fdai-vnet" };
  await page.locator("#fdai-peering-name").fill(names.fdai_peering_name);
  await page.locator("#hub-peering-name").fill(names.hub_peering_name);
  await expect(page.locator("#private-net-error")).toBeHidden();
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({ action: "install", payload: { ...udr, ...names } });
});

test("peering names are filled in from both VNets and follow them until the operator changes one", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  await page.locator("#hub-vnet-id").fill(hubVnetId);
  await page.locator("#egress-next-hop-ip").fill("10.9.0.4");
  const vnet = page.locator("#vnet-name");
  const fdai = page.locator("#fdai-peering-name");
  const hub = page.locator("#hub-peering-name");
  const auto = await vnet.inputValue();
  await expect(fdai).toHaveValue(`${auto}_to_vnet-hub`);
  await expect(hub).toHaveValue(`vnet-hub_to_${auto}`);

  await vnet.fill("acme-fdai-vnet");
  await expect(fdai).toHaveValue("acme-fdai-vnet_to_vnet-hub");
  await expect(hub).toHaveValue("vnet-hub_to_acme-fdai-vnet");

  // An emptied field gets the name back; a changed one stays when the VNet name changes again.
  await fdai.fill("");
  await fdai.blur();
  await expect(fdai).toHaveValue("acme-fdai-vnet_to_vnet-hub");
  await hub.fill("team-rule-1");
  await vnet.fill("other-vnet");
  await expect(fdai).toHaveValue("other-vnet_to_vnet-hub");
  await expect(hub).toHaveValue("team-rule-1");

  // A long VNet name still gives a name that Azure accepts.
  await vnet.fill(`a${"b".repeat(62)}c`);
  await expect.poll(async () => (await fdai.inputValue()).length).toBeLessThanOrEqual(80);
  await expect(fdai).toHaveValue(/^ab+c_to_vnet-hub$/);
  await expect(fdai).toHaveAttribute("aria-invalid", "false");

  await vnet.fill("other-vnet");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({
    action: "install", payload: { ...udr, fdai_peering_name: "other-vnet_to_vnet-hub", hub_peering_name: "team-rule-1" },
  });
});

test("automatic peering names from the Hub follow a new VNet name, and names of a plan stay", async ({ page }) => {
  const profile = {
    ...guidedProfile, network_access_mode: "private-backends", ...udr, effective_vnet_name: "acme-vnet",
    default_vnet_name: "acme-vnet", vnet_name: "acme-vnet", vnet_name_mode: "custom", fdai_peering_name: "acme-vnet_to_vnet-hub", hub_peering_name: "hub-team-rule",
  };
  const app = await fixture(page, { ...idle(), guided_profile: profile });
  await app.open();
  await expect(page.locator("#fdai-peering-name")).toHaveValue("acme-vnet_to_vnet-hub");
  await page.locator("#vnet-name").fill("new-vnet");
  await expect(page.locator("#fdai-peering-name")).toHaveValue("new-vnet_to_vnet-hub");
  await expect(page.locator("#hub-peering-name")).toHaveValue("hub-team-rule");

  // A plan made without names must not show names that it does not use.
  app.set({ ...idle(), phase: "review", request_id: "request-1", review: exactReview(), guided_profile: { ...profile, fdai_peering_name: null, hub_peering_name: null } });
  await app.refresh();
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "3");
  await expect(page.locator("#fdai-peering-name")).toHaveValue("");
});

test("two long VNet names give peering names of 80 characters", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  await page.locator("#hub-vnet-id").fill(hubVnetId.replace("vnet-hub", `h${"u".repeat(36)}-${"b".repeat(26)}`));
  await page.locator("#vnet-name").fill(`f${"d".repeat(63)}`);
  for (const [side, name] of [["fdai", `f${"d".repeat(37)}_to_h${"u".repeat(36)}`], ["hub", `h${"u".repeat(36)}_to_f${"d".repeat(37)}`]]) {
    await expect(page.locator(`#${side}-peering-name`)).toHaveValue(name);
    await expect(page.locator(`#${side}-peering-name`)).toHaveAttribute("aria-invalid", "false");
  }
});

test("the operator can use the subnets of an existing VNet", async ({ page }) => {
  const app = await fixture(page);
  const vnetId = `/subscriptions/${account.id}/resourceGroups/rg-made/providers/Microsoft.Network/virtualNetworks/vnet-made`;
  app.setHubNetworks({ state: "ready", truncated: false, hub_vnets: [{ ...foundHub, peerings: [{
    vnet_id: vnetId, vnet: "vnet-made", resource_group: "rg-made", subscription_id: account.id, region: "westus3",
    cidr: "10.42.5.0/24", fdai_name: "a1", hub_name: "b1", connected: true,
  }] }] });
  const subnet = (name: string, cidr: string, more = {}) => ({ name, cidr, used: false, service: "", route_table: "", ...more });
  app.setVnetSubnets("vnet-made", [
    subnet("corp-apps", "10.42.5.64/26", { route_table: "corp-rt" }), subnet("corp-vms", "10.42.5.0/27", { used: true }),
    subnet("corp-web", "10.42.5.128/27", { service: "Microsoft.Web/serverFarms" }), subnet("corp-tiny", "10.42.5.160/28"),
  ]);
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  const apps = page.locator("#app-subnet-picker");
  await expect(apps).toBeHidden();
  await page.locator("#peering-picker").selectOption(vnetId);
  await expect(apps.locator("option")).toHaveText([
    "Create a new subnet", "corp-apps · 10.42.5.64/26 · corp-rt", "corp-vms · 10.42.5.0/27 · In use",
    "corp-web · 10.42.5.128/27 · Used by another service", "corp-tiny · 10.42.5.160/28 · Too small, /27 is needed",
  ]);
  await expect(apps.locator("option:disabled")).toHaveCount(3);
  await apps.selectOption("corp-apps");
  // One subnet cannot serve both uses, but an endpoint subnet can hold other endpoints too.
  await expect(page.locator("#endpoint-subnet-picker option:disabled").first()).toHaveText("corp-apps · 10.42.5.64/26 · corp-rt · Selected for the other use");
  await page.locator("#endpoint-subnet-picker").selectOption("corp-vms");
  await expect(apps).toHaveValue("corp-apps");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({ payload: { vnet_name: "vnet-made", naming: { overrides: { subnet_aca: "corp-apps", subnet_pe: "corp-vms" } } } });
});

test("a chosen subnet does not follow to another VNet", async ({ page }) => {
  const app = await fixture(page);
  const made = (vnet: string) => ({
    vnet_id: `/subscriptions/${account.id}/resourceGroups/rg-made/providers/Microsoft.Network/virtualNetworks/${vnet}`, vnet,
    resource_group: "rg-made", subscription_id: account.id, region: "westus3", cidr: "10.42.5.0/24",
    fdai_name: `${vnet}-a`, hub_name: `${vnet}-b`, connected: true,
  });
  app.setHubNetworks({ state: "ready", truncated: false, hub_vnets: [{ ...foundHub, peerings: [made("vnet-one"), made("vnet-two")] }] });
  for (const vnet of ["vnet-one", "vnet-two"]) {
    app.setVnetSubnets(vnet, [{ name: `${vnet}-apps`, cidr: "10.42.5.0/26", used: false, service: "", route_table: "" }]);
  }
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  const apps = page.locator("#app-subnet-picker");
  await page.locator("#peering-picker").selectOption({ index: 1 });
  await apps.selectOption("vnet-one-apps");
  await page.locator("#peering-picker").selectOption({ index: 2 });
  await expect(apps.locator("option")).toHaveText(["Create a new subnet", "vnet-two-apps · 10.42.5.0/26"]);
  await expect(apps).toHaveValue("");
  await page.locator("#peering-picker").selectOption("");
  await expect(apps).toBeHidden();
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(JSON.stringify(app.posts[0].body)).not.toMatch(/vnet-(one|two)-apps/);
});

test("the operator can install over a peering that already exists", async ({ page }) => {
  const made = (vnet: string, more = {}) => ({
    vnet_id: `/subscriptions/${account.id}/resourceGroups/rg-made/providers/Microsoft.Network/virtualNetworks/${vnet}`, vnet,
    resource_group: "rg-made", subscription_id: account.id, region: "westus3", cidr: "10.42.5.0/24",
    fdai_name: `${vnet}_to_hub`, hub_name: `hub_to_${vnet}`, connected: true, ...more,
  });
  const app = await fixture(page);
  app.setHubNetworks({ state: "ready", truncated: false, hub_vnets: [{ ...foundHub, peerings: [
    made("vnet-made"), made("vnet-half", { hub_name: null, connected: false }),
    made("vnet-far", { region: "koreacentral" }), made("vnet-foreign", { subscription_id: "33333333-3333-3333-3333-333333333333" }),
  ] }] });
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  const picker = page.locator("#peering-picker");
  const fdai = page.locator("#fdai-peering-name");
  const hub = page.locator("#hub-peering-name");
  await expect(picker.locator("option")).toHaveText([
    "Create a new peering", "vnet-made · 10.42.5.0/24 · rg-made · vnet-made_to_hub ↔ hub_to_vnet-made · Connected",
    "vnet-half · 10.42.5.0/24 · rg-made · vnet-half_to_hub · Not connected",
  ]);
  await expect(picker).toHaveValue("");
  const before = { group: await page.locator("#resource-group").inputValue(), vnet: await page.locator("#vnet-name").inputValue() };
  await page.locator("#vnet-cidr").fill("10.99.0.0/24");

  await picker.selectOption({ index: 1 });
  await expect(page.locator("#resource-group")).toHaveValue("rg-made");
  await expect(page.locator("#vnet-name")).toHaveValue("vnet-made");
  await expect(page.locator("#vnet-cidr")).toHaveValue("");
  await expect(page.locator("#peering-picker-help")).toContainText("VNet vnet-made in resource group rg-made");
  await expect(fdai).toHaveValue("vnet-made_to_hub");
  await expect(hub).toHaveValue("hub_to_vnet-made");
  await expect(fdai).toHaveJSProperty("readOnly", true);
  await expect(page.locator("#fdai-peering-name-help")).toContainText("names of the existing peering");

  // The missing side can still be named.
  await picker.selectOption({ index: 2 });
  await expect(fdai).toHaveValue("vnet-half_to_hub");
  await expect(hub).toHaveValue("vnet-hub_to_vnet-half");
  await expect(hub).toHaveJSProperty("readOnly", false);
  await expect(page.locator("#peering-picker-help")).toContainText("missing or not connected");

  // A new peering brings the earlier target back.
  await picker.selectOption("");
  await expect(page.locator("#resource-group")).toHaveValue(before.group);
  await expect(page.locator("#vnet-name")).toHaveValue(before.vnet);
  await expect(page.locator("#vnet-cidr")).toHaveValue("10.99.0.0/24");
  await expect(fdai).toHaveValue(`${before.vnet}_to_vnet-hub`);
  await expect(fdai).toHaveJSProperty("readOnly", false);

  await picker.selectOption({ index: 1 });
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({ action: "install", payload: {
    ...udr, resource_group: "rg-made", vnet_name: "vnet-made", vnet_cidr: "",
    fdai_peering_name: "vnet-made_to_hub", hub_peering_name: "hub_to_vnet-made",
  } });
});

test("read access scope defaults to the root management group and is checked before it is sent", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await expect(page.locator("#observe-scope")).toHaveValue("management-group");
  await expect(page.locator("#observe-resource-groups-field")).toBeHidden();
  await page.locator("#observe-management-group").fill("mg;id");
  await expect(page.locator("#observe-scope-error")).toBeVisible();
  await expect(page.locator("#install")).toBeDisabled();
  await page.locator("#observe-management-group").fill("mg-platform");
  await expect(page.locator("#observe-scope-error")).toBeHidden();
  await expect(page.locator("#install")).toBeEnabled();

  await page.locator("#observe-scope").selectOption("rg");
  await expect(page.locator("#observe-management-group-field")).toBeHidden();
  await page.locator("#observe-resource-groups").fill("rg-app, rg-data");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({
    action: "install",
    payload: { observe_scope: "rg", observe_management_group: "", observe_resource_groups: "rg-app,rg-data", ai_model: "auto" },
  });
});

const secondAccount = { id: "00000000-0000-0000-0000-000000000002", name: "Data subscription", tenant_id: "test-tenant" };
const observeGroups = [
  { subscription_id: account.id, name: "rg-app" }, { subscription_id: account.id, name: "rg-web" },
  { subscription_id: secondAccount.id, name: "rg-data" }, { subscription_id: secondAccount.id, name: "rg-<b>" },
];

test("operator selects whole subscriptions and single resource groups from lists", async ({ page }) => {
  const app = await fixture(page, { ...idle(), accounts: [account, secondAccount] });
  app.setObserveOptions({ ...noObserveOptions, resource_groups: observeGroups });
  await app.open();
  await page.locator("#observe-scope").selectOption("selected");
  await expect(page.locator("#observe-scope-error")).toContainText("Select at least one");
  await expect(page.locator("#install")).toBeDisabled();
  const first = page.getByRole("checkbox", { name: /^Test subscription \(installation subscription\)/ });
  const second = page.getByRole("checkbox", { name: /^Data subscription/ });
  const rows = page.locator(".observe-sub");
  await expect(rows).toHaveCount(2);

  // Single groups keep the subscription itself partly selected.
  await rows.nth(1).getByRole("button", { name: /Resource groups \(2\)/ }).click();
  await expect(rows.nth(1).getByText("rg-<b>")).toBeVisible();
  await page.getByRole("checkbox", { name: "rg-data" }).check();
  await expect(second).not.toBeChecked();
  expect(await second.evaluate((node: HTMLInputElement) => node.indeterminate)).toBe(true);
  await expect(page.locator("#observe-target-count")).toHaveText("Selected: 0 whole subscription(s), 1 resource group(s)");

  // A whole subscription covers its groups, and the focus stays on the box that was used.
  await second.check();
  await expect(second).toBeFocused();
  await expect(page.getByRole("checkbox", { name: "rg-data" })).toBeDisabled();
  await expect(page.locator("#observe-target-count")).toHaveText("Selected: 1 whole subscription(s), 0 resource group(s)");

  // The search finds a group in a closed subscription.
  await page.locator("#observe-target-filter").fill("web");
  await expect(rows).toHaveCount(1);
  await page.getByRole("checkbox", { name: "rg-web" }).check();
  await page.locator("#observe-target-filter").fill("");
  await expect(rows).toHaveCount(2);
  expect(await first.evaluate((node: HTMLInputElement) => node.indeterminate)).toBe(true);

  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({
    action: "install", payload: { observe_scope: "selected", observe_targets: `${account.id}/rg-web,${secondAccount.id}`, observe_resource_groups: "" },
  });
});

test("whole subscriptions can be selected when Azure does not list the resource groups", async ({ page }) => {
  const app = await fixture(page, { ...idle(), accounts: [account, secondAccount] });
  app.setObserveOptions({ ...noObserveOptions, state: "no_permission" });
  await app.open();
  await page.locator("#observe-scope").selectOption("selected");
  await expect(page.locator("#observe-target-status")).toContainText("no permission to list resource groups");
  await page.getByRole("checkbox", { name: /^Data subscription/ }).check();
  await expect(page.locator("#install")).toBeEnabled();
  app.setObserveOptions({ ...noObserveOptions, resource_groups: observeGroups });
  await page.locator("#observe-targets-field").getByRole("button", { name: "Search again" }).click();
  await expect(page.locator(".observe-sub").nth(1).getByRole("button", { name: /\(2\)/ })).toBeVisible();
  await expect(page.getByRole("checkbox", { name: /^Data subscription/ })).toBeChecked();
});

test("installing again starts from the read access of the existing installation", async ({ page }) => {
  const installed = { observe_scope: "selected", observe_management_group: null, observe_resource_groups: [], observe_targets: [`${secondAccount.id}/rg-data`] };
  const app = await fixture(page, { ...idle(), accounts: [account, secondAccount] });
  app.setObserveOptions({ ...noObserveOptions, resource_groups: observeGroups, installed_state: "ready", installed });
  await app.open();
  await expect(page.locator("#observe-scope")).toHaveValue("selected");
  await expect(page.locator("#observe-installed-note")).toContainText("the scope that it uses now");
  await page.locator("#observe-scope").selectOption("management-group");
  await expect(page.locator("#observe-installed-note")).toContainText("another scope: Data subscription: rg-data");
  await page.locator("#observe-scope").selectOption("selected");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({ payload: { observe_scope: "selected", observe_targets: `${secondAccount.id}/rg-data` } });
});

test("the live run keeps the scope of its dry run when the page was opened again", async ({ page }) => {
  const installed = { observe_scope: "rg", observe_management_group: null, observe_resource_groups: [], observe_targets: [] };
  const app = await fixture(page, {
    ...idle(), phase: "unverified", action: "install", request_id: "req-dry", telemetry: { execute_live_enabled: true },
    execution: { job_id: "job-dry", status: "succeeded", dry_run: true, exit_code: 0, install_target: "console", runtime_platform: "container-apps", database_placement: "postgres-aca", region: "westus3", resource_group: "rg-own", completed_stages: [], skipped_stages: [], stage_timings: [] },
  });
  app.setObserveOptions({ ...noObserveOptions, installed_state: "ready", installed });
  await app.open();
  await page.locator("#deploy-open").click();
  await expect.poll(() => app.posts.length).toBe(1);
  // The server keeps the scope of the dry run. The page must not send the one of the existing installation.
  expect(app.posts[0].body).toEqual({ action: "install", payload: {} });
});

test("a scope that could not be read is said, and the default stays usable", async ({ page }) => {
  const app = await fixture(page, idle());
  app.setObserveOptions(null);
  await app.open();
  await expect(page.locator("#observe-installed-note")).toContainText("could not read whether FDAI is already installed");
  await expect(page.locator("#observe-scope")).toHaveValue("management-group");
  await expect(page.locator("#install")).toBeEnabled();
});

test("the installation creates an AI model by default, and the operator can turn that off", async ({ page }) => {
  const app = await fixture(page, idle());
  await app.open();
  await expect(page.locator("#ai-model")).toHaveValue("auto");
  await expect(page.locator("#ai-model-help")).toContainText("pay only for the tokens");
  await page.locator("#ai-model").selectOption("existing");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({ action: "install", payload: { ai_model: "existing" } });
});

const foundHub = {
  id: hubVnetId, name: "vnet-hub", resource_group: "rg-hub", subscription_id: "22222222-2222-2222-2222-222222222222",
  subscription_name: "Hub subscription", region: "koreacentral", has_gateway: true,
  next_hops: [{ ip: "10.9.0.4", kind: "load_balancer", name: "lbi-hub" }],
};
const twoHopHub = {
  ...foundHub, id: hubVnetId.replace("vnet-hub", "vnet-second"), name: "vnet-second", has_gateway: false,
  next_hops: [{ ip: "10.8.0.4", kind: "firewall", name: "afw-a" }, { ip: "10.8.0.5", kind: "firewall", name: "afw-b" }],
};
const plainVnet = { ...foundHub, id: hubVnetId.replace("vnet-hub", "vnet-plain"), name: "vnet-plain", has_gateway: false, next_hops: [] };

test("step 2 asks for the FDAI VNet in the network group, before the hub", async ({ page }) => {
  const app = await fixture(page);
  await app.open();
  const box = page.locator("#vnet-disclosure");
  const summary = box.locator("> summary");
  const cidr = page.locator("#vnet-cidr");
  await expect(page.locator('section[aria-labelledby="group-network"] #vnet-disclosure')).toHaveCount(1);
  await expect(page.locator("#optional-fields-disclosure #vnet-cidr")).toHaveCount(0);

  // Public access shows the defaults in one line.
  await page.locator('.net-card:has(input[value="public"])').click();
  await expect(summary).toBeVisible();
  await expect(cidr).toBeHidden();
  await expect(page.locator("#vnet-summary-value")).toHaveText(/^\S+ · Auto free \/24$/);
  await summary.click();
  await cidr.fill("10.20.0.0/24");
  await expect(page.locator("#vnet-summary-value")).toHaveText(/ · 10\.20\.0\.0\/24$/);
  await cidr.fill("");

  // A private network always shows the fields, between the access mode and the outbound path.
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await expect(summary).toBeHidden();
  await expect(cidr).toBeVisible();
  await page.locator("#egress-mode").selectOption("udr");
  const top = async (selector: string) => (await page.locator(selector).boundingBox())!.y;
  const order = [await top(".net-mode-grid"), await top("#vnet-name"), await top("#egress-mode"), await top("#hub-vnet-id-field")];
  expect(order).toEqual([...order].sort((a, b) => a - b));

  // Back to public access: the line closes again, but it opens for a wrong value.
  await page.locator('.net-card:has(input[value="public"])').click();
  await expect(cidr).toBeHidden();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await cidr.fill("10.20.0.0/8");
  await page.locator('.net-card:has(input[value="public"])').click();
  await expect(cidr).toBeVisible();
  await expect(page.locator("#vnet-summary-value")).toHaveText("Check needed");
});

test("step 2 refuses a range that a peer of the hub already uses", async ({ page }) => {
  const app = await fixture(page);
  const peer = { cidr: "10.157.201.0/24", vnet: "vnet-demo1", vnet_id: "/subscriptions/x/resourceGroups/rg-demo1/providers/Microsoft.Network/virtualNetworks/vnet-demo1" };
  app.setHubNetworks({ state: "ready", truncated: false, hub_vnets: [{ ...foundHub, used_ranges: [peer] }] });
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  await expect(page.locator("#install")).toBeEnabled();
  const cidr = page.locator("#vnet-cidr");
  await cidr.fill("10.157.201.0/24");
  await expect(page.locator("#vnet-error")).toHaveText("10.157.201.0/24 is already used by VNet vnet-demo1, which is connected to the selected hub. Enter another range, for example 10.157.202.0/24.");
  await expect(cidr).toHaveAttribute("aria-invalid", "true");
  await expect(page.locator("#install")).toBeDisabled();
  await cidr.fill("10.157.202.0/24");
  await expect(page.locator("#vnet-error")).toBeHidden();
  await expect(page.locator("#install")).toBeEnabled();
});

test("installing again over an installation with generated names reaches the live plan", async ({ page }) => {
  const own = `/subscriptions/${account.id}/resourceGroups/demo9-fdai-rg-prod/providers/Microsoft.Network/virtualNetworks/demo9-fdai-vnet-prod`;
  const app = await fixture(page, idle());
  app.setHubNetworks({ state: "ready", truncated: false, hub_vnets: [{ ...foundHub, used_ranges: [{ cidr: "10.157.204.0/24", vnet: "demo9-fdai-vnet-prod", vnet_id: own }] }] });
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  await page.locator("#preset-org").click();
  await page.locator("#naming-org").fill("demo9");
  await page.locator("#naming-env").fill("prod");
  await page.locator("#optional-fields-disclosure > summary").click();
  await page.locator("#vnet-cidr").fill("10.157.204.0/24");
  await expect(page.locator("#vnet-error")).toBeHidden();
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  app.set({
    ...idle(), phase: "unverified", action: "install", request_id: "req-dry", telemetry: { execute_live_enabled: true },
    execution: { job_id: "job-dry", status: "succeeded", dry_run: true, exit_code: 0, install_target: "console", runtime_platform: "container-apps", database_placement: "postgres-aca", region: "westus3", resource_group: "demo9-fdai-rg-prod", completed_stages: [], skipped_stages: [], stage_timings: [] },
  });
  await app.refresh();
  expect(app.posts[0].body).toMatchObject({ action: "install", payload: { vnet_cidr: "10.157.204.0/24", naming: { org_code: "demo9" } } });
  await page.locator("#deploy-open").click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].body).toEqual({ action: "install", payload: {} });
});

test("operator picks the hub VNet and next hop that the search found", async ({ page }) => {
  const app = await fixture(page);
  app.setHubNetworks({ state: "ready", truncated: false, hub_vnets: [foundHub, plainVnet] });
  await app.open();
  await page.locator('.net-card:has(input[value="private-backends"])').click();
  await page.locator("#egress-mode").selectOption("udr");
  const vnet = page.getByLabel("Hub VNet", { exact: true });
  const hop = page.getByLabel("Next hop", { exact: true });

  // Only one VNet has a next hop, so both values are filled in and nothing has to be typed.
  await expect(vnet).toHaveValue(hubVnetId);
  await expect(hop).toHaveValue("10.9.0.4");
  await expect(vnet.locator("option")).toHaveText([
    "Select a hub VNet",
    "vnet-hub · rg-hub · Hub subscription · koreacentral · gateway subnet",
    "vnet-plain · rg-hub · Hub subscription · koreacentral · no next hop",
    "Enter manually",
  ]);
  await expect(page.locator("#hub-vnet-id")).toBeHidden();
  await expect(page.locator("#egress-next-hop-ip")).toBeHidden();
  await expect(page.locator("#install")).toBeEnabled();

  // A new search keeps the choice, and the page never guesses between two next hops.
  app.setHubNetworks({ state: "ready", truncated: false, hub_vnets: [foundHub, twoHopHub] });
  await page.getByRole("button", { name: "Search again" }).click();
  await expect(vnet.locator("option").nth(2)).toContainText("vnet-second");
  await expect(vnet).toHaveValue(hubVnetId);
  await vnet.selectOption(twoHopHub.id);
  await expect(hop).toHaveValue("");
  await expect(hop.locator("option")).toHaveText([
    "Select a next hop", "10.8.0.4 · afw-a · Azure Firewall", "10.8.0.5 · afw-b · Azure Firewall", "Enter manually",
  ]);
  await expect(page.locator("#install")).toBeDisabled();
  await hop.selectOption("10.8.0.5");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({
    action: "install",
    payload: { egress_mode: "udr", hub_vnet_id: twoHopHub.id, egress_next_hop_ip: "10.8.0.5" },
  });
});

test("manual entry works when the search finds nothing, and start options stay selected", async ({ page }) => {
  const app = await fixture(page, {
    ...idle(), guided_profile: { ...guidedProfile, network_access_mode: "private-backends", ...udr },
  });
  app.setHubNetworks({ state: "ready", truncated: false, hub_vnets: [twoHopHub] });
  await app.open();
  const vnet = page.getByLabel("Hub VNet", { exact: true });
  const hop = page.getByLabel("Next hop", { exact: true });
  await expect(vnet).toHaveValue(hubVnetId);
  await expect(vnet.locator("option:checked")).toHaveText("vnet-hub · not in the search results");
  await expect(hop).toHaveValue("10.9.0.4");

  // Manual entry keeps the value for editing.
  await vnet.selectOption({ label: "Enter manually" });
  await expect(page.getByLabel("Hub VNet resource ID", { exact: true })).toHaveValue(hubVnetId);
  await vnet.selectOption({ label: "Select a hub VNet" });
  await expect(hop).toHaveValue("");

  for (const [state, message] of [
    ["empty", "No VNet found that your account can read."],
    ["no_permission", "Your account has no permission to read these subscriptions."],
    ["not_signed_in", "Azure needs a new sign-in."],
    ["failed", "The search did not finish."],
  ]) {
    app.setHubNetworks({ state, truncated: false, hub_vnets: [] });
    await page.getByRole("button", { name: "Search again" }).click();
    await expect(page.locator("#hub-search-status")).toContainText(message);
    await expect(page.locator("#hub-vnet-id")).toBeVisible();
    await expect(page.locator("#egress-next-hop-ip")).toBeVisible();
  }
  await page.locator("#hub-vnet-id").fill(hubVnetId);
  await page.locator("#egress-next-hop-ip").fill("10.9.0.9");
  // NAT works without a hub, and the hub route keeps the typed values.
  await page.locator("#egress-mode").selectOption("nat");
  await page.getByLabel("Hub VNet (optional)", { exact: true }).selectOption({ label: "No hub" });
  await expect(page.locator("#install")).toBeEnabled();
  await page.locator("#egress-mode").selectOption("udr");
  await page.locator("#hub-vnet-id").fill(hubVnetId);
  await page.locator("#egress-next-hop-ip").fill("10.9.0.9");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({ payload: { hub_vnet_id: hubVnetId, egress_next_hop_ip: "10.9.0.9" } });
});

test("operator selects another subscription before planning and a retained plan locks it", async ({ page }) => {
  const second = { id: "11111111-1111-1111-1111-111111111111", name: "Spoke subscription", tenant_id: account.tenant_id };
  const listed = { ...idle(), subscriptions: [account, second], target_subscription_id: account.id, subscription_locked: false };
  const app = await fixture(page, listed);
  await app.open();
  const picker = page.getByLabel("Target subscription", { exact: true });
  await expect(picker).toHaveValue(account.id);
  await expect(picker.locator("option")).toHaveText([`${account.name} (${account.id}) · az login default`, `${second.name} (${second.id})`]);
  await expect(picker).toBeEnabled();
  await expect(page.locator("#target-subscription-help")).toContainText("selected at az login is preselected");

  // The server resolves names and checks from the choice, so it is sent before planning.
  const selected = {
    ...listed, target_subscription_id: second.id,
    guided_profile: { ...guidedProfile, runtime_platform: "container-apps", default_resource_group: "rg-fdai-aca-westus3-abc123" },
  };
  app.setAfterPost(selected);
  await picker.selectOption(second.id);
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({ action: "configure", payload: { subscription_id: second.id } });
  await expect(picker).toHaveValue(second.id);
  await expect(picker).toBeFocused();
  await expect(page.locator("#guided-subscription")).toHaveText(`${second.name} (${second.id})`);
  await expect(page.locator("#rail-subscription-val")).toHaveText(second.name);
  await expect(page.locator("#resource-group")).toHaveValue("rg-fdai-aca-westus3-abc123");
  await page.locator("#install").click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].body).toMatchObject({ action: "install", payload: { subscription_id: second.id } });

  // A refused choice shows the reason and returns to the subscription that the server uses.
  app.reject("subscription_not_available");
  await picker.selectOption(account.id);
  await expect(page.locator("#notice")).toContainText("cannot use this subscription");
  await expect(picker).toHaveValue(second.id);

  app.set({ ...selected, subscription_locked: true });
  await app.refresh();
  await expect(picker).toBeDisabled();
  await expect(page.locator("#target-subscription-help")).toContainText("retained plan keeps its subscription");
  app.set(idle());
  await app.refresh();
  await expect(picker).toBeDisabled();
  await expect(picker).toHaveValue(account.id);
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator('label[for="target-subscription"]')).toHaveText("대상 구독");
  await expect(page.locator("#target-subscription option")).toHaveText([`${account.name} (${account.id}) · az login 기본 구독`]);
});

test("a resumed installation keeps the stages that ended before, and a returning Hub clears the offline notice", async ({ page }) => {
  const execution = {
    job_id: "job-r", request_id: "req-r", review_id: "rev-r", status: "running", dry_run: false, install_target: "azure-console",
    started_at: new Date().toISOString(), current_stage: "providers_rg", failed_stage: null, resume_from_stage: "network_runtime",
    completed_stages: ["acr_images", "identities_rbac", "database", "entra_app"], stage_timings: [{ id: "providers_rg", status: "active" }],
  };
  const app = await fixture(page, { ...idle(), phase: "working", request_id: "req-r", execution });
  await app.open();
  await expect(page.locator("#provision-meter")).toHaveAttribute("aria-valuenow", "4");
  await page.route("**/setup/api/status**", route => route.abort("connectionfailed"));
  await expect(page.locator("#notice")).toBeVisible();
  await page.unroute("**/setup/api/status**");
  await page.locator("#refresh").click();
  await expect(page.locator("#notice")).toBeHidden();
});

test("the env tag follows a new environment code until the operator edits the tags", async ({ page }) => {
  const profile = { ...guidedProfile, resource_tags_text: "env=prd, service=fdai" };
  const app = await fixture(page, { ...idle(), guided_profile: profile });
  await app.open();
  const tags = page.locator("#resource-tags");
  await expect(tags).toHaveValue("env=prd, service=fdai");
  await page.locator("#preset-org").click();
  await page.locator("#naming-org").fill("contoso");
  await page.locator("#naming-env").fill("prod");
  await expect(tags).toHaveValue("env=prod, service=fdai");
  await page.locator("#naming-env").fill("test");
  await expect(tags).toHaveValue("env=test, service=fdai");
  await tags.evaluate((el: HTMLInputElement) => {
    el.value = "env=qas, service=fdai";
    el.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await page.locator("#naming-env").fill("poc");
  await expect(tags).toHaveValue("env=qas, service=fdai");
  // Another edited tag does not stop the env tag that still equals the environment code.
  await tags.evaluate((el: HTMLInputElement) => {
    el.value = "env=poc, owner=me";
    el.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await page.locator("#naming-env").fill("dev");
  await expect(tags).toHaveValue("env=dev, owner=me");
  await expect(page.locator("#naming-token-error")).toBeHidden();
  await page.locator("#naming-env").fill("a b");
  await expect(page.locator("#naming-token-error")).toHaveText("Environment (optional): use only English letters and digits.");
  await page.locator("#naming-env").fill("prod");
  await expect(page.locator("#naming-token-error")).toBeHidden();
});

test("a failed range check stops the network test, and checks of the previous target leave the page", async ({ page }) => {
  const checks = [
    { id: "azure-rbac-delegation", label: "Roles", status: "fail", detail: "Old target.", action_commands: "az group create --name rg-old" },
    { id: "network:address-overlap", label: "Address ranges", status: "fail", detail: "10.1.0.0/24 overlaps 10.1.0.0/24." },
  ];
  const review = { ...exactReview(), target: { resource_group: "rg-spoke", subscription_name: "Spoke", network_access_mode: "private-backends", ...udr } };
  const network_test = { applies: true, recommended: true, can_run: true, job: null, result: null, diagnosis: null };
  const state = (cidr: string) => ({
    ...idle(), phase: "review", request_id: "req-net", review, network_test,
    guided_profile: { ...guidedProfile, network_access_mode: "private-backends", vnet_cidr: cidr, ...udr },
  });
  const app = await fixture(page, state("10.1.0.0/24"), { schema_version: "fdai.bootstrap-preflight.v1", toolchain: {}, checks });
  await app.open();
  await expect(page.locator("#network-test-help")).toContainText("Fix the failed checks below in Step 2");
  await expect(page.locator("#network-test-blocked")).toContainText("10.1.0.0/24 overlaps");
  await expect(page.locator("#network-test-run")).toBeHidden();
  await expect(page.locator("#network-test-edit")).toBeVisible();
  await expect(page.locator("#preflight-list")).toContainText("rg-old");

  // The next check takes a while. Until it ends, no command names the previous target.
  let answer = () => {};
  const held = new Promise<void>(resolve => { answer = resolve; });
  await page.route("**/setup/api/preflight**", async route => {
    await held;
    await route.fulfill({ json: { schema_version: "fdai.bootstrap-preflight.v1", toolchain: {}, checks: [{ id: "network:address-overlap", label: "Address ranges", status: "pass", detail: "Free." }] } });
  });
  app.set(state("10.2.0.0/24"));
  await app.refresh();
  await expect(page.locator("#preflight-list")).toHaveText("Checking the values that you entered. This can take up to a minute.");
  // Another language does not wait for the answer of the running check.
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#preflight-list")).toHaveText("입력한 값을 점검하고 있습니다. 최대 1분 정도 걸립니다.");
  await expect(page.locator("#preflight-summary-pill")).toHaveText("점검 중");
  await page.locator("#locale").selectOption("en");
  await expect(page.locator("#preflight-summary-pill")).toHaveText("Checking");
  answer();
  await expect(page.locator("#preflight-list")).toContainText("Free.");
  await expect(page.locator("#network-test-run")).toBeVisible();
});

test("a connection error that disappears again stays in the log", async ({ page }) => {
  const review = { ...exactReview(), target: { resource_group: "rg-spoke", subscription_name: "Spoke", network_access_mode: "private-backends", ...udr } };
  const network_test = {
    applies: true, recommended: true, can_run: true, result: null, diagnosis: null,
    job: { job_id: "job-net", status: "running", started_at: new Date().toISOString() },
    progress: { step: "probe", steps: ["hub", "vnet", "peering", "route", "subnets", "probe", "channels", "cleanup"], checks: [] },
  };
  const testing = (logSeq: number) => ({ ...idle(), phase: "review", request_id: "req-net", review, network_test, log_seq: logSeq, log_count: logSeq,
    guided_profile: { ...guidedProfile, network_access_mode: "private-backends", ...udr } });
  const line = (seq: number, message: string) => ({ seq, timestamp: new Date().toISOString(), level: "info", stage: "prepare_network", message });
  const app = await fixture(page, testing(1));
  app.setLogs([line(1, "Preparing the network")]);
  await app.open();
  const rows = page.locator("#live-console .log-row");
  await expect(rows).toHaveCount(1);

  app.failStatus();
  await expect(page.locator("#notice")).toContainText("Cannot contact the local Hub", { timeout: 10_000 });
  app.setLogs([line(1, "Preparing the network"), line(2, "Peering is Connected")]);
  app.set(testing(2));
  app.failStatus(false);
  await expect(page.locator("#notice")).toBeHidden({ timeout: 10_000 });
  await expect(rows).toHaveText([/Preparing the network/, /This page.*WARN Cannot contact the local Hub/, /Peering is Connected/, /This page.*connection to the Hub is back after \d+ seconds/]);

  // A restarted Hub counts from 1 again. Its new lines and the messages of the page both stay readable.
  app.setLogs([line(1, "Hub started again")]);
  app.set(testing(1));
  await expect(rows).toHaveText([/Cannot contact the local Hub/, /is back after/, /Hub started again/], { timeout: 10_000 });
});

test("the network test is recommended, creates resources only after confirmation and can be skipped", async ({ page }) => {
  const review = { ...exactReview(), target: { resource_group: "rg-spoke", subscription_name: "Spoke", region: "westus3", network_access_mode: "private-backends", ...udr } };
  const network = { applies: true, recommended: true, can_run: true, job: null, result: null, diagnosis: null } as Record<string, unknown>;
  const state = (networkTest: Record<string, unknown>) => ({
    ...idle(), phase: "review", request_id: "req-net", review, network_test: { ...network, ...networkTest }, telemetry: { execute_live_enabled: true },
    guided_profile: { ...guidedProfile, network_access_mode: "private-backends", ...udr },
  });
  const app = await fixture(page, state({}));
  await app.open();
  const deploy = page.locator("#deploy-open");
  const stat = page.locator("#network-test-badge");
  const run = page.locator("#network-test-run");
  const note = page.locator("#deploy-note");
  const ask = page.locator("#network-test-ask");
  await expect(page.locator("#review-target-network")).toContainText("10.9.0.4");
  await expect(page.locator("#network-test-tag")).toHaveText("Recommended");
  await expect(page.locator("#dryrun-tag")).toHaveText("Optional");
  await expect(page.locator("#checks-note")).toHaveText("You can skip these and deploy now");
  await expect(note).toContainText("The network has not been tested.");
  // The recommended action is the filled button, and nothing is locked.
  await expect(run).not.toHaveClass(/secondary/);
  await expect(deploy).toHaveClass(/secondary/);
  for (const button of [run, deploy, page.locator("#dryrun-start")]) await expect(button).toBeEnabled();

  // Deploying without the test asks once more and offers the test first.
  await deploy.click();
  await expect(page.locator("#deploy-ask-title")).toHaveText("Deploy without the network test?");
  await expect(page.locator("#deploy-ask-text")).toContainText("rg-spoke (westus3) under the subscription Spoke");
  await page.locator("#deploy-dismiss").click();
  await expect(deploy).toBeFocused();
  await deploy.click();
  await page.locator("#deploy-test-first").click();
  await expect(page.locator("#decision-form")).toBeHidden();
  await expect(page.locator("#network-test-confirm-text")).toBeFocused();
  await expect(page.locator("#network-test-confirm-text")).toContainText("rg-spoke");
  expect(app.posts).toHaveLength(0);

  const reached = { id: "network:channel:ghcr.io", label: "Outbound channel: ghcr.io", label_ko: "아웃바운드 채널: ghcr.io", status: "pass", detail: "ok" };
  const steps = ["hub", "vnet", "peering", "route", "subnets", "probe", "channels", "cleanup"];
  app.setAfterPost(state({ job: { status: "running", started_at: new Date().toISOString() }, progress: { steps, step: "channels", checks: [reached] } }));
  await page.locator("#network-test-approve").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({ action: "prepare_network", payload: { review_id: "review-foundation", confirm_create_resources: true, firewall_features: [] } });
  await expect(stat).toHaveText("Testing · step 8 of 9");
  await expect(page.locator("#network-test-now")).toContainText("Reach every required address from inside (up to 3 minutes)");
  for (const id of ["#deploy-open", "#dryrun-start", "#decline"]) await expect(page.locator(id)).toBeDisabled();
  await expect(note).toContainText("To deploy now, stop the test.");
  await expect(page.locator("#network-test-stop")).toBeVisible();
  await expect(ask).toBeHidden();
  // The steps, the log and the arriving results open by themselves, and stay as the operator leaves them.
  await expect(page.locator("#network-log-slot #live-console")).toBeVisible();
  await expect(page.locator("#network-test-list li")).toBeVisible();
  await page.locator("#network-test-live > summary").click();
  await app.refresh();
  await expect(page.locator("#network-log-slot #live-console")).toBeHidden();
  await page.locator("#network-test-live > summary").click();
  await expect(page.locator("#network-test-steps li")).toHaveCount(9);
  await expect(page.locator('#network-test-steps li[data-state="done"]')).toHaveCount(7);
  await expect(page.locator("#network-test-list li")).toHaveText([/ghcr\.io · Pass/]);

  // The page polls while the test runs, so the result appears without a refresh.
  const failed = { id: "network:channel:mcr.microsoft.com", label: "Outbound channel: mcr.microsoft.com", label_ko: "아웃바운드 채널: mcr.microsoft.com", status: "fail", detail: "timeout" };
  const denied = { id: "network:hub-peering-permission", label: "Peering permission on the hub", label_ko: "허브 피어링 권한", status: "warn", detail: "This account cannot run Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write on the hub." };
  app.set(state({
    job: { status: "failed" }, result: { status: "fail", matches_plan: true, checks: [failed, reached, denied] },
    diagnosis: { category: "azure_network_handoff_required", error_detail: "(LinkedAuthorizationFailed) denied", remediation: "The hub side is missing.", remediation_ko: "허브 쪽이 없습니다.", handoff_role: "Network Contributor (hub VNet)", handoff_commands: "az network vnet peering create" },
  }));
  await expect(stat).toHaveText("Cannot reach 1 address");
  await expect(page.locator("#network-test-help")).toHaveText("The hub side is missing.");
  await expect(page.locator("#network-test-blocked li")).toHaveText(["mcr.microsoft.comtimeout"]);
  await expect(page.locator("#network-test-results-summary")).toHaveText("Test results (Passed 1 · Warning 1 · Failed 1)");
  await expect(page.locator("#network-copy-blocked")).toBeVisible();
  await expect(page.locator("#network-test-handoff-code")).toHaveText("az network vnet peering create");
  await expect(note).toContainText("will probably fail");
  // A long permission name wraps inside its column instead of leaving the card.
  await page.locator("#network-test-results > summary").click();
  expect(await page.locator("#network-test-list").evaluate(list => list.scrollWidth <= list.clientWidth)).toBe(true);
  // A failure without a blocked address shows the error of Azure instead.
  app.set(state({ job: { status: "failed" }, result: { status: "fail", matches_plan: true, checks: [{ ...denied, status: "fail" }] }, diagnosis: { error_detail: "(LinkedAuthorizationFailed) denied", remediation: "Ask an administrator." } }));
  await app.refresh();
  await expect(stat).toHaveText("Failed");
  await expect(page.locator("#network-test-error-code")).toHaveText("(LinkedAuthorizationFailed) denied");
  // The operator can still deploy, with a word that says what they accept.
  await expect(deploy).toHaveText("Deploy anyway");
  await deploy.click();
  await expect(page.locator("#deploy-ask-title")).toHaveText("Deploy with a known problem?");
  await page.locator("#approve").click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].body).toMatchObject({ approved: true, execute_live: true, acknowledge_unverified_network: true });

  // After the operator changes an input, the error of the earlier test leaves the page.
  app.set(state({ job: { status: "failed" }, result: { status: "fail", matches_plan: false, checks: [failed] }, diagnosis: { error_detail: "hub network checks failed", remediation: "Retry." } }));
  await app.refresh();
  await expect(stat).toHaveText("Inputs changed: test again");
  await expect(page.locator("#network-test-diagnosis")).toBeHidden();
  await expect(run).toBeVisible();

  app.set(state({ result: { status: "unverified", matches_plan: true, checks: [{ ...failed, status: "unverified" }] } }));
  await app.refresh();
  await expect(stat).toHaveText("Not proven");
  await expect(note).toContainText("could not prove the network");
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#network-test-heading")).toHaveText("네트워크 테스트");
  await expect(page.locator("#network-test-list li")).toHaveText([/아웃바운드 채널: mcr\.microsoft\.com · 미검증/]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);

  // A dry run changes nothing in Azure, so it asks nothing and needs no test.
  await page.locator("#dryrun-start").click();
  await expect.poll(() => app.posts.length).toBe(3);
  expect(app.posts[2].body).toEqual({ request_id: "req-net", review_id: "review-foundation", digest: review.digest, approved: true, confirmation: review.confirmation_required });
});

test("the plan check lists what Azure would refuse, after a dry run and on the stop card", async ({ page }) => {
  const row = (id: string, status: string, label_ko: string, detail_ko: string) => ({ id: `network:${id}`, label: id, label_ko, status, detail: `${id} detail`, detail_ko });
  const rows = [row("policy", "pass", "Azure Policy", "만들 리소스 18개를 Azure Policy가 모두 허용합니다."), row("tools", "warn", "이 컴퓨터의 도구", "설치할 때 내려받습니다.")];
  const run = { job_id: "job-dry-1", status: "succeeded", dry_run: true, runtime_platform: "container-apps", database_placement: "postgres-flex", region: "koreacentral", resource_group: "rg-fdai-x" };
  const record = { finished_at: "2026-12-28T10:00:00Z", matches_plan: true, notes: [], checks: rows };
  const base = { ...idle(), phase: "unverified", request_id: "req-dry", action: "install", execution: run, dry_run: record };
  const app = await fixture(page, base);
  await app.open();
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#dryrun-stat")).toHaveText("확인할 내용 1건 · Azure 변경 0건");
  await expect(page.locator("#dryrun-results-summary")).toHaveText("확인한 항목 2개");
  await expect(page.locator("#dryrun-results")).toHaveAttribute("open", "");
  await expect(page.locator("#dryrun-check-list li")).toHaveCount(2);
  await expect(page.locator("#dryrun-check-list")).toContainText("설치할 때 내려받습니다.");

  const refused = "이 구독은 eastus 리전에 Azure Database for PostgreSQL을 만들 수 없습니다. ".repeat(4);
  const stopped = await fixture(page, {
    ...idle(), phase: "failed", request_id: "req-dry", action: "install", error_code: "executor_exit_1", execution: { ...run, status: "failed", exit_code: 1 },
    last_failure_diagnosis: { category: "plan_check_failed", retryable: true, remediation: "Correct the items below.", remediation_ko: "아래 항목을 해결한 뒤 다시 시도하세요." },
    plan_findings: [row("database", "fail", "리전의 PostgreSQL", refused), row("locks", "unverified", "리소스 잠금", "잠금을 조회할 수 없습니다.")],
  });
  await stopped.open();
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#failure-diag-heading")).toHaveText("이대로는 Azure가 배포를 거부합니다");
  await expect(page.locator("#failure-plan-list li")).toHaveCount(2);
  await expect(page.locator("#failure-plan-list li").first()).toContainText("리전의 PostgreSQL");
  await expect(page.locator("#failure-more")).toBeHidden();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);
});

test("policy recovery to a private network opens setup for a new plan instead of resuming", async ({ page }) => {
  const app = await fixture(page, {
    ...idle(), phase: "failed", request_id: "req-policy", action: "install", error_code: "executor_exit_1",
    guided_profile: { ...guidedProfile, network_access_mode: "public" },
    last_failure_diagnosis: { category: "azure_policy_denied", retryable: true, remediation: "Policy blocks public access.", recommended_network_mode: "private-backends" },
  });
  await app.open();
  const apply = page.locator("#apply-recovery-continue");
  await expect(apply).toHaveText("Open setup with this network mode");
  app.setAfterPost(idle());
  await apply.click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body.action).toBe("reset");
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(page.locator('input[name="network-access-mode"][value="private-backends"]')).toBeChecked();
  await expect(page.locator("#egress-mode")).toBeFocused();
  await expect(page.locator("#notice")).toHaveText("Choose an outbound path, then create a new plan.");
  await expect(page.locator("#install")).toBeDisabled();
});

test("a passed network test makes the deployment the next step", async ({ page }) => {
  const passed = { id: "network:channel:ghcr.io", label: "Outbound channel: ghcr.io", status: "pass", detail: "ok" };
  const app = await fixture(page, {
    ...idle(), phase: "review", request_id: "req-net-pass", telemetry: { execute_live_enabled: true },
    review: { ...exactReview(), target: { resource_group: "rg-spoke", subscription_name: "Spoke", network_access_mode: "private-backends" } },
    network_test: { applies: true, recommended: true, can_run: true, job: { status: "succeeded" }, result: { status: "pass", matches_plan: true, checks: [passed] }, diagnosis: null },
  });
  await app.open();
  const run = page.locator("#network-test-run");
  await expect(page.locator("#network-test-badge")).toHaveText("Passed · all 1 working");
  await expect(page.locator("#network-test-list li")).toBeHidden();
  await expect(page.locator("#network-test-results > summary")).toContainText("Passed 1");
  await expect(page.locator("#checks-note")).toHaveText("You can skip the dry run");
  await expect(page.locator("#deploy-note")).toBeHidden();
  await expect(page.locator("#deploy-open")).not.toHaveClass(/secondary/);
  await expect(run).toHaveClass(/secondary/);

  // A new test creates resources again, so it still needs the confirmation.
  await run.click();
  await expect(page.locator("#network-test-ask")).toBeVisible();
  await page.locator("#network-test-dismiss").click();
  await expect(run).toBeFocused();
  expect(app.posts).toHaveLength(0);

  // The proven network needs no extra word. The serial goes only with this deployment.
  await page.locator("#deploy-open").click();
  await expect(page.locator("#deploy-ask-title")).toHaveText("Start the deployment?");
  await expect(page.locator("#deploy-ask-risk")).toBeHidden();
  await expect(page.locator("#deploy-test-first")).toBeHidden();
  await page.locator("#decision-form summary").click();
  await page.locator("#installation-serial").fill("AAAA-BBBB-CCCC-DDDD");
  await app.refresh();
  await expect(page.locator("#installation-serial")).toHaveValue("AAAA-BBBB-CCCC-DDDD");
  // The page says what the Release Hub gets, and the operator can turn it off before the deployment.
  await expect(page.locator("#installation-report-note")).toContainText("subscription ID, version, region");
  await expect(page.locator("#installation-report-note")).toContainText("hub.msfdai.com");
  await expect(page.locator("#installation-report")).toBeChecked();
  await page.getByLabel("Report this installation to the Release Hub").uncheck();
  await app.refresh();
  await expect(page.locator("#installation-report")).not.toBeChecked();
  await page.locator("#approve").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toMatchObject({
    approved: true, execute_live: true, installation_serial: "AAAA-BBBB-CCCC-DDDD", installation_report: false,
  });
  expect(app.posts[0].body.acknowledge_unverified_network).toBeUndefined();
});

test("after a dry run every button plans the same values again and continues on the same screen", async ({ page }) => {
  const telemetry = { execute_live_enabled: true };
  const dry_run = { finished_at: new Date().toISOString(), matches_plan: true, notes: ["policy_inspection: not_measured"] };
  const dryRun = {
    ...idle(), phase: "unverified", action: "install", request_id: "req-dry", telemetry, dry_run,
    execution: { job_id: "job-dry", status: "succeeded", dry_run: true, exit_code: 0, install_target: "console", runtime_platform: "container-apps", database_placement: "postgres-aca", region: "westus3", resource_group: "rg-demo", completed_stages: [], skipped_stages: [], stage_timings: [] },
  };
  const live = (over = {}) => ({ ...idle(), phase: "review", request_id: "req-live", review: { ...exactReview(), id: "review-live" }, telemetry, dry_run, ...over });
  const app = await fixture(page, dryRun);
  await app.open();
  await expect(page.locator("#dryrun-stat")).toHaveText("No problem · 0 Azure changes");
  await expect(page.locator("#dryrun-help")).toContainText("Azure Policy");
  await expect(page.locator("#deploy-open")).not.toHaveClass(/secondary/);
  await expect(page.locator("#launch-edit")).toBeVisible();
  app.setAfterPost(live());
  await page.locator("#deploy-open").click();
  await expect.poll(() => app.posts.length).toBe(1);
  expect(app.posts[0].body).toEqual({ action: "install", payload: {} });
  await expect(page.locator("#deploy-ask-title")).toBeFocused();
  await expect(page.locator("#dryrun-stat")).toHaveText("No problem · 0 Azure changes");
  await expect(page.locator("#status-section")).toBeHidden();
  await page.locator("#approve").click();
  await expect.poll(() => app.posts.length).toBe(2);
  expect(app.posts[1].body).toMatchObject({ approved: true, review_id: "review-live", execute_live: true, installation_report: true });

  // The result belongs to its own values only.
  app.set(live({ dry_run: { ...dry_run, matches_plan: false } }));
  await app.refresh();
  await expect(page.locator("#dryrun-stat")).toHaveText("Inputs changed since the last run");
  await expect(page.locator("#dryrun-row")).toHaveAttribute("data-state", "");

  // Running it again needs a new plan too, and starts without another question.
  app.set(dryRun);
  await app.refresh();
  app.setAfterPost(live());
  await page.locator("#dryrun-start").click();
  await expect.poll(() => app.posts.length).toBe(4);
  expect(app.posts[2].body).toEqual({ action: "install", payload: {} });
  expect(app.posts[3].body).toMatchObject({ approved: true, review_id: "review-live" });
  expect(app.posts[3].body.execute_live).toBeUndefined();
});

test("estimated times come from measured stages only and count down while a stage runs", async ({ page }) => {
  const stageIds = ["providers_rg", "acr_images", "identities_rbac", "database", "entra_app", "runtime_infra", "db_migrations", "workloads_verify"];
  const time = (secondsAgo: number) => new Date(Date.now() - secondsAgo * 1000).toISOString();
  const working = (spent: number, over: Record<string, unknown> = {}) => ({
    ...idle(), phase: "working", action: "install", request_id: "req-est", message: "Working",
    execution: {
      job_id: "job-est", status: "running", dry_run: false, runtime_platform: "container-apps", database_placement: "postgres-aca",
      started_at: time(spent + 500), current_stage: "runtime_infra", completed_stages: stageIds.slice(0, 5),
      stage_timings: stageIds.map((id, i) => ({
        id, index: i + 1, title: id, title_ko: id, status: i < 5 ? "completed" : i === 5 ? "active" : "pending",
        started_at: i < 5 ? time(spent + 500) : i === 5 ? time(spent) : null, finished_at: i < 5 ? time(spent) : null,
      })), ...over,
    },
  });
  const app = await fixture(page, working(99));
  await app.open();
  const left = page.locator("#fact-remaining");
  const running = page.locator(".provision-stage--active");
  // 270 s of the running stage, 258 s and 193 s of the two pending stages.
  await expect(left).toHaveText("about 12 min left");
  await expect(running.locator(".stage-est")).toHaveText("/ about 6 min");
  await expect(page.locator(".provision-stage--pending .stage-est")).toHaveText(["about 4 min", "about 3 min"]);
  await expect(page.locator(".provision-stage--completed .stage-est")).toHaveCount(0);

  // The mark of the running stage moves only when motion is allowed.
  const motion = () => running.locator(".launch-mark").evaluate(el => getComputedStyle(el).animationName);
  expect(await motion()).toBe("setupLivePulse");
  await page.emulateMedia({ reducedMotion: "reduce" });
  expect(await motion()).toBe("none");

  app.set(working(1500));
  await app.refresh();
  await expect(running.locator(".stage-est")).toContainText("longer than estimated");
  await expect(left).toHaveText("about 8 min left");
  // On a phone the long time text wraps, not the name of the stage letter by letter.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator("#locale").selectOption("ko");
  const title = running.locator(".provision-stage-title");
  expect(await title.evaluate(el => el.getBoundingClientRect().width)).toBeGreaterThan(100);
  await page.locator("#locale").selectOption("en");
  await page.setViewportSize({ width: 1280, height: 900 });

  // No duration was measured for these AKS stages, so none is claimed.
  app.set(working(100, { runtime_platform: "aks", database_placement: "postgres-flex" }));
  await app.refresh();
  await expect(left).toBeHidden();
  await expect(page.locator(".stage-est")).toHaveCount(0);
  app.set(working(100, { dry_run: true }));
  await app.refresh();
  await expect(left).toBeHidden();
});

test("the running stage and its log stay on screen while the installation works", async ({ page }) => {
  const stageIds = ["providers_rg", "acr_images", "runtime_infra", "workloads_verify"];
  const time = (secondsAgo: number) => new Date(Date.now() - secondsAgo * 1000).toISOString();
  const entry = (seq: number, stage: string, message: string, level = "info") =>
    ({ seq, timestamp: time(200 - seq), level, stage, message });
  const working = (logSeq: number) => ({
    ...idle(), phase: "working", action: "install", request_id: "req-live", message: "[2/4] ACR & Container Images (job-live)", log_seq: logSeq, log_count: logSeq,
    telemetry: { deploy_stages: stageIds.map(id => ({ id, title: id, title_ko: id, desc: `${id} details`, desc_ko: id })) },
    execution: {
      job_id: "job-live", status: "running", dry_run: false, runtime_platform: "container-apps", started_at: time(200),
      current_stage: "acr_images", completed_stages: ["providers_rg"],
      stage_timings: stageIds.map((id, i) => ({
        id, index: i + 1, title: id, title_ko: id, status: i === 0 ? "completed" : i === 1 ? "active" : "pending",
        started_at: i < 2 ? time(200 - i * 100) : null, finished_at: i === 0 ? time(100) : null,
      })),
    },
  });
  const app = await fixture(page, working(3));
  const lines = [entry(1, "providers_rg", "Providers ready"), entry(2, "acr_images", "Importing images"), entry(3, "acr_images", "Waiting for RBAC", "warn")];
  app.setLogs(lines);
  await app.open();
  const box = page.locator("#live-console");
  const rows = box.locator(".log-row");
  await expect(box).toBeVisible();
  await expect(box).toHaveAttribute("data-live", "true");
  await expect(page.locator("#live-console-state")).toHaveText("Live");
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(2)).toContainText("WARN Waiting for RBAC");
  // The stage name is shown above the first of its lines only.
  await expect(rows.nth(1)).toHaveAttribute("data-first", "true");
  await expect(rows.nth(2)).toHaveAttribute("data-first", "false");
  await expect(box.locator(".live-console-tail .dots6 i")).toHaveCount(6);
  // Exactly one stage is marked as running, and the summary names it.
  await expect(page.locator(".provision-stage--active")).toHaveCount(1);
  await expect(page.locator("#stage-progress-step")).toContainText("stage 2 of 4");
  // A warning is no progress. It stays in the log, however long it is, and the layout does not move.
  await expect(page.locator("#run-line-text")).toHaveText("Importing images");
  const stopHeight = () => page.locator("#abort-bootstrap").evaluate(el => el.getBoundingClientRect().height);
  const oneLine = await stopHeight();
  lines[1] = entry(2, "acr_images", `Importing ${"a long list of images ".repeat(30)}`);
  app.setLogs(lines);
  await app.refresh();
  await page.locator("#log-level-filter").selectOption("all");
  await expect.poll(async () => (await page.locator("#run-line-text").innerText()).length).toBe(160);
  expect(await stopHeight()).toBe(oneLine);

  // A blocked firewall stops the progress, so the card says what to allow, and the notice leaves afterwards.
  const notice = page.locator("#run-wait");
  await expect(notice).toBeHidden();
  app.setLogs([...lines, entry(4, "acr_images", "the installation waits, because Azure cannot start containers while mcr.example is blocked. Allow TCP 443 to it for 10.1.0.0/24 on the firewall at 10.0.0.4. The installation then continues by itself (4 of 60 minutes).", "warn")]);
  app.set(working(4));
  await app.refresh();
  await expect(notice).toContainText("The firewall at 10.0.0.4 blocks mcr.example. Allow TCP 443 from 10.1.0.0/24");
  await expect(notice).toContainText("56 more minutes");
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.setViewportSize({ width: 1280, height: 720 });
  app.setLogs([...lines, entry(5, "acr_images", "The essential addresses answer now. The installation continues.")]);
  app.set(working(5));
  await app.refresh();
  await expect(notice).toBeHidden();

  // Reading older lines is not interrupted; a button leads back to the newest line.
  app.setLogs([...lines, ...Array.from({ length: 60 }, (_, i) => entry(i + 4, "acr_images", `Layer ${i + 1} copied`))]);
  app.set(working(63));
  await expect(rows).toHaveCount(63, { timeout: 15_000 });
  const fromEnd = () => page.locator("#live-console-body").evaluate(el => el.scrollHeight - el.scrollTop - el.clientHeight);
  await expect.poll(fromEnd).toBeLessThan(2);
  await page.locator("#live-console-body").evaluate(el => { el.scrollTop = 0; });
  await expect.poll(fromEnd).toBeGreaterThan(100);
  app.setLogs([...lines, ...Array.from({ length: 61 }, (_, i) => entry(i + 4, "acr_images", `Layer ${i + 1} copied`))]);
  app.set(working(64));
  await expect(page.locator("#live-console-follow")).toBeVisible({ timeout: 15_000 });
  expect(await page.locator("#live-console-body").evaluate(el => el.scrollTop)).toBe(0);
  await page.locator("#live-console-follow").click();
  await expect.poll(fromEnd).toBeLessThan(2);
  await expect(page.locator("#live-console-follow")).toBeHidden();

  await page.locator("#log-level-filter").selectOption("warn");
  await expect(rows).toHaveCount(1);
  await page.emulateMedia({ reducedMotion: "reduce" });
  expect(await box.locator(".live-console-tail .dots6 i").first().evaluate(el => getComputedStyle(el).animationName)).toBe("none");

  // The hub reports the running stage in English; the Korean wizard shows its Korean name.
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#message")).toHaveText("[2/4] ACR 및 컨테이너 이미지 준비 (job-live)");
  for (const [message, shown] of [
    ["Bootstrap execution failed (exit_code=1, category=azure_quota at stage 'Network & Runtime Infrastructure'): Raise the quota.",
      "설치가 실패했습니다 (단계 '네트워크 및 런타임 인프라' · 원인 azure_quota · 종료 코드 1). 아래 조치 안내를 확인하세요."],
    ["Bootstrap execution failed (exit_code=1). Inspect execution log tail before resuming.",
      "설치가 실패했습니다 (종료 코드 1). 다시 시작하기 전에 실행 로그의 마지막 부분을 확인하세요."],
    ["Admin handoff required (entra_app_permission_denied at stage 'Entra ID Authentication'): Ask an administrator.",
      "관리자 작업이 필요합니다 (단계 'Entra ID 인증 앱 구성' · 원인 entra_app_permission_denied). 아래 조치 안내를 확인하세요."],
  ]) {
    app.set({ ...working(64), message });
    await expect(page.locator("#message")).toHaveText(shown, { timeout: 15_000 });
  }
});

test("a wrong value is shown before the deployment, with or without a dry run", async ({ page }) => {
  const state = {
    ...idle(), phase: "unverified", request_id: "req-dryrun-fix", action: "install", message: "Dry-run plan verified.",
    execution: { job_id: "job-dry-fix", status: "succeeded", dry_run: true, runtime_platform: "container-apps", database_placement: "postgres-aca", region: "koreacentral", resource_group: "rg-fdai" },
  };
  const checks = [
    { id: "azure-rbac-delegation", label: "Roles", status: "fail", detail: "A role is missing.", action_commands: "az role assignment create" },
    { id: "entra-app-registration", label: "App", status: "fail", reference: false, detail: "The Entra tenant has no app.", detail_ko: "Entra 테넌트에 앱이 없습니다." },
  ];
  const app = await fixture(page, state, { schema_version: "fdai.bootstrap-preflight.v1", toolchain: {}, checks });
  await app.open();
  await expect(page.locator("#prereq-stat")).toHaveText("1 to correct");
  await expect(page.locator("#prereq-help")).toContainText("The installation stops until you correct the values");
  app.set({ ...idle(), phase: "review", request_id: "req-live", review: exactReview(), telemetry: { execute_live_enabled: true } });
  await app.refresh();
  await expect(page.locator("#deploy-open")).toHaveText("Deploy anyway");
  await page.locator("#locale").selectOption("ko");
  await expect(page.locator("#prereq-stat")).toHaveText("고쳐야 할 항목 1건");
  await expect(page.locator("#prereq-list li").first()).toContainText("Entra 테넌트에 앱이 없습니다.");
});

test("a release in the address that is not a version does not enter the list", async ({ page }) => {
  const app = await fixture(page, { ...idle(), guided_profile: guidedProfile });
  await app.open("?release=not-a-version");
  await expect(page.locator("#release-version-select")).toBeAttached();
  await expect(page.locator("#release-version-select")).not.toContainText("not-a-version");
});

test.describe("the screens of a started installation", () => {
  const stageIds = ["providers_rg", "acr_images", "identities_rbac", "database", "entra_app", "runtime_infra", "db_migrations", "workloads_verify"];
  const run = (phase: string, status: string, over: Record<string, unknown> = {}) => ({
    ...idle(), phase, action: "install", request_id: "req-run", message: "Working",
    telemetry: { resume_checkpoint: { can_resume_in_place: true, resume_from_stage: "runtime_infra", completed_count: 5, total_stages: 8 } },
    execution: {
      job_id: "job-run", status, dry_run: false, runtime_platform: "container-apps", database_placement: "postgres-aca", region: "koreacentral", resource_group: "rg-run",
      started_at: "2026-12-22T06:00:00Z", finished_at: status === "running" ? null : "2026-12-22T06:05:05Z",
      current_stage: status === "succeeded" ? null : "runtime_infra", failed_stage: status === "failed" ? "runtime_infra" : null,
      completed_stages: status === "succeeded" ? stageIds : stageIds.slice(0, 5),
      stage_timings: stageIds.map((id, i) => ({ id, index: i + 1, title: id, title_ko: id,
        status: i < 5 || status === "succeeded" ? "completed" : i === 5 ? ({ running: "active", failed: "failed" }[status] || "blocked") : "pending" })),
    },
    ...over,
  });

  test("a running installation asks once before it stops, and a stopped one can continue", async ({ page }) => {
    const app = await fixture(page, run("working", "running"));
    await app.open();
    await expect(page.locator("#run-heading")).toHaveText("Installing");
    await expect(page.locator("#launch-place")).toHaveText("rg-run · koreacentral");
    await expect(page.locator("#failure-diagnosis-card")).toBeHidden();

    const ask = page.locator("#abort-confirm-panel");
    await page.locator("#abort-bootstrap").click();
    await expect(ask).toContainText("You can continue from stage 6 later.");
    await expect(page.locator("#abort-ask-title")).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(ask).toBeHidden();
    await expect(page.locator("#abort-bootstrap")).toBeFocused();
    expect(app.posts).toHaveLength(0);

    app.setAfterPost(run("interrupted", "cancelled", { error_code: "operator_aborted" }));
    await page.locator("#abort-bootstrap").click();
    await page.locator("#abort-confirm-submit").click();
    await expect.poll(() => app.posts.length).toBe(1);
    expect(app.posts[0].body).toMatchObject({ confirmation: "ABORT" });
    await expect(page.locator("#run-heading")).toHaveText("You stopped the installation");
    await expect(page.locator("#failure-diag-heading")).toHaveText("You can continue from stage 6");
    await expect(page.locator("#failure-diag-text")).toContainText("cost money");
    await expect(page.locator("#recovery-edit")).toBeHidden();
    await page.locator("#resume").click();
    await expect.poll(() => app.posts.length).toBe(2);
    expect(app.posts[1].body).toEqual({ action: "resume", payload: {} });
  });

  test("a failed installation says why it stopped, how to continue and what Azure answered", async ({ page }) => {
    const app = await fixture(page, run("failed", "failed", { error_code: "executor_exit_1", last_failure_diagnosis: {
      category: "azure_quota", remediation: "Raise the quota.", remediation_ko: "Azure 할당량이 부족합니다. 할당량을 늘린 뒤 다시 시도하세요.", error_detail: "(QuotaExceeded) Current Limit: 10" } }));
    await app.open();
    await page.locator("#locale").selectOption("ko");
    await expect(page.locator("#run-heading")).toHaveText("설치가 6단계에서 멈췄습니다");
    await expect(page.locator("#failure-diag-heading")).toHaveText("Azure 할당량이 부족합니다");
    // The title is not repeated in the text below it.
    await expect(page.locator("#failure-diag-text")).toHaveText("할당량을 늘린 뒤 다시 시도하세요.");
    await expect(page.locator("#failure-error-detail-code")).toBeVisible();
    await expect(page.locator("#failure-error-detail-code")).toContainText("Current Limit: 10");
    await expect(page.locator("#resume")).toHaveText("6단계부터 다시 시작");
    await page.locator("#recovery-section > summary").click();
    await expect(page.locator("#error-code")).toHaveText("executor_exit_1 · azure_quota");
    await expect(page.locator(".provision-stage--failed")).toContainText("멈춤");
    const detail = page.locator("#resume-checkpoint-detail");
    await expect(detail).toHaveText("완료된 5단계는 확인만 하고 건너뜁니다.");
    const checkpoint = { can_resume_in_place: true, resume_from_stage: "runtime_infra", completed_count: 5, total_stages: 8, persisted_across_restart: true };
    app.set(run("failed", "failed", { error_code: "hub_restarted_during_execution", telemetry: { resume_checkpoint: checkpoint },
      message: "Lifecycle Hub restarted while deployment was in progress. Resume from the retained stage checkpoint below." }));
    await app.refresh();
    await expect(page.locator("#failure-diag-heading")).toHaveText("설치 중에 Lifecycle Hub가 다시 시작되었습니다");
    await expect(page.locator("#failure-diag-text")).toHaveText("배포 중에 Lifecycle Hub가 다시 시작되었습니다. 아래에서 멈춘 단계부터 다시 시작하세요.");
    await expect(detail).toContainText("Hub를 다시 시작한 뒤에도");
  });

  // A failed installation in a private network whose cause can be a blocked address.
  const imageFailure = { category: "acr_pull_rbac_propagation", remediation: "Wait, then resume.", remediation_ko: "잠시 뒤 작업을 재개하세요.", error_detail: "ERROR: Failed to pull image: i/o timeout" };
  const failedNetwork = (test: Record<string, unknown> = {}, over: Record<string, unknown> = {}) => {
    const base = run("failed", "failed", { error_code: "executor_exit_1", last_failure_diagnosis: imageFailure, telemetry: {
      execute_live_enabled: true, resume_checkpoint: { can_resume_in_place: true, resume_from_stage: "runtime_infra", completed_count: 5, total_stages: 8 } } });
    return {
      ...base, execution: { ...base.execution, review_id: "review-failed" },
      guided_profile: { ...guidedProfile, network_access_mode: "private-backends", subscription_name: "Spoke", ...udr },
      network_test: { applies: true, after_failure: true, recommended: true, can_run: true, job: null, result: null, diagnosis: null, progress: null, ...test }, ...over,
    };
  };
  const blockedCheck = { id: "network:channel:mcr.microsoft.com", label: "Outbound channel: mcr.microsoft.com", status: "fail", detail: "TCP 443 timed out." };
  const blocked = failedNetwork({ job: { status: "failed" }, result: { status: "fail", matches_plan: true, checks: [blockedCheck] },
    diagnosis: { category: "network_channel_blocked", remediation: "Allow it.", remediation_ko: "허용하세요." } });

  test("a failed network test shows the details for the network team and copies them", async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    const host = "a-long-registry-name.koreacentral.data.registry.example.com";
    const evidence = [
      { kind: "probe", addresses: ["10.20.0.196"], dns_servers: ["10.9.0.53"] },
      { kind: "channel", host: "mcr.microsoft.com", required: true, stage: "tcp", curl_exit: "28", ip: "198.51.100.7", attempts: 21, dns_ms: 13, tcp_ms: null, tls_ms: null, error: "Connection timed out after 8001 milliseconds" },
      { kind: "channel", host, required: true, stage: "tls-silent", curl_exit: "28", ip: "198.51.100.8", attempts: 21, dns_ms: 9, tcp_ms: 12, tls_ms: null, error: "Connection timed out after 8002 milliseconds" },
      { kind: "channel", host: "ghcr.io", required: true, stage: "ok", curl_exit: "0", ip: "198.51.100.9", attempts: 1, dns_ms: 8, tcp_ms: 13, tls_ms: 37, error: "" },
      { kind: "vnet", name: "vnet-spoke", ranges: ["10.20.0.0/24"], dns_servers: ["10.9.0.53"] },
      { kind: "peering", side: "fdai", name: "vnet-spoke_to_vnet-hub", state: "Connected", vnet_access: true, forwarded_traffic: true },
      { kind: "peering", side: "hub", unread: true, error: "(AuthorizationFailed) The client does not have authorization" },
      { kind: "route", subnet: "snet-fdai-probe", table: "rt-spoke", routes: [{ prefix: "0.0.0.0/0", type: "VirtualAppliance", next_hop: "10.9.0.4" }] },
      { kind: "container", address: "10.20.0.196", state: "Terminated", exit_code: 0, events: [], logs_error: "" },
    ];
    const silent = { ...blockedCheck, id: `network:channel:${host}`, detail: `${host}: The TCP connection opens, but no TLS answer comes back.`, detail_ko: `${host}: TCP 연결은 되지만 TLS 응답이 돌아오지 않습니다.` };
    const result = { status: "fail", matches_plan: true, tested_at: "2026-12-28T05:11:09Z", checks: [blockedCheck, silent], evidence };
    const failed = failedNetwork({ job: { status: "failed" }, result, diagnosis: { category: "network_channel_blocked", remediation: "Allow it.", remediation_ko: "허용하세요." } });
    const app = await fixture(page, failed);
    const box = page.locator("#network-test-evidence"), report = page.locator("#network-test-evidence-text");
    for (const width of [390, 1280]) {
      await page.setViewportSize({ width, height: 900 });
      await app.open();
      await page.locator("#locale").selectOption("ko");
      await expect(box).toBeVisible();
      await expect(box.locator("strong")).toHaveText("네트워크 담당자에게 전달할 상세 내용");
      await expect(report).toContainText("출발지 대역(FDAI VNet): 10.20.0.0/24");
      // The block follows the failed addresses, and nothing leaves the page or the block.
      expect(await box.evaluate(node => node.previousElementSibling?.id)).toBe("network-test-blocked");
      expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);
      expect(await report.evaluate(node => node.scrollWidth - node.clientWidth)).toBeLessThanOrEqual(1);
      // The short advice about port 443 would be wrong for the address that already connects.
      await expect(page.locator("#network-test-help")).toHaveText("허용하세요.");
    }
    await page.locator("#network-copy-evidence").click();
    await expect(page.locator("#network-copy-evidence")).toHaveText("복사됨!");
    const copied = await page.evaluate(() => navigator.clipboard.readText());
    expect(copied).toBe(await report.textContent());
    await page.locator("#locale").selectOption("en");
    await expect(report).toContainText("Search the firewall log for source 10.20.0.0/24, destination port 443");

    // Without facts, or with a passed test, there is no block.
    app.set(blocked);
    await app.refresh();
    await expect(box).toBeHidden();
  });

  test("a failed installation can test the network again and keeps its record and its resume point", async ({ page }) => {
    const app = await fixture(page, failedNetwork());
    await app.open();
    const card = page.locator("#run-network-card");
    const start = page.locator("#network-test-run");
    const resume = page.locator("#resume");
    const stat = page.locator("#network-test-badge");
    await expect(card).toBeVisible();
    await expect(page.locator("#network-test-tag")).toHaveText("Recommended");
    await expect(stat).toHaveText("about 2 to 5 min");
    await expect(page.locator("#network-test-help")).toContainText('The installation record and "Resume from stage 6" stay as they are.');
    await expect(start).toHaveText("Test the network again");
    // The test is an offer. Resume stays the filled button.
    await expect(start).toHaveClass(/secondary/);
    await expect(resume).not.toHaveClass(/secondary/);

    // It creates resources, so it asks first. A cancelled question sends nothing.
    await start.click();
    await expect(page.locator("#network-test-confirm-text")).toBeFocused();
    await expect(page.locator("#network-test-confirm-text")).toContainText("resource group rg-run under the subscription Spoke");
    await expect(resume).toHaveClass(/secondary/);
    await page.locator("#network-test-dismiss").click();
    await expect(start).toBeFocused();
    await expect(resume).not.toHaveClass(/secondary/);
    expect(app.posts).toHaveLength(0);

    const steps = ["hub", "vnet", "peering", "route", "subnets", "probe", "channels", "cleanup"];
    app.setAfterPost(failedNetwork({ job: { status: "running", started_at: new Date().toISOString() }, progress: { steps, step: "channels", checks: [] } }));
    await start.click();
    await page.locator("#network-test-approve").click();
    await expect.poll(() => app.posts.length).toBe(1);
    expect(app.posts[0].body).toEqual({ action: "prepare_network", payload: { review_id: "review-failed", confirm_create_resources: true, firewall_features: [] } });
    await expect(stat).toHaveText("Testing · step 8 of 9");
    await expect(page.locator("#run-heading")).toHaveText("The installation stopped at stage 6");
    await expect(page.locator("#failure-diag-heading")).toHaveText("The container image could not be downloaded");
    for (const id of ["#resume", "#recovery-edit", "#reset", "#inspect"]) await expect(page.locator(id)).toBeDisabled();
    await expect(page.locator("#network-log-slot #live-console")).toBeVisible();

    // The page polls while the test runs, so the blocked address appears without a refresh.
    app.set(blocked);
    await expect(stat).toHaveText("Cannot reach 1 address");
    await expect(page.locator("#network-test-help")).toContainText("the installation can stop at the same stage again");
    await expect(page.locator("#network-test-blocked li")).toHaveText(["mcr.microsoft.comTCP 443 timed out."]);
    await expect(page.locator("#network-copy-blocked")).toBeVisible();
    await expect(page.locator("#run-board #live-console")).toHaveCount(1);
    await expect(start).toHaveText("Test again");
    await expect(start).not.toHaveClass(/secondary/);
    // The operator can still resume.
    await expect(resume).toHaveClass(/secondary/);
    await expect(resume).toBeEnabled();

    app.set(failedNetwork({ job: { status: "succeeded" }, result: { status: "pass", matches_plan: true, checks: [{ ...blockedCheck, status: "pass" }] } }));
    await app.refresh();
    await expect(stat).toHaveText("Passed · all 1 working");
    await expect(page.locator("#network-test-help")).toContainText("Every required address can be reached.");
    await expect(start).toHaveClass(/secondary/);
    await expect(resume).not.toHaveClass(/secondary/);
    await resume.click();
    await expect.poll(() => app.posts.length).toBe(2);
    expect(app.posts[1].body).toEqual({ action: "resume", payload: {} });
  });

  test("the network test of a failed installation can be stopped, and it leaves other failures alone", async ({ page }) => {
    const app = await fixture(page, failedNetwork({ job: { status: "running", started_at: new Date().toISOString() }, progress: { steps: ["hub"], step: "hub", checks: [] } }));
    await app.open();
    app.setAfterPost(failedNetwork({ job: { status: "cancelled" } }));
    await page.locator("#network-test-stop").click();
    await expect.poll(() => app.posts.length).toBe(1);
    expect(app.posts[0].body).toMatchObject({ action: "cancel" });
    await expect(page.locator("#network-test-badge")).toHaveText("Stopped");
    await expect(page.locator("#failure-diag-heading")).toHaveText("The container image could not be downloaded");
    await expect(page.locator("#resume")).toBeEnabled();

    app.set(failedNetwork({ applies: false, after_failure: false }, { last_failure_diagnosis: { category: "azure_quota", remediation: "Raise the quota." } }));
    await app.refresh();
    await expect(page.locator("#failure-diag-heading")).toHaveText("The Azure quota is too low");
    await expect(page.locator("#run-network-card")).toBeHidden();

    // A new plan has the same row back between the prerequisites and the dry run.
    const review = { ...exactReview(), target: { resource_group: "rg-spoke", subscription_name: "Spoke", network_access_mode: "private-backends", ...udr } };
    app.set(failedNetwork({ after_failure: false }, { phase: "review", execution: null, last_failure_diagnosis: null, error_code: null, request_id: "req-net", review }));
    await app.refresh();
    await expect(page.locator("#checks-network-slot > #network-test-card")).toBeVisible();
    await expect(page.locator("#network-test-help")).toContainText("before you deploy");
  });

  for (const width of [390, 1280]) {
    test(`the network test of a failed installation fits a ${width} px page in Korean`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      const app = await fixture(page, blocked);
      await app.open();
      await page.locator("#locale").selectOption("ko");
      await expect(page.locator("#network-test-badge")).toHaveText("주소 1개에 연결하지 못했습니다");
      await expect(page.locator("#network-test-help")).toContainText("또 멈출 수 있습니다");
      await expect(page.locator("#network-test-run")).toHaveText("다시 테스트");
      expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);
      app.set(failedNetwork({ job: { status: "running", started_at: new Date(Date.now() - 72_000).toISOString() }, progress: { steps: ["hub"], step: "hub", checks: [] } }));
      await app.refresh();
      await expect(page.locator("#network-test-now")).toContainText(/1분 1\d초/);
      expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1);
    });
  }

  test("a finished installation keeps its record in the last step and in Step 3", async ({ page }) => {
    const app = await fixture(page, run("ready", "succeeded", { deployment_ready: true, console_url: "https://console.example.invalid/" }));
    await app.open();
    await expect(page.locator("#ready-heading")).toHaveText("The installation is complete");
    await expect(page.locator("#ready-meta")).toContainText("took 5m 5s");
    await page.locator("#ready-record > summary").click();
    await expect(page.locator("#ready-section #provision-stages > li")).toHaveCount(8);
    await page.locator("#step-3 .step-trigger").click();
    await expect(page.locator("#run-heading")).toHaveText("The installation is complete");
    await expect(page.locator("#step-panel-3 #provision-stages > li")).toHaveCount(8);
  });
});
