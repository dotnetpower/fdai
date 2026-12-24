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
}
const sandbox: Record<string, unknown> = {};
runInContext(SOURCE, createContext(sandbox));
const { networkDiagramSvg, icons } = sandbox.__fdaiNetworkDiagram as Diagram;

const HUB = "/subscriptions/00000000-0000-0000-0000-000000000009/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub";
const plan = (over: Record<string, unknown> = {}) => ({
  stage: "pre-deploy", install_target: "console", runtime_platform: "container-apps", database_placement: "postgres-container",
  region: "koreacentral", resource_group: "rg-spoke", network_access_mode: "private-backends", console_ingress: "internal",
  egress: { mode: "udr", hub_vnet_id: HUB, next_hop_ip: "10.0.0.4" },
  resource_names: { ca_console: "ca-web", ca_operator: "ca-ops", ca_core: "ca-core", ca_postgres: "ca-pg", acr: "acrtest" },
  subnet_plan: {
    vnet_enabled: true, vnet_name: "vnet-spoke", vnet_cidr: "10.20.0.0/24",
    subnets: [{ key: "subnet_aca", name: "snet-app", cidr: "10.20.0.0/26" }, { key: "subnet_pe", name: "snet-pe", cidr: "10.20.0.64/26" }],
  },
  private_endpoints: [{
    key: "pe_acr", kind: "private-endpoint", pe_name: "pep-acr", target_resource: "acrtest", ports: "TCP 443", ip_count: 2,
    dns_zone: "privatelink.azurecr.io", public_access_disabled: true,
  }],
  rules: [
    { id: "runtime-entra-oidc", direction: "outbound", lifecycle: "always-on", fqdns: ["login.example.com"] },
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
      const azure = resolve(ICON_DIR, `azure/${name}.svg`);
      const file = existsSync(azure) ? azure : resolve(ICON_DIR, `kubernetes/${name}.svg`);
      expect(svg, name).toBe(readFileSync(file, "utf8").trim());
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

  it("escapes names and uses no inline style, which the page policy blocks", () => {
    const svg = networkDiagramSvg(plan({ resource_group: '<img src=x onerror="1">' }));
    expect(svg).not.toContain("<img");
    expect(svg).not.toMatch(/ style="|<style|<script/);
    expect(networkDiagramSvg(null)).toBe("");
  });
});
