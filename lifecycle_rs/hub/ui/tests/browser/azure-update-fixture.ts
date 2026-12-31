// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { Page, Route } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

// A Hub with one private installation behind a firewall. The update moves along when a test changes `job`.

export const SUB = "11111111-1111-1111-1111-111111111111";
export const GROUP = "rg-fdai-prod";
const APPS = [
  ["core-control-plane", "fdai-ca-core-prd", "fdai-core-control-plane"],
  ["operator-service", "fdai-ca-ops-prd", "fdai-operator-service"],
  ["console-v1", "fdai-ca-web-prd", "fdai-console-v1"],
] as const;

export function resources(overrides: Record<string, unknown> = {}) {
  const row = (type: string, name: string) => ({ type, name });
  return {
    subscription_id: SUB,
    subscription_name: "Production Subscription",
    resource_group: GROUP,
    resources: [
      ...["fdai-ca-core-prd", "fdai-ca-ops-prd", "fdai-ca-pg-prd", "fdai-ca-web-prd"].map((name) => row("microsoft.app/containerapps", name)),
      row("microsoft.app/managedenvironments", "fdai-cae-prd"),
      row("microsoft.cognitiveservices/accounts", "fdai-oai-prd"),
      row("microsoft.containerregistry/registries", "fdaiprdcr"),
      row("microsoft.keyvault/vaults", "fdai-kv-prd"),
      row("microsoft.logic/workflows", "logic-fdai-mail"),
      row("microsoft.network/networkinterfaces", "fdai-pe-kv-prd.nic"),
      ...["kv", "ai", "acr", "file"].map((name) => row("microsoft.network/privateendpoints", `fdai-pe-${name}-prd`)),
      row("microsoft.network/routetables", "rt-fdai-vnet-prd"),
      row("microsoft.network/virtualnetworks", "fdai-vnet-prd"),
      row("microsoft.operationalinsights/workspaces", "fdai-log-prd"),
      row("microsoft.storage/storageaccounts", "fdaiprdsa"),
    ],
    apps: [
      ...APPS.map(([component, name, image]) => ({ component, name, state: "Running", image: `fdaiprdcr.azurecr.io/${image}:0.7.0`, version: "0.7.0" })),
      { component: "", name: "fdai-ca-pg-prd", state: "Running", image: "fdaiprdcr.azurecr.io/fdai-pgvector:pg16", version: null },
    ],
    network: {
      access: "private",
      virtual_network: { name: "fdai-vnet-prd", address_space: ["10.20.0.0/24"], peerings: ["vnet-hub"], subnets: [
        { name: "snet-fdai-app", cidr: "10.20.0.0/26", role: "apps" },
        { name: "snet-fdai-pe", cidr: "10.20.0.64/26", role: "endpoints" },
      ] },
      next_hop: "10.0.0.4",
      route_table: "rt-fdai-vnet-prd",
      private_endpoints: [
        { name: "fdai-pe-kv-prd", target_type: "microsoft.keyvault/vaults", target_name: "fdai-kv-prd" },
        { name: "fdai-pe-ai-prd", target_type: "microsoft.cognitiveservices/accounts", target_name: "fdai-oai-prd" },
        { name: "fdai-pe-acr-prd", target_type: "microsoft.containerregistry/registries", target_name: "fdaiprdcr" },
        { name: "fdai-pe-file-prd", target_type: "microsoft.storage/storageaccounts", target_name: "fdaiprdsa" },
      ],
    },
    warnings: [],
    ...overrides,
  };
}

const log = (lines: readonly string[]) => lines.map((message, index) => ({ seq: index + 1, stream: "stdout", message }));
const STAGE_SECONDS = { inspect: 13, release: 1, plan: 98, images: 110, database: 58, rollout: 124, settings: 5, verify: 10 };

/** Stages up to `last`, which still runs or has the state `end`. Its start lies `running` seconds ago. */
export function stageLog(last: keyof typeof STAGE_SECONDS, end = "running", running = 20) {
  const names = Object.keys(STAGE_SECONDS) as (keyof typeof STAGE_SECONDS)[];
  const shown = names.slice(0, names.indexOf(last) + 1);
  let at = Date.now() - running * 1000 - shown.slice(0, -1).reduce((sum, name) => sum + STAGE_SECONDS[name], 0) * 1000;
  return shown.map((id) => {
    const started_at = new Date(at).toISOString();
    if (id === last) return { id, state: end, started_at, ...(end === "running" ? {} : { finished_at: new Date().toISOString() }) };
    at += STAGE_SECONDS[id] * 1000;
    return { id, state: "done", started_at, finished_at: new Date(at).toISOString() };
  });
}

export function updateJob(overrides: Record<string, unknown> = {}) {
  const stage_log = (overrides.stage_log as { started_at: string }[] | undefined) ?? stageLog("plan", "done", 98);
  const phase = (overrides.phase as string | undefined) ?? "ready";
  return {
    job_id: "azupd-check",
    phase,
    stage: "plan",
    stage_index: 3,
    stage_total: 7,
    dry_run: true,
    resource_group: GROUP,
    subscription_id: SUB,
    runtime: "aca",
    channel: "RELEASE",
    requested_version: null,
    resolved_version: "0.7.1",
    components: ["core-control-plane", "operator-service", "console-v1"],
    signature_verified: true,
    already_current: false,
    rollback_triggered: false,
    console_url: "https://fdai-ca-web-prd.example.azurecontainerapps.io",
    delivery_mode: "digest import -> fdaiprdcr",
    plan_items: APPS.map(([component, workload, image]) => ({
      component,
      status: "UPDATE",
      workload,
      current_image: `fdaiprdcr.azurecr.io/${image}:0.7.0`,
      target_image: `fdaiprdcr.azurecr.io/${image}@sha256:${"a".repeat(64)}`,
      current_version: "0.7.0",
      target_version: "0.7.1",
    })),
    rollouts: [],
    manual_changes: [],
    log_file: "/tmp/update.log",
    started_at: stage_log[0]!.started_at,
    finished_at: phase === "running" ? null : new Date().toISOString(),
    message: "Dry-run preflight ready",
    cli_command: `fdai-hub update-console --resource-group ${GROUP} --dry-run`,
    logs: log([
      "[update-console-azure] Inspecting existing installation in resource group...",
      "[update-console-azure] Querying Release Hub catalog (https://hub.msfdai.com)...",
      "[update-console-azure] Checked the signatures of 4 images of release 0.7.1.",
      "[update-console-azure] Running auth & configuration preflight...",
    ]),
    ...overrides,
    stage_log,
  };
}

export function liveJob(last: keyof typeof STAGE_SECONDS, overrides: Record<string, unknown> = {}, lines: readonly string[] = []) {
  return updateJob({
    job_id: "azupd-live",
    dry_run: false,
    phase: "running",
    stage_log: stageLog(last),
    logs: log(["[update-console-azure] Running auth & configuration preflight...", ...lines]),
    ...overrides,
  });
}

export function rollout(component: string, state: string) {
  const workload = APPS.find(([id]) => id === component)![1];
  return { component, workload, state, started_at: new Date().toISOString() };
}

export interface FakeHub {
  job: ReturnType<typeof updateJob> | null;
  /** The answer of the resources endpoint, or a status that it fails with. */
  resources: ReturnType<typeof resources> | number;
  liveEnabled: boolean;
  /** The setup wizard knows the names of the subscriptions only after it was opened. */
  wizardOpened: boolean;
  calls: { path: string; method: string; body: Record<string, unknown> | null }[];
  /** What a start of a check or a live update answers. The Hub then holds it as its job. */
  onStart: (dryRun: boolean) => ReturnType<typeof updateJob> | { status: number; json: unknown };
  onAbort: () => { status: number; json: unknown };
  returnPoints: Record<string, unknown>[];
  drillLeftovers: Record<string, unknown>[];
}

export function returnPoint(overrides: Record<string, unknown> = {}) {
  return {
    snapshot: "20270101T000000Z.json", resource_group: GROUP, subscription_id: SUB, finished: true, updated_at: "2027-01-01T00:10:00Z",
    from_version: "0.7.0", to_version: "0.7.1", data: true, at: "2027-01-01T00:02:00Z", managed: false, went_back: "", ...overrides,
  };
}

export async function serveUpdateHub(page: Page, locale: "en" | "ko" = "en"): Promise<FakeHub> {
  const hub: FakeHub = {
    job: null,
    resources: resources(),
    liveEnabled: true,
    wizardOpened: false,
    calls: [],
    onStart: (dryRun) => (dryRun ? updateJob() : liveJob("inspect")),
    onAbort: () => ({ status: 200, json: { aborted: true } }),
    returnPoints: [],
    drillLeftovers: [],
  };
  await page.addInitScript((value) => window.localStorage.setItem("fdai-lifecycle-hub-locale", value), locale);
  const installation = {
    resource_group: GROUP, subscription_id: SUB, region: "koreacentral", runtime: "aca", channel: "RELEASE",
    current_release: "0.7.0", edition: "lite", workloads: [], lifecycle_agent_detected: false, source: "discovered",
    last_seen_at: "", console_url: "https://fdai-ca-web-prd.example.azurecontainerapps.io",
  };
  const reply = (route: Route, path: string, method: string): { status?: number; json: unknown } => {
    if (path === "/v1/azure-installations/resources") {
      return typeof hub.resources === "number" ? { status: hub.resources, json: { error: "azure_resources_unavailable" } } : { json: hub.resources };
    }
    if (path === "/v1/azure-installations") {
      return { json: {
        remote_mode: false, local_execute_enabled: hub.liveEnabled, release_hub_url: "https://hub.msfdai.com",
        dev_channel_enabled: false, allowed_channels: ["RELEASE"], installations: [installation], active_job: hub.job,
      } };
    }
    if (path === "/v1/azure-installations/discover") {
      return { json: { subscription_id: SUB, discovered_count: 1, warnings: [], installations: [installation] } };
    }
    if (path === "/v1/azure-installations/update/status") {
      return { json: { remote_mode: false, local_execute_enabled: hub.liveEnabled, job: hub.job, last_run: null, return_points: hub.returnPoints, drill_leftovers: hub.drillLeftovers, server_time: new Date().toISOString() } };
    }
    if (path === "/v1/azure-installations/update/abort") return hub.onAbort();
    if ((path === "/v1/azure-installations/update" || path === "/v1/azure-installations/update/dry-run") && method === "POST") {
      const started = hub.onStart((route.request().postDataJSON() as { dry_run: boolean }).dry_run);
      if ("status" in started && "json" in started) return started as { status: number; json: unknown };
      hub.job = started as ReturnType<typeof updateJob>;
      return { json: hub.job };
    }
    if (path === "/setup/api/status") {
      return { json: { phase: "idle", deployment_ready: false, console_url: null, message: "", guided_profile: {},
        target_subscription_id: SUB, subscriptions: hub.wizardOpened ? [{ id: SUB, name: "Production Subscription" }] : [] } };
    }
    if (path === "/v1/release-hub/catalog") {
      return { json: { endpoint: "https://hub.msfdai.com",
        releases: ["0.7.1", "0.7.0"].map((id) => ({ id, state: "published", channels: ["RELEASE"] })),
        release_details: { "0.7.1": { channels: ["RELEASE"], prebuilt_ready: true }, "0.7.0": { channels: ["RELEASE"], prebuilt_ready: true } },
        channels: { RELEASE: "0.7.1" } } };
    }
    if (path === "/v1/setup/status") {
      return { json: {
        ready: true, hub_key_id: "hubkey-0000000000000000", remote_mode: false, bootstrap_setup_available: true,
        enrolled_count: 0, pending_count: 0, catalog_configured: false, accepted_catalog_revision: null,
        accepted_catalog_expires_at: null, accepted_release_count: 0, release_hub_endpoint: "https://hub.msfdai.com", storage_backend: "file",
      } };
    }
    if (path === "/v1/installations") return { json: { installations: [] } };
    if (path === "/v1/catalog/releases") return { json: { releases: [], allowed_channels: ["RELEASE"] } };
    return { status: 404, json: { error: "not_found" } };
  };
  await page.route("https://hub.test/**", async (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path === "/auth/config") return route.fulfill({ json: { profile: "local-development" } });
    if (path.startsWith("/v1/") || path.startsWith("/setup/api/")) {
      hub.calls.push({ path, method: request.method(), body: request.postDataJSON() as Record<string, unknown> | null });
      return route.fulfill(reply(route, path, request.method()));
    }
    const file = path.startsWith("/assets/") || path.startsWith("/brand/") ? path : "/index.html";
    return route.fulfill({
      body: await readFile(resolve("dist", `.${file}`)),
      contentType: file.endsWith(".js") ? "text/javascript" : file.endsWith(".css") ? "text/css"
        : file.endsWith(".svg") ? "image/svg+xml" : file.endsWith(".png") ? "image/png" : "text/html",
      headers: file === "/index.html"
        ? { "content-security-policy": "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'" }
        : {},
    });
  });
  return hub;
}
