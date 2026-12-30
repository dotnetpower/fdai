// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import {
  backendTooltip,
  backendTooltipView,
  CONVERSATION_VISIBLE_BATCH_SIZE,
  conversationCountLabel,
  routerTooltip,
  shouldLoadMoreConversations,
  visibleConversationGroups,
  verticalQuickStarts,
} from "./command-deck-presenters";

describe("conversation history paging", () => {
  it("shows a bounded count while more cursor pages exist", () => {
    expect(conversationCountLabel(20, true)).toBe("20+");
    expect(conversationCountLabel(40, true)).toBe("20+");
    expect(conversationCountLabel(40, false)).toBe("40");
    expect(conversationCountLabel(13, false)).toBe("13");
  });

  it("loads the next page near the scroll boundary only when available", () => {
    const nearBottom = { clientHeight: 400, scrollHeight: 1000, scrollTop: 500 };
    const farFromBottom = { clientHeight: 400, scrollHeight: 1000, scrollTop: 300 };
    expect(shouldLoadMoreConversations(nearBottom, true)).toBe(true);
    expect(shouldLoadMoreConversations(farFromBottom, true)).toBe(false);
    expect(shouldLoadMoreConversations(nearBottom, false)).toBe(false);
  });

  it("reveals 20 conversations at a time while preserving group order", () => {
    const summary = (key: string) => ({ key }) as never;
    const groups = {
      current: Array.from({ length: 3 }, (_, index) => summary(`current-${index}`)),
      other: Array.from({ length: 25 }, (_, index) => summary(`other-${index}`)),
      agents: Array.from({ length: 4 }, (_, index) => summary(`agent-${index}`)),
    };

    expect(CONVERSATION_VISIBLE_BATCH_SIZE).toBe(20);
    const first = visibleConversationGroups(groups, CONVERSATION_VISIBLE_BATCH_SIZE);
    expect(first.current).toHaveLength(3);
    expect(first.other).toHaveLength(17);
    expect(first.agents).toHaveLength(0);

    const second = visibleConversationGroups(groups, CONVERSATION_VISIBLE_BATCH_SIZE * 2);
    expect(second.current).toHaveLength(3);
    expect(second.other).toHaveLength(25);
    expect(second.agents).toHaveLength(4);
  });
});

describe("conversation sidebar controls", () => {
  it("combines search and icon-only creation above lightweight filter tabs", () => {
    const component = readFileSync(
      fileURLToPath(new URL("./command-deck-presenters.tsx", import.meta.url)),
      "utf8",
    );
    expect(component).toContain('class="deck-conversation-controls"');
    expect(component).toContain('class="deck-conversation-new"');
    expect(component).toContain('aria-label={t("deck.newConversation")}');
    expect(component).toContain('class="deck-conversation-filters"');
    expect(component).toContain('class="deck-conversation-resize-handle"');
  });
});

describe("direct and advisory response presentation", () => {
  it("keeps both internal route markers out of the visible source badge", () => {
    const component = readFileSync(
      fileURLToPath(new URL("./command-deck-presenters.tsx", import.meta.url)),
      "utf8",
    );

    expect(component).toMatch(
      /const showReplySource = turn.source && turn.source !== "semantic-direct-response"\s*&&\s*turn.source !== "semantic-advisory-response";/,
    );
    expect(component).toContain(") : showReplySource ? (");
  });
});

describe("conversation title tooltip", () => {
  it("covers the complete selectable row without layout measurement", () => {
    const component = readFileSync(
      fileURLToPath(new URL("./command-deck-presenters.tsx", import.meta.url)),
      "utf8",
    );

    expect(component).toContain('<Tooltip content={conversation.label} placement="right-start">');
    expect(component).toMatch(
      /<Tooltip content=\{conversation\.label\} placement="right-start">[\s\S]*?class="deck-conversation-select"/,
    );
    expect(component).not.toContain("hasOverflowingText");
    expect(component).not.toContain("ResizeObserver");
  });
});

describe("vertical quick starts", () => {
  it("keeps one localized entry for each FDAI operating vertical", () => {
    const starts = verticalQuickStarts();

    expect(starts.map((item) => item.key)).toEqual([
      "resilience",
      "changeSafety",
      "costGovernance",
    ]);
    expect(starts.every((item) => item.label.length > 0 && item.prompt.length > 0)).toBe(true);
  });
});

describe("backend connection tooltip", () => {
  const now = Date.parse("2026-09-06T10:00:30Z");
  const router = {
    chose: "narrator-fast",
    reason: "latency",
    updated_at: "2026-09-06T10:00:00Z",
    expires_at: "2026-09-06T10:05:00Z",
    candidates: [
      {
        deployment: "narrator-fast",
        p50_ms: 1149.4,
        p95_ms: 1390.2,
        samples: 2,
        history_ms: [1149.4, 1390.2],
        ttft_p50_ms: 300.4,
        ttft_p95_ms: 390.2,
        ttft_samples: 2,
        ttft_history_ms: [300.4, 390.2],
      },
      {
        deployment: "narrator-safe",
        p50_ms: 5507.2,
        p95_ms: 6086.1,
        samples: 2,
        history_ms: [5507.2, 6086.1],
        ttft_p50_ms: 900.2,
        ttft_p95_ms: 1086.1,
        ttft_samples: 2,
        ttft_history_ms: [900.2, 1086.1],
      },
    ],
  } as const;

  it("puts the route decision and each candidate on distinct lines", () => {
    expect(routerTooltip(router, now)?.split("\n")).toEqual([
      "auto-router (Probe latency) chose narrator-fast",
      "* narrator-fast · Measured · total p50 1149ms · total p95 1390ms · " +
        "TTFT p50 300ms · TTFT p95 390ms · n=2/2",
      "  narrator-safe · Measured · total p50 5507ms · total p95 6086ms · " +
        "TTFT p50 900ms · TTFT p95 1086ms · n=2/2",
    ]);
  });

  it("fills endpoint and candidate placeholders without leaking template tokens", () => {
    const health = {
      available: true,
      mode: "azure-ad-routed",
      model: "narrator-fast",
      endpoint: "https://chat.example.com",
      router,
    } as const;
    const content = backendTooltip(health, now);

    expect(content.split("\n")).toHaveLength(6);
    expect(content).toContain("chat mode azure-ad-routed · https://chat.example.com");
    expect(content).not.toMatch(/\{(?:endpoint|candidates)\}/);
    expect(backendTooltipView(health, now)).toEqual({
      mode: "azure-ad-routed",
      model: "narrator-fast",
      endpoint: "https://chat.example.com",
      router: {
        deployment: "narrator-fast",
        reason: "Probe latency",
        updatedAt: "2026-09-06T10:00:00Z",
        expiresAt: "2026-09-06T10:05:00Z",
        candidates: [
          {
            deployment: "narrator-fast", p50: "1149ms", p95: "1390ms",
            ttftP50: "300ms", ttftP95: "390ms", ttftSamples: 2,
            samples: 2, selected: true, status: "Measured",
          },
          {
            deployment: "narrator-safe", p50: "5507ms", p95: "6086ms",
            ttftP50: "900ms", ttftP95: "1086ms", ttftSamples: 2,
            samples: 2, selected: false, status: "Measured",
          },
        ],
      },
    });
  });

  it("shows an independently measured vision router", () => {
    const health = {
      available: true,
      mode: "azure-ad-routed",
      model: "narrator-fast",
      endpoint: "https://chat.example.com",
      router: {
        ...router,
        vision: {
          available: true,
          chose: "vision-fast",
          candidates: [{
            deployment: "vision-fast",
            p50_ms: 900,
            p95_ms: 1100,
            samples: 3,
            history_ms: [800, 900, 1100],
            measured_at: "2026-09-06T10:00:00Z",
          }],
        },
      },
    } as const;

    expect(backendTooltipView(health, now).visionRouter).toEqual({
      deployment: "vision-fast",
      candidates: [{
        deployment: "vision-fast",
        p50: "900ms",
        p95: "1100ms",
        ttftP50: "-",
        ttftP95: "-",
        ttftSamples: 0,
        samples: 3,
        selected: true,
        status: "Measured",
      }],
    });
  });

  it("labels an absent selection reason unknown rather than claiming latency selection", () => {
    const content = routerTooltip({ ...router, reason: "" }, now);

    expect(content).toContain("auto-router (Selection reason not reported) chose narrator-fast");
    expect(content).not.toContain("Measured latency");
    expect(content).not.toContain("()");
  });
});
