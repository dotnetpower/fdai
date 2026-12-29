import { expect, test, type Page, type Route } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

// Behavioural evidence for the Direct Update gating, abort confirmation, lifecycle command and
// destructive confirmation flows, against a fully intercepted Hub origin serving built bytes.

type Reply = { status?: number; json: unknown };
type Handler = (route: Route, path: string, method: string) => Promise<Reply | undefined> | Reply | undefined;

async function serveHub(page: Page, handler: Handler) {
  await page.route("https://hub.test/**", async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === "/auth/config") return route.fulfill({ json: { profile: "local-development" } });
    if (path.startsWith("/v1/") || path.startsWith("/setup/api/")) {
      const reply = await handler(route, path, request.method());
      return route.fulfill(reply ?? { status: 404, json: { error: "not_found" } });
    }
    const file = path.startsWith("/assets/") || path.startsWith("/brand/") ? path : "/index.html";
    return route.fulfill({
      body: await readFile(resolve("dist", `.${file}`)),
      contentType: file.endsWith(".js") ? "text/javascript" : file.endsWith(".css") ? "text/css"
        : file.endsWith(".svg") ? "image/svg+xml" : file.endsWith(".png") ? "image/png" : "text/html",
    });
  });
}

const azureInstallations = {
  remote_mode: false,
  local_execute_enabled: true,
  release_hub_url: "https://hub.msfdai.com",
  dev_channel_enabled: false,
  allowed_channels: ["RELEASE"],
  installations: [
    {
      resource_group: "rg-prod",
      subscription_id: "sub-1",
      region: "koreacentral",
      runtime: "aca",
      channel: "RELEASE",
      current_release: "0.5.6",
      workloads: [],
      lifecycle_agent_detected: false,
      source: "discovered",
      last_seen_at: "",
    },
  ],
  active_job: null,
};

function job(overrides: Record<string, unknown>) {
  return {
    job_id: "azupd-dry",
    phase: "ready",
    stage: "verify",
    stage_index: 7,
    stage_total: 7,
    dry_run: true,
    resource_group: "rg-prod",
    subscription_id: "sub-1",
    runtime: "aca",
    channel: "RELEASE",
    requested_version: null,
    resolved_version: "0.5.8",
    components: ["core-control-plane", "operator-service", "console-v1"],
    signature_verified: true,
    already_current: false,
    rollback_triggered: false,
    plan_items: [],
    started_at: "2026-12-24T00:00:00Z",
    message: "Dry-run plan ready",
    cli_command: "fdai-hub update-console --resource-group rg-prod --dry-run",
    logs: [],
    ...overrides,
  };
}

test("direct update requires a reviewed dry-run, replays its parameters, and confirms aborts by stage", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const updates: { path: string; body: Record<string, unknown> }[] = [];
  let aborts = 0;
  let liveStage = "migrate";
  await serveHub(page, async (route, path, method) => {
    if (path === "/v1/azure-installations" && method === "GET") return ({ json: azureInstallations });
    if (
      (path === "/v1/azure-installations/update/dry-run" || path === "/v1/azure-installations/update")
      && method === "POST"
    ) {
      const body = route.request().postDataJSON() as Record<string, unknown>;
      updates.push({ path, body });
      return ({
        json: path.endsWith("/dry-run")
          ? job({})
          : job({ job_id: "azupd-live", dry_run: false, phase: "running", stage: "migrate", stage_index: 5 }),
      });
    }
    if (path === "/v1/azure-installations/update/status") {
      return ({
        json: {
          remote_mode: false,
          local_execute_enabled: true,
          job: job({
            job_id: "azupd-live",
            dry_run: false,
            phase: "running",
            stage: liveStage,
            stage_index: liveStage === "migrate" ? 5 : 6,
          }),
        },
      });
    }
    if (path === "/v1/azure-installations/update/abort" && method === "POST") {
      aborts += 1;
      return ({ json: { aborted: true } });
    }
    return undefined;
  });

  await page.goto("https://hub.test/deploy?mode=upgrade&rg=rg-prod");
  const apply = page.getByRole("button", { name: "Apply Update Now" });
  await expect(apply).toBeDisabled();

  await page.getByRole("button", { name: "Preview Plan (Dry-Run)" }).click();
  await expect(page.getByText("Preflight Ready")).toBeVisible();
  expect(updates[0]).toMatchObject({
    path: "/v1/azure-installations/update/dry-run",
    body: { resource_group: "rg-prod", dry_run: true },
  });

  const proceed = page.getByRole("button", { name: "Proceed with Live Update" });
  const confirmInput = page.getByLabel(/Type the resource group name \(rg-prod\)/);
  await expect(proceed).toBeDisabled();
  await confirmInput.fill("rg-pro");
  await expect(proceed).toBeDisabled();
  await confirmInput.fill("rg-prod");
  await expect(proceed).toBeEnabled();

  // Diverging from the reviewed dry-run blocks the live run until the form is restored.
  await page.getByText("Advanced update options").click();
  const skip = page.getByLabel("Skip DB migrations (--skip-migrations)");
  await skip.check();
  await expect(page.getByText("The form no longer matches the reviewed Dry-Run.")).toBeVisible();
  await expect(proceed).toBeDisabled();
  await expect(apply).toBeDisabled();
  await skip.uncheck();
  await expect(proceed).toBeEnabled();

  await proceed.click();
  await expect.poll(() => updates.length).toBe(2);
  expect(updates[1]).toEqual({
    path: "/v1/azure-installations/update",
    body: {
      resource_group: "rg-prod",
      subscription_id: "sub-1",
      runtime: "aca",
      channel: "RELEASE",
      target_version: "0.5.8",
      components: ["core-control-plane", "operator-service", "console-v1"],
      dry_run: false,
      skip_migrations: false,
      allow_rollback: false,
      override_lifecycle_agent: false,
    },
  });

  // Abort is unavailable during DB migration.
  const cancel = page.getByRole("button", { name: "Cancel", exact: true });
  await expect(cancel).toBeDisabled();
  await expect(page.getByText("Cancel is disabled while DB migrations run")).toBeVisible();

  liveStage = "rollout";
  await expect(cancel).toBeEnabled({ timeout: 10_000 });
  await cancel.click();
  const dialog = page.getByRole("alertdialog");
  await expect(dialog).toContainText('Abort the update during the "Rollout" stage?');
  await dialog.getByRole("button", { name: "Keep running" }).click();
  expect(aborts).toBe(0);
  await cancel.click();
  await page.getByRole("button", { name: "Abort during Rollout" }).click();
  await expect.poll(() => aborts).toBe(1);
});

test("a reload keeps the reviewed Dry-Run with its options, and only for the job that the Hub still holds", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const live: Record<string, unknown>[] = [];
  let held: ReturnType<typeof job> | null = null;
  await serveHub(page, async (route, path, method) => {
    if (path === "/v1/azure-installations" && method === "GET") return ({ json: { ...azureInstallations, active_job: held } });
    if (path === "/v1/azure-installations/update/dry-run") {
      held = job({});
      return ({ json: held });
    }
    if (path === "/v1/azure-installations/update" && method === "POST") {
      live.push(route.request().postDataJSON() as Record<string, unknown>);
      return ({ json: job({ job_id: "azupd-live", dry_run: false, phase: "running", stage: "migrate", stage_index: 5 }) });
    }
    return undefined;
  });
  await page.goto("https://hub.test/deploy?mode=upgrade&rg=rg-prod");
  await page.getByText("Advanced update options").click();
  await page.getByLabel("Skip DB migrations (--skip-migrations)").check();
  await page.getByRole("button", { name: "Preview Plan (Dry-Run)" }).click();
  await expect(page.getByText("Preflight Ready")).toBeVisible();

  await page.goto("https://hub.test/deploy?mode=upgrade");
  await page.getByLabel(/Type the resource group name \(rg-prod\)/).fill("rg-prod");
  await page.getByRole("button", { name: "Proceed with Live Update" }).click();
  await expect.poll(() => live.length).toBe(1);
  expect(live[0]).toMatchObject({ resource_group: "rg-prod", target_version: "0.5.8", dry_run: false, skip_migrations: true });

  held = job({ job_id: "azupd-of-somebody-else" });
  await page.goto("https://hub.test/deploy?mode=upgrade");
  await expect(page.getByText("Preflight Ready")).toBeVisible();
  await expect(page.getByRole("button", { name: "Proceed with Live Update" })).toHaveCount(0);
});

test("a Dry-Run waits for the recorded installations and targets the resource group in the form", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const bodies: Record<string, unknown>[] = [];
  let answer = () => {};
  const answered = new Promise<void>(done => { answer = done; });
  await serveHub(page, async (route, path, method) => {
    if (path === "/v1/azure-installations" && method === "GET") {
      await answered;
      return ({ json: { ...azureInstallations, installations: [
        ...azureInstallations.installations,
        { ...azureInstallations.installations[0]!, resource_group: "rg-test", subscription_id: "sub-2", runtime: "aks" },
      ] } });
    }
    if (path === "/v1/azure-installations/update/dry-run" && method === "POST") {
      bodies.push(route.request().postDataJSON() as Record<string, unknown>);
      return ({ json: job({ resource_group: "rg-test", subscription_id: "sub-2", runtime: "aks" }) });
    }
    return undefined;
  });
  await page.goto("https://hub.test/deploy?mode=upgrade&rg=rg-prod");
  const preview = page.getByRole("button", { name: "Preview Plan (Dry-Run)" });
  await expect(page.getByText("Loading recorded installations...")).toBeVisible();
  await expect(preview).toBeDisabled();
  // The name typed while the list is loading decides the subscription, not the one of the link.
  await page.getByLabel("Target Resource Group").fill("rg-test");
  await expect(preview).toBeDisabled();

  answer();
  await expect(preview).toBeEnabled();
  await expect(page.getByText("Loading recorded installations...")).toHaveCount(0);
  await preview.click();
  await expect(page.getByText("Preflight Ready")).toBeVisible();
  expect(bodies).toHaveLength(1);
  expect(bodies[0]).toMatchObject({ resource_group: "rg-test", subscription_id: "sub-2", runtime: "aks" });
  await expect(page.getByText("The form no longer matches the reviewed Dry-Run.")).toHaveCount(0);
});

const SUB_A = "11111111-1111-1111-1111-111111111111";
const SUB_B = "22222222-2222-2222-2222-222222222222";

function fdai(resource_group: string, overrides: Record<string, unknown> = {}) {
  return { ...azureInstallations.installations[0]!, resource_group, subscription_id: SUB_A, ...overrides };
}

/** Serves the update page: `recorded` is known before the search, `search` answers the search. */
async function serveUpdatePage(page: Page, options: {
  recorded?: readonly unknown[];
  search: (body: Record<string, unknown>) => Reply | Promise<Reply>;
  bodies?: Record<string, unknown>[];
}) {
  const searches: Record<string, unknown>[] = [];
  await serveHub(page, async (route, path, method) => {
    if (path === "/v1/azure-installations" && method === "GET") {
      return ({ json: { ...azureInstallations, installations: options.recorded ?? [] } });
    }
    if (path === "/v1/azure-installations/discover") {
      const body = route.request().postDataJSON() as Record<string, unknown>;
      searches.push(body);
      return options.search(body);
    }
    if (path === "/setup/api/status") {
      return ({ json: {
        phase: "ready", deployment_ready: false, console_url: null, message: "",
        target_subscription_id: SUB_A,
        subscriptions: [{ id: SUB_A, name: "Production" }, { id: SUB_B, name: "Test" }],
      } });
    }
    if (path === "/v1/release-hub/catalog") {
      return ({ json: { endpoint: "https://hub.msfdai.com", releases: [
        { id: "0.5.8", state: "published", channels: ["RELEASE"] },
      ], release_details: { "0.5.8": { channels: ["RELEASE"], prebuilt_ready: true } }, channels: { RELEASE: "0.5.8" } } });
    }
    if (path === "/v1/azure-installations/update/dry-run" && method === "POST") {
      const body = route.request().postDataJSON() as Record<string, unknown>;
      options.bodies?.push(body);
      return ({ json: job({ resource_group: body.resource_group, subscription_id: body.subscription_id }) });
    }
    return undefined;
  });
  return searches;
}

function found(installations: readonly unknown[], extra: Record<string, unknown> = {}): Reply {
  return { json: { subscription_id: SUB_A, discovered_count: installations.length, warnings: [], installations, ...extra } };
}

test("the update page finds the installed FDAI by itself and the operator picks one", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const bodies: Record<string, unknown>[] = [];
  const names = ["rg-a", "rg-b", "rg-c", "rg-d", "rg-e", "rg-f", "rg-g"];
  const searches = await serveUpdatePage(page, {
    bodies,
    search: () => found([
      fdai("rg-newest", { current_release: "0.5.8" }),
      ...names.map((name) => fdai(name)),
      fdai("rg-kube", { runtime: "aks", current_release: null }),
    ]),
  });
  await page.goto("https://hub.test/deploy?mode=upgrade");
  const list = page.getByRole("group", { name: "Choose the FDAI to update" });
  const options = list.getByRole("radio");
  await expect(options).toHaveCount(9);
  expect(searches).toEqual([{ subscription_id: SUB_A }]);
  await expect(list.getByRole("status")).toHaveText("9 found, 7 can be updated.");
  // Several candidates: none is chosen for the operator, and nothing has to be typed.
  await expect(list.getByRole("radio", { checked: true })).toHaveCount(0);
  await expect(page.getByLabel("Target Resource Group")).toHaveCount(0);
  const preview = page.getByRole("button", { name: "Preview Plan (Dry-Run)" });
  await expect(preview).toBeDisabled();
  await expect(page.getByText("Choose the FDAI to update first.")).toBeVisible();
  // What can be updated comes first, what is already on the newest version last.
  await expect(list.getByRole("listitem").first()).toContainText("rg-a");
  await expect(list.getByRole("listitem").last()).toContainText("rg-newest");

  await list.getByRole("searchbox", { name: "Filter the list" }).fill("kube");
  await expect(options).toHaveCount(1);
  await list.getByRole("radio", { name: /rg-kube/ }).check();
  await list.getByRole("searchbox", { name: "Filter the list" }).fill("");
  await expect(list.getByRole("radio", { name: /rg-kube/ })).toBeChecked();
  await preview.click();
  await expect(page.getByText("Preflight Ready")).toBeVisible();
  expect(bodies[0]).toMatchObject({ resource_group: "rg-kube", subscription_id: SUB_A, runtime: "aks" });
});

test("a single FDAI is chosen by itself and another subscription can be searched", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const searches = await serveUpdatePage(page, {
    search: (body) => body.subscription_id === SUB_B
      ? found([fdai("rg-only"), fdai("rg-other", { subscription_id: SUB_B })], { subscription_id: SUB_B, discovered_count: 1 })
      : found([fdai("rg-only")]),
  });
  await page.goto("https://hub.test/deploy?mode=upgrade");
  await expect(page.getByRole("radio", { name: /rg-only/ })).toBeChecked();
  await expect(page.getByRole("button", { name: "Preview Plan (Dry-Run)" })).toBeEnabled();
  await page.getByLabel("Subscription to search").selectOption({ label: "Test" });
  await expect(page.getByRole("radio", { name: /rg-other/ })).toBeVisible();
  await expect(page.getByRole("radio", { name: /rg-only/ })).toHaveCount(0);
  expect(searches).toEqual([{ subscription_id: SUB_A }, { subscription_id: SUB_B }]);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});

test("a recorded FDAI that Azure no longer has stops being the target", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  let answer = () => {};
  const answered = new Promise<void>(done => { answer = done; });
  await serveUpdatePage(page, {
    recorded: [fdai("rg-gone"), fdai("rg-stays")],
    search: async () => { await answered; return found([fdai("rg-stays"), fdai("rg-new")]); },
  });
  await page.goto("https://hub.test/deploy?mode=upgrade");
  await expect(page.getByText("Checking Azure again. You can already use this list.")).toBeVisible();
  await page.getByRole("radio", { name: /rg-gone/ }).check();
  answer();
  await expect(page.getByText("rg-gone is no longer in Azure. Choose another FDAI.")).toBeVisible();
  await expect(page.getByRole("radio", { checked: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Preview Plan (Dry-Run)" })).toBeDisabled();
});

test("an existing FDAI is connected by finding it in Azure", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const all = [fdai("rg-b", { current_release: "0.5.8" }), fdai("rg-a", { console_url: "https://a.example.com" })];
  const searches = await serveUpdatePage(page, { search: () => found(all) });
  await page.goto("https://hub.test/deploy?mode=enroll");
  const list = page.getByRole("list", { name: "FDAI installed in Azure" });
  await expect(list.locator(":scope > li")).toHaveCount(2);
  await expect(list.locator(":scope > li").first()).toContainText("rg-a");
  await expect(list.getByRole("link", { name: "Open Console", exact: true })).toHaveAttribute("href", "https://a.example.com/");
  await expect(page.getByText("Everything in this list is connected.")).toBeVisible();
  // Nothing to name and nothing to run: the agent is an option that stays closed.
  await expect(page.getByRole("textbox")).toHaveCount(0);
  await expect(page.locator(".lc-code-block")).toBeHidden();
  expect(searches).toEqual([{ subscription_id: SUB_A }]);
  // The update page shows the same list without another search.
  await page.getByRole("button", { name: /Update existing FDAI/ }).click();
  await expect(page.getByRole("radio")).toHaveCount(2);
  expect(searches).toHaveLength(1);
});

test("an FDAI that the search does not see is connected by its resource group", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const searches = await serveUpdatePage(page, {
    search: (body) => body.resource_group === "rg-hidden" ? found([fdai("rg-hidden", { runtime: "aks" })]) : found([]),
  });
  await page.goto("https://hub.test/deploy?mode=enroll");
  const input = page.getByLabel("Resource group", { exact: true });
  await input.fill("rg-typo");
  await page.getByRole("button", { name: "Connect this one" }).click();
  await expect(page.getByText("No FDAI was found in rg-typo.")).toBeVisible();
  await input.fill("rg-hidden");
  await input.press("Enter");
  await expect(page.getByRole("list", { name: "FDAI installed in Azure" })).toContainText("rg-hidden");
  await expect(input).toHaveCount(0);
  expect(searches.at(-1)).toEqual({ resource_group: "rg-hidden", subscription_id: SUB_A });
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
});

test("the agent request is sent from the installed agent, and only where there is one", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await serveUpdatePage(page, {
    search: () => found([fdai("rg-kube", { runtime: "aks" }), fdai("rg-agent", { lifecycle_agent_detected: true }), fdai("rg-plain")]),
  });
  await page.goto("https://hub.test/deploy?mode=enroll&installation=rg-kube");
  const command = page.locator(".lc-code-block");
  await expect(command).toContainText("kubectl -n fdai exec");
  const choice = page.getByRole("combobox", { name: /^Installation/ });
  await choice.selectOption({ label: "rg-agent · ACA · has an agent" });
  await expect(command).toContainText("AT=(-g 'rg-agent'");
  await expect(command).toContainText("--key-file /state/agent-ed25519.pkcs8");
  await choice.selectOption({ label: "rg-plain · ACA" });
  await expect(page.getByText("This FDAI has no agent")).toBeVisible();
  await expect(command).toHaveCount(0);
});

for (const [name, reply, text] of [
  ["nothing is found", found([]), "No FDAI was found in this subscription."],
  ["the Azure CLI is signed out", { status: 502, json: { error: "azure_cli_unavailable" } }, "the Azure CLI is not signed in here"],
  ["Azure refuses the list", found([], { warnings: ["ACA discovery warning: AuthorizationFailed"] }), "AuthorizationFailed"],
] as const) {
  test(`the resource group can be typed when ${name}`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const bodies: Record<string, unknown>[] = [];
    await serveUpdatePage(page, { bodies, search: () => reply });
    await page.goto("https://hub.test/deploy?mode=upgrade");
    await expect(page.getByText(text)).toBeVisible();
    await page.getByLabel("Target Resource Group").fill("rg-typed");
    await page.getByRole("button", { name: "Preview Plan (Dry-Run)" }).click();
    await expect(page.getByText("Preflight Ready")).toBeVisible();
    expect(bodies[0]).toMatchObject({ resource_group: "rg-typed", subscription_id: SUB_A, runtime: "auto" });
  });
}

test("a Dry-Run stays available when the recorded installations cannot be read", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const bodies: Record<string, unknown>[] = [];
  await serveHub(page, async (route, path, method) => {
    if (path === "/v1/azure-installations" && method === "GET") return ({ status: 500, json: { error: "internal" } });
    if (path === "/v1/azure-installations/update/dry-run" && method === "POST") {
      bodies.push(route.request().postDataJSON() as Record<string, unknown>);
      return ({ json: job({}) });
    }
    return undefined;
  });
  await page.goto("https://hub.test/deploy?mode=upgrade&rg=rg-prod");
  await page.getByRole("button", { name: "Preview Plan (Dry-Run)" }).click();
  await expect(page.getByText("Preflight Ready")).toBeVisible();
  expect(bodies).toHaveLength(1);
  expect(bodies[0]).toMatchObject({ resource_group: "rg-prod" });
});

test("catalog trust rejection is localized and the CLI fallback carries the signing key and subscription", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await serveHub(page, async (route, path, method) => {
    if (path === "/v1/azure-installations" && method === "GET") return ({ json: { ...azureInstallations, release_hub_url: "https://releases.example.com" } });
    if (path === "/v1/azure-installations/update/dry-run" && method === "POST") {
      return ({ status: 409, json: { error: "catalog_trust_not_configured" } });
    }
    return undefined;
  });
  await page.goto("https://hub.test/deploy?mode=upgrade&rg=rg-prod");
  await page.getByRole("button", { name: "Preview Plan (Dry-Run)" }).click();
  const alert = page.getByRole("alert").filter({ hasText: "has no public key to check its signature" });
  await expect(alert).toBeVisible();
  await expect(alert.getByRole("link", { name: "Register the public key" })).toHaveAttribute("href", "/catalog");
  await expect(alert.getByRole("link", { name: "See the key in Release Hub" })).toHaveAttribute("href", /\/#\/trust$/);
  const cli = page.locator(".lc-cli-panel pre");
  await expect(cli).toContainText("--hub-public-key <RELEASE_HUB_PUBLIC_KEY_B64>");
  await expect(cli).toContainText("--subscription sub-1");
});

test("break-glass commands default to no bypass, need a typed phrase, and retry with the same command id", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const writes: Record<string, unknown>[] = [];
  let listFails = true;
  await serveHub(page, async (route, path, method) => {
    if (path === "/v1/installations" && method === "GET") {
      return ({
        json: {
          installations: [
            {
              installation_id: "prod-korea",
              channel: "RELEASE",
              version_range: ">=0.5.0",
              current_release: "0.5.6",
              target_release_id: null,
              outcome: null,
              health: null,
              next_window_starts_at: null,
              next_window_ends_at: null,
            },
          ],
        },
      });
    }
    if (path === "/v1/commands") {
      if (listFails) return ({ status: 503, json: { error: "database_unavailable" } });
      return ({ json: { commands: [] } });
    }
    if (path === "/v1/installations/prod-korea/commands" && method === "POST") {
      writes.push(route.request().postDataJSON() as Record<string, unknown>);
      if (writes.length === 1) return ({ status: 500, json: { error: "storage_unavailable" } });
      return ({ status: 201, json: { ...writes.at(-1), installation_id: "prod-korea", reconciles_to_git_on_expiry: true } });
    }
    return undefined;
  });

  await page.goto("https://hub.test/commands");
  await expect(page.getByRole("alert").filter({ hasText: "Could not load lifecycle commands" })).toBeVisible();
  await expect(page.getByText("No authority-lowering or break-glass commands recorded yet.")).toHaveCount(0);

  await page.getByLabel("Command action", { exact: true }).selectOption("break-glass");
  await page.getByLabel("Command installation", { exact: true }).selectOption("prod-korea");
  await page.getByLabel("Reason code", { exact: true }).fill("emergency_scale_out");
  await expect(page.getByLabel("maintenance-window")).not.toBeChecked();
  await expect(page.getByLabel("suppression-window")).not.toBeChecked();
  await expect(page.getByRole("button", { name: "Fill reviewed confirmation" })).toHaveCount(0);
  await page.getByLabel("maintenance-window").check();

  const phrase = "command break-glass prod-korea installation bypass maintenance-window for 2h";
  await expect(page.locator(".confirmation-phrase code")).toHaveText(phrase);
  const submit = page.getByRole("button", { name: "Issue break-glass command" });
  await expect(submit).toBeDisabled();
  await page.getByLabel("Exact confirmation", { exact: true }).fill(phrase);
  listFails = false;
  await submit.click();
  await expect(page.getByRole("alert").filter({ hasText: "The command was not confirmed" })).toBeVisible();
  await submit.click();
  await expect(page.getByRole("status").filter({ hasText: "Issued expiring break-glass command" })).toBeVisible();

  expect(writes).toHaveLength(2);
  expect(writes[0]!.command_id).toBe(writes[1]!.command_id);
  expect(writes[1]).toMatchObject({
    kind: "break-glass",
    confirmation: "prod-korea",
    bypass_scopes: ["maintenance-window"],
  });
});

test("destructive confirmations require typing the installation id and send the plan-bound confirmation", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const decisions: Record<string, unknown>[] = [];
  await serveHub(page, async (route, path, method) => {
    if (path === "/v1/confirmations") {
      return ({
        json: {
          confirmations: [
            {
              installation_id: "prod-korea",
              plan_id: "plan-0043",
              exact_plan_digest: "b".repeat(64),
              change_kind: "uninstall",
              title: "prod-korea · uninstall",
              summary: "Removes all FDAI resources",
              impact: "All workloads are deleted.",
              replace_count: 0,
              delete_count: 4,
              affected_addresses: ["module.core"],
              foundation_ownership_verified: true,
              within_local_envelope: true,
              dry_run_succeeded: true,
              status: decisions.length > 0 ? "confirmed" : "pending",
              plan_current: true,
              created_at: "2026-10-26T00:00:00Z",
              decided_by: null,
              decided_at: null,
              decision_reason: null,
            },
          ],
        },
      });
    }
    if (path === "/v1/installations/prod-korea/plans/plan-0043/confirmations/decision" && method === "POST") {
      decisions.push(route.request().postDataJSON() as Record<string, unknown>);
      return ({ json: { installation_id: "prod-korea", plan_id: "plan-0043", status: "confirmed" } });
    }
    return undefined;
  });

  await page.goto("https://hub.test/confirmations");
  await expect(page.getByRole("button", { name: "Fill reviewed confirmation" })).toHaveCount(0);
  const submit = page.getByRole("button", { name: "Confirm replacement" });
  await expect(submit).toBeDisabled();
  await page.getByLabel("Exact confirmation phrase").fill("prod-korea");
  await expect(submit).toBeEnabled();
  await submit.click();
  await expect.poll(() => decisions.length).toBe(1);
  expect(decisions[0]).toMatchObject({ decision: "confirm", confirmation: "plan-0043" });
});
