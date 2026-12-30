// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { AzureDirectUpdateJob, AzureInstallationResources } from "./api";
import { diagramModel, networkText, resourceGroups } from "./azure-resources";
import { resources, rollout, stageLog, updateJob } from "../tests/browser/azure-update-fixture";

const data = resources() as unknown as AzureInstallationResources;
const installed = { runtime: "aca", release: "0.7.0", workloads: [] };
const model = (job: unknown) => diagramModel(data, job as AzureDirectUpdateJob | null, installed, "en");
const states = (job: unknown) => Object.fromEntries(model(job).apps.map((node) => [node.key, node.state]));

const APPS_DONE = ["core-control-plane", "operator-service", "console-v1"].map((id) => rollout(id, "done"));

describe("diagram of an installation", () => {
  it("shows the apps, the database, and what a private endpoint connects", () => {
    const { apps, linked, others } = model(null);
    expect(apps.map((node) => [node.title, node.name, node.version])).toEqual([
      ["Console", "fdai-ca-web-prd", "0.7.0"],
      ["Operator", "fdai-ca-ops-prd", "0.7.0"],
      ["Core", "fdai-ca-core-prd", "0.7.0"],
      ["Database", "fdai-ca-pg-prd", ""],
    ]);
    expect(linked.map((node) => node.name)).toEqual(["fdaiprdcr", "fdai-kv-prd", "fdai-oai-prd", "fdaiprdsa"]);
    expect(others.map((node) => node.name)).toEqual(["fdai-log-prd", "logic-fdai-mail"]);
  });

  it("follows the check, the rollout, and the end", () => {
    expect(states(updateJob())).toMatchObject({ "console-v1": "change", "operator-service": "change", "core-control-plane": "change" });
    const running = updateJob({ dry_run: false, phase: "running", rollouts: [rollout("core-control-plane", "done"), rollout("operator-service", "rolling")] });
    expect(states(running)).toMatchObject({ "console-v1": "waiting", "operator-service": "rolling", "core-control-plane": "done" });
    expect(states(updateJob({ dry_run: false }))).toMatchObject({ "console-v1": "done", "core-control-plane": "done" });
  });

  it("does not promise a change after a failed update", () => {
    const failed = updateJob({ dry_run: false, phase: "failed", rollouts: [rollout("core-control-plane", "restored")] });
    expect(states(failed)).toMatchObject({ "core-control-plane": "restored", "console-v1": "unchanged", "operator-service": "unchanged" });
    expect(model(failed).apps[0]!.target).toBe("");
  });

  it("never says that a chosen app stays, from the first second to the end", () => {
    const early = { plan_items: [], resolved_version: null, requested_version: "0.7.1", stage_log: stageLog("inspect") };
    const live = { dry_run: false, phase: "running" };
    const steps = [
      updateJob({ ...early, phase: "running" }),
      updateJob({ ...early, ...live }),
      ...(["images", "database", "rollout"] as const).map((stage) => updateJob({ ...live, stage_log: stageLog(stage) })),
      updateJob({ ...live, stage_log: stageLog("verify"), rollouts: APPS_DONE }),
      updateJob({ dry_run: false, stage_log: stageLog("verify", "done"), rollouts: APPS_DONE }),
    ];
    expect(steps.map((job) => model(job).apps[0]!.state)).toEqual(["checking", "waiting", "waiting", "waiting", "waiting", "done", "done"]);
    for (const job of steps) {
      expect(model(job).apps[0]).toMatchObject({ version: "0.7.0", target: "0.7.1" });
      expect(Object.values(states(job))).not.toContain("same");
    }
    expect(states(updateJob({ ...early, dry_run: false, phase: "failed" }))).toMatchObject({ "console-v1": "unchanged", database: "unchanged" });
  });

  it("leaves apps alone that were not chosen, and names those that need nothing", () => {
    const one = updateJob({ dry_run: false, phase: "running", plan_items: [], components: ["console-v1"], stage_log: stageLog("inspect") });
    expect(states(one)).toMatchObject({ "console-v1": "waiting", "operator-service": "same", "core-control-plane": "same" });
    const job = updateJob({ dry_run: false, rollouts: APPS_DONE });
    job.plan_items[0]!.status = "UP-TO-DATE";
    expect(states(job)).toMatchObject({ [job.plan_items[0]!.component]: "current", [job.plan_items[1]!.component]: "done" });
  });

  it("follows a service that the plan connects", () => {
    const mail = (job: unknown) => model(job).others.find((node) => node.name === "logic-fdai-mail")!.state;
    const live = { dry_run: false, phase: "running", planned_services: ["mail"] };
    expect(mail(updateJob({ ...live, stage_log: stageLog("rollout") }))).toBe("settings");
    expect(mail(updateJob({ ...live, stage_log: stageLog("settings") }))).toBe("rolling");
    expect(mail(updateJob({ ...live, phase: "ready", stage_log: stageLog("verify", "done") }))).toBe("done");
    expect(mail(updateJob({ ...live, phase: "failed", stage_log: stageLog("rollout", "failed") }))).toBe("unchanged");
    expect(mail(updateJob({ ...live, phase: "failed", stage_log: stageLog("settings", "failed") }))).toBe("unsure");
  });

  it("still names the apps when Azure gives no details", () => {
    const { apps, linked, others } = diagramModel(null, null, installed, "ko");
    expect(apps.map((node) => node.title)).toEqual(["Console", "Operator", "Core"]);
    expect([linked, others]).toEqual([[], []]);
  });

  it("counts every resource once and names the way out", () => {
    const groups = resourceGroups(data, "en");
    // A network card belongs to its private endpoint, so it is not a resource of its own here.
    expect(groups.reduce((sum, group) => sum + group.count, 0)).toBe(data.resources.length - 1);
    expect(networkText(data, "ko")).toBe("비공개 · 방화벽 경유 (UDR)");
    expect(networkText(null, "ko")).toBe("");
  });
});
