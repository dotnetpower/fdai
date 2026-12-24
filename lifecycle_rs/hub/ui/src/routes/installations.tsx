import { useEffect, useMemo, useState } from "preact/hooks";
import type { AzureDirectInstallation, BootstrapStatus, HubSetupStatus, InstallationSummary } from "../api";
import { HubApiError, hubApi, request } from "../api";
import { AsyncBoundary } from "../components/async-boundary";
import { Badge } from "../components/badge";
import { ChannelBadges } from "../components/channel-badges";
import { EmptyState } from "../components/empty-state";
import { safeConsoleUrl } from "../components/installation-summary";
import { releaseChannelsFor, visibleStandardChannels } from "../channels";
import { Link } from "../components/link";
import { useEntraSession } from "../components/nav";
import { OnboardingLaunchpad } from "../components/onboarding-launchpad";
import { ProductContextGuide } from "../components/product-context-guide";
import {
  buildSetupWizardHref,
  openSetupWizardModal,
  SETUP_WIZARD_CLOSED_EVENT,
} from "../components/setup-wizard-modal";
import {
  computeFleetCounts,
  computeVersionDistribution,
  resolveOperatorStatus,
  type OperatorRowStatus,
} from "../fleet-metrics";
import { formatRelative } from "../format";
import { useAsync } from "../hooks/use-async";
import { tr, useHubLocale } from "../locale";
import { compareSemver } from "../release-order";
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
  const [azureDirect, setAzureDirect] = useState<readonly AzureDirectInstallation[]>([]);
  const [azureDiscovering, setAzureDiscovering] = useState(false);
  const [azureDiscoverNotice, setAzureDiscoverNotice] = useState("");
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
    hubApi.listAzureInstallations()
      .then((res) => {
        if (active) setAzureDirect(res.installations ?? []);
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

  useEffect(() => {
    const onWizardClosed = () => {
      installations.reload();
      setAuxEpoch((epoch) => epoch + 1);
    };
    window.addEventListener(SETUP_WIZARD_CLOSED_EVENT, onWizardClosed);
    return () => window.removeEventListener(SETUP_WIZARD_CLOSED_EVENT, onWizardClosed);
  }, [installations.reload]);

  async function handleDiscoverAzure() {
    if (azureDiscovering) return;
    setAzureDiscovering(true);
    setAzureDiscoverNotice("");
    try {
      const res = await hubApi.discoverAzureInstallations({});
      setAzureDirect(res.installations ?? []);
      setAzureDiscoverNotice(
        res.discovered_count > 0
          ? tr(
              locale,
              `Discovered ${res.discovered_count} Azure FDAI installation(s) in subscription ${res.subscription_id}.`,
              `Azure 구독(${res.subscription_id})에서 기존 FDAI 설치본 ${res.discovered_count}건을 찾았습니다.`,
            )
          : tr(
              locale,
              "No existing FDAI Container Apps were auto-detected in the active subscription. You can enter a resource group directly in Update.",
              "현재 구독에서 기존 FDAI 설치본이 자동 감지되지 않았습니다. 업데이트 화면에서 리소스 그룹을 직접 입력할 수 있습니다.",
            ),
      );
    } catch (err) {
      const msg = err instanceof HubApiError ? err.message : String(err);
      setAzureDiscoverNotice(
        tr(
          locale,
          `Could not scan Azure subscription (${msg}).`,
          `Azure 구독 검색에 실패했습니다 (${msg}).`,
        ),
      );
    } finally {
      setAzureDiscovering(false);
    }
  }

  const publishedReleases = useMemo(
    () => (releasePreview?.releases ?? []).filter((item) => item.state === "published"),
    [releasePreview],
  );
  function latestReleaseForChannel(channelName?: string | null): string {
    const normalized = channelName?.trim().toUpperCase() || "RELEASE";
    const matching = publishedReleases.filter((item) => {
      const channels = releaseChannelsFor(item.id, releasePreview);
      return channels.length > 0 ? channels.includes(normalized) : normalized === "RELEASE";
    });
    const sorted = [...matching].sort((a, b) => compareSemver(b.id, a.id));
    return sorted[0]?.id ?? "";
  }
  const latestReleaseChannelVersion = useMemo(
    () => latestReleaseForChannel("RELEASE"),
    [publishedReleases, releasePreview],
  );

  // Combine persisted direct Azure records with a currently completed `/setup` session
  const azureDirectItems = useMemo<readonly AzureDirectInstallation[]>(() => {
    const byRg = new Map<string, AzureDirectInstallation>();
    for (const item of azureDirect) {
      byRg.set(item.resource_group, {
        ...item,
        workloads: Array.isArray(item.workloads) ? item.workloads : [],
      });
    }
    const lastRg = bootstrapStatus?.last_decision?.resource_group?.trim();
    if (bootstrapStatus?.deployment_ready && lastRg && !byRg.has(lastRg)) {
      const rt = bootstrapStatus.last_decision?.runtime_platform?.toLowerCase() === "aks" ? "aks" : "aca";
      byRg.set(lastRg, {
        resource_group: lastRg,
        subscription_id: bootstrapStatus.last_decision?.subscription_id ?? "",
        region: bootstrapStatus.last_decision?.region ?? bootstrapStatus.guided_profile?.region ?? "",
        runtime: rt,
        edition: bootstrapStatus.last_decision?.edition ?? bootstrapStatus.guided_profile?.edition ?? null,
        database_mode:
          bootstrapStatus.last_decision?.database_placement ??
          bootstrapStatus.guided_profile?.database_placement ??
          null,
        console_url: bootstrapStatus.console_url,
        current_release: bootstrapStatus.last_decision?.release_version?.replace(/^v/i, "") ?? null,
        channel: bootstrapStatus.last_decision?.release_channel ?? "RELEASE",
        workloads: [],
        lifecycle_agent_detected: false,
        source: "setup",
        last_seen_at: "",
        last_updated_at: null,
      });
    }
    return Array.from(byRg.values());
  }, [azureDirect, bootstrapStatus]);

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
    azureDirectItems.length === 0 && bootstrapStatus?.deployment_ready && bootstrapStatus.console_url
      ? bootstrapStatus.console_url
      : null;
  const recentRuntimeIsAks =
    bootstrapStatus?.last_decision?.runtime_platform?.toLowerCase() === "aks" ||
    bootstrapStatus?.guided_profile?.runtime_platform?.toLowerCase() === "aks";
  const recentRg = bootstrapStatus?.last_decision?.resource_group?.trim() || "";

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
          {setupStatus !== null && !setupStatus.remote_mode && (
            <button
              type="button"
              class="btn"
              disabled={azureDiscovering}
              onClick={() => void handleDiscoverAzure()}
            >
              {azureDiscovering
                ? tr(locale, "Scanning Azure...", "Azure 검색 중...")
                : tr(locale, "Scan Azure Installs", "Azure 기존 설치 검색")}
            </button>
          )}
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

      {azureDiscoverNotice && (
        <p class="banner" role="status">
          {azureDiscoverNotice}
        </p>
      )}

      {azureDirectItems.length > 0 && (
        <section class="lc-direct-section" aria-label={tr(locale, "Azure direct-managed installations", "Azure 직접 관리 FDAI 설치")}>
          <div class="lc-direct-toolbar">
            <div>
              <strong>
                {tr(
                  locale,
                  `Azure Direct-Managed FDAI (${azureDirectItems.length})`,
                  `Azure 직접 관리 중인 FDAI (${azureDirectItems.length}건)`,
                )}
              </strong>
              <p class="note">
                {tr(
                  locale,
                  "Installed or discovered in your Azure subscription. Update directly with signed Release Hub images — no AKS agent enrollment required.",
                  "Azure 구독에 설치·감지된 FDAI 환경입니다. 별도 에이전트 등록 없이 Release Hub 서명 검증과 함께 바로 버전을 업데이트할 수 있습니다.",
                )}
              </p>
            </div>
            <div class="acts">
              {setupStatus !== null && !setupStatus.remote_mode && (
                <button
                  type="button"
                  class="btn"
                  disabled={azureDiscovering}
                  onClick={() => void handleDiscoverAzure()}
                >
                  {azureDiscovering
                    ? tr(locale, "Scanning...", "검색 중...")
                    : tr(locale, "Rescan Azure", "Azure 다시 검색")}
                </button>
              )}
              <Link
                href={deployPath({
                  mode: "upgrade",
                  rg: azureDirectItems[0]?.resource_group,
                  release: latestReleaseForChannel(azureDirectItems[0]?.channel || "RELEASE") || undefined,
                  channel: azureDirectItems[0]?.channel || "RELEASE",
                })}
                class="btn primary"
              >
                {tr(locale, "Open Direct Update →", "버전 업데이트 열기 →")}
              </Link>
            </div>
          </div>

          <div class="lc-azure-cards">
            {azureDirectItems.map((item) => {
              const itemChannel = item.channel || "RELEASE";
              const latestForItem = latestReleaseForChannel(itemChannel);
              const hasUpdate =
                Boolean(item.current_release && latestForItem) &&
                compareSemver(latestForItem, item.current_release!) > 0;
              const itemConsole = safeConsoleUrl(item.console_url);
              return (
                <div key={item.resource_group} class="lc-azure-card">
                  <div class="lc-azure-card-top">
                    <div class="lc-azure-card-title">
                      <strong class="mono">{item.resource_group}</strong>
                      <Badge variant="info">{item.runtime.toUpperCase()}</Badge>
                      {item.region && <span class="soft mono">{item.region}</span>}
                      {item.edition && <span class="soft">· {item.edition}</span>}
                    </div>
                    <div class="lc-azure-card-badges">
                      {item.current_release ? (
                        <Badge variant={hasUpdate ? "warn" : "ok"}>
                          {hasUpdate
                            ? tr(
                                locale,
                                `v${item.current_release} → v${latestForItem} available`,
                                `v${item.current_release} → v${latestForItem} 업데이트 가능`,
                              )
                            : tr(locale, `v${item.current_release} (Latest)`, `v${item.current_release} (최신)`)}
                        </Badge>
                      ) : (
                        <Badge variant="mute">
                          {latestForItem
                            ? tr(locale, `Latest v${latestForItem}`, `최신 v${latestForItem}`)
                            : tr(locale, "Direct update ready", "직접 업데이트 가능")}
                        </Badge>
                      )}
                    </div>
                  </div>
                  <div class="lc-azure-card-foot">
                    <span class="soft">
                      {Array.isArray(item.workloads) && item.workloads.length > 0
                        ? item.workloads
                            .map((w) => `${w.component}${w.current_version ? ` v${w.current_version}` : ""}`)
                            .join(" · ")
                        : itemConsole
                          ? itemConsole
                          : tr(locale, "Direct Azure deployment", "Azure 직접 배포 환경")}
                    </span>
                    <div class="lc-row-actions">
                      {itemConsole && (
                        <a href={itemConsole} target="_blank" rel="noreferrer" class="btn">
                          {tr(locale, "Open Console ↗", "Console 열기 ↗")}
                        </a>
                      )}
                      {item.runtime === "aks" && (
                        <Link
                          href={deployPath({
                            mode: "enroll",
                            installation: item.resource_group,
                            channel: itemChannel,
                          })}
                          class="btn"
                        >
                          {tr(locale, "Connect AKS Agent", "AKS 에이전트 연결")}
                        </Link>
                      )}
                      <Link
                        href={deployPath({
                          mode: "upgrade",
                          rg: item.resource_group,
                          release: latestForItem || undefined,
                          channel: itemChannel,
                        })}
                        class="btn primary"
                      >
                        {tr(locale, "Update Version →", "버전 업데이트 →")}
                      </Link>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      )}

      {recentUnenrolledConsole && (
        <section class="lc-bridge-banner" role="status">
          <div>
            <strong>
              {tr(
                locale,
                "Recent local Azure deployment ready",
                "최근 Azure 설치가 완료된 FDAI가 있습니다",
              )}
            </strong>
            <p class="note">
              {tr(
                locale,
                `Console is reachable at ${recentUnenrolledConsole}. You can update it directly without agent enrollment, or connect an AKS Lifecycle Agent.`,
                `Console 주소: ${recentUnenrolledConsole}. 별도 에이전트 연결 없이 바로 버전을 업데이트하거나 AKS 에이전트를 연결할 수 있습니다.`,
              )}
            </p>
          </div>
          <div class="acts">
            <a href={recentUnenrolledConsole} target="_blank" rel="noreferrer" class="btn">
              {tr(locale, "Open Console ↗", "Console 열기 ↗")}
            </a>
            <Link
              href={deployPath({
                mode: "upgrade",
                rg: recentRg || undefined,
                release:
                  latestReleaseForChannel(bootstrapStatus?.last_decision?.release_channel || "RELEASE") ||
                  latestReleaseChannelVersion ||
                  undefined,
                channel: bootstrapStatus?.last_decision?.release_channel || "RELEASE",
              })}
              class="btn primary"
            >
              {tr(locale, "Update Version →", "버전 업데이트 →")}
            </Link>
            {recentRuntimeIsAks && (
              <Link href={deployPath({ mode: "enroll" })} class="btn">
                {tr(locale, "Connect Agent →", "에이전트 연결 →")}
              </Link>
            )}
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
            {setupStatus?.bootstrap_setup_available === true ? (
              <a
                href={buildSetupWizardHref({ lang: locale, fresh: true })}
                class="btn primary"
                onClick={(event) => {
                  if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) {
                    return;
                  }
                  event.preventDefault();
                  openSetupWizardModal({ lang: locale, fresh: true });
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
