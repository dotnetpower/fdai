import { useEffect, useMemo, useState } from "preact/hooks";
import type { BootstrapStatus, HubSetupStatus, InstallationSummary } from "../api";
import { HubApiError, hubApi, request } from "../api";
import { AsyncBoundary } from "../components/async-boundary";
import { Badge } from "../components/badge";
import { ChannelBadges } from "../components/channel-badges";
import { EmptyState } from "../components/empty-state";
import { visibleStandardChannels } from "../channels";
import { Link } from "../components/link";
import { useEntraSession } from "../components/nav";
import { OnboardingLaunchpad } from "../components/onboarding-launchpad";
import { ProductContextGuide } from "../components/product-context-guide";
import { buildSetupWizardHref, openSetupWizardModal } from "../components/setup-wizard-modal";
import {
  computeFleetCounts,
  computeVersionDistribution,
  resolveOperatorStatus,
  type OperatorRowStatus,
} from "../fleet-metrics";
import { formatRelative } from "../format";
import { useAsync } from "../hooks/use-async";
import { tr, useHubLocale } from "../locale";
import { availableReleasesPath, deployPath, enrollmentsPath, installationPath } from "../router";
import type { ReleaseCatalogPreview } from "./release-connection";

function windowHint(installation: InstallationSummary, locale: "en" | "ko"): string | null {
  if (installation.next_window_open) {
    return locale === "ko"
      ? `유지보수 창 열림 (${formatRelative(installation.next_window_ends_at, new Date(), locale)} 종료)`
      : `Window open (closes ${formatRelative(installation.next_window_ends_at, new Date(), locale)})`;
  }
  if (installation.next_window_starts_at) {
    return locale === "ko"
      ? `유지보수 창 ${formatRelative(installation.next_window_starts_at, new Date(), locale)} 시작`
      : `Window opens ${formatRelative(installation.next_window_starts_at, new Date(), locale)}`;
  }
  return null;
}

export function filterAndSortInstallations(
  rows: readonly InstallationSummary[],
  query: string,
  sortBy: "id" | "channel" | "outcome" = "id",
): InstallationSummary[] {
  const needle = query.trim().toLowerCase();
  return [...rows]
    .filter((row) => needle === "" || row.installation_id.toLowerCase().includes(needle))
    .sort((a, b) => {
      if (sortBy === "channel") {
        return (
          a.channel.localeCompare(b.channel) ||
          a.installation_id.localeCompare(b.installation_id)
        );
      }
      if (sortBy === "outcome") {
        return (
          (a.outcome ?? "").localeCompare(b.outcome ?? "") ||
          a.installation_id.localeCompare(b.installation_id)
        );
      }
      return a.installation_id.localeCompare(b.installation_id);
    });
}

type StatusFilter = "all" | "running" | "updates" | "awaiting_agent" | "issues";

function matchesStatusFilter(statusKey: OperatorRowStatus, filter: StatusFilter): boolean {
  if (filter === "all") return true;
  if (filter === "running") return statusKey === "running";
  if (filter === "updates") return statusKey === "update_available" || statusKey === "upgrade_pending";
  if (filter === "awaiting_agent") return statusKey === "awaiting_agent";
  return statusKey === "stale" || statusKey === "attention";
}

export function InstallationsPage({
  initialSetupStatus = null,
}: {
  initialSetupStatus?: HubSetupStatus | null;
} = {}) {
  const [locale] = useHubLocale();
  const installations = useAsync(() => hubApi.listInstallations(), []);
  const [query, setQuery] = useState("");
  const [sortBy, setSortBy] = useState<"id" | "channel" | "outcome">("id");
  const [channelFilter, setChannelFilter] = useState<string>("all");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [releasePreview, setReleasePreview] = useState<ReleaseCatalogPreview | null>(null);
  const [releasePreviewFailed, setReleasePreviewFailed] = useState(false);

  const entraStatus = useEntraSession();
  const [setupStatus, setSetupStatus] = useState<HubSetupStatus | null>(initialSetupStatus);
  const [bootstrapStatus, setBootstrapStatus] = useState<BootstrapStatus | null>(null);
  const [auxEpoch, setAuxEpoch] = useState(0);
  const [guideOpen, setGuideOpen] = useState<boolean>(() => {
    try {
      return new URLSearchParams(window.location.search).get("guide") === "1";
    } catch {
      return false;
    }
  });

  useEffect(() => {
    if (initialSetupStatus && auxEpoch === 0) {
      setSetupStatus(initialSetupStatus);
    }
  }, [initialSetupStatus, auxEpoch]);

  // Hub readiness is advisory on this screen: a failed read keeps the launchpad on its
  // conservative defaults instead of blocking the installation list.
  useEffect(() => {
    let active = true;
    if (auxEpoch > 0) {
      hubApi.getSetupStatus()
        .then((status) => {
          if (active) setSetupStatus(status);
        })
        .catch(() => undefined);
    }
    hubApi.getBootstrapStatus()
      .then((status) => {
        if (active) setBootstrapStatus(status);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [auxEpoch]);

  useEffect(() => {
    let active = true;
    void request<ReleaseCatalogPreview>("/v1/release-hub/catalog")
      .then((raw) => {
        if (!active) return;
        const releases = Array.isArray(raw.releases) ? raw.releases : [];
        const data = { ...raw, releases, release_count: Number(raw.release_count ?? releases.length) };
        setReleasePreview(data);
        setReleasePreviewFailed(false);
      })
      .catch((failure: unknown) => {
        /* The preview is optional: an unconfigured or unreachable Release Hub stays quiet.
         * Only a server-side failure of the Hub's own catalog endpoint is surfaced. */
        if (active && failure instanceof HubApiError && failure.status >= 500) {
          setReleasePreviewFailed(true);
        }
      });
    return () => {
      active = false;
    };
  }, [auxEpoch]);

  function handleRefreshAll() {
    installations.reload();
    setAuxEpoch((epoch) => epoch + 1);
  }

  const publishedReleases = useMemo(
    () => (releasePreview?.releases ?? []).filter((item) => item.state === "published"),
    [releasePreview],
  );

  const visible = useMemo(() => {
    if (installations.status !== "ready") return [];
    const base = filterAndSortInstallations(installations.data.installations, query, sortBy);
    return base.filter((row) => {
      if (channelFilter !== "all" && row.channel !== channelFilter) return false;
      if (statusFilter !== "all") {
        const st = resolveOperatorStatus(row, locale).key;
        if (!matchesStatusFilter(st, statusFilter)) return false;
      }
      return true;
    });
  }, [installations, query, sortBy, channelFilter, statusFilter, locale]);

  const rowsReady = installations.status === "ready" ? installations.data.installations : [];
  const hasInstallations = rowsReady.length > 0;
  const reportedCount = useMemo(() => rowsReady.filter((row) => Boolean(row.current_release)).length, [rowsReady]);
  const fleetCounts = useMemo(() => computeFleetCounts(rowsReady), [rowsReady]);
  const versionBuckets = useMemo(() => computeVersionDistribution(rowsReady, locale), [rowsReady, locale]);
  const allNeverReported = hasInstallations && reportedCount === 0;
  const pendingCount = setupStatus?.pending_count ?? 0;
  const showCatalogWarning =
    hasInstallations && setupStatus !== null && !setupStatus.catalog_configured;
  const showLargeFleetBar =
    hasInstallations &&
    (rowsReady.length >= 6 || query.trim() !== "" || channelFilter !== "all" || statusFilter !== "all");
  const devChannelEnabled =
    setupStatus?.dev_channel_enabled === true || releasePreview?.dev_channel_enabled === true;
  const filterChannels = useMemo(() => {
    const base = [...visibleStandardChannels(devChannelEnabled)];
    for (const row of rowsReady) {
      if (row.channel && !base.includes(row.channel)) base.push(row.channel);
    }
    return base;
  }, [devChannelEnabled, rowsReady]);
  const releaseHubOrigin = setupStatus?.release_hub_endpoint || releasePreview?.endpoint || "";
  const recentUnenrolledConsole =
    bootstrapStatus?.deployment_ready && bootstrapStatus.console_url ? bootstrapStatus.console_url : null;

  return (
    <>
      <div class="m-head">
        <div>
          <p class="lc-kicker">{tr(locale, "FDAI INSTALLATIONS", "FDAI 설치 관리")}</p>
          <h1>{tr(locale, "Installations", "설치 현황")}</h1>
          <p class="sub">
            {tr(
              locale,
              "Check versions and health of installed FDAI instances, or install and connect a new one.",
              "설치된 FDAI의 버전과 상태를 확인하고, 새 FDAI를 설치하거나 업데이트합니다.",
            )}
          </p>
        </div>
        <div class="acts">
          {pendingCount > 0 && (
            <Link href={enrollmentsPath()} class="btn">
              {tr(locale, `Pending (${pendingCount})`, `승인 대기 (${pendingCount})`)}
            </Link>
          )}
          {hasInstallations && (
            <button
              type="button"
              class={`btn ${guideOpen ? "is-active" : ""}`}
              aria-expanded={guideOpen}
              onClick={() => setGuideOpen((open) => !open)}
            >
              {guideOpen
                ? tr(locale, "Hide guide", "가이드 닫기")
                : tr(locale, "Guide", "시작 가이드")}
            </button>
          )}
          <button
            type="button"
            class="btn"
            onClick={handleRefreshAll}
            disabled={installations.status === "loading" || installations.refreshing}
          >
            {tr(locale, "Refresh", "새로 고침")}
          </button>
        </div>
      </div>

      {hasInstallations && guideOpen && (
        <ProductContextGuide locale={locale} remoteMode={Boolean(setupStatus?.remote_mode)} compact />
      )}

      {showCatalogWarning && (
        <section class="lc-trust-warn-strip" role="status">
          <div class="lc-trust-warn-copy">
            <span class="side-dot warn" aria-hidden="true" />
            <span>
              {tr(
                locale,
                "Release Hub catalog trust is not configured yet. Configure it to issue signed upgrades.",
                "Release Hub 카탈로그 신뢰가 아직 설정되지 않았습니다. 서명된 업그레이드를 발급하려면 먼저 설정하세요.",
              )}
            </span>
          </div>
          <Link href="/catalog" class="btn">
            {tr(locale, "Configure Release Hub →", "Release Hub 설정 →")}
          </Link>
        </section>
      )}

      {recentUnenrolledConsole && (
        <section class="lc-bridge-banner" role="status">
          <div>
            <strong>
              {tr(
                locale,
                "Recent local Azure deployment ready (not yet enrolled)",
                "최근 Azure 설치가 완료된 FDAI가 있습니다 (아직 Hub 미연결)",
              )}
            </strong>
            <p class="note">
              {tr(
                locale,
                `Console is reachable at ${recentUnenrolledConsole}. Connect its Lifecycle Agent to track runtime version and upgrades here.`,
                `Console 주소: ${recentUnenrolledConsole}. 실행 버전과 업그레이드를 여기서 관리하려면 에이전트를 연결하세요.`,
              )}
            </p>
          </div>
          <div class="acts">
            <a href={recentUnenrolledConsole} target="_blank" rel="noreferrer" class="btn">
              {tr(locale, "Open Console ↗", "Console 열기 ↗")}
            </a>
            <Link href={deployPath({ mode: "enroll" })} class="btn primary">
              {tr(locale, "Connect Agent →", "에이전트 연결 →")}
            </Link>
          </div>
        </section>
      )}

      {releasePreviewFailed && (
        <p class="banner warn" role="status">
          {tr(
            locale,
            "Release Hub catalog preview is temporarily unavailable. Enrolled installations below are unaffected.",
            "Release Hub 카탈로그 조회가 일시적으로 불안정합니다. 아래 등록된 FDAI 목록에는 영향이 없습니다.",
          )}
        </p>
      )}

      {allNeverReported && (
        <section class="lc-guide-strip" aria-label={tr(locale, "No running FDAI connected yet", "실행 중인 FDAI 미연결 안내")}>
          <div>
            <strong>
              {tr(
                locale,
                "No running FDAI instances are connected yet.",
                "실행 중인 FDAI가 아직 연결되지 않았습니다.",
              )}
            </strong>
            <p class="note">
              {tr(
                locale,
                "Start with a new Azure install if this is your first time, or connect an existing FDAI cluster below.",
                "처음이라면 Azure에 새로 설치하고, 이미 설치된 FDAI가 있다면 에이전트를 연결하세요.",
              )}
            </p>
          </div>
          <div class="acts">
            {!setupStatus?.remote_mode ? (
              <a
                href={buildSetupWizardHref({ lang: locale })}
                class="btn primary"
                onClick={(event) => {
                  if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) {
                    return;
                  }
                  event.preventDefault();
                  openSetupWizardModal({ lang: locale });
                }}
              >
                {tr(locale, "Install in Azure", "Azure에 새로 설치")}
              </a>
            ) : (
              <Link href={deployPath({ mode: "bootstrap" })} class="btn primary">
                {tr(locale, "Install in Azure", "Azure에 새로 설치")}
              </Link>
            )}
            <Link href={deployPath({ mode: "enroll" })} class="btn">
              {tr(locale, "Connect existing FDAI", "기존 FDAI 연결")}
            </Link>
          </div>
        </section>
      )}

      {showLargeFleetBar && (
        <>
          <p class="lc-inline-summary soft">
            {tr(
              locale,
              `${fleetCounts.total} total · ${fleetCounts.running} running · ${fleetCounts.actionNeeded} updates/attention · ${fleetCounts.awaitingAgent} awaiting connection`,
              `총 ${fleetCounts.total}개 · 실행 중 ${fleetCounts.running} · 업데이트/점검 ${fleetCounts.actionNeeded} · 연결 대기 ${fleetCounts.awaitingAgent}`,
            )}
          </p>
          <div class="lc-filter-row">
            <input
              id="installation-search"
              class="input"
              type="search"
              aria-label={tr(locale, "Find installation", "설치된 FDAI 검색")}
              value={query}
              placeholder={tr(locale, "Search by installation ID...", "설치 ID 검색...")}
              onInput={(event) => setQuery(event.currentTarget.value)}
            />
            <select
              class="input"
              aria-label={tr(locale, "Filter by channel", "채널 필터")}
              value={channelFilter}
              onChange={(event) => setChannelFilter(event.currentTarget.value)}
            >
              <option value="all">{tr(locale, "All channels", "전체 채널")}</option>
              {filterChannels.map((ch) => (
                <option key={ch} value={ch}>
                  {ch}
                </option>
              ))}
            </select>
            <select
              class="input"
              aria-label={tr(locale, "Filter by status", "상태 필터")}
              value={statusFilter}
              onChange={(event) => setStatusFilter(event.currentTarget.value as StatusFilter)}
            >
              <option value="all">{tr(locale, "All states", "전체 상태")}</option>
              <option value="running">{tr(locale, "Running", "실행 중")}</option>
              <option value="updates">{tr(locale, "Updates / pending", "업데이트 · 대기")}</option>
              <option value="awaiting_agent">{tr(locale, "Awaiting connection", "연결 대기")}</option>
              <option value="issues">{tr(locale, "Delayed / attention", "응답 지연 · 점검 필요")}</option>
            </select>
            <select
              id="installation-sort"
              class="input"
              aria-label={tr(locale, "Sort by", "정렬 기준")}
              value={sortBy}
              onChange={(event) => setSortBy(event.currentTarget.value as "id" | "channel" | "outcome")}
            >
              <option value="id">{tr(locale, "Sort: ID", "정렬: 설치 ID")}</option>
              <option value="channel">{tr(locale, "Sort: Channel", "정렬: 채널")}</option>
              <option value="outcome">{tr(locale, "Sort: Status", "정렬: 상태")}</option>
            </select>
          </div>
        </>
      )}

      <AsyncBoundary state={installations} layout="table">
        {({ installations: rows }) => {
          return rows.length === 0 ? (
            <OnboardingLaunchpad
              locale={locale}
              entraStatus={entraStatus}
              setupStatus={setupStatus}
              previewAvailable={releasePreview !== null}
              publishedCount={publishedReleases.length}
              releaseHubOrigin={releaseHubOrigin}
              installerBinariesAvailable={Boolean(releasePreview?.installer_binaries_available)}
            />
          ) : visible.length === 0 ? (
            <EmptyState
              title={tr(locale, "No installations match this filter.", "필터 조건에 맞는 FDAI 설치가 없습니다.")}
            >
              {tr(
                locale,
                "Clear the search text or choose another filter to see every installation.",
                "검색어를 지우거나 다른 필터를 선택하면 모든 설치 목록을 볼 수 있습니다.",
              )}
            </EmptyState>
          ) : (
            <div class="table-scroll">
              <table class="t" aria-label={tr(locale, "Installed FDAI list", "설치된 FDAI 목록")}>
                <thead>
                  <tr>
                    <th scope="col">{tr(locale, "FDAI Installation", "설치된 FDAI")}</th>
                    <th scope="col">{tr(locale, "Channel", "채널")}</th>
                    <th scope="col">{tr(locale, "Version", "버전")}</th>
                    <th scope="col">{tr(locale, "Status", "상태")}</th>
                    <th scope="col">{tr(locale, "Actions", "작업")}</th>
                  </tr>
                </thead>
                <tbody>
                  {visible.map((installation) => {
                    const status = resolveOperatorStatus(installation, locale);
                    const hasDrift =
                      Boolean(installation.target_release_id) &&
                      installation.current_release !== installation.target_release_id;
                    const customRange =
                      installation.version_range && installation.version_range.trim() !== "*"
                        ? installation.version_range.trim()
                        : null;
                    const maintenanceNote = windowHint(installation, locale);
                    const reportedAgo =
                      installation.current_release && installation.reported_at
                        ? formatRelative(installation.reported_at, new Date(), locale)
                        : null;
                    return (
                      <tr key={installation.installation_id}>
                        <td>
                          <Link href={installationPath(installation.installation_id)}>
                            <strong>{installation.installation_id}</strong>
                          </Link>
                          {installation.region && (
                            <div class="soft mono lc-evaluated">{installation.region}</div>
                          )}
                        </td>
                        <td>
                          <ChannelBadges channels={[installation.channel]} />
                          {customRange && <div class="soft mono stack-xs">{customRange}</div>}
                        </td>
                        <td>
                          <div class="lc-ver-flow">
                            <span class={installation.current_release ? "mono" : "soft"}>
                              {installation.current_release
                                ? `v${installation.current_release}`
                                : tr(locale, "Unreported", "미보고")}
                            </span>
                            {hasDrift && installation.target_release_id && (
                              <>
                                <span class="soft" aria-hidden="true">→</span>
                                <strong class="mono">v{installation.target_release_id}</strong>
                              </>
                            )}
                          </div>
                        </td>
                        <td>
                          <Badge variant={status.variant}>{status.label}</Badge>
                          {(status.detail || reportedAgo) && (
                            <div class="soft lc-evaluated">
                              {status.detail ??
                                (locale === "ko" ? `${reportedAgo} 보고` : `Reported ${reportedAgo}`)}
                            </div>
                          )}
                          {maintenanceNote && <div class="soft lc-evaluated">{maintenanceNote}</div>}
                        </td>
                        <td>
                          <div class="lc-row-actions">
                            {!installation.current_release ? (
                              <Link
                                href={deployPath({
                                  mode: "enroll",
                                  installation: installation.installation_id,
                                  channel: installation.channel,
                                })}
                                class="btn lc-btn-connect"
                              >
                                {tr(locale, "Connect Agent", "에이전트 연결")}
                              </Link>
                            ) : (
                              <Link
                                href={deployPath({
                                  mode: "upgrade",
                                  installation: installation.installation_id,
                                  channel: installation.channel,
                                  release: (hasDrift ? installation.target_release_id : undefined) ?? undefined,
                                })}
                                class="btn"
                              >
                                {tr(locale, "Update", "업데이트")}
                              </Link>
                            )}
                            <Link href={installationPath(installation.installation_id)} class="btn">
                              {tr(locale, "Details", "상세")}
                            </Link>
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          );
        }}
      </AsyncBoundary>

      {hasInstallations && reportedCount > 0 && (
        <section
          class="lc-version-dist lc-version-dist--below"
          aria-label={tr(locale, "Reported version distribution", "실제 보고된 설치 버전 분포")}
        >
          <div class="lc-panel-head">
            <div>
              <h2 class="panel-title">
                {tr(locale, "Reported version distribution", "현재 실행 버전 분포")}
              </h2>
              <p class="note">
                {tr(
                  locale,
                  `${reportedCount} of ${rowsReady.length} environment(s) reporting live versions.`,
                  `전체 ${rowsReady.length}개 환경 중 ${reportedCount}개 환경이 실시간 버전을 보고 중입니다.`,
                )}
              </p>
            </div>
            <Link href={availableReleasesPath()} class="lc-text-link">
              {tr(locale, "Release Catalog →", "버전 카탈로그 보기 →")}
            </Link>
          </div>
          <ul class="lc-dist-list">
            {versionBuckets.map((bucket) => (
              <li key={bucket.key} class="lc-dist-row">
                <span class={bucket.unreported ? "lc-dist-label soft" : "lc-dist-label mono"}>
                  {bucket.label}
                </span>
                <span class="lc-dist-bar" aria-hidden="true">
                  <span
                    class={bucket.unreported ? "lc-dist-fill lc-dist-fill--mute" : "lc-dist-fill"}
                    style={{ width: `${Math.max(bucket.percent, 6)}%` }}
                  />
                </span>
                <strong class="lc-dist-count">
                  {bucket.count} ({bucket.percent}%)
                </strong>
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}
