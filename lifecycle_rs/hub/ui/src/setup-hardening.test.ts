import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { formatTimestamp } from "./format";

const REPO_ROOT = resolve(import.meta.dirname, "../../../..");
const SETUP_JS = readFileSync(
  resolve(REPO_ROOT, "lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui/setup.js"),
  "utf8",
);
const SETUP_CSS = readFileSync(
  resolve(REPO_ROOT, "lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui/setup.css"),
  "utf8",
);
const DEPLOY_TSX = readFileSync(resolve(import.meta.dirname, "routes/deploy.tsx"), "utf8");
const INSTALLATIONS_TSX = readFileSync(resolve(import.meta.dirname, "routes/installations.tsx"), "utf8");
const MODAL_TSX = readFileSync(resolve(import.meta.dirname, "components/setup-wizard-modal.tsx"), "utf8");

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

  it("hydrates Step 2 controls from guided_profile and locks dryrun-proceed-live to verified dry-run state (P0-16)", () => {
    expect(SETUP_JS).toContain("installTargetManuallyEdited");
    expect(SETUP_JS).toContain("runtimeManuallyEdited");
    expect(SETUP_JS).toContain("dbManuallyEdited");
    expect(SETUP_JS).toContain("editionManuallyEdited");
    expect(SETUP_JS).toContain("syncGuidedProfileControls()");
    expect(SETUP_JS).toContain("hydrateControlsFromVerifiedDryRun()");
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
    expect(SETUP_JS).toContain("if (!isValidConsoleEntraAppId(entraAppId))");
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
});
