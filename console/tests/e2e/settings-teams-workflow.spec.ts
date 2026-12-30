// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page, type Route } from "@playwright/test";

const runtimeSettings = {
  revision: 2,
  can_manage: true,
  updated_at: null,
  updated_by: null,
  integrations: [
    {
      key: "teams-a1-approval-send",
      source: "core-control-plane",
      observed: true,
      configured: false,
      ready: false,
      mode: "disabled",
      reason: "not configured",
    },
    {
      key: "teams-a1-approval-callback",
      source: "operator-service",
      observed: false,
      configured: false,
      ready: false,
      mode: "disabled",
      reason: "prerequisites are owned by another runtime and were not observed",
    },
    {
      key: "teams-a2-operational-alert",
      source: "core-control-plane",
      observed: true,
      configured: true,
      ready: false,
      mode: "disabled",
      reason: "a binding exists but is not activated for delivery",
    },
    {
      key: "teams-a3-conversation",
      source: "operator-service",
      observed: false,
      configured: false,
      ready: false,
      mode: "disabled",
      reason: "prerequisites are owned by another runtime and were not observed",
    },
    {
      key: "notification-bindings",
      source: "core-control-plane",
      observed: true,
      configured: true,
      ready: true,
      mode: "enabled",
      reason: null,
    },
  ],
  runtime: {
    environment: "dev",
    state_store_durable: true,
    autonomy_default: "shadow",
    pantheon_enabled: true,
    workflow_observation_enabled: true,
    primary_transport_configured: true,
    auxiliary_transport_configured: false,
    case_history_configured: false,
  },
  settings: [],
};

const webhookUrl = (
  "https://example.e4.environment.api.powerplatform.com:443/"
  + "powerautomate/automations/direct/workflows/"
  + "d74f3e0ee1314a4191c650cfda483a70/triggers/manual/paths/invoke"
  + "?api-version=1&sp=%2Ftriggers%2Fmanual%2Frun&sv=1.0"
  + "&sig=abcdefghijklmnopqrstuvwxyz012345"
);
const slackWebhookUrl = (
  "https://hooks.slack.com/services/T00000000/B00000000/abcdefghijklmnopqrstuvwxyz"
);

async function installFixture(page: Page): Promise<{
  teamsBody: () => unknown;
  slackBody: () => unknown;
}> {
  let teamsBody: unknown = null;
  let slackBody: unknown = null;
  let deliveryTargets = ["teams-a2-operational-alert", "teams-a4-digest", "console-inbox"];
  let emailRecipientMode = "login";
  let customEmail = "";
  let bindingVersion = "version-1";
  const handle = async (route: Route): Promise<void> => {
    if (route.request().resourceType() === "document") {
      await route.continue();
      return;
    }
    const path = new URL(route.request().url()).pathname.replace(/^\/api(?=\/)/, "");
    if (path === "/runtime/settings") {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify(runtimeSettings),
      });
      return;
    }
    if (path === "/runtime/integrations/teams-workflow/binding") {
      const reveal = new URL(route.request().url()).searchParams.get("reveal") === "1";
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify(
          reveal
            ? {
                visible: true,
                configured: true,
                binding_version: bindingVersion,
                endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
                webhook_url: webhookUrl,
                revealed_at: "2026-09-04T07:00:00Z",
              }
            : {
                visible: true,
                configured: true,
                binding_version: bindingVersion,
                endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
                observed_at: "2026-09-04T07:00:00Z",
                saved_at: "2026-09-04T06:00:00Z",
                delivery_targets: deliveryTargets,
                email_recipient_mode: emailRecipientMode,
                custom_email: customEmail,
                channels: [{
                  channel_id: "ch-primary",
                  label: "Example Teams channel",
                  binding_version: "version-1",
                  endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
                  enabled: true,
                  saved_at: "2026-09-04T06:00:00Z",
                }],
              },
        ),
      });
      return;
    }
    if (path === "/runtime/integrations/teams-workflow/test") {
      teamsBody = route.request().postDataJSON();
      const request = teamsBody as {
        delivery_targets?: string[]; email_recipient_mode?: string; custom_email?: string;
      };
      deliveryTargets = request.delivery_targets ?? deliveryTargets;
      emailRecipientMode = request.email_recipient_mode ?? emailRecipientMode;
      customEmail = request.custom_email ?? customEmail;
      bindingVersion = "version-2";
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({
          request_id: "teams-workflow-test-00000000-0000-0000-0000-000000000000",
          saved: true,
          binding_version: "version-2",
          saved_at: "2026-08-27T11:59:59Z",
          accepted: true,
          provider_status: 202,
          workflow_run_id: "run-1",
          tested_at: "2026-08-27T12:00:00Z",
        }),
      });
      return;
    }
    if (path === "/runtime/integrations/slack-webhook/test") {
      slackBody = route.request().postDataJSON();
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({
          request_id: "slack-webhook-test-00000000-0000-0000-0000-000000000000",
          accepted: true,
          provider_status: 200,
          tested_at: "2026-08-27T13:00:00Z",
        }),
      });
      return;
    }
    if (path === "/notification-templates/incident-opened") {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({
          key: "incident-opened",
          subject: "[SEV2] Incident opened",
          plain_text: "Incident details",
          html: "<!doctype html><html><body>Incident details</body></html>",
        }),
      });
      return;
    }
    await route.continue();
  };
  await page.route("**/api/**", handle);
  await page.route("**/runtime/**", handle);
  await page.route("**/notification-templates/**", handle);
  return {
    teamsBody: () => teamsBody,
    slackBody: () => slackBody,
  };
}

test("separates approval, notification, and conversation readiness without leaking the saved URL", async ({ page }, testInfo) => {
  if (process.env["FDAI_SETTINGS_VIEWPORT"] === "constrained") {
    await page.setViewportSize({ width: 993, height: 641 });
  }
  const fixture = await installFixture(page);
  await page.goto("/settings/integrations");

  await expect(page.getByRole("heading", { name: "A1 human approvals" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "A2 alerts and A4 digests" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "A3 conversations" })).toBeVisible();
  await expect(page.getByText("Teams A1 approval delivery")).toBeVisible();
  await expect(page.getByText("Teams A2 operational alerts")).toBeVisible();
  await expect(page.getByText("Teams A3 conversations")).toBeVisible();
  await expect(page.getByText("Not observed here").first()).toBeVisible();

  await expect(page.getByRole("heading", { name: "Connect and test Teams Workflows" })).toBeVisible();
  await expect(page.getByText("Binding saved")).toBeVisible();

  const teamsInput = page.getByLabel("Teams Workflows HTTP URL");
  const teamsButton = page.getByRole("button", { name: "Test saved binding" });
  const maskedUrl =
    "https://••••••••/workflows/...da483a70/triggers/manual/paths/invoke?sig=••••••••••••";
  await expect(teamsInput).toHaveValue(maskedUrl);
  await expect(teamsInput).toHaveAttribute(
    "placeholder",
    "workflow ...da483a70 / sha256:123456789abc",
  );
  await expect(page.getByRole("button", { name: "Show saved URL" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Copy saved URL" })).toBeVisible();
  const inputBox = await teamsInput.boundingBox();
  const buttonBox = await teamsButton.boundingBox();
  expect(inputBox).not.toBeNull();
  expect(buttonBox).not.toBeNull();
  if (testInfo.project.name === "mobile-chromium") {
    expect(buttonBox?.y ?? 0).toBeGreaterThan(
      (inputBox?.y ?? 0) + (inputBox?.height ?? 0),
    );
  } else {
    expect(Math.abs(
      (inputBox?.y ?? 0) + (inputBox?.height ?? 0) / 2
      - ((buttonBox?.y ?? 0) + (buttonBox?.height ?? 0) / 2),
    )).toBeLessThanOrEqual(4);
    expect(buttonBox?.x ?? 0).toBeGreaterThan(
      (inputBox?.x ?? 0) + (inputBox?.width ?? 0),
    );
  }
  await expect(teamsInput).toHaveAttribute("autocomplete", "off");
  await expect(page.getByText(/The saved URL stays masked until revealed/)).toBeVisible();
  await page.getByRole("button", { name: "Show saved URL" }).click();
  await expect(teamsInput).toHaveValue(webhookUrl);
  await page.getByRole("button", { name: "Hide saved URL" }).click();
  await expect(teamsInput).toHaveValue(maskedUrl);
  await expect(
    page.getByRole("checkbox", { name: /A2 operational alert channel/ }),
  ).toBeChecked();
  await page.getByRole("button", { name: "Teams A2 only" }).click();
  await expect(page.getByText("Single channel (1 selected)").first()).toBeVisible();
  await page.getByRole("button", { name: "Select all" }).click();
  await expect(page.getByText("Multi-channel simultaneous (5 selected)")).toBeVisible();
  await teamsInput.fill(webhookUrl);
  await page.getByRole("button", { name: "Save and send test" }).click();

  await expect(page.getByText("Saved and test accepted")).toBeVisible();
  await expect(teamsInput).toHaveValue(maskedUrl);
  expect(fixture.teamsBody()).toMatchObject({ webhook_url: webhookUrl });
  expect(await page.content()).not.toContain("sig=abcdefghijklmnopqrstuvwxyz012345");

  const slackInput = page.getByLabel("One-time Slack webhook URL");
  await expect(slackInput).toHaveAttribute("type", "password");
  await slackInput.fill(slackWebhookUrl);
  await page.getByRole("button", { name: "Send Slack test" }).click();

  await expect(page.getByText("Accepted", { exact: true })).toBeVisible();
  await expect(slackInput).toHaveValue("");
  expect(fixture.slackBody()).toMatchObject({ webhook_url: slackWebhookUrl });

  for (const selector of ["html", ".settings-route", ".settings-webhook-diagnostic"]) {
    const dimensions = await page.locator(selector).evaluateAll((elements) =>
      elements.map((element) => ({
        clientWidth: element.clientWidth,
        scrollWidth: element.scrollWidth,
      })),
    );
    for (const element of dimensions) {
      expect(element.scrollWidth).toBeLessThanOrEqual(element.clientWidth);
    }
  }
  if (process.env["FDAI_CAPTURE_SETTINGS_SCREENSHOT"] === "1") {
    await page
      .getByRole("heading", { name: "Connect and test Teams Workflows" })
      .scrollIntoViewIfNeeded();
    await page.screenshot({
      path: test.info().outputPath("settings-teams-workflow.png"),
      fullPage: true,
    });
  }
});

test("exposes masked URL with reveal and copy controls for Contributor role while keeping replacement Owner-only", async ({ page }) => {
  await installFixture(page);
  await page.route("**/runtime/settings", async (route) => {
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        ...runtimeSettings,
        can_manage: false,
      }),
    });
  });
  await page.goto("/settings/integrations");

  const maskedUrl =
    "https://••••••••/workflows/...da483a70/triggers/manual/paths/invoke?sig=••••••••••••";
  const teamsInput = page.getByLabel("Teams Workflows HTTP URL");
  await expect(teamsInput).toHaveValue(maskedUrl);
  await expect(teamsInput).toHaveAttribute("readonly", "");
  await expect(page.getByRole("button", { name: "Test saved binding" })).toHaveCount(0);

  const revealButton = page.getByRole("button", { name: "Show saved URL" });
  const copyButton = page.getByRole("button", { name: "Copy saved URL" });
  await expect(revealButton).toBeVisible();
  await expect(copyButton).toBeVisible();

  await revealButton.click();
  await expect(teamsInput).toHaveValue(webhookUrl);
  await page.getByRole("button", { name: "Hide saved URL" }).click();
  await expect(teamsInput).toHaveValue(maskedUrl);
});
