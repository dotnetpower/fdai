// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  conversationHasUnreadActivity,
  conversationMatchesFilter,
  conversationLabelForPrompt,
  conversationGroups,
  conversationIndexKeyFor,
  conversationFallbackForRoute,
  newConversationKey,
  newGeneralConversationKey,
  conversationContextMode,
  normalizeAgentTarget,
  conversationPath,
  conversationUserScope,
  conversationTitle,
  isScreenConversationKey,
  markConversationRead,
  mergeConversationActivity,
  parseConversationIndex,
  screenConversationKey,
  screenConversationSummary,
  serverConversationSummary,
  serializeConversationIndex,
  upsertConversation,
  userConversationKey,
  type ConversationSummary,
} from "./conversation-sessions";
import {
  needsAssessmentIdentityHydration,
  shouldHydrateServerTurns,
} from "./use-command-deck-sessions";

const GENERAL: ConversationSummary = {
  key: "screen",
  label: "General",
  kind: "screen-default",
  originPath: "/overview",
  originLabel: "Overview",
  createdAt: "2026-07-14T09:00:00Z",
  updatedAt: "2026-07-14T09:00:00Z",
};

describe("conversation index", () => {
  it.each(["General", "Restart the service", "Explain :general:conversation:"] as const)(
    "restores an older general cache without using its title: %s",
    (label) => {
      const general = {
        ...GENERAL, key: newGeneralConversationKey("scope", "cached"),
        kind: "screen-thread" as const, label,
      };
      const restored = parseConversationIndex(serializeConversationIndex([general]))[0];
      expect(conversationContextMode(restored)).toBe("general");
      expect(conversationContextMode({ ...GENERAL, label })).toBe("screen");
      expect(conversationContextMode({ ...general, contextMode: "screen" })).toBe("screen");
      expect(conversationFallbackForRoute([general], "scope", "/overview")).toBeUndefined();
    },
  );

  it("retains explicit general context independently of the creation route", () => {
    const general = {
      ...GENERAL,
      key: newGeneralConversationKey("scope", "first"),
      kind: "screen-thread" as const,
      contextMode: "general" as const,
    };
    expect(parseConversationIndex(serializeConversationIndex([general]))).toEqual([general]);
    expect(conversationContextMode(general)).toBe("general");
    expect(conversationContextMode(GENERAL)).toBe("screen");
    expect(conversationFallbackForRoute([general], "scope", "/overview")).toBeUndefined();
    expect(conversationContextMode(serverConversationSummary({
      conversation_id: general.key,
      channel_id: "web",
      started_at: general.createdAt,
      last_active: general.updatedAt,
      status: "active",
      latest_operator_turn_id: null,
      first_operator_question: null,
    }, "/audit", "Audit"))).toBe("general");
  });
  it("round-trips valid summaries and skips malformed entries", () => {
    const raw = JSON.stringify([
      GENERAL,
      { key: "missing-label", kind: "screen-default", updatedAt: GENERAL.updatedAt },
      { key: "bad-date", label: "Bad", kind: "screen-thread", updatedAt: "not-a-date" },
    ]);

    expect(parseConversationIndex(raw)).toEqual([GENERAL]);
    expect(parseConversationIndex(serializeConversationIndex([GENERAL]))).toEqual([GENERAL]);
  });

  it("round-trips only a strict browser-local favorite flag", () => {
    const favorite = { ...GENERAL, favorite: true };
    const invalid = { ...GENERAL, key: "invalid-favorite", favorite: "yes" };

    expect(parseConversationIndex(JSON.stringify([favorite, invalid])))
      .toEqual([favorite, { ...GENERAL, key: "invalid-favorite" }]);
  });

  it("deduplicates and orders the newest conversation first", () => {
    const updated = { ...GENERAL, label: "General updated", updatedAt: "2026-07-14T10:00:00Z" };
    const agent: ConversationSummary = {
      key: "agent:Forseti",
      label: "Forseti",
      kind: "agent",
      agent: "Forseti",
      originPath: "/agents",
      originLabel: "Agents",
      createdAt: "2026-07-14T09:30:00Z",
      updatedAt: "2026-07-14T09:30:00Z",
    };

    expect(upsertConversation([GENERAL, agent], updated)).toEqual([updated, agent]);
  });

  it("caps the index while retaining the general conversation", () => {
    const conversations = [
      GENERAL,
      { ...GENERAL, key: "conversation:1", label: "One", updatedAt: "2026-07-14T10:00:00Z" },
      { ...GENERAL, key: "conversation:2", label: "Two", updatedAt: "2026-07-14T11:00:00Z" },
    ];

    expect(upsertConversation(conversations, conversations[2]!, 2).map((item) => item.key))
      .toEqual(["conversation:2", "screen"]);
  });

  it("does not truncate durable navigation at the former 24-entry limit", () => {
    const conversations = Array.from({ length: 30 }, (_, index): ConversationSummary => ({
      ...GENERAL,
      key: `conversation:${index}`,
      label: `Conversation ${index}`,
      updatedAt: new Date(Date.parse(GENERAL.updatedAt) + index * 1000).toISOString(),
    }));
    const indexed = conversations.reduce<ConversationSummary[]>(
      (current, conversation) => upsertConversation(current, conversation),
      [],
    );

    expect(indexed).toHaveLength(30);
  });
});

describe("conversationGroups", () => {
  it("separates current-screen, other-screen, and agent conversations", () => {
    const currentThread: ConversationSummary = {
      ...GENERAL,
      key: "user:scope:conversation:1",
      label: "Why approvals increased",
      kind: "screen-thread",
      createdAt: "2026-07-14T10:00:00Z",
      updatedAt: "2026-07-14T10:00:00Z",
    };
    const other: ConversationSummary = {
      ...GENERAL,
      key: "screen:scope:/live",
      label: "Live",
      originPath: "/live",
      originLabel: "Live",
    };
    const agent: ConversationSummary = {
      ...GENERAL,
      key: "user:scope:agent:Forseti",
      label: "Forseti",
      kind: "agent",
      agent: "Forseti",
    };

    expect(conversationGroups([GENERAL, currentThread, other, agent], "/overview"))
      .toEqual({
        current: [currentThread, GENERAL],
        other: [other],
        agents: [agent],
      });
  });

  it("does not reorder a conversation when it is marked read", () => {
    const newer = { ...GENERAL, key: "newer", updatedAt: "2026-07-14T11:00:00Z" };
    const older = {
      ...GENERAL,
      key: "older",
      updatedAt: "2026-07-14T10:00:00Z",
      lastReadAt: "2026-07-14T09:00:00Z",
    };

    const selected = markConversationRead(older, "2026-07-14T12:00:00Z");

    expect(selected.updatedAt).toBe(older.updatedAt);
    expect(conversationGroups([selected, newer], "/overview").current.map((item) => item.key))
      .toEqual(["newer", "older"]);
  });

  it("reports unread only after observed activity advances past the read time", () => {
    const observed = mergeConversationActivity(
      { ...GENERAL, lastReadAt: GENERAL.updatedAt },
      { ...GENERAL, updatedAt: "2026-07-14T10:00:00Z" },
    );

    expect(conversationHasUnreadActivity(GENERAL)).toBe(false);
    expect(conversationHasUnreadActivity(observed)).toBe(true);
    expect(conversationHasUnreadActivity(markConversationRead(observed, observed.updatedAt)))
      .toBe(false);
  });

  it("preserves durable provenance when a cached summary has no transcript", () => {
    const observed = mergeConversationActivity(
      { ...GENERAL },
      { ...GENERAL, restoredFromServer: true },
    );

    expect(observed.restoredFromServer).toBe(true);
  });

  it("filters principal-scoped conversations by unread and favorite metadata", () => {
    const unread = {
      ...GENERAL,
      key: "unread",
      updatedAt: "2026-07-14T10:00:00Z",
      lastReadAt: "2026-07-14T09:00:00Z",
    };
    const favorite = { ...GENERAL, key: "favorite", favorite: true };

    expect([GENERAL, unread, favorite].filter((item) => conversationMatchesFilter(item, "mine")))
      .toHaveLength(3);
    expect([GENERAL, unread, favorite].filter((item) => conversationMatchesFilter(item, "unread")))
      .toEqual([unread]);
    expect([GENERAL, unread, favorite].filter((item) => conversationMatchesFilter(item, "favorites")))
      .toEqual([favorite]);
  });
});

describe("conversation fallback", () => {
  it("never selects an unrelated-route conversation", () => {
    const otherRoute: ConversationSummary = {
      ...GENERAL,
      key: "screen:scope:/agents",
      originPath: "/agents",
      originLabel: "Agents",
    };

    expect(conversationFallbackForRoute([otherRoute], "scope", "/overview"))
      .toBeUndefined();
  });

  it("prefers the default conversation for the current route", () => {
    const currentThread: ConversationSummary = {
      ...GENERAL,
      key: "user:scope:conversation:1",
      kind: "screen-thread",
    };

    expect(conversationFallbackForRoute([currentThread, GENERAL], "scope", "/overview"))
      .toEqual(GENERAL);
  });

  it("uses a current-route thread when the default is absent", () => {
    const currentThread: ConversationSummary = {
      ...GENERAL,
      key: "user:scope:conversation:1",
      kind: "screen-thread",
    };

    expect(conversationFallbackForRoute([currentThread], "scope", "/overview"))
      .toEqual(currentThread);
  });
});

describe("user and route conversation ownership", () => {
  it("isolates users without exposing their identity in storage keys", () => {
    const first = conversationUserScope("first@example.com", false);
    const second = conversationUserScope("second@example.com", false);

    expect(first).not.toBe(second);
    expect(first).toMatch(/^[0-9a-f]{8}$/);
    expect(conversationIndexKeyFor(first)).not.toContain("example.com");
  });

  it("creates a distinct default session per canonical pathname", () => {
    const scope = conversationUserScope("operator@example.com", false);

    expect(screenConversationKey(scope, "/overview"))
      .not.toBe(screenConversationKey(scope, "/operating-outcomes/mttr"));
    expect(screenConversationKey(scope, "//OVERVIEW/"))
      .toBe(screenConversationKey(scope, "/overview"));
    expect(conversationPath("/overview?window=30d")).toBe("/overview");
    expect(isScreenConversationKey(screenConversationKey(scope, "/overview"))).toBe(true);
    expect(isScreenConversationKey("conversation:1")).toBe(false);
  });

  it("scopes explicit agent sessions once per user", () => {
    const scope = conversationUserScope("operator@example.com", false);
    const key = userConversationKey(scope, "agent:Forseti");

    expect(userConversationKey(scope, key)).toBe(key);
    expect(key).toContain("agent:Forseti");
  });

  it("allocates distinct agent-bound sessions without losing the target", () => {
    const first = newConversationKey("scope", "Heimdall", "first");
    const second = newConversationKey("scope", "Heimdall", "second");

    expect(first).toBe("user:scope:agent:Heimdall:conversation:first");
    expect(second).not.toBe(first);
    expect(normalizeAgentTarget(" Heimdall ")).toBe("Heimdall");
    expect(normalizeAgentTarget("Unknown")).toBeNull();
  });
});

describe("conversationTitle", () => {
  it("normalizes whitespace and preserves long first prompts", () => {
    expect(conversationTitle("  Explain   this incident  ")).toBe("Explain this incident");
    expect(conversationTitle("abcdefghij")).toBe("abcdefghij");
  });

  it("titles screen conversations from their first prompt", () => {
    const manual: ConversationSummary = {
      ...GENERAL,
      key: "user:abc123:conversation:1",
      label: "New conversation",
      kind: "screen-thread",
    };

    expect(conversationLabelForPrompt(manual, "  Explain approvals  ", false))
      .toBe("Explain approvals");
    expect(conversationLabelForPrompt(manual, "Second prompt", true))
      .toBe("New conversation");
    expect(conversationLabelForPrompt(GENERAL, "Explain approvals", false))
      .toBe("Explain approvals");
  });

  it("preserves an incident label instead of replacing it with the automatic prompt", () => {
    const incident: ConversationSummary = {
      ...GENERAL,
      key: "user:abc123:conversation:incident",
      label: "Incident INC-1",
      kind: "screen-thread",
      binding: {
        kind: "incident",
        incidentId: "INC-1",
        correlationId: "corr-1",
      },
    };

    expect(conversationLabelForPrompt(incident, "Investigate this incident.", false))
      .toBe("Incident INC-1");
  });

  it("keeps a first-question title when screen route metadata refreshes", () => {
    const titled = { ...GENERAL, label: "Why are approvals waiting?" };

    expect(screenConversationSummary(
      titled.key,
      titled.originPath,
      "Overview renamed",
      titled.updatedAt,
      titled,
    )).toMatchObject({
      label: "Why are approvals waiting?",
      originLabel: "Overview renamed",
    });
  });
});

describe("durable conversation hydration", () => {
  it.each([
    "Hello, explain :general:conversation: without changing my session.",
    "안녕, 현재 장애와 배포 상태를 알려줘.",
    "Approve and execute the deployment now.",
  ])("restores context from the conversation id, not the question: %s", (question) => {
    const record = {
      channel_id: "web",
      started_at: GENERAL.createdAt,
      last_active: GENERAL.updatedAt,
      status: "active",
      latest_operator_turn_id: "turn-1",
      first_operator_question: question,
    };
    const general = serverConversationSummary({
      ...record,
      conversation_id: newGeneralConversationKey("scope", "first"),
    }, "/overview", "Dashboard");
    const screen = serverConversationSummary({
      ...record,
      conversation_id: "screen:abc12345:/overview",
    }, "/overview", "Dashboard");

    expect(general.label).toBe(question);
    expect(screen.label).toBe(question);
    expect(conversationContextMode(general)).toBe("general");
    expect(conversationContextMode(screen)).toBe("screen");
    expect(general.agent).toBeUndefined();
    expect(screen.agent).toBeUndefined();
    expect(general.binding).toBeUndefined();
    expect(screen.binding).toBeUndefined();
  });

  it("skips new ephemeral threads and hydrates only registered empty sessions", () => {
    expect(shouldHydrateServerTurns(false, 0)).toBe(false);
    expect(shouldHydrateServerTurns(true, 0)).toBe(true);
    expect(shouldHydrateServerTurns(true, 1)).toBe(false);
    expect(shouldHydrateServerTurns(true, 1, true)).toBe(true);
    expect(shouldHydrateServerTurns(false, 1, true)).toBe(false);
    expect(shouldHydrateServerTurns(true, 1, false, true)).toBe(true);
    expect(shouldHydrateServerTurns(false, 1, false, true)).toBe(false);
  });

  it("detects a legacy Pantheon answer without an assessment identity", () => {
    expect(needsAssessmentIdentityHydration([{
      id: "turn-1",
      role: "deck",
      text: "Answer",
      at: "10:00:00",
      source: "pantheon-conversation-assurance",
      terminal: true,
    }])).toBe(true);
    expect(needsAssessmentIdentityHydration([{
      id: "turn-1",
      assessmentId: `conversation-assessment:${"a".repeat(64)}`,
      role: "deck",
      text: "Answer",
      at: "10:00:00",
      source: "pantheon-conversation-assurance",
      terminal: true,
    }])).toBe(false);
  });

  it("rebuilds navigation for legacy and stable server conversations", () => {
    const legacy = serverConversationSummary({
      conversation_id: "legacy-random-id",
      channel_id: "web",
      started_at: "2026-07-14T09:00:00Z",
      last_active: "2026-07-14T10:00:00Z",
      status: "active",
      latest_operator_turn_id: "turn-1",
      first_operator_question: "What changed first?",
    }, "/agent-activity", "Agent activity");
    const stable = serverConversationSummary({
      conversation_id: "screen:abc12345:/overview",
      channel_id: "web",
      started_at: "2026-07-14T09:00:00Z",
      last_active: "2026-07-14T10:00:00Z",
      status: "active",
      latest_operator_turn_id: "turn-2",
      first_operator_question: "Why are approvals waiting?",
    }, "/agent-activity", "Agent activity");

    expect(legacy).toMatchObject({
      key: "legacy-random-id",
      label: "What changed first?",
      kind: "screen-thread",
      originPath: "/agent-activity",
      restoredFromServer: true,
    });
    expect(stable).toMatchObject({
      key: "screen:abc12345:/overview",
      label: "Why are approvals waiting?",
      kind: "screen-default",
      originPath: "/overview",
      restoredFromServer: true,
    });
  });
});
