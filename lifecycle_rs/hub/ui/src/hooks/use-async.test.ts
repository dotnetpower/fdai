// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { asyncStateOnError, asyncStateOnStart, type AsyncState } from "./use-async";

const ready: AsyncState<{ id: string }> = { status: "ready", data: { id: "plan-1" }, error: null };

describe("useAsync transitions", () => {
  it("keeps the last data on a reload and marks it stale when the reload fails", () => {
    expect(asyncStateOnStart(ready, "reload")).toBe(ready);
    const failed = asyncStateOnError(ready, "reload", new Error("503"));
    expect(failed.status).toBe("ready");
    expect(failed.data).toEqual({ id: "plan-1" });
    expect(failed.staleError?.message).toBe("503");
  });

  it("never shows another entity's data after a dependency change", () => {
    expect(asyncStateOnStart(ready, "deps")).toEqual({ status: "loading", data: null, error: null });
    expect(asyncStateOnError({ status: "loading", data: null, error: null }, "deps", new Error("x")).status).toBe("error");
  });
});
