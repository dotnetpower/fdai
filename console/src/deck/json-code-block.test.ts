// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";

import { formatJsonValue } from "./json-code-block";

describe("formatJsonValue", () => {
  it("pretty-prints nested object and array JSON", () => {
    expect(formatJsonValue('{"status":"ready","items":[1,{"ok":true}]}')).toEqual({
      isJson: true,
      text: [
        "{",
        '  "status": "ready",',
        '  "items": [',
        "    1,",
        "    {",
        '      "ok": true',
        "    }",
        "  ]",
        "}",
      ].join("\n"),
    });
  });

  it("formats structured values without converting through a string parser", () => {
    expect(formatJsonValue({ count: 2 })).toEqual({
      isJson: true,
      text: '{\n  "count": 2\n}',
    });
  });

  it("expands bounded nested object and array strings when requested", () => {
    const value = JSON.stringify({
      role: "user",
      content: JSON.stringify({
        untrusted_input: {
          capabilities: [{ kind: "object_type", name: "Resource" }],
        },
      }),
    });

    const formatted = formatJsonValue(value, { expandNestedStrings: true });

    expect(formatted.isJson).toBe(true);
    expect(formatted.text).toContain('"content": {');
    expect(formatted.text).toContain('"untrusted_input": {');
    expect(formatted.text).toContain('"name": "Resource"');
    expect(formatted.text).not.toContain('\\"untrusted_input\\"');
  });

  it("preserves nested plain text and malformed JSON strings", () => {
    const value = JSON.stringify({
      plain: "keep this text",
      malformed: "{not-json",
    });

    expect(formatJsonValue(value, { expandNestedStrings: true }).text).toContain(
      '"malformed": "{not-json"',
    );
  });

  it("keeps non-string primitives in the plain-text path", () => {
    expect(formatJsonValue(null)).toEqual({ text: "null", isJson: false });
    expect(formatJsonValue(42)).toEqual({ text: "42", isJson: false });
  });

  it.each([
    "query_inventory --status running",
    "{malformed",
    "true",
    '"plain string"',
  ])("preserves non-object JSON or plain text exactly", (value) => {
    expect(formatJsonValue(value)).toEqual({ text: value, isJson: false });
  });
});
