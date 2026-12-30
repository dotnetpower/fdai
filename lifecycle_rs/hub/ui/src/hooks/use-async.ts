// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useCallback, useEffect, useRef, useState } from "preact/hooks";

export type AsyncState<T> =
  | { status: "loading"; data: null; error: null; staleError?: null }
  | { status: "ready"; data: T; error: null; staleError?: Error | null }
  | { status: "error"; data: null; error: Error; staleError?: null };

export type AsyncTrigger = "deps" | "reload";

/**
 * Pure transition for the start of a fetch. A reload of the same entity keeps the last good
 * data on screen (marked refreshing); a dependency change (a different entity) never shows
 * the previous entity's data.
 */
export function asyncStateOnStart<T>(prev: AsyncState<T>, trigger: AsyncTrigger): AsyncState<T> {
  if (trigger === "reload" && prev.status === "ready") return prev;
  return { status: "loading", data: null, error: null };
}

/**
 * Pure transition for a failed fetch. A failed reload keeps the last good data and records the
 * failure as `staleError`, so the screen can show a stale banner instead of wiping the data.
 */
export function asyncStateOnError<T>(
  prev: AsyncState<T>,
  trigger: AsyncTrigger,
  error: Error,
): AsyncState<T> {
  if (trigger === "reload" && prev.status === "ready") {
    return { status: "ready", data: prev.data, error: null, staleError: error };
  }
  return { status: "error", data: null, error };
}

function sameDeps(a: readonly unknown[] | null, b: readonly unknown[]): boolean {
  return a !== null && a.length === b.length && a.every((value, index) => Object.is(value, b[index]));
}

/**
 * Run `fetcher` whenever `deps` changes, and expose its loading/ready/error state.
 * A later effect run's result always wins over a slower earlier one.
 */
export function useAsync<T>(
  fetcher: () => Promise<T>,
  deps: readonly unknown[],
): AsyncState<T> & { refreshing: boolean; reload: () => void } {
  const [state, setState] = useState<AsyncState<T>>({ status: "loading", data: null, error: null });
  const [refreshing, setRefreshing] = useState(false);
  const [revision, setRevision] = useState(0);
  const reload = useCallback(() => setRevision((value) => value + 1), []);
  const lastDepsRef = useRef<readonly unknown[] | null>(null);

  useEffect(() => {
    let current = true;
    const trigger: AsyncTrigger = sameDeps(lastDepsRef.current, deps) ? "reload" : "deps";
    lastDepsRef.current = [...deps];
    setState((prev) => {
      const next = asyncStateOnStart(prev, trigger);
      setRefreshing(next.status === "ready");
      return next;
    });
    fetcher().then(
      (data) => {
        if (current) {
          setState({ status: "ready", data, error: null, staleError: null });
          setRefreshing(false);
        }
      },
      (error: unknown) => {
        if (current) {
          const err = error instanceof Error ? error : new Error(String(error));
          setState((prev) => asyncStateOnError(prev, trigger, err));
          setRefreshing(false);
        }
      },
    );
    return () => {
      current = false;
    };
    // `fetcher` is intentionally excluded: callers pass a fresh closure each render and list
    // their real dependencies in `deps` instead.
  }, [...deps, revision]);

  return { ...state, refreshing, reload };
}
