// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page, type Route } from "@playwright/test";

const lifecycleAssessment = {
  idempotency_key: "analyzer:cluster/example/pod/orders:pod_replacement:1",
  resource_ref: "cluster/example/pod/orders-with-a-very-long-immutable-identity-segment",
  resource_kind: "kubernetes_pod",
  signal: "pod_replacement",
  occurred_at: "2026-08-31T06:59:50Z",
  recorded_at: "2026-08-31T07:00:00Z",
  current_state: "running",
  detection_latency_seconds: 10,
  evidence_complete: true,
  evidence_state: "complete",
  publication: {
    current: "duplicate_suppressed",
    attempts: ["published", "duplicate_suppressed"],
    duplicate_observed: true,
  },
  recovery_state: "verified",
  evidence_refs: [
    "kubernetes:pod/old/uid/very-long-retained-evidence-reference",
    "kubernetes:pod/new/uid/very-long-current-evidence-reference",
  ],
  cause_claim_supported: false,
  execution_authority: false,
} as const;

const noPublications = {
  published: 0,
  published_receipt_unrecorded: 0,
  duplicate_suppressed: 0,
  reconciled_duplicate: 0,
  publish_uncertain: 0,
  awaiting_reconciliation: 0,
  failed: 0,
} as const;

async function json(route: Route, body: unknown, status = 200): Promise<void> {
  await route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
}

async function installFixture(page: Page, historyAvailable = false): Promise<void> {
  const handle = async (route: Route): Promise<void> => {
    if (route.request().resourceType() === "document") {
      await route.continue();
      return;
    }
    const path = new URL(route.request().url()).pathname.replace(/^\/api(?=\/)/, "");
    if (path === "/system/data-sources") {
      await json(route, {
        surface: "read-data-sources",
        sources: [{
          key: "detection-readiness",
          source: "browser-test-fixture",
          routes: ["/detection-coverage", "/detection-readiness"],
          availability: "available",
          configured: true,
          reachable: true,
          authoritative: true,
          durable: true,
          synthetic: true,
          reason: null,
        }],
      });
      return;
    }
    if (path === "/detection-coverage" || path === "/detection-readiness") {
      await json(route, {
        source: "postgresql:state_kv:detection-readiness",
        history_available: historyAvailable,
        observed_at: "2026-08-31T07:00:00Z",
        target_count: 0,
        counts: { ready: 0, partial: 0, blocked: 0, stale: 0, unauthorized: 0, unknown: 0 },
        targets: [],
        analyzer_coverage: {
          schema_version: "1.1.0",
          status: "available",
          unavailable_reason: null,
          source: "postgresql:state_kv:analyzer-tick-receipt",
          recorded_at: "2026-08-31T07:00:00Z",
          run_attempt_id: "browser-test-attempt",
          candidate_count: 3,
          selected_count: 3,
          evaluated_count: 2,
          held_count: 0,
          finding_count: 1,
          unsupported_count: 0,
          error_count: 1,
          unattributed_error_count: 0,
          unattributed_error_codes: [],
          publication_counts: {
            ...noPublications,
            duplicate_suppressed: 1,
          },
          resource_types: [
            {
              resource_type: "api-gateway",
              candidate_count: 1,
              selected_count: 1,
              evaluated_count: 1,
              held_count: 0,
              held_reason_counts: {},
              finding_count: 0,
              unsupported_count: 0,
              error_count: 0,
              error_codes: [],
              publication_counts: noPublications,
            },
            {
              resource_type: "kubernetes-cluster",
              candidate_count: 1,
              selected_count: 1,
              evaluated_count: 1,
              held_count: 0,
              held_reason_counts: {},
              finding_count: 1,
              unsupported_count: 0,
              error_count: 0,
              error_codes: [],
              publication_counts: {
                ...noPublications,
                duplicate_suppressed: 1,
              },
            },
            {
              resource_type: "mysql-server",
              candidate_count: 1,
              selected_count: 1,
              evaluated_count: 0,
              held_count: 0,
              held_reason_counts: {},
              finding_count: 0,
              unsupported_count: 0,
              error_count: 1,
              error_codes: ["analyzer_timeout"],
              publication_counts: noPublications,
            },
          ],
          resources: [
            {
              resource_ref: "resource/api",
              resource_type: "api-gateway",
              resource_kind: "api_management",
              evaluation_state: "evaluated_no_finding",
              finding_count: 0,
              unsupported_count: 0,
              error_count: 0,
              error_codes: [],
              publication_counts: noPublications,
            },
            {
              resource_ref: lifecycleAssessment.resource_ref,
              resource_type: "kubernetes-cluster",
              resource_kind: "aks_cluster",
              evaluation_state: "finding",
              finding_count: 1,
              unsupported_count: 0,
              error_count: 0,
              error_codes: [],
              publication_counts: {
                ...noPublications,
                duplicate_suppressed: 1,
              },
            },
            {
              resource_ref: "resource/mysql",
              resource_type: "mysql-server",
              resource_kind: "mysql_flexible_server",
              evaluation_state: "evaluation_error",
              finding_count: 0,
              unsupported_count: 0,
              error_count: 1,
              error_codes: ["analyzer_timeout"],
              publication_counts: noPublications,
            },
          ],
          cause_claim_supported: false,
          execution_authority: false,
        },
        analyzer_run: {
          source: "postgresql:state_kv:analyzer-tick-receipt",
          recorded_at: "2026-08-31T06:55:00Z",
          targets: 22,
          findings: 0,
          published: 0,
          duplicates_suppressed: 0,
          uncertain: 0,
          configured_targets: 0,
          discovered_targets: 22,
          candidate_count: 35,
          inventory_consulted: true,
          source_complete: true,
          truncated: false,
          skipped_reasons: ["unverified_state_fact"],
          skipped_reason_counts: { unverified_state_fact: 13 },
          unsupported_target_count: 0,
          analyzer_error_count: 0,
          publish_error_count: 0,
          receipt_error_count: 0,
          scheduling: "local_loop",
          metric_access: "available",
          event_publication: "unverified",
          execution_authority: false,
        },
        lifecycle: {
          source: "postgresql:state_kv:analyzer-finding-receipt",
          observed_at: "2026-08-31T07:00:00Z",
          retained_from: "2026-08-31T06:45:05Z",
          receipt_count: 5,
          receipt_limit: 500,
          target_count: 3,
          assessment_count: 5,
          evidence_counts: { complete: 2, incomplete: 1, conflicting: 1, missed: 1 },
          targets: [
            {
              resource_ref: lifecycleAssessment.resource_ref,
              current: lifecycleAssessment,
              history: [
                {
                  ...lifecycleAssessment,
                  idempotency_key: "analyzer:orders:container_restart:0",
                  signal: "container_restart",
                  occurred_at: "2026-08-31T06:50:00Z",
                  recorded_at: "2026-08-31T06:50:07Z",
                  current_state: "failed",
                  publication: {
                    current: "published",
                    attempts: ["published"],
                    duplicate_observed: false,
                  },
                  recovery_state: "open",
                },
                {
                  ...lifecycleAssessment,
                  idempotency_key: "analyzer:orders:insufficient_evidence:0",
                  signal: "insufficient_evidence",
                  occurred_at: "2026-08-31T06:45:00Z",
                  recorded_at: "2026-08-31T06:45:05Z",
                  current_state: "unknown",
                  evidence_complete: false,
                  evidence_state: "missed",
                  publication: {
                    current: "published",
                    attempts: ["published"],
                    duplicate_observed: false,
                  },
                  recovery_state: "unknown",
                },
              ],
            },
            {
              resource_ref: "cluster/example/pod/conflicting",
              current: {
                ...lifecycleAssessment,
                idempotency_key: "analyzer:conflicting",
                resource_ref: "cluster/example/pod/conflicting",
                signal: "conflicting_evidence",
                evidence_complete: false,
                evidence_state: "conflicting",
                recovery_state: "unknown",
              },
              history: [],
            },
            {
              resource_ref: "resource/api/incomplete",
              current: {
                ...lifecycleAssessment,
                idempotency_key: "analyzer:incomplete",
                resource_ref: "resource/api/incomplete",
                resource_kind: "api_management",
                signal: "insufficient_evidence",
                current_state: "degraded",
                evidence_complete: false,
                evidence_state: "incomplete",
                recovery_state: "unknown",
              },
              history: [],
            },
          ],
        },
      });
      return;
    }
    await json(route, { detail: `unmocked browser-test route: ${path}` }, 404);
  };
  await page.route("**/api/**", handle);
  await page.route("**/system/data-sources", handle);
  await page.route(
    (url) => ["/detection-coverage", "/detection-readiness"].includes(url.pathname),
    handle,
  );
}

async function expectNoHorizontalOverflow(page: Page, selectors: string[]): Promise<void> {
  for (const selector of selectors) {
    const dimensions = await page.locator(selector).first().evaluate((element) => ({
      clientWidth: element.clientWidth,
      scrollWidth: element.scrollWidth,
    }));
    expect(
      dimensions.scrollWidth,
      `${selector} overflowed: ${dimensions.scrollWidth} > ${dimensions.clientWidth}`,
    ).toBeLessThanOrEqual(dimensions.clientWidth);
  }
}

async function openFindings(page: Page): Promise<ReturnType<Page["getByRole"]>> {
  await page.getByRole("tab", { name: "Findings" }).click();
  await expect(page.locator("#detection-readiness-panel-coverage")).toHaveCSS("display", "none");
  const region = page.getByRole("region", { name: "Retained findings and delivery" });
  await expect(region).toBeVisible();
  return region;
}

test.describe.configure({ mode: "serial" });

for (const locale of ["en", "ko"] as const) {
  test(`pages beyond 500 assessments and reuses visited history pages (${locale})`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await installFixture(page, true);
    let reads = 0;
    let unavailable = false;
    await page.route(url => url.searchParams.get("view") === "history", async route => {
      reads++;
      if (unavailable) {
        await json(route, { error: { message: "history source unavailable" } }, 503);
        return;
      }
      const params = new URL(route.request().url()).searchParams;
      const q = params.get("q") ?? "";
      const size = Number(params.get("limit"));
      const offset = Number(params.get("cursor") ?? 0);
      const total = q ? 1 : 603;
      const count = Math.min(size, total - offset);
      const targets = Array.from({ length: count }, (_, index) => {
        const id = q ? 602 : offset + index;
        const resource = `history-resource-${id}`;
        return { resource_ref: resource,
          current: { ...lifecycleAssessment, idempotency_key: `history-${id}`, resource_ref: resource },
          history: [] };
      });
      await json(route, {
        execution_authority: false,
        lifecycle: { source: "postgresql:state_kv:analyzer-finding-receipt",
          observed_at: lifecycleAssessment.recorded_at, retained_from: lifecycleAssessment.recorded_at,
          receipt_count: count, receipt_limit: size * 7, target_count: count, assessment_count: count,
          evidence_counts: { complete: count, incomplete: 0, conflicting: 0, missed: 0 }, targets },
        pagination: { total_receipts: total, total_assessments: total, total_targets: total,
          observed_at: lifecycleAssessment.recorded_at, retained_from: lifecycleAssessment.recorded_at,
          evidence_counts: { complete: total, incomplete: 0, conflicting: 0, missed: 0 },
          snapshot_at: "2026-11-03T00:00:00Z", offset, page_size: size,
          next_cursor: offset + count < total ? String(offset + count) : null },
      });
    });
    await page.goto(`/detection-coverage?data=live&locale=${locale}#detection-findings`);
    const region = page.locator("#detection-readiness-panel-findings");
    const pager = region.locator(".detection-history-pager");
    const next = pager.getByRole("button", { name: locale === "ko" ? "다음" : "Next", exact: true });
    const previous = pager.getByRole("button", { name: locale === "ko" ? "이전" : "Previous", exact: true });
    await expect(pager).toContainText("603");
    await expect(region).not.toContainText("limit 500");
    await next.click();
    await expect(pager).toContainText("51-100");
    expect(reads).toBe(2);
    await previous.click();
    await expect(pager).toContainText("1-50");
    expect(reads).toBe(2);
    await next.click();
    await expect(pager).toContainText("51-100");
    expect(reads).toBe(2);
    for (let offset = 100; offset <= 600; offset += 50) {
      await next.click();
      await expect(pager).toContainText(`${offset + 1}-${Math.min(offset + 50, 603)}`);
    }
    await expect(next).toBeDisabled();
    await expect(region).toContainText("history-resource-602");
    const search = region.getByRole("searchbox");
    await search.fill("history-resource-602");
    await expect(pager).toContainText("1-1");
    await expect(region.locator(".detection-record-list button")).toHaveCount(1);
    const beforeRefresh = reads;
    await pager.getByRole("button", { name: locale === "ko" ? "이력 새로 고침" : "Refresh history" }).click();
    await expect.poll(() => reads).toBe(beforeRefresh + 1);
    await expect(pager).toContainText("1-1");
    unavailable = true;
    await pager.getByRole("button", { name: locale === "ko" ? "이력 새로 고침" : "Refresh history" }).click();
    await expect(region.getByRole("alert")).toBeVisible();
    await expect(region.locator(".detection-record-list")).toHaveCount(0);
    unavailable = false;
    await pager.getByRole("button", { name: locale === "ko" ? "이력 새로 고침" : "Refresh history" }).click();
    await expect(pager).toContainText("1-1");
    for (const viewport of [{ width: 993, height: 641 }, { width: 390, height: 844 }]) {
      await page.setViewportSize(viewport);
      await expectNoHorizontalOverflow(page, ["html", "main", ".detection-history-pager"]);
    }
  });
}

for (const locale of ["en", "ko"] as const) {
  test(`keeps inspection controls readable and accessible (${locale})`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const absentType = "compute.vm-scale-set";
    await page.goto(`/detection-coverage?data=sample&locale=${locale}&type=${absentType}#detection-resources`);
    const panel = page.locator("#detection-resources");
    const type = panel.locator("select").first();
    await expect(type).toHaveValue(absentType);
    await expect(type.locator("option:checked")).toContainText("VMSS");
    const clear = panel.getByRole("button", { name: locale === "ko" ? "필터 지우기" : "Clear filters" });
    await expect(clear).toHaveClass(/btn/);
    await clear.click();
    await expect(type).toHaveValue("all");
    const error = panel.locator(".detection-record-list .status-pill-danger").first();
    await expect(error).toHaveCSS("color", "rgb(141, 73, 73)");
    const detail = panel.locator("#detection-resource-detail");
    await expect(detail.getByRole("heading", {
      name: locale === "ko" ? "평가를 완료하지 못했습니다" : "Evaluation could not complete", exact: true,
    })).toBeVisible();
    await expect(detail.locator("h4")).toHaveCSS("font-size", "18px");
    await expect(detail.locator(".detection-resource-identity")).toHaveText("example-mysql-server");
    const copy = detail.getByRole("button", { name: locale === "ko" ? "리소스 ID 복사" : "Copy resource ID" });
    for (const viewport of [
      { width: 1440, height: 900 }, { width: 993, height: 641 },
      { width: 390, height: 844 }, { width: 320, height: 844 },
    ]) {
      await page.setViewportSize(viewport);
      const navigation = page.getByRole("button", { name: locale === "ko" ? "운영" : "Operations", exact: true }).first();
      if (viewport.width === 993) {
        await navigation.click();
        await expect(page.locator("#navigation-explorer")).toBeVisible();
      }
      for (const control of [copy, clear, ...await panel.locator(".detection-resource-toolbar .form-input").all()]) {
        const bounds = await control.boundingBox();
        expect(bounds!.height).toBeGreaterThanOrEqual(viewport.width <= 640 ? 44 : 34);
      }
      await expectNoHorizontalOverflow(page, ["html", "main", ".detection-resource-toolbar", "#detection-resource-detail"]);
      await clear.focus();
      await expect(clear).toBeFocused();
      expect(await clear.evaluate(e => parseFloat(getComputedStyle(e).outlineWidth))).toBeGreaterThanOrEqual(2);
      await page.locator("main").evaluate(e => { e.scrollTop = 0; });
      await page.screenshot({ path: testInfo.outputPath(`resource-controls-${locale}-${viewport.width}.png`) });
      if (viewport.width === 993) await navigation.click();
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.getByRole("tab", { name: locale === "ko" ? "발견 사항" : "Findings", exact: false }).click();
    const findingPanel = page.locator("#detection-readiness-panel-findings");
    await expect(findingPanel.locator(".detection-finding-toolbar button")).toHaveClass(/btn/);
    const status = findingPanel.locator(".detection-lifecycle-status").first();
    const facts = findingPanel.locator(".detection-lifecycle-facts").first();
    expect(await facts.evaluate(e => e.getBoundingClientRect().top)
      - await status.evaluate(e => e.getBoundingClientRect().bottom)).toBeGreaterThanOrEqual(12);
    await page.emulateMedia({ forcedColors: "active", reducedMotion: "reduce" });
    await expect(findingPanel.locator(".detection-finding-toolbar button")).toBeVisible();
    await expectNoHorizontalOverflow(page, ["html", "main", ".detection-finding-toolbar"]);
    await page.emulateMedia({ forcedColors: "none", reducedMotion: "no-preference" });
    await findingPanel.evaluate(element => {
      const text = [...element.querySelectorAll<HTMLElement>("h3,h4,h5,p,span,dt,dd,label,input,select,button,a,summary,strong,code")];
      const sizes = text.map(e => parseFloat(getComputedStyle(e).fontSize));
      text.forEach((e, index) => {
        e.style.fontSize = `${sizes[index]! * 2}px`;
        e.style.lineHeight = "1.5";
        e.style.letterSpacing = ".12em";
        e.style.wordSpacing = ".16em";
        if (e.tagName === "P") e.style.marginBlockEnd = "2em";
      });
    });
    await expectNoHorizontalOverflow(page, ["html", "main", ".detection-finding-toolbar", "#detection-lifecycle-detail"]);
    await page.screenshot({ path: testInfo.outputPath(`enlarged-findings-${locale}.png`) });
  });
}

test("renders the coverage funnel, comparison, and drill-down at desktop width", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installFixture(page);
  await page.goto("/detection-coverage");

  await expect(page.getByRole("tab", { name: "Coverage" })).toHaveAttribute("aria-selected", "true");
  const coverage = page.getByRole("region", { name: "Coverage by resource type" });
  await expect(coverage).toContainText("API gateway");
  await expect(coverage).toContainText("Kubernetes cluster");
  await expect(coverage).toContainText("MySQL server");
  await expect(coverage.locator(".coverage-type-table tbody tr")).toHaveCount(3);
  await expect(coverage.getByRole("link", { name: /Candidate resources/ })).toContainText("3");
  await expect(coverage.getByRole("link", { name: /Evaluated resources/ })).toContainText("2");
  await expect(coverage.getByRole("link", { name: /Findings/ })).toContainText("1");
  await expect(page.getByRole("region", { name: "Attempt comparison" }))
    .toContainText("22");
  await expect(page.getByRole("region", { name: "Attempt comparison" }))
    .toContainText("5 minutes older");
  const provenance = page.locator(".detection-technical-details").first();
  await expect(provenance).not.toHaveAttribute("open", "");
  await provenance.locator("summary").click();
  await expect(provenance)
    .toContainText("postgresql:state_kv:analyzer-tick-receipt");
  await expect(page.locator(".details-list").first()).toHaveCSS("display", "flex");

  await page.evaluate(() => {
    (window as Window & { __coverageNavigationMarker?: string })
      .__coverageNavigationMarker = "preserved";
  });
  await page.getByRole("link", { name: /Selected resources/ }).click();
  await expect(page.getByRole("tab", { name: "Resources" }))
    .toHaveAttribute("aria-selected", "true");
  expect(await page.evaluate(() =>
    (window as Window & { __coverageNavigationMarker?: string })
      .__coverageNavigationMarker,
  )).toBe("preserved");
  await page.getByRole("tab", { name: "Coverage" }).click();

  await coverage.getByRole("button", {
    name: /Open filtered resources for MySQL server/,
  }).click();
  await expect(page.getByRole("tab", { name: "Resources" })).toHaveAttribute("aria-selected", "true");
  await expect(page).toHaveURL(/type=mysql-server/);
  await expect(page).toHaveURL(/resource=resource%2Fmysql/);
  const resourceDetail = page.locator("#detection-resource-detail");
  await expect(resourceDetail).toContainText("Analyzer timed out");
  await expect(resourceDetail).toContainText("resource/mysql");
  await expect(
    page.locator("#detection-readiness-panel-resources")
      .getByRole("status")
      .filter({ hasText: "Selected resource changed to resource/mysql." }),
  ).toHaveCount(1);
  const resourceSearch = page.getByLabel("Search resources", { exact: true });
  await resourceSearch.click();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  await expect(resourceSearch).toBeFocused();
  await expect(resourceSearch).toHaveCSS("outline-width", "2px");

  await expectNoHorizontalOverflow(page, [
    "html",
    "main",
    "#detection-readiness-panel-resources",
  ]);
});

test("restores resource URL state and updates search, filters, and sort", async ({ page }) => {
  await page.setViewportSize({ width: 993, height: 641 });
  await installFixture(page);
  await page.goto(
    "/detection-coverage?q=mysql&type=mysql-server&state=evaluation_error&sort=attention&resource=resource%2Fmysql#detection-resources",
  );

  const panel = page.locator("#detection-readiness-panel-resources");
  await expect(page.getByRole("tab", { name: "Resources" })).toHaveAttribute("aria-selected", "true");
  await expect(panel.getByLabel("Search resources", { exact: true })).toHaveValue("mysql");
  await expect(panel.getByLabel("Resource type", { exact: true })).toHaveValue("mysql-server");
  await expect(panel.getByLabel("Evaluation state", { exact: true })).toHaveValue("evaluation_error");
  await expect(panel.getByLabel("Sort resources", { exact: true })).toHaveValue("attention");
  await expect(panel.locator(".detection-record-list button")).toHaveCount(1);
  await expect(panel.locator("#detection-resource-detail")).toContainText("resource/mysql");

  await page.getByRole("tab", { name: "Coverage" }).click();
  await page.getByRole("link", { name: /Selected resources/ }).click();
  await expect(page).toHaveURL(/q=mysql/);
  await expect(page).toHaveURL(/type=mysql-server/);
  await expect(page).toHaveURL(/state=evaluation_error/);
  await expect(page).toHaveURL(/resource=resource%2Fmysql/);

  await panel.getByLabel("Search resources", { exact: true }).fill("does-not-exist");
  await expect(panel.getByText("No matching resources")).toBeVisible();
  await expect(page).toHaveURL(/q=does-not-exist/);
  await panel.getByRole("button", { name: "Clear filters" }).click();
  await expect(panel.getByLabel("Search resources", { exact: true })).toHaveValue("");
  await expect(panel.locator(".detection-record-list button")).toHaveCount(3);
  await page.goBack();
  await expect(panel.getByLabel("Search resources", { exact: true }))
    .toHaveValue("does-not-exist");
  await page.goForward();
  await expect(panel.getByLabel("Search resources", { exact: true })).toHaveValue("");
  await page.reload();
  await expect(panel.locator("#detection-resource-detail")).toContainText("resource/mysql");
  await expectNoHorizontalOverflow(page, ["html", "main", ".detection-record-workspace"]);
});

test("filters retained findings and uses generic semantics for non-Pod resources", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await installFixture(page);
  await page.goto("/detection-coverage");

  const region = await openFindings(page);
  const targets = region.locator(".detection-record-list button");
  const detail = region.locator("#detection-lifecycle-detail");
  await expect(targets).toHaveCount(3);
  await expect(region).toContainText("5 retained receipts (limit 500)");
  await expect(region).toContainText("Oldest retained receipt");
  await expect(detail).toContainText("Latest recorded state");
  await expect(detail).toContainText("Duplicate suppressed");

  await targets.filter({ hasText: "cluster/example/pod/conflicting" }).click();
  await expect(detail).toContainText("Evidence conflicting");
  await targets.filter({ hasText: "resource/api/incomplete" }).click();
  await expect(detail).toContainText("Evidence incomplete");
  await expect(detail).not.toContainText("Recovery state");
  await targets.first().click();
  await expect(region).toContainText("no cause claim or execution authority");

  const history = region.getByText("Earlier retained assessments (2)");
  await history.click();
  await expect(detail).toContainText("container_restart");
  await expect(detail).toContainText("Evidence missed");
  await expect(detail).toContainText("Recovery not verified");

  await region.getByLabel("Search findings").fill("conflicting");
  await expect(targets).toHaveCount(1);
  await region.getByLabel("Evidence state").selectOption("incomplete");
  await expect(region.getByText("No matching retained findings")).toBeVisible();
  await region.getByRole("button", { name: "Clear filters" }).click();
  await region.getByLabel("From date").fill("2026-08-31");
  await region.getByLabel("To date").fill("2026-08-31");
  await expect(targets).toHaveCount(3);
  await region.getByLabel("From date").fill("2026-09-01");
  await expect(region.getByText("No matching retained findings")).toBeVisible();
  await expectNoHorizontalOverflow(page, ["html", "main", ".detection-lifecycle"]);
});

test("keeps core coverage visible and tabs in normal flow on mobile", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await installFixture(page);
  await page.goto("/detection-coverage");

  const coverage = page.getByRole("region", { name: "Coverage by resource type" });
  const firstFunnelItem = page.getByRole("link", { name: /Candidate resources/ });
  const firstBox = await firstFunnelItem.boundingBox();
  expect(firstBox).not.toBeNull();
  expect(firstBox!.y).toBeLessThan(844);
  await expect(coverage.locator(".coverage-type-cards")).toBeVisible();
  await expect(coverage.locator(".coverage-type-table")).toBeHidden();
  const exact = coverage.locator(".coverage-exact-table");
  await expect(exact).toBeVisible();
  await expect(exact).not.toHaveAttribute("open", "");

  const main = page.locator("main");
  await main.evaluate((element) => { element.scrollTop = 520; });
  const [mainBox, tabBox] = await Promise.all([
    main.boundingBox(),
    page.locator(".detection-readiness-tabs").boundingBox(),
  ]);
  expect(mainBox).not.toBeNull();
  expect(tabBox).not.toBeNull();
  expect(tabBox!.y + tabBox!.height).toBeLessThan(mainBox!.y);
  await expect(page.locator(".detection-readiness-tabs")).toHaveCSS("position", "static");
  await expect(page.getByRole("tab", { name: "Coverage" })).toHaveCSS("min-height", "44px");
  await expectNoHorizontalOverflow(page, [
    "html",
    "main",
    ".detection-readiness-route",
    ".detection-readiness-tabs",
    "#detection-readiness-panel-coverage",
    ".details-list",
  ]);
});

test("keeps collapsed scopes, restored selection, and zero overflow at 320px", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 844 });
  await page.goto("/detection-coverage?data=sample");

  const coverageTab = page.getByRole("tab", { name: "Coverage" });
  const resourcesTab = page.getByRole("tab", { name: "Resources" });
  await coverageTab.focus();
  await page.keyboard.press("ArrowRight");
  await expect(resourcesTab).toBeFocused();
  await expect(resourcesTab).toHaveAttribute("aria-selected", "true");
  const resources = page.locator("#detection-readiness-panel-resources");
  await expect(resources.locator(".detection-record-list button")).toHaveCount(5);
  await resources.locator(".detection-record-list button")
    .filter({ hasText: "example-kubernetes-cluster" }).click();
  await expect(resources.locator(".detection-resource-extension"))
    .not.toHaveAttribute("open", "");
  const podLifecycle = resources.getByRole("region", {
    name: "Show current-scope Kubernetes Pod evidence",
  });
  await expect(podLifecycle.locator("details")).not.toHaveAttribute("open", "");
  await page.reload();
  await expect(resources.locator("#detection-resource-detail"))
    .toContainText("example-kubernetes-cluster");
  await expectNoHorizontalOverflow(page, [
    "html",
    "main",
    ".detection-readiness-route",
    ".detection-record-workspace",
  ]);
});

test("keeps VM scale set resource evaluations on the first screen above retained inbox alerts", async ({ page }) => {
  const vmssRef = "scope-0000000000000000/resource-group/rg-example-wus3/providers/microsoft.compute/virtualmachinescalesets/aks-runtime-example-vmss";
  await page.setViewportSize({ width: 1440, height: 900 });
  const handle = async (route: Route): Promise<void> => {
    if (route.request().resourceType() === "document") {
      await route.continue();
      return;
    }
    const path = new URL(route.request().url()).pathname.replace(/^\/api(?=\/)/, "");
    if (path === "/system/data-sources") {
      await json(route, { surface: "read-data-sources", sources: [] });
      return;
    }
    if (path === "/findings") {
      await json(route, { source: "runtime-observed", total_count: 0, next_cursor: null, items: [] });
      return;
    }
    if (path === "/notifications/inbox") {
      const items = Array.from({ length: 20 }, (_, index) => ({
        inbox_id: (index + 1).toString(16).padStart(32, "0"),
        category: "operational_alert",
        severity: "info",
        title: "Observer deployment proposal: needs_evidence",
        body: "Observer deployment proposal `sha256:0000000000000000000000000000000000000000000000000000000000000000` is `needs_evidence`.",
        correlation_id: `corr-${index}`,
        recorded_at: "2026-08-31T07:00:00Z",
        execution_authority: false,
      }));
      await json(route, {
        source: "runtime-observed",
        total_count: items.length,
        items,
        execution_authority: false,
      });
      return;
    }
    if (path === "/detection-coverage" || path === "/detection-readiness") {
      await json(route, {
        source: "postgresql:state_kv:detection-readiness",
        observed_at: "2026-08-31T07:00:00Z",
        target_count: 1,
        counts: { ready: 0, partial: 1, blocked: 0, stale: 0, unauthorized: 0, unknown: 0 },
        targets: [{
          resource_ref: vmssRef,
          generated_at: "2026-08-31T07:00:00Z",
          decision: "partial",
          authority_ceiling: "shadow",
          observations: [
            { dimension: "discovered", status: "passed" },
            { dimension: "collector_configured", status: "passed" },
            { dimension: "detector_bound", status: "passed" },
            { dimension: "pipeline_observed", status: "passed" },
            { dimension: "action_governed", status: "passed" },
          ],
          missing_dimensions: ["telemetry_observed"],
          stale_dimensions: [],
        }],
        analyzer_coverage: {
          schema_version: "1.1.0",
          status: "available",
          unavailable_reason: null,
          source: "postgresql:state_kv:analyzer-tick-receipt",
          recorded_at: "2026-08-31T07:00:00Z",
          run_attempt_id: "vmss-test-attempt",
          candidate_count: 1,
          selected_count: 1,
          evaluated_count: 1,
          held_count: 0,
          finding_count: 1,
          unsupported_count: 0,
          error_count: 0,
          unattributed_error_count: 0,
          unattributed_error_codes: [],
          publication_counts: { ...noPublications, published: 1 },
          resource_types: [{
            resource_type: "compute.vm-scale-set",
            candidate_count: 1,
            selected_count: 1,
            evaluated_count: 1,
            held_count: 0,
            held_reason_counts: {},
            finding_count: 1,
            unsupported_count: 0,
            error_count: 0,
            error_codes: [],
            publication_counts: { ...noPublications, published: 1 },
          }],
          resources: [{
            resource_ref: vmssRef,
            resource_type: "compute.vm-scale-set",
            resource_kind: "virtual_machine_scale_set",
            evaluation_state: "finding",
            finding_count: 1,
            unsupported_count: 0,
            error_count: 0,
            error_codes: [],
            publication_counts: { ...noPublications, published: 1 },
          }],
          cause_claim_supported: false,
          execution_authority: false,
        },
        lifecycle: {
          source: "postgresql:state_kv:analyzer-finding-receipt",
          observed_at: "2026-08-31T07:00:00Z",
          retained_from: "2026-08-31T06:45:05Z",
          receipt_count: 1,
          receipt_limit: 500,
          target_count: 1,
          assessment_count: 1,
          evidence_counts: { complete: 0, incomplete: 1, conflicting: 0, missed: 0 },
          targets: [{
            resource_ref: vmssRef,
            current: {
              idempotency_key: "analyzer:vmss:host_cpu:1",
              resource_ref: vmssRef,
              resource_kind: "virtual_machine_scale_set",
              signal: "host_cpu",
              occurred_at: "2026-08-31T06:59:55Z",
              recorded_at: "2026-08-31T07:00:00Z",
              current_state: "metrics_missing",
              detection_latency_seconds: 3.837924,
              evidence_complete: false,
              evidence_state: "incomplete",
              publication: {
                current: "published",
                attempts: ["published"],
                duplicate_observed: false,
              },
              recovery_state: "unknown",
              evidence_refs: ["host-cpu-observation:sha256:0000000000000000"],
              cause_claim_supported: false,
              execution_authority: false,
            },
            history: [],
          }],
        },
      });
      return;
    }
    await json(route, { detail: "unmocked" }, 404);
  };
  await page.route("**/api/**", handle);
  await page.route("**/system/data-sources", handle);
  await page.route(
    (url) => ["/detection-coverage", "/detection-readiness", "/findings", "/notifications/inbox"].includes(url.pathname),
    handle,
  );

  await page.goto(
    `/detection-coverage?data=live&type=compute.vm-scale-set&resource=${encodeURIComponent(vmssRef)}#detection-resources`,
  );

  const resourcesSection = page.locator("#detection-resources");
  await expect(resourcesSection).toBeVisible();
  const box = await resourcesSection.boundingBox();
  expect(box).not.toBeNull();
  expect(box!.y).toBeLessThan(350);

  const listButton = resourcesSection.locator(".detection-record-list button").first();
  await expect(listButton).toContainText("aks-runtime-example-vmss");
  await expect(listButton).toContainText("Virtual machine scale set (VMSS)");
  const buttonBox = await listButton.boundingBox();
  expect(buttonBox).not.toBeNull();
  expect(buttonBox!.height).toBeLessThan(130);

  const detail = resourcesSection.locator("#detection-resource-detail");
  await expect(detail).toContainText("aks-runtime-example-vmss");
  await expect(detail).toContainText("Virtual machine scale set (VMSS)");
  await expect(detail).toContainText("Latest retained finding evidence");
  await expect(detail).toContainText("Metrics missing");
  await expect(detail).toContainText("Host CPU threshold");
  await expect(detail).toContainText("3.84 seconds");
  await expectNoHorizontalOverflow(page, ["html", "main", "#detection-resources"]);
});
