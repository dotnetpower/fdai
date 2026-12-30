// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { ComponentChildren } from "preact";
import { useEffect, useState } from "preact/hooks";
import { hubApi, request, type AzureDirectInstallation } from "../api";
import { releaseChannelsFor } from "../channels";
import { useAsync } from "../hooks/use-async";
import { releaseStateLabel, tr, useHubLocale } from "../locale";
import { compareSemver } from "../release-order";
import { deployPath } from "../router";
import {
  hasCatalogTrustSource, type ReleaseCatalogPreview, type ReleaseConnection,
} from "../routes/release-connection";
import { AsyncBoundary } from "./async-boundary";
import { Badge } from "./badge";
import { ChannelBadges, ChannelSummary } from "./channel-badges";
import { Link } from "./link";

function LocalCatalogStatus({ title, connection }: {
  title: string; connection: ReleaseConnection;
}) {
  const [locale] = useHubLocale();
  const [selectedChannel, setSelectedChannel] = useState<string | null>(null);
  const [azureInstalls, setAzureInstalls] = useState<readonly AzureDirectInstallation[]>([]);
  const preview = useAsync(() => request<ReleaseCatalogPreview>(
    "/v1/release-hub/catalog", { signal: AbortSignal.timeout(10_000) },
  ), [connection.endpoint]);

  const hasPreviewReleases =
    preview.status === "ready" &&
    Array.isArray(preview.data.releases) &&
    preview.data.releases.length > 0;

  useEffect(() => {
    if (!hasPreviewReleases) {
      setAzureInstalls([]);
      return;
    }
    let active = true;
    void hubApi
      .listAzureInstallations()
      .then((res) => {
        if (active) setAzureInstalls(res.installations ?? []);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [hasPreviewReleases]);

  const primaryRg = azureInstalls[0]?.resource_group;
  const highestInstalledVersion = azureInstalls
    .map((item) => item.current_release ?? "")
    .filter(Boolean)
    .sort((a, b) => compareSemver(b, a))[0] ?? "";

  return <div class="catalog-page">
    <div class="m-head">
      <h1>{title}</h1>
      <button class="btn" type="button" disabled={preview.status === "loading" || preview.refreshing}
        onClick={preview.reload}>{tr(locale, "Refresh preview", "조회 결과 새로고침")}</button>
    </div>
    <section class="callout" aria-label={tr(locale, "Catalog setup required", "카탈로그 구성 필요")}>
      <strong>{tr(locale, "Trusted catalog is not configured", "신뢰된 카탈로그가 구성되지 않았습니다")}</strong>
      <p>{tr(locale,
        "The Release Hub connection supports read-only registration previews. Updates and available releases require an independently configured catalog trust profile; an endpoint alone does not grant trust.",
        "Release Hub 연결로 등록 목록을 읽기 전용으로 조회할 수 있습니다. 중앙 자동 에이전트 업그레이드에는 별도 카탈로그 신뢰 프로필이 필요합니다. 주소만 설정해도 신뢰가 부여되지는 않습니다.")}</p>
      <p class="note">{tr(locale,
        "Local Azure Direct Update: You can still update existing ACA/AKS resource groups directly below — fdai-hub verifies the release signature during update execution.",
        "로컬 Azure 직접 업데이트 안내: 이미 설치된 ACA/AKS 환경은 별도 신뢰 프로필 없이도 아래 'Azure 업데이트 →'에서 실행 시 서명 검증과 함께 바로 업데이트할 수 있습니다.")}</p>
      <p><Link href="/catalog">{tr(locale, "Review Release Hub connection and trust setup",
        "Release Hub 연결 및 신뢰 구성 확인")}</Link></p>
    </section>
    <p>{tr(locale, "Current source", "현재 조회 대상")}:{" "}
      <code class="wrap-anywhere">{connection.endpoint}</code></p>
    <AsyncBoundary state={preview}>
      {raw => { const releases = Array.isArray(raw.releases) ? raw.releases : [];
        const data = { ...raw, releases, release_count: Number(raw.release_count ?? releases.length) };
        return <section aria-label={tr(locale, "Unverified catalog preview", "검증되지 않은 카탈로그 조회 결과")}>
        <h2 class="panel-title">{tr(locale, "Registered releases, not approved updates",
          "등록된 릴리스 목록이며 승인된 업데이트가 아닙니다")}</h2>
        {data.error && <p class="banner fail" role="alert">{tr(locale,
          `Release Hub preview could not be read (${data.error}).`,
          `Release Hub 미리보기를 불러오지 못했습니다 (${data.error}).`)}</p>}
        <p>{tr(locale, "Registered releases", "등록된 릴리스")}: {data.release_count}</p>
        <ChannelSummary
          channels={data.channels}
          selectedChannel={selectedChannel}
          onSelectChannel={setSelectedChannel}
          devChannelEnabled={data.dev_channel_enabled}
        />
        {(() => {
          const visibleReleases = selectedChannel
            ? data.releases.filter(release => releaseChannelsFor(release.id, data).includes(selectedChannel))
            : data.releases;
          if (data.releases.length === 0) {
            return <p class="empty">{tr(locale, "No releases registered in the selected Release Hub.",
              "선택한 Release Hub에 등록된 릴리스가 없습니다.")}</p>;
          }
          if (visibleReleases.length === 0) {
            return <p class="note">{tr(
              locale,
              `No releases currently assigned to ${selectedChannel}.`,
              `${selectedChannel} 채널에 등록된 릴리스가 없습니다.`,
            )}</p>;
          }
          // One release gets the primary action; the rest stay available without competing for attention.
          const newestPublished = visibleReleases.find(release => release.state === "published")?.id;
          return <ul class="release-preview-list">{visibleReleases.map(release => {
            const detail = data.release_details?.[release.id];
            const channels = releaseChannelsFor(release.id, data);
            const primaryChannel = selectedChannel ?? channels[channels.length - 1] ?? "RELEASE";
            const matchedInstalls = azureInstalls.filter(
              (item) => item.current_release === release.id,
            );
            const isUpgradeFromInstalled =
              Boolean(highestInstalledVersion) &&
              compareSemver(release.id, highestInstalledVersion) > 0;
            return <li key={release.id} class="release-preview-item lc-preview-row">
              <div class="lc-preview-main">
                <code>{release.id}</code> ({releaseStateLabel(release.state, locale)})
                <ChannelBadges channels={channels} />
                {matchedInstalls.length > 0 && (
                  <Badge variant="ok">
                    {tr(
                      locale,
                      `Installed (${matchedInstalls.map((m) => m.resource_group).join(", ")})`,
                      `현재 설치됨 (${matchedInstalls.map((m) => m.resource_group).join(", ")})`,
                    )}
                  </Badge>
                )}
                {matchedInstalls.length === 0 && isUpgradeFromInstalled && (
                  <Badge variant="info">
                    {tr(
                      locale,
                      `Upgrade from v${highestInstalledVersion}`,
                      `v${highestInstalledVersion}에서 업데이트 가능`,
                    )}
                  </Badge>
                )}
                {detail?.stencil_id && <span class="soft">
                  {" · "}{detail.stencil_id} · {detail.enabled_workloads.length} {tr(locale, "workloads", "워크로드")} · {detail.enabled_panel_count} {tr(locale, "menus", "메뉴")}
                  {detail.digest_verified === false ? ` · ⚠ ${tr(locale, "OCI digests unverified", "OCI 다이제스트 미검증")}` : ""}
                </span>}
              </div>
              {release.state === "published" && (
                <div class="lc-row-actions">
                  <Link href={deployPath({ mode: "bootstrap", release: release.id, channel: primaryChannel })} class="btn">
                    {tr(locale, "Install new →", "신규 설치 →")}
                  </Link>
                  <Link
                    href={deployPath({
                      mode: "upgrade",
                      release: release.id,
                      channel: primaryChannel,
                      rg: primaryRg,
                    })}
                    class={release.id === newestPublished ? "btn primary" : "btn"}
                  >
                    {tr(locale, "Update Azure →", "Azure 업데이트 →")}
                  </Link>
                </div>
              )}
            </li>;
          })}</ul>;
        })()}
        {data.expired && <p class="note">{tr(locale,
          "The export metadata is expired. A preview never renews it or makes it eligible for import.",
          "내보내기 메타데이터의 유효기간이 만료되었습니다. 조회만으로 갱신되거나 가져오기가 허용되지는 않습니다.")}</p>}
        <p class="note">{tr(locale,
          "No signature, build, update eligibility, or deployment is verified by this preview.",
          "이 조회 결과는 서명, 빌드, 업데이트 적격성이나 배포 완료를 검증하지 않습니다.")}</p>
      </section>; }}
    </AsyncBoundary>
  </div>;
}

export function CatalogSourceBoundary({ title, children }: {
  title: string; children: ComponentChildren;
}) {
  const boundary = useAsync(async () => {
    const [connection, setup] = await Promise.all([
      request<ReleaseConnection>("/v1/release-hub/connection", { signal: AbortSignal.timeout(10_000) }),
      hubApi.getSetupStatus().catch(() => null),
    ]);
    return { connection, catalogConfigured: Boolean(setup?.catalog_configured) };
  }, []);
  return <AsyncBoundary state={boundary}>
    {({ connection, catalogConfigured }) =>
      hasCatalogTrustSource(connection) || catalogConfigured
        ? children
        : <LocalCatalogStatus title={title} connection={connection} />}
  </AsyncBoundary>;
}
