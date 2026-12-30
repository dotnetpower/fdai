// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { BackendTurn } from "./backend";
import type { Turn } from "./command-deck-presenters";

/** Project rendered turns into the bounded history sent to the Operator API. */
export function backendHistoryForTurns(turns: readonly Turn[]): BackendTurn[] {
  return turns
    .filter((turn) => turn.kind !== "activity")
    .map((turn) => ({
      role: turn.role === "operator" ? "user" : "assistant",
      content: turn.groundingText ?? turn.text,
      ...(turn.source ? { source: turn.source } : {}),
      ...(turn.semanticReceipt?.request_id
        ? {
            semanticRequestId: turn.semanticReceipt.request_id,
            semanticDisposition: turn.semanticReceipt.disposition,
          }
        : {}),
      ...(turn.adaptiveAnswer ? {
        adaptiveAnswer: turn.adaptiveAnswer,
        semanticDisposition: turn.semanticReceipt?.disposition ?? "advisory_response",
      } : {}),
      ...(turn.resourceContext ? { resourceContext: turn.resourceContext } : {}),
      ...(turn.evidenceFreshnessContext
        ? { evidenceFreshnessContext: turn.evidenceFreshnessContext }
        : {}),
      ...(turn.conversationBinding
        ? { conversationBinding: turn.conversationBinding }
        : {}),
    }));
}
