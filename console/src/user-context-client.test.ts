// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  authenticatedRequestInit,
  decodeConversationSearch,
  decodeUserContext,
  relayAbortSignal,
} from "./user-context-client";

const payload = {
  preference: {
    principal_id: "user-1",
    locale: "en",
    verbosity: "concise",
    answer_detail: "standard",
    answer_format: "prose",
    answer_preferences_enabled: true,
    answer_intent_detail: {},
    answer_intent_format: {},
    timezone: "UTC",
    share_with_learner: false,
    revision: 1,
  },
  memories: [],
  policies: [],
  subscriptions: [],
  briefing_runs: [],
  scheduled_continuations: [],
  conversations: [],
  conversation_page: { has_more: false, next_cursor: null },
};

describe("user-context decoder", () => {
  it("disables browser caching for authenticated JSON and image reads", () => {
    const controller = new AbortController();

    expect(authenticatedRequestInit(
      "GET",
      { authorization: "Bearer test" },
      controller.signal,
    )).toMatchObject({
      method: "GET",
      credentials: "omit",
      cache: "no-store",
    });
  });

  it("relays and unlinks caller cancellation", () => {
    const source = new AbortController();
    const target = new AbortController();
    const unlink = relayAbortSignal(source.signal, target);

    source.abort();
    expect(target.signal.aborted).toBe(true);
    unlink();

    const detachedSource = new AbortController();
    const detachedTarget = new AbortController();
    relayAbortSignal(detachedSource.signal, detachedTarget)();
    detachedSource.abort();
    expect(detachedTarget.signal.aborted).toBe(false);
  });

  it("decodes a complete account context", () => {
    const decoded = decodeUserContext(payload);
    expect(decoded.preference?.timezone).toBe("UTC");
    expect(decoded.memories).toEqual([]);
  });

  it("decodes bounded conversation titles and the next cursor", () => {
    const decoded = decodeUserContext({
      ...payload,
      conversations: [{
        conversation_id: "conversation-1",
        channel_id: "web",
        started_at: "2026-08-03T10:00:00Z",
        last_active: "2026-08-03T10:01:00Z",
        status: "active",
        latest_operator_turn_id: "turn-1",
        first_operator_question: "What changed first?",
      }],
      conversation_page: {
        has_more: true,
        next_cursor: {
          last_active: "2026-08-03T10:01:00Z",
          conversation_id: "conversation-1",
        },
      },
    });

    expect(decoded.conversations[0]?.first_operator_question).toBe("What changed first?");
    expect(decoded.conversation_page.next_cursor?.conversation_id).toBe("conversation-1");
  });

  it("decodes chart as a saved answer format", () => {
    const decoded = decodeUserContext({
      ...payload,
      preference: { ...payload.preference, answer_format: "chart" },
    });
    expect(decoded.preference?.answer_format).toBe("chart");
  });

  it.each([
    { ...payload, memories: null },
    { ...payload, preference: { ...payload.preference, share_with_learner: "false" } },
    { ...payload, preference: { ...payload.preference, revision: -1 } },
    { ...payload, preference: { ...payload.preference, locale: "fr" } },
  ])("rejects malformed account context %#", (value) => {
    expect(() => decodeUserContext(value)).toThrow();
  });
});

describe("conversation search decoder", () => {
  const searchPayload = {
    hits: [{
      result_id: "conversation-search:turn-1",
      turn_id: "turn-1",
      conversation_id: "conversation-1",
      channel_id: "web",
      role: "operator",
      snippet: { text: "Investigate latency", highlights: [{ start: 12, end: 19 }] },
      recorded_at: "2026-07-20T05:00:00+00:00",
      rank: 1,
      incident_id: null,
      correlation_id: "correlation-1",
      evidence_refs: ["audit:1"],
    }],
    result_cap: 20,
    index_rows: 1,
    index_bytes: 19,
  };

  it("decodes bounded provenance and highlight ranges", () => {
    const decoded = decodeConversationSearch(searchPayload);
    expect(decoded.hits[0]?.snippet.highlights[0]).toEqual({ start: 12, end: 19 });
    expect(decoded.hits[0]?.evidence_refs).toEqual(["audit:1"]);
  });

  it.each([
    { ...searchPayload, result_cap: 0 },
    { ...searchPayload, index_rows: -1 },
    { ...searchPayload, hits: [{ ...searchPayload.hits[0], role: "hidden" }] },
    { ...searchPayload, hits: [{ ...searchPayload.hits[0], recorded_at: "not-a-date" }] },
  ])("rejects malformed search payload %#", (value) => {
    expect(() => decodeConversationSearch(value)).toThrow();
  });
});
