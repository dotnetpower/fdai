// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import {
  consoleDataMode,
  consoleDataModeHref,
  explicitConsoleDataMode,
  shouldRestoreConsoleDataMode,
  supportsSampleData,
} from "./console-data-mode";

describe("Dashboard data mode", () => {
  test("defaults to Live and admits Sample only on supported routes", () => {
    expect(consoleDataMode("dashboard", new URLSearchParams())).toBe("live");
    expect(consoleDataMode("dashboard", new URLSearchParams("data=sample"))).toBe("sample");
    expect(consoleDataMode("live", new URLSearchParams("data=sample"), "sample")).toBe("sample");
    expect(consoleDataMode("audit", new URLSearchParams("data=sample"), "sample")).toBe("sample");
    expect(consoleDataMode("audit", new URLSearchParams("data=live"), "sample")).toBe("live");
    expect(explicitConsoleDataMode(new URLSearchParams())).toBeNull();
    expect(explicitConsoleDataMode(new URLSearchParams("data=sample"))).toBe("sample");
    expect(explicitConsoleDataMode(new URLSearchParams("data=live"))).toBe("live");
    expect(consoleDataMode("operating-outcomes", new URLSearchParams(), "sample")).toBe("sample");
    expect(supportsSampleData("cost-governance")).toBe(true);
    expect(supportsSampleData("incidents")).toBe(true);
    expect(supportsSampleData("audit")).toBe(true);
    expect(supportsSampleData("trace")).toBe(true);
    expect(supportsSampleData("rca")).toBe(true);
  });

  test("preserves unrelated Dashboard query state and section fragment", () => {
    expect(consoleDataModeHref("sample", "/overview", "?window=30d"))
      .toBe("/overview?window=30d&data=sample");
    expect(consoleDataModeHref("live", "/overview", "?window=30d&data=sample"))
      .toBe("/overview?window=30d");
    expect(
      consoleDataModeHref(
        "sample",
        "/detection-coverage",
        "?data=live",
        "#console-inbox",
      ),
    ).toBe("/detection-coverage?data=sample#console-inbox");
    expect(
      consoleDataModeHref(
        "live",
        "/detection-coverage",
        "?data=sample",
        "#console-inbox",
      ),
    ).toBe("/detection-coverage#console-inbox");
  });

  test("does not restore Sample mode over an authentication callback hash", () => {
    expect(shouldRestoreConsoleDataMode("sample", "")).toBe(true);
    expect(shouldRestoreConsoleDataMode("live", "")).toBe(false);
    expect(shouldRestoreConsoleDataMode("sample", "#code=value&state=value")).toBe(false);
    expect(shouldRestoreConsoleDataMode("sample", "#error=access_denied&state=value")).toBe(false);
  });
});
