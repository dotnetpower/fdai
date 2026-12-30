// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import "./login-backdrop.css";

/** Root class of the decorative sign-in backdrop; `login-backdrop.css` owns every visual rule. */
export const LOGIN_BACKDROP_CLASS = "rh-login-aurora";

/**
 * Presentation-only layers, back to front. Every space-separated token maps to a
 * `.rh-login-aurora__<token>` rule in the stylesheet.
 */
export const LOGIN_BACKDROP_LAYERS = [
  "orb orb--teal",
  "orb orb--violet",
  "orb orb--rose",
  "orb orb--sky",
  "veil",
  "stars",
  "grain",
  "vignette",
] as const;

/**
 * Appends the decorative aurora layer after the application root and returns its disposer.
 *
 * The layer is hidden by default and becomes visible only while the shared auth gate marks the
 * preceding `#app` root as `.auth-shell`, so mounting it never changes the authenticated
 * application. It carries no text, no focusable content and no inline style (the Hub serves
 * `style-src 'self'`), and is removed from the accessibility tree with `aria-hidden`.
 * Mounting again replaces a previous layer instead of stacking a duplicate.
 */
export function mountLoginBackdrop(doc: Document = document): () => void {
  doc.querySelector(`.${LOGIN_BACKDROP_CLASS}`)?.remove();
  const layer = doc.createElement("div");
  layer.className = LOGIN_BACKDROP_CLASS;
  layer.setAttribute("aria-hidden", "true");
  for (const tokens of LOGIN_BACKDROP_LAYERS) {
    const part = doc.createElement("span");
    part.className = tokens.split(" ").map((token) => `${LOGIN_BACKDROP_CLASS}__${token}`).join(" ");
    layer.append(part);
  }
  doc.body.append(layer);
  return () => layer.remove();
}
