import { useEffect, useMemo, useState } from "preact/hooks";
import type { HubSetupStatus, InstallationSummary } from "../api";
import { HubApiError, hubApi, request } from "../api";
import { AsyncBoundary } from "../components/async-boundary";
import { HealthBadge, OutcomeBadge } from "../components/badge";
import { ChannelBadges } from "../components/channel-badges";
import { EmptyState } from "../components/empty-state";
import { releaseChannelsFor } from "../channels";
import { Link } from "../components/link";
import { useEntraSession } from "../components/nav";
import { FleetSummary, OnboardingLaunchpad } from "../components/onboarding-launchpad";
import { formatRelative } from "../format";
import { useAsync } from "../hooks/use-async";
import { tr, useHubLocale } from "../locale";
import { enrollmentsPath, installationPath } from "../router";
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
  const [releasePreview, setReleasePreview] = useState<ReleaseCatalogPreview | null>(null);
  const [releasePreviewFailed, setReleasePreviewFailed] = useState(false);
  const [selectedReleaseId, setSelectedReleaseId] = useState("");
  const [selectedInstallationId, setSelectedInstallationId] = useState("");
  const [provisionBusy, setProvisionBusy] = useState(false);
  const [provisionError, setProvisionError] = useState("");
  const [provisionReceipt, setProvisionReceipt] = useState<ReleaseProvisionReceipt | null>(null);

  const entraStatus = useEntraSession();
  const [setupStatus, setSetupStatus] = useState<HubSetupStatus | null>(null);
  const [auxEpoch, setAuxEpoch] = useState(0);

  // Hub readiness is advisory on this screen: a failed read keeps the launchpad on its
  // conservative defaults instead of blocking the installation list.
  useEffect(() => {
    let active = true;
    hubApi.getSetupStatus()
      .then((status) => {
        if (active) setSetupStatus(status);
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

  const visible = useMemo(
    () =>
      installations.status === "ready"
        ? filterAndSortInstallations(installations.data.installations, query, sortBy)
        : [],
    [installations, query, sortBy],
  );

  const rowsReady = installations.status === "ready" ? installations.data.installations : [];
  const hasInstallations = rowsReady.length > 0;
  const bootstrapAvailable = setupStatus?.bootstrap_setup_available ?? true;
  const pendingCount = setupStatus?.pending_count ?? 0;
  const catalogConfigured = setupStatus?.catalog_configured ?? false;
  const releaseHubOrigin = setupStatus?.release_hub_endpoint || releasePreview?.endpoint || "";

  return (
    <>
      <div class="m-head">
        <div>
          <h1>{tr(locale, "Installations", "설치 환경")}</h1>
          <p class="sub">
            {tr(
              locale,
              "Manage enrolled FDAI installations, review catalog trust, and issue maintenance-window release Plans.",
              "등록된 FDAI 설치 환경을 관리하고 카탈로그 신뢰를 검토하며 유지보수 창 기반 릴리스 계획을 발급합니다.",
            )}
          </p>
        </div>
        <div class="acts">
          {bootstrapAvailable && (
            <a href="/setup" class="btn primary">
              {tr(locale, "+ Provision in Azure", "+ 새 Azure 환경 설치")}
            </a>
          )}
          {pendingCount > 0 && (
            <Link href={enrollmentsPath()} class="btn">
              {tr(locale, `Pending enrollments (${pendingCount})`, `등록 승인 대기 (${pendingCount})`)}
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
        <FleetSummary
          locale={locale}
          rows={rowsReady}
          catalogConfigured={catalogConfigured}
          acceptedRevision={setupStatus?.accepted_catalog_revision ?? null}
          previewAvailable={releasePreview !== null}
        />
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
                    <th scope="col">{tr(locale, "Installation", "설치 환경")}</th>
                    <th scope="col">{tr(locale, "Channel · range", "채널 · 버전 범위")}</th>
                    <th scope="col">{tr(locale, "Current", "현재 버전")}</th>
                    <th scope="col">{tr(locale, "Target", "대상 버전")}</th>
                    <th scope="col">{tr(locale, "Next window", "다음 유지보수 구간")}</th>
                    <th scope="col">{tr(locale, "Update status", "업데이트 상태")}</th>
                    <th scope="col">{tr(locale, "Reported health", "보고된 상태")}</th>
                  </tr>
                </thead>
                <tbody>
                  {visible.map((installation) => (
                    <tr key={installation.installation_id}>
                      <td>
                        <Link href={installationPath(installation.installation_id)}>
                          {installation.installation_id}
                        </Link>
                        {installation.last_evaluated_at && (
                          <div class="soft lc-evaluated">
                            {tr(locale, "Evaluated", "평가")}{" "}
                            {formatRelative(installation.last_evaluated_at, new Date(), locale)}
                          </div>
                        )}
                      </td>
                      <td class="mono">
                        {installation.channel}
                        <div class="soft">{installation.version_range}</div>
                      </td>
                      <td>{installation.current_release ?? "\u2013"}</td>
                      <td>
                        <b>{installation.target_release_id ?? "\u2013"}</b>
                        {selectedReleaseId && installation.current_release !== selectedReleaseId && (
                          <div class="stack-xs">
                            <button
                              type="button"
                              class="btn"
                              disabled={provisionBusy}
                              onClick={() => void runProvision(installation.installation_id, selectedReleaseId)}
                            >
                              {tr(locale, `Issue Plan v${selectedReleaseId}`, `v${selectedReleaseId} 계획 발급`)}
                            </button>
                          </div>
                        )}
                      </td>
                      <td>
                        <WindowCell installation={installation} />
                      </td>
                      <td>
                        <OutcomeBadge outcome={installation.outcome} />
                      </td>
                      <td>
                        <HealthBadge health={installation.health} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          );
        }}
      </AsyncBoundary>
    </>
  );
}
