// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { AzureDirectUpdateJob, AzureReturnPoint } from "./api";
import { stagesOf } from "./update-progress";
import { changeHistoryUrl, recordGroups, recordsKeptText, returnCause, returnPointFor, returnTitle, stateAfterReturnFailure } from "./update-return";

const job = (over: Partial<AzureDirectUpdateJob>) => ({ phase: "ready", dry_run: false, message: "", stage_log: [], ...over }) as unknown as AzureDirectUpdateJob;
const back = (mode: "apps" | "data" | "undo", over: Partial<AzureDirectUpdateJob> = {}) => job({ go_back: { snapshot: "s", mode }, ...over });

describe("the way back from an update", () => {
  it("links to the change history only when the running Console has it", () => {
    const url = "https://console.example.com/";
    expect(["0.7.22", "0.7.23", "v0.8.0", "1.0.0", "", undefined].map((version) => changeHistoryUrl(url, version) !== null))
      .toEqual([false, true, true, true, false, false]);
    expect(changeHistoryUrl(url, "0.7.23")).toBe("https://console.example.com/operations/change-history");
    expect(changeHistoryUrl(null, "0.7.23")).toBeNull();
  });

  it("belongs to one installation, in any spelling of its names", () => {
    const points = [{ resource_group: "rg-a", subscription_id: "S1" }, { resource_group: "rg-b", subscription_id: "S1" }] as AzureReturnPoint[];
    expect(returnPointFor(points, "RG-B", "s1")).toBe(points[1]);
    expect(returnPointFor(points, "rg-b", "s2")).toBeNull();
    expect(returnPointFor(points, "", "s1")).toBeNull();
  });

  it("adds up tables by what a person calls them", () => {
    expect(recordGroups({ agent_event: 3, agent_state: 4, audit_log: 9, inventory_change_event_receipt: 2, unknown_table: 1, workflow_binding: 0 }, "ko")).toEqual([
      { name: "운영 이력", count: 9 }, { name: "에이전트 작업", count: 7 }, { name: "리소스와 연결 관계", count: 2 }, { name: "그 밖의 기록", count: 1 },
    ]);
  });

  it("says that the data is unchanged only after counting it", () => {
    const counted = (after: Record<string, number>, removes: { table: string; how: string }[] = []) =>
      recordsKeptText(job({ return_point: { snapshot: "s", records: { before: { a: 1200, b: 5 }, after } }, database: { result: "updated", removes } }), "en");
    expect(recordsKeptText(job({}), "en")).toBe("");
    expect(counted({ a: 1201, b: 5 })).toBe("Unchanged. 1,205 records counted before and after the update");
    expect(counted({ a: 1200, b: 4 })).toContain("Fewer rows afterwards in: b");
    expect(counted({ a: 1200 }, [{ table: "b", how: "drop" }])).toContain("Unchanged");
  });

  it("names the stages, the result and the state of each way", () => {
    expect(stagesOf(back("apps")).map((stage) => stage.id)).toEqual(["rollout"]);
    expect(stagesOf(back("data")).map((stage) => stage.id)).toEqual(["rollout", "database"]);
    expect(stagesOf(back("data", { dry_run: true })).map((stage) => stage.id)).toEqual(["database"]);
    expect(returnTitle(back("data", { dry_run: true, returned: { result: "ok", lost: {} } }), "ko")).toBe("되돌려도 빠지는 기록이 없습니다");
    expect(returnTitle(back("apps", { resolved_version: "0.7.0" }), "en")).toBe("FDAI runs v0.7.0 again");
    const stopped = back("data", { phase: "failed", returned: { result: "blocked", reason: "no_room" }, stage_log: [{ id: "rollout", state: "done", started_at: "" }] });
    expect(returnCause(stopped, "en")).toContain("no room");
    expect(stateAfterReturnFailure(stopped, "en")).toContain("The stored data was not changed");
    expect(stateAfterReturnFailure(back("undo", { phase: "failed" }), "en")).toContain("Nothing was changed");
  });
});
