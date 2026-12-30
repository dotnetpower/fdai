// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * Typed-confirmation rules for lifecycle commands and destructive confirmation decisions.
 *
 * The operator types a phrase that restates the exact effect (target, scope, duration and
 * bypass scopes). The Hub's own wire contract is narrower: lifecycle commands and suppressions
 * carry `confirmation = <installation id>`, and destructive decisions carry
 * `confirmation = <plan id>` (see `hub_routes.rs`).
 */

export type CommandActionMode = "suppress" | "authority-lowering" | "break-glass" | "lift";

export interface CommandPhraseInput {
  mode: CommandActionMode;
  installationId: string;
  scope: string;
  hours: number;
  bypassScopes: readonly string[];
}

/** Hub cap for break-glass windows (`FDAI_LIFECYCLE_HUB_BREAK_GLASS_MAX_HOURS`, default and maximum 24). */
export const BREAK_GLASS_MAX_HOURS = 24;
/** Cap for suppressions and authority-lowering windows. */
export const COMMAND_MAX_HOURS = 720;

export function commandMaxHours(mode: CommandActionMode): number {
  return mode === "break-glass" ? BREAK_GLASS_MAX_HOURS : COMMAND_MAX_HOURS;
}

export function clampCommandHours(raw: string, max: number = COMMAND_MAX_HOURS): number {
  return Math.max(1, Math.min(max, Number.parseInt(raw, 10) || 2));
}

export function commandConfirmationPhrase(input: CommandPhraseInput): string {
  const id = input.installationId.trim();
  const scope = input.scope.trim();
  switch (input.mode) {
    case "suppress":
      return `suppress ${id} ${scope} for ${input.hours}h`;
    case "lift":
      return `lift suppression ${id} ${scope}`;
    case "authority-lowering":
      return `command authority-lowering ${id} ${scope} for ${input.hours}h`;
    case "break-glass": {
      const bypass = input.bypassScopes.length > 0 ? input.bypassScopes.join(",") : "none";
      return `command break-glass ${id} ${scope} bypass ${bypass} for ${input.hours}h`;
    }
  }
}

/** The value the Hub validates for suppressions, lifts and lifecycle commands. */
export function commandWireConfirmation(installationId: string): string {
  return installationId.trim();
}

/**
 * Stable command id across retries of the same command: a retry after an uncertain outcome must
 * not issue a second command. A changed request gets a new id.
 */
export function commandSignature(parts: Readonly<Record<string, unknown>>): string {
  return JSON.stringify(Object.keys(parts).sort().map((key) => [key, parts[key]]));
}

export function reuseOrCreateCommandId(
  pending: { signature: string; commandId: string } | null,
  signature: string,
  create: () => string,
): { signature: string; commandId: string } {
  if (pending && pending.signature === signature) return pending;
  return { signature, commandId: create() };
}

export interface DecisionRequirement {
  /** Text the operator must type. */
  typed: string;
  /** Whether a "fill reviewed confirmation" shortcut is allowed. */
  allowFill: boolean;
}

/**
 * A destructive "confirm" (replace, delete or uninstall) always requires typing the
 * installation id by hand; a non-destructive "hold" may use the reviewed phrase shortcut.
 */
export function decisionRequirement(
  decision: "confirm" | "hold",
  item: { installation_id: string; plan_id: string },
): DecisionRequirement {
  if (decision === "confirm") return { typed: item.installation_id, allowFill: false };
  return { typed: `hold ${item.installation_id} ${item.plan_id}`, allowFill: true };
}


/**
 * The Hub now defaults omitted proposal safety flags to `false`, so a proposal that did not
 * explicitly report every check must not be confirmed from the UI (hold remains available).
 */
export function confirmationSafetyChecksPassed(item: {
  foundation_ownership_verified?: boolean | null;
  within_local_envelope?: boolean | null;
  dry_run_succeeded?: boolean | null;
}): boolean {
  return (
    item.foundation_ownership_verified === true &&
    item.within_local_envelope === true &&
    item.dry_run_succeeded === true
  );
}
