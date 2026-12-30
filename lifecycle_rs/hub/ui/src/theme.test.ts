// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { resolveInitialTheme } from "./theme";

describe("shared theme resolver", () => {
  it("prefers the saved choice, then the OS preference, then light", () => {
    expect(resolveInitialTheme({ readSaved: () => "dark", prefersDark: () => false })).toBe("dark");
    expect(resolveInitialTheme({ readSaved: () => "light", prefersDark: () => true })).toBe("light");
    expect(resolveInitialTheme({ readSaved: () => null, prefersDark: () => true })).toBe("dark");
    expect(resolveInitialTheme({ readSaved: () => "bogus", prefersDark: () => false })).toBe("light");
  });
});
