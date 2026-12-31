// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { AzureDirectUpdateJob } from "./api";
import { drillCause, drillCostText, drillLeftoversOf, drillServerLeft, drillTitle } from "./restore-drill";
import { stagesOf } from "./update-progress";

const job = (phase: string, drill: unknown, message = "") => ({ phase, dry_run: true, message, drill }) as unknown as AzureDirectUpdateJob;

describe("restore drill", () => {
  it("tells the price only when Azure told it", () => {
    expect(drillCostText({ mode: "plan", result: "ready", hourly_usd: 0.042 }, "ko")).toContain("$0.042");
    expect(drillCostText({ mode: "plan", result: "ready", hourly_usd: 0.279 }, "en")).toContain("$0.28");
    expect(drillCostText({ mode: "plan", result: "ready", hourly_usd: null }, "ko")).not.toContain("$");
  });

  it("calls a server gone only when Azure confirmed it", () => {
    expect(drillServerLeft(job("failed", { mode: "run", report: { mode: "run", result: "failed", deleted: false } }))).toBe(true);
    expect(drillServerLeft(job("ready", { mode: "run", report: { mode: "run", result: "ok", deleted: true } }))).toBe(false);
    expect(drillServerLeft(job("running", { mode: "run" }))).toBe(false);
  });

  it("does not call a backup good when tables came back empty", () => {
    const done = (empty: string[]) => job("ready", { mode: "run", report: { mode: "run", result: "ok", empty } });
    expect(drillTitle(done([]), "en")).toBe("The backup can be restored");
    expect(drillTitle(done(["audit_log"]), "en")).toContain("empty");
  });

  it("explains a refusal in plain words and falls back to the message", () => {
    expect(drillCause(job("failed", { mode: "run", report: { mode: "run", result: "failed", reason: "used_unreachable" } }), "ko")).toContain("응답하지 않아");
    expect(drillCause(job("failed", { mode: "run", report: { mode: "run", result: "failed", reason: "tables_missing", missing: ["audit_log"] } }), "ko")).toContain("audit_log");
    expect(drillCause(job("failed", { mode: "run" }, "ERROR: no sign-in"), "en")).toBe("no sign-in");
  });

  it("lists leftovers of the shown installation only", () => {
    const row = (server: string, resource_group: string) => ({ server, resource_group, subscription_id: "S" });
    expect(drillLeftoversOf([row("a", "RG-1"), row("b", "rg-2")], "rg-1", "s")).toEqual(["a"]);
  });

  it("has its own stages", () => {
    expect(stagesOf(job("running", { mode: "run" })).map((stage) => stage.id)).toEqual(["inspect", "release", "plan", "restore", "read", "delete"]);
  });
});
