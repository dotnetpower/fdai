import { useCallback, useEffect, useState } from "preact/hooks";

export type AsyncState<T> =
  | { status: "loading"; data: null; error: null }
  | { status: "ready"; data: T; error: null }
  | { status: "error"; data: null; error: Error };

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

  useEffect(() => {
    let current = true;
    // Preserve ready content across manual reloads to avoid full-screen skeleton flicker.
    setState((prev) => {
      if (prev.status === "ready") {
        setRefreshing(true);
        return prev;
      }
      setRefreshing(false);
      return { status: "loading", data: null, error: null };
    });
    fetcher().then(
      (data) => {
        if (current) {
          setState({ status: "ready", data, error: null });
          setRefreshing(false);
        }
      },
      (error: unknown) => {
        if (current) {
          setState({
            status: "error",
            data: null,
            error: error instanceof Error ? error : new Error(String(error)),
          });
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
