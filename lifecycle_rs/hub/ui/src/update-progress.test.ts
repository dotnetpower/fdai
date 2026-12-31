// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { AzureDirectUpdateJob } from "./api";
import {
  activityText, blockedAddresses, blockedRequestText, currentStage, durationText, secondsLeft, showsJob, slowRolloutText, stageRows,
  stateAfterFailure, timeLeftText, versionKo,
} from "./update-progress";

const T0 = Date.parse("2026-12-29T00:00:00Z");
const at = (seconds: number) => new Date(T0 + seconds * 1000).toISOString();
const job = (over: Partial<AzureDirectUpdateJob>) => ({
  phase: "running", dry_run: false, stage: "rollout", resource_group: "rg-demo", message: "", logs: [], ...over,
}) as unknown as AzureDirectUpdateJob;
const lines = (...messages: string[]) => messages.map((message, index) => ({ seq: index + 1, stream: "stderr", message }));

describe("stages of an update", () => {
  it("counts the running stage with the clock of the Hub", () => {
    const rows = stageRows(job({ stage_log: [
      { id: "inspect", state: "done", started_at: at(0), finished_at: at(13) },
      { id: "release", state: "running", started_at: at(13) },
    ] }), T0 + 15_000);
    expect(rows.map((row) => row.state)).toEqual(["done", "now", "wait", "wait", "wait", "wait", "wait", "wait"]);
    expect([rows[0]!.seconds, rows[1]!.seconds, rows[2]!.seconds]).toEqual([13, 2, null]);
    expect(secondsLeft(rows)).toBe(1 + 98 + 90 + 60 + 125 + 10 + 12);
  });

  it("never counts below zero when a stage is slower than usual", () => {
    const rows = stageRows(job({ stage_log: [{ id: "verify", state: "running", started_at: at(0) }] }), T0 + 900_000);
    expect(secondsLeft(rows)).toBe(0);
    expect(timeLeftText(rows, "ko")).toBe("거의 끝났습니다");
  });

  it("says that the running app keeps working when Azure needs long for the new one", () => {
    const rolloutAfter = (seconds: number) => stageRows(job({ stage_log: [{ id: "rollout", state: "running", started_at: at(0) }] }), T0 + seconds * 1000);
    expect(slowRolloutText(rolloutAfter(250), "ko")).toBeNull();
    expect(timeLeftText(rolloutAfter(251), "ko")).toBe("평소보다 오래 걸립니다");
    expect(slowRolloutText(rolloutAfter(251), "ko")).toContain("지금 앱은 계속 작동합니다");
  });

  it("shows only the three stages of a check, all done when it is ready", () => {
    const rows = stageRows(job({ dry_run: true, phase: "ready", stage_log: [{ id: "plan", state: "done", started_at: at(0), finished_at: at(9) }] }), T0);
    expect(rows.map((row) => [row.id, row.state])).toEqual([["inspect", "done"], ["release", "done"], ["plan", "done"]]);
  });

  it("understands a Hub that does not send the stages", () => {
    expect(currentStage(stageRows(job({ stage: "migrate" }), T0)).id).toBe("database");
    expect(currentStage(stageRows(job({ stage: "something-new" }), T0)).id).toBe("inspect");
  });

  it("does not call a stage done that the run left out", () => {
    const rows = stageRows(job({ stage_log: [
      { id: "database", state: "skipped", started_at: at(0), finished_at: at(0) },
      { id: "rollout", state: "running", started_at: at(0) },
    ] }), T0 + 2_000);
    expect(rows.filter((row) => row.skipped).map((row) => row.id)).toEqual(["database"]);
  });

  it("marks the stage that failed", () => {
    const rows = stageRows(job({ phase: "failed", stage_log: [{ id: "images", state: "failed", started_at: at(0), finished_at: at(4) }] }), T0 + 99_000);
    expect(currentStage(rows)).toMatchObject({ id: "images", state: "failed", seconds: 4 });
    expect(rows.at(-1)!.state).toBe("wait");
  });

  it("writes durations and versions the way people say them", () => {
    expect([durationText(9, "ko"), durationText(60, "ko"), durationText(98, "ko"), durationText(725, "en")]).toEqual(["9초", "1분", "1분 38초", "12 min"]);
    expect([versionKo("0.7.0"), versionKo("0.7.1"), versionKo("0.7.3"), versionKo("0.7.8")]).toEqual(["v0.7.0으로", "v0.7.1로", "v0.7.3으로", "v0.7.8로"]);
  });

  it("says what runs now from the newest known line", () => {
    const text = activityText(job({ logs: lines("Rolling out operator-service (ca-ops) -> x...", "a line that nobody knows") }), "ko");
    expect(text).toBe("Operator 교체 중");
    expect(activityText(job({ logs: lines("nothing known") }), "ko")).toBe("");
  });
});

describe("a run that did not finish", () => {
  const rollout = (component: string, state: string) => ({ component, workload: "w", state, started_at: at(0) });
  const failed = (id: string, over: Partial<AzureDirectUpdateJob> = {}) =>
    job({ phase: "failed", stage_log: [{ id, state: "failed", started_at: at(0), finished_at: at(1) }], ...over } as Partial<AzureDirectUpdateJob>);

  it("says what the installation looks like now", () => {
    expect(stateAfterFailure(failed("plan"), "ko")).toContain("아무것도 바뀌지 않았습니다");
    expect(stateAfterFailure(failed("images"), "ko")).toContain("앱과 데이터베이스는 바뀌지 않았습니다");
    expect(stateAfterFailure(failed("database"), "ko")).toContain("이전 버전 그대로");
    const back = [rollout("core-control-plane", "restored"), rollout("operator-service", "restored")];
    expect(stateAfterFailure(failed("rollout", { rollouts: back } as Partial<AzureDirectUpdateJob>), "ko")).toContain("다시 실행 중인 앱: Core, Operator.");
    // A failed restore is the most important fact, even when others were restored.
    const mixed = [...back, rollout("console-v1", "restore_failed")];
    expect(stateAfterFailure(failed("rollout", { rollouts: mixed } as Partial<AzureDirectUpdateJob>), "en")).toContain("Could not be brought back to the earlier version: Console.");
  });

  it.each([
    ["curl: (28) Failed to connect to hub.msfdai.com port 443 after 10000 ms", "hub.msfdai.com", false],
    ["curl: (6) Could not resolve host: hub.msfdai.com", "hub.msfdai.com", false],
    ["HTTPSConnectionPool(host='management.azure.com', port=443): Max retries exceeded", "management.azure.com", false],
    ["revision x: Failed to pull image: dial tcp: lookup demo.azurecr.io: no such host", "demo.azurecr.io", true],
    ["ERROR: Azure Container Apps could not pull the image, most likely because it failed to connect to login.microsoftonline.com through the firewall 10.0.0.4. Allow TCP 443 to this address from the FDAI network.", "login.microsoftonline.com", true],
    ["Failed to resolve 'login.microsoftonline.com'", "login.microsoftonline.com", false],
  ])("finds the address in %s", (message, host, fromAzure) => {
    expect(blockedAddresses(job({ phase: "failed", logs: lines(message, message) }))).toMatchObject([{ host, fromAzure }]);
  });

  it("does not call other failures a blocked address", () => {
    expect(blockedAddresses(job({ phase: "failed", logs: lines("ACA readback timed out for operator-service (ca-ops) after 40 checks"), message: "ERROR: HTTP 409 Conflict" }))).toEqual([]);
    expect(blockedAddresses(job({ phase: "running", logs: lines("Could not resolve host: hub.msfdai.com") }))).toEqual([]);
  });

  it("writes a request that the network team understands without this page", () => {
    const blocked = blockedAddresses(job({ phase: "failed", logs: lines("Failed to pull image: dial tcp: lookup demo.azurecr.io: i/o timeout") }));
    const text = blockedRequestText(blocked, { resourceGroup: "rg-demo", subscription: "Production", nextHop: "10.0.0.4" }, "ko");
    expect(text).toContain("구독: Production");
    expect(text).toContain("- demo.azurecr.io:443 (앱 이미지, 출발지: FDAI가 있는 Azure 네트워크 (경유 10.0.0.4))");
  });
});

describe("which run the page shows", () => {
  const none = { startedHere: false, reviewed: false };
  const ended = job({ phase: "ready", finished_at: at(0) });
  it("keeps a finished run for half an hour, and never in front of the installation of the link", () => {
    expect(showsJob(ended, "", none, T0 + 29 * 60_000)).toBe(true);
    expect(showsJob(ended, "", none, T0 + 31 * 60_000)).toBe(false);
    expect(showsJob(ended, "", { ...none, reviewed: true }, T0 + 31 * 60_000)).toBe(true);
    expect(showsJob(ended, "rg-other", { ...none, reviewed: true }, T0)).toBe(false);
    expect(showsJob(ended, "RG-DEMO", none, T0)).toBe(true);
  });
  it("always shows a running run and one that was started on this page", () => {
    expect(showsJob(job({}), "rg-other", none, T0)).toBe(true);
    expect(showsJob(ended, "rg-other", { startedHere: true, reviewed: false }, T0)).toBe(true);
    expect(showsJob(null, "", none, T0)).toBe(false);
  });
});
