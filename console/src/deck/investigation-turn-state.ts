// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { WorkProgressShape } from "./backend-types";
import type { Turn } from "./command-deck-presenters";

export interface InvestigationFlowPosition {
  readonly inFlow: boolean;
  readonly continuation: boolean;
  readonly start: boolean;
  readonly end: boolean;
}

export function investigationFlowPosition(
  turns: readonly Turn[],
  index: number,
): InvestigationFlowPosition {
  const inFlow = turnContinuesInvestigation(turns, index);
  const continuation = inFlow && !isInvestigationTurn(turns[index]);
  return {
    inFlow,
    continuation,
    start: inFlow && !turnContinuesInvestigation(turns, index - 1),
    end: inFlow && !turnContinuesInvestigation(turns, index + 1),
  };
}

export function investigationFlowHasTerminalAnswer(
  turns: readonly Turn[],
  index: number,
): boolean {
  if (!isInvestigationTurn(turns[index])) return false;
  let cursor = index + 1;
  while (isInvestigationTurn(turns[cursor])) cursor += 1;
  const answer = turns[cursor];
  return answer?.role === "deck" && answer.terminal === true &&
    answer.kind !== "activity" &&
    !(answer.kind === "message" && answer.source === "investigation");
}

/** The first activity turn of a flow carries the turn-wide plan, limits, and context receipt. */
export function isInvestigationLead(turns: readonly Turn[], index: number): boolean {
  if (turns[index]?.kind !== "activity") return false;
  for (let cursor = index - 1; isInvestigationTurn(turns[cursor]); cursor -= 1) {
    if (turns[cursor]?.kind === "activity") return false;
  }
  return true;
}

/**
 * A pinned plan names how many reads the turn runs, so a pause between waves isn't the end of the
 * observed work. Without a pin, the observed reads are all the work there is, except while only
 * planning model calls have been observed: the plan is still being made, so a pause between calls
 * isn't the end of the work either.
 */
export function plannedReadsObserved(
  turns: readonly Turn[],
  turnIds: ReadonlySet<string>,
  shape: WorkProgressShape | undefined,
): boolean {
  const observedTurns = turns.filter((turn) => turnIds.has(turn.id));
  const activities = observedTurns.flatMap((turn) => turn.activities ?? []);
  if (!shape) {
    const onlyModelCalls = activities.length > 0 &&
      activities.every((activity) => activity.kind === "model_call") &&
      observedTurns.every((turn) => (turn.branches ?? []).length === 0);
    return !onlyModelCalls;
  }
  const reads = new Set(activities
    .filter((activity) => activity.execution?.inputKind === "query")
    .map((activity) => activity.activityId));
  return reads.size >= shape.planned_reads;
}

function turnContinuesInvestigation(turns: readonly Turn[], index: number): boolean {
  const turn = turns[index];
  if (!turn) return false;
  if (isInvestigationTurn(turn)) return true;
  return turn.role === "deck" && isInvestigationTurn(turns[index - 1]);
}

function isInvestigationTurn(turn: Turn | undefined): boolean {
  return turn?.kind === "activity" ||
    (turn?.kind === "message" && turn.source === "investigation");
}

export function settleInvestigationTurn(
  turns: readonly Turn[],
  turnId: string,
): readonly Turn[] {
  return turns.map((turn) => turn.id === turnId
    ? { ...turn, streaming: false, terminal: true }
    : turn);
}

export function settleInvestigationTurns(
  turns: readonly Turn[],
  turnIds: ReadonlySet<string>,
): readonly Turn[] {
  return turns.map((turn) => turnIds.has(turn.id)
    ? { ...turn, streaming: false, terminal: true }
    : turn);
}

export function investigationTurnsAreSettled(
  turns: readonly Turn[],
  turnIds: ReadonlySet<string>,
): boolean {
  const observedTurns = turns.filter((turn) => turnIds.has(turn.id));
  return observedTurns.length === turnIds.size && observedTurns.every((turn) =>
    (turn.activities ?? []).every((activity) =>
      activity.status !== "pending" && activity.status !== "running") &&
    (turn.branches ?? []).every((branch) =>
      branch.status !== "pending" && branch.status !== "running"));
}
