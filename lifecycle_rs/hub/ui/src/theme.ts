// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

export type HubTheme = "light" | "dark";

export const HUB_THEME_STORAGE_KEY = "fdai-hub-theme";

interface ThemeEnvironment {
  readSaved?: () => string | null;
  prefersDark?: () => boolean;
}

function defaultReadSaved(): string | null {
  try {
    return typeof localStorage !== "undefined" ? localStorage.getItem(HUB_THEME_STORAGE_KEY) : null;
  } catch {
    return null;
  }
}

function defaultPrefersDark(): boolean {
  try {
    return typeof window !== "undefined" && typeof window.matchMedia === "function"
      && window.matchMedia("(prefers-color-scheme: dark)").matches;
  } catch {
    return false;
  }
}

/**
 * The one theme resolver shared by the sign-in screen and the operator app: an explicit saved
 * choice wins, otherwise the OS colour-scheme preference, otherwise light.
 */
export function resolveInitialTheme(env: ThemeEnvironment = {}): HubTheme {
  const saved = (env.readSaved ?? defaultReadSaved)();
  if (saved === "dark" || saved === "light") return saved;
  return (env.prefersDark ?? defaultPrefersDark)() ? "dark" : "light";
}

export function persistTheme(next: HubTheme): void {
  try {
    if (typeof localStorage !== "undefined") localStorage.setItem(HUB_THEME_STORAGE_KEY, next);
  } catch {
    // Ignore storage access errors.
  }
}
