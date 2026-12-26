import { useCallback, useEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  hubApi,
  request,
  type AzureDirectInstallation,
  type AzureDirectInstallationsResponse,
  type BootstrapStatus,
  type HubSetupStatus,
  type InstallationSummary,
  type ReleaseInventoryItem,
} from "../api";
import { releaseChannelsFor, visibleStandardChannels } from "../channels";
import {
  classifyVersionChange,
  filterReleasesForChannel,
  selectDefaultBootstrapRelease,
  selectDefaultUpgradeRelease,
  sortReleasesDesc,
} from "../release-order";
import { AzureDirectUpdatePanel } from "../components/azure-direct-update-panel";
import { Badge } from "../components/badge";
import { ChannelBadges } from "../components/channel-badges";
import { Link } from "../components/link";
import {
  buildSetupWizardHref,
  openSetupWizardModal,
  SETUP_WIZARD_CLOSED_EVENT,
  type SetupWizardLaunchOptions,
} from "../components/setup-wizard-modal";
import {
  buildAgentEnrollCommand,
  buildAzureDeployCommand,
  freshnessBadgeVariant,
  freshnessLabel,
  resolveReportFreshness,
} from "../fleet-metrics";
import { describeHubError } from "../hub-errors";
import { tr, useHubLocale } from "../locale";
import {
  availableReleasesPath,
  bundleImportPath,
  enrollmentsPath,
  installationPath,
  planPath,
  subscribe,
} from "../router";
import {
  provisionFromReleaseHub,
  type ReleaseCatalogPreview,
  type ReleaseProvisionReceipt,
} from "./release-connection";

type DeployScenario = "bootstrap" | "upgrade" | "enroll" | "offline";

const EDITIONS: readonly { id: string; en: string; ko: string }[] = [
  { id: "lite-observe-alert", en: "Lite — Observe & Alert (Free)", ko: "Lite — 관찰 · 알림 (무료)" },
  { id: "standard-sre", en: "Standard SRE", ko: "Standard SRE" },
  { id: "full-enterprise", en: "Full Enterprise (All 8 domains)", ko: "Full Enterprise (8개 전체 도메인)" },
  { id: "role-sre-agent", en: "Role: SRE Agent", ko: "역할: SRE 에이전트" },
  { id: "role-change-management", en: "Role: Change Management", ko: "역할: 변경 관리" },
  { id: "role-security-watch", en: "Role: Security Watch", ko: "역할: 보안 감시" },
  { id: "role-finops-cost", en: "Role: FinOps & Cost", ko: "역할: FinOps · 비용" },
];

const REGIONS: readonly { id: string; en: string; ko: string }[] = [
  { id: "koreacentral", en: "Korea Central (koreacentral)", ko: "한국 중부 (koreacentral)" },
  { id: "westus3", en: "West US 3 (westus3)", ko: "미국 서부 3 (westus3)" },
  { id: "eastus2", en: "East US 2 (eastus2)", ko: "미국 동부 2 (eastus2)" },
  { id: "japaneast", en: "Japan East (japaneast)", ko: "일본 동부 (japaneast)" },
  { id: "westeurope", en: "West Europe (westeurope)", ko: "서유럽 (westeurope)" },
  { id: "southeastasia", en: "Southeast Asia (southeastasia)", ko: "동남아시아 (southeastasia)" },
];

function friendlyChannelLabel(channel: string, locale: "en" | "ko"): string {
  if (channel === "RELEASE") return tr(locale, "RELEASE (Stable)", "RELEASE (안정판)");
  if (channel === "RELEASE_CANDIDATE") return tr(locale, "RELEASE_CANDIDATE (RC)", "RELEASE_CANDIDATE (RC)");
  if (channel === "DEV") return tr(locale, "DEV (Internal)", "DEV (내부 테스트)");
  return channel;
}

function shortChannelTag(channel: string): string {
  if (channel === "RELEASE_CANDIDATE") return "RC";
  return channel;
}

function readQueryDefaults(): {
  mode: DeployScenario;
  release: string;
  channel: string;
  installation: string;
  rg: string;
} {
  try {
    const qs = new URLSearchParams(window.location.search);
    const rawMode = qs.get("mode");
    const mode: DeployScenario =
      rawMode === "upgrade" || rawMode === "enroll" || rawMode === "offline" ? rawMode : "bootstrap";
    return {
      mode,
      release: qs.get("release") ?? "",
      channel: qs.get("channel") ?? "",
      installation: qs.get("installation") ?? "",
      rg: qs.get("rg") ?? "",
    };
  } catch {
    return { mode: "bootstrap", release: "", channel: "", installation: "", rg: "" };
  }
}

export function DeployPage() {
  const [locale] = useHubLocale();
  const [queryDefaults, setQueryDefaults] = useState(() => readQueryDefaults());
  const [scenario, setScenario] = useState<DeployScenario>(queryDefaults.mode);
  const [refreshEpoch, setRefreshEpoch] = useState(0);

  const [setupStatus, setSetupStatus] = useState<HubSetupStatus | null>(null);
  const [bootstrapStatus, setBootstrapStatus] = useState<BootstrapStatus | null>(null);
  const [installations, setInstallations] = useState<readonly InstallationSummary[]>([]);
  const [azureDirect, setAzureDirect] = useState<readonly AzureDirectInstallation[]>([]);
  const [azureDirectResponse, setAzureDirectResponse] = useState<AzureDirectInstallationsResponse | null>(null);
  const [loadFailures, setLoadFailures] = useState<readonly { source: string; detail: string }[]>([]);
  const [acceptedReleases, setAcceptedReleases] = useState<readonly ReleaseInventoryItem[]>([]);
  const [releasePreview, setReleasePreview] = useState<ReleaseCatalogPreview | null>(null);
  const [upgradeMode, setUpgradeMode] = useState<"direct" | "agent">(
    queryDefaults.installation && !queryDefaults.rg ? "agent" : "direct",
  );

  // Scenario 1: Azure Bootstrap
  const [bsChannel, setBsChannel] = useState(queryDefaults.channel || "RELEASE_CANDIDATE");
  const [bsReleaseId, setBsReleaseId] = useState(queryDefaults.release);
  const [bsReleaseManual, setBsReleaseManual] = useState(Boolean(queryDefaults.release));
  const [bsRuntime, setBsRuntime] = useState<"aks" | "container-apps">("container-apps");
  const [bsDatabase, setBsDatabase] = useState<"managed" | "self-hosted">("self-hosted");
  const [bsRegion, setBsRegion] = useState("koreacentral");
  const [bsEdition, setBsEdition] = useState("lite-observe-alert");
  const bsRegionEditedRef = useRef(false);
  const bsEditionEditedRef = useRef(false);
  const [bsDryRun, setBsDryRun] = useState(true);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  function selectBsRuntime(next: "aks" | "container-apps") {
    setBsRuntime(next);
    setBsDatabase(next === "container-apps" ? "self-hosted" : "managed");
  }

  // Scenario 2: Upgrade Plan
  const [upInstallationId, setUpInstallationId] = useState(queryDefaults.installation);
  const [upChannel, setUpChannel] = useState(queryDefaults.channel || "");
  const [upReleaseId, setUpReleaseId] = useState(queryDefaults.release);
  const [upReleaseManual, setUpReleaseManual] = useState(Boolean(queryDefaults.release));
  const [upBusy, setUpBusy] = useState(false);
  const [upError, setUpError] = useState("");
  const [upReceipt, setUpReceipt] = useState<ReleaseProvisionReceipt | null>(null);

  // Scenario 3: Guided Enrollment
  const [enrollInstId, setEnrollInstId] = useState(queryDefaults.installation || "");
  const [enrollChannel, setEnrollChannel] = useState(queryDefaults.channel || "RELEASE_CANDIDATE");
  const [enrollRegion, setEnrollRegion] = useState("koreacentral");
  const enrollRegionEditedRef = useRef(false);
  const enrollInstIdEditedRef = useRef(Boolean(queryDefaults.installation));
  const [enrollFromSource, setEnrollFromSource] = useState(false);
  const [enrollDryRun, setEnrollDryRun] = useState(false);

  // Sync DeployPage query params on SPA navigation while staying mounted on /deploy.
  useEffect(() => {
    let lastSearch = typeof window !== "undefined" ? window.location.search : "";
    return subscribe(() => {
      const nextSearch = typeof window !== "undefined" ? window.location.search : "";
      if (nextSearch === lastSearch) return;
      lastSearch = nextSearch;
      const next = readQueryDefaults();
      setQueryDefaults(next);
      setScenario(next.mode);
      setUpgradeMode(next.installation && !next.rg ? "agent" : "direct");
      if (next.channel) {
        setBsChannel(next.channel);
        setUpChannel(next.channel);
        setEnrollChannel(next.channel);
      } else {
        setUpChannel("");
      }
      if (next.release) {
        setBsReleaseId(next.release);
        setBsReleaseManual(true);
        setUpReleaseId(next.release);
        setUpReleaseManual(true);
      } else {
        setBsReleaseManual(false);
        setUpReleaseManual(false);
      }
      if (next.installation) {
        setUpInstallationId(next.installation);
        setEnrollInstId(next.installation);
        enrollInstIdEditedRef.current = true;
      }
    });
  }, []);

  useEffect(() => {
    const onWizardClosed = () => setRefreshEpoch((epoch) => epoch + 1);
    window.addEventListener(SETUP_WIZARD_CLOSED_EVENT, onWizardClosed);
    return () => window.removeEventListener(SETUP_WIZARD_CLOSED_EVENT, onWizardClosed);
  }, []);

  useEffect(() => {
    let active = true;
    setLoadFailures([]);
    const failed = (source: string) => (error: unknown) => {
      if (!active) return;
      setLoadFailures((prev) => [
        ...prev.filter((item) => item.source !== source),
        { source, detail: describeHubError(error, locale) },
      ]);
    };
    void hubApi.getSetupStatus().then((s) => active && setSetupStatus(s)).catch(failed("setup-status"));
    void hubApi.getBootstrapStatus().then((s) => {
      if (!active) return;
      setBootstrapStatus(s);
      if (s.guided_profile?.region) {
        if (!bsRegionEditedRef.current) setBsRegion(s.guided_profile.region);
        if (!enrollRegionEditedRef.current) setEnrollRegion(s.guided_profile.region);
      }
      if (s.guided_profile?.edition && !bsEditionEditedRef.current) {
        setBsEdition(s.guided_profile.edition);
      }
      if (!enrollInstIdEditedRef.current && s.last_decision?.resource_group) {
        setEnrollInstId(s.last_decision.resource_group.toLowerCase().replace(/[^a-z0-9-]/g, "-"));
      }
    }).catch(failed("bootstrap-status"));
    void hubApi.listAzureInstallations().then((res) => {
      if (!active) return;
      setAzureDirectResponse(res);
      setAzureDirect(res.installations ?? []);
      const first = res.installations?.[0];
      if (first) {
        if (!enrollInstIdEditedRef.current) {
          setEnrollInstId((prev) =>
            prev === "" ? first.resource_group.toLowerCase().replace(/[^a-z0-9-]/g, "-") : prev,
          );
        }
        if (first.region && !enrollRegionEditedRef.current) setEnrollRegion(first.region);
      }
    }).catch(failed("azure-installations"));
    void hubApi.listInstallations().then((res) => {
      if (!active) return;
      setInstallations(res.installations);
      if (res.installations.length > 0) {
        setUpInstallationId((prev) => prev || res.installations[0]!.installation_id);
      }
    }).catch(failed("installations"));
    void hubApi.listReleases().then((res) => {
      if (!active) return;
      setAcceptedReleases(res.releases);
    }).catch(failed("releases"));
    void request<ReleaseCatalogPreview>("/v1/release-hub/catalog").then((raw) => {
      if (!active) return;
      setReleasePreview(raw);
    }).catch(failed("release-catalog"));
    return () => {
      active = false;
    };
  }, [refreshEpoch]);

  const devChannelEnabled =
    setupStatus?.dev_channel_enabled === true ||
    bootstrapStatus?.dev_channel_enabled === true ||
    releasePreview?.dev_channel_enabled === true;
  const availableChannels = useMemo(
    () => visibleStandardChannels(devChannelEnabled),
    [devChannelEnabled],
  );

  const releaseHubUrl =
    bootstrapStatus?.guided_profile?.release_hub_url ||
    setupStatus?.release_hub_endpoint ||
    releasePreview?.endpoint ||
    "https://hub.msfdai.com";
  const bootstrapAvailable = setupStatus?.bootstrap_setup_available ?? false;
  const handleDirectUpdated = useCallback(() => {
    void hubApi
      .listAzureInstallations()
      .then((res) => {
        setAzureDirectResponse(res);
        setAzureDirect(res.installations ?? []);
      })
      .catch(() => {});
  }, []);
  const hubOrigin = typeof window !== "undefined" ? window.location.origin : "http://127.0.0.1:8021";

  const selectableReleases = useMemo(() => {
    const byId = new Map<
      string,
      {
        id: string;
        channels: string[];
        platform_tag: string;
        installed_count: number;
        targeted_count: number;
        recalled: boolean;
      }
    >();
    for (const r of acceptedReleases) {
      byId.set(r.release_id, {
        id: r.release_id,
        channels: [...r.channels],
        platform_tag: r.platform_tag,
        installed_count: r.installed_count ?? 0,
        targeted_count: r.targeted_count ?? 0,
        recalled: r.recalled === true,
      });
    }
    for (const r of releasePreview?.releases ?? []) {
      if (r.state !== "published") continue;
      const detail = releasePreview?.release_details?.[r.id];
      if (detail?.prebuilt_ready === false) continue;
      const liveChannels = releaseChannelsFor(r.id, releasePreview);
      const existing = byId.get(r.id);
      if (existing) {
        const mergedChannels = Array.from(new Set([...existing.channels, ...liveChannels]));
        existing.channels = mergedChannels;
      } else {
        byId.set(r.id, {
          id: r.id,
          channels: liveChannels,
          platform_tag: detail?.stencil_id ?? "",
          installed_count: 0,
          targeted_count: 0,
          recalled: false,
        });
      }
    }
    return sortReleasesDesc(Array.from(byId.values()));
  }, [acceptedReleases, releasePreview]);

  const filteredBsReleases = useMemo(
    () => filterReleasesForChannel(selectableReleases, bsChannel),
    [selectableReleases, bsChannel],
  );

  const selectedUpInstallation = useMemo(
    () => installations.find((inst) => inst.installation_id === upInstallationId) ?? null,
    [installations, upInstallationId],
  );

  const effectiveUpChannel = upChannel || selectedUpInstallation?.channel || "RELEASE_CANDIDATE";

  const filteredUpReleases = useMemo(
    () => filterReleasesForChannel(selectableReleases, effectiveUpChannel),
    [selectableReleases, effectiveUpChannel],
  );

  useEffect(() => {
    if (filteredBsReleases.length === 0) {
      if (bsReleaseId !== "") setBsReleaseId("");
      return;
    }
    if (!bsReleaseManual || !bsReleaseId || !filteredBsReleases.some((r) => r.id === bsReleaseId)) {
      const next = selectDefaultBootstrapRelease(selectableReleases, bsChannel);
      if (next !== bsReleaseId) setBsReleaseId(next);
    }
  }, [filteredBsReleases, selectableReleases, bsChannel, bsReleaseId, bsReleaseManual]);

  useEffect(() => {
    if (filteredUpReleases.length === 0) {
      if (upReleaseId !== "") setUpReleaseId("");
      return;
    }
    if (!upReleaseManual || !upReleaseId || !filteredUpReleases.some((r) => r.id === upReleaseId)) {
      const next = selectDefaultUpgradeRelease(
        selectableReleases,
        effectiveUpChannel,
        selectedUpInstallation?.current_release,
      );
      if (next !== upReleaseId) setUpReleaseId(next);
    }
  }, [
    filteredUpReleases,
    selectableReleases,
    effectiveUpChannel,
    selectedUpInstallation?.current_release,
    upReleaseId,
    upReleaseManual,
  ]);

  const selectedUpRelease = useMemo(
    () => filteredUpReleases.find((r) => r.id === upReleaseId) ?? selectableReleases.find((r) => r.id === upReleaseId) ?? null,
    [filteredUpReleases, selectableReleases, upReleaseId],
  );

  const upVersionChange = useMemo(
    () => classifyVersionChange(selectedUpInstallation?.current_release, upReleaseId),
    [selectedUpInstallation?.current_release, upReleaseId],
  );

  const setupWizardLaunchOptions = useMemo<SetupWizardLaunchOptions>(() => {
    const opts: SetupWizardLaunchOptions = {
      runtime: bsRuntime,
      database: bsDatabase,
      region: bsRegion,
      edition: bsEdition,
      lang: locale,
      fresh: true,
    };
    if (bsChannel) opts.channel = bsChannel;
    if (bsReleaseId) opts.release = bsReleaseId;
    return opts;
  }, [bsRuntime, bsDatabase, bsRegion, bsEdition, bsChannel, bsReleaseId, locale]);

  const setupWizardHref = useMemo(
    () => buildSetupWizardHref(setupWizardLaunchOptions),
    [setupWizardLaunchOptions],
  );

  const azureCliCommand = useMemo(
    () =>
      buildAzureDeployCommand({
        runtime: bsRuntime,
        database: bsDatabase,
        region: bsRegion,
        edition: bsEdition,
        releaseHubUrl,
        channel: bsChannel,
        releaseId: bsReleaseId,
        dryRun: bsDryRun,
      }),
    [bsRuntime, bsDatabase, bsRegion, bsEdition, releaseHubUrl, bsChannel, bsReleaseId, bsDryRun],
  );

  const enrollCliCommand = useMemo(
    () =>
      buildAgentEnrollCommand({
        hubOrigin,
        installationId: enrollInstId,
        channel: enrollChannel,
        region: enrollRegion,
        fromSource: enrollFromSource,
        dryRun: enrollDryRun,
      }),
    [hubOrigin, enrollInstId, enrollChannel, enrollRegion, enrollFromSource, enrollDryRun],
  );

  async function copyText(key: string, text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(null), 2000);
    } catch {
      setCopiedKey(null);
    }
  }

  async function handleIssueUpgradePlan() {
    if (!upInstallationId || !upReleaseId || upBusy || upVersionChange === "downgrade" || upVersionChange === "same") {
      return;
    }
    setUpBusy(true);
    setUpError("");
    setUpReceipt(null);
    const previousChannel = selectedUpInstallation?.channel ?? "";
    const channelChanged = Boolean(
      effectiveUpChannel && selectedUpInstallation && effectiveUpChannel !== previousChannel,
    );
    let channelApplied = false;
    try {
      if (channelChanged) {
        await hubApi.updateInstallationChannel(upInstallationId, effectiveUpChannel);
        channelApplied = true;
      }
      const receipt = await provisionFromReleaseHub(upInstallationId, upReleaseId, effectiveUpChannel);
      setUpReceipt(receipt);
      const refreshed = await hubApi.listInstallations().catch(() => null);
      if (refreshed) setInstallations(refreshed.installations);
    } catch (failure) {
      const detail = describeHubError(failure, locale);
      if (channelApplied && previousChannel) {
        // Keep the upgrade atomic from the operator's view: undo the channel change.
        const reverted = await hubApi
          .updateInstallationChannel(upInstallationId, previousChannel)
          .then(() => true)
          .catch(() => false);
        setUpError(
          reverted
            ? tr(
                locale,
                `Could not issue the upgrade Plan (${detail}). The channel change was reverted to ${previousChannel}.`,
                `업그레이드 계획을 발급하지 못했습니다 (${detail}). 채널 변경은 ${previousChannel}(으)로 되돌렸습니다.`,
              )
            : tr(
                locale,
                `Could not issue the upgrade Plan (${detail}), and reverting the channel to ${previousChannel} also failed. The installation is now on ${effectiveUpChannel}; restore the channel before retrying.`,
                `업그레이드 계획을 발급하지 못했고 (${detail}), 채널을 ${previousChannel}(으)로 되돌리는 것도 실패했습니다. 현재 설치 채널은 ${effectiveUpChannel}입니다. 재시도 전에 채널을 복원하세요.`,
              ),
        );
      } else {
        setUpError(
          tr(
            locale,
            `Could not issue the upgrade Plan (${detail}).`,
            `업그레이드 계획 발급에 실패했습니다 (${detail}).`,
          ),
        );
      }
      const refreshed = await hubApi.listInstallations().catch(() => null);
      if (refreshed) setInstallations(refreshed.installations);
    } finally {
      setUpBusy(false);
    }
  }

  const regionOptions = useMemo(() => {
    const list = [...REGIONS];
    const extras = [bsRegion, enrollRegion, bootstrapStatus?.guided_profile?.region].filter(
      (r): r is string => Boolean(r && !list.some((item) => item.id === r)),
    );
    for (const id of new Set(extras)) {
      list.push({ id, en: id, ko: id });
    }
    return list;
  }, [bsRegion, enrollRegion, bootstrapStatus?.guided_profile?.region]);

  const selectedEditionObj = EDITIONS.find((ed) => ed.id === bsEdition) ?? EDITIONS[0]!;
  const selectedRegionObj = regionOptions.find((r) => r.id === bsRegion);
  const selectedRuntimeSummary =
    bsRuntime === "container-apps"
      ? tr(locale, "ACA (Container Apps)", "ACA (Container Apps)")
      : tr(locale, "AKS", "AKS");
  const selectedDbSummary =
    bsDatabase === "managed"
      ? tr(locale, "Managed PostgreSQL", "관리형 PostgreSQL")
      : tr(locale, "Self-hosted PostgreSQL", "자체 호스팅 PostgreSQL");

  const connectedInstallationsCount = useMemo(
    () => installations.filter((row) => Boolean(row.current_release)).length,
    [installations],
  );
  const azureDirectCount =
    azureDirect.length > 0
      ? azureDirect.length
      : bootstrapStatus?.deployment_ready
        ? 1
        : 0;
  const upgradeBadgeLabel =
    azureDirectCount > 0 && connectedInstallationsCount > 0
      ? tr(
          locale,
          `Azure ${azureDirectCount} · Agent ${connectedInstallationsCount}`,
          `Azure ${azureDirectCount}곳 · 에이전트 ${connectedInstallationsCount}곳`,
        )
      : azureDirectCount > 0
        ? tr(locale, `${azureDirectCount} Azure ready`, `Azure ${azureDirectCount}곳 바로 가능`)
        : connectedInstallationsCount > 0
          ? tr(locale, `${connectedInstallationsCount} connected`, `연결 ${connectedInstallationsCount}곳`)
          : tr(locale, "ACA · AKS Direct", "ACA · AKS 직접 업데이트");

  return (
    <div class="lc-deploy-page">
      <div class="m-head">
        <div>
          <h1>{tr(locale, "Deploy & Connect", "FDAI 설치 · 연결")}</h1>
          <p class="sub">
            {tr(
              locale,
              "Pick what you want to do. Recommended defaults are pre-selected so you can start right away.",
              "원하는 작업을 선택하세요. 추천 설정이 기본으로 채워져 있어 바로 시작할 수 있습니다.",
            )}
          </p>
        </div>
        <div class="acts">
          <Link href={availableReleasesPath()} class="btn">
            {tr(locale, "View releases", "버전 목록 보기")}
          </Link>
        </div>
      </div>

      {loadFailures.length > 0 && (
        <div class="banner warn" role="alert">
          <span>
            {tr(
              locale,
              `Some Hub data could not be loaded (${loadFailures.map((item) => item.source).join(", ")}); choices below may be incomplete. ${loadFailures[0]!.detail}`,
              `일부 Hub 데이터를 불러오지 못했습니다 (${loadFailures.map((item) => item.source).join(", ")}). 아래 선택지가 불완전할 수 있습니다. ${loadFailures[0]!.detail}`,
            )}
          </span>
          <button type="button" class="btn" onClick={() => setRefreshEpoch((epoch) => epoch + 1)}>
            {tr(locale, "Retry", "다시 시도")}
          </button>
        </div>
      )}

      <section class="lc-scenario-grid lc-scenario-grid--3" aria-label={tr(locale, "Choose a task", "작업 선택")}>
        {(
          [
            {
              id: "bootstrap" as const,
              title: tr(locale, "Install new FDAI in Azure", "Azure에 새로 설치"),
              desc: tr(
                locale,
                "Deploy a fresh FDAI environment in your Azure subscription with guided setup.",
                "새 Azure 구독에 FDAI와 데이터베이스를 처음 설치합니다.",
              ),
              badge: bootstrapAvailable
                ? tr(locale, "Recommended", "처음 시작 · 추천")
                : tr(locale, "CLI install", "CLI 설치"),
            },
            {
              id: "enroll" as const,
              title: tr(locale, "Connect existing FDAI", "이미 설치된 FDAI 연결"),
              desc: tr(
                locale,
                "Link an already-running cluster so its version and status appear in Installations.",
                "이미 운영 중인 FDAI를 이 Hub에 연결해 상태와 버전을 확인합니다.",
              ),
              badge: tr(locale, "Existing cluster", "기존 환경"),
            },
            {
              id: "upgrade" as const,
              title: tr(locale, "Update existing FDAI", "기존 FDAI 업데이트"),
              desc: devChannelEnabled
                ? tr(
                    locale,
                    "Update an existing ACA/AKS install directly or issue a signed Agent upgrade plan across DEV, RC, or RELEASE.",
                    "이미 설치된 ACA/AKS 환경을 바로 업데이트하거나 연결된 AKS 에이전트에 업그레이드 계획을 전송합니다.",
                  )
                : tr(
                    locale,
                    "Update an existing ACA/AKS install directly or issue a signed Agent upgrade plan across RC or RELEASE.",
                    "이미 설치된 ACA/AKS 환경을 바로 업데이트하거나 연결된 AKS 에이전트에 업그레이드 계획을 전송합니다.",
                  ),
              badge: upgradeBadgeLabel,
            },
          ] as const
        ).map((item) => (
          <button
            key={item.id}
            type="button"
            class={`lc-scenario-card${scenario === item.id ? " is-selected" : ""}`}
            aria-pressed={scenario === item.id}
            onClick={() => setScenario(item.id)}
          >
            <div class="lc-scenario-top">
              <strong>{item.title}</strong>
              <span class="badge">{item.badge}</span>
            </div>
            <span class="lc-scenario-desc">{item.desc}</span>
          </button>
        ))}
      </section>

      {scenario === "bootstrap" && (
        <section class="lc-panel" aria-label={tr(locale, "New Azure Environment Setup", "Azure 새 환경 설치")}>
          <div class="lc-panel-head">
            <div>
              <h2 class="panel-title">
                {tr(locale, "Ready to install in Azure", "Azure에 새 FDAI 설치")}
              </h2>
              <p class="note">
                {tr(
                  locale,
                  "Confirm your deployment style and basics below, then start the FDAI Setup Wizard.",
                  "아래에서 설치 방식과 기본 항목을 확인한 뒤 하단 버튼으로 FDAI 설치 마법사를 시작하세요.",
                )}
              </p>
            </div>
            <Badge variant={bootstrapAvailable ? "ok" : "warn"}>
              {bootstrapAvailable
                ? tr(locale, "Guided setup ready", "웹 마법사 지원")
                : tr(locale, "Remote CLI mode", "원격 CLI 모드")}
            </Badge>
          </div>

          <div class="lc-preset-group">
            <span class="lc-sub-label">{tr(locale, "Deployment style", "설치 방식")}</span>
            <div class="lc-preset-grid" role="group" aria-label={tr(locale, "Deployment style", "설치 방식")}>
              <button
                type="button"
                class={`lc-preset-btn${bsRuntime === "container-apps" ? " is-selected" : ""}`}
                aria-pressed={bsRuntime === "container-apps"}
                onClick={() => selectBsRuntime("container-apps")}
              >
                <div class="lc-preset-head">
                  <strong>{tr(locale, "Lightweight (ACA · Container Apps)", "간편 시작 (ACA · Container Apps)")}</strong>
                  <span class="badge">{tr(locale, "Recommended", "추천")}</span>
                </div>
                <span class="lc-scenario-desc">
                  {tr(locale, "Managed Container Apps without Kubernetes cluster operations. Defaults to self-hosted PostgreSQL.", "Kubernetes 클러스터 운영 부담 없이 가볍게 시작 (PostgreSQL 자체 호스팅 기본)")}
                </span>
              </button>
              <button
                type="button"
                class={`lc-preset-btn${bsRuntime === "aks" ? " is-selected" : ""}`}
                aria-pressed={bsRuntime === "aks"}
                onClick={() => selectBsRuntime("aks")}
              >
                <div class="lc-preset-head">
                  <strong>{tr(locale, "Standard (AKS)", "표준 운영 (AKS)")}</strong>
                  <span class="badge">{tr(locale, "Kubernetes", "Kubernetes")}</span>
                </div>
                <span class="lc-scenario-desc">
                  {tr(locale, "Production Kubernetes baseline with full observability. Defaults to managed PostgreSQL.", "프로덕션 운영에 권장되는 Kubernetes 기반 구성 (관리형 PostgreSQL 기본)")}
                </span>
              </button>
            </div>
          </div>

          <div class="lc-form-grid">
            <label class="lc-field">
              <span>{tr(locale, "Release version", "설치할 버전")}</span>
              <select
                class="input"
                value={bsReleaseId}
                onChange={(e) => {
                  setBsReleaseManual(true);
                  setBsReleaseId(e.currentTarget.value);
                }}
              >
                {filteredBsReleases.length === 0 ? (
                  <option value="">{tr(locale, "No releases in catalog yet", "사용 가능한 버전 없음")}</option>
                ) : (
                  filteredBsReleases.map((rel) => (
                    <option key={rel.id} value={rel.id}>
                      v{rel.id} ({rel.channels.map(shortChannelTag).join(" · ")})
                    </option>
                  ))
                )}
              </select>
            </label>

            <label class="lc-field">
              <span>{tr(locale, "Azure region", "Azure 리전")}</span>
              <select
                class="input"
                value={bsRegion}
                onChange={(e) => {
                  bsRegionEditedRef.current = true;
                  setBsRegion(e.currentTarget.value);
                }}
              >
                {regionOptions.map((r) => (
                  <option key={r.id} value={r.id}>
                    {tr(locale, r.en, r.ko)}
                  </option>
                ))}
              </select>
            </label>

            <label class="lc-field">
              <span>{tr(locale, "Edition", "에디션")}</span>
              <select
                class="input"
                value={bsEdition}
                onChange={(e) => {
                  bsEditionEditedRef.current = true;
                  setBsEdition(e.currentTarget.value);
                }}
              >
                {EDITIONS.map((ed) => (
                  <option key={ed.id} value={ed.id}>
                    {tr(locale, ed.en, ed.ko)}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <details class="lc-disclosure">
            <summary>{tr(locale, "Advanced options (channel & database hosting)", "세부 설정 (채널 · 데이터베이스 방식)")}</summary>
            <div class="lc-disclosure-body">
              <div class="lc-form-grid lc-form-grid--2">
                <label class="lc-field">
                  <span>{tr(locale, "Release channel", "릴리스 채널")}</span>
                  <select
                    class="input"
                    value={bsChannel}
                    onChange={(e) => {
                      const nextCh = e.currentTarget.value;
                      setBsChannel(nextCh);
                      setBsReleaseManual(false);
                      const firstInRing = selectDefaultBootstrapRelease(selectableReleases, nextCh);
                      setBsReleaseId(firstInRing);
                    }}
                  >
                    {availableChannels.map((ch) => (
                      <option key={ch} value={ch}>
                        {friendlyChannelLabel(ch, locale)}
                      </option>
                    ))}
                  </select>
                </label>

                <label class="lc-field">
                  <span>{tr(locale, "PostgreSQL hosting", "PostgreSQL 구성")}</span>
                  <select
                    class="input"
                    value={bsDatabase}
                    onChange={(e) => setBsDatabase(e.currentTarget.value as "managed" | "self-hosted")}
                  >
                    <option value="self-hosted">
                      {bsRuntime === "container-apps"
                        ? tr(locale, "Self-hosted PostgreSQL 16 (ACA default · In-region)", "자체 호스팅 PostgreSQL 16 (ACA 기본 · 동일 리전)")
                        : tr(locale, "Self-hosted PostgreSQL 16 (In-region)", "자체 호스팅 PostgreSQL 16 (동일 리전)")}
                    </option>
                    <option value="managed">
                      {bsRuntime === "aks"
                        ? tr(locale, "Managed PostgreSQL Flexible Server (AKS default)", "관리형 PostgreSQL Flexible Server (AKS 기본)")
                        : tr(locale, "Managed PostgreSQL Flexible Server", "관리형 PostgreSQL Flexible Server")}
                    </option>
                  </select>
                </label>
              </div>
              <p class="soft lc-inline-note">
                {tr(
                  locale,
                  `Release source: ${releaseHubUrl}. After installing, use "Connect existing FDAI" to link it here.`,
                  `릴리스 소스: ${releaseHubUrl}. 설치가 끝나면 "이미 설치된 FDAI 연결"에서 이 Hub에 연결할 수 있습니다.`,
                )}
              </p>
            </div>
          </details>

          <details class="lc-disclosure" open={!bootstrapAvailable}>
            <summary>
              {tr(locale, "Run from terminal (CLI command)", "터미널(CLI)로 직접 설치하기")}
            </summary>
            <div class="lc-disclosure-body">
              <div class="lc-cli-panel">
                <div class="lc-cli-head">
                  <strong>
                    {tr(
                      locale,
                      "Run from repository root",
                      "저장소 루트에서 실행",
                    )}
                  </strong>
                  <div class="lc-cli-controls">
                    <label class="lc-check-inline">
                      <input
                        type="checkbox"
                        checked={bsDryRun}
                        onChange={(e) => setBsDryRun(e.currentTarget.checked)}
                      />
                      <span>{tr(locale, "Dry-run preview (--dry-run)", "사전 검증 모드 (--dry-run)")}</span>
                    </label>
                    <button
                      type="button"
                      class="btn"
                      onClick={() => void copyText("azure-cli", azureCliCommand)}
                    >
                      {copiedKey === "azure-cli"
                        ? tr(locale, "Copied ✓", "복사됨 ✓")
                        : tr(locale, "Copy command", "명령 복사")}
                    </button>
                  </div>
                </div>
                <pre class="lc-code-block">{azureCliCommand}</pre>
              </div>
            </div>
          </details>

          <div class="lc-launch-footer">
            <div class="lc-quick-launch-copy">
              <div class="lc-summary-pills" aria-label={tr(locale, "Selected defaults", "선택된 설치 구성")}>
                <span class="lc-summary-pill mono">
                  {bsReleaseId ? `v${bsReleaseId}` : tr(locale, "Latest release", "최신 릴리스")} ({shortChannelTag(bsChannel)})
                </span>
                <span class="lc-summary-pill">{selectedRuntimeSummary} · {selectedDbSummary}</span>
                <span class="lc-summary-pill">
                  {selectedRegionObj ? tr(locale, selectedRegionObj.en, selectedRegionObj.ko) : bsRegion}
                </span>
                <span class="lc-summary-pill">
                  {tr(locale, selectedEditionObj.en, selectedEditionObj.ko)}
                </span>
              </div>
              <p class="lc-quick-hint">
                {bootstrapAvailable
                  ? tr(
                      locale,
                      "Uses your local Azure CLI sign-in inside /setup. No separate Hub sign-in is needed.",
                      "로컬 PC의 Azure 로그인(az login)만 사용하며, 별도 Hub 로그인은 필요하지 않습니다.",
                    )
                  : tr(
                      locale,
                      "Browser setup is disabled in remote mode. Copy and run the CLI command above on your workstation.",
                      "원격 모드에서는 웹 마법사 대신 위 CLI 명령어를 로컬 PC에서 실행하세요.",
                    )}
              </p>
            </div>
            <div class="lc-quick-launch-cta">
              {bootstrapAvailable ? (
                <a
                  href={setupWizardHref}
                  class="btn primary lc-cta-lg"
                  onClick={(event) => {
                    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) {
                      return;
                    }
                    event.preventDefault();
                    openSetupWizardModal(setupWizardLaunchOptions);
                  }}
                >
                  {tr(locale, "Start FDAI Setup Wizard →", "FDAI 설치 마법사 시작하기 →")}
                </a>
              ) : (
                <button
                  type="button"
                  class="btn primary lc-cta-lg"
                  onClick={() => void copyText("azure-cli", azureCliCommand)}
                >
                  {copiedKey === "azure-cli"
                    ? tr(locale, "CLI command copied ✓", "CLI 명령어 복사됨 ✓")
                    : tr(locale, "Copy install command", "설치 명령어 복사")}
                </button>
              )}
            </div>
          </div>
        </section>
      )}

      {scenario === "upgrade" && (
        <section class="lc-panel" aria-label={tr(locale, "Update existing FDAI", "기존 FDAI 업데이트")}>
          <div class="lc-panel-head">
            <div>
              <h2 class="panel-title">
                {tr(locale, "Update an existing FDAI environment", "기존 FDAI 버전 업데이트")}
              </h2>
              <p class="note">
                {tr(
                  locale,
                  "Update an Azure ACA/AKS resource group directly with signed Release Hub images, or send a signed Plan to an enrolled AKS Lifecycle Agent.",
                  "이미 설치된 Azure ACA/AKS 리소스 그룹을 바로 업데이트하거나, 에이전트가 연결된 AKS 환경에 서명된 업그레이드 계획을 전송합니다.",
                )}
              </p>
            </div>
          </div>

          <div class="lc-mode-switch" role="tablist" aria-label={tr(locale, "Update method", "업데이트 방식 선택")}>
            <button
              type="button"
              role="tab"
              aria-selected={upgradeMode === "direct"}
              class={`btn ${upgradeMode === "direct" ? "is-active" : ""}`}
              onClick={() => setUpgradeMode("direct")}
            >
              {tr(locale, "Azure Direct Update (ACA · AKS)", "Azure 직접 업데이트 (ACA · AKS)")}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={upgradeMode === "agent"}
              class={`btn ${upgradeMode === "agent" ? "is-active" : ""}`}
              onClick={() => setUpgradeMode("agent")}
            >
              {tr(
                locale,
                `Enrolled Agent Plan (${installations.length})`,
                `에이전트 기반 업그레이드 계획 (${installations.length})`,
              )}
            </button>
          </div>

          {upgradeMode === "direct" ? (
            <AzureDirectUpdatePanel
              locale={locale}
              initialResourceGroup={queryDefaults.rg}
              initialRelease={queryDefaults.release}
              initialChannel={queryDefaults.channel}
              releases={selectableReleases}
              allowedChannels={availableChannels}
              bootstrapStatus={bootstrapStatus}
              sharedInstallations={azureDirectResponse}
              sharedInstallationsFailed={loadFailures.some((item) => item.source === "azure-installations")}
              onUpdated={handleDirectUpdated}
            />
          ) : installations.length === 0 ? (
            <div class="lc-agent-wait-box">
              <div>
                <strong>{tr(locale, "No AKS Lifecycle Agents enrolled yet.", "아직 연결된 AKS 에이전트가 없습니다.")}</strong>
                <p class="note">
                  {tr(
                    locale,
                    "For ACA or direct Azure updates without an agent, switch to 'Azure Direct Update (ACA · AKS)' above. For AKS fleet automation, enroll an agent first.",
                    "ACA 또는 에이전트 없는 Azure 환경은 위의 'Azure 직접 업데이트 (ACA · AKS)' 탭에서 바로 업데이트할 수 있습니다. AKS 에이전트 중앙 관리를 원하면 먼저 에이전트를 연결하세요.",
                  )}
                </p>
              </div>
              <div class="lc-row-actions">
                <button type="button" class="btn primary" onClick={() => setUpgradeMode("direct")}>
                  {tr(locale, "Use Azure Direct Update", "Azure 직접 업데이트 사용")}
                </button>
                <button type="button" class="btn" onClick={() => setScenario("enroll")}>
                  {tr(locale, "Connect AKS Agent", "AKS 에이전트 연결")}
                </button>
              </div>
            </div>
          ) : (
            <>
              <div class="lc-form-grid">
                <label class="lc-field">
                  <span>{tr(locale, "Target environment", "대상 환경")}</span>
                  <select
                    class="input"
                    value={upInstallationId}
                    onChange={(e) => {
                      const id = e.currentTarget.value;
                      setUpInstallationId(id);
                      const inst = installations.find((item) => item.installation_id === id);
                      if (inst) {
                        setUpChannel(inst.channel);
                        setUpReleaseManual(false);
                        const recommended = selectDefaultUpgradeRelease(
                          selectableReleases,
                          inst.channel,
                          inst.current_release,
                        );
                        setUpReleaseId(recommended);
                      }
                    }}
                  >
                    {installations.map((inst) => (
                      <option key={inst.installation_id} value={inst.installation_id}>
                        {inst.installation_id} ({shortChannelTag(inst.channel)} ·{" "}
                        {inst.current_release
                          ? `v${inst.current_release}`
                          : tr(locale, "waiting", "연결 대기")}
                        )
                      </option>
                    ))}
                  </select>
                </label>

                <label class="lc-field">
                  <span>{tr(locale, "Target version", "목표 버전")}</span>
                  <select
                    class="input"
                    value={upReleaseId}
                    onChange={(e) => {
                      setUpReleaseManual(true);
                      setUpReleaseId(e.currentTarget.value);
                    }}
                  >
                    {filteredUpReleases.length === 0 ? (
                      <option value="">{tr(locale, "No releases in channel", "채널에 사용 가능한 버전 없음")}</option>
                    ) : (
                      filteredUpReleases.map((rel) => (
                        <option key={rel.id} value={rel.id}>
                          v{rel.id} ({rel.channels.map(shortChannelTag).join(" · ")})
                        </option>
                      ))
                    )}
                  </select>
                </label>

                <label class="lc-field">
                  <span>{tr(locale, "Subscription channel", "구독 채널")}</span>
                  <select
                    class="input"
                    value={effectiveUpChannel}
                    onChange={(e) => {
                      const nextCh = e.currentTarget.value;
                      setUpChannel(nextCh);
                      setUpReleaseManual(false);
                      const recommended = selectDefaultUpgradeRelease(
                        selectableReleases,
                        nextCh,
                        selectedUpInstallation?.current_release,
                      );
                      setUpReleaseId(recommended);
                    }}
                  >
                    {availableChannels.map((ch) => (
                      <option key={ch} value={ch}>
                        {friendlyChannelLabel(ch, locale)}
                      </option>
                    ))}
                    {selectedUpInstallation &&
                      !availableChannels.includes(selectedUpInstallation.channel) && (
                        <option value={selectedUpInstallation.channel}>
                          {friendlyChannelLabel(selectedUpInstallation.channel, locale)}
                        </option>
                      )}
                  </select>
                </label>
              </div>

              {selectedUpInstallation && (
                <div class="lc-preflight-card">
                  <div class="lc-preflight-row">
                    <span>{tr(locale, "Version change", "버전 변경")}</span>
                    <strong class="mono">
                      {selectedUpInstallation.current_release
                        ? `v${selectedUpInstallation.current_release}`
                        : tr(locale, "Not reported", "미보고")}
                    </strong>
                    <span class="soft" aria-hidden="true">→</span>
                    <strong class="mono">{upReleaseId ? `v${upReleaseId}` : "–"}</strong>
                    {upVersionChange === "upgrade" && (
                      <Badge variant="ok">{tr(locale, "Upgrade", "업그레이드")}</Badge>
                    )}
                    {upVersionChange === "same" && (
                      <Badge variant="mute">{tr(locale, "Already installed", "현재 설치 버전")}</Badge>
                    )}
                    {upVersionChange === "downgrade" && (
                      <Badge variant="warn">{tr(locale, "Downgrade blocked", "다운그레이드 제한")}</Badge>
                    )}
                    {selectedUpInstallation.current_release && (
                      <Badge variant={freshnessBadgeVariant(resolveReportFreshness(selectedUpInstallation))}>
                        {freshnessLabel(resolveReportFreshness(selectedUpInstallation), locale)}
                      </Badge>
                    )}
                  </div>
                  {selectedUpRelease && (
                    <div class="lc-preflight-row">
                      <span>{tr(locale, "Target channels", "목표 채널")}</span>
                      <ChannelBadges channels={selectedUpRelease.channels} />
                    </div>
                  )}
                  {upVersionChange === "same" && upReleaseId && (
                    <p class="note stack-xs">
                      {tr(
                        locale,
                        `This environment is already running v${upReleaseId}. Adopt a newer catalog release or pick a higher version to issue an upgrade plan.`,
                        `이 환경은 이미 v${upReleaseId} 버전을 실행 중입니다. 더 높은 버전이 카탈로그에 수락되면 업그레이드 계획을 보낼 수 있습니다.`,
                      )}
                    </p>
                  )}
                  {upVersionChange === "downgrade" && upReleaseId && selectedUpInstallation.current_release && (
                    <p class="banner warn stack-xs" role="status">
                      {tr(
                        locale,
                        `v${upReleaseId} is lower than the currently running v${selectedUpInstallation.current_release}. Downgrades cannot be sent as upgrade plans; use the rollback workflow in Environment details if you need to revert.`,
                        `선택한 v${upReleaseId}은 현재 실행 중인 v${selectedUpInstallation.current_release}보다 낮은 버전입니다. 다운그레이드는 업그레이드 계획으로 전송할 수 없으며, 이전 버전 복원이 필요하면 환경 상세의 롤백 절차를 사용하세요.`,
                      )}
                    </p>
                  )}
                </div>
              )}

              <div class="acts">
                <button
                  type="button"
                  class="btn primary"
                  disabled={
                    upBusy ||
                    !upInstallationId ||
                    !upReleaseId ||
                    upVersionChange === "downgrade" ||
                    upVersionChange === "same"
                  }
                  onClick={() => void handleIssueUpgradePlan()}
                >
                  {upBusy
                    ? tr(locale, "Sending upgrade plan...", "업데이트 계획 전송 중...")
                    : upVersionChange === "same" && upReleaseId
                      ? tr(locale, `Already on v${upReleaseId}`, `이미 v${upReleaseId} 적용됨`)
                      : upVersionChange === "downgrade"
                        ? tr(locale, "Downgrade not allowed here", "다운그레이드 계획 전송 불가")
                        : tr(
                            locale,
                            `Send update to v${upReleaseId}`,
                            `v${upReleaseId} 업데이트 계획 보내기`,
                          )}
                </button>
                {selectedUpInstallation && (
                  <Link href={installationPath(selectedUpInstallation.installation_id)} class="btn">
                    {tr(locale, "View environment details", "환경 상세 보기")}
                  </Link>
                )}
              </div>

              {upError && <p class="banner fail" role="alert">{upError}</p>}
              {upReceipt && (
                <div class="banner ok" role="status">
                  <strong>
                    ✓{" "}
                    {tr(
                      locale,
                      `Upgrade plan sent: ${upReceipt.installation_id} → v${upReceipt.release_id}`,
                      `업데이트 계획 전송 완료: ${upReceipt.installation_id} → v${upReceipt.release_id}`,
                    )}
                  </strong>
                  <p class="note stack-xs">
                    {tr(
                      locale,
                      "The cluster's Installation Agent will pick up this plan, apply it in its maintenance window, and report back once verified.",
                      "대상 환경의 에이전트가 이 계획을 받아 유지보수 구간에 적용하고, 검증을 마치면 설치 현황의 버전이 갱신됩니다.",
                    )}
                  </p>
                  <div class="acts stack-xs">
                    {upReceipt.plan_id && (
                      <Link href={planPath(upReceipt.installation_id, upReceipt.plan_id)} class="btn">
                        {tr(locale, "Inspect plan →", "계획 상세 보기 →")}
                      </Link>
                    )}
                    <Link href={installationPath(upReceipt.installation_id)} class="btn">
                      {tr(locale, "Track progress →", "진행 상태 추적 →")}
                    </Link>
                  </div>
                </div>
              )}
            </>
          )}
        </section>
      )}

      {scenario === "enroll" && (
        <section class="lc-panel" aria-label={tr(locale, "Connect existing FDAI", "이미 설치된 FDAI 연결")}>
          <div class="lc-panel-head">
            <div>
              <h2 class="panel-title">
                {tr(locale, "Connect an existing FDAI environment (AKS Agent)", "이미 설치된 FDAI 연결 (AKS 에이전트)")}
              </h2>
              <p class="note">
                {tr(
                  locale,
                  "Follow 3 quick steps so your existing AKS cluster reports its version and health here.",
                  "아래 3단계만 진행하면 이미 운영 중인 AKS 클러스터가 설치 현황에 실시간으로 표시됩니다.",
                )}
              </p>
            </div>
          </div>

          <div class="callout stack-xs">
            <strong>
              {tr(
                locale,
                "Just want to update an existing ACA or AKS installation?",
                "이미 설치된 ACA/AKS 환경의 버전만 바로 업데이트하고 싶으신가요?",
              )}
            </strong>
            <p class="note">
              {tr(
                locale,
                "You do not need to enroll an agent for ACA or direct updates. Open 'Update existing FDAI' to scan your Azure subscription and update directly.",
                "ACA 환경이나 직접 업데이트는 에이전트 등록이 필요 없습니다. '기존 FDAI 업데이트' 탭에서 Azure 구독을 검색해 바로 업데이트할 수 있습니다.",
              )}
            </p>
            <div class="acts stack-xs">
              <button
                type="button"
                class="btn primary"
                onClick={() => {
                  setUpgradeMode("direct");
                  setScenario("upgrade");
                }}
              >
                {tr(locale, "Go to Azure Direct Update →", "Azure 직접 업데이트로 이동 →")}
              </button>
            </div>
          </div>

          <ol class="lc-simple-steps">
            <li>
              <strong>{tr(locale, "1. Name this environment", "1. 연결할 환경 정보 입력")}</strong>
              <div class="lc-form-grid">
                <label class="lc-field">
                  <span>{tr(locale, "Environment ID", "환경 ID")}</span>
                  <input
                    class="input mono"
                    value={enrollInstId}
                    onInput={(e) => {
                      enrollInstIdEditedRef.current = true;
                      setEnrollInstId(e.currentTarget.value);
                    }}
                    placeholder={tr(locale, "e.g. inst-prod-kr-01", "예: inst-prod-kr-01")}
                  />
                </label>
                <label class="lc-field">
                  <span>{tr(locale, "Azure region", "Azure 리전")}</span>
                  <select
                    class="input"
                    value={enrollRegion}
                    onChange={(e) => {
                      enrollRegionEditedRef.current = true;
                      setEnrollRegion(e.currentTarget.value);
                    }}
                  >
                    {regionOptions.map((r) => (
                      <option key={r.id} value={r.id}>
                        {tr(locale, r.en, r.ko)}
                      </option>
                    ))}
                  </select>
                </label>
                <label class="lc-field">
                  <span>{tr(locale, "Initial channel", "구독 채널")}</span>
                  <select
                    class="input"
                    value={enrollChannel}
                    onChange={(e) => setEnrollChannel(e.currentTarget.value)}
                  >
                    {availableChannels.map((ch) => (
                      <option key={ch} value={ch}>
                        {friendlyChannelLabel(ch, locale)}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
            </li>

            <li>
              <strong>{tr(locale, "2. Run this command on your cluster or workstation", "2. 대상 클러스터 또는 PC에서 명령어 실행")}</strong>
              <div class="lc-cli-panel">
                <div class="lc-cli-head">
                  <span class="soft">
                    {tr(locale, "Registers the cluster's public key with this Hub", "환경의 공개키를 이 Hub에 등록 요청합니다")}
                  </span>
                  <button
                    type="button"
                    class="btn primary"
                    onClick={() => void copyText("enroll-cli", enrollCliCommand)}
                  >
                    {copiedKey === "enroll-cli"
                      ? tr(locale, "Copied ✓", "복사됨 ✓")
                      : tr(locale, "Copy command", "명령 복사")}
                  </button>
                </div>
                <pre class="lc-code-block">{enrollCliCommand}</pre>
              </div>
              <details class="lc-disclosure lc-disclosure--inline">
                <summary>{tr(locale, "Command options", "명령어 옵션")}</summary>
                <div class="lc-disclosure-body lc-cli-controls">
                  <label class="lc-check-inline">
                    <input
                      type="checkbox"
                      checked={enrollFromSource}
                      onChange={(e) => setEnrollFromSource(e.currentTarget.checked)}
                    />
                    <span>{tr(locale, "From source checkout (cargo run)", "소스 체크아웃 실행 (cargo run)")}</span>
                  </label>
                  <label class="lc-check-inline">
                    <input
                      type="checkbox"
                      checked={enrollDryRun}
                      onChange={(e) => setEnrollDryRun(e.currentTarget.checked)}
                    />
                    <span>{tr(locale, "Dry-run preview (--dry-run)", "사전 검증 (--dry-run)")}</span>
                  </label>
                </div>
              </details>
            </li>

            <li>
              <strong>{tr(locale, "3. Approve the connection request", "3. 등록 요청 승인")}</strong>
              <p class="note">
                {tr(
                  locale,
                  "Compare the public key ID on the Cluster Approvals screen and approve to finish connecting.",
                  "클러스터 승인 화면에서 공개키 ID를 확인하고 수락하면 연결이 완료됩니다.",
                )}
              </p>
              <div class="acts">
                <Link href={enrollmentsPath()} class="btn primary">
                  {tr(locale, "Open Cluster Approvals →", "클러스터 승인 화면 열기 →")}
                </Link>
              </div>
            </li>
          </ol>
        </section>
      )}

      {scenario === "offline" && (
        <section class="lc-panel" aria-label={tr(locale, "Offline Air-Gapped Bundle", "오프라인 폐쇄망 번들 설치")}>
          <div class="lc-panel-head">
            <div>
              <h2 class="panel-title">
                {tr(locale, "Offline / Air-Gapped Bundle", "오프라인 · 폐쇄망 번들 설치")}
              </h2>
              <p class="note">
                {tr(
                  locale,
                  "For environments without internet access, verify the signed release bundle and import it into your local catalog.",
                  "인터넷이 차단된 환경에서는 서명된 오프라인 번들을 검증한 뒤 로컬 카탈로그에 반입합니다.",
                )}
              </p>
            </div>
            <button type="button" class="btn" onClick={() => setScenario("bootstrap")}>
              {tr(locale, "← Back to install options", "← 설치 옵션으로 돌아가기")}
            </button>
          </div>
          <ol class="lc-step-list">
            <li>
              {tr(
                locale,
                "Bring the signed offline release bundle and detached signature archive across your approved air-gap boundary.",
                "승인된 망 연계 절차를 통해 서명된 오프라인 릴리스 번들과 서명 아카이브를 반입합니다.",
              )}
            </li>
            <li>
              {tr(
                locale,
                "Verify checksums and signatures on the Offline Bundles screen.",
                "오프라인 번들 화면에서 체크섬과 서명을 검증하고 반입합니다.",
              )}
            </li>
            <li>
              {tr(
                locale,
                "Once imported, switch to Update connected FDAI to send a signed upgrade plan.",
                "반입이 끝나면 '등록된 FDAI 업데이트'에서 업그레이드 계획을 전송할 수 있습니다.",
              )}
            </li>
          </ol>
          <div class="acts acts-gap-md">
            <Link href={bundleImportPath()} class="btn primary">
              {tr(locale, "Open Offline Bundle Import →", "오프라인 번들 가져오기 →")}
            </Link>
          </div>
        </section>
      )}

      {scenario !== "offline" && (
        <div class="lc-offline-strip">
          <span class="soft">
            {tr(
              locale,
              "Working in an air-gapped environment without internet access?",
              "인터넷이 차단된 폐쇄망 환경에 설치하시나요?",
            )}
          </span>
          <div class="lc-row-actions">
            <button type="button" class="lc-text-btn" onClick={() => setScenario("offline")}>
              {tr(locale, "See offline bundle steps", "오프라인 절차 보기")}
            </button>
            <span class="soft" aria-hidden="true">·</span>
            <Link href={bundleImportPath()} class="lc-text-btn">
              {tr(locale, "Import offline bundle →", "오프라인 번들 가져오기 →")}
            </Link>
          </div>
        </div>
      )}
    </div>
  );
}
