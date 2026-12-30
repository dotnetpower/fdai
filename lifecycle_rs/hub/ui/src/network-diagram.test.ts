// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { createContext, runInContext } from "node:vm";
import { describe, expect, it } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "../../../..");
const SOURCE = readFileSync(resolve(REPO_ROOT, "lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui/network-diagram.js"), "utf8");
const ICON_DIR = resolve(REPO_ROOT, "tools/architecture-diagrams/assets");

interface Diagram {
  networkDiagramSvg(wl: unknown, options?: Record<string, unknown>): string;
  icons: Record<string, string>;
  ownIcons: Record<string, string>;
}
const sandbox: Record<string, unknown> = {};
runInContext(SOURCE, createContext(sandbox));
const { networkDiagramSvg, icons, ownIcons } = sandbox.__fdaiNetworkDiagram as Diagram;

const HUB = "/subscriptions/00000000-0000-0000-0000-000000000009/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub";
const plan = (over: Record<string, unknown> = {}) => ({
  stage: "pre-deploy", install_target: "console", runtime_platform: "container-apps", database_placement: "postgres-container",
  region: "koreacentral", resource_group: "rg-spoke", network_access_mode: "private-backends", console_ingress: "internal",
  egress: { mode: "udr", hub_vnet_id: HUB, next_hop_ip: "10.0.0.4" },
  resource_names: { ca_console: "ca-web", ca_operator: "ca-ops", ca_core: "ca-core", ca_postgres: "ca-pg", acr: "acrtest", key_vault: "kv-test" },
  edition: "lite-observe-alert", read_access: { observe_scope: "management-group", observe_management_group: null, observe_resource_groups: [] },
  subnet_plan: {
    vnet_enabled: true, vnet_name: "vnet-spoke", vnet_cidr: "10.20.0.0/24",
    subnets: [{ key: "subnet_aca", name: "snet-app", cidr: "10.20.0.0/26" }, { key: "subnet_pe", name: "snet-pe", cidr: "10.20.0.64/26" }],
  },
  private_endpoints: [{
    key: "pe_acr", kind: "private-endpoint", pe_name: "pep-acr", target_resource: "acrtest", ports: "TCP 443", ip_count: 2,
    dns_zone: "privatelink.azurecr.io", public_access_disabled: true,
  }, {
    key: "pe_key_vault", kind: "private-endpoint", pe_name: "pep-kv", target_resource: "kv-test", ports: "TCP 443", ip_count: 1,
    dns_zone: "privatelink.vaultcore.azure.net", public_access_disabled: true,
  }],
  rules: [
    { id: "runtime-entra-oidc", direction: "outbound", lifecycle: "always-on", fqdns: ["login.example.com"] },
    { id: "deploy-host-release-hub", direction: "outbound", lifecycle: "deploy-only", fqdns: ["release.example.com"] },
    { id: "deploy-host-arm", direction: "outbound", lifecycle: "deploy-only", fqdns: ["deploy-only.example.com"] },
  ],
  ...over,
});
/** The x position of the first text that contains `value`. */
const xOf = (svg: string, value: string) => Number(new RegExp(`<text x="([\\d.]+)"[^>]*>(?:<title>[^<]*</title>)?[^<]*${value}`).exec(svg)?.[1]);

describe("Network architecture diagram", () => {
  it("uses unchanged copies of the locked official icons", () => {
    expect(Object.keys(icons).length).toBeGreaterThan(10);
    for (const [name, svg] of Object.entries(icons)) {
      const file = ["azure", "kubernetes", "brands"].map(dir => resolve(ICON_DIR, dir, `${name}.svg`)).find(existsSync);
      expect(svg, name).toBe(readFileSync(file ?? name, "utf8").trim());
    }
  });

  it("runs from the operator on the left through the hub to the internet on the right", () => {
    const svg = networkDiagramSvg(plan(), { nextHop: { kind: "firewall", name: "afw" } });
    const order = ["Operator browser", "Console web", "Private Endpoint", "Container Registry", "Azure Firewall", "Microsoft Entra ID"].map(v => xOf(svg, v));
    expect(order.every(Number.isFinite)).toBe(true);
    expect([...order].sort((a, b) => a - b)).toEqual(order);
    expect(svg).toContain("0.0.0.0/0 → 10.0.0.4");
    expect(svg).toContain("Hub vnet-hub");
    // Hosts that only the deployment computer needs are not part of the running system.
    expect(svg).not.toContain("deploy-only.example.com");
  });

  it("names Azure Firewall only when Azure reports one, and any other firewall by its kind", () => {
    const has = (svg: string, icon: string) => svg.includes(encodeURIComponent(icon));
    const azure = networkDiagramSvg(plan(), { nextHop: { kind: "firewall", name: "afw" } });
    expect(has(azure, icons.firewall!)).toBe(true);
    expect(has(azure, ownIcons["any-firewall"]!)).toBe(false);
    for (const nextHop of [{ kind: "load_balancer", name: "lb" }, undefined]) {
      const other = networkDiagramSvg(plan(), { nextHop });
      expect(other).toContain(">Firewall<");
      expect(other).not.toContain("Azure Firewall");
      expect(has(other, ownIcons["any-firewall"]!)).toBe(true);
      expect(has(other, icons.firewall!)).toBe(false);
    }
  });

  it("shows a public IP only where the plan creates one", () => {
    const udr = networkDiagramSvg(plan());
    expect(udr).toContain("Internal load balancer");
    expect(udr).not.toMatch(/One public IP|Public IP, TCP 443|Public IP managed/);
    const nat = networkDiagramSvg(plan({ egress: { mode: "nat" } }));
    expect(nat).toContain("NAT Gateway");
    expect(nat).toContain("One public IP");
    expect(nat).not.toMatch(/Route table|Public IP, TCP 443/);
    const open = networkDiagramSvg(plan({ console_ingress: "public", egress: { mode: "default" }, private_endpoints: [] }));
    expect(open).toContain("Public load balancer");
    expect(open).toContain("Azure default outbound");
    expect(open).toContain("Public endpoint");
  });

  it("opens Key Vault through a private endpoint, or through its public endpoint in public mode", () => {
    const closed = networkDiagramSvg(plan());
    expect(closed).toContain(">pep-kv<");
    expect(closed).toContain("privatelink.vaultcore.azure.net");
    expect(closed).toContain("App secrets · Public access off");
    const open = networkDiagramSvg(plan({ network_access_mode: "public", console_ingress: "public", egress: { mode: "default" }, private_endpoints: [] }));
    expect(open).toContain(">kv-test<");
    expect(open).toContain("Public endpoint, RBAC");
    expect(open).not.toContain("privatelink");
  });

  it("separates the read scope of setup from the monitoring scope and from changes", () => {
    const scope = (observe_scope: string, more = {}) => networkDiagramSvg(plan({ read_access: { observe_scope, ...more } }));
    for (const [svg, value] of [
      [scope("management-group"), "Default: root management group"],
      [scope("management-group", { observe_management_group: "mg-a" }), "MG mg-a"],
      [scope("subscription"), "Installation subscription only"],
      [scope("rg"), "FDAI resource group only"],
      [scope("rg", { observe_resource_groups: ["rg-a", "rg-b"] }), "2 RGs: rg-a, rg-b"],
      [scope("selected", { observe_targets: ["id-a", "id-b", "id-c/rg-a"] }), "2 selected subscriptions · 1 resource group"],
    ]) {
      expect(svg).toContain(`>${value}<`);
      expect(svg).toMatch(/① Read access.*② Monitoring scope.*③ Action scope: none/);
    }
    expect(networkDiagramSvg(plan({ edition: "standard-sre" }))).toContain("③ Action scope: separate");
    const ko = networkDiagramSvg(plan(), { isKo: true });
    expect(ko).toMatch(/① 읽기 권한 \(설치 때\).*기본값: 루트 관리 그룹.*② 관제 범위 \(콘솔 설정\).*③ 조치 범위: 없음/);
    expect(ko).not.toContain("관측 범위");
  });

  it("names the edition and shows the managed identities and the setup-only path", () => {
    const svg = networkDiagramSvg(plan());
    expect(svg).toContain("Lite · ACA · private-backends · koreacentral · Plan");
    expect(svg.match(/Key Vault: own secrets/g)).toHaveLength(3);
    expect(svg).toContain("Reader pool (max. 20)");
    expect(svg.match(/>NSG</g)).toHaveLength(2);
    expect(svg).toMatch(/Setup and upgrades only \(deploy host\).*release\.example\.com/);
    // The console calls neither the Lifecycle Hub nor, while it runs, the Release Hub.
    expect(svg).not.toContain("Lifecycle Hub");
    expect(svg.match(/>Release Hub</g)).toHaveLength(1);
    const aks = networkDiagramSvg(plan({ runtime_platform: "aks", private_endpoints: [{ key: "aks_private_api", kind: "private-cluster", dns_zone: "privatelink.koreacentral.azmk8s.io" }] }));
    expect(aks).toMatch(/Azure Kubernetes Service.*Private API/);
    const hub = networkDiagramSvg(plan({ install_target: "lifecycle-hub", rules: [] }));
    expect(hub).not.toMatch(/Read access|Managed identities|Setup and upgrades/);
  });

  it("escapes names and uses no inline style, which the page policy blocks", () => {
    const svg = networkDiagramSvg(plan({ resource_group: '<img src=x onerror="1">' }));
    expect(svg).not.toContain("<img");
    expect(svg).not.toMatch(/ style="|<style|<script/);
    expect(networkDiagramSvg(null)).toBe("");
  });
});
