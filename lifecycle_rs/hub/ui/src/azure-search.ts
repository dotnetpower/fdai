// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// One search of an Azure subscription for installed FDAI, shared by the update and the connect page.
import { hubApi, HubApiError, type AzureDirectInstallation } from "./api";
import { describeHubError } from "./hub-errors";
import type { HubLocale } from "./locale";

/** How the search of Azure stands. `found` counts what the last complete search returned. */
export type AzureSearchState =
  | { phase: "idle" }
  | { phase: "searching" }
  | { phase: "done"; found: number; partial: boolean }
  | { phase: "failed"; signedOut: boolean; detail: string };

/** A list searched this recently is shown as it is, without another search. */
const SEARCH_FRESH_MS = 5 * 60_000;
const searchedAt = new Map<string, number>();

export function searchedRecently(subscription: string): boolean {
  return Date.now() - (searchedAt.get(subscription) ?? 0) < SEARCH_FRESH_MS;
}

/** Searches one subscription, or only `rgOnly` in it. `installations` is null when nothing was read. */
export async function runAzureSearch(
  subscription: string,
  rgOnly: string,
  locale: HubLocale,
): Promise<{ state: AzureSearchState; installations: readonly AzureDirectInstallation[] | null }> {
  const rg = rgOnly.trim();
  try {
    const res = await hubApi.discoverAzureInstallations({
      ...(rg ? { resource_group: rg } : {}),
      ...(subscription ? { subscription_id: subscription } : {}),
    });
    const installations = res.installations ?? [];
    const warnings = res.warnings ?? [];
    if (res.discovered_count === 0 && warnings.length > 0) {
      return { state: { phase: "failed", signedOut: false, detail: warnings[0]!.slice(0, 200) }, installations };
    }
    if (!rg) searchedAt.set(subscription, Date.now());
    return { state: { phase: "done", found: res.discovered_count, partial: warnings.length > 0 }, installations };
  } catch (err) {
    return {
      state: {
        phase: "failed",
        signedOut: err instanceof HubApiError && err.reasonCode === "azure_cli_unavailable",
        detail: describeHubError(err, locale),
      },
      installations: null,
    };
  }
}

/** The subscriptions to offer, and the installations of the one that is searched. */
export function installationsOf(
  items: readonly AzureDirectInstallation[],
  subscriptionCount: number,
  subscription: string,
): readonly AzureDirectInstallation[] {
  return subscriptionCount > 1 && subscription
    ? items.filter((item) => !item.subscription_id || item.subscription_id.toLowerCase() === subscription.toLowerCase())
    : items;
}
