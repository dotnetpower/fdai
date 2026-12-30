// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

export function isRuleListUpdating(
  searchInput: string,
  appliedSearch: string,
  requestLoading: boolean,
): boolean {
  return requestLoading || searchInput !== appliedSearch;
}