// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The FDAI environments this Hub found or installed in Azure, one row each. The row leads with
// the console; an update is offered only when the environment's own channel has a newer version.
import { useRef } from "preact/hooks";
import type { AzureDirectInstallation } from "../api";
import { safeConsoleUrl } from "./installation-summary";
import { tr, type HubLocale } from "../locale";
import { azureReleaseStanding } from "../release-order";
import { deployPath } from "../router";
import { Badge } from "./badge";
import { Link } from "./link";
import { useDisclosurePanel } from "./use-disclosure-panel";

function VersionBadge({ item, latest, locale }: { item: AzureDirectInstallation; latest: string; locale: HubLocale }) {
  const current = item.current_release;
  switch (azureReleaseStanding(current, latest)) {
    case "update":
      return <Badge variant="warn">{`v${current} → v${latest}`}</Badge>;
    case "latest":
      return <Badge variant="ok">{tr(locale, `v${current} · Latest`, `v${current} · 최신`)}</Badge>;
    case "unverified":
      return <Badge variant="mute">{tr(locale, `v${current} · Update check unavailable`, `v${current} · 최신 여부 확인 불가`)}</Badge>;
    default:
      return <Badge variant="mute">{tr(locale, "Version unknown", "버전 확인 불가")}</Badge>;
  }
}

function AzureInstallationRow({ item, latest, locale }: { item: AzureDirectInstallation; latest: string; locale: HubLocale }) {
  const noDialog = useRef<HTMLDialogElement>(null);
  const menu = useDisclosurePanel(item.resource_group, noDialog);
  const channel = item.channel || "RELEASE";
  const consoleUrl = safeConsoleUrl(item.console_url);
  const updateHref = deployPath({
    mode: "upgrade",
    rg: item.resource_group,
    release: latest || undefined,
    channel,
  });
  const hasUpdate = azureReleaseStanding(item.current_release, latest) === "update";
  return (
    <li class="lc-env-row">
      <div class="lc-env-name">
        <strong>{item.resource_group}</strong>
        <span class="soft">
          {[item.runtime.toUpperCase(), item.region].filter(Boolean).join(" · ")}
        </span>
      </div>
      <VersionBadge item={item} latest={latest} locale={locale} />
      <div class="lc-row-actions">
        {hasUpdate && (
          <Link href={updateHref} class="btn">{tr(locale, "Update", "업데이트")}</Link>
        )}
        {consoleUrl && (
          <a href={consoleUrl} target="_blank" rel="noreferrer" class="btn" title={consoleUrl}>
            {tr(locale, "Open Console", "Console 열기")}
          </a>
        )}
        <div class="lc-more">
          <button
            type="button"
            class="btn lc-more-btn"
            ref={menu.triggerRef}
            aria-expanded={menu.open}
            aria-label={tr(locale, `More for ${item.resource_group}`, `${item.resource_group} 더 보기`)}
            onClick={menu.toggle}
          >
            <span aria-hidden="true">⋯</span>
          </button>
          {menu.open && (
            <div class="lc-more-panel" ref={menu.panelRef}>
              <Link href={updateHref}>{tr(locale, "Change version", "버전 변경")}</Link>
              {item.runtime === "aks" && (
                <Link href={deployPath({ mode: "enroll", installation: item.resource_group, channel })}>
                  {tr(locale, "Connect AKS agent", "AKS 에이전트 연결")}
                </Link>
              )}
            </div>
          )}
        </div>
      </div>
    </li>
  );
}

export function AzureInstallationList({
  items,
  latestForChannel,
  locale,
}: {
  items: readonly AzureDirectInstallation[];
  latestForChannel: (channel: string) => string;
  locale: HubLocale;
}) {
  return (
    <ul class="lc-env-list" aria-label={tr(locale, "FDAI installed in Azure", "Azure에 설치된 FDAI")}>
      {items.map((item) => (
        <AzureInstallationRow
          key={item.resource_group}
          item={item}
          latest={latestForChannel(item.channel || "RELEASE")}
          locale={locale}
        />
      ))}
    </ul>
  );
}
