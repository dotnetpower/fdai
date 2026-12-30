// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "../../../..");
const SETUP_DIR = resolve(REPO_ROOT, "lifecycle_rs/hub/assets/fdai_lifecycle_hub/setup_ui");
const SETUP_HTML = readFileSync(resolve(SETUP_DIR, "index.html"), "utf8");
const SETUP_JS = readFileSync(resolve(SETUP_DIR, "setup.js"), "utf8");
const NAMING_RS = readFileSync(resolve(REPO_ROOT, "lifecycle_rs/hub/src/hub_bootstrap_naming.rs"), "utf8");

function htmlTypeCodes(): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of SETUP_HTML.matchAll(/<input[^>]*\bdata-tc="([a-z]+)"[^>]*\bvalue="([^"]*)"/g)) {
    const [, kind = "", value = ""] = m;
    out[kind] = value;
  }
  return out;
}

function jsDefaultTypeCodes(): Record<string, string> {
  const block = SETUP_JS.match(/const DEFAULT_TYPE_CODES = \{([\s\S]*?)\};/);
  if (!block) throw new Error("DEFAULT_TYPE_CODES not found in setup.js");
  const out: Record<string, string> = {};
  for (const [, kind = "", value = ""] of (block[1] ?? "").matchAll(/([a-z]+):\s*"([^"]*)"/g)) {
    out[kind] = value;
  }
  return out;
}

function rustDefaultTypeCode(kind: string): string | undefined {
  for (const m of NAMING_RS.matchAll(/^\s*((?:"[a-z]+"\s*\|?\s*)+)=>\s*"([^"]*)",/gm)) {
    const [, arms = "", code] = m;
    const kinds = [...arms.matchAll(/"([a-z]+)"/g)].map((k) => k[1]);
    if (kinds.includes(kind)) return code;
  }
  return undefined;
}

describe("Setup wizard resource type-code defaults", () => {
  // Drift here makes a fresh session look like a custom naming pattern:
  // Step 2 shows RG "fdai-rg" and Step 3 warns the backend is stale.
  it("HTML input defaults equal DEFAULT_TYPE_CODES in setup.js", () => {
    const html = htmlTypeCodes();
    const js = jsDefaultTypeCodes();
    expect(Object.keys(html).length).toBeGreaterThan(10);
    for (const [kind, value] of Object.entries(html)) {
      expect({ kind, value }).toEqual({ kind, value: js[kind] });
    }
  });

  it("HTML input defaults equal the backend naming defaults", () => {
    for (const [kind, value] of Object.entries(htmlTypeCodes())) {
      expect({ kind, value }).toEqual({ kind, value: rustDefaultTypeCode(kind) });
    }
  });
});
