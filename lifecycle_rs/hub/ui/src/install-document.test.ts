// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { createContext, runInContext } from "node:vm";
import { describe, expect, it } from "vitest";

const SOURCE = readFileSync(resolve(import.meta.dirname, "../../assets/fdai_lifecycle_hub/setup_ui/install-document.js"), "utf8");
interface Rule { fqdns?: string[]; ip_or_cidr?: string }
interface InstallDocument {
  defaultFeatures(wl: unknown): string[];
  selectFeatures(wl: unknown, chosen: string[]): { rules: Array<{ id: string }> };
  requestText(wl: unknown, options: Record<string, unknown>): string;
  documentHtml(wl: unknown, options: Record<string, unknown>): string;
}
const sandbox: Record<string, unknown> = {};
runInContext(SOURCE, createContext(sandbox));
const doc = sandbox.__fdaiInstallDocument as InstallDocument;

const rule = (id: string, over: Record<string, unknown> = {}) => ({
  id, direction: "outbound", source_group: "runtime-outbound", target_resource: id, purpose: `purpose of ${id}`, purpose_ko: `${id} 이유`,
  fqdns: [], protocol_ports: "TCP 443", lifecycle: "always-on", phases: ["install", "operate", "update"], ...over,
});
const feature = (id: string, over: Record<string, unknown> = {}) => ({
  id, rule: `feature-${id}`, group: "messages", name: `Name ${id}`, name_ko: `이름 ${id}`, purpose: "", purpose_ko: "", default_on: false,
  own_address: "", own_address_ko: "", alternative: "", alternative_ko: "", inbound: "", inbound_ko: "", ...over,
});
const plan = (over: Record<string, unknown> = {}) => ({
  install_target: "console", runtime_platform: "container-apps", region: "koreacentral", resource_group: "rg-spoke",
  network_access_mode: "private-backends", console_ingress: "internal", egress: { mode: "udr", hub_vnet_id: "/x/vnet-hub", next_hop_ip: "10.0.0.4" },
  subnet_plan: { vnet_enabled: true, vnet_name: "vnet-spoke", vnet_cidr: "10.20.0.0/24", subnets: [{ key: "subnet_aca", name: "snet-app", cidr: "10.20.0.0/26" }] },
  private_endpoints: [], dns_notes: [], read_access: {},
  rules: [
    rule("runtime-entra", { fqdns: ["login.example.com"] }),
    rule("spoke-egress-channels", { fqdns: ["login.example.com", "tested.example.com"] }),
    rule("deploy-host-tools", { source_group: "deploy-host", fqdns: ["tools.example.com"], phases: ["install", "update"] }),
    rule("browser-sign-in", { source_group: "browser", fqdns: ["*.sign-in.example.com"] }),
    rule("feature-chat", { feature: "chat", fqdns: ["chat.example.com"], lifecycle: "optional", phases: ["operate"] }),
    rule("feature-shared", { feature: "shared", fqdns: ["login.example.com"], lifecycle: "optional", phases: ["operate"] }),
    rule("feature-own", { feature: "own", lifecycle: "optional", phases: ["operate"] }),
    rule("feature-lists", { feature: "lists", fqdns: ["lists.example.com"], lifecycle: "optional", phases: ["operate"] }),
    rule("special", { fqdns: ["special.example.com"], lifecycle: "optional" }),
    rule("inside", { direction: "internal", source: "app", fqdns: ["db.internal"] }),
  ],
  features: [
    feature("chat", { inbound: "The service calls the Console." }), feature("shared"),
    feature("own", { own_address: "Your server" }), feature("lists", { default_on: true }),
  ],
  feature_groups: [{ id: "messages", name: "Messages", name_ko: "메시지" }],
  ...over,
});
const options = (over: Record<string, unknown> = {}) => ({
  destinations: (r: Rule) => (r.fqdns || []).map(host => [host, ""]), ...over,
});
const lines = (text: string, host: string) => text.split("\n").filter(line => line.includes(`- ${host} `));

describe("Network document before the installation", () => {
  it("puts only the chosen features into the request", () => {
    expect(doc.defaultFeatures(plan())).toEqual(["lists"]);
    const standard = doc.requestText(plan(), options());
    expect(standard).toContain("lists.example.com");
    expect(standard).not.toContain("chat.example.com");
    const chosen = doc.requestText(plan(), options({ features: ["chat"] }));
    expect(chosen).toContain("chat.example.com");
    expect(chosen).not.toContain("lists.example.com");
    expect(doc.selectFeatures(plan(), ["chat"]).rules.map(r => r.id).filter(id => id.startsWith("feature-"))).toEqual(["feature-chat"]);
  });

  it("names every address once for each source and says when it is needed", () => {
    const text = doc.requestText(plan(), options({ features: ["shared", "own"] }));
    expect(lines(text, "login.example.com")).toEqual(["   - login.example.com  (purpose of runtime-entra, purpose of feature-shared; install · operation · update)"]);
    expect(lines(text, "tested.example.com")).toHaveLength(1);
    expect(lines(text, "tools.example.com")[0]).toContain("install · update");
    expect(text).toContain("(Name own)");
    expect(text).not.toContain("special.example.com");
    expect(text).not.toContain("db.internal");
  });

  it("asks for the way from the user computers to the Console before its address exists", () => {
    const text = doc.requestText(plan(), options({ isKo: true }));
    expect(text).toContain("출발지: 사용자 PC와 VPN 대역 (대역을 적어 주세요)");
    expect(lines(text, "FDAI VNet 10.20.0.0/24")).toHaveLength(1);
    expect(text).toContain("koreacentral.azurecontainerapps.io 조회를 허브 VNet의 DNS");
    // A public Console needs no route, and its name is known only as a wildcard.
    const open = doc.requestText(plan({ console_ingress: "public", network_access_mode: "public", egress: {}, subnet_plan: {} }), options());
    expect(lines(open, "*.koreacentral.azurecontainerapps.io")).toHaveLength(1);
    expect(open).not.toContain("DNS");
  });

  it("says that the range is missing instead of naming a wrong one", () => {
    const wl = plan({ subnet_plan: { vnet_enabled: true, vnet_name: "vnet-spoke", vnet_cidr: "auto /24 (selected at deploy)", subnets: [] } });
    expect(doc.requestText(wl, options())).toContain("Range of the FDAI VNet: not set yet");
    expect(doc.documentHtml(wl, options())).toContain('class="warn"');
    expect(doc.documentHtml(plan(), options())).not.toContain('class="warn"');
  });

  it("writes one file that needs nothing from outside and escapes every value", () => {
    const html = doc.documentHtml(plan({ resource_group: "rg<script>" }), options({
      isKo: true, features: ["chat"], diagram: "<svg><title>picture</title></svg>", resources: [{ key: "acr", label: "Registry", label_ko: "레지스트리", name: "acr\"1" }],
    }));
    expect(html).toContain("rg&lt;script&gt;");
    expect(html).toContain("acr&quot;1");
    expect(html).toContain("<title>picture</title>");
    expect(html).not.toMatch(/<(script|link|img)\b/);
    for (const title of ["아키텍처와 네트워크", "서브넷과 경로", "열어야 할 연결", "사용자 PC에서 콘솔 열기", "방화벽 담당자에게 보낼 요청문", "VNet 안의 통신", "만들어질 Azure 자원", "필요한 권한", "이번 요청에 넣지 않은 연결", "요청이 처리된 뒤 확인"]) {
      expect(html, title).toContain(`. ${title}</h2>`);
    }
    // A chosen feature says who calls the Console, and the others stay visible for later.
    expect(html).toContain("The service calls the Console.");
    expect(html).toContain("lists.example.com");
    expect(html).not.toMatch(/undefined|\[object|NaN/);
  });
});
