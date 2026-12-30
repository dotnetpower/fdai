// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";
import { AUDIT_ACTION_LABELS, formatAuditAction } from "./audit-actions";

const RUST_SRC = resolve(__dirname, "../../src");

// Collects every literal action name that the Hub passes to an audit writer.
function recordedActions(): string[] {
  const found = new Set<string>();
  for (const name of readdirSync(RUST_SRC)) {
    if (!name.endsWith(".rs") || name.endsWith("_tests.rs")) continue;
    const source = (readFileSync(resolve(RUST_SRC, name), "utf8").split(/#\[cfg\(test\)\]\n(?:#\[.*\]\n)*mod \w+ \{/)[0] ?? "")
      .replace(/^\s*\/\/.*$/gm, "");
    for (const call of source.matchAll(/\b(?:append_audit\w*|record_\w*audit|upsert_azure_direct_installation(?=\(hub, record, Some))\(([^;]{0,600})/g)) {
      const action = /"([a-z][a-z0-9]*(?:[._][a-z0-9]+)+)"/.exec(call[1] ?? "");
      if (action?.[1]) found.add(action[1]);
    }
  }
  return [...found].sort();
}

test("every action the Hub records has an English and a Korean label", () => {
  const actions = recordedActions();
  expect(actions).toContain("bootstrap_exec_started");
  expect(actions).toContain("enrollment_requested");
  expect(actions).toContain("azure_direct_installation_recorded");
  expect(actions).toContain("installation.channel_updated");
  expect(actions.filter((action) => !AUDIT_ACTION_LABELS[action])).toEqual([]);
});

test("network test results and unknown actions stay readable", () => {
  expect(formatAuditAction("bootstrap_network_test_fail", "ko")).toBe("네트워크 테스트 실패");
  expect(formatAuditAction("some_new_action", "ko")).toBe("Some new action");
});
