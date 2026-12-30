// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { createContext, runInContext } from "node:vm";
import { describe, expect, it } from "vitest";
import type { AzureDirectUpdateJob, AzureInstallationResources } from "./api";
import { diagramModel, updatePicture } from "./azure-resources";
import { resources, stageLog, updateJob } from "../tests/browser/azure-update-fixture";

const sandbox: Record<string, unknown> = {};
runInContext(readFileSync(resolve(import.meta.dirname, "../../assets/fdai_lifecycle_hub/setup_ui/network-diagram.js"), "utf8"), createContext(sandbox));
const { updateDiagramSvg } = sandbox.__fdaiNetworkDiagram as { updateDiagramSvg(view: unknown, options?: unknown): string };

type Fixture = ReturnType<typeof resources>;
function picture(change: (data: Fixture) => void = () => {}, job: unknown = updateJob(), runtime = "aca") {
  const fixture = resources();
  change(fixture);
  const data = fixture as unknown as AzureInstallationResources;
  const update = job as AzureDirectUpdateJob | null;
  const view = updatePicture(diagramModel(data, update, { runtime, release: "0.7.0", workloads: [] }, "en"), data, update,
    { runtime, group: "rg-fdai-prod", region: "koreacentral" }, "en");
  return updateDiagramSvg(view);
}
const part = (svg: string, key: string) => new RegExp(`<g data-node="${key}" data-state="(\\w+)">.*?(?=<g data-node|$)`).exec(svg) ?? ["", "missing"];

describe("Picture of an update", () => {
  it("marks what the update replaces and leaves the rest quiet", () => {
    const svg = picture();
    expect(part(svg, "console-v1")[1]).toBe("change");
    expect(part(svg, "console-v1")[0]).toContain("0.7.0 → 0.7.1");
    expect(part(svg, "database")[0]).toContain("Structure may change");
    expect(part(svg, "microsoft.logic/workflows/logic-fdai-mail")[1]).toBe("same");
    expect(picture(undefined, null)).not.toContain("Will be replaced");
  });

  it("keeps the mark of the database after its check, unless nothing has to change", () => {
    const checked = (pending: number) => updateJob({ stage_log: stageLog("database", "done"), database: { mode: "check", result: "ok", pending, applied: 0 } });
    expect(part(picture(undefined, checked(1)), "database")[0]).toContain("Structure may change");
    expect(part(picture(undefined, checked(0)), "database")[1]).toBe("same");
  });

  it("marks a service only when the plan changes it", () => {
    expect(part(picture(undefined, updateJob({ planned_services: ["mail"] })), "microsoft.logic/workflows/logic-fdai-mail")[0]).toContain("Settings change");
  });

  it("shows the subnets and the route table, and no firewall without a route", () => {
    const svg = picture();
    for (const text of ["snet-fdai-app", "10.20.0.64/26", "rt-fdai-vnet-prd", "0.0.0.0/0 → 10.0.0.4", "Hub vnet-hub"]) expect(svg).toContain(text);
    const direct = picture((data) => { Object.assign(data.network, { next_hop: null, route_table: null }); });
    expect(direct).not.toContain("Route table");
    expect(direct).not.toContain("Firewall");
  });

  it("says when the network belongs to another resource group", () => {
    expect(picture()).not.toContain("Another resource group");
    expect(picture((data) => { data.network.virtual_network.name = "vnet-shared"; })).toContain("Another resource group");
  });

  it("puts a database server of Azure beside the cluster", () => {
    const x = (svg: string) => Number(/<rect x="(\d+)"/.exec(part(svg, "database")[0]!)![1]);
    const managed = picture((data) => { data.resources.push({ type: "microsoft.dbforpostgresql/flexibleservers", name: "psql-fdai" }); }, updateJob(), "aks");
    expect(managed).toContain("Azure Kubernetes Service");
    expect(x(managed)).toBeGreaterThan(x(picture()));
  });

  it("keeps the end of a long name and never trusts a name", () => {
    const long = `contoso-shared-platform-engineering-${"x".repeat(30)}-kv`;
    const svg = picture((data) => {
      data.network.private_endpoints[0]!.name = long;
      data.network.virtual_network.name = "<script>";
    });
    expect(svg).toContain(`<title>${long}</title>`);
    expect(part(svg, `endpoint/${long}`)[0]).toMatch(/…x*-kv</);
    expect(svg).not.toContain("<script>");
  });
});
