// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The first step of an Azure direct update: choose one of the FDAI installations found in Azure.
// Typing a resource group stays possible for an installation that the search cannot see.
import { useMemo, useState } from "preact/hooks";
import type { AzureDirectInstallation, AzureSubscriptionChoice } from "../api";
import type { AzureSearchState } from "../azure-search";
import { editionName } from "../update-edition";
import { tr, type HubLocale } from "../locale";
import { azureReleaseStanding } from "../release-order";
import { Badge } from "./badge";
import { safeConsoleUrl } from "./installation-summary";

/** A list this long gets a filter box; a shorter one is read at a glance. */
export const FILTER_FROM = 7;

export function installationKey(item: Pick<AzureDirectInstallation, "resource_group" | "subscription_id">): string {
  return `${item.subscription_id}/${item.resource_group}`.toLowerCase();
}

/** Installations that an update changes come first, the ones already on the newest version last. */
export function orderForUpdate(
  items: readonly AzureDirectInstallation[],
  latest: string,
): AzureDirectInstallation[] {
  const rank = (item: AzureDirectInstallation) => {
    const standing = azureReleaseStanding(item.current_release, latest);
    return standing === "update" ? 0 : standing === "latest" ? 2 : 1;
  };
  return [...items].sort(
    (a, b) => rank(a) - rank(b) || a.resource_group.localeCompare(b.resource_group),
  );
}

export function matchesFilter(item: AzureDirectInstallation, filter: string): boolean {
  const words = filter.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const text = [item.resource_group, item.region, item.runtime, item.current_release ?? ""].join(" ").toLowerCase();
  return words.every((word) => text.includes(word));
}

export function describeAzureSearch(
  search: AzureSearchState,
  listed: number,
  updatable: number,
  locale: HubLocale,
): string {
  if (search.phase === "searching") {
    return listed > 0
      ? tr(locale, "Checking Azure again. You can already use this list.", "Azure에서 다시 확인하는 중입니다. 아래 목록은 지금 써도 됩니다.")
      : tr(locale, "Searching Azure for installed FDAI. This takes about 15 seconds.", "Azure에서 설치된 FDAI를 찾고 있습니다. 15초쯤 걸립니다.");
  }
  if (search.phase === "failed") {
    return search.signedOut
      ? tr(
          locale,
          "Azure could not be searched because the Azure CLI is not signed in here. Run 'az login', then search again.",
          "이 PC의 Azure CLI가 로그인되어 있지 않아 찾지 못했습니다. 'az login'을 실행한 뒤 다시 찾으세요.",
        )
      : tr(
          locale,
          `Azure could not be searched (${search.detail}). Search again, or type the resource group.`,
          `Azure에서 찾지 못했습니다(${search.detail}). 다시 찾거나 리소스 그룹을 직접 입력하세요.`,
        );
  }
  if (listed === 0) {
    return search.phase === "done"
      ? tr(
          locale,
          "No FDAI was found in this subscription. If you know the resource group, type it below.",
          "이 구독에서 FDAI를 찾지 못했습니다. 리소스 그룹 이름을 알고 있으면 아래에 입력하세요.",
        )
      : "";
  }
  const count = updatable > 0
    ? tr(locale, `${listed} found, ${updatable} can be updated.`, `${listed}개를 찾았고, ${updatable}개를 업데이트할 수 있습니다.`)
    : tr(locale, `${listed} found.`, `${listed}개를 찾았습니다.`);
  return search.phase === "done" && search.partial
    ? `${count} ${tr(locale, "Part of the Azure list could not be read, so one may be missing.", "Azure 목록 일부를 읽지 못해 빠진 것이 있을 수 있습니다.")}`
    : count;
}

export function noFdaiInGroup(resourceGroup: string, locale: HubLocale): string {
  return tr(
    locale,
    `No FDAI was found in ${resourceGroup}. Check the name and the subscription.`,
    `${resourceGroup}에서 FDAI를 찾지 못했습니다. 이름과 구독을 확인하세요.`,
  );
}

/** Above a list of found installations: how the search stands, and what to search. */
export function AzureSearchBar({
  locale,
  status,
  search,
  loading,
  disabled,
  subscriptions,
  subscriptionId,
  onSubscription,
  filter,
  onFilter,
  onSearch,
}: {
  locale: HubLocale;
  status: string;
  search: AzureSearchState;
  loading: boolean;
  disabled: boolean;
  subscriptions: readonly AzureSubscriptionChoice[];
  subscriptionId: string;
  onSubscription: (id: string) => void;
  /** Null for a list that is short enough to need no filter. */
  filter: string | null;
  onFilter: (value: string) => void;
  onSearch: () => void;
}) {
  const searching = search.phase === "searching";
  return (
    <div class="lc-pick-bar">
      <p class={`lc-pick-status ${search.phase === "failed" ? "is-warn" : ""}`} role="status">
        {(searching || loading) && <span class="lc-pick-spinner" aria-hidden="true" />}
        {status}
      </p>
      <div class="lc-pick-tools">
        {subscriptions.length > 1 && (
          <select
            class="input"
            aria-label={tr(locale, "Subscription to search", "찾을 구독")}
            value={subscriptionId}
            disabled={disabled || searching}
            onChange={(e) => onSubscription(e.currentTarget.value)}
          >
            {subscriptions.map((sub) => (
              <option key={sub.id} value={sub.id}>{sub.name || sub.id}</option>
            ))}
          </select>
        )}
        {filter !== null && (
          <input
            class="input"
            type="search"
            value={filter}
            aria-label={tr(locale, "Filter the list", "목록에서 찾기")}
            placeholder={tr(locale, "Name, region, or version", "이름, 지역, 버전")}
            onInput={(e) => onFilter(e.currentTarget.value)}
          />
        )}
        <button type="button" class="btn" disabled={disabled || searching || loading} onClick={onSearch}>
          {searching ? tr(locale, "Searching...", "찾는 중...") : tr(locale, "Search again", "다시 찾기")}
        </button>
      </div>
    </div>
  );
}

export function AzureInstallationPicker({
  locale,
  installations,
  selectedKey,
  latest,
  runtimeLabel,
  search,
  loading,
  disabled,
  subscriptions,
  subscriptionId,
  onSubscription,
  onSearch,
  onSelect,
}: {
  locale: HubLocale;
  installations: readonly AzureDirectInstallation[];
  selectedKey: string;
  latest: string;
  runtimeLabel: (runtime: string) => string;
  search: AzureSearchState;
  loading: boolean;
  disabled: boolean;
  subscriptions: readonly AzureSubscriptionChoice[];
  subscriptionId: string;
  onSubscription: (id: string) => void;
  onSearch: () => void;
  onSelect: (item: AzureDirectInstallation) => void;
}) {
  const [filter, setFilter] = useState("");
  const ordered = useMemo(() => orderForUpdate(installations, latest), [installations, latest]);
  const filterShown = ordered.length >= FILTER_FROM;
  // The chosen row stays in sight even when the filter no longer matches it.
  const shown = filterShown
    ? ordered.filter((item) => matchesFilter(item, filter) || installationKey(item) === selectedKey)
    : ordered;
  const updatable = ordered.filter((item) => azureReleaseStanding(item.current_release, latest) === "update").length;
  const searching = search.phase === "searching";
  const status = loading
    ? tr(locale, "Loading recorded installations...", "기록된 설치 환경을 불러오는 중...")
    : describeAzureSearch(search, ordered.length, updatable, locale);

  return (
    <fieldset class="lc-pick">
      <legend>{tr(locale, "Choose the FDAI to update", "업데이트할 FDAI 선택")}</legend>
      <AzureSearchBar
        locale={locale}
        status={status}
        search={search}
        loading={loading}
        disabled={disabled}
        subscriptions={subscriptions}
        subscriptionId={subscriptionId}
        onSubscription={onSubscription}
        filter={filterShown ? filter : null}
        onFilter={setFilter}
        onSearch={onSearch}
      />

      {shown.length > 0 && (
        <ul class="lc-pick-list">
          {shown.map((item) => {
            const key = installationKey(item);
            const selected = key === selectedKey;
            const standing = azureReleaseStanding(item.current_release, latest);
            const consoleUrl = safeConsoleUrl(item.console_url);
            return (
              <li key={key} class={selected ? "is-selected" : ""}>
                <label>
                  <input
                    type="radio"
                    name="azure-update-target"
                    checked={selected}
                    disabled={disabled}
                    onChange={() => onSelect(item)}
                  />
                  <span class="lc-pick-name">
                    <strong class="mono">{item.resource_group}</strong>
                    <span class="soft">
                      {[runtimeLabel(item.runtime), item.region, editionName(item.edition, locale)].filter(Boolean).join(" · ")}
                    </span>
                  </span>
                  <span class="lc-pick-version">
                    {standing === "update" ? (
                      <Badge variant="warn">{`v${item.current_release} → v${latest}`}</Badge>
                    ) : standing === "latest" ? (
                      <Badge variant="ok">
                        {tr(locale, `v${item.current_release} · Latest`, `v${item.current_release} · 최신`)}
                      </Badge>
                    ) : (
                      <Badge variant="mute">
                        {item.current_release
                          ? `v${item.current_release}`
                          : tr(locale, "The dry run shows the version", "버전은 드라이런에서 확인")}
                      </Badge>
                    )}
                  </span>
                </label>
                {consoleUrl && (
                  <a
                    href={consoleUrl}
                    target="_blank"
                    rel="noreferrer"
                    aria-label={tr(locale, `Open the Console of ${item.resource_group}`, `${item.resource_group} Console 열기`)}
                  >
                    Console ↗
                  </a>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {filterShown && filter.trim() !== "" && !ordered.some((item) => matchesFilter(item, filter)) && (
        <p class="note">{tr(locale, "Nothing in the list matches.", "목록에 맞는 항목이 없습니다.")}</p>
      )}
    </fieldset>
  );
}
