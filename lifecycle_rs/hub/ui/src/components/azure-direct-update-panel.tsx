import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  hubApi,
  HubApiError,
  type AzureDirectInstallation,
  type AzureDirectUpdateJob,
  type BootstrapStatus,
} from "../api";
import { tr } from "../locale";
import { compareSemver } from "../release-order";
import { Badge } from "./badge";
import { ChannelBadges } from "./channel-badges";
import { safeConsoleUrl } from "./installation-summary";

const ALL_COMPONENTS: readonly { id: string; en: string; ko: string }[] = [
  { id: "core-control-plane", en: "Core Control Plane", ko: "Core Control Plane" },
  { id: "operator-service", en: "Operator Service", ko: "Operator Service" },
  { id: "console-v1", en: "Console Web", ko: "Console Web" },
];

const UPDATE_STAGES: readonly { id: string; en: string; ko: string }[] = [
  { id: "discover", en: "Discover", ko: "설치 탐색" },
  { id: "resolve", en: "Verify Release", ko: "서명·버전 검증" },
  { id: "plan", en: "Plan", ko: "변경 계획" },
  { id: "import", en: "Images", ko: "이미지 준비" },
  { id: "migrate", en: "DB Migrate", ko: "DB 마이그레이션" },
  { id: "rollout", en: "Rollout", ko: "순차 배포" },
  { id: "verify", en: "Health Check", ko: "헬스 검증" },
];

export interface SelectableReleaseOption {
  id: string;
  channels: readonly string[];
}

export interface AzureDirectUpdatePanelProps {
  locale: "en" | "ko";
  initialResourceGroup?: string;
  initialRelease?: string;
  initialChannel?: string;
  releases: readonly SelectableReleaseOption[];
  allowedChannels: readonly string[];
  bootstrapStatus?: BootstrapStatus | null;
  onUpdated?: () => void;
}

export function shortImageLabel(image: string): string {
  const trimmed = image.trim();
  if (!trimmed) return "–";
  const lastSlash = trimmed.lastIndexOf("/");
  const tail = lastSlash >= 0 ? trimmed.slice(lastSlash + 1) : trimmed;
  const atIdx = tail.indexOf("@sha256:");
  if (atIdx >= 0) {
    return `${tail.slice(0, atIdx)}@sha256:${tail.slice(atIdx + 8, atIdx + 20)}…`;
  }
  return tail;
}

export function runtimeLabel(runtime: string): string {
  const r = runtime.trim().toLowerCase();
  if (r === "aks") return "AKS";
  if (r === "aca" || r === "container-apps") return "ACA";
  return "Auto";
}

export function mergeBootstrapDirectInstallations(
  recorded: readonly AzureDirectInstallation[],
  bootstrapStatus: BootstrapStatus | null,
): readonly AzureDirectInstallation[] {
  const byRg = new Map<string, AzureDirectInstallation>();
  for (const item of recorded) {
    byRg.set(item.resource_group, item);
  }
  const lastRg = bootstrapStatus?.last_decision?.resource_group?.trim();
  if (bootstrapStatus?.deployment_ready && lastRg && !byRg.has(lastRg)) {
    const rt = bootstrapStatus.last_decision?.runtime_platform?.toLowerCase() === "aks" ? "aks" : "aca";
    byRg.set(lastRg, {
      resource_group: lastRg,
      subscription_id: bootstrapStatus.last_decision?.subscription_id ?? "",
      region: bootstrapStatus.last_decision?.region ?? bootstrapStatus.guided_profile.region ?? "",
      runtime: rt,
      edition: bootstrapStatus.last_decision?.edition ?? bootstrapStatus.guided_profile.edition ?? null,
      database_mode:
        bootstrapStatus.last_decision?.database_placement ??
        bootstrapStatus.guided_profile.database_placement ??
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
}

export function resolveDirectUpdateChannel(
  requestedChannel: string,
  allowedChannels: readonly string[],
): string {
  const normalized = requestedChannel.trim().toUpperCase();
  if (normalized && allowedChannels.includes(normalized)) return normalized;
  return allowedChannels[0] ?? "RELEASE";
}

export function resolveTargetVersionForChannel(
  requestedVersion: string,
  channelReleases: readonly SelectableReleaseOption[],
): string {
  const trimmed = requestedVersion.trim().replace(/^v/i, "");
  if (!trimmed) return "";
  return channelReleases.some((rel) => rel.id === trimmed) ? trimmed : "";
}

export function buildDirectUpdateCliFallback(params: {
  resourceGroup: string;
  runtime: string;
  releaseHubUrl: string;
  channel: string;
  targetVersion?: string;
  selectedComponents: readonly string[];
  skipMigrations?: boolean;
  allowRollback?: boolean;
  overrideAgent?: boolean;
}): string {
  const cmdParts = [
    "fdai-hub update-console",
    `--resource-group ${params.resourceGroup}`,
    `--runtime ${params.runtime}`,
    `--hub-url ${params.releaseHubUrl}`,
    `--channel ${params.channel}`,
    ...(params.targetVersion?.trim() ? [`--version ${params.targetVersion.trim()}`] : []),
    ...(params.selectedComponents.length < ALL_COMPONENTS.length
      ? [`--only ${params.selectedComponents.join(",")}`]
      : []),
    ...(params.skipMigrations ? ["--skip-migrations"] : []),
    ...(params.allowRollback ? ["--allow-rollback"] : []),
    ...(params.overrideAgent ? ["--override-lifecycle-agent"] : []),
  ];
  return cmdParts.join(" ");
}

function planStatusVariant(status: string): "ok" | "info" | "warn" | "mute" {
  if (status === "UPDATE") return "info";
  if (status === "UP-TO-DATE") return "ok";
  if (status === "DOWNGRADE") return "warn";
  return "mute";
}

function planStatusLabel(status: string, locale: "en" | "ko"): string {
  if (status === "UPDATE") return tr(locale, "Update", "업데이트 예정");
  if (status === "UP-TO-DATE") return tr(locale, "Up to date", "최신 상태");
  if (status === "DOWNGRADE") return tr(locale, "Downgrade", "다운그레이드");
  return status;
}

export function AzureDirectUpdatePanel({
  locale,
  initialResourceGroup = "",
  initialRelease = "",
  initialChannel = "",
  releases,
  allowedChannels,
  bootstrapStatus = null,
  onUpdated,
}: AzureDirectUpdatePanelProps) {
  const [loading, setLoading] = useState(true);
  const [discovering, setDiscovering] = useState(false);
  const [starting, setStarting] = useState(false);
  const [aborting, setAborting] = useState(false);
  const [remoteMode, setRemoteMode] = useState(false);
  const [localExecuteEnabled, setLocalExecuteEnabled] = useState(false);
  const [releaseHubUrl, setReleaseHubUrl] = useState("https://hub.msfdai.com");
  const [recorded, setRecorded] = useState<readonly AzureDirectInstallation[]>([]);
  const [job, setJob] = useState<AzureDirectUpdateJob | null>(null);
  const [discoverNotice, setDiscoverNotice] = useState("");
  const [errorMsg, setErrorMsg] = useState("");
  const [cliFallback, setCliFallback] = useState("");
  const [copiedCli, setCopiedCli] = useState(false);

  const [resourceGroup, setResourceGroup] = useState(initialResourceGroup);
  const [subscriptionId, setSubscriptionId] = useState("");
  const [runtime, setRuntime] = useState<"auto" | "aca" | "aks">("auto");
  const [channel, setChannel] = useState(() =>
    resolveDirectUpdateChannel(initialChannel || "RELEASE", allowedChannels),
  );
  const [targetVersion, setTargetVersion] = useState(initialRelease);
  const [selectedComponents, setSelectedComponents] = useState<string[]>([
    "core-control-plane",
    "operator-service",
    "console-v1",
  ]);
  const [skipMigrations, setSkipMigrations] = useState(false);
  const [allowRollback, setAllowRollback] = useState(false);
  const [overrideAgent, setOverrideAgent] = useState(false);

  // Merge live completed `/setup` session if it hasn't been persisted into azure_direct_installations yet.
  const combinedInstallations = useMemo<readonly AzureDirectInstallation[]>(
    () => mergeBootstrapDirectInstallations(recorded, bootstrapStatus),
    [recorded, bootstrapStatus],
  );

  const selectedRecord = useMemo(
    () =>
      combinedInstallations.find(
        (item) => item.resource_group.toLowerCase() === resourceGroup.trim().toLowerCase(),
      ) ?? null,
    [combinedInstallations, resourceGroup],
  );

  const channelReleases = useMemo(() => {
    const filtered = releases.filter((r) =>
      r.channels.length > 0 ? r.channels.includes(channel) : channel === "RELEASE",
    );
    return [...filtered].sort((a, b) => compareSemver(b.id, a.id));
  }, [releases, channel]);

  const latestInChannel = channelReleases[0]?.id ?? "";
  const selectedTargetVersion = useMemo(
    () => resolveTargetVersionForChannel(targetVersion, channelReleases),
    [targetVersion, channelReleases],
  );

  const mountedRef = useRef(true);
  const autoSelectedRef = useRef(Boolean(initialResourceGroup));
  const onUpdatedRef = useRef(onUpdated);
  onUpdatedRef.current = onUpdated;
  const pollSeqRef = useRef(0);
  const prevJobPhaseRef = useRef<string | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (initialResourceGroup) {
      autoSelectedRef.current = true;
      setResourceGroup(initialResourceGroup);
    }
  }, [initialResourceGroup]);

  useEffect(() => {
    if (initialChannel) {
      setChannel(resolveDirectUpdateChannel(initialChannel, allowedChannels));
    }
  }, [initialChannel, allowedChannels]);

  useEffect(() => {
    if (initialRelease) {
      setTargetVersion(initialRelease);
    }
  }, [initialRelease]);

  useEffect(() => {
    let active = true;
    void hubApi
      .listAzureInstallations()
      .then((res) => {
        if (!active) return;
        setRemoteMode(res.remote_mode);
        setLocalExecuteEnabled(res.local_execute_enabled);
        setReleaseHubUrl(res.release_hub_url || "https://hub.msfdai.com");
        setRecorded(res.installations ?? []);
        if (res.active_job) setJob(res.active_job);
        if (!initialResourceGroup && !autoSelectedRef.current) {
          const first = res.installations?.[0];
          if (first) {
            autoSelectedRef.current = true;
            setResourceGroup(first.resource_group);
            if (first.subscription_id) setSubscriptionId(first.subscription_id);
            if (first.runtime === "aca" || first.runtime === "aks") setRuntime(first.runtime);
            if (!initialChannel && first.channel) setChannel(first.channel);
          }
        }
      })
      .catch(() => {
        // Non-fatal: manual RG input still works
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, []);

  // Auto-select once from completed bootstrap session if nothing was selected yet
  useEffect(() => {
    if (autoSelectedRef.current) return;
    if (!resourceGroup && combinedInstallations.length > 0) {
      const first = combinedInstallations[0]!;
      autoSelectedRef.current = true;
      setResourceGroup(first.resource_group);
      if (first.subscription_id) setSubscriptionId(first.subscription_id);
      if (first.runtime === "aca" || first.runtime === "aks") setRuntime(first.runtime);
      if (!initialChannel && first.channel) setChannel(first.channel);
    }
  }, [combinedInstallations, resourceGroup, initialChannel]);

  // Poll live update job sequentially while running with monotonic sequence guard
  useEffect(() => {
    if (job?.phase !== "running") return;
    let cancelled = false;
    let timerId: number | null = null;
    const runPoll = async () => {
      const seq = ++pollSeqRef.current;
      try {
        const res = await hubApi.getAzureDirectUpdateStatus();
        if (cancelled || !mountedRef.current || seq !== pollSeqRef.current) return;
        setLocalExecuteEnabled(res.local_execute_enabled);
        if (res.job) {
          setJob(res.job);
          if (res.job.phase !== "running") return;
        }
      } catch {
        // Transient poll failure; retry after delay
      }
      if (!cancelled && mountedRef.current) {
        timerId = window.setTimeout(() => void runPoll(), 2_000);
      }
    };
    timerId = window.setTimeout(() => void runPoll(), 2_000);
    return () => {
      cancelled = true;
      if (timerId !== null) window.clearTimeout(timerId);
    };
  }, [job?.phase]);

  // Trigger post-update refresh independently of the poll effect cleanup when a running job finishes
  useEffect(() => {
    const prev = prevJobPhaseRef.current;
    const next = job?.phase ?? null;
    prevJobPhaseRef.current = next;
    if (prev === "running" && next !== null && next !== "running") {
      void hubApi
        .listAzureInstallations()
        .then((listRes) => {
          if (mountedRef.current) setRecorded(listRes.installations ?? []);
        })
        .catch(() => {});
      onUpdatedRef.current?.();
    }
  }, [job?.phase]);

  function selectInstallationCard(item: AzureDirectInstallation) {
    autoSelectedRef.current = true;
    setResourceGroup(item.resource_group);
    setSubscriptionId(item.subscription_id || "");
    setRuntime(item.runtime === "aks" ? "aks" : item.runtime === "aca" ? "aca" : "auto");
    if (item.channel && allowedChannels.includes(item.channel) && item.channel !== channel) {
      setChannel(item.channel);
      setTargetVersion("");
    }
    setErrorMsg("");
  }

  function toggleComponent(compId: string) {
    setSelectedComponents((prev) => {
      if (prev.includes(compId)) {
        return prev.length > 1 ? prev.filter((c) => c !== compId) : prev;
      }
      return [...prev, compId];
    });
  }

  async function handleDiscover(rgOnly?: string) {
    if (discovering) return;
    setDiscovering(true);
    setErrorMsg("");
    setDiscoverNotice("");
    try {
      const res = await hubApi.discoverAzureInstallations(
        rgOnly?.trim() ? { resource_group: rgOnly.trim() } : {},
      );
      setRecorded(res.installations ?? []);
      if (res.discovered_count > 0) {
        setDiscoverNotice(
          tr(
            locale,
            `Found ${res.discovered_count} existing Azure FDAI installation(s) in subscription ${res.subscription_id}.`,
            `Azure 구독(${res.subscription_id})에서 기존 FDAI 설치본 ${res.discovered_count}건을 찾았습니다.`,
          ),
        );
        const first = res.installations[0];
        if (first && !resourceGroup.trim()) {
          selectInstallationCard(first);
        }
      } else {
        setDiscoverNotice(
          tr(
            locale,
            "No FDAI Container Apps were auto-detected in the current subscription. Enter an existing resource group name directly below.",
            "현재 구독에서 FDAI Container Apps를 자동 감지하지 못했습니다. 아래에 기존 리소스 그룹 이름을 직접 입력해 사전 점검할 수 있습니다.",
          ),
        );
      }
    } catch (err) {
      const msg = err instanceof HubApiError ? err.message : String(err);
      setErrorMsg(
        tr(
          locale,
          `Azure discovery failed (${msg}). Confirm 'az login' or VM managed identity access, or enter the resource group manually.`,
          `Azure 기존 설치 검색에 실패했습니다 (${msg}). az login 또는 VM 관리 ID 권한을 확인하거나 리소스 그룹을 직접 입력하세요.`,
        ),
      );
    } finally {
      setDiscovering(false);
    }
  }

  async function handleRunUpdate(dryRun: boolean) {
    const rg = resourceGroup.trim();
    if (!rg) {
      setErrorMsg(
        tr(
          locale,
          "Enter or select an existing Azure Resource Group first.",
          "업데이트할 Azure 리소스 그룹을 먼저 선택하거나 입력하세요.",
        ),
      );
      return;
    }
    setStarting(true);
    setErrorMsg("");
    setCliFallback("");
    try {
      const started = await hubApi.startAzureDirectUpdate({
        resource_group: rg,
        ...(subscriptionId.trim() ? { subscription_id: subscriptionId.trim() } : {}),
        runtime,
        channel,
        ...(selectedTargetVersion ? { target_version: selectedTargetVersion } : {}),
        components: selectedComponents,
        dry_run: dryRun,
        skip_migrations: skipMigrations,
        allow_rollback: allowRollback,
        override_lifecycle_agent: overrideAgent,
      });
      setJob(started);
    } catch (err) {
      if (err instanceof HubApiError && err.reasonCode === "live_execute_not_enabled") {
        setErrorMsg(
          tr(
            locale,
            "Live Azure updates from the browser require starting fdai-hub with FDAI_BOOTSTRAP_EXECUTE=1. You can run a Dry-Run preview here or copy the exact CLI command below.",
            "웹 UI에서 실제 Azure 업데이트를 실행하려면 FDAI_BOOTSTRAP_EXECUTE=1 환경 변수로 fdai-hub를 실행해야 합니다. 여기서 사전 점검(Dry-Run)을 먼저 확인하거나 아래 CLI 명령으로 바로 실행하세요.",
          ),
        );
        setCliFallback(
          buildDirectUpdateCliFallback({
            resourceGroup: rg,
            runtime,
            releaseHubUrl,
            channel,
            ...(selectedTargetVersion ? { targetVersion: selectedTargetVersion } : {}),
            selectedComponents,
            skipMigrations,
            allowRollback,
            overrideAgent,
          }),
        );
      } else {
        const msg = err instanceof HubApiError ? err.message : String(err);
        setErrorMsg(
          tr(locale, `Could not start Azure update (${msg}).`, `Azure 업데이트를 시작하지 못했습니다 (${msg}).`),
        );
      }
    } finally {
      setStarting(false);
    }
  }

  async function handleAbort() {
    if (aborting) return;
    setAborting(true);
    setErrorMsg("");
    try {
      await hubApi.abortAzureDirectUpdate();
    } catch (err) {
      const msg = err instanceof HubApiError ? err.message : String(err);
      setErrorMsg(
        tr(
          locale,
          `Could not abort Azure update (${msg}).`,
          `Azure 업데이트를 중단하지 못했습니다 (${msg}).`,
        ),
      );
    } finally {
      setAborting(false);
    }
  }

  async function copyCli(cmd: string) {
    try {
      await navigator.clipboard.writeText(cmd);
      setCopiedCli(true);
      window.setTimeout(() => setCopiedCli(false), 1800);
    } catch {
      // ignore clipboard restrictions
    }
  }

  const effectiveTargetVer = selectedTargetVersion || latestInChannel;
  const currentVer = selectedRecord?.current_release ?? "";
  const versionDiff =
    currentVer && effectiveTargetVer ? compareSemver(effectiveTargetVer, currentVer) : null;
  const isRunning = job?.phase === "running";
  const jobConsoleUrl = safeConsoleUrl(job?.console_url ?? selectedRecord?.console_url);

  if (remoteMode) {
    return (
      <div class="callout">
        <strong>
          {tr(
            locale,
            "Direct Azure updates run from a local Hub workstation or jumpbox",
            "Azure 직접 업데이트는 로컬 Hub(워크스테이션·관리 VM)에서 실행합니다",
          )}
        </strong>
        <p class="note">
          {tr(
            locale,
            "Remote Hub mode disables local Azure CLI execution by policy. Run `fdai-hub update-console --resource-group <RG>` on a machine with Azure CLI access, or connect an AKS Lifecycle Agent.",
            "원격 Hub 모드에서는 보안 정책상 서버 측 Azure CLI 실행이 비활성화되어 있습니다. Azure CLI 권한이 있는 로컬/VM에서 `fdai-hub update-console --resource-group <RG>`를 실행하거나 에이전트를 연결하세요.",
          )}
        </p>
      </div>
    );
  }

  return (
    <div class="lc-direct-update">
      <div class="lc-direct-toolbar">
        <div>
          <strong>
            {tr(
              locale,
              "Existing Azure Installations (ACA · AKS Direct Update)",
              "기존 Azure 설치 환경 (ACA · AKS 직접 업데이트)",
            )}
          </strong>
          <p class="note">
            {tr(
              locale,
              "Update an already-installed ACA or AKS resource group directly using signed Release Hub images, DB migrations, live health verification, and automatic rollback — no AKS agent enrollment required.",
              "이미 설치된 ACA/AKS 리소스 그룹을 에이전트 등록 없이 바로 업데이트합니다. Release Hub 서명 검증, DB 마이그레이션, 라이브 헬스 검증, 실패 시 자동 롤백을 지원합니다.",
            )}
          </p>
        </div>
        <div class="acts">
          <button
            type="button"
            class="btn"
            disabled={discovering || isRunning}
            onClick={() => void handleDiscover()}
          >
            {discovering
              ? tr(locale, "Scanning Azure...", "Azure 구독 검색 중...")
              : tr(locale, "Scan Azure Subscription", "Azure 구독에서 기존 설치 검색")}
          </button>
        </div>
      </div>

      {discoverNotice && (
        <p class="banner" role="status">
          {discoverNotice}
        </p>
      )}

      {!loading && combinedInstallations.length > 0 && (
        <div class="lc-azure-cards" role="list" aria-label={tr(locale, "Detected Azure installations", "감지된 Azure 설치 목록")}>
          {combinedInstallations.map((item) => {
            const isSelected =
              item.resource_group.toLowerCase() === resourceGroup.trim().toLowerCase();
            const hasUpdate =
              Boolean(item.current_release && latestInChannel) &&
              compareSemver(latestInChannel, item.current_release!) > 0;
            const itemConsole = safeConsoleUrl(item.console_url);
            return (
              <div
                key={item.resource_group}
                role="listitem"
                class={`lc-azure-card ${isSelected ? "is-selected" : ""}`}
                onClick={() => selectInstallationCard(item)}
              >
                <div class="lc-azure-card-top">
                  <div class="lc-azure-card-title">
                    <strong class="mono">{item.resource_group}</strong>
                    <Badge variant="info">{runtimeLabel(item.runtime)}</Badge>
                    {item.region && <span class="soft mono">{item.region}</span>}
                    {item.edition && <span class="soft">· {item.edition}</span>}
                  </div>
                  <div class="lc-azure-card-badges">
                    {item.current_release ? (
                      <Badge variant={hasUpdate ? "warn" : "ok"}>
                        {hasUpdate
                          ? tr(
                              locale,
                              `v${item.current_release} → v${latestInChannel} available`,
                              `v${item.current_release} → v${latestInChannel} 업데이트 가능`,
                            )
                          : tr(locale, `v${item.current_release} (Latest)`, `v${item.current_release} (최신)`)}
                      </Badge>
                    ) : (
                      <Badge variant="mute">
                        {tr(locale, "Version checked on Dry-Run", "사전 점검 시 버전 확인")}
                      </Badge>
                    )}
                  </div>
                </div>
                <div class="lc-azure-card-foot">
                  <span class="soft">
                    {item.workloads.length > 0
                      ? item.workloads
                          .map((w) => `${w.component}${w.current_version ? ` (v${w.current_version})` : ""}`)
                          .join(" · ")
                      : item.source === "setup"
                        ? tr(locale, "Deployed via FDAI Setup Wizard", "FDAI 설치 마법사로 설치됨")
                        : tr(locale, "Discovered via Azure CLI", "Azure CLI로 검색됨")}
                  </span>
                  <div class="lc-row-actions">
                    {itemConsole && (
                      <a
                        href={itemConsole}
                        target="_blank"
                        rel="noreferrer"
                        class="btn"
                        onClick={(e) => e.stopPropagation()}
                      >
                        {tr(locale, "Open Console ↗", "Console 열기 ↗")}
                      </a>
                    )}
                    <button
                      type="button"
                      class={`btn ${isSelected ? "primary" : ""}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        selectInstallationCard(item);
                      }}
                    >
                      {isSelected
                        ? tr(locale, "Selected ✓", "선택됨 ✓")
                        : tr(locale, "Select", "선택")}
                    </button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      <div class="lc-form-grid">
        <label class="lc-field">
          <span>{tr(locale, "Target Resource Group", "대상 Azure 리소스 그룹")}</span>
          <input
            class="input mono"
            value={resourceGroup}
            disabled={isRunning}
            placeholder="e.g. hictest2-fdai-rg-poc"
            onInput={(e) => {
              const nextRg = e.currentTarget.value;
              autoSelectedRef.current = true;
              setResourceGroup(nextRg);
              const matched = combinedInstallations.find(
                (item) => item.resource_group.toLowerCase() === nextRg.trim().toLowerCase(),
              );
              setSubscriptionId(matched?.subscription_id ?? "");
            }}
          />
        </label>

        <label class="lc-field">
          <span>{tr(locale, "Target Version", "목표 버전")}</span>
          <select
            class="input"
            value={selectedTargetVersion}
            disabled={isRunning}
            onChange={(e) => setTargetVersion(e.currentTarget.value)}
          >
            <option value="">
              {latestInChannel
                ? tr(
                    locale,
                    `Latest in ${channel} (v${latestInChannel})`,
                    `${channel} 채널 최신 자동 선택 (v${latestInChannel})`,
                  )
                : tr(locale, `Latest in ${channel}`, `${channel} 채널 최신 자동 선택`)}
            </option>
            {channelReleases.map((rel) => {
              const isCurrent = currentVer && rel.id === currentVer;
              return (
                <option key={rel.id} value={rel.id}>
                  v{rel.id}
                  {isCurrent ? tr(locale, " (Currently installed)", " (현재 설치됨)") : ""}
                </option>
              );
            })}
          </select>
        </label>

        <label class="lc-field">
          <span>{tr(locale, "Release Channel", "릴리스 채널")}</span>
          <select
            class="input"
            value={channel}
            disabled={isRunning}
            onChange={(e) => {
              setChannel(e.currentTarget.value);
              setTargetVersion("");
            }}
          >
            {allowedChannels.map((ch) => (
              <option key={ch} value={ch}>
                {ch}
              </option>
            ))}
          </select>
        </label>

        <label class="lc-field">
          <span>{tr(locale, "Runtime", "실행 런타임")}</span>
          <select
            class="input"
            value={runtime}
            disabled={isRunning}
            onChange={(e) => setRuntime(e.currentTarget.value as "auto" | "aca" | "aks")}
          >
            <option value="auto">{tr(locale, "Auto-detect (ACA / AKS)", "자동 감지 (ACA / AKS)")}</option>
            <option value="aca">Azure Container Apps (ACA)</option>
            <option value="aks">Azure Kubernetes Service (AKS)</option>
          </select>
        </label>
      </div>

      <div class="lc-preflight-card">
        <div class="lc-preflight-row">
          <span>{tr(locale, "Version transition", "버전 변경")}</span>
          <strong class="mono">
            {currentVer ? `v${currentVer}` : tr(locale, "Detect on Dry-Run", "사전 점검 시 확인")}
          </strong>
          <span class="soft" aria-hidden="true">→</span>
          <strong class="mono">{effectiveTargetVer ? `v${effectiveTargetVer}` : "Latest"}</strong>
          {versionDiff !== null && versionDiff > 0 && (
            <Badge variant="info">{tr(locale, "Upgrade ready", "업그레이드 가능")}</Badge>
          )}
          {versionDiff === 0 && (
            <Badge variant="ok">{tr(locale, "Already on target version", "이미 최신 버전")}</Badge>
          )}
          {versionDiff !== null && versionDiff < 0 && (
            <Badge variant="warn">{tr(locale, "Downgrade (requires rollback option)", "다운그레이드 (롤백 허용 필요)")}</Badge>
          )}
          <ChannelBadges channels={[channel === "all" ? "RELEASE" : channel]} />
        </div>

        <div class="lc-component-pills">
          <span class="soft">{tr(locale, "Components", "업데이트 대상")}:</span>
          {ALL_COMPONENTS.map((comp) => {
            const checked = selectedComponents.includes(comp.id);
            return (
              <label key={comp.id} class={`lc-comp-chip ${checked ? "is-checked" : ""}`}>
                <input
                  type="checkbox"
                  checked={checked}
                  disabled={isRunning}
                  onChange={() => toggleComponent(comp.id)}
                />
                <span>{tr(locale, comp.en, comp.ko)}</span>
              </label>
            );
          })}
        </div>

        <details class="lc-disclosure lc-disclosure--inline">
          <summary>{tr(locale, "Advanced update options", "고급 업데이트 옵션")}</summary>
          <div class="lc-disclosure-body lc-cli-controls">
            <label class="lc-check-inline">
              <input
                type="checkbox"
                checked={skipMigrations}
                disabled={isRunning}
                onChange={(e) => setSkipMigrations(e.currentTarget.checked)}
              />
              <span>{tr(locale, "Skip DB migrations (--skip-migrations)", "DB 마이그레이션 건너뛰기 (--skip-migrations)")}</span>
            </label>
            <label class="lc-check-inline">
              <input
                type="checkbox"
                checked={allowRollback}
                disabled={isRunning}
                onChange={(e) => setAllowRollback(e.currentTarget.checked)}
              />
              <span>{tr(locale, "Allow downgrade / rollback (--allow-rollback)", "이전 버전 다운그레이드 허용 (--allow-rollback)")}</span>
            </label>
            <label class="lc-check-inline">
              <input
                type="checkbox"
                checked={overrideAgent}
                disabled={isRunning}
                onChange={(e) => setOverrideAgent(e.currentTarget.checked)}
              />
              <span>{tr(locale, "Override Lifecycle Agent guard", "Lifecycle Agent 감지 시 강제 진행")}</span>
            </label>
          </div>
        </details>
      </div>

      <div class="acts lc-direct-actions">
        <button
          type="button"
          class="btn"
          disabled={starting || isRunning || !resourceGroup.trim()}
          onClick={() => void handleRunUpdate(true)}
        >
          {starting
            ? tr(locale, "Starting...", "시작 중...")
            : tr(locale, "Preview Plan (Dry-Run)", "사전 점검 (Dry-Run)")}
        </button>
        <button
          type="button"
          class="btn primary"
          disabled={starting || isRunning || !resourceGroup.trim()}
          onClick={() => void handleRunUpdate(false)}
        >
          {isRunning
            ? tr(locale, "Updating...", "업데이트 진행 중...")
            : tr(locale, "Apply Update Now", "업데이트 실행")}
        </button>
        {resourceGroup.trim() && (
          <button
            type="button"
            class="btn"
            disabled={discovering || isRunning}
            onClick={() => void handleDiscover(resourceGroup)}
          >
            {tr(locale, "Inspect RG Version", "이 RG 현재 버전 조회")}
          </button>
        )}
        {isRunning && (
          <button type="button" class="btn" disabled={aborting} onClick={() => void handleAbort()}>
            {aborting ? tr(locale, "Cancelling...", "취소 중...") : tr(locale, "Cancel", "취소")}
          </button>
        )}
      </div>

      {!localExecuteEnabled && (
        <p class="note stack-xs">
          {tr(
            locale,
            "Note: Dry-Run preview works immediately. To apply live updates from this button, start fdai-hub with FDAI_BOOTSTRAP_EXECUTE=1.",
            "참고: 사전 점검(Dry-Run)은 바로 실행됩니다. 웹 버튼으로 실제 업데이트를 적용하려면 FDAI_BOOTSTRAP_EXECUTE=1로 fdai-hub를 실행하세요.",
          )}
        </p>
      )}

      {errorMsg && (
        <p class="banner fail stack-xs" role="alert">
          {errorMsg}
        </p>
      )}

      {cliFallback && (
        <div class="lc-cli-panel stack-xs">
          <div class="lc-cli-head">
            <span class="soft">{tr(locale, "Run this exact command in your terminal", "터미널에서 아래 명령으로 바로 업데이트할 수 있습니다")}</span>
            <button type="button" class="btn" onClick={() => void copyCli(cliFallback)}>
              {copiedCli ? tr(locale, "Copied ✓", "복사됨 ✓") : tr(locale, "Copy CLI", "CLI 복사")}
            </button>
          </div>
          <pre class="lc-code-block">{cliFallback}</pre>
        </div>
      )}

      {job && (
        <section class="lc-update-job-card" aria-live="polite">
          <div class="lc-update-job-head">
            <div class="lc-azure-card-title">
              {isRunning && <span class="lc-live-pulse" aria-hidden="true" />}
              <strong>
                {job.dry_run
                  ? tr(locale, "Update Preflight (Dry-Run)", "업데이트 사전 점검 (Dry-Run)")
                  : tr(locale, "Live Azure Update", "Azure 라이브 업데이트")}
                {" · "}
                <span class="mono">{job.resource_group}</span>
              </strong>
              <Badge
                variant={
                  job.phase === "ready"
                    ? "ok"
                    : job.phase === "running"
                      ? "info"
                      : job.phase === "failed"
                        ? "fail"
                        : "warn"
                }
              >
                {job.phase === "running"
                  ? tr(locale, `Running (${job.stage_index}/${job.stage_total})`, `진행 중 (${job.stage_index}/${job.stage_total})`)
                  : job.phase === "ready"
                    ? job.dry_run
                      ? tr(locale, "Preflight Ready", "사전 점검 완료")
                      : tr(locale, "Update Complete", "업데이트 완료")
                    : job.phase === "aborted"
                      ? tr(locale, "Cancelled", "취소됨")
                      : tr(locale, "Failed", "실패")}
              </Badge>
              {job.resolved_version && <Badge variant="mute">{`v${job.resolved_version}`}</Badge>}
              {job.signature_verified && (
                <Badge variant="ok">{tr(locale, "Signature verified ✓", "서명 검증됨 ✓")}</Badge>
              )}
              {job.rollback_triggered && (
                <Badge variant="warn">{tr(locale, "Auto-rollback triggered", "자동 롤백 수행됨")}</Badge>
              )}
            </div>
            <span class="soft mono">{job.job_id}</span>
          </div>

          <ol class="lc-update-stages" aria-label={tr(locale, "Update progress stages", "업데이트 진행 단계")}>
            {UPDATE_STAGES.map((st, idx) => {
              const stepNum = idx + 1;
              const isDone = job.phase === "ready" || stepNum < job.stage_index;
              const isActive = job.phase === "running" && stepNum === job.stage_index;
              const isFailed = job.phase === "failed" && stepNum === job.stage_index;
              const cls = isFailed
                ? "is-failed"
                : isActive
                  ? "is-active"
                  : isDone
                    ? "is-done"
                    : "is-pending";
              return (
                <li key={st.id} class={`lc-update-stage ${cls}`}>
                  <span class="lc-update-stage-num">{isDone ? "✓" : stepNum}</span>
                  <span>{tr(locale, st.en, st.ko)}</span>
                </li>
              );
            })}
          </ol>

          <p class={job.phase === "failed" ? "banner fail" : job.phase === "ready" ? "banner" : "note"}>
            {job.message}
          </p>

          {job.delivery_mode && (
            <p class="soft">
              {tr(locale, "Delivery mode", "이미지 전달 방식")}:{" "}
              <code class="mono">{job.delivery_mode}</code>
            </p>
          )}

          {job.plan_items.length > 0 && (
            <div class="table-scroll">
              <table class="t" aria-label={tr(locale, "Component update plan", "컴포넌트별 변경 계획")}>
                <thead>
                  <tr>
                    <th scope="col">{tr(locale, "Component", "컴포넌트")}</th>
                    <th scope="col">{tr(locale, "Status", "상태")}</th>
                    <th scope="col">{tr(locale, "Workload", "워크로드")}</th>
                    <th scope="col">{tr(locale, "Current → Target", "현재 → 목표 이미지")}</th>
                  </tr>
                </thead>
                <tbody>
                  {job.plan_items.map((item) => (
                    <tr key={item.component}>
                      <td class="mono">{item.component}</td>
                      <td>
                        <Badge variant={planStatusVariant(item.status)}>
                          {planStatusLabel(item.status, locale)}
                        </Badge>
                      </td>
                      <td class="mono">{item.workload || "–"}</td>
                      <td class="mono lc-image-diff">
                        <span class="soft">{shortImageLabel(item.current_image)}</span>
                        {" → "}
                        <strong>{shortImageLabel(item.target_image)}</strong>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          <div class="acts stack-xs">
            {job.phase === "ready" && job.dry_run && !job.already_current && (
              <button
                type="button"
                class="btn primary"
                disabled={starting}
                onClick={() => void handleRunUpdate(false)}
              >
                {tr(locale, "Proceed with Live Update", "이 계획대로 업데이트 실행")}
              </button>
            )}
            {job.phase === "ready" && !job.dry_run && jobConsoleUrl && (
              <a href={jobConsoleUrl} target="_blank" rel="noreferrer" class="btn primary">
                {tr(locale, "Open Updated Console ↗", "업데이트된 Console 열기 ↗")}
              </a>
            )}
            <button type="button" class="btn" onClick={() => void copyCli(job.cli_command)}>
              {copiedCli
                ? tr(locale, "Copied CLI ✓", "CLI 복사됨 ✓")
                : tr(locale, "Copy equivalent CLI", "동일 CLI 명령 복사")}
            </button>
          </div>

          {job.logs.length > 0 && (
            <details class="lc-disclosure lc-disclosure--inline" open={isRunning || job.phase === "failed"}>
              <summary>
                {tr(locale, `Execution log (${job.logs.length} lines)`, `실행 로그 보기 (${job.logs.length}줄)`)}
              </summary>
              <pre class="lc-code-block lc-update-log">
                {job.logs.map((l) => l.message).join("\n")}
              </pre>
            </details>
          )}
        </section>
      )}
    </div>
  );
}
