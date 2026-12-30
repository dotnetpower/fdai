// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page, type Route } from "@playwright/test";

const correlationId = "local-parity:incident-selected";
const incidentId = `INC-${correlationId}`;

const incident = {
  correlation_id: correlationId,
  incident_id: incidentId,
  ticket_id: null,
  title: "Environment tag required",
  title_source: "recorded_title",
  source: null,
  response_plan: null,
  severity: "medium",
  status: "in_progress",
  status_source: "incident_lifecycle",
  lifecycle_state: "triaging",
  disposition: "investigating",
  verdict: "hil",
  vertical: "change-safety",
  opened_at: "2026-07-22T00:00:00Z",
  last_updated_at: "2026-07-22T00:01:00Z",
  latest_mode: "shadow",
  history_count: 3,
  involved_agents: ["Var", "Forseti"],
};

const incidentMetrics = {
  source: "deterministic browser fixture",
  snapshot_seq: 1,
  denominator: 1,
  matched_total: 1,
  truncated: false,
  window_from: null,
  window_to: null,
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

function sse(route: Route, frames: readonly string[]): Promise<void> {
  return route.fulfill({
    status: 200,
    contentType: "text/event-stream",
    body: `${frames.join("\n\n")}\n\n`,
  });
}

async function installOperatorApiFixture(
  page: Page,
  options: {
    readonly answer?: string;
    readonly executionTimeline?: boolean;
    readonly modelTrace?: boolean;
    readonly presentationArtifact?: Record<string, unknown>;
    readonly source?: string;
    readonly streamDelayMs?: number;
  } = {},
): Promise<{
  readonly chatBody: () => Record<string, unknown> | null;
  readonly requestedPaths: () => readonly string[];
}> {
  let capturedChatBody: Record<string, unknown> | null = null;
  const requestedPaths: string[] = [];
  const handleApi = async (route: Route): Promise<void> => {
    const request = route.request();
    const url = new URL(request.url());
    const path = url.pathname.replace(/^\/api(?=\/)/, "");
    requestedPaths.push(path);
    if (path === "/system/data-sources") {
      await json(route, {
        surface: "read-data-sources",
        sources: [{
          key: "browser-test-read-model",
          source: "deterministic browser fixture",
          routes: ["/incidents", "/agents", "/audit", "/agents/activity"],
          availability: "available",
          configured: true,
          reachable: true,
          authoritative: true,
          durable: true,
          synthetic: true,
          reason: null,
          last_observed_at: "2026-07-22T00:01:00Z",
        }],
      });
      return;
    }
    if (path === "/incidents") {
      await json(route, { items: [incident], next_cursor: null, metrics: incidentMetrics });
      return;
    }
    if (path === "/audit") {
      await json(route, { items: [], next_cursor: null });
      return;
    }
    if (path === "/agents/activity") {
      await json(route, {
        items: [],
        snapshot_at: "2026-07-22T00:01:00Z",
        source: "durable-operational-projection",
      });
      return;
    }
    if (path === "/agents/stream") {
      await sse(route, [
        `data: ${JSON.stringify({
          type: "agent.state",
          agent: "Var",
          state: "approving",
          ts: "2026-07-22T00:01:00Z",
          correlation_id: correlationId,
          detail: "Reviewing the incident approval evidence.",
          source: "runtime-observed",
        })}`,
      ]);
      return;
    }
    if (path === "/chat/health") {
      await json(route, {
        available: true,
        mode: "azure-ad-routed",
        model: "narrator-fast",
        endpoint: "https://chat.example.com",
        router: {
          chose: "narrator-fast",
          reason: "latency",
          candidates: [
            {
              deployment: "narrator-fast",
              p50_ms: 1149,
              p95_ms: 1390,
              samples: 2,
              history_ms: [1149, 1390],
            },
            {
              deployment: "narrator-safe",
              p50_ms: 5507,
              p95_ms: 6086,
              samples: 2,
              history_ms: [5507, 6086],
            },
          ],
        },
      });
      return;
    }
    if (path === "/chat/stream") {
      capturedChatBody = request.postDataJSON() as Record<string, unknown>;
      const answer = options.answer ?? (
        `${correlationId} (Environment tag required) is investigating and was last updated ` +
        "at 2026-07-22T00:01:00Z, but no grounded root cause with citations is recorded. " +
        "The cause cannot be confirmed.\n\nCurrent recorded agent activity:\n" +
        "- Var: hil.requested at 2026-07-22T00:01:00Z\n" +
        "- Forseti: risk_gate.decided at 2026-07-22T00:00:30Z"
      );
      const frames = options.executionTimeline ? [
        `event: branch\ndata: ${JSON.stringify({
          seq: 1,
          revision: 0,
          branch_id: "request-1:tool",
          branch_kind: "tool",
          parent_branch_id: null,
          status: "completed",
          summary: "tool evidence ready",
          started_at: "2026-07-22T00:01:00Z",
          completed_at: "2026-07-22T00:01:00.008Z",
          duration_ms: 8,
          evidence_refs: ["tool:inventory:1"],
        })}`,
        `event: activity\ndata: ${JSON.stringify({
          seq: 2,
          revision: 0,
          activity_id: "inspect-inventory",
          branch_id: "request-1:tool",
          kind: "inventory.querying",
          status: "completed",
          label: "Inspect server-owned read evidence",
          completed: 1,
          total: 1,
          authority: "server_inventory_graph",
          execution: {
            tool: "FDAI inventory",
            command: JSON.stringify({
              operation: "query_inventory",
              authority: "server_inventory_graph",
              query: { source: "current", kind: "list", predicates: [] },
            }, null, 2),
            input_kind: "query",
            redacted: true,
            output: JSON.stringify({
              status: "matched",
              matched_count: 1,
              resources: [{
                name: "vm-example",
                type: "virtual-machine",
                status: "running",
              }],
            }),
            output_truncated: false,
            exit_code: null,
            started_at: "2026-07-22T00:01:00Z",
            completed_at: "2026-07-22T00:01:00.008Z",
            duration_ms: 8,
          },
        })}`,
        `event: activity\ndata: ${JSON.stringify({
          seq: 3,
          revision: 0,
          activity_id: "semantic-planning",
          kind: "semantic_turn",
          status: "completed",
          label: "Waiting for a verified semantic plan.",
          completed: 1,
          total: 1,
          authority: "read_only",
        })}`,
      ] : [];
      frames.push(
        `event: done\ndata: ${JSON.stringify({
          seq: options.executionTimeline ? 4 : 1,
          revision: 1,
          answer,
          model: "narrator-test",
          source: options.source ?? "evidence:corrected",
          ...(options.modelTrace ? {
            model_trace: {
              schema_version: 1,
              redacted: true,
              omitted_calls: 0,
              calls: [{
                call_id: "call-1",
                kind: "answer-stream",
                model: "narrator-test",
                status: "completed",
                started_at: "2026-07-22T00:01:00Z",
                completed_at: "2026-07-22T00:01:02Z",
                duration_ms: 2000,
                request: {
                  messages: [
                    { role: "system", content: "Safety layer" },
                    { role: "system", content: '{"policy":{"status":"ready"}}' },
                    {
                      role: "user",
                      content: JSON.stringify({
                        untrusted_input: {
                          question: "List resource groups",
                          capabilities: [{ kind: "object_type", name: "Resource" }],
                        },
                      }),
                    },
                  ],
                  sha256: "a".repeat(64),
                },
                response: {
                  role: "assistant",
                  content: JSON.stringify({
                    result: JSON.stringify({ status: "ready", matched: 1 }),
                  }),
                  sha256: "b".repeat(64),
                },
                usage: { prompt_tokens: 100, completion_tokens: 20, total_tokens: 120 },
                redactions: [],
              }],
            },
          } : {}),
          verification: {
            status: "corrected",
            authority: "server_read_model",
            checks_completed: 1,
            checks_total: 1,
            evidence_refs: [`incident:${correlationId}`],
            reason_code: "no_grounded_rca",
            claims: [],
            failed_claim_ids: [],
          },
          ...(options.presentationArtifact
            ? { presentation_artifact: options.presentationArtifact }
            : {}),
        })}`,
      );
      if (options.streamDelayMs && options.streamDelayMs > 0) {
        await new Promise((resolve) => setTimeout(resolve, options.streamDelayMs));
      }
      await sse(route, frames);
      return;
    }
    await json(route, { detail: `unmocked browser-test route: ${url.pathname}` }, 404);
  };
  await page.route("**/api/**", handleApi);
  await page.route("**/system/data-sources*", handleApi);
  await page.route("**/incidents*", handleApi);
  await page.route("**/audit*", handleApi);
  await page.route("**/agents/activity*", handleApi);
  await page.route("**/agents/stream*", handleApi);
  return {
    chatBody: () => capturedChatBody,
    requestedPaths: () => [...requestedPaths],
  };
}

const presentationRef = `incident:${correlationId}`;
const timeSeriesDescription = (
  "동일한 단위로 검증된 요청 수를 시간 순서대로 표시하며 누락된 값은 추론하지 않습니다."
);
const timeSeriesPresentation = {
  schema_version: 2,
  layout: "stack",
  evidence_refs: [presentationRef],
  blocks: [
    {
      slot_id: "trend",
      kind: "time_series",
      title: "검증된 요청 추세와 매우 긴 한국어 운영 설명",
      emphasis: "primary",
      collapsed: false,
      evidence_refs: [presentationRef],
      data: {
        description: timeSeriesDescription,
        metric: "requests",
        unit: "count",
        points: [
          { timestamp: "2026-08-19T00:00:00Z", value: 1 },
          { timestamp: "2026-08-19T00:01:00Z", value: 3 },
          { timestamp: "2026-08-19T00:02:00Z", value: 2 },
        ],
        exact_table: {
          columns: [
            { key: "c0", label: "timestamp" },
            { key: "c1", label: "value" },
            { key: "c2", label: "opaque id" },
          ],
          rows: [
            {
              c0: "2026-08-19T00:00:00Z",
              c1: "1",
              c2: "result_01J5R1GQ7RM8M7PPQ4TYG9WXYZ",
            },
            {
              c0: "2026-08-19T00:01:00Z",
              c1: "3",
              c2: "result_01J5R1GQ7RM8M7PPQ4TYG9WXYA",
            },
            {
              c0: "2026-08-19T00:02:00Z",
              c1: "2",
              c2: "result_01J5R1GQ7RM8M7PPQ4TYG9WXYB",
            },
          ],
          status_key: null,
        },
      },
    },
    {
      slot_id: "limitations",
      kind: "callout",
      title: "제한 사항",
      emphasis: "supporting",
      collapsed: false,
      evidence_refs: [presentationRef],
      data: {
        tone: "warning",
        lines: [
          "한 출처는 사용할 수 없어 부분 근거만 표시합니다.",
          "보조 출처에서 검증된 레코드는 0개입니다.",
        ],
      },
    },
  ],
};

test("keeps English workspace starter cards inside their bounds", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript(() => {
    localStorage.setItem("fdai.deck.layout.v1.screen", "workspace");
  });
  await installOperatorApiFixture(page);

  for (const viewport of [
    { width: 1440, height: 900 },
    { width: 993, height: 641 },
    { width: 390, height: 844 },
  ]) {
    await page.setViewportSize(viewport);
    await page.goto(`/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`);
    await page.locator(".deck-invoke").click();
    const workspace = page.getByRole("dialog", { name: "Command deck" });
    await expect(workspace).toBeVisible();
    const introCards = workspace.locator(".deck-intro-card");
    await expect(introCards).toHaveCount(5);
    const introCardOverflow = await introCards.evaluateAll((cards) =>
      cards.map((card) => ({
        horizontal: card.scrollWidth - card.clientWidth,
        vertical: card.scrollHeight - card.clientHeight,
      }))
    );

    expect(introCardOverflow).toHaveLength(5);
    expect(introCardOverflow).toEqual(
      introCardOverflow.map(() => ({ horizontal: 0, vertical: 0 })),
    );
  }
});

test("anchors the latest-message action in the composer context row", async ({ page }, testInfo) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript(() => {
    localStorage.setItem("fdai.deck.layout.v1.screen", "workspace");
  });
  await installOperatorApiFixture(page, {
    answer: "The verified request count changed from one to three and then two.",
    presentationArtifact: timeSeriesPresentation,
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(`/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`);
  await page.locator(".deck-invoke").click();

  const workspace = page.getByRole("dialog", { name: "Command deck" });
  await workspace.getByPlaceholder(/Ask anything/i).fill("Show request trend");
  await workspace.getByRole("button", { name: "Send" }).click();
  await expect(workspace.locator('.deck-presentation-block[data-kind="time_series"]')).toBeVisible();
  const jump = workspace.getByRole("button", { name: "Jump to latest message" });
  for (const viewport of [
    { width: 1440, height: 900 },
    { width: 993, height: 641 },
    { width: 390, height: 844 },
  ]) {
    await page.setViewportSize(viewport);
    await workspace.locator(".deck-transcript").evaluate((element) => {
      element.scrollTop = 0;
      element.dispatchEvent(new Event("scroll"));
    });

    await expect(jump).toBeVisible();
    const geometry = await workspace.evaluate((element) => {
      const jumpBox = element.querySelector(".deck-jump")!.getBoundingClientRect();
      const transcriptBox = element.querySelector(".deck-transcript")!.getBoundingClientRect();
      const contextBox = element.querySelector(".cs-deck-composer-context")!.getBoundingClientRect();
      const inputBox = element.querySelector(".deck-composer-inner")!.getBoundingClientRect();
      return {
        coversTranscript: jumpBox.top < transcriptBox.bottom,
        rowEndDelta: Math.abs(contextBox.right - jumpBox.right),
        inputGap: inputBox.top - jumpBox.bottom,
        documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      };
    });
    // The action sits at the end of the composer context row, above the input, never over an answer.
    expect(geometry.coversTranscript).toBe(false);
    expect(geometry.rowEndDelta).toBeLessThanOrEqual(1);
    expect(geometry.inputGap).toBeGreaterThanOrEqual(0);
    expect(geometry.documentOverflow).toBe(0);
  }

  await page.setViewportSize({ width: 993, height: 641 });
  await workspace.locator(".deck-transcript").evaluate((element) => {
    element.scrollTop = 0;
    element.dispatchEvent(new Event("scroll"));
  });
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await page.mouse.move(10, 10);
  await page.waitForTimeout(250);
  await page.screenshot({ path: testInfo.outputPath("latest-message-action.png") });

  await jump.click();
  await expect(jump).toBeHidden();
});

test("renders accessible v2 presentation at desktop constrained and mobile viewports", async ({
  page,
}, testInfo) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.addInitScript(() => {
    localStorage.setItem("fdai.deck.layout.v1.screen", "workspace");
  });
  await installOperatorApiFixture(page, {
    answer: "세 시점의 검증된 요청 수는 1, 3, 2입니다.",
    presentationArtifact: timeSeriesPresentation,
  });

  for (const viewport of [
    { width: 1440, height: 900 },
    { width: 993, height: 641 },
    { width: 390, height: 844 },
  ]) {
    await page.setViewportSize(viewport);
    await page.goto(`/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`);
    await page.locator(".deck-invoke").click();
    const workspace = page.getByRole("dialog", { name: "Command deck" });
    await expect(workspace).toBeVisible();
    // A resumed conversation also offers New conversation in its banner; the header control comes first.
    const newConversation = workspace.getByRole("button", { name: "New conversation" }).first();
    if (await newConversation.count()) await newConversation.click();
    await workspace.getByPlaceholder(/Ask anything/i).fill("Show request trend");
    const send = workspace.getByRole("button", { name: "Send" });
    const composerGeometry = await workspace.locator(".deck-composer-inner").evaluate((element) => {
      const sendElement = element.querySelector(".deck-btn-primary");
      const sendBox = sendElement?.getBoundingClientRect();
      const composerBox = element.getBoundingClientRect();
      const workspaceBox = element.closest(".deck-overlay")?.getBoundingClientRect();
      return {
        composerOverflow: element.scrollWidth - element.clientWidth,
        composerLeft: composerBox.left,
        composerRight: composerBox.right,
        workspaceLeft: workspaceBox?.left ?? null,
        workspaceRight: workspaceBox?.right ?? null,
        viewportWidth: innerWidth,
        sendInsideViewport: Boolean(sendBox && sendBox.left >= 0 && sendBox.right <= innerWidth),
      };
    });
    expect(composerGeometry.composerOverflow).toBe(0);
    expect(composerGeometry.workspaceLeft).toBeGreaterThanOrEqual(0);
    expect(composerGeometry.workspaceRight).toBeLessThanOrEqual(viewport.width);
    expect(composerGeometry.composerLeft).toBeGreaterThanOrEqual(0);
    expect(composerGeometry.composerRight).toBeLessThanOrEqual(viewport.width);
    expect(composerGeometry.sendInsideViewport).toBe(true);
    await send.click();

    const chart = workspace.locator('.deck-presentation-block[data-kind="time_series"]');
    await expect(chart).toBeVisible();
    await expect(workspace.getByRole("button", { name: "Send" })).toBeVisible();
    await expect(chart.getByText(timeSeriesDescription)).toBeVisible();
    await expect(workspace.getByText("한 출처는 사용할 수 없어 부분 근거만 표시합니다."))
      .toBeVisible();
    await expect(workspace.getByText("보조 출처에서 검증된 레코드는 0개입니다."))
      .toBeVisible();
    await expect(chart.locator(".fd-series-slice")).toHaveCount(3);
    await chart.locator(".fd-series-slice").first().focus();
    await expect(chart.locator(".fd-series-slice").first()).toBeFocused();

    const details = chart.locator(".deck-presentation-exact-values");
    await expect(details).not.toHaveAttribute("open", "");
    await details.locator(":scope > summary").click();
    await expect(details.getByText("result_01J5R1GQ7RM8M7PPQ4TYG9WXYZ")).toBeVisible();
    await expect(details.locator('time[datetime="2026-08-19T00:00:00Z"]')).toBeVisible();

    const geometry = await workspace.evaluate((element) => ({
      documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      workspaceOverflow: element.scrollWidth - element.clientWidth,
      chartOverflow: element.querySelector(".deck-presentation")
        ? (element.querySelector(".deck-presentation") as HTMLElement).scrollWidth -
          (element.querySelector(".deck-presentation") as HTMLElement).clientWidth
        : -1,
      transitionMs: Number.parseFloat(getComputedStyle(
        element.querySelector(".fd-series-slice > i")!,
      ).transitionDuration) * 1_000,
    }));
    expect(geometry.documentOverflow).toBe(0);
    expect(geometry.workspaceOverflow).toBe(0);
    expect(geometry.chartOverflow).toBe(0);
    expect(geometry.transitionMs).toBeLessThanOrEqual(1);
    // The structured reply, its exact values, and its notes keep the readable 12px floor; chart
    // axis ticks are graphics, not reading text.
    const smallText = await workspace.locator(".deck-turn-deck").last().evaluate((root) => [
      ...root.querySelectorAll("*"),
    ].filter((element) => {
      const box = element.getBoundingClientRect();
      return box.width > 0 && box.height > 0 && !element.closest("[aria-hidden='true'], .sr-only, svg")
        && [...element.childNodes].some((node) => node.nodeType === 3 && node.textContent?.trim())
        && parseFloat(getComputedStyle(element).fontSize) < 12;
    }).map((element) => `${element.className || element.tagName}: ${element.textContent?.trim().slice(0, 30)}`));
    expect(smallText).toEqual([]);
    // Column headers are quiet labels in the conversation layer's language, never uppercase.
    expect(await details.locator("th").evaluateAll((cells) =>
      cells.map((cell) => getComputedStyle(cell).textTransform))).toEqual(["none", "none", "none"]);
    if (viewport.width < 1_200) await details.locator(":scope > summary").click();
    await page.screenshot({
      path: testInfo.outputPath(`v2-presentation-${viewport.width}x${viewport.height}.png`),
      fullPage: true,
    });
  }
});

test("defaults to the right dock and restores the last display mode", async ({ page }, testInfo) => {
  test.skip(testInfo.project.name === "mobile-chromium", "Mobile uses one full-width Deck mode.");
  await installOperatorApiFixture(page);
  await page.goto(
    `/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`,
  );

  await page.locator(".deck-invoke").click();
  let deck = page.getByRole("complementary", { name: "Command deck" });
  await expect(deck).toHaveClass(/deck-overlay-mode-dock/);
  await deck.getByRole("button", { name: "Full workspace" }).click();
  const tooltipWorkspace = page.getByRole("dialog", { name: "Command deck" });
  await tooltipWorkspace.locator(".deck-backend-header").focus();
  const backendTooltip = page.locator('.app-tooltip[data-variant="backend"]');
  await expect(backendTooltip).toBeVisible();
  await expect(backendTooltip.locator(".deck-backend-tooltip-context")).toContainText(
    "chat mode",
  );
  await expect(backendTooltip.locator(".deck-backend-tooltip-context strong")).toHaveText(
    "azure-ad-routed",
  );
  await expect(backendTooltip.locator(".deck-backend-tooltip-endpoint")).toHaveText(
    "https://chat.example.com",
  );
  await expect(backendTooltip.locator(".deck-backend-tooltip-choice strong")).toHaveText(
    "narrator-fast",
  );
  await expect(backendTooltip.locator(".deck-backend-tooltip-candidate")).toHaveCount(2);
  await expect(backendTooltip).not.toContainText("{endpoint}");
  await expect(backendTooltip).not.toContainText("{candidates}");
  await tooltipWorkspace.getByRole("button", { name: "Dock right" }).click();
  deck = page.getByRole("complementary", { name: "Command deck" });
  await expect(deck.getByRole("button", { name: "Dock right" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );

  await deck.getByRole("button", { name: "Floating panel" }).click();
  await expect(deck).toHaveClass(/deck-overlay-mode-floating/);
  await expect.poll(() => page.evaluate(() => localStorage.getItem("fdai.deck.layout.v1.screen")))
    .toBe("floating");
  await deck.getByRole("button", { name: "Close screen conversation" }).click();
  await page.reload();
  await page.locator(".deck-invoke").click();
  deck = page.getByRole("complementary", { name: "Command deck" });
  await expect(deck).toHaveClass(/deck-overlay-mode-floating/);

  await deck.getByRole("button", { name: "Full workspace" }).click();
  let workspace = page.getByRole("dialog", { name: "Command deck" });
  await expect(workspace).toHaveClass(/deck-overlay-mode-workspace/);
  await expect.poll(() => page.evaluate(() => localStorage.getItem("fdai.deck.layout.v1.screen")))
    .toBe("workspace");
  await workspace.getByRole("button", { name: "Close screen conversation" }).click();
  await page.reload();
  await page.locator(".deck-invoke").click();
  workspace = page.getByRole("dialog", { name: "Command deck" });
  await expect(workspace).toHaveClass(/deck-overlay-mode-workspace/);
});

test("keeps a mock-aligned execution timeline in full workspace", async ({ page }, testInfo) => {
  test.skip(testInfo.project.name === "mobile-chromium", "Mobile hides workspace layout controls.");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.addInitScript(() => {
    localStorage.setItem("fdai:console:show-model-trace", "true");
  });
  await installOperatorApiFixture(page, { executionTimeline: true, modelTrace: true });
  await page.goto(
    `/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`,
  );

  await page.locator(".deck-invoke").click();
  const dock = page.getByRole("complementary", { name: "Command deck" });
  await dock.getByRole("button", { name: "Full workspace" }).click();
  const workspace = page.getByRole("dialog", { name: "Command deck" });
  const prompt = workspace.getByPlaceholder(/Ask anything/i);
  await prompt.fill("List resource groups");
  await workspace.getByRole("button", { name: "Send" }).click();

  await expect(workspace.getByText(/no grounded root cause with citations is recorded/i))
    .toBeVisible();
  const investigation = workspace.locator(".deck-investigation.is-settled");
  await expect(investigation).toBeVisible();
  await expect(investigation.locator(".deck-investigation-head strong")).toHaveText(
    "Observed work completed",
  );
  await expect(investigation.locator(".deck-investigation-badge")).toHaveText("Completed");
  await expect(investigation.locator(".deck-branch-item")).toHaveCount(0);
  await expect(investigation).toHaveClass(/is-answer-settled/);
  await expect(investigation).not.toHaveAttribute("open", "");
  await expect(investigation.locator(".deck-investigation-item")).toHaveCount(2);
  const settledGeometry = await investigation.evaluate((root) => ({
    height: root.getBoundingClientRect().height,
    documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
  }));
  expect(settledGeometry.height).toBeLessThanOrEqual(44);
  expect(settledGeometry.documentOverflow).toBe(0);
  await investigation.locator(":scope > summary").click();
  await expect(investigation).toHaveAttribute("open", "");
  await expect(investigation.getByText("Inspect server-owned read evidence")).toBeVisible();
  const queryDisclosure = investigation.locator(".deck-investigation-item-disclosure", {
    hasText: "Inspect server-owned read evidence",
  });
  await expect(queryDisclosure).not.toHaveAttribute("open", "");
  await queryDisclosure.locator(":scope > summary").click();
  await expect(queryDisclosure).toHaveAttribute("open", "");
  await expect(queryDisclosure.locator(".deck-investigation-command")).toBeVisible();
  await expect(queryDisclosure.locator(".deck-investigation-command")).toContainText(
    '"operation": "query_inventory"',
  );
  await expect(queryDisclosure.locator(".deck-investigation-output")).toBeVisible();
  await expect(queryDisclosure.locator(".deck-investigation-output")).toContainText(
    '"matched_count": 1',
  );
  const eventDisclosure = investigation.locator(".deck-investigation-item-disclosure", {
    hasText: "Waiting for a verified semantic plan.",
  });
  await eventDisclosure.locator(":scope > summary").click();
  await expect(eventDisclosure).toHaveAttribute("open", "");
  await expect(eventDisclosure.locator(".deck-investigation-no-execution")).toHaveText(
    "No external command or provider request was executed in this step.",
  );
  const activityGeometry = await investigation.evaluate((root) => {
    const list = root.querySelector<HTMLElement>(".deck-investigation-list")!;
    const rail = getComputedStyle(list, "::before");
    const listBounds = list.getBoundingClientRect();
    const railX = listBounds.left + Number.parseFloat(rail.left);
    const summaries = Array.from(
      root.querySelectorAll<HTMLElement>(".deck-investigation-item-disclosure > summary"),
    );
    const markerX = Array.from(
      root.querySelectorAll<HTMLElement>(
        ".deck-investigation-summary > .deck-investigation-state",
      ),
    ).map((marker) => {
      const bounds = marker.getBoundingClientRect();
      return bounds.left + bounds.width / 2;
    });
    return {
      railX,
      markerX,
      summaryHeights: summaries.map((summary) => summary.getBoundingClientRect().height),
    };
  });
  expect(activityGeometry.markerX.every((x) => Math.abs(x - activityGeometry.railX) <= 0.5))
    .toBe(true);
  expect(activityGeometry.summaryHeights.every((height) => height >= 44)).toBe(true);
  await expect(investigation.locator(".deck-investigation-session-summary")).toHaveCount(1);

  const runRecord = workspace.locator(".deck-trajectory");
  await expect(runRecord).not.toHaveAttribute("open", "");
  await expect(runRecord.locator(".deck-trajectory-question")).toHaveCount(0);
  await expect(runRecord.locator(".deck-trajectory-results")).toHaveCount(0);
  const actionRow = workspace.locator(".deck-gr-actions:has(.deck-gr-pill)");
  const sourceButton = actionRow.locator(".deck-gr-pill");
  await expect(actionRow.locator(".deck-trajectory-status-trigger")).toHaveCount(0);
  const initialFooter = await actionRow.evaluate((root) => {
    const button = root.querySelector<HTMLElement>(".deck-gr-pill")!.getBoundingClientRect();
    const review = root.querySelector<HTMLElement>(".deck-gr-review")!.getBoundingClientRect();
    const row = root.getBoundingClientRect();
    return {
      row: { width: row.width, height: row.height },
      button: {
        x: button.x - row.x,
        y: button.y - row.y,
        width: button.width,
        height: button.height,
      },
      review: {
        x: review.x - row.x,
        y: review.y - row.y,
        width: review.width,
        height: review.height,
      },
    };
  });
  await sourceButton.hover();
  const sourceTooltip = page.locator('.app-tooltip[data-state="delayed-open"]');
  await expect(sourceTooltip).toHaveCount(1);
  await expect(sourceTooltip).toContainText("Checked against 1 evidence reference(s)");
  await expect(sourceTooltip).not.toContainText("1 read queries / 0 commands");
  await page.waitForTimeout(250);
  await expect(sourceTooltip).toHaveCount(1);
  const hoveredFooter = await actionRow.evaluate((root) => {
    const button = root.querySelector<HTMLElement>(".deck-gr-pill")!.getBoundingClientRect();
    const review = root.querySelector<HTMLElement>(".deck-gr-review")!.getBoundingClientRect();
    const row = root.getBoundingClientRect();
    return {
      row: { width: row.width, height: row.height },
      button: {
        x: button.x - row.x,
        y: button.y - row.y,
        width: button.width,
        height: button.height,
      },
      review: {
        x: review.x - row.x,
        y: review.y - row.y,
        width: review.width,
        height: review.height,
      },
    };
  });
  expect(hoveredFooter).toEqual(initialFooter);
  expect(hoveredFooter.button.x).toBeGreaterThanOrEqual(0);
  expect(hoveredFooter.button.x + hoveredFooter.button.width).toBeLessThanOrEqual(
    hoveredFooter.row.width,
  );
  await workspace.getByRole("button", { name: /^Conversation history/ }).click();
  const conversationRow = workspace.locator(".deck-conversation-select", {
    hasText: "List resource groups",
  });
  await expect(conversationRow).toBeVisible();
  await conversationRow.locator("small").hover();
  const conversationTooltip = page.locator('.app-tooltip[data-state="delayed-open"]', {
    hasText: "List resource groups",
  });
  await expect(conversationTooltip).toHaveCount(1);
  await expect(conversationTooltip).toHaveText("List resource groups");
  await workspace.getByRole("button", { name: /^Conversation history/ }).click();
  await runRecord.locator(":scope > summary").click();
  await expect(runRecord).toHaveAttribute("open", "");
  await expect(runRecord.locator(".cs-run-phase-strip")).toHaveCount(1);
  await expect(runRecord.locator(".deck-trajectory-phase-details > li")).toHaveCount(6);
  const unobservedPhases = runRecord.locator(
    '.deck-trajectory-phase-details > li[data-state="not_observed"]',
  );
  await expect(unobservedPhases).toHaveCount(2);
  await expect(unobservedPhases.first())
    .toContainText("No observable detail was recorded for this phase");
  await expect(runRecord.locator(".deck-trajectory-question strong")).toHaveText(
    "List resource groups",
  );
  await runRecord.locator(".deck-trajectory-records > summary").click();
  const evidencePhase = runRecord.locator('.deck-trajectory-event[data-phase="evidence"] > details');
  await evidencePhase.locator(":scope > summary").click();
  const queryActivity = evidencePhase.locator(".deck-trajectory-evidence > li > details", {
    hasText: "Inspect server-owned read evidence",
  });
  await queryActivity.locator(":scope > summary").click();
  const queryResult = queryActivity.locator(".deck-trajectory-nested");
  await queryResult.locator(":scope > summary").click();
  const queryResultCode = queryResult.locator("code");
  await expect(queryResultCode).toContainText('"resources": [');
  await expect(queryResultCode).toContainText('"name": "vm-example"');
  await expect(prompt).toBeVisible();
  const modelTrace = runRecord.locator(".cs-model-trace");
  await expect(modelTrace).toBeVisible();
  await modelTrace.locator(".cs-model-trace-lane-summary").first().click();
  await expect(modelTrace.locator(".cs-model-trace-role", { hasText: /^system$/i })).toHaveCount(1);
  await expect(modelTrace.locator(".cs-model-trace-role", { hasText: /^user$/i })).toHaveCount(1);
  const groupedSystem = modelTrace.locator(".cs-model-trace-messages > li").first();
  await expect(groupedSystem).toContainText('"policy": {');
  await expect(groupedSystem).toContainText('"status": "ready"');

  const metrics = await workspace.evaluate((root) => {
    const transcript = root.querySelector<HTMLElement>(".deck-transcript");
    const command = root.querySelector<HTMLElement>(
      '.deck-trajectory-event[data-phase="evidence"] .cs-deck-code',
    );
    const commandScrollSurface = command?.querySelector<HTMLElement>(".cs-deck-code-scroll");
    const composer = root.querySelector<HTMLElement>(".deck-input-row");
    const code = commandScrollSurface?.querySelector<HTMLElement>("code");
    const output = root.querySelector<HTMLElement>(
      '.deck-trajectory-nested .cs-deck-code-scroll',
    );
    const modelMessage = root.querySelector<HTMLElement>(".cs-model-trace-messages .cs-deck-code-scroll");
    const rootBounds = root.getBoundingClientRect();
    const composerBounds = composer?.getBoundingClientRect();
    return {
      viewportWidth: window.innerWidth,
      transcriptWidth: transcript?.clientWidth ?? 0,
      transcriptScrolls: transcript
        ? transcript.scrollHeight > transcript.clientHeight
        : false,
      bodyOverflow: document.body.scrollWidth > document.body.clientWidth,
      investigationOverflow: (() => {
        const investigation = root.querySelector<HTMLElement>(".deck-investigation");
        return investigation
          ? investigation.scrollWidth > investigation.clientWidth
          : true;
      })(),
      composerInsideDeck: composerBounds
        ? composerBounds.top >= rootBounds.top && composerBounds.bottom <= rootBounds.bottom
        : false,
      commandBackground: command ? getComputedStyle(command).backgroundColor : "",
      codeBackground: code ? getComputedStyle(code).backgroundColor : "",
      commandScrollbar: commandScrollSurface
        ? getComputedStyle(commandScrollSurface).scrollbarColor
        : "",
      outputScrollbar: output ? getComputedStyle(output).scrollbarColor : "",
      modelMessageScrollbar: modelMessage ? getComputedStyle(modelMessage).scrollbarColor : "",
    };
  });
  if (metrics.viewportWidth >= 900) {
    expect(metrics.transcriptWidth).toBeGreaterThanOrEqual(760);
  } else {
    expect(metrics.transcriptWidth).toBeGreaterThanOrEqual(metrics.viewportWidth - 1);
  }
  expect(metrics.transcriptScrolls).toBe(true);
  expect(metrics.bodyOverflow).toBe(false);
  expect(metrics.investigationOverflow).toBe(false);
  expect(metrics.composerInsideDeck).toBe(true);
  // The shared --cs-code-bg token (ui/calm-slate-tokens.css) colors every deck code surface.
  expect(metrics.commandBackground).toBe("rgb(34, 42, 49)");
  expect(metrics.codeBackground).toBe("rgba(0, 0, 0, 0)");
  expect(metrics.commandScrollbar).not.toBe("auto");
  expect(metrics.outputScrollbar).not.toBe("auto");
  expect(metrics.modelMessageScrollbar).not.toBe("auto");
});

test("pretty-prints nested serialized JSON in the model trace", async ({ page }, testInfo) => {
  test.skip(testInfo.project.name === "mobile-chromium", "Mobile hides workspace layout controls.");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.addInitScript(() => {
    localStorage.setItem("fdai:console:show-model-trace", "true");
  });
  await installOperatorApiFixture(page, { executionTimeline: true, modelTrace: true });
  await page.goto(
    `/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`,
  );

  await page.locator(".deck-invoke").click();
  const dock = page.getByRole("complementary", { name: "Command deck" });
  await dock.getByRole("button", { name: "Full workspace" }).click();
  const workspace = page.getByRole("dialog", { name: "Command deck" });
  await workspace.getByPlaceholder(/Ask anything/i).fill("List resource groups");
  await workspace.getByRole("button", { name: "Send" }).click();
  await expect(workspace.getByText(/no grounded root cause with citations is recorded/i))
    .toBeVisible();

  const runRecord = workspace.locator(".deck-trajectory");
  await runRecord.locator(":scope > summary").click();
  const modelTrace = runRecord.locator(".cs-model-trace");
  await modelTrace.locator(".cs-model-trace-lane-summary").first().click();
  // Grouped system messages keep one code block each: plain text stays text, JSON is highlighted.
  const systemMessage = modelTrace.locator(".cs-model-trace-messages > li").first();
  await expect(systemMessage.locator(".cs-deck-code-lang")).toHaveText(["text", "json"]);
  await expect(systemMessage.locator(".cs-deck-code").first()).toContainText("Safety layer");
  await expect(systemMessage.locator(".cs-deck-code").first().locator("[class^='hljs-']")).toHaveCount(0);
  await expect(systemMessage.locator(".hljs-attr").first()).toBeVisible();
  const userMessage = modelTrace.locator(".cs-model-trace-messages > li").nth(1);
  await expect(userMessage.locator(".cs-deck-code-lang")).toHaveText("json");
  await expect(userMessage.getByRole("button", { name: "Copy JSON" })).toHaveText("Copy");
  await expect(userMessage.locator(".hljs-attr").first()).toBeVisible();
  await expect(userMessage.locator(".hljs-string").first()).toBeVisible();
  await expect(userMessage).toContainText('"untrusted_input": {');
  await expect(userMessage).toContainText('"name": "Resource"');
  expect(await userMessage.textContent()).not.toContain('\\"untrusted_input\\"');
  const modelResponse = modelTrace.locator('section[aria-label="Assistant response"] .cs-deck-code-text');
  await expect(modelResponse).toContainText('"result": {');
  await expect(modelResponse).toContainText('"matched": 1');
  expect(await modelResponse.textContent()).not.toContain('\\"status\\"');

  const geometry = await modelTrace.evaluate((root) => {
    const request = root.querySelector<HTMLElement>(".cs-model-trace-messages .cs-deck-code-scroll");
    const response = root.querySelector<HTMLElement>(
      'section[aria-label="Assistant response"] .cs-deck-code-scroll',
    );
    return {
      documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      requestOverflow: request ? request.scrollWidth - request.clientWidth : 1,
      responseOverflow: response ? response.scrollWidth - response.clientWidth : 1,
    };
  });
  expect(geometry).toEqual({
    documentOverflow: 0,
    requestOverflow: 0,
    responseOverflow: 0,
  });
});

test("keeps a standalone direct-response model trace compact", async ({ page }, testInfo) => {
  test.skip(testInfo.project.name === "mobile-chromium", "Desktop owns the standalone trace baseline.");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.addInitScript(() => {
    localStorage.setItem("fdai:console:show-model-trace", "true");
  });
  await installOperatorApiFixture(page, {
    answer: "Hello. What would you like to check?",
    modelTrace: true,
    source: "semantic-direct-response",
  });
  await page.goto(`/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`);

  await page.locator(".deck-invoke").click();
  const deck = page.getByRole("complementary", { name: "Command deck" });
  await deck.getByPlaceholder(/Ask anything/i).fill("Hello");
  await deck.getByRole("button", { name: "Send" }).click();

  const modelTrace = deck.locator(".cs-model-trace");
  await expect(modelTrace).toBeVisible();
  await expect(deck.locator(".deck-trajectory")).toHaveCount(0);
  const metrics = await modelTrace.evaluate((root) => {
    const heading = root.querySelector<HTMLElement>(".cs-model-trace-title");
    const notice = root.querySelector<HTMLElement>(".cs-model-trace-notice");
    const model = root.querySelector<HTMLElement>(".cs-model-trace-model");
    return {
      headingSize: heading ? getComputedStyle(heading).fontSize : "",
      noticeSize: notice ? getComputedStyle(notice).fontSize : "",
      modelSize: model ? getComputedStyle(model).fontSize : "",
      overflow: root.scrollWidth - root.clientWidth,
    };
  });
  expect(metrics).toEqual({
    headingSize: "13px",
    noticeSize: "12px",
    modelSize: "12px",
    overflow: 0,
  });
});

test("keeps completed observed work compact across supported viewports", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("fdai.deck.layout.v1.screen", "workspace");
  });
  await installOperatorApiFixture(page, { executionTimeline: true });

  for (const viewport of [
    { width: 1440, height: 900 },
    { width: 993, height: 641 },
    { width: 390, height: 844 },
  ]) {
    await page.setViewportSize(viewport);
    await page.goto(`/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`);
    await page.locator(".deck-invoke").click();
    const workspace = page.getByRole("dialog", { name: "Command deck" });
    await expect(workspace).toBeVisible();
    // A resumed conversation also offers New conversation in its banner; the header control comes first.
    const newConversation = workspace.getByRole("button", { name: "New conversation" }).first();
    if (await newConversation.count()) await newConversation.click();
    await workspace.getByPlaceholder(/Ask anything/i).fill("List resource groups");
    await workspace.getByRole("button", { name: "Send" }).click();

    await expect(workspace.getByText(/no grounded root cause with citations is recorded/i))
      .toBeVisible();
    const investigation = workspace.locator(".deck-investigation.is-answer-settled");
    const runRecord = workspace.locator(".deck-trajectory");
    // Completed work folds once the answer settles, and every recorded step stays one click away.
    await expect(investigation).not.toHaveAttribute("open", "");
    await investigation.locator(":scope > summary").click();
    await expect(investigation).toHaveAttribute("open", "");
    await investigation.locator(":scope > summary").click();
    await expect(investigation).not.toHaveAttribute("open", "");
    await expect(runRecord).not.toHaveAttribute("open", "");
    // The panel folds with a short height transition; measure once it has settled.
    await expect.poll(async () =>
      investigation.evaluate((element) => element.getBoundingClientRect().height),
    ).toBeLessThanOrEqual(viewport.width <= 640 ? 90 : 44);

    const geometry = await workspace.evaluate((root) => {
      const answer = root.querySelector<HTMLElement>(".deck-turn.is-flow-end");
      const investigation = root.querySelector<HTMLElement>(
        ".deck-investigation.is-answer-settled",
      );
      const transcript = root.querySelector<HTMLElement>(".deck-transcript");
      const answerBody = root.querySelector<HTMLElement>(".deck-turn.is-flow-end .deck-turn-body");
      const runRecord = root.querySelector<HTMLElement>(".deck-trajectory");
      const runSummary = root.querySelector<HTMLElement>(".deck-trajectory-summary");
      const runStats = root.querySelector<HTMLElement>(".deck-trajectory-stats");
      const runDuration = root.querySelector<HTMLElement>(".deck-trajectory-duration");
      const actionControls = Array.from(root.querySelectorAll<HTMLElement>(
        ".deck-gr-actions button, .deck-gr-actions a",
      ));
      const composer = root.querySelector<HTMLElement>(".deck-input-row");
      const composerInput = root.querySelector<HTMLElement>(".deck-input");
      const agentSource = root.querySelector<HTMLElement>(".deck-turn-source");
      const timestamp = root.querySelector<HTMLElement>(".deck-turn-time");
      const answerBounds = answer?.getBoundingClientRect();
      const transcriptBounds = transcript?.getBoundingClientRect();
      const runRecordStyle = runRecord ? getComputedStyle(runRecord) : null;
      return {
        answerInsideViewport: Boolean(
          answerBounds && transcriptBounds &&
            answerBounds.bottom > transcriptBounds.top && answerBounds.top < transcriptBounds.bottom,
        ),
        investigationHeight: investigation?.getBoundingClientRect().height ?? Number.POSITIVE_INFINITY,
        answerWidth: answerBounds?.width ?? 0,
        answerFontSize: answerBody ? getComputedStyle(answerBody).fontSize : "",
        runRecordHeight: runRecord?.getBoundingClientRect().height ?? 0,
        runSummaryHeight: runSummary?.getBoundingClientRect().height ?? 0,
        runRecordBorderWidth: runRecordStyle?.borderTopWidth ?? "",
        runRecordRadius: runRecordStyle?.borderRadius ?? "",
        runStatsFontSize: runStats ? getComputedStyle(runStats).fontSize : "",
        runDurationFontSize: runDuration ? getComputedStyle(runDuration).fontSize : "",
        minimumActionHeight: Math.min(
          ...actionControls.map((control) => control.getBoundingClientRect().height),
        ),
        composerHeight: composer?.getBoundingClientRect().height ?? 0,
        composerInputHeight: composerInput?.getBoundingClientRect().height ?? 0,
        agentSourceFontSize: agentSource ? getComputedStyle(agentSource).fontSize : "",
        timestampFontSize: timestamp ? getComputedStyle(timestamp).fontSize : "",
        documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        transcriptOverflow: transcript ? transcript.scrollWidth - transcript.clientWidth : -1,
      };
    });
    expect(geometry.answerInsideViewport).toBe(true);
    expect(geometry.investigationHeight).toBeLessThanOrEqual(viewport.width <= 640 ? 90 : 44);
    if (viewport.width >= 1_200) expect(geometry.answerWidth).toBe(840);
    else expect(geometry.answerWidth).toBeLessThanOrEqual(viewport.width - 24);
    expect(geometry.answerFontSize).toBe("15px");
    expect(geometry.runRecordBorderWidth).toBe("1px");
    expect(geometry.runRecordRadius).toBe("8px");
    // The conversation layer's quiet run record: a 44px summary with label-size stats and duration.
    expect(geometry.runRecordHeight).toBeGreaterThanOrEqual(46);
    // Below a 960px transcript the record's facts move under its title and wrap instead of truncating.
    // The run record's facts wrap instead of truncating, so a phone gives them a third line.
    expect(geometry.runRecordHeight)
      .toBeLessThanOrEqual(viewport.width >= 1_200 ? 56 : viewport.width <= 640 ? 100 : 82);
    expect(geometry.runSummaryHeight).toBeGreaterThanOrEqual(44);
    expect(geometry.runStatsFontSize).toBe("12px");
    expect(geometry.runDurationFontSize).toBe("12px");
    expect(geometry.minimumActionHeight).toBeGreaterThanOrEqual(viewport.width <= 640 ? 44 : 32);
    expect(geometry.composerHeight).toBeLessThanOrEqual(120);
    expect(geometry.composerInputHeight).toBeGreaterThanOrEqual(viewport.width <= 640 ? 44 : 40);
    expect(geometry.agentSourceFontSize).toBe("12px");
    expect(geometry.timestampFontSize).toBe("12px");
    expect(geometry.documentOverflow).toBe(0);
    expect(geometry.transcriptOverflow).toBe(0);

    // Every opened activity, command, result, and event card keeps the readable 12px floor.
    await investigation.evaluate((root) => {
      root.querySelectorAll("details").forEach((item) => item.setAttribute("open", ""));
      root.setAttribute("open", "");
    });
    const smallText = await investigation.evaluate((root) => [...root.querySelectorAll("*")]
      .filter((element) => {
        const box = element.getBoundingClientRect();
        return box.width > 0 && box.height > 0 && !element.closest("[aria-hidden='true'], .sr-only")
          && [...element.childNodes].some((node) => node.nodeType === 3 && node.textContent?.trim())
          && parseFloat(getComputedStyle(element).fontSize) < 12;
      })
      .map((element) => `${element.className || element.tagName}: ${element.textContent?.trim().slice(0, 30)}`));
    expect(smallText).toEqual([]);
  }
});

test("uses shared pending-answer geometry before the terminal answer", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.addInitScript(() => {
    localStorage.setItem("fdai.deck.layout.v1.screen", "workspace");
  });
  await installOperatorApiFixture(page, { streamDelayMs: 1000 });
  await page.goto(`/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`);
  await page.locator(".deck-invoke").click();
  const workspace = page.getByRole("dialog", { name: "Command deck" });
  await workspace.getByPlaceholder(/Ask anything/i).fill("List resource groups");
  await workspace.getByRole("button", { name: "Send" }).click();

  const pendingReply = workspace.locator(".deck-pending-reply");
  await expect(pendingReply).toBeVisible();
  const geometry = await pendingReply.evaluate((panel) => {
    const body = panel.querySelector<HTMLElement>(".deck-pending-reply-body");
    const agent = panel.querySelector<HTMLElement>(".cs-deck-agent-name");
    return {
      width: panel.getBoundingClientRect().width,
      height: panel.getBoundingClientRect().height,
      bodyHeight: body?.getBoundingClientRect().height ?? 0,
      bodyRadius: body ? getComputedStyle(body).borderRadius : "",
      agentFontSize: agent ? getComputedStyle(agent).fontSize : "",
    };
  });
  expect(geometry.width).toBe(780);
  expect(geometry.height).toBeGreaterThanOrEqual(70);
  expect(geometry.bodyHeight).toBeGreaterThanOrEqual(34);
  expect(geometry.bodyRadius).toBe("6px");
  expect(geometry.agentFontSize).toBe("12px");
  await expect(workspace.getByText(/no grounded root cause with citations is recorded/i))
    .toBeVisible();
});

test("keeps responsive table labels visual-only at 320px", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 800 });
  await installOperatorApiFixture(page, {
    answer: [
      "| Fact | Value | Description / Alias |",
      "| --- | --- | --- |",
      "| health | attention | Overall health status |",
      "| event_count | 500 | Events observed in the current window |",
      "| change_lead_time_seconds | unavailable | Change lead time |",
    ].join("\n"),
  });
  await page.goto(
    `/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`,
  );

  await page.locator(".deck-invoke").click();
  const deck = page.getByRole("complementary", { name: "Command deck" });
  await deck.getByPlaceholder(/Ask anything/i).fill("Show the evidence as a table");
  await deck.getByRole("button", { name: "Send" }).click();

  const table = deck.getByRole("table");
  await expect(table).toBeVisible();
  await expect(table.getByRole("columnheader", { name: "Fact" })).toHaveAttribute(
    "scope",
    "col",
  );
  await expect(table.getByRole("cell", { name: "health", exact: true })).toBeVisible();
  await expect(table.getByRole("cell", { name: "Fact health", exact: true })).toHaveCount(0);
  await expect(table.locator("tbody tr")).toHaveCount(3);

  const metrics = await deck.evaluate((root) => {
    const wrap = root.querySelector<HTMLElement>(".deck-table-wrap");
    const cell = root.querySelector<HTMLElement>(".deck-table td");
    const sourceReadiness = root.querySelector<HTMLElement>(".deck-source-readiness");
    const sourceItems = root.querySelector<HTMLElement>(".deck-source-readiness-items");
    const sourceSummary = root.querySelector<HTMLElement>(".deck-source-readiness-summary");
    const rootRect = root.getBoundingClientRect();
    const elementGeometry = (element: HTMLElement) => {
      const rect = element.getBoundingClientRect();
      return {
        left: Math.round(rect.left),
        right: Math.round(rect.right),
        clientWidth: element.clientWidth,
        scrollWidth: element.scrollWidth,
        overflowX: getComputedStyle(element).overflowX,
      };
    };
    const overflowers = Array.from(root.querySelectorAll<HTMLElement>("*"))
      .map((element) => {
        const rect = element.getBoundingClientRect();
        return {
          selector: `${element.tagName.toLowerCase()}.${element.className}`,
          left: Math.round(rect.left),
          right: Math.round(rect.right),
        };
      })
      .filter(({ left, right }) => left < rootRect.left - 1 || right > rootRect.right + 1)
      .slice(0, 12);
    return {
      deckOverflow: root.scrollWidth > root.clientWidth,
      rootClientWidth: root.clientWidth,
      rootScrollWidth: root.scrollWidth,
      sourceReadiness: sourceReadiness ? elementGeometry(sourceReadiness) : null,
      sourceItems: sourceItems ? elementGeometry(sourceItems) : null,
      sourceSummary: sourceSummary ? elementGeometry(sourceSummary) : null,
      tableOverflow: wrap ? wrap.scrollWidth > wrap.clientWidth : true,
      cellDisplay: cell ? getComputedStyle(cell).display : "",
      overflowers,
    };
  });
  expect(metrics.deckOverflow, JSON.stringify(metrics, null, 2)).toBe(false);
  expect(metrics.tableOverflow).toBe(false);
  expect(metrics.cellDisplay).toBe("grid");
});

test("keeps the Pantheon fallback focused on role ownership", async ({
  page,
}) => {
  const fixture = await installOperatorApiFixture(page);
  await page.goto("/pantheon?agent=Var");

  const varRegion = page.getByRole("region", { name: "Var" });
  await expect(varRegion).toBeVisible();
  await expect(varRegion).toContainText("Approval");
  await expect(varRegion).toContainText("Human-in-the-loop approval");
  await expect(varRegion).not.toContainText("Current work");
  await expect(varRegion.getByRole("button", { name: /incident/i })).toHaveCount(0);
  await expect(varRegion.getByRole("link", { name: "Activity" })).toHaveAttribute(
    "href",
    "/agent-activity?agent=Var",
  );
  expect(fixture.requestedPaths()).not.toContain("/incidents");

  await page.goto("/agents");
  await expect.poll(() => fixture.requestedPaths()).toContain("/incidents");
});

test("opens and closes route-backed roles from Agent Activity", async ({ page }, testInfo) => {
  await installOperatorApiFixture(page);
  await page.goto("/overview");
  await page.goto(
    "/agent-activity?view=activity&q=approval",
  );
  const activityRoot = page.locator("main > .stack").filter({
    has: page.locator(".agent-workspace-nav"),
  });
  const activityRootHandle = await activityRoot.elementHandle();
  if (!activityRootHandle) throw new Error("Agent Activity root was not attached");

  const trigger = page.getByRole("link", { name: "Roles and ownership" });
  const activityUrl = page.url();
  const [rolesPage] = await Promise.all([
    page.context().waitForEvent("page"),
    trigger.click({ modifiers: ["Control"] }),
  ]);
  await expect(rolesPage).toHaveURL(/\/agent-activity\?.*roles=1/);
  expect(page.url()).toBe(activityUrl);
  await rolesPage.close();

  await trigger.click();
  expect(await page.evaluate(() => Object.fromEntries(new URL(location.href).searchParams))).toEqual({
    view: "activity",
    q: "approval",
    roles: "1",
  });

  const dialog = page.getByRole("dialog", { name: "Roles and ownership" });
  await expect(dialog).toBeVisible();
  expect(await activityRootHandle.evaluate((element) => element.isConnected)).toBe(true);
  await expect(dialog.locator(".agent-node")).toHaveCount(15);
  await expect(dialog.locator(".agents-org-lines line")).toHaveCount(14);
  await expect(dialog.locator(".agent-role-tooltip > small")).toHaveCount(0);
  const odinIconStyle = await dialog
    .getByRole("button", { name: /Open Odin/ })
    .locator(".agent-icon")
    .evaluate((element) => {
      const style = getComputedStyle(element);
      return {
        backgroundColor: style.backgroundColor,
        maskImage: style.maskImage,
      };
    });
  expect(odinIconStyle.backgroundColor).toBe("rgb(123, 108, 156)");
  expect(odinIconStyle.maskImage).toContain("/agent-icons/odin.svg");
  const closeButton = dialog.getByRole("button", { name: "Close roles and ownership" });
  await expect(closeButton).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(dialog.locator(".agent-node").last()).toBeFocused();
  const geometry = await dialog.evaluate((element) => {
    const bounds = element.getBoundingClientRect();
    return {
      left: bounds.left,
      top: bounds.top,
      right: bounds.right,
      bottom: bounds.bottom,
      width: bounds.width,
      height: bounds.height,
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
      documentOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      bodyOverflow: getComputedStyle(document.body).overflow,
    };
  });
  expect(geometry.left).toBeGreaterThanOrEqual(0);
  expect(geometry.top).toBeGreaterThanOrEqual(0);
  expect(geometry.right).toBeLessThanOrEqual(geometry.viewportWidth);
  expect(geometry.bottom).toBeLessThanOrEqual(geometry.viewportHeight);
  expect(geometry.documentOverflow).toBeLessThanOrEqual(0);
  expect(geometry.bodyOverflow).toBe("hidden");
  if (testInfo.project.name === "mobile-chromium") {
    expect(Math.abs(geometry.width - geometry.viewportWidth)).toBeLessThanOrEqual(1);
    expect(Math.abs(geometry.height - geometry.viewportHeight)).toBeLessThanOrEqual(1);
  }
  await page.emulateMedia({ forcedColors: "active", reducedMotion: "reduce" });
  const preferenceStyles = await dialog.evaluate((element) => {
    const edge = element.querySelector(".org-edge");
    const tooltip = element.querySelector(".agent-role-tooltip");
    return {
      forcedColors: matchMedia("(forced-colors: active)").matches,
      edgeStroke: edge ? getComputedStyle(edge).stroke : "",
      tooltipTransition: tooltip ? getComputedStyle(tooltip).transitionDuration : "",
    };
  });
  expect(preferenceStyles.forcedColors).toBe(true);
  expect(preferenceStyles.edgeStroke).not.toBe("");
  expect(preferenceStyles.edgeStroke).not.toBe("none");
  expect(preferenceStyles.tooltipTransition).toMatch(/^(0s|1e-05s)$/);
  await page.emulateMedia({ forcedColors: "none", reducedMotion: "no-preference" });
  await dialog.getByRole("button", { name: /Open Var/ }).click();
  await expect(page).toHaveURL(/roleAgent=Var/);
  await expect(dialog.getByRole("region", { name: "Var" })).toBeVisible();
  await expect(dialog.getByRole("link", { name: "Activity" })).toHaveAttribute(
    "href",
    "/agent-activity?agent=Var",
  );
  const activityLink = dialog.getByRole("link", { name: "Activity" });
  await activityLink.focus();
  await page.keyboard.press("Tab");
  await expect(dialog.getByRole("button", { name: "Close roles and ownership" })).toBeFocused();

  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(page).not.toHaveURL(/roles=1/);
  await expect(trigger).toBeFocused();
  expect(await page.evaluate(() => Object.fromEntries(new URL(location.href).searchParams))).toEqual({
    view: "activity",
    q: "approval",
  });
  expect(await activityRootHandle.evaluate((element) => element.isConnected)).toBe(true);
  await page.goBack();
  await expect(page).toHaveURL(/\/overview$/);

  await page.goto("/agents");
  const fleetRoles = page.getByRole("link", { name: "Roles and ownership" });
  await fleetRoles.click();
  await expect(page.getByRole("dialog", { name: "Roles and ownership" })).toBeVisible();
  await page.goBack();
  await expect(page).toHaveURL(/\/agents$/);
  await expect(page.getByRole("link", { name: "Roles and ownership" })).toBeFocused();

  await page.goto("/overview");
  await page.goto("/agent-activity?view=waterfall");
  await page.getByRole("link", { name: "Roles and ownership" }).click();
  await expect(page.getByRole("dialog", { name: "Roles and ownership" })).toBeVisible();
  await page.evaluate(() => {
    const button = document.querySelector<HTMLButtonElement>(
      'button[aria-label="Close roles and ownership"]',
    );
    button?.click();
    button?.click();
  });
  await expect(page).toHaveURL("/agent-activity?view=waterfall");

  await page.goto("/agent-activity?view=waterfall&roles=1&agent=Var");
  const deepLinkedDialog = page.getByRole("dialog", { name: "Roles and ownership" });
  await expect(deepLinkedDialog).toBeVisible();
  const selectedVar = deepLinkedDialog.getByRole("button", { name: /Open Var/ });
  await expect(selectedVar).toHaveAttribute("aria-pressed", "true");
  await selectedVar.click();
  await expect(selectedVar).toHaveAttribute("aria-pressed", "false");
  expect(await page.evaluate(() => ({
    hasRoleAgent: new URL(location.href).searchParams.has("roleAgent"),
    roleAgent: new URL(location.href).searchParams.get("roleAgent"),
  }))).toEqual({ hasRoleAgent: true, roleAgent: "" });
  await expect(deepLinkedDialog.getByRole("region", { name: "Var" })).toHaveCount(0);
  await page.goBack();
  await expect(page.getByRole("dialog", { name: "Roles and ownership" })).toBeHidden();
});

test("renders a sent image inside the operator turn without caching its bytes", async ({
  page,
}, testInfo) => {
  const fixture = await installOperatorApiFixture(page, { answer: "The image is available." });
  await page.goto(
    `/agents?view=org&agent=Var&correlation=${encodeURIComponent(correlationId)}`,
  );
  await page.locator(".deck-invoke").click();
  const deck = page.getByRole("complementary", { name: "Command deck" });
  await deck.locator('input[type="file"]').setInputFiles({
    name: "screenshot.png",
    mimeType: "image/png",
    buffer: Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
      "base64",
    ),
  });
  const stagedImage = deck.locator(".deck-attach-item.is-image-preview");
  await expect(stagedImage).toHaveCount(1);
  await expect(stagedImage).not.toHaveClass(/is-scanning/);
  await expect(stagedImage.locator(
    ".deck-attach-name, .deck-attach-meta, .deck-attach-status",
  )).toHaveCount(0);
  const thumbnailBox = await stagedImage.boundingBox();
  expect(thumbnailBox?.width).toBe(54);
  expect(thumbnailBox?.height).toBe(54);

  if (testInfo.project.name !== "mobile-chromium") {
    await stagedImage.locator(".deck-attach-thumb").hover();
    const largePreview = page.locator(".deck-attach-preview-layer img");
    await expect(largePreview).toBeVisible();
    await expect(page.locator(
      '.app-tooltip[data-variant="image-preview"][data-state="instant-open"]',
    )).toHaveCount(1);
    await expect.poll(() => largePreview.evaluate((image: HTMLImageElement) => image.naturalWidth))
      .toBeGreaterThan(0);
    expect((await largePreview.boundingBox())?.width).toBeGreaterThan(300);
  }

  await deck.getByPlaceholder(/Ask anything/i).fill("What is shown?");
  await deck.getByRole("button", { name: "Send" }).click();

  const sentTurn = deck.locator(".deck-turn-operator").filter({ hasText: "What is shown?" });
  const sentImageButton = sentTurn.getByRole("button", { name: "Open attached image 1" });
  const sentImage = sentImageButton.getByRole("img", { name: "Attached image 1" });
  await expect(sentImageButton).toBeVisible();
  await expect(sentTurn.getByText("screenshot.png", { exact: true })).toHaveCount(0);
  expect(await sentTurn.evaluate((element) => {
    const attachments = element.querySelector(".deck-turn-attachment-block");
    const question = element.querySelector(".deck-turn-body");
    return Boolean(
      attachments
      && question
      && (attachments.compareDocumentPosition(question) & Node.DOCUMENT_POSITION_FOLLOWING),
    );
  })).toBe(true);
  await expect.poll(() => sentImage.evaluate((image: HTMLImageElement) => image.naturalWidth))
    .toBeGreaterThan(0);
  const thumbnailBounds = await sentImage.boundingBox();
  await sentImageButton.click();
  const imageDialog = page.getByRole("dialog", { name: "Attached image preview" });
  await expect(imageDialog).toBeVisible();
  const expandedImage = imageDialog.getByRole("img", { name: "Attached image 1" });
  await expect.poll(() => expandedImage.evaluate((image: HTMLImageElement) => image.naturalWidth))
    .toBeGreaterThan(0);
  expect((await expandedImage.boundingBox())?.width).toBeGreaterThan(thumbnailBounds?.width ?? 0);
  await page.keyboard.press("Escape");
  await expect(imageDialog).toHaveCount(0);
  await expect(sentImageButton).toBeFocused();
  await expect.poll(() => fixture.chatBody()).not.toBeNull();
  expect(fixture.chatBody()?.attachments).toMatchObject([{
    id: expect.stringMatching(/^att-/),
    name: "screenshot.png",
    media_type: "image/png",
  }]);

  const cachedTranscript = await page.evaluate(() =>
    Object.entries(localStorage)
      .filter(([key]) => key.startsWith("fdai.deck.transcript.v1"))
      .map(([, value]) => value)
      .join("\n"));
  expect(cachedTranscript).not.toContain("data:image/");
  expect(cachedTranscript).not.toContain("iVBORw0KGgo");
});
