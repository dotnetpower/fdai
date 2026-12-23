import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { runInNewContext } from "node:vm";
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

interface SetupHelpers {
  wlCsvEscape(value: unknown): string;
  wlTsvEscape(value: unknown): string;
  renderLogStream(stream: FakeStream, previousText: string, nextText: string, emptyText: string): string;
}

interface FakeStream {
  textContent: string;
  appended: string[];
  ownerDocument: { createTextNode(text: string): { text: string } };
  appendChild(node: { text: string }): void;
}

/** Evaluate the real setup.js bundle (no DOM) and return its pure helpers. */
function loadSetupHelpers(): SetupHelpers {
  const sandbox: { window: { __fdaiMountSetupWizard?: { helpers: SetupHelpers } } } = { window: {} };
  runInNewContext(SETUP_JS, sandbox);
  const helpers = sandbox.window.__fdaiMountSetupWizard?.helpers;
  if (!helpers) throw new Error("setup.js did not register its helpers");
  return helpers;
}

function fakeStream(): FakeStream {
  const stream: FakeStream = {
    textContent: "",
    appended: [],
    ownerDocument: { createTextNode: (text: string) => ({ text }) },
    appendChild(node) {
      stream.appended.push(node.text);
      stream.textContent += node.text;
    },
  };
  return stream;
}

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

  it("appends only new log lines so the live region announces additions", () => {
    const stream = fakeStream();
    let rendered = helpers.renderLogStream(stream, "", "", "(none)");
    expect(stream.textContent).toBe("(none)");
    rendered = helpers.renderLogStream(stream, rendered, "line 1", "(none)");
    expect(stream.textContent).toBe("line 1");
    rendered = helpers.renderLogStream(stream, rendered, "line 1\nline 2", "(none)");
    expect(stream.appended).toEqual(["\nline 2"]);
    expect(stream.textContent).toBe("line 1\nline 2");
    // Unchanged text causes no DOM write.
    helpers.renderLogStream(stream, rendered, "line 1\nline 2", "(none)");
    expect(stream.appended).toHaveLength(1);
    // A rotated window replaces the content once.
    rendered = helpers.renderLogStream(stream, rendered, "line 2\nline 3", "(none)");
    expect(stream.textContent).toBe("line 2\nline 3");
    expect(stream.appended).toHaveLength(1);
  });

  it("reads page visibility from document.hidden with an injectable override", () => {
    expect(SETUP_JS).not.toContain('hasOwnProperty.call(document, "hidden")');
    expect(SETUP_JS).toContain('typeof options.isHidden === "function"');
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
