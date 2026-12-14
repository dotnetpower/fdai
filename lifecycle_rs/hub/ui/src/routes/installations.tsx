import { useEffect, useMemo, useState } from "preact/hooks";
import type { BootstrapStatus, HubSetupStatus, InstallationSummary, ReportFreshness } from "../api";
import { HubApiError, hubApi, request } from "../api";
import { AsyncBoundary } from "../components/async-boundary";
import { Badge, HealthBadge, OutcomeBadge } from "../components/badge";
import { ChannelBadges } from "../components/channel-badges";
import { EmptyState } from "../components/empty-state";
import { CANONICAL_CHANNEL_ORDER, releaseChannelsFor } from "../channels";
import { Link } from "../components/link";
import { useEntraSession } from "../components/nav";
import { FleetSummary, OnboardingLaunchpad } from "../components/onboarding-launchpad";
import { ProductContextGuide } from "../components/product-context-guide";
import {
  computeVersionDistribution,
  freshnessBadgeVariant,
  freshnessLabel,
  resolveLifecycleStage,
  resolveReportFreshness,
  stageLabel,
} from "../fleet-metrics";
import { formatRelative } from "../format";
import { useAsync } from "../hooks/use-async";
import { tr, useHubLocale } from "../locale";
import { availableReleasesPath, deployPath, enrollmentsPath, installationPath } from "../router";
import {
  provisionFromReleaseHub,
  type ReleaseCatalogPreview,
  type ReleaseProvisionReceipt,
} from "./release-connection";

/** "Open now" vs "Opens in ..." - a past `starts_at` alone can't tell a currently open daily
 * window from one that hasn't started, so the backend tells us explicitly which one this is. */
function WindowCell({ installation }: { installation: InstallationSummary }) {
  const [locale] = useHubLocale();
  if (installation.next_window_open) {
    return (
      <>
        {tr(locale, "Open now", "현재 열림")}
        <div class="soft">
          {locale === "ko"
            ? `${formatRelative(installation.next_window_ends_at, new Date(), locale)} 종료`
            : `closes ${formatRelative(installation.next_window_ends_at)}`}
        </div>
      </>
    );
  }
  if (installation.next_window_starts_at === null) return <>{"\u2013"}</>;
  return (
    <>
      {locale === "ko"
        ? `${formatRelative(installation.next_window_starts_at, new Date(), locale)} 시작`
        : `opens ${formatRelative(installation.next_window_starts_at)}`}
    </>
  );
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

export function InstallationsPage() {
  const [locale] = useHubLocale();
  const installations = useAsync(() => hubApi.listInstallations(), []);
  const [query, setQuery] = useState("");
  const [sortBy, setSortBy] = useState<"id" | "channel" | "outcome">("id");
  const [channelFilter, setChannelFilter] = useState<string>("all");
  const [freshnessFilter, setFreshnessFilter] = useState<"all" | ReportFreshness>("all");
  const [releasePreview, setReleasePreview] = useState<ReleaseCatalogPreview | null>(null);
  const [releasePreviewFailed, setReleasePreviewFailed] = useState(false);
  const [selectedReleaseId, setSelectedReleaseId] = useState("");
  const [selectedInstallationId, setSelectedInstallationId] = useState("");
  const [provisionBusy, setProvisionBusy] = useState(false);
  const [provisionError, setProvisionError] = useState("");
  const [provisionReceipt, setProvisionReceipt] = useState<ReleaseProvisionReceipt | null>(null);

  const entraStatus = useEntraSession();
  const [setupStatus, setSetupStatus] = useState<HubSetupStatus | null>(null);
  const [bootstrapStatus, setBootstrapStatus] = useState<BootstrapStatus | null>(null);
  const [auxEpoch, setAuxEpoch] = useState(0);
  const [guideOpen, setGuideOpen] = useState<boolean>(() => {
    try {
      return new URLSearchParams(window.location.search).get("guide") === "1";
    } catch {
      return false;
    }
  });

  // Hub readiness is advisory on this screen: a failed read keeps the launchpad on its
  // conservative defaults instead of blocking the installation list.
  useEffect(() => {
    let active = true;
    hubApi.getSetupStatus()
      .then((status) => {
        if (active) setSetupStatus(status);
      })
      .catch(() => undefined);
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
        const firstPublished = data.releases.find((item) => item.state === "published")?.id ?? "";
        setSelectedReleaseId((current) => current || firstPublished);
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
    if (installations.status === "ready" && installations.data.installations.length > 0) {
      const firstId = installations.data.installations[0]?.installation_id ?? "";
      setSelectedInstallationId((current) => current || firstId);
    }
  }, [installations.status]);

  const publishedReleases = useMemo(
    () => (releasePreview?.releases ?? []).filter((item) => item.state === "published"),
    [releasePreview],
  );
  const selectedDetail = selectedReleaseId
    ? releasePreview?.release_details?.[selectedReleaseId]
    : undefined;

  async function runProvision(targetInstallationId: string, releaseId: string) {
    if (!targetInstallationId || !releaseId) return;
    setProvisionBusy(true);
    setProvisionError("");
    setProvisionReceipt(null);
    try {
      const receipt = await provisionFromReleaseHub(targetInstallationId, releaseId);
      setProvisionReceipt(receipt);
    } catch (failure) {
      setProvisionError(
        failure instanceof Error
          ? failure.message
          : tr(locale, "Plan issuance failed.", "계획 발급에 실패했습니다."),
      );
    } finally {
      setProvisionBusy(false);
    }
  }

  const visible = useMemo(() => {
    if (installations.status !== "ready") return [];
    const base = filterAndSortInstallations(installations.data.installations, query, sortBy);
    return base.filter((row) => {
      if (channelFilter !== "all" && row.channel !== channelFilter) return false;
      if (freshnessFilter !== "all" && resolveReportFreshness(row) !== freshnessFilter) return false;
      return true;
    });
  }, [installations, query, sortBy, channelFilter, freshnessFilter]);

  const rowsReady = installations.status === "ready" ? installations.data.installations : [];
  const hasInstallations = rowsReady.length > 0;
  const versionBuckets = useMemo(() => computeVersionDistribution(rowsReady, locale), [rowsReady, locale]);
  const allNeverReported = hasInstallations && rowsReady.every((row) => !row.current_release);
  const bootstrapAvailable = setupStatus?.bootstrap_setup_available ?? true;
  const pendingCount = setupStatus?.pending_count ?? 0;
  const catalogConfigured = setupStatus?.catalog_configured ?? false;
  const releaseHubOrigin = setupStatus?.release_hub_endpoint || releasePreview?.endpoint || "";
  const recentUnenrolledConsole =
    bootstrapStatus?.deployment_ready && bootstrapStatus.console_url ? bootstrapStatus.console_url : null;

  return (
    <>
      <div class="m-head">
        <div>
          <p class="lc-kicker">{tr(locale, "FLEET LIFECYCLE · OVERVIEW", "플릿 라이프사이클 · 현황")}</p>
          <h1>{tr(locale, "Installations", "설치 현황")}</h1>
          <p class="sub">
            {tr(
              locale,
              "Track reported runtime versions vs. issued release Plans, inspect report freshness, and deploy or enroll FDAI environments.",
              "실제 보고된 설치 버전과 발급된 배포 계획을 비교하고, 보고 신선도와 신규 설치·연결을 한눈에 관리합니다.",
            )}
          </p>
        </div>
        <div class="acts">
          <Link href={deployPath()} class="btn primary">
            {tr(locale, "+ Deploy / Install", "+ 설치 · 배포 마법사")}
          </Link>
          {bootstrapAvailable && (
            <a href="/setup" class="btn">
              {tr(locale, "Azure Setup (/setup)", "Azure 설치 (/setup)")}
            </a>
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
                : tr(locale, "How it works", "시작 가이드")}
            </button>
          )}
          {pendingCount > 0 && (
            <Link href={enrollmentsPath()} class="btn">
              {tr(locale, `Pending (${pendingCount})`, `승인 대기 (${pendingCount})`)}
            </Link>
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
      {recentUnenrolledConsole && (
        <section class="lc-bridge-banner" role="status">
          <div>
            <strong>
              {tr(
                locale,
                "Recent local Azure deployment ready (not yet enrolled)",
                "최근 Azure 프로비전이 완료된 환경이 있습니다 (아직 Hub 미등록)",
              )}
            </strong>
            <p class="note">
              {tr(
                locale,
                `Console is reachable at ${recentUnenrolledConsole}. First-install does not auto-enroll; use Guided Enrollment to connect its Lifecycle Agent.`,
                `Console 주소: ${recentUnenrolledConsole}. 최초 설치 완료가 자동 편입을 의미하지 않으므로 아래 안내로 Lifecycle Agent를 연결하세요.`,
              )}
            </p>
          </div>
          <div class="acts">
            <a href={recentUnenrolledConsole} target="_blank" rel="noreferrer" class="btn">
              {tr(locale, "Open Console ↗", "Console 열기 ↗")}
            </a>
            <Link href={deployPath({ mode: "enroll" })} class="btn primary">
              {tr(locale, "Connect via Enrollment →", "등록 연결하기 →")}
            </Link>
          </div>
        </section>
      )}
      {releasePreviewFailed && (
        <p class="banner warn" role="status">
          {tr(
            locale,
            "The Release Hub catalog preview is unavailable, so deployment Plans cannot be issued from this screen right now. Enrolled installations below are unaffected.",
            "Release Hub 카탈로그 미리보기를 불러오지 못해 지금은 이 화면에서 배포 계획을 발급할 수 없습니다. 아래 등록된 설치 환경에는 영향이 없습니다.",
          )}
        </p>
      )}
      {hasInstallations && (
        <>
          <FleetSummary
            locale={locale}
            rows={rowsReady}
            catalogConfigured={catalogConfigured}
            acceptedRevision={setupStatus?.accepted_catalog_revision ?? null}
            previewAvailable={releasePreview !== null}
          />
          <section class="lc-version-dist" aria-label={tr(locale, "Reported version distribution", "실제 보고된 설치 버전 분포")}>
            <div class="lc-panel-head">
              <div>
                <h2 class="panel-title">
                  {tr(locale, "Reported runtime versions", "현재 설치된 버전 분포")}
                </h2>
                <p class="note">
                  {tr(
                    locale,
                    "Issued Plans are not counted as installed until an installation reports its observed runtime release.",
                    "배포 계획(Plan)만 발급된 환경은 실제 설치로 집계하지 않으며, 에이전트가 런타임 버전을 보고해야 반영됩니다.",
                  )}
                </p>
              </div>
              <Link href={availableReleasesPath()} class="lc-text-link">
                {tr(locale, "Browse RC & Release catalog →", "RC · 릴리스 카탈로그 보기 →")}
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
          {allNeverReported && (
            <section class="lc-guide-strip" aria-label={tr(locale, "Why no installed version is reported yet", "현재 설치 버전이 아직 미보고인 이유")}>
              <div>
                <strong>
                  {tr(
                    locale,
                    "Enrolled installations exist, but none have reported a running FDAI release yet.",
                    "등록된 환경 레코드는 있지만, 실제 실행 중인 FDAI 버전을 보고한 에이전트가 아직 없습니다.",
                  )}
                </strong>
                <p class="note">
                  {tr(
                    locale,
                    "To install a new FDAI environment in Azure (AKS/ACA) or connect an already running cluster so its current version appears here, open the Deploy & Install wizard.",
                    "Azure(AKS/ACA)에 새 FDAI 환경을 실제 설치하거나, 이미 배포된 클러스터의 에이전트를 연결해 현재 버전을 표시하려면 '설치 · 배포 마법사'를 사용하세요.",
                  )}
                </p>
              </div>
              <div class="acts">
                <Link href={deployPath({ mode: "bootstrap" })} class="btn primary">
                  {tr(locale, "Install in Azure", "새 Azure 환경 설치")}
                </Link>
                <Link href={deployPath({ mode: "enroll" })} class="btn">
                  {tr(locale, "Connect existing agent", "기존 에이전트 연결")}
                </Link>
              </div>
            </section>
          )}
        </>
      )}
      {publishedReleases.length > 0 && installations.status === "ready" && installations.data.installations.length > 0 && (
        <section class="quick-provision-card" aria-label={tr(locale, "Console Web deployment Plan", "콘솔 웹 배포 계획")}>
          <div class="quick-provision-top">
            <div>
              <h2 class="panel-title">
                {tr(locale, "Console Web deployment Plan", "콘솔 웹 배포 계획")}
              </h2>
              <p class="note">
                {tr(
                  locale,
                  `Connected to Release Hub (${releasePreview?.endpoint ?? "http://127.0.0.1:8022"}) · ${publishedReleases.length} published Stencil release(s) ready for planning.`,
                  `Release Hub(${releasePreview?.endpoint ?? "http://127.0.0.1:8022"}) 연결됨 · 배포 계획을 발급할 수 있는 게시 릴리스 ${publishedReleases.length}개 준비됨.`,
                )}
              </p>
            </div>
            {selectedDetail && (
              <div class="quick-provision-badges">
                <ChannelBadges channels={releaseChannelsFor(selectedReleaseId, releasePreview)} />
                {selectedDetail.stencil_id && <span class="badge">{selectedDetail.stencil_id}</span>}
                <span class="badge">
                  {selectedDetail.enabled_workloads.length} {tr(locale, "workloads", "워크로드")} · {selectedDetail.enabled_panel_count} {tr(locale, "menus", "콘솔 메뉴")}
                </span>
                {selectedDetail.digest_verified && (
                  <span class="badge ok">
                    ✓ {tr(locale, "OCI Digests Verified", "OCI 다이제스트 검증됨")}
                  </span>
                )}
              </div>
            )}
          </div>
          <div class="quick-provision-controls">
            <select
              class="input"
              aria-label={tr(locale, "Target installation", "대상 설치 환경")}
              value={selectedInstallationId}
              onChange={(event) => setSelectedInstallationId(event.currentTarget.value)}
            >
              {installations.data.installations.map((inst) => (
                <option key={inst.installation_id} value={inst.installation_id}>
                  {inst.installation_id} ({tr(locale, "current", "현재")}: {inst.current_release ?? "\u2013"})
                </option>
              ))}
            </select>
            <select
              class="input"
              aria-label={tr(locale, "Published release", "게시된 릴리스")}
              value={selectedReleaseId}
              onChange={(event) => setSelectedReleaseId(event.currentTarget.value)}
            >
              {publishedReleases.map((rel) => {
                const detail = releasePreview?.release_details?.[rel.id];
                const channels = releaseChannelsFor(rel.id, releasePreview);
                const chSuffix = channels.length > 0 ? ` [${channels.join(", ")}]` : "";
                return (
                  <option key={rel.id} value={rel.id}>
                    v{rel.id}{chSuffix}{detail?.stencil_id ? ` · ${detail.stencil_id} (${detail.enabled_workloads.length}W/${detail.enabled_panel_count}M)` : ""}
                  </option>
                );
              })}
            </select>
            <button
              type="button"
              class="btn primary"
              disabled={provisionBusy || !selectedInstallationId || !selectedReleaseId}
              onClick={() => void runProvision(selectedInstallationId, selectedReleaseId)}
            >
              {provisionBusy
                ? tr(locale, "Issuing Plan...", "계획 발급 중...")
                : tr(
                    locale,
                    `Issue Plan v${selectedReleaseId} -> ${selectedInstallationId}`,
                    `계획 발급 v${selectedReleaseId} -> ${selectedInstallationId}`,
                  )}
            </button>
          </div>
          {provisionError && <p class="banner fail" role="alert">{provisionError}</p>}
          {provisionReceipt && (
            <div class="banner ok" role="status">
              <strong>
                ✓ {tr(
                  locale,
                  `Plan issued for ${provisionReceipt.installation_id} to deploy v${provisionReceipt.release_id}`,
                  `${provisionReceipt.installation_id} 환경에 v${provisionReceipt.release_id} 배포 계획을 발급했습니다`,
                )}
              </strong>
              <div class="soft mono stack-xs">
                {tr(locale, "Plan", "계획")}: {provisionReceipt.plan_id ?? tr(locale, "issued", "발급됨")} · Stencil: {provisionReceipt.stencil_id ?? "custom"} · {tr(locale, "Workloads", "워크로드")}: {provisionReceipt.enabled_workloads.join(", ")} ({provisionReceipt.enabled_panel_count} {tr(locale, "menus", "콘솔 메뉴")})
              </div>
              <div class="soft stack-xs">
                {tr(
                  locale,
                  "Current and health remain unchanged until the installation agent reports independently verified effects.",
                  "설치 에이전트가 독립적으로 검증한 효과를 보고할 때까지 현재 릴리스와 상태는 변경되지 않습니다.",
                )}
              </div>
            </div>
          )}
        </section>
      )}
      {hasInstallations && (
        <div class="lc-filter-bar">
          <div class="lc-chip-group" role="group" aria-label={tr(locale, "Filter by channel", "채널 필터")}>
            {(["all", ...CANONICAL_CHANNEL_ORDER] as const).map((ch) => (
              <button
                key={ch}
                type="button"
                class={`lc-filter-chip${channelFilter === ch ? " is-active" : ""}`}
                onClick={() => setChannelFilter(ch)}
              >
                {ch === "all" ? tr(locale, "All channels", "전체 채널") : ch}
              </button>
            ))}
          </div>
          <div class="lc-chip-group" role="group" aria-label={tr(locale, "Filter by report status", "보고 상태 필터")}>
            {(
              [
                ["all", tr(locale, "All states", "전체 상태")],
                ["recent", tr(locale, "Recent report", "최근 보고")],
                ["stale", tr(locale, "Report stale", "보고 지연")],
                ["never_reported", tr(locale, "Never reported", "미보고")],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                type="button"
                class={`lc-filter-chip${freshnessFilter === key ? " is-active" : ""}`}
                onClick={() => setFreshnessFilter(key)}
              >
                {label}
              </button>
            ))}
          </div>
          <div class="table-toolbar">
            <label for="installation-search">{tr(locale, "Find installation", "설치 환경 검색")}</label>
            <input
              id="installation-search"
              class="input"
              type="search"
              value={query}
              placeholder={tr(locale, "Filter by installation ID", "설치 ID로 필터링")}
              onInput={(event) => setQuery(event.currentTarget.value)}
            />
            <label for="installation-sort">{tr(locale, "Sort by", "정렬 기준")}</label>
            <select
              id="installation-sort"
              class="input"
              value={sortBy}
              onChange={(event) => setSortBy(event.currentTarget.value as "id" | "channel" | "outcome")}
            >
              <option value="id">{tr(locale, "Installation ID", "설치 ID")}</option>
              <option value="channel">{tr(locale, "Channel", "채널")}</option>
              <option value="outcome">{tr(locale, "Update status", "업데이트 상태")}</option>
            </select>
          </div>
        </div>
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
              title={tr(locale, "No installations match this filter.", "필터 조건에 맞는 설치 환경이 없습니다.")}
            >
              {tr(
                locale,
                "Clear the search text or choose another filter to see every installation.",
                "검색어를 지우거나 다른 필터를 선택하면 모든 설치 환경을 볼 수 있습니다.",
              )}
            </EmptyState>
          ) : (
            <div class="table-scroll">
              <table class="t" aria-label={tr(locale, "Enrolled installations", "등록된 설치 환경 목록")}>
                <thead>
                  <tr>
                    <th scope="col">{tr(locale, "Installation · Region", "설치 환경 · 리전")}</th>
                    <th scope="col">{tr(locale, "Channel · Range", "채널 · 버전 범위")}</th>
                    <th scope="col">{tr(locale, "Installed → Target Plan", "현재 설치 → 목표 계획")}</th>
                    <th scope="col">{tr(locale, "Report freshness · Health", "보고 신선도 · 상태")}</th>
                    <th scope="col">{tr(locale, "Next window", "다음 유지보수 구간")}</th>
                    <th scope="col">{tr(locale, "Actions", "작업")}</th>
                  </tr>
                </thead>
                <tbody>
                  {visible.map((installation) => {
                    const freshness = resolveReportFreshness(installation);
                    const stage = resolveLifecycleStage(installation);
                    const hasDrift =
                      Boolean(installation.target_release_id) &&
                      installation.current_release !== installation.target_release_id;
                    return (
                      <tr key={installation.installation_id}>
                        <td>
                          <Link href={installationPath(installation.installation_id)}>
                            <strong>{installation.installation_id}</strong>
                          </Link>
                          <div class="soft lc-evaluated">
                            {installation.region ? <span class="mono">{installation.region}</span> : null}
                            {installation.region && installation.entity_count !== undefined ? " · " : ""}
                            {installation.entity_count !== undefined
                              ? tr(
                                  locale,
                                  `${installation.entity_count} entity`,
                                  `엔티티 ${installation.entity_count}개`,
                                )
                              : ""}
                            {installation.last_evaluated_at && (
                              <>
                                {" · "}
                                {tr(locale, "Evaluated", "평가")}{" "}
                                {formatRelative(installation.last_evaluated_at, new Date(), locale)}
                              </>
                            )}
                          </div>
                        </td>
                        <td>
                          <ChannelBadges channels={[installation.channel]} />
                          <div class="soft mono stack-xs">{installation.version_range}</div>
                        </td>
                        <td>
                          <div class="lc-ver-flow">
                            <span class={installation.current_release ? "mono" : "soft"}>
                              {installation.current_release
                                ? `v${installation.current_release}`
                                : tr(locale, "Not reported", "미보고")}
                            </span>
                            {installation.target_release_id && (
                              <>
                                <span class="soft" aria-hidden="true">→</span>
                                <strong class="mono">v{installation.target_release_id}</strong>
                              </>
                            )}
                          </div>
                          <div class="lc-stage-meta">
                            <OutcomeBadge outcome={installation.outcome} />
                            <span class="soft">{stageLabel(stage, locale)}</span>
                          </div>
                        </td>
                        <td>
                          <div class="lc-stage-meta">
                            <Badge variant={freshnessBadgeVariant(freshness)}>
                              {freshnessLabel(freshness, locale)}
                            </Badge>
                            <HealthBadge health={installation.health} />
                          </div>
                          {installation.reported_at && (
                            <div class="soft lc-evaluated">
                              {formatRelative(installation.reported_at, new Date(), locale)}
                            </div>
                          )}
                        </td>
                        <td>
                          <WindowCell installation={installation} />
                        </td>
                        <td>
                          <div class="lc-row-actions">
                            <Link href={installationPath(installation.installation_id)} class="btn">
                              {tr(locale, "Inspect", "상세")}
                            </Link>
                            <Link
                              href={deployPath({
                                mode: "upgrade",
                                installation: installation.installation_id,
                                channel: installation.channel,
                                release:
                                  (hasDrift ? installation.target_release_id : selectedReleaseId) ?? undefined,
                              })}
                              class="btn"
                            >
                              {tr(locale, "Deploy", "배포")}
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
    </>
  );
}
