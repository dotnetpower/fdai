// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * Unpredictable identifier from the browser's cryptographic generator.
 *
 * `crypto.randomUUID` exists only in secure contexts; `getRandomValues` also works when the
 * console is opened over plain HTTP on a private address.
 */
export function randomId(): string {
  const bytes = globalThis.crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}
