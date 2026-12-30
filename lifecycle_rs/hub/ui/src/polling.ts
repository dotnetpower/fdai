// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * Sequential polling helpers: one request in flight at a time, exponential backoff after
 * failures, and an optional pause while the document is hidden.
 */

/** Delay before the next poll: `baseMs` after success, doubling per consecutive failure. */
export function nextPollDelay(baseMs: number, consecutiveFailures: number, maxMs: number): number {
  if (consecutiveFailures <= 0) return baseMs;
  const factor = 2 ** Math.min(consecutiveFailures, 10);
  return Math.min(maxMs, baseMs * factor);
}

export interface SequentialPollerOptions {
  /** One poll. Resolve `false` to stop polling (terminal state reached). */
  run: () => Promise<boolean | void>;
  baseMs: number;
  maxMs: number;
  onFailure?: (consecutiveFailures: number, error: unknown) => void;
  onSuccess?: () => void;
  /** Returns true when the page is hidden; polling waits for `visibilitychange`. */
  isHidden?: () => boolean;
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (handle: unknown) => void;
  subscribeVisibility?: (listener: () => void) => () => void;
}

export interface SequentialPoller {
  stop(): void;
}

function defaultIsHidden(): boolean {
  return typeof document !== "undefined" && document.hidden === true;
}

function defaultSubscribeVisibility(listener: () => void): () => void {
  if (typeof document === "undefined") return () => undefined;
  document.addEventListener("visibilitychange", listener);
  return () => document.removeEventListener("visibilitychange", listener);
}

/** Start polling; the first poll runs after `baseMs`. */
export function startSequentialPoller(options: SequentialPollerOptions): SequentialPoller {
  const setTimer = options.setTimer ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const clearTimer = options.clearTimer ?? ((handle: unknown) => clearTimeout(handle as number));
  const isHidden = options.isHidden ?? defaultIsHidden;
  const subscribe = options.subscribeVisibility ?? defaultSubscribeVisibility;
  let stopped = false;
  let failures = 0;
  let timer: unknown = null;
  let waitingForVisible = false;

  const schedule = (ms: number) => {
    if (stopped) return;
    timer = setTimer(() => void tick(), ms);
  };

  const tick = async () => {
    timer = null;
    if (stopped) return;
    if (isHidden()) {
      waitingForVisible = true;
      return;
    }
    let keepGoing = true;
    try {
      keepGoing = (await options.run()) !== false;
      failures = 0;
      options.onSuccess?.();
    } catch (error) {
      failures += 1;
      options.onFailure?.(failures, error);
    }
    if (!stopped && keepGoing) schedule(nextPollDelay(options.baseMs, failures, options.maxMs));
  };

  const unsubscribe = subscribe(() => {
    if (stopped || !waitingForVisible || isHidden()) return;
    waitingForVisible = false;
    schedule(0);
  });

  schedule(options.baseMs);
  return {
    stop() {
      stopped = true;
      if (timer !== null) clearTimer(timer);
      unsubscribe();
    },
  };
}
