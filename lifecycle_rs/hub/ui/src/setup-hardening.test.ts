// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { runInNewContext } from "node:vm";
import { describe, expect, it } from "vitest";
import { formatTimestamp } from "./format";

const REPO_ROOT = resolve(import.meta.dirname, "../../../..");
const SETUP_JS = readFileSync(
  resolve(REPO_ROOT, "lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui/setup.js"),
  "utf8",
);
const SETUP_HTML = readFileSync(
  resolve(REPO_ROOT, "lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui/index.html"),
  "utf8",
);
const SETUP_CSS = readFileSync(
  resolve(REPO_ROOT, "lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui/setup.css"),
  "utf8",
);
const DEPLOY_TSX = readFileSync(resolve(import.meta.dirname, "routes/deploy.tsx"), "utf8");
const WIZARD_LINK_TSX = readFileSync(resolve(import.meta.dirname, "components/setup-wizard-link.tsx"), "utf8");
const INSTALLATIONS_TSX = readFileSync(resolve(import.meta.dirname, "routes/installations.tsx"), "utf8");
const MODAL_TSX = readFileSync(resolve(import.meta.dirname, "components/setup-wizard-modal.tsx"), "utf8");

interface Sheet { name: string; headers: string[]; widths: number[]; rows: string[][] }

interface SetupHelpers {
  vnetCidrErrorKey(raw: string): string;
  overlappingRange(raw: string, used: { cidr: string; vnet: string }[]): { cidr: string; vnet: string } | undefined;
  freeRangeAfter(raw: string, used: { cidr: string; vnet: string }[]): string;
  wlCsvEscape(value: unknown): string;
  wlTsvEscape(value: unknown): string;
  whitelistExportSheets(wl: unknown, isKo: boolean): Sheet[];
  sheetHtml(sheet: unknown): string;
  buildXlsx(sheets: unknown[]): Uint8Array;
  logRowChange(shown: number[], entries: { seq: number }[]): { drop: number; add: { seq: number }[] };
  withPageLogs(entries: { seq: number; level: string }[], pageLogs: { seq: number; level: string }[], level: string): { seq: number }[];
  bootstrapErrorMessage(code: unknown, lang: string): string | null;
  failureCategoryHint(category: unknown, lang: string): string | null;
  describeStopSummary(summary: unknown, lang: string): {
    stage: string; resources: string[]; resourceGroup: string; guidance: string; waitSecs: number;
  } | null;
  describeExecutionNotes(notes: unknown, lang: string): string[];
  firewallWait(logs: { stage: string; message: string }[]): { hosts: string[]; range: string; hop: string; left: number } | null;
  orphanDeploymentState(status: unknown): { stillRunning: boolean; locked: boolean; canKill: boolean };
  bindExecutionView(bind: unknown, lang: string): { status: string; phase: string; label: string; meta: string; errorCode: string } | null;
  egressInputError(networkMode: string, egress: Record<string, string>): string;
  observeInputError(observe: Record<string, string>): string;
  shortenResourceName(name: string, maxLen: number, hyphens: boolean): string;
  onlyHubCandidate(vnets: unknown[], nextHopIp: string, truncated: boolean): { id: string } | null;
  networkTestView(test: unknown): {
    visible: boolean; running: boolean; passed: boolean; canRun: boolean; recommended: boolean; needsAck: boolean; labelKey: string; phase: string; checks: unknown[]; vnetCidr: string; evidence: unknown[];
  };
  networkTestReport(net: unknown, lang: string): string;
  withTestedVnetRange(wl: unknown, vnetCidr: string): { subnet_plan: { vnet_cidr: string } };
  privateAccess(message: unknown): boolean;
  consoleAccessView(check: unknown, browser: string): { state: string; problems: string[]; needed: string[]; rest: string[] };
  consoleAccessSteps(check: unknown, browser: string, lang: string): { label: string; state: string; text: string }[];
  consoleAccessGuide(id: string, check: unknown, profile: unknown, lang: string): { title: string; code: string; points: string[]; command?: string };
  consoleAccessRequest(check: unknown, browser: string, lang: string, name?: string): string;
  networkTestSteps(progress: unknown): { id: string; state: string }[];
  failureTitle(category: unknown, lang: string): string;
  withButtonName(value: unknown, button: string, lang: string): string;
  formatDurationSeconds(totalSecs: number): string;
  formatIsoHms(iso: unknown): string;
  formatElapsedBetween(startedIso: unknown, finishedIso: unknown, nowMs?: number): string;
}

/** Evaluate the real setup.js bundle (no DOM) and return its pure helpers. */
function loadSetupHelpers(): SetupHelpers {
  const sandbox: { window: { __fdaiMountSetupWizard?: { helpers: SetupHelpers } }; TextEncoder: typeof TextEncoder } = { window: {}, TextEncoder };
  runInNewContext(SETUP_JS, sandbox);
  const helpers = sandbox.window.__fdaiMountSetupWizard?.helpers;
  if (!helpers) throw new Error("setup.js did not register its helpers");
  return helpers;
}

describe("Network whitelist export", () => {
  const { whitelistExportSheets, sheetHtml, buildXlsx } = loadSetupHelpers();
  const rule = (over: Record<string, unknown>) => ({
    direction: "outbound", source: "ACA subnet", target_resource: "target", purpose: "Purpose", fqdns: [], ip_or_cidr: "Microsoft Cloud IPs",
    service_tag: "Internet", protocol_ports: "TCP 443", lifecycle: "always-on", notes: "Note", ...over,
  });
  const whitelist = {
    resource_group: "rg-test", region: "koreacentral", network_access_mode: "private-backends",
    rules: [
      rule({ lifecycle: "optional", fqdns: ["<account>.openai.azure.com"] }),
      rule({ fqdns: ["login.example.com", "graph.example.com"] }),
      rule({
        direction: "inbound", fqdns: ["ca-console.<random>.region.example.io", "*.region.example.io"],
        ip_or_cidr: "<VNet>/26 (.0-.63) (ACA internal staticIp)", protocol_ports: "TCP 443 -> 5290",
      }),
      rule({
        direction: "internal", fqdns: ["https://ca-core.internal.<aca-default-domain> (target :8014)"], ip_or_cidr: "10.20.0.0/26",
        protocol_ports: "TCP 443 -> 8010, TCP 443 -> 8014 (TLS)",
      }),
      rule({
        direction: "internal", fqdns: ["168.63.129.16 (DNS/Wireserver)", "169.254.169.254 (IMDS)"],
        ip_or_cidr: "168.63.129.16/32, 169.254.169.254/32", protocol_ports: "UDP/TCP 53, TCP 80",
      }),
      rule({ fqdns: ["hub.example.com"], ip_or_cidr: "0.0.0.0/0 -> next hop (10.0.0.4)" }),
    ],
    private_endpoints: [{ pe_name: "pep-acr", target_resource: "acr", target_type: "ACR", ports: "TCP 443", ip_count: 2, fqdns: ["a", "b"] }],
    subnet_plan: { vnet_enabled: true, vnet_name: "vnet", vnet_cidr: "10.20.0.0/24", subnets: [] },
  };

  it("lists one destination per row, grouped by direction, without internal placeholders", () => {
    const [firewall, endpoints, network] = whitelistExportSheets(whitelist, false) as [Sheet, Sheet, Sheet];
    expect(firewall.rows.map(r => [r[0], r[1], r[4], r[5], r[6]])).toEqual([
      ["1", "Inbound", "*.region.example.io", "set at deployment .0-.63", "TCP 443"],
      ["2", "Outbound", "login.example.com", "", "TCP 443"],
      ["2", "Outbound", "graph.example.com", "", "TCP 443"],
      ["3", "Outbound", "hub.example.com", "", "TCP 443"],
      ["4", "Outbound", "*.openai.azure.com", "", "TCP 443"],
      ["5", "Internal", "ca-core.internal", "10.20.0.0/26", "TCP 443"],
      ["6", "Internal", "DNS/Wireserver", "168.63.129.16", "UDP/TCP 53, TCP 80"],
      ["6", "Internal", "IMDS", "169.254.169.254", "UDP/TCP 53, TCP 80"],
    ]);
    // The note belongs to the rule, so it is not repeated for each destination.
    expect(firewall.rows.slice(1, 3).map(r => r[9])).toEqual(["Note", ""]);
    expect(endpoints.rows[0]?.[4]).toBe("set at deployment (2)");
    expect(network.rows.map(r => r[0])).toEqual(["Resource group", "Network mode", "VNet"]);
    expect(JSON.stringify([firewall, endpoints, network])).not.toMatch(/<[a-zA-Z]/);
    for (const sheet of [firewall, endpoints, network]) {
      expect(sheet.widths).toHaveLength(sheet.headers.length);
      for (const row of sheet.rows) expect(row).toHaveLength(sheet.headers.length);
    }
  });

  it("escapes markup and formulas in the copied table, and stores readable parts in the Excel file", () => {
    const sheet = { name: "S&S", headers: ["A"], widths: [10], rows: [["=1+1"], ["<b>&\"x\u0001"]] };
    const html = sheetHtml(sheet);
    expect(html).toContain("'=1+1");
    expect(html).toContain("&lt;b&gt;&amp;&quot;x");
    const bytes = Buffer.from(buildXlsx([sheet]));
    expect(bytes.subarray(0, 4).toString("latin1")).toBe("PK\u0003\u0004");
    expect(bytes.toString("utf8")).toContain('<sheet name="S&amp;S" sheetId="1" r:id="rId1"/>');
    expect(bytes.toString("utf8")).toContain("&lt;b&gt;&amp;&quot;x</t>");
  });
});

describe("Setup wizard behaviour (real setup.js helpers)", () => {
  const helpers = loadSetupHelpers();

  it("neutralizes spreadsheet formula injection in CSV and TSV exports", () => {
    expect(helpers.wlCsvEscape("=HYPERLINK(\"x\")")).toBe("\"'=HYPERLINK(\"\"x\"\")\"");
    expect(helpers.wlCsvEscape("+1")).toBe("'+1");
    expect(helpers.wlCsvEscape("-cmd")).toBe("'-cmd");
    expect(helpers.wlCsvEscape("@sum")).toBe("'@sum");
    expect(helpers.wlCsvEscape("10.0.0.0/16")).toBe("10.0.0.0/16");
    expect(helpers.wlCsvEscape("a,b")).toBe("\"a,b\"");
    expect(helpers.wlTsvEscape("=1+1\tx")).toBe("'=1+1 x");
    expect(helpers.wlTsvEscape("443/tcp")).toBe("443/tcp");
  });

  it("refuses VNet ranges that Azure reserves", () => {
    for (const cidr of ["", "10.42.0.0/24", "172.29.0.0/24", "172.16.0.0/16"]) expect(helpers.vnetCidrErrorKey(cidr)).toBe("");
    for (const cidr of ["172.30.0.0/24", "172.30.0.0/16", "172.31.250.0/25"]) expect(helpers.vnetCidrErrorKey(cidr)).toBe("reservedVnetCidr");
    expect(helpers.vnetCidrErrorKey("8.8.8.0/24")).toBe("invalidVnetCidr");
  });

  it("finds a used VNet range and the next free one", () => {
    const used = [{ cidr: "10.157.201.0/24", vnet: "a" }, { cidr: "10.157.202.0/23", vnet: "b" }, { cidr: "10.72.0.0/24", vnet: "hub" }];
    expect(helpers.overlappingRange("10.157.201.0/24", used)?.vnet).toBe("a");
    expect(helpers.overlappingRange("10.157.203.128/25", used)?.vnet).toBe("b");
    expect(helpers.overlappingRange("10.72.0.0/16", used)?.vnet).toBe("hub");
    expect(helpers.overlappingRange("10.157.204.0/24", used)).toBeUndefined();
    expect(helpers.freeRangeAfter("10.157.201.0/24", used)).toBe("10.157.204.0/24");
    expect(helpers.freeRangeAfter("192.168.255.0/24", [{ cidr: "192.168.255.0/24", vnet: "c" }])).toBe("");
  });

  it("appends only new log lines so the live region announces additions", () => {
    const seqs = (...list: number[]) => list.map(seq => ({ seq }));
    const change = (shown: number[], ...next: number[]) => {
      const { drop, add } = helpers.logRowChange(shown, seqs(...next));
      return { drop, add: Array.from(add, entry => entry.seq) };
    };
    expect(change([], 1, 2)).toEqual({ drop: 0, add: [1, 2] });
    expect(change([1, 2], 1, 2, 3)).toEqual({ drop: 0, add: [3] });
    expect(change([1, 2], 1, 2)).toEqual({ drop: 0, add: [] });
    // The window moved on: old rows leave at the top, new rows join at the end.
    expect(change([1, 2, 3], 2, 3, 4)).toEqual({ drop: 1, add: [4] });
    // Another log (new session, cleared log) replaces every row.
    expect(change([5, 6], 1, 2)).toEqual({ drop: 2, add: [1, 2] });
    expect(change([1, 2], 7, 8)).toEqual({ drop: 2, add: [7, 8] });
    expect(change([1, 2])).toEqual({ drop: 2, add: [] });
    // A Hub line that arrives after a later message of the page redraws the log in the right order.
    expect(change([1, 2.000001], 1, 2, 2.000001)).toEqual({ drop: 2, add: [1, 2, 2.000001] });
    expect(change([1, 2, 2.000001], 1, 2, 2.000001, 3)).toEqual({ drop: 0, add: [3] });
  });

  it("puts the messages of the page after the Hub line that they followed", () => {
    const hub = [{ seq: 1, level: "info" }, { seq: 2, level: "warn" }, { seq: 3, level: "info" }];
    const own = [{ seq: 2.000001, level: "warn" }, { seq: 2.000002, level: "info" }];
    const order = (level: string, entries = hub) => Array.from(helpers.withPageLogs(entries, own, level), e => e.seq);
    expect(order("all")).toEqual([1, 2, 2.000001, 2.000002, 3]);
    expect(order("warn", [hub[1]!])).toEqual([2, 2.000001]);
  });

  it("localizes new Bootstrap error codes and the transient_in_progress category (EN/KO)", () => {
    for (const code of [
      "deploy_assets_missing",
      "bootstrap_checkpoint_locked",
      "deployment_process_still_running",
      "bind_failure_not_resumable",
      "hub_entra_bind_failed",
    ]) {
      const en = helpers.bootstrapErrorMessage(code, "en");
      const ko = helpers.bootstrapErrorMessage(code, "ko");
      expect(en, code).toBeTruthy();
      expect(ko, code).toBeTruthy();
      expect(ko).not.toBe(en);
    }
    expect(helpers.bootstrapErrorMessage("toString", "en")).toBeNull();
    expect(helpers.bootstrapErrorMessage("unknown_code", "en")).toBeNull();
    expect(helpers.failureCategoryHint("transient_in_progress", "en")).toContain("wait 2-5 minutes and Resume");
    expect(helpers.failureCategoryHint("hub_entra_bind_transient_in_progress", "ko")).toContain("2~5분");
    expect(helpers.failureCategoryHint("rbac_denied", "en")).toBeNull();
  });

  it("renders stop_summary, completion notes, orphan and bind state", () => {
    const view = helpers.describeStopSummary({
      in_flight_stage: "database",
      in_flight_stage_title: "Database",
      in_flight_stage_title_ko: "데이터베이스",
      likely_resources: [{ key: "pg", name: "psql-fdai", resource_type: "Microsoft.DBforPostgreSQL/flexibleServers" }],
      resource_group: "rg-fdai",
      guidance: "Wait 60s",
      guidance_ko: "60초 대기",
      wait_before_resume_secs: 60,
    }, "ko");
    expect(view).toEqual({
      stage: "데이터베이스",
      resources: ["psql-fdai (Microsoft.DBforPostgreSQL/flexibleServers)"],
      resourceGroup: "rg-fdai",
      guidance: "60초 대기",
      waitSecs: 60,
    });
    expect(helpers.describeStopSummary(null, "en")).toBeNull();
    const notes = helpers.describeExecutionNotes([
      "deploy_complete_without_url: runtime=aks; Console is not exposed",
      "arm_policy_validation: not_measured (x)",
      "address_blocked: hub.example: The Console cannot see or install new versions.",
    ], "en");
    expect(notes[2]).toBe("The firewall blocks hub.example. The Console cannot see or install new versions. It works as soon as you allow TCP 443; nothing must be installed again.");
    expect(helpers.describeExecutionNotes(["address_blocked: hub.example: The Console cannot see or install new versions."], "ko")[0]).toContain("새 버전을 확인하거나");
    const missing = "ai_model_missing: quota: region x has no free quota. Request quota";
    expect(helpers.describeExecutionNotes([missing], "en")[0]).toContain("There is no AI model, so AI chat does not work: region x has no free quota.");
    expect(helpers.describeExecutionNotes([missing], "ko")[0]).toMatch(/할당량이 없습니다.*업데이트를 실행하면.*상세: region x/);
    expect(helpers.describeExecutionNotes(["ai_model_missing: other_code: why"], "ko")[0]).toContain("AI 모델을 연결하지 못했습니다.");
    expect(notes[0]).toContain("kubectl port-forward");
    expect(notes[1]).toBe("arm_policy_validation: not_measured (x)");
    expect(helpers.orphanDeploymentState({ execution: { status: "still_running" }, error_code: "deployment_process_still_running" }))
      .toEqual({ stillRunning: true, locked: false, canKill: true });
    expect(helpers.orphanDeploymentState({ execution: { status: "still_running" }, error_code: "bootstrap_checkpoint_locked" }))
      .toEqual({ stillRunning: true, locked: true, canKill: false });
    expect(helpers.orphanDeploymentState({ execution: { status: "failed" } }).stillRunning).toBe(false);
    expect(helpers.bindExecutionView({ status: "failed", job_id: "bind-1", error_code: "x" }, "en"))
      .toMatchObject({ phase: "failed", label: "Entra bind failed", meta: "bind-1", errorCode: "x" });
    expect(helpers.bindExecutionView(null, "en")).toBeNull();
  });

  it("reads the wait for the firewall from the newest line of the installation", () => {
    const script = readFileSync(resolve(REPO_ROOT, "scripts/deployment/azure/lib/network-egress.sh"), "utf8");
    expect(script).toContain("the installation waits, because Azure cannot start containers while ${essential[*]} is blocked. Allow TCP 443 to it for ");
    const wait = { stage: "runtime_infra", message: "the installation waits, because Azure cannot start containers while mcr.example login.example is blocked. Allow TCP 443 to it for 10.1.0.0/24 on the firewall at 10.0.0.4. The installation then continues by itself (4 of 60 minutes)." };
    const marker = { stage: "stage", message: "Stage started: runtime_infra" };
    expect(helpers.firewallWait([wait, marker])).toEqual({ hosts: ["login.example", "mcr.example"], range: "10.1.0.0/24", hop: "10.0.0.4", left: 56 });
    expect(helpers.firewallWait([{ ...wait, message: `${wait.message.slice(0, 190)}...` }])?.left).toBe(60);
    expect(helpers.firewallWait([wait, { stage: "runtime_infra", message: "The essential addresses answer now. The installation continues." }])).toBeNull();
    expect(helpers.firewallWait([])).toBeNull();
  });

  it("wires kill_orphan, policy overrides and new i18n keys in both EN and KO dictionaries", () => {
    expect(SETUP_JS).toContain('await action("kill_orphan")');
    expect(SETUP_JS).toContain("orphan.stillRunning");
    expect(SETUP_JS).toContain("review.policy_argv_overrides");
    expect(SETUP_JS).toContain("status.target_subscription_id");
    const keys = [...SETUP_HTML.matchAll(/data-i18n="([A-Za-z0-9]+)"/g)].map(m => m[1]);
    for (const key of [
      "orphanRunningTitle", "orphanRunningHelp", "killOrphanBtn", "killOrphanPrompt", "killOrphanConfirmBtn",
      "stopSummaryResources", "reviewPolicyOverrides", "reviewPolicyOverridesHelp",
      "executionNotesTitle", "targetSubscription", "bindExecTitle",
    ]) {
      expect(keys, key).toContain(key);
      const defs = SETUP_JS.match(new RegExp(`\\b${key}: "`, "g")) ?? [];
      expect(defs.length, `${key} must exist in en and ko`).toBe(2);
    }
  });

  it("reads page visibility from document.hidden with an injectable override", () => {
    expect(SETUP_JS).not.toContain('hasOwnProperty.call(document, "hidden")');
    expect(SETUP_JS).toContain('typeof options.isHidden === "function"');
  });

  it("formats stage timestamps in local timezone and ticks active stage durations cleanly", () => {
    const iso = "2026-12-24T06:48:50Z";
    const d = new Date(iso);
    const pad = (n: number) => String(n).padStart(2, "0");
    const expectedLocal = `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
    expect(helpers.formatIsoHms(iso)).toBe(expectedLocal);
    expect(helpers.formatIsoHms("15:48:50")).toBe("15:48:50");
    expect(helpers.formatIsoHms("")).toBe("");
    expect(helpers.formatIsoHms(null)).toBe("");

    const t0 = Date.parse("2026-12-24T06:48:50Z");
    expect(helpers.formatElapsedBetween("2026-12-24T06:48:50Z", "2026-12-24T06:49:12Z")).toBe("22s");
    expect(helpers.formatElapsedBetween("2026-12-24T06:48:50Z", "2026-12-24T06:50:02Z")).toBe("1m 12s");
    expect(helpers.formatElapsedBetween("2026-12-24T06:48:50Z", "2026-12-24T07:50:02Z")).toBe("1h 1m 12s");
    // Minor server/browser clock skew must clamp to 0s rather than rendering blank.
    expect(helpers.formatElapsedBetween("2026-12-24T06:48:50Z", null, t0 - 2000)).toBe("0s");
    expect(helpers.formatElapsedBetween("2026-12-24T06:48:50Z", null, t0 + 25_000)).toBe("25s");

    // Live 1-second timer updates active stage durations via data-started-at (including still_running orphans).
    expect(SETUP_JS).toContain('dSpan.dataset.startedAt = timing.live_started_at;');
    expect(SETUP_JS).toContain('stageList.querySelectorAll(".stage-dur[data-started-at]")');
    expect(SETUP_JS).toContain('status?.execution?.status === "still_running"');
    // Event log lines and deploy-sub-meta use local timezone and execution fallbacks.
    expect(SETUP_JS).toContain('formatIsoHms(e.timestamp) || e.timestamp');
    expect(SETUP_JS).toContain('tel?.runtime_platform || status?.execution?.runtime_platform || status?.guided_profile?.runtime_platform');
    expect(SETUP_JS).toContain('tel?.started_at || status?.execution?.started_at');
  });
});

// Source-shape guards for wiring that cannot run without a browser DOM; the corresponding
// behaviour is covered end to end by tests/browser/bootstrap*.spec.ts.
describe("Setup wizard & Hub UI deep-audit hardening regressions", () => {
  it("validates and submits VNet and private-network fields for Always-on Lifecycle Hub (P0-14)", () => {
    expect(SETUP_JS).not.toContain("const vnetOk = isHub ||");
    expect(SETUP_JS).not.toContain("const privateNetOk = isHub ||");
    expect(SETUP_JS).toContain("const commonNetworkPayload = {");
    expect(SETUP_JS).toContain("...commonNetworkPayload");
  });

  it("sets database_placement=postgres-flex unconditionally for managed DB on both AKS and ACA (P0-15)", () => {
    expect(SETUP_JS).not.toContain('else if (runtimePlatform === "container-apps") {\n      payload.database_placement = "postgres-flex";');
    expect(SETUP_JS).toContain('} else {\n      payload.database_placement = "postgres-flex";');
  });

  it("hydrates Step 2 controls from guided_profile and leaves the values after a dry run to the server (P0-16)", () => {
    expect(SETUP_JS).toContain("installTargetManuallyEdited");
    expect(SETUP_JS).toContain("runtimeManuallyEdited");
    expect(SETUP_JS).toContain("dbManuallyEdited");
    expect(SETUP_JS).toContain("editionManuallyEdited");
    expect(SETUP_JS).toContain("syncGuidedProfileControls()");
    expect(SETUP_JS).toContain('await action("install", old ? { replaces_review_id: old } : {});');
  });

  it("allows 300 KiB POST body for setup actions (Stencil JSON) while keeping 16 KiB cap elsewhere (P1-10)", () => {
    expect(SETUP_JS).toContain('const maxBodyBytes = path === "actions" ? 300 * 1024 : 16384;');
  });

  it("guards destructive checkpoint reset with confirmation and preserves console-allowed-cidrs (P1-24)", () => {
    expect(SETUP_JS).toContain("confirmDestructiveReset()");
    expect(SETUP_JS).toContain("can_resume_in_place");
    expect(SETUP_JS).toContain("preservedConsoleAllowedCidrs");
  });

  it("wires authenticatedFetch into SetupWizardModal and fails closed on bootstrapAvailable before status loads (P1-25)", () => {
    expect(SETUP_JS).toContain("const fetchImpl = typeof options.fetchImpl === \"function\" ? options.fetchImpl : fetch;");
    expect(SETUP_JS).toContain("await fetchImpl(`/setup/api/${path}`, options)");
    expect(MODAL_TSX).toContain("fetchImpl: authenticatedFetch");
    expect(DEPLOY_TSX).toContain("setupStatus?.bootstrap_setup_available ?? false");
    expect(INSTALLATIONS_TSX).toContain("setupStatus?.bootstrap_setup_available === true");
  });

  it("tracks bind_hub_entra in step resolution, shares resetClientFormState, and guards preflight polling (P2-15/P2-16)", () => {
    expect(SETUP_JS).toContain('["install", "resume", "bind_hub_entra"].includes(status?.action)');
    expect(SETUP_JS).toContain("function resetClientFormState(");
    expect(SETUP_JS).toContain("preflightRequestSeq");
    expect(SETUP_JS).toContain("const valid = isValidConsoleEntraAppId(entraAppId);\n");
    expect(SETUP_JS.split("const entraAppId = readEntraAppIdForResume();\n").slice(1).map((rest) => rest.trimStart().startsWith("if (entraAppId === null) return;")))
      .toEqual([true, true]);
    expect(SETUP_JS).toContain("if (!isValidConsoleOwnerId(consoleOwnerId))");
  });

  it("scopes .workspace and .hint under .setup-wizard-root and escapes CSS attribute selectors (P3-07/P3-08)", () => {
    expect(SETUP_CSS).toContain(".setup-wizard-root .workspace {");
    expect(SETUP_CSS).toContain(".setup-wizard-root .hint {");
    expect(SETUP_CSS).not.toMatch(/^\.workspace\s*\{/m);
    expect(SETUP_CSS).not.toMatch(/^\.hint\s*\{/m);
    expect(SETUP_JS).toContain("CSS.escape");
    expect(SETUP_JS).not.toContain('input[data-tc="${k}"]');
    expect(SETUP_JS).not.toContain('input[data-tpl="${k}"]');
    expect(SETUP_JS).not.toContain('input[data-resource-key="${nr.key}"]');
  });

  it("localizes report timestamps when Korean locale is passed (P3-08)", () => {
    const en = formatTimestamp("2026-12-23T09:00:00Z", undefined, "en");
    const ko = formatTimestamp("2026-12-23T09:00:00Z", undefined, "ko");
    expect(en).not.toBe(ko);
  });

  it("allows starting a fresh installation after a completed (ready) deployment", () => {
    expect(SETUP_JS).toContain('(!status?.request_id || status?.phase === "ready")');
    expect(SETUP_JS).toContain('initialQuery.get("fresh") === "1"');
    expect(SETUP_JS).toContain('action("reset", { clear_target: true })');
    expect(MODAL_TSX).toContain('if (opts.fresh) qs.set("fresh", "1");');
    expect(MODAL_TSX).toContain("const { fresh: _discardFresh, ...standaloneLaunchOptions } = launchOptions;");
    expect(DEPLOY_TSX).toContain("fresh: true");
    expect(INSTALLATIONS_TSX).toContain("<SetupWizardLink locale={locale} fresh ");
    expect(WIZARD_LINK_TSX).toContain("fresh ? { lang: locale, fresh: true }");
    expect(SETUP_JS).toContain("loadedStencilProfileJson = null;");
    expect(SETUP_JS).toContain('"hub-bind-tenant-id", "hub-bind-client-id", "hub-bind-operator-ids"');
    expect(SETUP_JS).toContain('urlParams.delete("fresh")');
    expect(SETUP_JS).toContain("status?.phase === \"ready\" || status?.deployment_ready === true || isDryRunSuccess(status)");
    expect(SETUP_JS).toContain("resetIfReady();");
    expect(SETUP_JS).toContain('status?.guided_profile?.resource_group_mode === "custom" && (!rgInputVal || rgInputVal === autoDefaultRg)');
    // #ready-new-install sits in the shared ready footer outside #console-ready-handoff so
    // Always-on Lifecycle Hub completions also expose "Install Another Environment".
    const consoleHandoffIdx = SETUP_HTML.indexOf('id="console-ready-handoff"');
    const readyNewInstallIdx = SETUP_HTML.indexOf('id="ready-new-install"');
    expect(consoleHandoffIdx).toBeGreaterThan(-1);
    expect(readyNewInstallIdx).toBeGreaterThan(SETUP_HTML.indexOf("</span>", consoleHandoffIdx));
  });
});

describe("private network setup", () => {
  const { egressInputError, onlyHubCandidate, networkTestView, withTestedVnetRange, bootstrapErrorMessage } = loadSetupHelpers();
  const hub = "/subscriptions/22222222-2222-2222-2222-222222222222/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub";

  it("checks the outbound path like the deploy script", () => {
    const udr = { egress_mode: "udr", hub_vnet_id: hub, egress_next_hop_ip: "10.9.0.4" };
    expect(egressInputError("public", {})).toBe("");
    expect(egressInputError("private-backends", { egress_mode: "" })).toBe("egressRequired");
    expect(egressInputError("private-backends", { egress_mode: "existing" })).toBe("");
    expect(egressInputError("full-private", { egress_mode: "nat" })).toBe("");
    expect(egressInputError("full-private", { egress_mode: "nat", hub_vnet_id: "vnet-hub" })).toBe("invalidHubVnetId");
    expect(egressInputError("full-private", udr)).toBe("");
    expect(egressInputError("full-private", { ...udr, hub_vnet_id: "" })).toBe("egressHubVnetRequired");
    expect(egressInputError("full-private", { ...udr, hub_vnet_id: `${hub}/subnets/a` })).toBe("invalidHubVnetId");
    expect(egressInputError("full-private", { ...udr, egress_next_hop_ip: "" })).toBe("egressNextHopRequired");
    for (const name of ["fdai-vnet_to_hub-vnet", "", "a", "a_", "a".repeat(80)]) {
      expect(egressInputError("full-private", { ...udr, fdai_peering_name: name, hub_peering_name: name }), name).toBe("");
    }
    for (const name of ["_a", "a-", "a.", "a b", "a;b", "a".repeat(81), "피어링"]) {
      expect(egressInputError("full-private", { ...udr, fdai_peering_name: name }), name).toBe("invalidPeeringName");
      expect(egressInputError("full-private", { egress_mode: "nat", hub_vnet_id: hub, hub_peering_name: name }), name).toBe("invalidPeeringName");
    }
    for (const ip of ["20.1.2.3", "172.32.0.4", "10.9.0.0/24", "10.9.0.256", "010.9.0.4"]) {
      expect(egressInputError("full-private", { ...udr, egress_next_hop_ip: ip })).toBe("invalidEgressNextHop");
    }
  });

  it("preselects a hub only when exactly one fits", () => {
    const vnet = (id: string, ...ips: string[]) => ({ id, next_hops: ips.map(ip => ({ ip })) });
    const plain = vnet("plain");
    const first = vnet("first", "10.9.0.4");
    const second = vnet("second", "10.8.0.4", "10.8.0.5");
    expect(onlyHubCandidate([plain], "", false)).toBeNull();
    expect(onlyHubCandidate([plain, first], "", false)).toBe(first);
    expect(onlyHubCandidate([first, second], "", false)).toBeNull();
    expect(onlyHubCandidate([first, second], "10.8.0.5", false)).toBe(second);
    expect(onlyHubCandidate([first], "10.7.0.4", false)).toBeNull();
    expect(onlyHubCandidate([plain, first], "", true)).toBeNull();
  });

  it("knows an installation without a public address from the completion message", () => {
    const { privateAccess } = loadSetupHelpers();
    const done = "Deployment verified ready (container-apps + postgres-aca in koreacentral).";
    expect(privateAccess(`${done} It has no public address: open it from an internal network.`)).toBe(true);
    expect(privateAccess(done)).toBe(false);
    expect(privateAccess(undefined)).toBe(false);
    // The wizard finds the note by this text, so the server must keep it.
    expect(readFileSync(new URL("../../src/hub_bootstrap_egress.rs", import.meta.url), "utf8")).toContain('INTERNAL_ACCESS_NOTE: &str = "It has no public address: ');
  });

  describe("access to the new Console", () => {
    const { consoleAccessView, consoleAccessSteps, consoleAccessGuide, consoleAccessRequest } = loadSetupHelpers();
    const zone = "example-env.koreacentral.azurecontainerapps.io";
    const check = (over: Record<string, unknown> = {}) => ({
      state: "checked", host: `ca-console.${zone}`, port: 443, ip: "10.20.0.12", zone, vnet_cidr: "10.20.0.0/24", private: true, same_computer: true, wsl: false,
      dns: "ok", resolved: ["10.20.0.12"], used_ip: "10.20.0.12", tcp: "ok", https: "ok", http_status: 200, problems: [], dns_link_cli: null, ...over,
    });
    const blocked = check({ dns: "missing", resolved: [], tcp: "timeout", https: "skipped", http_status: 0, problems: ["path", "name"] });

    it("shows only the guidance for the step that is blocked", () => {
      expect(consoleAccessView(check(), "ok")).toMatchObject({ state: "ok", needed: [] });
      expect(consoleAccessView(blocked, "fail")).toEqual({ state: "fail", problems: ["path", "name"], needed: ["path", "name"], rest: ["hosts", "tls", "browser"] });
      // The hosts line helps at once when only the name is missing.
      expect(consoleAccessView(check({ dns: "missing", problems: ["name"] }), "fail").needed).toEqual(["name", "hosts"]);
      expect(consoleAccessView(check({ private: false, ip: null, dns: "missing", tcp: "skipped", https: "skipped", problems: ["name"] }), "fail").needed).toEqual(["path"]);
    });

    it("trusts the browser about the result and the Hub about the cause", () => {
      expect(consoleAccessView(blocked, "ok")).toMatchObject({ state: "ok", problems: [] });
      expect(consoleAccessView(check(), "fail").problems).toEqual(["browser"]);
      // A Hub on another computer says nothing about this one.
      expect(consoleAccessView(check({ same_computer: false }), "fail").problems).toEqual(["path", "name"]);
      // The browser cannot read the answer, so a refusal that the Hub saw still counts.
      expect(consoleAccessView(check({ https: "forbidden", http_status: 403, problems: ["allow"] }), "ok").problems).toEqual(["allow"]);
      expect(consoleAccessView(check({ https: "unknown" }), "")).toMatchObject({ state: "unknown", problems: [] });
      expect(consoleAccessView(null, "")).toEqual({ state: "unknown", problems: [], needed: [], rest: [] });
    });

    it("fills the real address into every guide and into the request", () => {
      for (const lang of ["ko", "en"]) {
        for (const id of ["path", "name", "hosts", "tls", "allow", "not_ready", "browser"]) {
          const text = JSON.stringify(consoleAccessGuide(id, blocked, { egress_mode: "udr" }, lang));
          expect(text).not.toMatch(/undefined|null|</);
        }
        const request = consoleAccessRequest(blocked, "fail", lang);
        for (const part of ["10.20.0.12", "TCP 443", "10.20.0.0/24", `*.${zone}  A  10.20.0.12`, "login.microsoftonline.com"]) expect(request).toContain(part);
        expect(request).not.toMatch(/undefined|null/);
        const open = consoleAccessRequest(check({ private: false, zone: null, ip: "203.0.113.5" }), "fail", lang);
        expect(open).toContain(`ca-console.${zone}`);
        expect(open).not.toContain("DNS (");
      }
      expect(consoleAccessGuide("path", check(), {}, "en").points).toHaveLength(2);
      expect(consoleAccessGuide("name", check({ dns_link_cli: "az network private-dns link vnet create" }), {}, "en").command).toContain("link vnet create");
      expect(consoleAccessSteps(check({ same_computer: false }), "fail", "en").map(s => s.label)).toEqual(
        ["Hub computer: Name (DNS)", "Hub computer: Connection (TCP 443)", "Hub computer: Answer (HTTPS)", "This browser"]);
      expect(consoleAccessSteps(blocked, "fail", "en").map(s => s.state)).toEqual(["fail", "fail", "none", "fail"]);
    });
  });

  it("orders the live network steps and starts with the sign-in step", () => {
    const { networkTestSteps } = loadSetupHelpers();
    const progress = { steps: ["hub", "vnet", "channels"], step: "vnet" };
    expect(networkTestSteps(progress).map((s: { state: string }) => s.state)).toEqual(["done", "done", "active", "pending"]);
    expect(networkTestSteps({ ...progress, step: null })[0]).toEqual({ id: "prepare", state: "active" });
    expect(networkTestSteps(undefined)).toEqual([{ id: "prepare", state: "active" }]);
  });

  it("uses the button names of the page in the guidance of the Hub", () => {
    const { withButtonName } = loadSetupHelpers();
    expect(withButtonName("명령을 실행한 뒤 '권한 반영 확인' → '작업 재개'를 누르세요.", "확인하고 이어서 설치", "ko")).toBe("명령을 실행한 뒤 '확인하고 이어서 설치'를 누르세요.");
    expect(withButtonName("'작업 재개'를 누르세요.", "6단계부터 다시 시작", "ko")).toBe("'6단계부터 다시 시작'을 누르세요.");
    expect(withButtonName("Run it once, click Verify Handoff, then click Resume.", "Check and continue", "en")).toBe('Run it once, click "Check and continue".');
    expect(withButtonName("Click Resume to retry.", "Resume from stage 6", "en")).toBe('Click "Resume from stage 6" to retry.');
    expect(withButtonName(null, "Resume", "en")).toBe("");
  });

  it("names the cause of a stopped installation in both languages", () => {
    const { failureTitle } = loadSetupHelpers();
    expect(failureTitle("azure_quota", "en")).toBe("The Azure quota is too low");
    expect(failureTitle("azure_quota", "ko")).toBe("Azure 할당량이 부족합니다");
    for (const unknown of ["deployment_error", "toString", "", null, undefined]) expect(failureTitle(unknown, "en")).toBe("");
  });

  it("writes a text for the network team that stands alone", () => {
    const { networkTestReport } = loadSetupHelpers();
    const channel = (host: string, stage: string, more = {}) => ({ kind: "channel", host, stage, required: true, curl_exit: "28", ip: "198.51.100.7", attempts: 21, dns_ms: 13, tcp_ms: null, tls_ms: null, error: "Connection timed out", ...more });
    const base = [
      { kind: "probe", addresses: ["10.20.0.196"], dns_servers: ["168.63.129.16"] },
      { kind: "vnet", name: "vnet-spoke", ranges: ["10.20.0.0/24"], dns_servers: [] },
      { kind: "route", subnet: "snet-fdai-probe", table: "rt-spoke", routes: [{ prefix: "0.0.0.0/0", type: "VirtualAppliance", next_hop: "10.9.0.4" }] },
      { kind: "peering", side: "fdai", name: "fdai-to-hub", state: "Connected", vnet_access: true, forwarded_traffic: false },
      { kind: "peering", side: "hub", unread: true, error: "(AuthorizationFailed) no read" },
      { kind: "container", state: "Terminated", exit_code: 0, events: [], logs_error: "" },
    ];
    const net = (...facts: unknown[]) => networkTestView({ applies: true, result: { status: "fail", matches_plan: true, tested_at: "2026-12-28T05:11:09Z", checks: [], evidence: [...base, ...facts] } });
    const en = networkTestReport(net(channel("a.example", "tcp"), channel("b.example", "ok", { ip: "198.51.100.8" })), "en");
    for (const part of ["2026-12-28 05:11:09 UTC", "10.20.0.0/24", "10.20.0.196", "0.0.0.0/0 -> VirtualAppliance 10.9.0.4 (rt-spoke)", "168.63.129.16 (Azure default)",
      "1. a.example (198.51.100.7)", "Attempts 21 | DNS 13 ms | TCP - | TLS -", "Error: Connection timed out", "Reached: b.example (198.51.100.8)",
      "fdai-to-hub, Connected, VNet access on, forwarded traffic off <- turn it on", "Hub side: could not be read: (AuthorizationFailed) no read", "SNAT"]) expect(en).toContain(part);
    expect(en).not.toMatch(/undefined|null|NaN|TLS inspection|port 53/);
    // An open port needs other advice than a blocked one, and so does DNS.
    const silent = networkTestReport(net(channel("a.example", "tls-silent", { tcp_ms: 12 })), "ko");
    expect(silent).toContain("TCP 443은 연결되지만 TLS 응답이 없음");
    expect(silent).toContain("TLS 검사 대상에서 제외");
    expect(silent).not.toContain("SNAT");
    expect(networkTestReport(net(channel("a.example", "dns-timeout")), "en")).toMatch(/port 53/);
    expect(networkTestReport(net(channel("a.example", "dns-timeout")), "en")).not.toMatch(/firewall log/);
    // A container that never ran proves nothing about the firewall.
    expect(networkTestReport(net(), "en")).toContain("does not show a blocked firewall");
    expect(networkTestReport(networkTestView({ applies: true, result: { status: "pass", matches_plan: true, evidence: base } }), "en")).toBe("");
    expect(networkTestReport(networkTestView(undefined), "en")).toBe("");
  });

  it("recommends the network test and asks for a word only without its proof", () => {
    const base = { applies: true, recommended: true, can_run: true, job: null, result: null };
    const result = (status: string, matches = true) => ({ ...base, result: { status, matches_plan: matches, checks: [{ id: "x" }] } });
    expect(networkTestView(undefined)).toMatchObject({ visible: false, needsAck: false });
    expect(networkTestView(base)).toMatchObject({ needsAck: true, labelKey: "networkTestNone" });
    expect(networkTestView(result("pass"))).toMatchObject({ needsAck: false, passed: true, phase: "ready" });
    expect(networkTestView(result("fail"))).toMatchObject({ needsAck: true, phase: "failed" });
    expect(networkTestView(result("someday-new"))).toMatchObject({ needsAck: true, labelKey: "networkTestUnverified" });
    expect(networkTestView(result("pass", false))).toMatchObject({ needsAck: true, passed: false, checks: [], labelKey: "networkTestStale" });
    expect(networkTestView({ ...result("pass"), job: { status: "running" } })).toMatchObject({ running: true, passed: false });
    expect(networkTestView({ ...base, recommended: false }).needsAck).toBe(false);
    const withRange = (matches: boolean) => ({ ...base, result: { ...result("pass", matches).result, vnet_cidr: "172.27.0.0/24" } });
    expect(networkTestView(withRange(true)).vnetCidr).toBe("172.27.0.0/24");
    expect(networkTestView(withRange(false)).vnetCidr).toBe("");
    expect(networkTestView(result("pass")).vnetCidr).toBe("");
    const wl = (resolved: boolean) => ({ subnet_plan: { vnet_enabled: true, vnet_cidr: "planned", vnet_cidr_resolved: resolved } });
    expect(withTestedVnetRange(wl(false), "172.27.0.0/24").subnet_plan.vnet_cidr).toBe("172.27.0.0/24");
    expect(withTestedVnetRange(wl(false), "").subnet_plan.vnet_cidr).toBe("planned");
    expect(withTestedVnetRange(wl(true), "172.27.0.0/24").subnet_plan.vnet_cidr).toBe("planned");
  });

  it("has a Korean text for every status message of the Hub", () => {
    const dir = resolve(REPO_ROOT, "lifecycle_rs/hub/src");
    const missing: string[] = [];
    for (const name of readdirSync(dir).filter(n => /^hub_bootstrap.*\.rs$/.test(n) && !n.endsWith("_tests.rs"))) {
      const rust = readFileSync(resolve(dir, name), "utf8");
      for (const [, body] of rust.matchAll(/\.message = String::from\(\s*("(?:[^"\\]|\\.)*"),?\s*\);/g)) {
        const message = JSON.parse(body!) as string;
        const start = message.split(/(?<=\.)\s/)[0]!.slice(0, 40);
        if (message && !SETUP_JS.includes(start)) missing.push(`${name}: ${message}`);
      }
    }
    expect(missing).toEqual([]);
  });

  it("shows the handoff check in the language of the wizard", () => {
    expect(SETUP_JS).toContain("if (handoff?.summary_ko && value === handoff.summary) return handoff.summary_ko;");
  });

  it("has a title in both languages for every log source", () => {
    const dir = resolve(REPO_ROOT, "lifecycle_rs/hub/src");
    const sources = new Set(["install"]);
    for (const name of readdirSync(dir).filter(n => n.endsWith(".rs") && !n.endsWith("_tests.rs"))) {
      const rust = readFileSync(resolve(dir, name), "utf8");
      for (const [, source] of rust.matchAll(/push_log\(\s*"[a-z]+",\s*"([a-z_]+)"/g)) sources.add(source!);
    }
    const maps = [...SETUP_JS.matchAll(/logSource: \{([^}]*)\}/g)].map(m => m[1]!);
    expect(maps).toHaveLength(2);
    expect(sources.size).toBeGreaterThan(10);
    for (const source of sources) for (const map of maps) expect(map, source).toMatch(new RegExp(`\\b${source}: "`));
  });

  it("lets a generated resource group name follow the naming rules", () => {
    expect(SETUP_JS).toContain("profile.resource_group_generated !== true ? profile.resource_group : \"\"");
    expect(SETUP_JS.match(/= serverCustomResourceGroup\(\)/g)).toHaveLength(4);
    expect(SETUP_JS).toContain('const isCustomRg = rgRow.source === "override";');
    expect(SETUP_JS).toContain('rgMode === "custom" && profile.resource_group_generated !== true');
  });

  it("explains every network error code in English and Korean", () => {
    const rust = ["hub_bootstrap_egress.rs", "hub_bootstrap_network_test.rs", "hub_bootstrap_resume.rs"]
      .map(name => readFileSync(resolve(REPO_ROOT, "lifecycle_rs/hub/src", name), "utf8")).join("\n");
    const codes = new Set(rust.match(/"(?:invalid_)?(?:egress|network|hub_vnet)_[a-z_]*(?:required|udr|resume|plan|failed|applicable|execution|mode|id|ip)"/g)
      ?.map(code => code.slice(1, -1)));
    for (const field of ["egress_mode", "egress_next_hop_ip", "hub_vnet_id", "network_access_mode"]) codes.delete(field);
    expect(codes.size).toBeGreaterThan(12);
    for (const code of codes) {
      expect(bootstrapErrorMessage(code, "en"), code).toBeTruthy();
      expect(bootstrapErrorMessage(code, "ko"), code).toMatch(/[가-힣]/);
    }
  });

  it("has English and Korean text for every network key", () => {
    for (const key of SETUP_HTML.match(/data-i18n="(?:egress|hubVnet|checkNetwork|network)[A-Za-z]*"/g) ?? []) {
      const name = key.slice(11, -1);
      expect(SETUP_JS.match(new RegExp(`\\b${name}: "`, "g")), name).toHaveLength(2);
    }
  });
});

describe("read access scope and Key Vault name", () => {
  const { observeInputError, shortenResourceName, bootstrapErrorMessage } = loadSetupHelpers();

  it("accepts the same scope values as the backend and explains every error", () => {
    const mg = (id: string) => observeInputError({ observe_scope: "management-group", observe_management_group: id });
    const rg = (names: string) => observeInputError({ observe_scope: "rg", observe_resource_groups: names });
    for (const ok of [mg(""), mg("mg-platform"), rg(""), rg("rg-a, rg_(b)"), observeInputError({ observe_scope: "subscription" })]) expect(ok).toBe("");
    for (const id of ["-a", "a.", "a b", "a;b", "$(id)", "a".repeat(91)]) expect(mg(id)).toBe("invalid_observe_management_group");
    for (const names of ["rg a", "rg;b", "rg.", "$(id)"]) expect(rg(names)).toBe("invalid_observe_resource_groups");
    expect(rg(Array.from({ length: 51 }, (_, i) => `rg-${i}`).join(","))).toBe("too_many_observe_resource_groups");
    const selected = (count: number) => observeInputError({ observe_scope: "selected", observe_targets: Array.from({ length: count }, (_, i) => `id/rg-${i}`).join(",") });
    expect([0, 1, 100, 101].map(selected)).toEqual(["observe_targets_required", "", "", "too_many_observe_targets"]);
    for (const code of ["invalid_observe_management_group", "invalid_observe_resource_groups", "too_many_observe_resource_groups", "observe_targets_required", "invalid_observe_targets", "observe_targets_require_scope", "too_many_observe_targets"]) {
      expect(bootstrapErrorMessage(code, "en")).not.toBe(bootstrapErrorMessage(code, "ko"));
    }
  });

  it("has English and Korean text for every key of the list", () => {
    const keys = new Set([...(SETUP_HTML + SETUP_JS).matchAll(/"(observe[A-Z][A-Za-z]*)"/g)].map(match => match[1]));
    expect(keys.size).toBeGreaterThan(20);
    for (const name of keys) expect(SETUP_JS.match(new RegExp(`\\b${name}: "`, "g")), name).toHaveLength(2);
  });

  it("asks for the read access scope, not for an observation scope", () => {
    expect(SETUP_JS).toContain('observeScopeLabel: "읽기 권한을 부여할 범위"');
    expect(SETUP_HTML).toContain(">Scope to grant read access</label>");
    expect(SETUP_JS + SETUP_HTML).not.toContain("관측 범위");
  });

  it("shortens long names like the backend", () => {
    expect(shortenResourceName("acme1-fdai-kv-prd", 24, true)).toBe("acme1-fdai-kv-prd");
    expect(shortenResourceName("contoso12-fdai-kv-prod-ab", 24, true)).toBe("contoso12-aip-kv-prod-ab");
    // The first six characters of `printf %s <name> | sha256sum`.
    for (const name of ["contosogroup-fdai-kv-production", "a".repeat(120)]) {
      const hash = createHash("sha256").update(name).digest("hex").slice(0, 6);
      expect(shortenResourceName(name, 24, true)).toBe(`${name.replace("fdai", "aip").slice(0, 17).replace(/-+$/, "")}-${hash}`);
      expect(shortenResourceName(name, 24, false)).toBe(`${name.replace("fdai", "aip").slice(0, 18)}${hash}`);
    }
  });
});

// Windows browsers use ClearType only for text on an opaque layer that is neither transformed nor
// clipped to rounded corners. Without it the wizard text looks blurry at 125 % display scale.
describe("sharp text in the setup wizard", () => {
  const MODAL_CSS = readFileSync(resolve(import.meta.dirname, "components/setup-wizard-modal.css"), "utf8");
  const rule = (css: string, selector: string) => {
    const start = css.indexOf(`${selector} {`);
    expect(start, selector).toBeGreaterThan(-1);
    return css.slice(start, css.indexOf("}", start));
  };

  it("leaves no transform layer behind and does not clip the window", () => {
    expect(MODAL_CSS).not.toContain("will-change");
    expect(rule(MODAL_CSS, "dialog.lc-setup-modal")).toContain("overflow: visible;");
    expect(rule(MODAL_CSS, "dialog.lc-setup-modal[open]")).toContain("transform: none;");
    for (const css of [SETUP_CSS, MODAL_CSS]) {
      const kept = css.match(/animation:[^;]*\b(?:both|forwards)\b[^;]*;/g) ?? [];
      expect(kept.filter(a => !/Exit|Backdrop/.test(a))).toEqual([]);
    }
    expect(rule(SETUP_CSS, ".setup-wizard-root.setup-wizard-embedded .step-pane")).toContain("background: var(--setup-surface);");
    expect(SETUP_CSS).not.toMatch(/#configuration-fields:disabled \{[^}]*opacity/);
  });

  it("uses whole-pixel font sizes", () => {
    for (const css of [SETUP_CSS, MODAL_CSS]) expect(css.match(/font(?:-size)?:[^;{}]*\d\.\d+px/g) ?? []).toEqual([]);
  });
});
