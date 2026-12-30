// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { layoutArchitecturePathComponents } from "./architecture-network-path-layout";
import type { InventoryLink, InventoryResource } from "./architecture-map.model";
import {
  ARCHITECTURE_TOPOLOGY_HIT_TARGET_SIZE,
  ARCHITECTURE_TOPOLOGY_NODE_WIDTH,
} from "./architecture-topology-dimensions";

function component(suffix: string): InventoryResource[] {
  return [
    { id: `disk-${suffix}`, type: "disk", name: `Disk ${suffix}`, status: "healthy" },
    { id: `vm-${suffix}`, type: "compute.vm", name: `VM ${suffix}`, status: "healthy" },
    { id: `nic-${suffix}`, type: "network.interface", name: `NIC ${suffix}`, status: "healthy" },
    { id: `nsg-${suffix}`, type: "network.nsg", name: `NSG ${suffix}`, status: "healthy" },
    { id: `pip-${suffix}`, type: "network.public-ip", name: `PIP ${suffix}`, status: "healthy" },
  ];
}

function links(suffix: string): InventoryLink[] {
  return [
    { source: `nic-${suffix}`, target: `pip-${suffix}`, type: "attached_to" },
    { source: `nic-${suffix}`, target: `nsg-${suffix}`, type: "attached_to" },
    { source: `vm-${suffix}`, target: `nic-${suffix}`, type: "attached_to" },
    { source: `vm-${suffix}`, target: `disk-${suffix}`, type: "attached_to" },
  ];
}

describe("architecture path lane layout", () => {
  it("places ingress nearest, storage farthest, and keeps components in separate lanes", () => {
    const layout = layoutArchitecturePathComponents(
      [...component("a"), ...component("b")],
      [...links("a"), ...links("b")],
    );
    const byId = new Map(layout.placements.map((placement) => [placement.resource.id, placement]));

    expect(layout.componentCount).toBe(2);
    expect(byId.get("pip-a")!.y).toBeLessThan(byId.get("nsg-a")!.y);
    expect(byId.get("nsg-a")!.y).toBeLessThan(byId.get("nic-a")!.y);
    expect(byId.get("nic-a")!.y).toBeLessThan(byId.get("vm-a")!.y);
    expect(byId.get("vm-a")!.y).toBeLessThan(byId.get("disk-a")!.y);
    expect(byId.get("pip-a")!.x).toBeLessThan(byId.get("pip-b")!.x);
    expect(byId.get("pip-b")!.x - byId.get("pip-a")!.x)
      .toBeGreaterThan(ARCHITECTURE_TOPOLOGY_NODE_WIDTH * 1.25);
    expect(byId.get("vm-a")!.renderScale).toBe(1.2);
    expect(byId.get("nic-a")!.renderScale).toBe(1);
    for (const [index, first] of layout.placements.entries()) {
      for (const second of layout.placements.slice(index + 1)) {
        const targetsOverlap =
          Math.abs(first.x - second.x) < ARCHITECTURE_TOPOLOGY_HIT_TARGET_SIZE
          && Math.abs(first.y - second.y) < ARCHITECTURE_TOPOLOGY_HIT_TARGET_SIZE;
        expect(targetsOverlap, `${first.resource.id} overlaps ${second.resource.id}`).toBe(false);
      }
    }
  });
});
