// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { editionChange, editionFact, editionNote } from "./update-edition";

const run = (result: string, target = "standard-sre") => ({ current: "lite-observe-alert", target, result });

describe("edition of an update", () => {
  it("shows a change only when there is one", () => {
    expect(editionChange(run("planned"), "ko")).toBe("Lite → Standard");
    expect(editionChange(run("kept", "lite-observe-alert"), "ko")).toBe("");
    expect(editionFact({ edition: run("kept", "lite-observe-alert") }, "ko")).toBe("Lite");
    expect(editionFact({}, "ko")).toBe("");
  });

  it("says that a failed change left the earlier edition", () => {
    expect(editionFact({ edition: run("failed") }, "ko")).toBe("Lite (바꾸지 못함)");
  });

  it("names the consequence before the choice", () => {
    expect(editionNote("lite-observe-alert", "", "ko")).toBe("");
    expect(editionNote("lite-observe-alert", "lite-observe-alert", "ko")).toBe("");
    expect(editionNote("lite-observe-alert", "full-enterprise", "ko")).toContain("관찰만");
    expect(editionNote("standard-sre", "lite-observe-alert", "ko")).toContain("숨깁니다");
    expect(editionNote("custom", "standard-sre", "ko")).toMatch(/^직접 고른 메뉴 구성을 대신/);
  });
});
