// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { nextPollDelay, startSequentialPoller } from "./polling";

function fakeClock() {
  const timers: { fn: () => void; ms: number }[] = [];
  return {
    timers,
    setTimer: (fn: () => void, ms: number) => {
      timers.push({ fn, ms });
      return timers.length - 1;
    },
    clearTimer: () => undefined,
    async fire() {
      const next = timers.shift();
      next?.fn();
      // Let the async poll settle.
      for (let i = 0; i < 5; i += 1) await Promise.resolve();
      return next?.ms;
    },
  };
}

describe("sequential polling", () => {
  it("backs off exponentially after failures and caps at the maximum", () => {
    expect(nextPollDelay(5_000, 0, 60_000)).toBe(5_000);
    expect(nextPollDelay(5_000, 1, 60_000)).toBe(10_000);
    expect(nextPollDelay(5_000, 2, 60_000)).toBe(20_000);
    expect(nextPollDelay(5_000, 5, 60_000)).toBe(60_000);
  });

  it("schedules the next poll only after the previous one settled, backing off on errors", async () => {
    const clock = fakeClock();
    const outcomes = [new Error("down"), new Error("down"), "ok"];
    const failures: number[] = [];
    let inFlight = 0;
    let maxInFlight = 0;
    startSequentialPoller({
      baseMs: 2_000,
      maxMs: 30_000,
      setTimer: clock.setTimer,
      clearTimer: clock.clearTimer,
      isHidden: () => false,
      subscribeVisibility: () => () => undefined,
      onFailure: (count) => failures.push(count),
      run: async () => {
        inFlight += 1;
        maxInFlight = Math.max(maxInFlight, inFlight);
        await Promise.resolve();
        inFlight -= 1;
        const outcome = outcomes.shift();
        if (outcome instanceof Error) throw outcome;
        return true;
      },
    });
    expect(await clock.fire()).toBe(2_000);
    expect(clock.timers.map((t) => t.ms)).toEqual([4_000]);
    expect(await clock.fire()).toBe(4_000);
    expect(clock.timers.map((t) => t.ms)).toEqual([8_000]);
    await clock.fire();
    expect(clock.timers.map((t) => t.ms)).toEqual([2_000]);
    expect(failures).toEqual([1, 2]);
    expect(maxInFlight).toBe(1);
  });

  it("stops when the poll reports a terminal state", async () => {
    const clock = fakeClock();
    startSequentialPoller({
      baseMs: 1_000,
      maxMs: 1_000,
      setTimer: clock.setTimer,
      clearTimer: clock.clearTimer,
      isHidden: () => false,
      subscribeVisibility: () => () => undefined,
      run: async () => false,
    });
    await clock.fire();
    expect(clock.timers).toHaveLength(0);
  });

  it("pauses while hidden and resumes on visibilitychange", async () => {
    const clock = fakeClock();
    let hidden = true;
    let onVisible: (() => void) | null = null;
    let runs = 0;
    startSequentialPoller({
      baseMs: 1_000,
      maxMs: 1_000,
      setTimer: clock.setTimer,
      clearTimer: clock.clearTimer,
      isHidden: () => hidden,
      subscribeVisibility: (listener) => {
        onVisible = listener;
        return () => undefined;
      },
      run: async () => {
        runs += 1;
        return true;
      },
    });
    await clock.fire();
    expect(runs).toBe(0);
    expect(clock.timers).toHaveLength(0);
    hidden = false;
    onVisible!();
    expect(clock.timers.map((t) => t.ms)).toEqual([0]);
    await clock.fire();
    expect(runs).toBe(1);
  });
});
