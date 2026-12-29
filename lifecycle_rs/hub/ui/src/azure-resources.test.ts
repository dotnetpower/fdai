import { describe, expect, it } from "vitest";
import type { AzureDirectUpdateJob, AzureInstallationResources } from "./api";
import { diagramModel, networkText, resourceGroups } from "./azure-resources";
import { resources, rollout, updateJob } from "../tests/browser/azure-update-fixture";

const data = resources() as unknown as AzureInstallationResources;
const installed = { runtime: "aca", release: "0.7.0", workloads: [] };
const model = (job: unknown) => diagramModel(data, job as AzureDirectUpdateJob | null, installed, "en");
const states = (job: unknown) => Object.fromEntries(model(job).apps.map((node) => [node.key, node.state]));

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
    expect(states(running)).toMatchObject({ "console-v1": "change", "operator-service": "rolling", "core-control-plane": "done" });
    expect(states(updateJob({ dry_run: false }))).toMatchObject({ "console-v1": "done", "core-control-plane": "done" });
  });

  it("does not promise a change after a failed update", () => {
    const failed = updateJob({ dry_run: false, phase: "failed", rollouts: [rollout("core-control-plane", "restored")] });
    expect(states(failed)).toMatchObject({ "core-control-plane": "restored", "console-v1": "same", "operator-service": "same" });
    expect(model(failed).apps[0]!.target).toBe("");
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
