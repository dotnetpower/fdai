// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/** Return how many already-paced deltas the UI may paint in one frame. */
export function streamPaintBatchSize(backlog: number): number {
  if (backlog > 24) return 3;
  if (backlog > 8) return 2;
  return 1;
}

/** Drain one visual frame while preserving byte-for-byte answer order. */
export function drainStreamPaint(queue: string[]): string {
  return queue.splice(0, streamPaintBatchSize(queue.length)).join("");
}

/** Drain one terminal-only visual chunk per display frame. */
export function drainTerminalReveal(queue: string[]): string {
  return queue.shift() ?? "";
}

/** Return whether terminal completion must not wait for display frames. */
export function shouldFlushStreamPaintSynchronously(
  visibilityState: string,
  focused: boolean,
  validatedAdvisory: boolean = false,
): boolean {
  return validatedAdvisory || visibilityState === "hidden" || !focused;
}

/** Drain every paced delta when no visible frame can be relied on. */
export function flushStreamPaint(queue: string[]): string {
  return queue.splice(0).join("");
}

/** Display frames a terminal-only answer may spend on its reveal, under half a second at 60 Hz. */
export const MAX_TERMINAL_REVEAL_FRAMES = 24;

/** Split a terminal-only canonical answer into bounded visual deltas. This is
 * presentation pacing only: joining the chunks reproduces the received answer
 * byte-for-byte. */
export function terminalRevealChunks(text: string): string[] {
  const tokens = text.match(/\S+\s*/g) ?? (text.length > 0 ? [text] : []);
  const tokensPerChunk = Math.max(1, Math.ceil(tokens.length / MAX_TERMINAL_REVEAL_FRAMES));
  const chunks: string[] = [];
  for (let index = 0; index < tokens.length; index += tokensPerChunk) {
    chunks.push(tokens.slice(index, index + tokensPerChunk).join(""));
  }
  return chunks;
}
