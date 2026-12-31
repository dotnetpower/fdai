// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page } from "@playwright/test";
import { GROUP, liveJob, returnPoint, rollout, serveUpdateHub, stageLog, SUB, updateJob } from "./azure-update-fixture";

// The update page from the first look to the end, against a Hub that a test moves along.

const URL_UPDATE = "https://hub.test/deploy?mode=upgrade";
const COMPONENTS = ["core-control-plane", "operator-service", "console-v1"];
const node = (page: Page, key: string) => page.locator(`[data-node="${key}"]`);

let problems: string[] = [];
test.beforeEach(({ page }) => {
  problems = [];
  // A blocked style or script of the content security policy also arrives here.
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => {
    if (message.type() === "error" && !message.text().startsWith("Failed to load resource")) problems.push(message.text());
  });
});
test.afterEach(() => expect(problems).toEqual([]));

test("an update goes from the choice over the check to the new version", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  await page.goto(URL_UPDATE);
  await expect(page.getByText("Production Subscription").first()).toBeVisible();
  await expect(page.getByText("Private · through a firewall (UDR)")).toBeVisible();
  await expect(node(page, "console-v1")).toContainText("0.7.0");
  await expect(node(page, "database")).toContainText("fdai-ca-pg-prd");
  await expect(node(page, "console-v1").locator("image")).toHaveAttribute("href", /^data:image\/svg/);

  await page.getByRole("button", { name: "Start the dry run" }).click();
  await expect(page.getByRole("heading", { name: "Ready to update to v0.7.1" })).toBeVisible();
  await expect(node(page, "operator-service")).toContainText("Will be replaced");

  await page.getByRole("button", { name: "Start the update" }).click();
  await expect(page.getByRole("heading", { name: "Find the installation" })).toBeVisible();
  const started = hub.calls.filter((call) => call.method === "POST" && /update/.test(call.path));
  expect(started.map((call) => call.path)).toEqual(["/v1/azure-installations/update", "/v1/azure-installations/update"]);
  expect(started[0]!.body).toMatchObject({ dry_run: true, check_pull: true });
  expect(started[1]!.body).not.toHaveProperty("check_pull");
  expect(started[1]!.body).toMatchObject({ resource_group: GROUP, subscription_id: SUB, target_version: "0.7.1", dry_run: false });

  // The live run works out its plan again. The apps stay what the update is about, also after a reload.
  hub.job = liveJob("inspect", { plan_items: [], resolved_version: null, requested_version: "0.7.1" });
  await page.reload();
  for (const id of COMPONENTS) {
    await expect(node(page, id)).toContainText("Waiting");
    await expect(node(page, id)).toContainText("0.7.0 → 0.7.1");
  }

  hub.job = liveJob("rollout", { rollouts: [rollout("core-control-plane", "done"), rollout("operator-service", "rolling")] },
    ["[update-console-azure] Rolling out operator-service (fdai-ca-ops-prd) -> x..."]);
  await expect(page.getByText("Step 6 of 8", { exact: true })).toBeVisible({ timeout: 10_000 });
  await expect(page.getByText("Replacing Operator")).toBeVisible();
  await expect(page.getByText("About 2 min left")).toBeVisible();
  await expect(node(page, "core-control-plane")).toContainText("Done");
  await expect(node(page, "operator-service")).toContainText("Working");
  await expect(node(page, "console-v1")).toContainText("Waiting");

  hub.job = updateJob({ job_id: "azupd-live", dry_run: false, stage_log: stageLog("verify", "done", 10), rollouts: COMPONENTS.map((id) => rollout(id, "done")) });
  await expect(page.getByRole("heading", { name: "FDAI now runs v0.7.1" })).toBeVisible({ timeout: 10_000 });
  await expect(page.getByRole("link", { name: "Open Console", exact: true })).toHaveAttribute("href", /fdai-ca-web-prd/);
  await expect(page.getByText("Opens only from the connected network")).toBeVisible();
  await expect(node(page, "console-v1")).toContainText("Done");
  await expect(node(page, "console-v1")).toContainText("0.7.0 → 0.7.1");
});

test("the backup command is copied, and the picture opens in a large view", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: "https://hub.test" });
  const hub = await serveUpdateHub(page);
  const backup_command = 'az containerapp exec -g rg-fdai-prod -n fdai-ca-pg-prd --command "pg_dump -U fdai"';
  hub.job = updateJob({ database: { mode: "plan", result: "not_checked", managed: false, backup_command } });
  await page.goto(URL_UPDATE);
  // The update backs up by itself, so the own backup is folded away.
  const own = page.locator(".lu-database details");
  await expect(own.getByRole("button", { name: "Copy", exact: true })).toBeHidden();
  await own.getByText("Back up yourself (optional)").click();
  await own.getByRole("button", { name: "Copy", exact: true }).click();
  await expect(own.getByText("Copied")).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(backup_command);

  await expect(node(page, "route-table")).toContainText("rt-fdai-vnet-prd");
  await page.getByRole("button", { name: "Enlarge" }).click();
  const large = page.getByRole("dialog", { name: "Resources" });
  await expect(large.locator('[data-node="database"]')).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(large).toBeHidden();
});

test("another edition is chosen, checked and sent with the update", async ({ page }) => {
  const hub = await serveUpdateHub(page, "ko");
  await page.goto(URL_UPDATE);
  const choice = page.getByLabel("에디션");
  await expect(choice.locator("option").first()).toHaveText("지금 그대로 (Lite)");
  await expect(choice.locator("option")).toHaveCount(3);
  await choice.selectOption({ label: "Standard · 운영 메뉴 추가" });
  await expect(page.locator(".lu-edition")).toContainText("이 에디션을 활성화하지 않으면 FDAI는 관찰만 하고");
  if (process.env.LU_SHOTS) await page.screenshot({ path: `${process.env.LU_SHOTS}/edition-choice.png`, fullPage: true });

  const edition = { current: "lite-observe-alert", target: "standard-sre", result: "planned" };
  hub.onStart = (dryRun) => (dryRun ? updateJob({ edition }) : liveJob("inspect"));
  await page.getByRole("button", { name: "드라이런 시작" }).click();
  await expect(page.getByText("Lite → Standard")).toBeVisible();
  if (process.env.LU_SHOTS) await page.screenshot({ path: `${process.env.LU_SHOTS}/edition-check.png`, fullPage: true });
  await page.getByRole("button", { name: "업데이트 시작" }).click();
  await expect.poll(() => hub.calls.filter((call) => call.method === "POST" && /update/.test(call.path)).length).toBe(2);
  const sent = hub.calls.filter((call) => call.method === "POST" && /update/.test(call.path));
  expect(sent.map((call) => (call.body as { edition?: string }).edition)).toEqual(["standard-sre", "standard-sre"]);

  // The result names the version only when the version changed.
  const done = { edition: { ...edition, result: "changed" }, dry_run: false, stage_log: stageLog("verify", "done") };
  hub.job = updateJob(done);
  await page.goto(URL_UPDATE);
  await expect(page.getByRole("heading", { name: "FDAI를 v0.7.1로 업데이트했습니다" })).toBeVisible();
  await expect(page.getByText("에디션: Lite → Standard")).toBeVisible();
  hub.job = updateJob({ ...done, plan_items: updateJob().plan_items.map((item) => ({ ...item, current_version: "0.7.1" })) });
  await page.goto(URL_UPDATE);
  await expect(page.getByRole("heading", { name: "에디션을 바꿨습니다: Lite → Standard" })).toBeVisible();
});

test("a stopped database shows how to start it instead of a backup that would fail", async ({ page }) => {
  const hub = await serveUpdateHub(page, "ko");
  const start_command = 'az rest --method post --url "https://management.azure.com/subscriptions/x/resourceGroups/rg/providers/Microsoft.App/containerApps/pg/start?api-version=2025-01-01"';
  const database = { mode: "plan", result: "not_checked", managed: false, stopped: true, start_command, backup_command: "az containerapp exec" };
  hub.job = updateJob({ database });
  await page.goto(URL_UPDATE);
  const card = page.getByRole("region", { name: "데이터베이스" });
  await expect(card).toContainText("중지됨");
  await expect(card.locator("pre")).toHaveText([start_command]);
  await expect(card.getByRole("button", { name: "데이터베이스까지 드라이런" })).toHaveCount(0);
  if (process.env.LU_SHOTS) await page.screenshot({ path: `${process.env.LU_SHOTS}/stopped.png`, fullPage: true });
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)).toBe(true);
});

test("a stopped app is announced before the update and reported as started after it", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  const manual_changes = [
    { code: "app_stopped", name: "fdai-ca-web-prd", subject: "", before: "", after: "", decision: "restore", command: "" },
  ];
  hub.job = updateJob({ manual_changes });
  await page.goto(URL_UPDATE);
  await expect(page.getByText("The update starts it again")).toBeVisible();
  hub.job = updateJob({ manual_changes, dry_run: false, stage_log: stageLog("verify", "done") });
  await page.goto(URL_UPDATE);
  await expect(page.getByText("The update started it again")).toBeVisible();
  await expect(page.getByText("The update starts it again")).toHaveCount(0);
});

test("a reload during the update shows the same progress", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.job = liveJob("images");
  await page.goto(URL_UPDATE);
  await expect(page.getByRole("heading", { name: "Copy the images" })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("heading", { name: "Copy the images" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Start the dry run" })).toHaveCount(0);
});

test("a stop is refused by the Hub when the database change just began", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.job = liveJob("images");
  hub.onAbort = () => ({ status: 409, json: { error: "update_abort_during_migration" } });
  await page.goto(URL_UPDATE);
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await page.getByRole("button", { name: "Stop now" }).click();
  await expect(page.getByText("The database is being changed, so the update can't be stopped now.")).toBeVisible();

  hub.onAbort = () => {
    hub.job = liveJob("rollout", { phase: "aborted", error_code: "update_aborted", stage_log: stageLog("rollout", "failed", 30), finished_at: new Date().toISOString(), rollouts: [rollout("core-control-plane", "done")] });
    return { status: 200, json: { aborted: true } };
  };
  hub.job = liveJob("rollout");
  await expect(page.getByRole("heading", { name: "Replace the apps" })).toBeVisible({ timeout: 10_000 });
  await page.getByRole("button", { name: "Stop now" }).click();
  await expect(page.getByRole("heading", { name: "The update was stopped" })).toBeVisible({ timeout: 10_000 });
  await expect(page.getByText("Already running the new version: Core.")).toBeVisible();
});

test("a blocked address is named with what to open, and the request can be copied", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: "https://hub.test" });
  const hub = await serveUpdateHub(page, "ko");
  hub.job = updateJob({
    phase: "failed", error_code: "update_failed", plan_items: [], resolved_version: null, stage_log: stageLog("release", "failed", 30),
    message: "ERROR: failed to fetch Release Hub catalog from https://hub.msfdai.com/v1/catalog/export (refusing silent source fallback).",
  });
  await page.goto(URL_UPDATE);
  await expect(page.getByRole("heading", { name: "연결하지 못한 주소가 있습니다" })).toBeVisible();
  await expect(page.getByText("아무것도 바뀌지 않았습니다. FDAI는 전과 같이 실행됩니다.")).toBeVisible();
  await expect(page.locator(".lu-blocked li")).toContainText(["hub.msfdai.com"]);
  await page.getByRole("button", { name: "네트워크 담당자에게 보낼 내용 복사" }).click();
  await expect(page.getByText("복사됨 ✓")).toBeVisible();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  expect(copied).toContain("- hub.msfdai.com:443 (릴리스 목록");
  expect(copied).toContain("구독: Production Subscription");

  // The same check again, without choosing anything again.
  await page.getByRole("button", { name: "드라이런 다시 실행" }).click();
  await expect(page.getByRole("heading", { name: "v0.7.1로 업데이트할 수 있습니다" })).toBeVisible();
  expect(hub.calls.find((call) => call.method === "POST" && /update/.test(call.path))!.body).toMatchObject({ resource_group: GROUP, subscription_id: SUB, dry_run: true, check_pull: true });
});

test("a failed update says which apps run the earlier version", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.job = updateJob({
    dry_run: false, phase: "failed", error_code: "update_rolled_back", rollback_triggered: true, stage_log: stageLog("rollout", "failed", 90),
    rollouts: [rollout("core-control-plane", "restored"), rollout("operator-service", "restored")],
    message: "ERROR: ACA readback timed out for operator-service (fdai-ca-ops-prd) after 40 checks",
  });
  await page.goto(URL_UPDATE);
  await expect(page.getByRole("heading", { name: "The update failed and went back" })).toBeVisible();
  await expect(page.getByText("Running the earlier version again: Core, Operator.")).toBeVisible();
  await expect(node(page, "operator-service")).toContainText("Earlier version");
  await expect(node(page, "console-v1")).toContainText("Not changed");
  await page.getByRole("button", { name: "Change the selection" }).click();
  await expect(page.getByRole("button", { name: "Start the dry run" })).toBeEnabled();
});

test("a Hub that may not update offers the command instead", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.liveEnabled = false;
  await page.goto(URL_UPDATE);
  await page.getByRole("button", { name: "Start the dry run" }).click();
  await expect(page.getByRole("button", { name: "Copy the command" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Start the update" })).toHaveCount(0);
});

test("the update works when the resources cannot be read", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.resources = 502;
  await page.goto(URL_UPDATE);
  await expect(node(page, "console-v1")).toContainText("Console");
  await expect(node(page, "database")).toHaveCount(0);
  await page.getByRole("button", { name: "Start the dry run" }).click();
  await expect(page.getByRole("button", { name: "Start the update" })).toBeEnabled();
});

const NOT_CHECKED = { mode: "plan", result: "not_checked", managed: true, disk_gb: 64, free_mb: 40960, autogrow: true };
const NEEDS_SPACE = {
  mode: "check", result: "blocked", reason: "disk", managed: true, disk_gb: 64, db_mb: 40960, need_mb: 30000, free_mb: 9000, reserve_mb: 5120, grow_to_gb: 128,
  pending: 3, tables: [{ name: "audit_events", mb: 24000, rows: 88000000, pauses: true }],
};

test("a disk that is too small is found before the update, and one click plans the larger one", async ({ page }) => {
  const hub = await serveUpdateHub(page, "ko");
  hub.job = updateJob({ database: NOT_CHECKED });
  await page.goto(URL_UPDATE);
  const card = page.getByRole("region", { name: "데이터베이스", exact: true });
  await expect(card).toContainText("확인 못 함");

  hub.onStart = () => updateJob({ job_id: "azupd-db", phase: "failed", error_code: "update_guard_blocked", check_database: true, database: NEEDS_SPACE, message: "ERROR: The database was not changed" });
  await card.getByRole("button", { name: "데이터베이스까지 드라이런" }).click();
  await expect(page.getByText("데이터베이스 디스크에 남은 공간이 부족합니다. 디스크를 늘리세요. 데이터는 지우지 않습니다.")).toBeVisible();
  await expect(page.getByText("아무것도 바뀌지 않았습니다. FDAI는 전과 같이 실행됩니다.")).toBeVisible();
  await expect(card).toContainText("audit_events (23.4 GB, 88,000,000행)");

  hub.onStart = () => updateJob({ job_id: "azupd-db2", check_database: true, database: { ...NEEDS_SPACE, result: "ok", reason: undefined, grow_to_gb: undefined, tested: 1, trial: "partial" } });
  await card.getByRole("button", { name: "디스크를 128 GB로 늘려 드라이런 다시 실행" }).click();
  await expect(page.getByRole("heading", { name: "v0.7.1로 업데이트할 수 있습니다" })).toBeVisible();
  const start = page.getByRole("button", { name: "업데이트 시작" });
  await expect(start).toBeDisabled();
  await page.getByLabel(/확인하려면 리소스 그룹 이름/).fill(GROUP);
  hub.onStart = () => liveJob("inspect");
  await start.click();
  await expect(page.getByRole("heading", { name: "설치 확인" })).toBeVisible();
  const posts = hub.calls.filter((call) => call.method === "POST" && /update/.test(call.path));
  // The trial needs the rights of an update, so it never uses the route of the plain check.
  expect(posts.map((call) => call.path)).toEqual(Array(3).fill("/v1/azure-installations/update"));
  expect(posts[1]!.body).toMatchObject({ dry_run: true, check_database: true, grow_database_disk: 128 });
  expect(posts[2]!.body).toMatchObject({ dry_run: false, grow_database_disk: 128 });
  expect(posts[2]!.body).not.toHaveProperty("check_database");
});

test("stored data is removed only after a person agreed", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.job = liveJob("database", {
    phase: "failed", error_code: "update_guard_blocked", stage_log: stageLog("database", "failed", 40), message: "ERROR: The database was not changed",
    database: { mode: "update", result: "blocked", reason: "needs_consent", managed: false, pending: 2, removes: [{ table: "old_notes", how: "drop", rows: 1204 }], breaks_old: ["old_notes"] },
  });
  await page.goto(URL_UPDATE);
  await expect(page.getByText("The new version removes stored data. Look at the list below and decide.")).toBeVisible();
  await expect(page.getByText("old_notes (whole table, 1,204 rows)")).toBeVisible();
  hub.onStart = () => updateJob({ phase: "running", check_database: true, stage_log: stageLog("plan"), finished_at: null });
  await page.getByRole("button", { name: "Agree to the removal and run the dry run again" }).click();
  await expect(page.getByText("Step 3 of 4", { exact: true })).toBeVisible();
  expect(hub.calls.find((call) => call.method === "POST" && /update/.test(call.path))!.body)
    .toMatchObject({ resource_group: GROUP, dry_run: true, check_database: true, accept_database_changes: true });
});

test("a database without room for a backup waits for a decision", async ({ page }) => {
  const hub = await serveUpdateHub(page, "ko");
  hub.job = updateJob({
    phase: "failed", error_code: "update_guard_blocked", check_database: true, message: "ERROR: The database was not changed",
    database: { mode: "check", result: "blocked", reason: "no_backup", managed: false, pending: 2, backup: "no_room", db_mb: 61440, need_mb: 1024, reserve_mb: 512, free_mb: 11776, backup_mb: 30720 },
  });
  await page.goto(URL_UPDATE);
  await expect(page.getByText("데이터베이스 볼륨에 백업할 공간이 부족합니다. 20 GB가 더 필요합니다. 볼륨을 늘린 뒤 드라이런을 다시 실행하거나 백업 없이 계속할 수 있습니다.")).toBeVisible();
  hub.onStart = () => updateJob({ phase: "running", check_database: true, stage_log: stageLog("plan"), finished_at: null });
  await page.getByRole("button", { name: "백업 없이 계속하도록 드라이런 다시 실행" }).click();
  await expect(page.getByText("Step 3 of 4", { exact: true }).or(page.getByText("4단계 중 3단계", { exact: true }))).toBeVisible();
  expect(hub.calls.find((call) => call.method === "POST" && /update/.test(call.path))!.body).toMatchObject({ dry_run: true, check_database: true, without_database_backup: true });
});

test("a long database change shows how far it came", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.job = liveJob("database", { stage: "migrate", stage_index: 5, database_progress: [3, 12], stage_log: stageLog("database", "running", 600) });
  await page.goto(URL_UPDATE);
  await expect(page.getByText("Database change 3 of 12")).toBeVisible();
  await expect(page.getByText("Takes longer with a lot of data")).toBeVisible();
  await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeDisabled();
});

for (const locale of ["ko", "en"] as const) {
  for (const width of [320, 390, 768, 1024, 1440]) {
    test(`every step fits ${width} px in ${locale === "ko" ? "Korean" : "English"}`, async ({ page }) => {
      await page.setViewportSize({ width, height: 900 });
      const hub = await serveUpdateHub(page, locale);
      const long = "x".repeat(160);
      for (const job of [
        null,
        updateJob(),
        liveJob("rollout", { rollouts: [rollout("core-control-plane", "rolling")] }, [`[update-console-azure] ${long}`]),
        updateJob({ database: { ...NEEDS_SPACE, removes: [{ table: "a_long_table_name_".repeat(4), how: "dropcol", rows: 12 }], breaks_old: ["b_long_table_name_".repeat(4)] }, phase: "failed", error_code: "update_guard_blocked" }),
        updateJob({ phase: "failed", error_code: "update_failed", stage_log: stageLog("release", "failed"), message: `ERROR: Could not resolve host: hub.msfdai.com ${long}` }),
        updateJob({ dry_run: false, stage_log: stageLog("verify", "done"), rollouts: COMPONENTS.map((id) => rollout(id, "done")) }),
      ]) {
        hub.job = job;
        await page.goto(URL_UPDATE);
        await expect(node(page, "database")).toBeVisible();
        const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
        expect(overflow, job ? `${job.phase} ${String(job.dry_run)}` : "choice").toBeLessThanOrEqual(0);
      }
    });
  }
}

for (const [result, badge, text] of [
  ["ok", "확인됨", "6번 중 6번 연결"],
  ["unstable", "가끔 끊김", "6번 중 4번 연결"],
  ["blocked", "막힌 주소 있음", "TCP 443 허용을 요청하세요"],
  ["failed", "실패", "이미지를 받지 못했습니다"],
  ["not_checked", "확인 못 함", "AKS에서는 드라이런이 아직 시험하지 못합니다."],
] as const) {
  test(`the network of the apps is shown as ${result}, never as passed without a try`, async ({ page }) => {
    const hub = await serveUpdateHub(page, "ko");
    hub.job = updateJob({
      pull: {
        result, reason: result === "failed" ? "pull" : result === "not_checked" ? "runtime" : "", attempts: 1, firewall: "10.0.0.4",
        hosts: result === "ok" || result === "unstable" || result === "blocked" ? [{ host: "management.azure.com", ok: { ok: 6, unstable: 4, blocked: 0 }[result], tries: 6 }] : [],
      },
    });
    await page.goto(URL_UPDATE);
    const card = page.getByRole("region", { name: "앱 네트워크" });
    await expect(card).toContainText(badge);
    await expect(card).toContainText(text);
    if (result !== "ok") await expect(card).not.toContainText("확인됨");
  });
}

test("a person who may not change Azure still gets the dry run that only reads", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  let first = true;
  hub.onStart = () => {
    if (!first) return updateJob();
    first = false;
    return { status: 403, json: { error: "approver_required" } };
  };
  await page.goto(URL_UPDATE);
  await page.getByRole("button", { name: "Start the dry run" }).click();
  await expect(page.getByRole("heading", { name: "Ready to update to v0.7.1" })).toBeVisible();
  const sent = hub.calls.filter((call) => call.method === "POST" && /update/.test(call.path));
  expect(sent.map((call) => call.path)).toEqual(["/v1/azure-installations/update", "/v1/azure-installations/update/dry-run"]);
});

/** A run that goes back, as the Hub describes it. */
const returnJob = (mode: string, overrides: Record<string, unknown> = {}) => updateJob({
  job_id: `azupd-back-${mode}-${overrides.dry_run === true}`, dry_run: false, resolved_version: "0.7.0", plan_items: [],
  go_back: { snapshot: "20270101T000000Z.json", mode },
  stage_log: ["rollout", "database"].filter((id) => mode === "data" || (id === "rollout") === (mode === "apps"))
    .map((id) => ({ id, state: "done", started_at: new Date().toISOString(), finished_at: new Date().toISOString() })),
  ...overrides,
});

test("after an update the data is shown as unchanged, and the apps go back with two clicks", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.returnPoints = [returnPoint()];
  hub.job = liveJob("verify", {
    phase: "ready", stage_log: stageLog("verify", "done"), resolved_version: "0.7.1",
    return_point: { snapshot: "20270101T000000Z.json", at: "2027-01-01T00:02:00Z", mb: 12, managed: false, records: { before: { audit_log: 74 }, after: { audit_log: 75 } } },
  });
  await page.goto(URL_UPDATE);
  await expect(page.getByText("Unchanged. 74 records counted before and after the update")).toBeVisible();
  await expect(page.getByText(/12 MB, read to the end/)).toBeVisible();
  const card = page.getByRole("region", { name: "Going back" });
  await card.getByRole("button", { name: "Go back to the earlier version" }).click();
  await expect(card.getByText("Every stored record stays.")).toBeVisible();
  hub.onStart = () => returnJob("apps");
  hub.returnPoints = [returnPoint({ went_back: "apps" })];
  await card.getByRole("button", { name: "Go back", exact: true }).click();
  await expect(page.getByRole("heading", { name: "FDAI runs v0.7.0 again" })).toBeVisible();
  expect(hub.calls.filter((call) => call.method === "POST").at(-1)!.body).toEqual({
    resource_group: GROUP, subscription_id: SUB, dry_run: false, go_back: { snapshot: "20270101T000000Z.json", mode: "apps" },
  });
  // The apps went back already, so only the data is left to offer.
  await expect(card.getByRole("button", { name: "Go back to the earlier version" })).toHaveCount(0);
  await expect(card.getByText("Take the stored data back too")).toBeVisible();
});

test("the data goes back only after a person saw what would be missing, and comes back again", async ({ page }) => {
  const hub = await serveUpdateHub(page, "ko");
  hub.returnPoints = [returnPoint()];
  await page.goto(URL_UPDATE);
  const card = page.getByRole("region", { name: "되돌리기" });
  await card.getByText("저장된 데이터까지 되돌리기").click();
  await expect(card.getByText("다음 업데이트 전까지")).toBeVisible();
  hub.onStart = () => returnJob("data", { dry_run: true, returned: { result: "ok", at: "2027-01-01T00:02:00Z", lost: { audit_log: 12, agent_event: 3 } } });
  await card.getByRole("button", { name: "빠지는 기록 먼저 보기" }).click();
  await expect(page.getByRole("heading", { name: "되돌리면 이 기록이 빠집니다" })).toBeVisible();
  await expect(page.getByRole("region", { name: "결과" })).toContainText("운영 이력12건");
  expect(hub.calls.filter((call) => call.method === "POST").at(-1)).toMatchObject({ path: "/v1/azure-installations/update", body: { dry_run: true, go_back: { mode: "data" } } });

  hub.onStart = () => returnJob("data");
  hub.returnPoints = [returnPoint({ went_back: "data" })];
  await page.getByRole("button", { name: "기록 15건을 빼고 되돌리기" }).click();
  await expect(page.getByRole("heading", { name: "앱과 데이터를 v0.7.0 때로 되돌렸습니다" })).toBeVisible();

  hub.onStart = () => returnJob("undo");
  await page.getByRole("button", { name: "나중 데이터 다시 쓰기" }).click();
  await expect(page.getByRole("heading", { name: "나중 데이터를 다시 씁니다" })).toBeVisible();
  expect(hub.calls.filter((call) => call.method === "POST").at(-1)!.body).toMatchObject({ dry_run: false, go_back: { mode: "undo" } });
});

test("a return that stops says what runs now and can be tried again", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.returnPoints = [returnPoint({ went_back: "apps" })];
  hub.job = returnJob("data", {
    phase: "failed", message: "ERROR: x", returned: { result: "blocked", reason: "no_room" },
    stage_log: [
      { id: "rollout", state: "done", started_at: new Date().toISOString(), finished_at: new Date().toISOString() },
      { id: "database", state: "failed", started_at: new Date().toISOString(), finished_at: new Date().toISOString() },
    ],
  });
  await page.goto(URL_UPDATE);
  await expect(page.getByRole("heading", { name: "Going back stopped" })).toBeVisible();
  await expect(page.getByText("The apps run the earlier version. The stored data was not changed.")).toBeVisible();
  await expect(page.getByText(/no room for a second copy/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Try again" })).toBeEnabled();
});

test("a Hub that may not update offers no way back that would be refused", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.liveEnabled = false;
  hub.returnPoints = [returnPoint()];
  await page.goto(URL_UPDATE);
  await expect(page.getByRole("button", { name: "Start the dry run" })).toBeVisible();
  await expect(page.getByRole("region", { name: "Going back" })).toHaveCount(0);
});

const DRILL_SERVER = "fdai-pg-prd-drill01010000";
/** A restore drill, as the Hub describes it. */
const drillJob = (mode: string, report: Record<string, unknown> | null, overrides: Record<string, unknown> = {}) => updateJob({
  job_id: `azupd-drill-${mode}-${String(overrides.phase)}`, resolved_version: null, plan_items: [],
  drill: { mode, ...(report ? { report: { mode, sku: "Standard_D2ds_v5", disk_gb: 128, server: DRILL_SERVER, at: "2027-01-01T00:00:00Z", hourly_usd: 0.279, minutes: [10, 60], ...report } } : {}) },
  stage_log: (mode === "run" ? ["inspect", "restore", "read", "delete"] : ["inspect"])
    .map((id) => ({ id, state: "done", started_at: new Date().toISOString(), finished_at: new Date().toISOString() })),
  ...overrides,
});
const running = (id: string) => ({
  phase: "running", stage_log: [{ id, state: "running", started_at: new Date().toISOString() }],
});

test("a restore drill starts only after its cost was shown, and tells what the backup proved", async ({ page }) => {
  const hub = await serveUpdateHub(page, "ko");
  await page.goto(URL_UPDATE);
  hub.onStart = () => drillJob("plan", { result: "ready", leftovers: [] });
  await page.getByRole("region", { name: "복원 훈련" }).getByRole("button", { name: "비용과 시간 먼저 보기" }).click();
  await expect(page.getByRole("heading", { name: "복원 훈련을 시작할까요?" })).toBeVisible();
  const result = page.getByRole("region", { name: "결과" });
  await expect(result).toContainText("시간당 약 $0.28");
  await expect(result).toContainText("보통 10~60분");
  await expect(result).toContainText(DRILL_SERVER);
  expect(hub.calls.filter((call) => call.method === "POST").at(-1)).toEqual({
    path: "/v1/azure-installations/update/dry-run", method: "POST",
    body: { resource_group: GROUP, subscription_id: SUB, channel: "RELEASE", dry_run: true, restore_drill: "plan" },
  });

  hub.onStart = () => drillJob("run", null, running("restore"));
  await page.getByRole("button", { name: "복원 훈련 시작" }).click();
  await expect(page.getByRole("heading", { name: "백업 복원" })).toBeVisible();
  expect(hub.calls.filter((call) => call.method === "POST").at(-1)).toMatchObject({ path: "/v1/azure-installations/update", body: { restore_drill: "run" } });
  hub.job = drillJob("run", { result: "ok", rows: 51234, tables: 210, total_secs: 1395, missing: [], empty: [], deleted: true });
  await expect(page.getByRole("heading", { name: "백업으로 복원할 수 있습니다" })).toBeVisible({ timeout: 15_000 });
  await expect(result).toContainText("표 210개의 51,234건 전부");
  await expect(result).toContainText("24분");
  await expect(result).toContainText("삭제됨, Azure에서 확인");
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)).toBe(true);
});

test("a stopped drill waits for the deletion, and a server that stays can be deleted at once", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.job = drillJob("run", null, running("restore"));
  await page.goto(URL_UPDATE);
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await page.getByRole("button", { name: "Stop now" }).click();
  await expect(page.getByText("The run ends after Azure has confirmed it.")).toBeVisible();
  expect(hub.calls.some((call) => call.path === "/v1/azure-installations/update/abort")).toBe(true);
  hub.job = drillJob("run", { result: "failed", reason: "stopped", deleted: false }, { phase: "aborted", message: "" });
  await expect(page.getByRole("heading", { name: "The restore drill was stopped" })).toBeVisible({ timeout: 15_000 });
  await expect(page.getByText("A temporary server is still there and costs money")).toBeVisible();
  hub.onStart = () => drillJob("clean", { result: "ok", found: true, deleted: true });
  await page.getByRole("button", { name: "Delete it now" }).click();
  await expect(page.getByRole("heading", { name: "The temporary server is gone" })).toBeVisible();
  expect(hub.calls.filter((call) => call.method === "POST").at(-1)).toMatchObject({ path: "/v1/azure-installations/update", body: { restore_drill: "clean" } });
});

test("a server that a drill left before the Hub started again is shown, and only for its installation", async ({ page }) => {
  const hub = await serveUpdateHub(page);
  hub.drillLeftovers = [
    { server: DRILL_SERVER, resource_group: GROUP.toUpperCase(), subscription_id: SUB, created_at: "2027-01-01T00:00:00Z" },
    { server: "other-drill01010000", resource_group: "rg-other", subscription_id: SUB, created_at: "2027-01-01T00:00:00Z" },
  ];
  await page.goto(URL_UPDATE);
  const card = page.getByRole("region", { name: "Restore drill" });
  await expect(card.getByRole("alert")).toContainText(DRILL_SERVER);
  await expect(card).not.toContainText("other-drill");
  const elsewhere = page.getByRole("status").filter({ hasText: "A temporary server of a restore drill is still there" });
  await expect(elsewhere).toContainText("rg-other: other-drill01010000");
  await expect(elsewhere).not.toContainText(DRILL_SERVER);
});

test("a database inside the installation is told without a start button", async ({ page }) => {
  const hub = await serveUpdateHub(page, "ko");
  hub.job = drillJob("plan", { result: "blocked", reason: "self_hosted" }, { phase: "failed", message: "ERROR: x" });
  await page.goto(URL_UPDATE);
  await expect(page.getByRole("heading", { name: "지금은 복원 훈련을 할 수 없습니다" })).toBeVisible();
  await expect(page.getByRole("region", { name: "결과" })).toContainText("Azure가 보관하는 백업이 없습니다");
  await expect(page.getByRole("button", { name: "복원 훈련 시작" })).toHaveCount(0);
});
