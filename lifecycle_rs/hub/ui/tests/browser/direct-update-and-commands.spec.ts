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
    if (path === "/v1/azure-installations" && method === "GET") return ({ json: azureInstallations });
    if (path === "/v1/azure-installations/update/dry-run" && method === "POST") {
      return ({ status: 409, json: { error: "catalog_trust_not_configured" } });
    }
    return undefined;
  });
  await page.goto("https://hub.test/deploy?mode=upgrade&rg=rg-prod");
  await page.getByRole("button", { name: "Preview Plan (Dry-Run)" }).click();
  const alert = page.getByRole("alert").filter({ hasText: "Catalog trust is not configured" });
  await expect(alert).toBeVisible();
  await expect(alert.getByRole("link", { name: "Open catalog trust setup" })).toHaveAttribute("href", "/catalog");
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
