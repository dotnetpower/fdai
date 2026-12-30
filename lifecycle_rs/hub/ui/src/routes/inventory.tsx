// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useState } from "preact/hooks";
import { hubApi } from "../api";
import { AsyncBoundary } from "../components/async-boundary";
import { CatalogSourceBoundary } from "../components/catalog-source-boundary";
import { ChannelBadges, ChannelSummary } from "../components/channel-badges";
import { Link } from "../components/link";
import { formatOptionalCount, formatOptionalTimestamp } from "../format";
import { useAsync } from "../hooks/use-async";
import { tr, useHubLocale } from "../locale";
import { compareSemver } from "../release-order";
import { deployPath, installationPath } from "../router";

function InventoryHeader({ title, reload, loading }: {
  title: string; reload: () => void; loading: boolean;
}) {
  const [locale] = useHubLocale();
  return <div class="m-head">
    <h1>{title}</h1>
    <button type="button" class="btn" disabled={loading} onClick={reload}>
      {tr(locale, "Refresh", "새로 고침")}
    </button>
  </div>;
}

export function ReleasesPage() {
  const [locale] = useHubLocale();
  return (
    <CatalogSourceBoundary title={tr(locale, "Available releases", "사용 가능한 릴리스")}>
      <TrustedReleasesPage />
    </CatalogSourceBoundary>
  );
}

function TrustedReleasesPage() {
  const [locale] = useHubLocale();
  const [selectedChannel, setSelectedChannel] = useState<string | null>(null);
  const inventory = useAsync(() => hubApi.listReleases(), []);
  return <div class="inventory-page">
    <InventoryHeader title={tr(locale, "Available releases", "사용 가능한 릴리스")} reload={inventory.reload}
      loading={inventory.status === "loading" || inventory.refreshing} />
    <div class="callout">
      <strong>{tr(locale, "Locally adopted catalog releases", "로컬에 채택된 카탈로그 릴리스")}</strong>
      <p>{tr(
        locale,
        "Reads the locally accepted signed catalog and rechecks its pin, signature, and expiry. To inspect all live releases published on Release Hub or sync newer versions, visit Release Hub & Trust.",
        "로컬에 채택된 서명 카탈로그를 읽어 고정값·서명·만료 여부를 재확인합니다. Release Hub에 발행된 전체 실시간 릴리스를 보거나 최신 버전을 동기화하려면 Release Hub · 신뢰 화면을 확인하세요.",
      )}{" "}
        <Link href="/catalog">
          {tr(locale, "Open Release Hub & Trust →", "Release Hub · 신뢰 열기 →")}
        </Link>
      </p>
    </div>
    <AsyncBoundary state={inventory}>
      {({ releases, dev_channel_enabled }) => {
        if (releases.length === 0) {
          return <p class="empty">{tr(locale, "The verified catalog contains no releases.", "검증된 카탈로그에 릴리스가 없습니다.")}</p>;
        }
        const orderedReleases = [...releases].sort((a, b) => compareSemver(b.release_id, a.release_id));
        const channelMap: Record<string, string[]> = {};
        for (const rel of orderedReleases) {
          for (const ch of rel.channels) {
            (channelMap[ch] ??= []).push(rel.release_id);
          }
        }
        const visibleReleases = selectedChannel
          ? orderedReleases.filter((rel) => rel.channels.includes(selectedChannel))
          : orderedReleases;
        return <>
          <ChannelSummary
            channels={channelMap}
            selectedChannel={selectedChannel}
            onSelectChannel={setSelectedChannel}
            devChannelEnabled={dev_channel_enabled}
          />
          {visibleReleases.length === 0
            ? <p class="note">{tr(locale, `No releases currently assigned to ${selectedChannel}.`, `${selectedChannel} 채널에 속한 릴리스가 없습니다.`)}</p>
            : visibleReleases.map(release => {
                const primaryChannel = selectedChannel ?? release.channels[release.channels.length - 1] ?? "RELEASE_CANDIDATE";
                const installedCount = release.installed_count ?? 0;
                const targetedCount = release.targeted_count ?? 0;
                return <section class="catalog-panel lc-release-card" key={release.release_id}
                  aria-label={`${tr(locale, "Release", "릴리스")} ${release.release_id}`}>
                  <div class="lc-release-card-head">
                    <div>
                      <div class="lc-title-chips">
                        <h2 class="panel-title">{tr(locale, "Release", "릴리스")} v{release.release_id}</h2>
                        <ChannelBadges channels={release.channels} />
                        {release.platform_tag && <span class="badge">{release.platform_tag}</span>}
                      </div>
                      <div class="lc-adoption-chips">
                        <span class={`badge${installedCount > 0 ? " ok" : ""}`}>
                          {tr(locale, `Installed: ${installedCount}`, `실제 설치됨: ${installedCount}곳`)}
                        </span>
                        <span class={`badge${targetedCount > 0 ? " info" : ""}`}>
                          {tr(locale, `Planned: ${targetedCount}`, `계획 발급됨: ${targetedCount}곳`)}
                        </span>
                        <span class="badge">
                          {tr(locale, `${release.images.length} images`, `이미지 ${release.images.length}개`)}
                        </span>
                      </div>
                    </div>
                    <div class="acts">
                      <Link
                        href={deployPath({ mode: "bootstrap", release: release.release_id, channel: primaryChannel })}
                        class="btn primary"
                      >
                        {tr(locale, "Install new in Azure →", "이 버전으로 신규 설치 →")}
                      </Link>
                      <Link
                        href={deployPath({ mode: "upgrade", release: release.release_id, channel: primaryChannel })}
                        class="btn"
                      >
                        {tr(locale, "Issue upgrade Plan", "기존 환경 계획 발급")}
                      </Link>
                    </div>
                  </div>
                  {(release.installed_installation_ids?.length || release.targeted_installation_ids?.length) ? (
                    <div class="lc-release-fleet-links">
                      {release.installed_installation_ids && release.installed_installation_ids.length > 0 && (
                        <span>
                          <strong>{tr(locale, "Running on:", "실행 중인 환경:")}</strong>{" "}
                          {release.installed_installation_ids.map((id, idx) => (
                            <span key={id}>
                              {idx > 0 ? ", " : ""}
                              <Link href={installationPath(id)}>{id}</Link>
                            </span>
                          ))}
                        </span>
                      )}
                      {release.targeted_installation_ids && release.targeted_installation_ids.length > 0 && (
                        <span>
                          <strong>{tr(locale, "Targeted by Plan:", "계획 대상 환경:")}</strong>{" "}
                          {release.targeted_installation_ids.map((id, idx) => (
                            <span key={id}>
                              {idx > 0 ? ", " : ""}
                              <Link href={installationPath(id)}>{id}</Link>
                            </span>
                          ))}
                        </span>
                      )}
                    </div>
                  ) : null}
                  <dl class="catalog-trust">
                    <dt>{tr(locale, "Manifest digest", "매니페스트 다이제스트")}</dt><dd class="mono inventory-value">{release.digest}</dd>
                    <dt>{tr(locale, "Source commit", "소스 커밋")}</dt><dd class="mono inventory-value">{release.source_commit}</dd>
                    <dt>{tr(locale, "Schema target", "대상 스키마")}</dt><dd>{release.schema_target ?? tr(locale, "Not declared", "선언되지 않음")}</dd>
                    <dt>{tr(locale, "Tolerated schema", "허용 스키마 범위")}</dt><dd>{release.schema_range
                      ? tr(
                          locale,
                          `${release.schema_range.minimum} to ${release.schema_range.maximum}`,
                          `${release.schema_range.minimum} ~ ${release.schema_range.maximum}`,
                        )
                      : tr(locale, "Not declared", "선언되지 않음")}</dd>
                  </dl>
                  <details>
                    <summary>{tr(
                      locale,
                      `Inspect component images and recall notices for ${release.release_id}`,
                      `${release.release_id}의 컴포넌트 이미지 및 회수 공지 확인`,
                    )}</summary>
                    <div class="table-scroll"><table class="t">
                      <caption>{tr(locale, `Image digests for ${release.release_id}`, `${release.release_id} 이미지 다이제스트`)}</caption>
                      <thead><tr>
                        <th scope="col">{tr(locale, "Section", "영역")}</th>
                        <th scope="col">{tr(locale, "Component", "컴포넌트")}</th>
                        <th scope="col">{tr(locale, "Image digest", "이미지 다이제스트")}</th>
                      </tr></thead>
                      <tbody>{release.images.map(image => <tr key={`${image.section}/${image.component}`}>
                        <td>{image.section}</td><td>{image.component}</td>
                        <td class="mono inventory-value">{image.image_digest}</td>
                      </tr>)}</tbody>
                    </table></div>
                    <p class="note">{tr(
                      locale,
                      "Release recall notices are historical facts, not an eligibility decision. The planner also checks capability recalls and installation constraints.",
                      "릴리스 회수 공지는 이력 사실이며 그 자체로 적격성 판정이 아닙니다. 플래너는 기능 회수와 설치 제약 조건도 함께 검사합니다.",
                    )}</p>
                    {release.recall_notices.length === 0
                      ? <p class="note">{tr(locale, "No release-scoped recall notices in this catalog.", "이 카탈로그에 릴리스 단위 회수 공지가 없습니다.")}</p>
                      : <ul>{release.recall_notices.map(notice => <li key={notice.sequence}>
                        {tr(locale, "Sequence", "시퀀스")} {notice.sequence}: {notice.action}
                        <div class="mono inventory-value">{notice.notice_digest}</div>
                      </li>)}</ul>}
                  </details>
                </section>;
              })}
        </>;
      }}
    </AsyncBoundary>
  </div>;
}

export function ConfigurationsPage() {
  const [locale] = useHubLocale();
  const inventory = useAsync(() => hubApi.listConfigurations(), []);
  return <div class="inventory-page">
    <InventoryHeader title={tr(locale, "Configuration packages", "구성 패키지")} reload={inventory.reload}
      loading={inventory.status === "loading" || inventory.refreshing} />
    <div class="callout">
      <strong>{tr(
        locale,
        "Stored configuration revisions, not verified signed packages",
        "검증된 서명 패키지가 아닌 저장된 구성 개정본",
      )}</strong>
      <p>{tr(
        locale,
        "These revisions may originate from enrollment. Independent package signature provenance is not recorded. This view cannot establish signed-input readiness. Configuration values, sealed identifiers and signatures are not exposed.",
        "이 개정본들은 등록 과정에서 생성되었을 수 있으며 독립적인 패키지 서명 출처는 기록되지 않습니다. 이 화면만으로는 서명된 입력 준비 상태를 입증할 수 없습니다. 구성 값, 봉인된 식별자 및 서명은 노출되지 않습니다.",
      )}</p>
    </div>
    <AsyncBoundary state={inventory} layout="table">
      {({ configurations }) => configurations.length === 0
        ? <p class="empty">{tr(locale, "No configuration revisions stored.", "저장된 구성 개정본이 없습니다.")}</p>
        : <div class="table-scroll"><table class="t">
          <caption>{tr(locale, "Stored configuration revision metadata", "저장된 구성 개정 메타데이터")}</caption>
          <thead><tr>
            <th scope="col">{tr(locale, "Digest", "다이제스트")}</th>
            <th scope="col">{tr(locale, "Stored at", "저장 시각")}</th>
            <th scope="col">{tr(locale, "Schema keys", "스키마 키 수")}</th>
            <th scope="col">{tr(locale, "Override blocks", "재정의 블록 수")}</th>
            <th scope="col">{tr(locale, "Referenced by", "참조 설치 환경")}</th>
            <th scope="col">{tr(locale, "Package signature", "패키지 서명")}</th>
          </tr></thead>
          <tbody>{configurations.map(configuration => <tr key={configuration.digest}>
            <td class="mono inventory-value" title={configuration.digest}>
              {configuration.digest.length > 23 ? `${configuration.digest.slice(0, 19)}…` : configuration.digest}
            </td>
            <td class="nowrap">{formatOptionalTimestamp(configuration.imported_at, locale)}</td>
            <td>{formatOptionalCount(configuration.schema_key_count)}</td><td>{formatOptionalCount(configuration.override_count)}</td>
            <td>{configuration.installation_ids.length === 0 ? tr(locale, "No current references", "현재 참조 없음")
              : <ul>{configuration.installation_ids.map(id => <li key={id}>
                <Link href={installationPath(id)}>{id}</Link>
              </li>)}</ul>}</td>
            <td>{tr(locale, "Not recorded", "미기록")}</td>
          </tr>)}</tbody>
        </table></div>}
    </AsyncBoundary>
  </div>;
}
