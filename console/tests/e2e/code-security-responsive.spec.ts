// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page, type Route } from "@playwright/test";

const revision = "0123456789abcdef0123456789abcdef01234567";

function review(alias: string, overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    repository_alias: alias,
    revision,
    review_digest: "4".repeat(64),
    recorded_at: "2026-10-07T08:00:00+00:00",
    issue_count: 12,
    by_priority: { P0: 1, P1: 3, P2: 4, P3: 4, P4: 0 },
    by_severity: { critical: 1, high: 3, medium: 4, low: 2, undetermined: 2 },
    by_confidence: { hypothesis: 2, reported: 6, corroborated: 2, verified: 2, proven: 0 },
    known_exploited_count: 0,
    exposure: "exposed",
    coverage_complete: true,
    top_issue_ids: ["FDAI-SEC-0123456789ab"],
    decision: "urgent",
    ...overrides,
  };
}

async function mockApi(
  page: Page,
  posted: unknown[] = [],
  repositories: readonly Record<string, unknown>[] = [
    {
      repository_alias: "payments-api-with-a-deliberately-long-repository-alias",
      provider: "github",
      location: "example-organization/payments-api-with-a-deliberately-long-name",
      default_ref: "main",
      exposure: "exposed",
      enabled: true,
      registered_at: "2026-10-07T08:00:00+00:00",
    },
  ],
): Promise<void> {
  const handleApi = async (route: Route) => {
    const path = new URL(route.request().url()).pathname.replace(/^\/api/, "");
    if (path === "/code-security/repositories" && route.request().method() === "POST") {
      posted.push(route.request().postDataJSON());
      await route.fulfill({
        status: 202,
        json: {
          request_id: `operator-${"e".repeat(32)}`,
          correlation_id: null,
          dispatch_status: "pending",
          accepted_at: "2026-10-08T08:00:00+00:00",
          durably_queued: true,
        },
      });
      return;
    }
    if (path === "/code-security/issues") {
      await route.fulfill({
        json: {
          surface: "code-security-issues",
          repository_alias: "payments-api-with-a-deliberately-long-repository-alias",
          revision,
          source: "postgresql:state_kv:code-security-issues",
          available: true,
          complete: true,
          truncated: false,
          issues: [
            {
              issue_id: "FDAI-SEC-0123456789ab",
              title: "Command injection from untrusted input",
              priority: "P0",
              due_days: 2,
              severity: "undetermined",
              confidence: "verified",
              weakness_class: "command_injection",
              cwe_ids: [78],
              advisory_ids: [],
              package: null,
              producers: ["Opengrep", "gitleaks"],
              known_exploited: false,
              severity_floor: "medium",
              severity_ceiling: "critical",
              severity_rationale: "The sink permits code execution; the attacker position is not verified.",
              deciding_facts: ["attack_vector"],
              location: { path: "src/app.ts", start_line: 42 },
              code_context: {
                highlight_start: 42,
                highlight_end: 42,
                redacted: false,
                lines: [
                  { number: 41, text: "const command = request.query.command;" },
                  { number: 42, text: "exec(command);" },
                ],
              },
              flow_steps: [
                {
                  kind: "source",
                  path: "src/api.ts",
                  line: 18,
                  end_line: 18,
                  node_id: "source:request",
                  call_context: ["function:route"],
                },
                {
                  kind: "call",
                  path: "src/api.ts",
                  line: 20,
                  end_line: 20,
                  node_id: "call:execute",
                  call_context: ["function:route", "function:execute"],
                },
                {
                  kind: "return",
                  path: "src/app.ts",
                  line: 41,
                  end_line: 41,
                  node_id: "call:execute",
                  call_context: ["function:route", "function:execute"],
                },
                {
                  kind: "sink",
                  path: "src/app.ts",
                  line: 42,
                  end_line: 42,
                  node_id: "sink:exec",
                  call_context: ["function:route", "function:execute"],
                },
              ],
              analysis_evidence: {
                path_id: "path:0123456789abcdef",
                path_digest: `sha256:${"1".repeat(64)}`,
                graph_digest: `sha256:${"2".repeat(64)}`,
                graph_schema_version: "1.1.0",
                path_schema_version: "1.1.0",
                rule_version: "1.0.0",
                frontend_versions: {
                  "fdai.typescript.model": "1.1.0",
                  "typescript-compiler": "5.9.3",
                },
                coverage_limits: ["typescript.unresolved-call:example"],
              },
            },
            {
              issue_id: "FDAI-SEC-ba9876543210",
              title: "Vulnerable dependency",
              priority: "P1",
              due_days: 7,
              severity: "high",
              confidence: "corroborated",
              weakness_class: "vulnerable_dependency",
              cwe_ids: [],
              advisory_ids: ["CVE-2026-12345", "GHSA-abcd-efgh-ijkl"],
              package: "example-deliberately-long-dependency-package-name",
              producers: ["Trivy", "osv-scanner"],
              known_exploited: true,
              severity_floor: "high",
              severity_ceiling: "high",
              severity_rationale: "The dependency advisory reports a high base severity.",
              deciding_facts: [],
              location: { path: "package-lock.json", start_line: 18 },
              code_context: null,
              flow_steps: [],
            },
          ],
          artifacts: {
            mode: "full",
            html: "<!doctype html><html><head><title>FDAI report</title></head><body><h1>FDAI report</h1></body></html>",
            sarif: '{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"FDAI"}},"results":[]}]}',
          },
          scorecard: {
            total: 2,
            determined: 1,
            critical: 0,
            high: 1,
            medium: 0,
            low: 0,
            informational: 0,
            needs_review: 1,
            potential_critical: 1,
            potential_high: 0,
            potential_medium: 0,
            potential_low: 0,
          },
          coverage: {
            complete: false,
            limits: ["scanner osv-scanner exited 127"],
            details_available: true,
          },
          review_summary: {
            recorded_total: 2,
            recorded_determined: 1,
            recorded_needs_review: 1,
            shown_total: 2,
            truncated: false,
            recorded_by_severity: {
              critical: 0,
              high: 1,
              medium: 0,
              low: 0,
              undetermined: 1,
            },
          },
          gaps: [],
        },
      });
      return;
    }
    if (path === "/code-security/scan-requests" && route.request().method() === "POST") {
      posted.push(route.request().postDataJSON());
      await route.fulfill({
        status: 202,
        json: {
          request_id: `operator-${"c".repeat(32)}`,
          correlation_id: null,
          dispatch_status: "pending",
          accepted_at: "2026-10-08T08:00:00+00:00",
          durably_queued: true,
        },
      });
      return;
    }
    if (path === "/code-security/worker-status") {
      await route.fulfill({
        json: {
          surface: "code-security-worker-status",
          available: true,
          complete: true,
          source: "postgresql:state_kv:code-security-worker",
          status: {
            state: "ready",
            phase: "idle",
            fresh: true,
            recorded_at: "2026-10-08T08:00:00+00:00",
            next_request_at: "2026-10-08T08:00:05+00:00",
            next_schedule_at: "2026-10-08T08:05:00+00:00",
            request_interval_seconds: 5,
            schedule_interval_seconds: 300,
            request_processed: 0,
            schedule_checked: 1,
            schedule_scanned: 0,
            schedule_unchanged: 1,
            schedule_failed: 0,
          },
          gaps: [],
        },
      });
      return;
    }
    if (path === "/code-security/repositories") {
      await route.fulfill({
        json: {
          surface: "code-security-repositories",
          available: true,
          complete: true,
          source: "postgresql:state_kv:code-security-repository",
          repositories,
          gaps: [],
        },
      });
      return;
    }
    if (path === "/code-security/scan-requests") {
      await route.fulfill({
        json: {
          surface: "code-security-scan-requests",
          available: true,
          complete: true,
          source: "postgresql:state_kv:operator-proposal",
          requests: [
            {
              request_id: `operator-${"a".repeat(32)}`,
              kind: "scan",
              action: null,
              location: null,
              repository_alias: "payments-api-with-a-deliberately-long-repository-alias",
              ref: "release/2026-10",
              status: "completed",
              accepted_at: "2026-10-07T08:00:00+00:00",
              closed_at: "2026-10-07T08:04:00+00:00",
              rejection_reason: null,
              result: { revision, decision: "urgent", issue_count: 12, coverage_complete: true },
            },
            {
              request_id: `operator-${"b".repeat(32)}`,
              kind: "scan",
              action: null,
              location: null,
              repository_alias: "payments-api-with-a-deliberately-long-repository-alias",
              ref: null,
              status: "rejected",
              accepted_at: "2026-10-07T07:00:00+00:00",
              closed_at: "2026-10-07T07:00:05+00:00",
              rejection_reason: "source_unavailable",
              result: null,
            },
            {
              request_id: `operator-${"d".repeat(32)}`,
              kind: "repository_change",
              action: "register",
              location: "example-organization/payments-api-with-a-deliberately-long-name",
              repository_alias: "payments-api-with-a-deliberately-long-repository-alias",
              ref: null,
              status: "completed",
              accepted_at: "2026-10-07T06:00:00+00:00",
              closed_at: "2026-10-07T06:00:05+00:00",
              rejection_reason: null,
              result: {
                enabled: true,
                initial_scan: {
                  status: "completed",
                  revision,
                  decision: "urgent",
                  issue_count: 12,
                  coverage_complete: true,
                },
              },
            },
          ],
          gaps: [],
        },
      });
      return;
    }
    if (path === "/system/data-sources") {
      await route.fulfill({
        json: {
          surface: "read-data-sources",
          sources: [
            {
              key: "operational-state",
              source: "postgresql",
              routes: [
                "/code-security/reviews",
                "/code-security/packs",
                "/code-security/repositories",
                "/code-security/scan-requests",
                "/code-security/issues",
              ],
              availability: "available",
              configured: true,
              reachable: true,
              authoritative: true,
              durable: true,
              synthetic: false,
              reason: null,
              last_observed_at: "2026-10-07T08:00:00Z",
            },
          ],
        },
      });
      return;
    }
    if (path === "/code-security/reviews") {
      await route.fulfill({
        json: {
          surface: "code-security-reviews",
          available: true,
          complete: false,
          source: "postgresql:state_kv:code-security-review",
          reviews: [
            review("payments-api-with-a-deliberately-long-repository-alias", {
              source: {
                kind: "git_repository",
                provider: "github",
                revision_kind: "commit",
                trigger: "console",
                request_id: `operator-${"a".repeat(32)}`,
              },
              producers: ["Opengrep", "gitleaks"],
            }),
            review("mdash-imported-service", {
              source: { kind: "external_sarif", provider: "mdash", revision_kind: "commit", trigger: "cli", request_id: null },
              producers: ["MDASH"],
            }),
            review("example-service", {
              decision: "coverage_incomplete",
              coverage_complete: false,
              issue_count: 0,
              by_priority: { P0: 0, P1: 0, P2: 0, P3: 0, P4: 0 },
            }),
          ],
          gaps: [{ reason_code: "code_security_review_malformed" }],
        },
      });
      return;
    }
    if (path === "/code-security/packs") {
      await route.fulfill({
        json: {
          surface: "code-security-packs",
          available: true,
          complete: true,
          source: "postgresql:state_kv:code-security-pack",
          packs: [
            {
              pack_id: "fedcba987654",
              base_commit: revision,
              issue_count: 12,
              recorded_at: "2026-10-07T08:00:00+00:00",
              expires_at: "2099-10-14T08:00:00+00:00",
              revoked: false,
              latest_verification: {
                rescan_revision: revision,
                recorded_at: "2026-10-08T08:00:00+00:00",
                verdicts: { fixed_verified: 9, still_present: 2, inconclusive: 1, not_applicable: 0 },
              },
              adjudications: [],
            },
          ],
          gaps: [],
        },
      });
      return;
    }
    await route.fulfill({ status: 503, json: { detail: "unavailable" } });
  };
  await page.route("**/api/**", handleApi);
  await page.route("**/system/data-sources*", handleApi);
  await page.route("**/code-security/**", handleApi);
}

for (const viewport of [
  { width: 1440, height: 900 },
  { width: 993, height: 641 },
  { width: 390, height: 844 },
]) {
  test(`renders code-security reviews without overflow at ${viewport.width}px`, async ({ page }) => {
    await page.setViewportSize(viewport);
    await mockApi(page);
    await page.goto("/code-security");

    await expect(page.getByRole("heading", { name: "Code security" }).first()).toBeVisible();
    await expect(page.getByText("payments-api-with-a-deliberately-long-repository-alias").first()).toBeVisible();
    await expect(page.getByText("Coverage incomplete").first()).toBeVisible();
    await expect(page.getByText("Withheld review records")).toBeVisible();
    await expect(page.getByRole("heading", { name: "Remediation packs" })).toBeVisible();
    await expect(page.getByText("fedcba987654", { exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: /approve|execute|fix/i })).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Repository scans" })).toBeVisible();
    await expect(page.getByText("Automation ready").first()).toBeVisible();
    await expect(page.getByText("The repository or ref could not be fetched.")).toBeVisible();
    await expect(page.getByText("Initial scan: Urgent - 12 issues")).toBeVisible();
    await page.getByRole("button", { name: /External SARIF/ }).click();
    await expect(page.getByText("mdash-imported-service")).toBeVisible();
    await expect(page.getByText("example-service", { exact: true })).toHaveCount(0);
    await page.getByRole("button", { name: /All sources/ }).click();
    await page.getByRole("button", { name: /^View payments-api-with-a-deliberately-long-repository-alias/ }).click();
    await expect(page.getByRole("heading", { name: /Issues in this review/ })).toBeVisible();
    await expect(page.getByRole("button", { name: /Needs review 1/ })).toBeVisible();
    await expect(page.getByLabel("Severity scorecard")).toContainText(
      "Critical ceiling shown1",
    );
    await expect(page.getByRole("alert")).toContainText("osv-scanner failed with exit code 127");
    await page.getByRole("button", { name: /Vulnerable dependency/ }).click();
    await expect(page.getByRole("article", { name: "Issue details" })).toContainText(
      "example-deliberately-long-dependency-package-name CVE-2026-12345, GHSA-abcd-efgh-ijkl",
    );
    await page.getByRole("button", { name: "FDAI-SEC-0123456789ab" }).click();
    const detail = page.getByRole("article", { name: "Issue details" });
    await expect(detail).toContainText("CWE-78");
    await expect(detail).toContainText("Command injection from untrusted input");
    await expect(detail).toContainText("medium - critical");
    await expect(detail).toContainText("src/app.ts:42");
    await expect(detail.getByLabel("Code context")).toContainText("exec(command);");
    await expect(detail.getByLabel("Evidence flow")).toContainText("src/api.ts:18");
    await expect(detail.getByLabel("Evidence flow")).toContainText("Call");
    await expect(detail.getByLabel("Evidence flow")).toContainText("Return");
    await expect(detail.getByLabel("Evidence flow")).toContainText(
      "function:route / function:execute",
    );
    await expect(detail.getByLabel("Evidence flow")).toContainText("src/app.ts:42");
    await detail.getByText("Analysis evidence", { exact: true }).click();
    await expect(detail).toContainText(`sha256:${"2".repeat(64)}`);
    await expect(detail).toContainText("typescript-compiler 5.9.3");
    await expect(detail).toContainText("typescript.unresolved-call:example");
    await expect(detail.getByRole("link", { name: "Open file on GitHub" })).toHaveAttribute(
      "href",
      `${"https://github.com/example-organization/payments-api-with-a-deliberately-long-name/blob/"}${revision}/src/app.ts#L42`,
    );
    await page.getByRole("button", { name: "View HTML report" }).click();
    const htmlReport = page.getByTitle("Code-security HTML report");
    await expect(htmlReport).toBeVisible();
    const reportGeometry = await page
      .frameLocator('iframe[title="Code-security HTML report"]')
      .locator("html")
      .evaluate((root) => ({
        scrollWidth: root.scrollWidth,
        clientWidth: root.clientWidth,
      }));
    expect(reportGeometry.scrollWidth).toBeLessThanOrEqual(reportGeometry.clientWidth);
    await page.getByRole("button", { name: "View SARIF" }).click();
    await expect(page.getByLabel("Code-security SARIF")).toContainText('"version": "2.1.0"');

    const geometry = await page.evaluate(() => {
      const main = document.querySelector("main");
      return {
        documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        mainOverflow: main === null ? null : main.scrollWidth - main.clientWidth,
      };
    });
    expect(geometry.documentOverflow).toBeLessThanOrEqual(0);
    expect(geometry.mainOverflow).not.toBeNull();
    expect(geometry.mainOverflow!).toBeLessThanOrEqual(0);
    if (viewport.width === 390) {
      const targetHeights = await page
        .locator(
          ".code-security-severity-filters button, "
            + ".code-security-finding-tools input, "
            + ".code-security-finding-tools select, "
            + ".code-security-finding-pagination button",
        )
        .evaluateAll((elements) => elements.map((element) => element.getBoundingClientRect().height));
      expect(targetHeights.length).toBeGreaterThan(0);
      expect(Math.min(...targetHeights)).toBeGreaterThanOrEqual(44);
    }
  });
}

test("queues a scan request for a registered repository", async ({ page }) => {
  const posted: unknown[] = [];
  await mockApi(page, posted);
  await page.goto("/code-security");
  await page.getByLabel("Branch, tag, or commit").fill("release/2026-10");
  await page.getByRole("button", { name: "Request scan" }).click();
  await expect(page.getByText("Scan request queued.", { exact: false })).toBeVisible();
  expect(posted).toEqual([
    {
      repository_alias: "payments-api-with-a-deliberately-long-repository-alias",
      ref: "release/2026-10",
    },
  ]);
});

test("queues an Owner registration change from the Console", async ({ page }) => {
  const posted: unknown[] = [];
  await mockApi(page, posted);
  await page.goto("/code-security");
  await page.getByText("Register a GitHub repository").click();
  const form = page.locator(".code-security-register-form");
  await form.getByLabel("GitHub repository", { exact: true }).fill("example-organization/new-service");
  await form.getByText("Repository settings").click();
  await expect(form.getByLabel("Alias", { exact: true })).toHaveValue("new-service");
  await form.getByLabel("Exposure", { exact: true }).selectOption("internal");
  await page.getByRole("button", { name: "Request registration" }).click();
  await expect(page.getByText("Change request queued.", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "Disable" }).first().click();
  expect(posted).toEqual([
    {
      action: "register",
      repository_alias: "new-service",
      location: "example-organization/new-service",
      exposure: "internal",
    },
    { action: "disable", repository_alias: "payments-api-with-a-deliberately-long-repository-alias" },
  ]);
});

test("presents repository registration as the primary empty-state task", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await mockApi(page, [], []);
  await page.goto("/code-security");

  const registration = page.locator(".code-security-register");
  await expect(registration).toHaveAttribute("open", "");
  await expect(page.getByLabel("GitHub repository", { exact: true })).toBeVisible();
  const workflow = page.getByRole("list", { name: "Repository scan workflow" });
  await expect(workflow.getByText("Register", { exact: true })).toBeVisible();
  await expect(workflow.getByText("Scan", { exact: true })).toBeVisible();
  await expect(workflow.getByText("Review", { exact: true })).toBeVisible();
  await expect(page.getByLabel("Alias", { exact: true })).toBeHidden();
  await expect(page.getByRole("button", { name: "Request registration" })).toBeDisabled();
  await expect(page.getByText("No repository is registered for Console scans.")).toHaveCount(0);

  await page.getByLabel("GitHub repository", { exact: true }).fill("https://github.com/example/new-service.git");
  await page.getByLabel("GitHub repository", { exact: true }).blur();
  await expect(page.getByLabel("GitHub repository", { exact: true })).toHaveValue("example/new-service");
  await expect(page.getByRole("button", { name: "Request registration" })).toBeEnabled();
  await page.getByText("Repository settings").click();
  await expect(page.getByLabel("Alias", { exact: true })).toHaveValue("new-service");

  const geometry = await registration.evaluate((element) => {
    const primary = element.querySelector(".code-security-register-primary");
    const location = element.querySelector<HTMLInputElement>(".code-security-register-location input");
    const button = element.querySelector<HTMLButtonElement>(".code-security-register-submit");
    const summary = element.querySelector("summary");
    if (primary === null || location === null || button === null || summary === null) {
      throw new Error("registration controls missing");
    }
    return {
      columns: getComputedStyle(primary).gridTemplateColumns.split(" ").length,
      inputHeight: location.getBoundingClientRect().height,
      controlTopDelta: button.getBoundingClientRect().top - location.getBoundingClientRect().top,
      summaryHeight: summary.getBoundingClientRect().height,
      documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    };
  });
  expect(geometry.columns).toBe(2);
  expect(geometry.inputHeight).toBeGreaterThanOrEqual(40);
  expect(Math.abs(geometry.controlTopDelta)).toBeLessThanOrEqual(1);
  expect(geometry.summaryHeight).toBeGreaterThanOrEqual(48);
  expect(geometry.documentOverflow).toBeLessThanOrEqual(0);

  await page.setViewportSize({ width: 390, height: 844 });
  const mobileGeometry = await registration.evaluate((element) => {
    const primary = element.querySelector(".code-security-register-primary");
    const settings = [...element.querySelectorAll(".code-security-register-settings-grid label")]
      .map((field) => field.getBoundingClientRect());
    const input = element.querySelector(".code-security-register-location input");
    const button = element.querySelector("button");
    if (primary === null || settings.length === 0 || input === null || button === null) {
      throw new Error("registration controls missing");
    }
    return {
      primaryColumns: getComputedStyle(primary).gridTemplateColumns.split(" ").length,
      settingsOneColumn: settings.every((field) => Math.abs(field.width - settings[0]!.width) < 1)
        && settings.every((field, index) => index === 0 || field.top > settings[index - 1]!.top),
      inputHeight: input.getBoundingClientRect().height,
      buttonHeight: button.getBoundingClientRect().height,
      documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    };
  });
  expect(mobileGeometry.primaryColumns).toBe(1);
  expect(mobileGeometry.settingsOneColumn).toBe(true);
  expect(mobileGeometry.inputHeight).toBeGreaterThanOrEqual(44);
  expect(mobileGeometry.buttonHeight).toBeGreaterThanOrEqual(44);
  expect(mobileGeometry.documentOverflow).toBeLessThanOrEqual(0);
});
