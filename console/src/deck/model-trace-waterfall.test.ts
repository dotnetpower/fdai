// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import type { ModelTrace } from "./backend";
import {
  buildModelTraceBars,
  formatModelTraceMessageGroup,
  groupModelTraceMessages,
  modelTracePresentationState,
} from "./model-trace-waterfall";

const SHA = "a".repeat(64);
const styles = readFileSync(fileURLToPath(new URL("../styles.css", import.meta.url)), "utf8");
const conversationLayer = readFileSync(
  fileURLToPath(new URL("../../../ui/calm-slate-deck-conversation.css", import.meta.url)),
  "utf8",
);

function call(id: string, start: string, completed: string | null) {
  return {
    call_id: id,
    kind: "answer-stream",
    model: "test-model",
    status: completed ? "completed" as const : "incomplete" as const,
    started_at: start,
    completed_at: completed,
    duration_ms: completed ? Date.parse(completed) - Date.parse(start) : null,
    request: { messages: [], sha256: SHA },
    response: completed ? { role: "assistant" as const, content: "ok", sha256: SHA } : null,
    usage: null,
    redactions: [],
  };
}

describe("buildModelTraceBars", () => {
  it("positions concurrent calls on one shared question window", () => {
    const trace: ModelTrace = {
      schema_version: 1,
      redacted: true,
      omitted_calls: 0,
      calls: [
        call("second", "2026-07-31T01:00:01Z", "2026-07-31T01:00:03Z"),
        call("first", "2026-07-31T01:00:00Z", "2026-07-31T01:00:02Z"),
      ],
    };

    const bars = buildModelTraceBars(trace);

    expect(bars.map((bar) => bar.call.call_id)).toEqual(["first", "second"]);
    expect(bars[0]?.leftPct).toBe(0);
    expect(bars[0]?.widthPct).toBeGreaterThan(50);
    expect(bars[1]?.leftPct).toBeGreaterThan(25);
  });

  it("keeps an incomplete call visible as a minimum-width sliver", () => {
    const trace: ModelTrace = {
      schema_version: 1,
      redacted: true,
      omitted_calls: 0,
      calls: [call("pending", "2026-07-31T01:00:00Z", null)],
    };

    expect(buildModelTraceBars(trace)[0]?.widthPct).toBe(2.5);
  });

  it("distinguishes an observed zero-call deterministic turn from disabled capture", () => {
    const trace: ModelTrace = {
      schema_version: 1,
      redacted: true,
      omitted_calls: 0,
      calls: [],
    };

    expect(modelTracePresentationState(undefined, false)).toBe("disabled");
    expect(modelTracePresentationState()).toBe("not-captured");
    expect(modelTracePresentationState(trace)).toBe("no-calls");
    expect(modelTracePresentationState({ ...trace, calls: [call("one", "2026-07-31T01:00:00Z", null)] }))
      .toBe("calls");
  });

  it("groups consecutive system layers without changing later message roles", () => {
    const groups = groupModelTraceMessages([
      { role: "system", content: "Safety" },
      { role: "system", content: '{"status":"ready","items":[1,2]}' },
      { role: "user", content: "Question" },
      { role: "system", content: "Late system" },
    ]);

    expect(groups).toEqual([
      { role: "system", contents: ["Safety", '{"status":"ready","items":[1,2]}'] },
      { role: "user", contents: ["Question"] },
      { role: "system", contents: ["Late system"] },
    ]);
    expect(formatModelTraceMessageGroup(groups[0]!)).toEqual({
      format: "text",
      text: 'Safety\n\n{\n  "status": "ready",\n  "items": [\n    1,\n    2\n  ]\n}',
    });
  });

  it("keeps a single JSON message marked as JSON and themes overflow", () => {
    expect(formatModelTraceMessageGroup({
      role: "tool",
      contents: ['{"matched":true}'],
    })).toEqual({
      format: "json",
      text: '{\n  "matched": true\n}',
    });
    // Message payloads scroll inside the shared code surface with a themed thin scrollbar.
    expect(conversationLayer).toMatch(
      /\.cs-deck-code-scroll \{[^}]*max-height: 260px;[^}]*overflow: auto;[^}]*color-scheme: dark;[^}]*scrollbar-width: thin;/s,
    );
    expect(styles).not.toContain(".deck-model-trace");
  });

  it("keeps standalone traces on the compact run-record type scale", () => {
    expect(conversationLayer).toMatch(
      /\.cs-run-timeline-title,\s*\.cs-model-trace-title \{[^}]*font: 600 var\(--cs-type-compact-size\)\/var\(--cs-type-compact-line-height\) var\(--cs-font\);/s,
    );
    expect(conversationLayer).toMatch(/\.cs-model-trace-hash \{[^}]*font: var\(--cs-type-label-size\)\/1\.45 var\(--cs-font\);/s);
    expect(styles).toMatch(/\.deck-trajectory \{[^}]*--deck-font-small: 12px;[^}]*--deck-font-label: 12px;/s);
  });

  it("renders content-free prompt profile and ordered layer evidence", () => {
    const source = readFileSync(
      fileURLToPath(new URL("./model-trace-waterfall.tsx", import.meta.url)),
      "utf8",
    );

    expect(source).toContain('aria-label={t("deck.modelTrace.promptManifest")}');
    expect(source).toContain("const manifest = call.prompt_manifest;");
    expect(source).toContain("manifest.system_text_sha256");
    expect(source).toContain("manifest.profile_digest");
    expect(source).toContain("manifest.layers.map");
    expect(source).not.toContain("system_text:");
  });

  it("renders a content-omission notice instead of empty request and response payloads", () => {
    const source = readFileSync(
      fileURLToPath(new URL("./model-trace-waterfall.tsx", import.meta.url)),
      "utf8",
    );

    expect(source).toContain("call.content_omitted === true");
    expect(source).toContain('t("deck.modelTrace.contentOmitted")');
    expect(source).toContain("!contentOmitted");
  });

  it("expands escaped JSON inside a model request message", () => {
    const nested = JSON.stringify({
      role: "user",
      content: JSON.stringify({ untrusted_input: { question: "status" } }),
    });

    const formatted = formatModelTraceMessageGroup({
      role: "user",
      contents: [nested],
    });

    expect(formatted.format).toBe("json");
    expect(formatted.text).toContain('"content": {');
    expect(formatted.text).toContain('"question": "status"');
    expect(formatted.text).not.toContain('\\"question\\"');
  });
});
