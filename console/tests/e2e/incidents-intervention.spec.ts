// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page, type Route } from "@playwright/test";

const correlationId = "incident-intervention-e2e";
const incidentId = "00000000-0000-0000-0000-000000000201";
const targetRef = `sha256:${"b".repeat(64)}`;

const incident = {
  correlation_id: correlationId,
  incident_id: incidentId,
  incident_number: "INC-202608-0201",
  lifecycle_state: "triaging",
  target_ref: targetRef,
  ticket_id: null,
  title: "Checkout latency during development rollout",
  title_source: "recorded_title",
  source: null,
  response_plan: null,
  severity: "high",
  status: "in_progress",
  status_source: "incident_lifecycle",
  disposition: "investigating",
  verdict: "hil",
  vertical: "change_safety",
  opened_at: "2026-08-24T11:00:00Z",
  last_updated_at: "2026-08-24T11:01:00Z",
  latest_mode: "shadow",
  history_count: 1,
  involved_agents: ["Huginn", "Forseti"],
};

const metrics = {
  source: "deterministic browser fixture",
  snapshot_seq: 1,
  denominator: 1,
  matched_total: 1,
  truncated: false,
  window_from: "2026-08-24T11:00:00Z",
  window_to: "2026-08-24T11:01:00Z",
  cohorts: {
    agent_mitigated: 0,
    agent_assisted: 0,
    human_mitigated: 0,
    pending: 1,
    integrity_excluded: 0,
  },
  drilldown: {
    agent_mitigated: [],
    agent_assisted: [],
    human_mitigated: [],
    pending: [correlationId],
    integrity_excluded: [],
  },
  drilldown_truncated: {
    agent_mitigated: false,
    agent_assisted: false,
    human_mitigated: false,
    pending: false,
    integrity_excluded: false,
  },
  median_time_to_mitigate_seconds: null,
  time_to_mitigate_sample_size: 0,
  terminal_rule: "resolved_and_independently_verified",
};

function json(route: Route, payload: unknown, status = 200): Promise<void> {
  return route.fulfill({
    status,
    contentType: "application/json",
    body: JSON.stringify(payload),
  });
}

async function installFixture(
  page: Page,
  options: {
    failFirstPost?: boolean;
    interventionApplies?: boolean;
    paginatedAudit?: boolean;
    missingIncident?: boolean;
    incidentOverride?: Record<string, unknown>;
  } = {},
): Promise<{
  body: () => Record<string, unknown> | null;
  idempotencyKey: () => string | null;
  bodies: () => readonly Record<string, unknown>[];
  idempotencyKeys: () => readonly string[];
  auditCursors: () => readonly (string | null)[];
}> {
  const capturedBodies: Record<string, unknown>[] = [];
  const capturedIdempotencyKeys: string[] = [];
  const capturedAuditCursors: (string | null)[] = [];
  let interventionAccepted = false;
  let postAcceptanceAuditReads = 0;
  const handle = async (route: Route): Promise<void> => {
    const request = route.request();
    if (request.isNavigationRequest()) {
      await route.continue();
      return;
    }
    const url = new URL(request.url());
    const path = url.pathname.replace(/^\/api(?=\/)/, "");
    if (path === "/system/data-sources") {
      await json(route, {
        surface: "read-data-sources",
        sources: [{
          key: "incident-browser-fixture",
          source: "deterministic browser fixture",
          routes: ["/incidents", "/audit"],
          availability: "available",
          configured: true,
          reachable: true,
          authoritative: true,
          durable: true,
          synthetic: true,
          reason: null,
          last_observed_at: "2026-08-24T11:01:00Z",
        }],
      });
      return;
    }
    if (request.method() === "POST" && path.endsWith("/interventions")) {
      capturedBodies.push(request.postDataJSON() as Record<string, unknown>);
      capturedIdempotencyKeys.push(request.headers()["idempotency-key"] ?? "");
      if (options.failFirstPost === true && capturedBodies.length === 1) {
        await json(route, { error: { message: "Temporary intervention transport failure." } }, 503);
        return;
      }
      interventionAccepted = true;
      await json(route, {
        request_id: "00000000-0000-0000-0000-000000000301",
        correlation_id: correlationId,
        dispatch_status: "pending",
        accepted_at: "2026-08-24T11:02:00Z",
        durably_queued: true,
      }, 202);
      return;
    }
    if (path === "/incidents") {
      if (options.missingIncident) {
        await json(route, {
          items: [],
          next_cursor: null,
          metrics: {
            ...metrics,
            denominator: 0,
            matched_total: 0,
            cohorts: { ...metrics.cohorts, pending: 0 },
            drilldown: { ...metrics.drilldown, pending: [] },
          },
        });
        return;
      }
      await json(route, {
        items: [{
          ...incident,
          history_count: options.paginatedAudit === true ? 4 : 1,
          ...options.incidentOverride,
        }],
        next_cursor: null,
        metrics,
      });
      return;
    }
    if (path === "/audit") {
      const cursor = url.searchParams.get("cursor");
      capturedAuditCursors.push(cursor);
      const auditItem = (
        seq: number,
        actionKind: string,
        entry: Record<string, unknown> = { kind: actionKind },
      ) => ({
        seq,
        event_id: `event-${seq}`,
        correlation_id: correlationId,
        actor: seq === 1 ? "Huginn" : "Saga",
        action_kind: actionKind,
        mode: "shadow",
        entry,
        entry_hash: `hash-${seq}`,
        previous_hash: `hash-${seq - 1}`,
        recorded_at: `2026-08-24T11:0${seq}:00Z`,
      });
      if (options.missingIncident) {
        await json(route, {
          items: [auditItem(1, "risk_gate.unified")],
          next_cursor: null,
        });
        return;
      }
      if (options.paginatedAudit === true && cursor === null) {
        await json(route, {
          items: [auditItem(4, "event.four"), auditItem(3, "event.three")],
          next_cursor: "older",
        });
        return;
      }
      if (options.paginatedAudit === true && cursor === "older") {
        await json(route, {
          items: [auditItem(2, "event.two"), auditItem(1, "event.one")],
          next_cursor: null,
        });
        return;
      }
      if (options.interventionApplies === true && interventionAccepted) {
        postAcceptanceAuditReads += 1;
        if (postAcceptanceAuditReads >= 2) {
          await json(route, {
            items: [
              auditItem(2, "incident.intervention-applied", {
                kind: "incident.intervention-applied",
                request_id: "00000000-0000-0000-0000-000000000301",
                comment: "Re-evaluate the current Incident evidence.",
                accountable_agent: "Saga",
                execution_authority: false,
              }),
              auditItem(1, "incident.open"),
            ],
            next_cursor: null,
          });
          return;
        }
      }
      await json(route, { items: [], next_cursor: null });
      return;
    }
    await json(route, { error: { message: `unmocked route: ${path}` } }, 404);
  };
  await page.route("**/api/**", handle);
  await page.route("**/system/data-sources*", handle);
  await page.route("**/incidents?*", handle);
  await page.route("**/incidents/*/interventions", handle);
  await page.route("**/audit?*", handle);
  return {
    body: () => capturedBodies.at(-1) ?? null,
    idempotencyKey: () => capturedIdempotencyKeys.at(-1) ?? null,
    bodies: () => capturedBodies,
    idempotencyKeys: () => capturedIdempotencyKeys,
    auditCursors: () => capturedAuditCursors,
  };
}

for (const locale of ["en", "ko"] as const) {
  test(`legacy notification recovers audit evidence without an Incident (${locale})`, async ({
    page,
  }) => {
    await installFixture(page, { missingIncident: true });
    await page.goto(`/incidents?status=all&correlation=${correlationId}&locale=${locale}`);

    const link = page.getByRole("link", {
      name: locale === "ko" ? "관련 감사 이력 보기" : "View related audit history",
    });
    await expect(link).toBeVisible();
    await expect(link).toHaveAttribute("href", `/audit?correlation=${correlationId}`);
    await expect(page.locator(".incident-roster-item")).toHaveCount(0);
    for (const viewport of [
      { width: 1440, height: 900 },
      { width: 993, height: 641 },
      { width: 390, height: 844 },
    ]) {
      await page.setViewportSize(viewport);
      await expect(link).toBeVisible();
      expect(await page.locator(".incident-selection").evaluate(
        element => element.scrollWidth > element.clientWidth,
      )).toBe(false);
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    await link.focus();
    await page.keyboard.press("Enter");

    await expect(page).toHaveURL(new RegExp(`/audit\\?correlation=${correlationId}$`));
    await expect(page.locator(".audit-record")).toHaveCount(1);
    await expect(page.locator("#audit-selected-title")).toHaveText("risk_gate.unified");
    const overflow = await page.locator("main").evaluate(
      element => element.scrollWidth > element.clientWidth,
    );
    expect(overflow).toBe(false);
  });
}

test("runtime notification audit destination ignores the Sample preference", async ({ page }) => {
  await installFixture(page, { missingIncident: true });
  await page.addInitScript(() => sessionStorage.setItem("fdai:console:data-mode", "sample"));
  await page.goto(`/audit?correlation=${correlationId}&data=live`);
  await expect(page.locator(".audit-record")).toHaveCount(1);
  await expect(page.locator("#audit-selected-title")).toHaveText("risk_gate.unified");
  await expect(page).not.toHaveURL(/data=sample/);
});

test("localizes a machine-derived title and keeps its reference secondary", async ({ page }) => {
  await installFixture(page, {
    incidentOverride: {
      title: "Integration resource requires attention",
      title_source: "correlation_subject",
      title_presentation: {
        kind: "resource_attention",
        subject: null,
        subject_kind: "integration_resource",
        signal: null,
        signal_label: null,
        reason: null,
        reason_label: null,
        technical_ref: "integration-00000000000000000000000000000000-second",
      },
    },
  });
  await page.goto(`/incidents?correlation=${correlationId}&locale=ko`);

  const detail = page.locator("#incident-detail");
  await expect(detail.getByRole("heading", { name: "통합 리소스 확인 필요" })).toBeVisible();
  await expect(detail.locator(".incident-detail-technical-ref"))
    .toHaveText("integration-00000000000000000000000000000000-second");
  await expect(detail.locator(".incident-detail-secondary-identity"))
    .toContainText("INC-202608-0201");
  await expect(page.locator(".incident-roster-title")).toHaveText("통합 리소스 확인 필요");
  for (const viewport of [
    { width: 1440, height: 900 },
    { width: 993, height: 641 },
    { width: 390, height: 844 },
  ]) {
    await page.setViewportSize(viewport);
    const overflows = await detail.evaluate(
      element => element.scrollWidth > element.clientWidth,
    );
    expect(overflows).toBe(false);
  }
});

test("missing Sample Incident does not link to live audit evidence", async ({ page }) => {
  await installFixture(page);
  await page.goto(`/incidents?status=all&correlation=${correlationId}&data=sample`);
  await expect(page.locator(".incident-selection .state-unavailable")).toBeVisible();
  await expect(page.locator(".incident-selection a[href^='/audit']")).toHaveCount(0);
});

test("submits a bounded Incident intervention without claiming it was applied", async ({
  page,
}, testInfo) => {
  const fixture = await installFixture(page);
  await page.goto(`/incidents?correlation=${encodeURIComponent(correlationId)}`);

  const summary = page.getByRole("region", { name: "Incident operational summary" });
  await expect(summary).toContainText("1Loaded now");
  await expect(summary).toContainText("1Pending outcomes");
  const detail = page.locator("#incident-detail");
  const displayTitle = detail.getByRole("heading", {
    name: "Checkout latency during development rollout",
  });
  await expect(displayTitle).toBeVisible();
  await expect(displayTitle).toHaveCSS("font-size", "24px");
  await expect(detail.locator(".incident-detail-secondary-identity"))
    .toContainText("INC-202608-0201");
  await expect(page.locator(".incident-roster-stage").first()).toHaveAttribute(
    "aria-label",
    "Respond, step 3 of 4",
  );
  const outcome = page.locator("details.incident-outcome-analytics");
  await expect(outcome).not.toHaveAttribute("open", "");
  const outcomeSummary = outcome.locator(":scope > summary");
  await outcomeSummary.focus();
  await page.keyboard.press("Enter");
  await expect(outcome).toHaveAttribute("open", "");
  await page.keyboard.press("Enter");
  await expect(outcome).not.toHaveAttribute("open", "");

  const trigger = page.getByRole("button", { name: "Intervene", exact: true });
  await expect(trigger).toBeVisible();
  await trigger.click();

  const dialog = page.getByRole("dialog", { name: "Intervene in this incident" });
  await expect(dialog).toBeVisible();
  await expect(dialog.locator(".incident-intervention-target"))
    .toContainText("INC-202608-0201");
  await expect(dialog).not.toContainText(targetRef);

  await dialog.getByLabel("Request type").selectOption("create_development_exception");
  await dialog.getByLabel("Duration").selectOption("one_week");
  await dialog.getByLabel("Operator context and justification").fill(
    "The service is under active development for this rollout window.",
  );
  await dialog.getByRole("button", { name: "Review request" }).click();
  await expect(dialog.getByText("One week", { exact: true })).toBeVisible();
  await expect(dialog).toContainText("This request grants no execution authority");
  await dialog.getByRole("button", { name: "Submit request" }).click();

  await expect(dialog.getByText("Intervention durably queued", { exact: true })).toBeVisible();
  await expect(dialog).toContainText("Acceptance does not claim that the Incident changed");
  await expect.poll(fixture.body).toMatchObject({
    action: "create_development_exception",
    incident_id: incidentId,
    correlation_id: correlationId,
    expected_state: "triaging",
    duration: "one_week",
    comment: "The service is under active development for this rollout window.",
  });
  expect(fixture.idempotencyKey()).toMatch(/^[0-9a-f-]{36}$/);

  const geometry = await dialog.evaluate((element) => {
    const bounds = element.getBoundingClientRect();
    return {
      documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      dialogOverflow: element.scrollWidth - element.clientWidth,
      left: bounds.left,
      right: bounds.right,
      top: bounds.top,
      bottom: bounds.bottom,
      viewportWidth: innerWidth,
      viewportHeight: innerHeight,
    };
  });
  expect(geometry.documentOverflow).toBe(0);
  expect(geometry.dialogOverflow).toBe(0);
  expect(geometry.left).toBeGreaterThanOrEqual(0);
  expect(geometry.right).toBeLessThanOrEqual(geometry.viewportWidth);
  expect(geometry.top).toBeGreaterThanOrEqual(0);
  expect(geometry.bottom).toBeLessThanOrEqual(geometry.viewportHeight);

  await page.screenshot({
    path: testInfo.outputPath(`incident-intervention-${testInfo.project.name}.png`),
    fullPage: true,
  });
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(dialog).not.toBeVisible();
  await expect(trigger).toBeFocused();
});

test("shows applied operator guidance without reloading the Incident page", async ({ page }) => {
  await installFixture(page, { interventionApplies: true });
  await page.goto(`/incidents?correlation=${encodeURIComponent(correlationId)}`);
  await page.getByRole("button", { name: "Intervene", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Intervene in this incident" });

  await dialog.getByLabel("Operator context and justification").fill(
    "Re-evaluate the current Incident evidence.",
  );
  await dialog.getByRole("button", { name: "Review request" }).click();
  await dialog.getByRole("button", { name: "Submit request" }).click();

  await expect(dialog.getByText("Intervention durably queued", { exact: true })).toBeVisible();
  await expect(dialog.getByText("Operator intervention recorded", { exact: true })).toBeVisible();
  await expect(page.locator(".incident-timeline-kind").filter({
    hasText: "incident.intervention-applied",
  })).toHaveCount(1);
  await expect(page.locator(".incident-timeline")).toContainText(
    "Re-evaluate the current Incident evidence.",
  );
});

test("rotates idempotency when exception parameters change after failure", async ({ page }) => {
  const fixture = await installFixture(page, { failFirstPost: true });
  await page.goto(`/incidents?correlation=${encodeURIComponent(correlationId)}`);
  await page.getByRole("button", { name: "Intervene", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Intervene in this incident" });

  await dialog.getByLabel("Request type").selectOption("create_development_exception");
  await dialog.getByLabel("Duration").selectOption("one_week");
  await dialog.getByLabel("Operator context and justification").fill(
    "Development rollout requires a bounded exception.",
  );
  await dialog.getByRole("button", { name: "Review request" }).click();
  await dialog.getByRole("button", { name: "Submit request" }).click();
  await expect(dialog.getByRole("alert")).toContainText("Temporary intervention transport failure");

  await dialog.getByRole("button", { name: "Back" }).click();
  await expect(dialog.getByRole("alert")).toHaveCount(0);
  await dialog.getByLabel("Duration").selectOption("one_month");
  await dialog.getByRole("button", { name: "Review request" }).click();
  await dialog.getByRole("button", { name: "Submit request" }).click();
  await expect(dialog.getByText("Intervention durably queued", { exact: true })).toBeVisible();

  expect(fixture.bodies()).toHaveLength(2);
  expect(fixture.bodies()[0]).toMatchObject({ duration: "one_week" });
  expect(fixture.bodies()[1]).toMatchObject({ duration: "one_month" });
  expect(fixture.idempotencyKeys()).toHaveLength(2);
  expect(fixture.idempotencyKeys()[0]).not.toBe(fixture.idempotencyKeys()[1]);
});

test("loads older Incident activity without losing chronological order", async ({ page }) => {
  const fixture = await installFixture(page, { paginatedAudit: true });
  await page.goto(`/incidents?correlation=${encodeURIComponent(correlationId)}`);

  const timeline = page.locator(".incident-timeline");
  await expect(timeline.locator(".incident-timeline-event")).toHaveCount(2);
  const handoff = page.getByRole("region", { name: "Agent response handoff" });
  await expect(handoff).toBeVisible();
  await expect(handoff.locator("li")).toHaveCount(1);
  await expect(page.getByText("2 of 4 records - chronological order.")).toBeVisible();
  await page.getByRole("button", { name: "Load older activity" }).click();
  await expect(timeline.locator(".incident-timeline-event")).toHaveCount(4);
  await expect(page.getByRole("button", { name: "Load older activity" })).toHaveCount(0);
  await expect(timeline.locator(".incident-timeline-kind")).toHaveText([
    "event.one",
    "event.two",
    "event.three",
    "event.four",
  ]);
  await expect(handoff.locator("li")).toHaveCount(2);
  await expect(handoff.locator("li strong")).toHaveText(["Huginn", "Saga"]);
  expect(fixture.auditCursors()).toEqual([null, "older"]);
  expect(await page.evaluate(() => (
    document.documentElement.scrollWidth - document.documentElement.clientWidth
  ))).toBe(0);
});
