import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  hubApi,
  HubApiError,
  type AzureDirectInstallation,
  type AzureDirectInstallationsResponse,
  type AzureDirectUpdateJob,
  type AzureDirectUpdateRequest,
  type AzureUpdateLastRun,
  type BootstrapStatus,
} from "../api";
import { installationsOf, runAzureSearch, searchedRecently, type AzureSearchState } from "../azure-search";
import { describeHubError, isApproverRequired } from "../hub-errors";
import { tr } from "../locale";
import { startSequentialPoller } from "../polling";
import { compareSemver } from "../release-order";
import { catalogPath } from "../router";
import { restoreReviewed, storeReviewed, type ReviewedDryRun } from "./azure-update-reviewed";
import { formatTimestamp } from "../format";
import { Link } from "./link";
import { jobMessage, UpdateManualChanges, UpdateReportLinks, UpdateWarnings } from "./azure-update-findings";
import { AzureInstallationPicker, installationKey, noFdaiInGroup } from "./azure-installation-picker";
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
  /**
   * Installations response already fetched by the host page. `undefined` makes the panel fetch
   * on its own; `null` means the host is still loading it.
   */
  sharedInstallations?: AzureDirectInstallationsResponse | null;
  /** The host could not load `sharedInstallations`, so the panel stops waiting for it. */
  sharedInstallationsFailed?: boolean;
  /** The host is still loading `bootstrapStatus`, which names the subscription to search. */
  bootstrapPending?: boolean;
  onUpdated?: () => void;
  /** Called with the complete list after a search, so that the host page shows the same one. */
  onFound?: (installations: readonly AzureDirectInstallation[]) => void;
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

/** The installation in a resource group. Two subscriptions may use the same resource group name. */
export function findInstallation(
  items: readonly AzureDirectInstallation[],
  resourceGroup: string,
  subscriptionId: string,
): AzureDirectInstallation | null {
  const rg = resourceGroup.trim().toLowerCase();
  const sub = subscriptionId.trim().toLowerCase();
  if (!rg) return null;
  const same = items.filter((item) => item.resource_group.toLowerCase() === rg);
  return same.find((item) => !sub || !item.subscription_id || item.subscription_id.toLowerCase() === sub) ?? null;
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

export const HUB_PUBLIC_KEY_PLACEHOLDER = "<RELEASE_HUB_PUBLIC_KEY_B64>";

/** The Release Hub whose signing key is built into fdai-hub, so nobody has to enter it. */
const OFFICIAL_RELEASE_HUB_URL = "https://hub.msfdai.com";

function hasBuiltInSigningKey(releaseHubUrl: string): boolean {
  return releaseHubUrl.trim().replace(/\/+$/, "").toLowerCase() === OFFICIAL_RELEASE_HUB_URL;
}

export function buildDirectUpdateCliFallback(params: {
  resourceGroup: string;
  subscriptionId?: string;
  runtime: string;
  releaseHubUrl: string;
  channel: string;
  targetVersion?: string;
  selectedComponents: readonly string[];
  skipMigrations?: boolean;
  allowRollback?: boolean;
  overrideAgent?: boolean;
  acceptNetworkChanges?: boolean;
  noInstallationReport?: boolean;
  dryRun?: boolean;
}): string {
  const cmdParts = [
    "fdai-hub update-console",
    `--resource-group ${params.resourceGroup}`,
    ...(params.subscriptionId?.trim() ? [`--subscription ${params.subscriptionId.trim()}`] : []),
    `--runtime ${params.runtime}`,
    `--hub-url ${params.releaseHubUrl}`,
    // update-console exits 2 when it has no signing key for another Release Hub.
    ...(hasBuiltInSigningKey(params.releaseHubUrl) ? [] : [`--hub-public-key ${HUB_PUBLIC_KEY_PLACEHOLDER}`]),
    `--channel ${params.channel}`,
    ...(params.targetVersion?.trim() ? [`--version ${params.targetVersion.trim()}`] : []),
    ...(params.selectedComponents.length < ALL_COMPONENTS.length
      ? [`--only ${params.selectedComponents.join(",")}`]
      : []),
    ...(params.skipMigrations ? ["--skip-migrations"] : []),
    ...(params.allowRollback ? ["--allow-rollback"] : []),
    ...(params.overrideAgent ? ["--override-lifecycle-agent"] : []),
    ...(params.acceptNetworkChanges ? ["--accept-network-changes"] : []),
    ...(params.noInstallationReport ? ["--installation-report off"] : []),
    ...(params.dryRun ? ["--dry-run"] : []),
  ];
  return cmdParts.join(" ");
}

export interface DirectUpdateForm {
  resourceGroup: string;
  subscriptionId: string;
  runtime: string;
  channel: string;
  targetVersion: string;
  components: readonly string[];
  skipMigrations: boolean;
  allowRollback: boolean;
  overrideAgent: boolean;
  acceptNetworkChanges?: boolean;
  noInstallationReport?: boolean;
}

function canonicalComponents(components: readonly string[]): string[] {
  const order = ALL_COMPONENTS.map((c) => c.id);
  return [...new Set(components)].sort((a, b) => order.indexOf(a) - order.indexOf(b));
}

/** The exact request body for the current form. */
export function buildDirectUpdateRequest(form: DirectUpdateForm, dryRun: boolean): AzureDirectUpdateRequest {
  const sub = form.subscriptionId.trim();
  const ver = form.targetVersion.trim().replace(/^v/i, "");
  return {
    resource_group: form.resourceGroup.trim(),
    ...(sub ? { subscription_id: sub } : {}),
    runtime: form.runtime,
    channel: form.channel,
    ...(ver ? { target_version: ver } : {}),
    components: canonicalComponents(form.components),
    dry_run: dryRun,
    skip_migrations: form.skipMigrations,
    allow_rollback: form.allowRollback,
    override_lifecycle_agent: form.overrideAgent,
    ...(form.acceptNetworkChanges ? { accept_network_changes: true } : {}),
    ...(form.noInstallationReport ? { installation_report: false } : {}),
  };
}

/** True when two requests describe the same update (the dry-run flag is ignored). */
export function sameUpdateRequest(a: AzureDirectUpdateRequest, b: AzureDirectUpdateRequest): boolean {
  const norm = (r: AzureDirectUpdateRequest) =>
    JSON.stringify([
      r.resource_group.trim().toLowerCase(),
      r.subscription_id?.trim() ?? "",
      r.runtime ?? "auto",
      r.channel ?? "",
      r.target_version ?? "",
      canonicalComponents(r.components ?? []),
      Boolean(r.skip_migrations),
      Boolean(r.allow_rollback),
      Boolean(r.override_lifecycle_agent),
      Boolean(r.accept_network_changes),
      r.installation_report ?? null,
    ]);
  return norm(a) === norm(b);
}

/** A dry-run is reviewable for a live run only when it finished successfully and is not a no-op. */
export function isReviewableDryRun(job: AzureDirectUpdateJob | null, reviewed: ReviewedDryRun | null): boolean {
  return Boolean(
    job && reviewed && job.job_id === reviewed.jobId && job.dry_run && job.phase === "ready" && !job.already_current,
  );
}

/**
 * Build the live request from the reviewed dry-run job's echoed parameters, so the live run
 * applies exactly what was previewed (including the resolved version). Returns null when the
 * job is not a successful dry-run of `reviewed`, or the echo diverges from what was sent.
 */
export function buildLiveRequestFromDryRun(
  job: AzureDirectUpdateJob | null,
  reviewed: ReviewedDryRun | null,
): AzureDirectUpdateRequest | null {
  if (!job || !reviewed || !isReviewableDryRun(job, reviewed)) return null;
  const sent = reviewed.request;
  if (job.resource_group.trim().toLowerCase() !== sent.resource_group.trim().toLowerCase()) return null;
  if (sent.channel && job.channel && job.channel !== sent.channel) return null;
  const pinnedVersion = (job.resolved_version || job.requested_version || sent.target_version || "")
    .trim()
    .replace(/^v/i, "");
  const sub = (job.subscription_id ?? sent.subscription_id ?? "").trim();
  const components = job.components.length > 0 ? job.components : sent.components ?? [];
  return {
    resource_group: job.resource_group,
    ...(sub ? { subscription_id: sub } : {}),
    runtime: job.runtime || sent.runtime || "auto",
    channel: job.channel || sent.channel || "RELEASE",
    ...(pinnedVersion ? { target_version: pinnedVersion } : {}),
    components: canonicalComponents(components),
    dry_run: false,
    skip_migrations: Boolean(sent.skip_migrations),
    allow_rollback: Boolean(sent.allow_rollback),
    override_lifecycle_agent: Boolean(sent.override_lifecycle_agent),
    ...(sent.accept_network_changes ? { accept_network_changes: true } : {}),
    ...(sent.installation_report === undefined ? {} : { installation_report: sent.installation_report }),
  };
}

/** Live runs require the operator to type the exact resource group name. */
export function liveConfirmationSatisfied(typed: string, resourceGroup: string): boolean {
  const rg = resourceGroup.trim();
  return rg.length > 0 && typed.trim() === rg;
}

export function riskyLiveOptions(req: AzureDirectUpdateRequest | null): string[] {
  if (!req) return [];
  return [
    ...(req.skip_migrations ? ["--skip-migrations"] : []),
    ...(req.allow_rollback ? ["--allow-rollback"] : []),
    ...(req.override_lifecycle_agent ? ["--override-lifecycle-agent"] : []),
    ...(req.accept_network_changes ? ["--accept-network-changes"] : []),
  ];
}

/** Stages where aborting would leave the schema ahead of the running images. */
const NON_ABORTABLE_STAGES = new Set(["migrate"]);

export function abortAvailability(job: AzureDirectUpdateJob | null): {
  allowed: boolean;
  stageId: string;
  stage: { en: string; ko: string };
} {
  const stageId = job?.stage ?? "";
  const known =
    UPDATE_STAGES.find((st) => st.id === stageId) ??
    UPDATE_STAGES[(job?.stage_index ?? 0) - 1] ?? { id: stageId, en: stageId || "unknown", ko: stageId || "알 수 없음" };
  return {
    allowed: job?.phase === "running" && !NON_ABORTABLE_STAGES.has(known.id),
    stageId: known.id,
    stage: { en: known.en, ko: known.ko },
  };
}

export type DirectUpdateErrorKind = "live-disabled" | "catalog-trust" | "approver-required" | "other";

export function classifyDirectUpdateError(err: unknown): DirectUpdateErrorKind {
  if (err instanceof HubApiError && err.reasonCode === "live_execute_not_enabled") return "live-disabled";
  if (err instanceof HubApiError && err.reasonCode === "catalog_trust_not_configured") return "catalog-trust";
  // Any other 403 (including on a dry-run preview) means the operator lacks the Approver role.
  if (isApproverRequired(err)) return "approver-required";
  return "other";
}

/** Status polling: 2s base, exponential backoff to 30s; show "unavailable" after 3 failures. */
export const DIRECT_POLL_BASE_MS = 2_000;
export const DIRECT_POLL_MAX_MS = 30_000;
export const DIRECT_POLL_UNAVAILABLE_AFTER = 3;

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
  sharedInstallations,
  sharedInstallationsFailed = false,
  bootstrapPending = false,
  onUpdated,
  onFound,
}: AzureDirectUpdatePanelProps) {
  const [loading, setLoading] = useState(true);
  // The recorded installations fill in the subscription and runtime of the target. A Dry-Run waits
  // for them, but a failed request never blocks it: the resource group can still be typed.
  const installationsPending = (loading && !sharedInstallationsFailed) || bootstrapPending;
  const [search, setSearch] = useState<AzureSearchState>({ phase: "idle" });
  const discovering = search.phase === "searching";
  const [chosenSubscription, setChosenSubscription] = useState("");
  const [typing, setTyping] = useState(false);
  const [starting, setStarting] = useState(false);
  const [aborting, setAborting] = useState(false);
  const [remoteMode, setRemoteMode] = useState(false);
  const [localExecuteEnabled, setLocalExecuteEnabled] = useState(false);
  const [releaseHubUrl, setReleaseHubUrl] = useState("https://hub.msfdai.com");
  const [recorded, setRecorded] = useState<readonly AzureDirectInstallation[]>([]);
  const [job, setJob] = useState<AzureDirectUpdateJob | null>(null);
  const [targetNotice, setTargetNotice] = useState("");
  const [errorMsg, setErrorMsg] = useState("");
  const [cliFallback, setCliFallback] = useState("");
  const [copiedCli, setCopiedCli] = useState(false);
  const [catalogTrustMissing, setCatalogTrustMissing] = useState(false);
  const [reviewed, setReviewed] = useState<ReviewedDryRun | null>(null);
  const [liveConfirmText, setLiveConfirmText] = useState("");
  const [abortConfirmOpen, setAbortConfirmOpen] = useState(false);
  const [pollFailingSince, setPollFailingSince] = useState<string | null>(null);
  const [pollFailureCount, setPollFailureCount] = useState(0);

  const [resourceGroup, setResourceGroup] = useState(initialResourceGroup);
  const resourceGroupRef = useRef(resourceGroup);
  resourceGroupRef.current = resourceGroup;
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
  const [acceptNetworkChanges, setAcceptNetworkChanges] = useState(false);
  const [noInstallationReport, setNoInstallationReport] = useState(false);
  const [lastRun, setLastRun] = useState<AzureUpdateLastRun | null>(null);

  // Merge live completed `/setup` session if it hasn't been persisted into azure_direct_installations yet.
  const combinedInstallations = useMemo<readonly AzureDirectInstallation[]>(
    () => mergeBootstrapDirectInstallations(recorded, bootstrapStatus),
    [recorded, bootstrapStatus],
  );

  const selectedRecord = useMemo(
    () => findInstallation(combinedInstallations, resourceGroup, subscriptionId),
    [combinedInstallations, resourceGroup, subscriptionId],
  );

  // One subscription is searched and listed at a time: the chosen one, or the one of this Hub.
  const known = bootstrapStatus?.subscriptions ?? [];
  const subscriptions =
    known.length === 0 || !chosenSubscription || known.some((sub) => sub.id === chosenSubscription)
      ? known
      : [...known, { id: chosenSubscription, name: chosenSubscription }];
  const activeSubscription = chosenSubscription || bootstrapStatus?.target_subscription_id || "";
  const listed = useMemo(
    () => installationsOf(combinedInstallations, subscriptions.length, activeSubscription),
    [combinedInstallations, subscriptions.length, activeSubscription],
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
  const subscriptionIdRef = useRef(subscriptionId);
  subscriptionIdRef.current = subscriptionId;
  // The target came from the list, not from the keyboard.
  const pickedRef = useRef(false);
  pickedRef.current = Boolean(selectedRecord) && !typing;
  const onUpdatedRef = useRef(onUpdated);
  onUpdatedRef.current = onUpdated;
  const onFoundRef = useRef(onFound);
  onFoundRef.current = onFound;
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

  function applyInstallationsResponse(res: AzureDirectInstallationsResponse) {
    setRemoteMode(res.remote_mode);
    setLocalExecuteEnabled(res.local_execute_enabled);
    setReleaseHubUrl(res.release_hub_url || "https://hub.msfdai.com");
    setRecorded(res.installations ?? []);
    if (res.active_job) setJob((prev) => prev ?? res.active_job ?? null);
    // The form may have been edited while the list was loading, so match what it holds now.
    const preselected = resourceGroupRef.current.trim().toLowerCase();
    const preselectedRecord = preselected
      ? findInstallation(res.installations ?? [], preselected, "")
      : null;
    if (preselectedRecord) {
      // A deep link (?rg=) or a typed name still targets the recorded subscription and runtime.
      setSubscriptionId((prev) => prev || preselectedRecord.subscription_id || "");
      setChosenSubscription((prev) => prev || preselectedRecord.subscription_id || "");
      if (preselectedRecord.runtime === "aca" || preselectedRecord.runtime === "aks") {
        setRuntime((prev) => (prev === "auto" ? (preselectedRecord.runtime as "aca" | "aks") : prev));
      }
    }
  }

  // The host page may share its installations response to avoid a duplicate fetch.
  useEffect(() => {
    if (sharedInstallations === undefined) return;
    if (sharedInstallations) {
      applyInstallationsResponse(sharedInstallations);
      setLoading(false);
    }
  }, [sharedInstallations]);

  useEffect(() => {
    if (sharedInstallations !== undefined) return;
    let active = true;
    void hubApi
      .listAzureInstallations()
      .then((res) => {
        if (active) applyInstallationsResponse(res);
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

  // Search Azure when the panel opens, so that the target is chosen instead of typed. A link that
  // already names a recorded installation, and a list from a moment ago, need no search.
  const autoSearchedRef = useRef(false);
  useEffect(() => {
    if (autoSearchedRef.current || installationsPending || remoteMode || sharedInstallationsFailed) return;
    autoSearchedRef.current = true;
    if (job?.phase === "running" || selectedRecord) return;
    if (searchedRecently(activeSubscription) && listed.length > 0) {
      setSearch({ phase: "done", found: listed.length, partial: false });
      return;
    }
    void searchAzure(activeSubscription);
  }, [installationsPending, remoteMode, sharedInstallationsFailed]);

  // One installation needs no choice. Several always do: an update must not start on a guess.
  useEffect(() => {
    if (autoSelectedRef.current || resourceGroup || installationsPending) return;
    if (search.phase !== "done" && search.phase !== "failed") return;
    if (listed.length === 1) selectInstallation(listed[0]!);
  }, [search, listed, resourceGroup, installationsPending]);

  // After the Hub started again there is no job, but the report of the last run is still stored.
  useEffect(() => {
    void hubApi
      .getAzureDirectUpdateStatus()
      .then((res) => {
        if (mountedRef.current) setLastRun(res.last_run ?? null);
      })
      .catch(() => {});
  }, []);

  // After a reload the Hub still holds the Dry-Run, so the reviewed plan and its form come back too.
  useEffect(() => {
    if (!job || reviewed) return;
    const saved = restoreReviewed(job.job_id);
    if (!saved) return;
    const { request } = saved;
    autoSelectedRef.current = true;
    setReviewed(saved);
    setResourceGroup(request.resource_group);
    setSubscriptionId(request.subscription_id ?? "");
    setRuntime(request.runtime === "aca" || request.runtime === "aks" ? request.runtime : "auto");
    if (request.channel) setChannel(request.channel);
    setTargetVersion(request.target_version ?? "");
    if (request.components?.length) setSelectedComponents([...request.components]);
    setSkipMigrations(Boolean(request.skip_migrations));
    setAllowRollback(Boolean(request.allow_rollback));
    setOverrideAgent(Boolean(request.override_lifecycle_agent));
    setAcceptNetworkChanges(Boolean(request.accept_network_changes));
    setNoInstallationReport(request.installation_report === false);
  }, [job?.job_id]);

  // Poll the running job sequentially: backoff after failures, pause while the tab is hidden,
  // and surface "status unavailable since ..." instead of a card that silently looks live.
  useEffect(() => {
    if (job?.phase !== "running") return;
    setPollFailureCount(0);
    setPollFailingSince(null);
    const poller = startSequentialPoller({
      baseMs: DIRECT_POLL_BASE_MS,
      maxMs: DIRECT_POLL_MAX_MS,
      run: async () => {
        const seq = ++pollSeqRef.current;
        const res = await hubApi.getAzureDirectUpdateStatus();
        if (!mountedRef.current || seq !== pollSeqRef.current) return false;
        setLocalExecuteEnabled(res.local_execute_enabled);
        if (res.job) {
          setJob(res.job);
          if (res.job.phase !== "running") return false;
        }
        return true;
      },
      onSuccess: () => {
        setPollFailureCount(0);
        setPollFailingSince(null);
      },
      onFailure: (count) => {
        setPollFailureCount(count);
        setPollFailingSince((since) => since ?? new Date().toISOString());
      },
    });
    return () => poller.stop();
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

  function selectInstallation(item: AzureDirectInstallation) {
    autoSelectedRef.current = true;
    setTyping(false);
    setTargetNotice("");
    setResourceGroup(item.resource_group);
    setSubscriptionId(item.subscription_id || "");
    setRuntime(item.runtime === "aks" ? "aks" : item.runtime === "aca" ? "aca" : "auto");
    if (item.channel && allowedChannels.includes(item.channel) && item.channel !== channel) {
      setChannel(item.channel);
      setTargetVersion("");
    }
    setErrorMsg("");
  }

  function clearTarget() {
    setResourceGroup("");
    setSubscriptionId("");
    setRuntime("auto");
  }

  function chooseSubscription(id: string) {
    setChosenSubscription(id);
    setTargetNotice("");
    if (!typing) clearTarget();
    void searchAzure(id);
  }

  function toggleComponent(compId: string) {
    setSelectedComponents((prev) => {
      if (prev.includes(compId)) {
        return prev.length > 1 ? prev.filter((c) => c !== compId) : prev;
      }
      return [...prev, compId];
    });
  }

  /** Searches one subscription, or only `rgOnly` in it, and refreshes the list. */
  async function searchAzure(subscription: string, rgOnly = "") {
    if (discovering) return;
    setSearch({ phase: "searching" });
    setErrorMsg("");
    setTargetNotice("");
    const rg = rgOnly.trim();
    const { state, installations: next } = await runAzureSearch(subscription, rg, locale);
    if (!mountedRef.current) return;
    setSearch(state);
    if (!next) return;
    setRecorded(next);
    onFoundRef.current?.(next);
    if (state.phase !== "done") return;
    const target = resourceGroupRef.current.trim();
    const record = target ? findInstallation(next, target, subscriptionIdRef.current) : null;
    if (record) {
      setSubscriptionId((prev) => prev || record.subscription_id);
    } else if (target && pickedRef.current && !rg) {
      clearTarget();
      setTargetNotice(
        tr(
          locale,
          `${target} is no longer in Azure. Choose another FDAI.`,
          `${target}은(는) 더 이상 Azure에 없습니다. 다른 FDAI를 고르세요.`,
        ),
      );
    } else if (rg) {
      setTargetNotice(noFdaiInGroup(rg, locale));
    }
  }

  const formRequest = buildDirectUpdateRequest(
    {
      resourceGroup,
      subscriptionId: subscriptionId || (selectedRecord ? "" : activeSubscription),
      runtime,
      channel,
      targetVersion: selectedTargetVersion,
      components: selectedComponents,
      skipMigrations,
      allowRollback,
      overrideAgent,
      acceptNetworkChanges,
      noInstallationReport,
    },
    true,
  );
  const liveRequest = buildLiveRequestFromDryRun(job, reviewed);
  const formDiverged = Boolean(reviewed && !sameUpdateRequest(formRequest, reviewed.request));
  const liveConfirmed = liveRequest
    ? liveConfirmationSatisfied(liveConfirmText, liveRequest.resource_group)
    : false;
  const canProceedLive = Boolean(liveRequest) && !formDiverged && liveConfirmed;

  function reportStartError(err: unknown, attempted: AzureDirectUpdateRequest) {
    const kind = classifyDirectUpdateError(err);
    const fallback = buildDirectUpdateCliFallback({
      resourceGroup: attempted.resource_group,
      ...(attempted.subscription_id ? { subscriptionId: attempted.subscription_id } : {}),
      runtime: attempted.runtime ?? "auto",
      releaseHubUrl,
      channel: attempted.channel ?? channel,
      ...(attempted.target_version ? { targetVersion: attempted.target_version } : {}),
      selectedComponents: attempted.components ?? selectedComponents,
      skipMigrations: Boolean(attempted.skip_migrations),
      allowRollback: Boolean(attempted.allow_rollback),
      overrideAgent: Boolean(attempted.override_lifecycle_agent),
      acceptNetworkChanges: Boolean(attempted.accept_network_changes),
      noInstallationReport: attempted.installation_report === false,
      dryRun: attempted.dry_run,
    });
    if (kind === "live-disabled") {
      setErrorMsg(
        tr(
          locale,
          "Live Azure updates from the browser require starting fdai-hub with FDAI_BOOTSTRAP_EXECUTE=1. You can run a Dry-Run preview here or copy the exact CLI command below.",
          "웹 UI에서 실제 Azure 업데이트를 실행하려면 FDAI_BOOTSTRAP_EXECUTE=1 환경 변수로 fdai-hub를 실행해야 합니다. 여기서 사전 점검(Dry-Run)을 먼저 확인하거나 아래 CLI 명령으로 바로 실행하세요.",
        ),
      );
      setCliFallback(fallback);
    } else if (kind === "catalog-trust") {
      setCatalogTrustMissing(true);
      setErrorMsg(
        tr(
          locale,
          `This Hub is connected to ${releaseHubUrl} and has no public key to check its signature. You don't create the key: that Release Hub shows it on its Trust page. Register it here once, then run the Dry-Run again.`,
          `이 Hub는 ${releaseHubUrl}에 연결되어 있는데 그 서명을 확인할 공개 키가 없습니다. 키를 새로 만들 필요는 없습니다. 해당 Release Hub의 신뢰 · 이력 화면에 표시된 키를 여기에 한 번만 등록한 뒤 사전 점검을 다시 실행하세요.`,
        ),
      );
      setCliFallback(fallback);
    } else if (kind === "approver-required") {
      setErrorMsg(
        tr(
          locale,
          `Azure direct updates, including Dry-Run previews, require the Approver role (${err instanceof HubApiError ? err.reasonCode : "forbidden"}). Ask an Approver to run it, or run the CLI below with your own Azure permissions.`,
          `Azure 직접 업데이트는 사전 점검(Dry-Run)을 포함해 Approver 역할이 필요합니다 (${err instanceof HubApiError ? err.reasonCode : "forbidden"}). Approver에게 실행을 요청하거나 본인 Azure 권한으로 아래 CLI를 실행하세요.`,
        ),
      );
      setCliFallback(fallback);
    } else {
      setErrorMsg(
        tr(
          locale,
          `Could not start Azure update: ${describeHubError(err, locale)}`,
          `Azure 업데이트를 시작하지 못했습니다: ${describeHubError(err, locale)}`,
        ),
      );
    }
  }

  async function startUpdate(body: AzureDirectUpdateRequest) {
    setStarting(true);
    setErrorMsg("");
    setCliFallback("");
    setCatalogTrustMissing(false);
    try {
      const started = await hubApi.startAzureDirectUpdate(body);
      setJob(started);
      if (body.dry_run) {
        const next = { jobId: started.job_id, request: body };
        setReviewed(next);
        storeReviewed(next);
      } else {
        setReviewed(null);
        storeReviewed(null);
      }
      setLiveConfirmText("");
      setAbortConfirmOpen(false);
    } catch (err) {
      reportStartError(err, body);
    } finally {
      setStarting(false);
    }
  }

  async function handleDryRun() {
    if (!formRequest.resource_group) {
      setErrorMsg(
        tr(
          locale,
          "Enter or select an existing Azure Resource Group first.",
          "업데이트할 Azure 리소스 그룹을 먼저 선택하거나 입력하세요.",
        ),
      );
      return;
    }
    await startUpdate(formRequest);
  }

  /** Live runs only ever replay the reviewed dry-run's parameters, after typed confirmation. */
  async function handleProceedLive() {
    if (!liveRequest || formDiverged || !liveConfirmed || starting) return;
    await startUpdate(liveRequest);
  }

  async function handleAbort() {
    if (aborting || !abortAvailability(job).allowed) return;
    setAborting(true);
    setErrorMsg("");
    try {
      await hubApi.abortAzureDirectUpdate();
      setAbortConfirmOpen(false);
    } catch (err) {
      setErrorMsg(
        tr(
          locale,
          `Could not abort Azure update: ${describeHubError(err, locale)}`,
          `Azure 업데이트를 중단하지 못했습니다: ${describeHubError(err, locale)}`,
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
  const nothingToChoose = listed.length === 0 && (search.phase === "done" || search.phase === "failed" || sharedInstallationsFailed);
  const typingShown = typing || nothingToChoose || (resourceGroup.trim() !== "" && !selectedRecord);
  const abortInfo = abortAvailability(job);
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
      <AzureInstallationPicker
        locale={locale}
        installations={listed}
        selectedKey={selectedRecord ? installationKey(selectedRecord) : ""}
        latest={latestInChannel}
        runtimeLabel={runtimeLabel}
        search={search}
        loading={installationsPending}
        disabled={isRunning}
        subscriptions={subscriptions}
        subscriptionId={activeSubscription}
        onSubscription={chooseSubscription}
        onSearch={() => void searchAzure(activeSubscription)}
        onSelect={selectInstallation}
      />

      {targetNotice && (
        <p class="banner warn" role="status">
          {targetNotice}
        </p>
      )}

      {typingShown ? (
        <div class="lc-pick-manual">
          <label class="lc-field">
            <span>{tr(locale, "Target Resource Group", "대상 Azure 리소스 그룹")}</span>
            <input
              class="input mono"
              value={resourceGroup}
              disabled={isRunning}
              placeholder={tr(locale, "Resource group that holds FDAI", "FDAI가 설치된 리소스 그룹")}
              onInput={(e) => {
                const nextRg = e.currentTarget.value;
                autoSelectedRef.current = true;
                setTyping(true);
                setTargetNotice("");
                setResourceGroup(nextRg);
                const matched = findInstallation(listed, nextRg, "");
                setSubscriptionId(matched?.subscription_id ?? "");
                if (matched?.runtime === "aca" || matched?.runtime === "aks") setRuntime(matched.runtime);
              }}
            />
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
          <button
            type="button"
            class="btn"
            disabled={discovering || isRunning || installationsPending || !resourceGroup.trim()}
            onClick={() => void searchAzure(activeSubscription, resourceGroup)}
          >
            {tr(locale, "Check its version", "현재 버전 조회")}
          </button>
        </div>
      ) : (
        !isRunning && !installationsPending && (
          <p class="lc-pick-other">
            <button type="button" class="lc-text-btn" onClick={() => {
              autoSelectedRef.current = true;
              setTyping(true);
              clearTarget();
            }}>
              {tr(locale, "Not in the list? Type the resource group", "목록에 없나요? 리소스 그룹 직접 입력")}
            </button>
          </p>
        )
      )}

      <div class="lc-form-grid lc-form-grid--2">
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
      </div>

      <div class="lc-preflight-card">
        <div class="lc-preflight-row">
          <span>{tr(locale, "Version transition", "버전 변경")}</span>
          <strong class="mono">
            {currentVer
              ? `v${currentVer}`
              : resourceGroup.trim()
                ? tr(locale, "Detect on Dry-Run", "사전 점검 시 확인")
                : tr(locale, "Choose an FDAI", "FDAI를 고르세요")}
          </strong>
          <span class="soft" aria-hidden="true">→</span>
          <strong class="mono">{effectiveTargetVer ? `v${effectiveTargetVer}` : tr(locale, "Latest", "최신")}</strong>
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
            <label class="lc-check-inline">
              <input
                type="checkbox"
                checked={acceptNetworkChanges}
                disabled={isRunning}
                onChange={(e) => setAcceptNetworkChanges(e.currentTarget.checked)}
              />
              <span>
                {tr(
                  locale,
                  "Continue although the network was changed (--accept-network-changes)",
                  "네트워크가 바뀌었어도 계속 (--accept-network-changes)",
                )}
              </span>
            </label>
            <label class="lc-check-inline">
              <input
                type="checkbox"
                checked={noInstallationReport}
                disabled={isRunning}
                aria-describedby="lc-installation-report-note"
                onChange={(e) => setNoInstallationReport(e.currentTarget.checked)}
              />
              <span>
                {tr(
                  locale,
                  "Send no installation report and no status code (--installation-report off)",
                  "설치 보고와 상태 코드를 보내지 않기 (--installation-report off)",
                )}
              </span>
            </label>
            <p id="lc-installation-report-note" class="note">
              {tr(
                locale,
                `The request for the release list tells ${releaseHubUrl} the short status code of this installation, such as H1-0.7.5-0-OK-7K, and a hash that tells installations apart. After the update, the subscription ID, version and region follow. The preview log shows the exact code. The choice is remembered; --installation-report on turns it on again.`,
                `릴리스 목록을 요청할 때 이 설치의 짧은 상태 코드(예: H1-0.7.5-0-OK-7K)와 설치를 구분하는 해시를 ${releaseHubUrl}에 알립니다. 업데이트가 끝나면 구독 ID, 버전, 리전도 알립니다. 실제로 보낸 코드는 미리보기 로그에 나옵니다. 끄면 다음 업데이트에도 꺼진 채로 기억하며, --installation-report on으로 다시 켭니다.`,
              )}
            </p>
          </div>
        </details>
      </div>

      <div class="acts lc-direct-actions">
        <button
          type="button"
          class={`btn ${liveRequest ? "" : "primary"}`}
          disabled={starting || isRunning || installationsPending || !resourceGroup.trim()}
          onClick={() => void handleDryRun()}
        >
          {starting
            ? tr(locale, "Starting...", "시작 중...")
            : tr(locale, "Preview Plan (Dry-Run)", "사전 점검 (Dry-Run)")}
        </button>
        <button
          type="button"
          class={`btn ${liveRequest ? "primary" : ""}`}
          disabled={starting || isRunning || !canProceedLive}
          title={
            liveRequest
              ? undefined
              : tr(locale, "Run a successful Dry-Run preview first.", "먼저 사전 점검(Dry-Run)을 성공적으로 완료하세요.")
          }
          onClick={() => void handleProceedLive()}
        >
          {isRunning
            ? tr(locale, "Updating...", "업데이트 진행 중...")
            : tr(locale, "Apply Update Now", "업데이트 실행")}
        </button>
        {isRunning && !abortConfirmOpen && (
          <button
            type="button"
            class="btn"
            disabled={aborting || !abortInfo.allowed}
            title={
              abortInfo.allowed
                ? undefined
                : tr(
                    locale,
                    "Cancelling is unavailable during the DB migration stage.",
                    "DB 마이그레이션 단계에서는 취소할 수 없습니다.",
                  )
            }
            onClick={() => setAbortConfirmOpen(true)}
          >
            {tr(locale, "Cancel", "취소")}
          </button>
        )}
      </div>

      {!liveRequest && !isRunning && (
        <p class="note stack-xs">
          {!resourceGroup.trim() && `${tr(locale, "Choose the FDAI to update first.", "먼저 업데이트할 FDAI를 고르세요.")} `}
          {tr(
            locale,
            "Live updates are enabled only after a successful Dry-Run preview; the live run applies exactly the reviewed plan.",
            "실제 업데이트는 사전 점검(Dry-Run)이 성공한 뒤에만 가능하며, 검토한 계획 그대로 적용됩니다.",
          )}
        </p>
      )}

      {isRunning && !abortInfo.allowed && (
        <p class="note stack-xs" role="status">
          {tr(
            locale,
            "Cancel is disabled while DB migrations run: interrupting now could leave the schema ahead of the running images.",
            "DB 마이그레이션 중에는 취소할 수 없습니다. 지금 중단하면 스키마가 실행 중인 이미지보다 앞서게 될 수 있습니다.",
          )}
        </p>
      )}

      {isRunning && abortConfirmOpen && (
        <div class="banner warn stack-xs" role="alertdialog" aria-labelledby="lc-abort-confirm-title">
          <strong id="lc-abort-confirm-title">
            {tr(
              locale,
              `Abort the update during the "${abortInfo.stage.en}" stage?`,
              `"${abortInfo.stage.ko}" 단계에서 업데이트를 중단할까요?`,
            )}
          </strong>
          <span>
            {tr(
              locale,
              "Components that were already rolled out stay on the new version; review the execution log and run a Dry-Run again before retrying.",
              "이미 배포된 컴포넌트는 새 버전으로 유지됩니다. 재시도 전에 실행 로그를 확인하고 사전 점검을 다시 실행하세요.",
            )}
          </span>
          <div class="acts acts-gap-sm">
            <button
              type="button"
              class="btn danger"
              disabled={aborting || !abortInfo.allowed}
              onClick={() => void handleAbort()}
            >
              {aborting
                ? tr(locale, "Cancelling...", "취소 중...")
                : tr(locale, `Abort during ${abortInfo.stage.en}`, `${abortInfo.stage.ko} 단계에서 중단`)}
            </button>
            <button type="button" class="btn" onClick={() => setAbortConfirmOpen(false)}>
              {tr(locale, "Keep running", "계속 진행")}
            </button>
          </div>
        </div>
      )}

      {isRunning && pollFailingSince && pollFailureCount >= DIRECT_POLL_UNAVAILABLE_AFTER && (
        <p class="banner warn stack-xs" role="status">
          {tr(
            locale,
            `Status unavailable since ${formatTimestamp(pollFailingSince, undefined, locale)}; retrying with backoff. The update may still be running.`,
            `${formatTimestamp(pollFailingSince, undefined, locale)}부터 상태를 확인할 수 없습니다. 간격을 늘려 재시도 중이며, 업데이트는 계속 진행 중일 수 있습니다.`,
          )}
        </p>
      )}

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
          {catalogTrustMissing && (
            <>
              {" "}
              <Link href={catalogPath()}>
                {tr(locale, "Register the public key", "공개 키 등록하기")}
              </Link>
              {" · "}
              <a href={`${releaseHubUrl.replace(/\/+$/, "")}/#/trust`} target="_blank" rel="noreferrer">
                {tr(locale, "See the key in Release Hub", "Release Hub에서 키 보기")}
              </a>
            </>
          )}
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

      {!job && lastRun && (
        <div class="lc-last-run stack-xs">
          <p class="note">
            {tr(locale, "Last run", "마지막 실행")}: <span class="mono">{lastRun.resource_group}</span> ·{" "}
            {lastRun.dry_run ? tr(locale, "Dry-Run", "사전 점검") : tr(locale, "Update", "업데이트")} ·{" "}
            {formatTimestamp(lastRun.started_at, undefined, locale)}
          </p>
          <div class="acts acts-gap-sm">
            <UpdateReportLinks jobId={lastRun.job_id} locale={locale} />
          </div>
        </div>
      )}

      {job && (
        <section class="lc-update-job-card" aria-live="off">
          <p class="sr-only" role="status">
            {job.phase === "running"
              ? tr(
                  locale,
                  `Update running: stage ${job.stage_index} of ${job.stage_total}, ${abortInfo.stage.en}`,
                  `업데이트 진행 중: ${job.stage_total}단계 중 ${job.stage_index}단계, ${abortInfo.stage.ko}`,
                )
              : job.phase === "ready"
                ? tr(locale, "Update job finished", "업데이트 작업 완료")
                : job.phase === "failed"
                  ? tr(locale, "Update job failed", "업데이트 작업 실패")
                  : job.phase === "aborted"
                    ? tr(locale, "Update job cancelled", "업데이트 작업 취소됨")
                    : ""}
          </p>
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
                      : job.error_code === "update_guard_blocked"
                        ? tr(locale, "Stopped", "멈춤")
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
            {jobMessage(job, abortInfo.stage.ko, locale)}
          </p>

          <UpdateManualChanges job={job} locale={locale} />
          <UpdateWarnings job={job} locale={locale} />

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
            {liveRequest && (
              <div class="lc-live-confirm stack-xs">
                {formDiverged && (
                  <p class="banner warn" role="status">
                    {tr(
                      locale,
                      "The form no longer matches the reviewed Dry-Run. Run a new Dry-Run, or restore the reviewed values, before proceeding.",
                      "입력값이 검토한 사전 점검과 달라졌습니다. 진행하려면 사전 점검을 다시 실행하거나 검토한 값으로 되돌리세요.",
                    )}
                  </p>
                )}
                {riskyLiveOptions(liveRequest).length > 0 && (
                  <p class="banner warn">
                    {tr(locale, "High-risk options enabled: ", "고위험 옵션 사용: ")}
                    <code class="mono">{riskyLiveOptions(liveRequest).join(" ")}</code>
                  </p>
                )}
                <label class="lc-field">
                  <span>
                    {tr(
                      locale,
                      `Type the resource group name (${liveRequest.resource_group}) to confirm the live update to v${liveRequest.target_version ?? "?"}`,
                      `실제 업데이트(v${liveRequest.target_version ?? "?"})를 확인하려면 리소스 그룹 이름(${liveRequest.resource_group})을 입력하세요`,
                    )}
                  </span>
                  <input
                    class="input mono"
                    autoComplete="off"
                    spellcheck={false}
                    value={liveConfirmText}
                    placeholder={liveRequest.resource_group}
                    onInput={(e) => setLiveConfirmText(e.currentTarget.value)}
                  />
                </label>
                <button
                  type="button"
                  class="btn primary"
                  disabled={starting || !canProceedLive}
                  onClick={() => void handleProceedLive()}
                >
                  {tr(locale, "Proceed with Live Update", "이 계획대로 업데이트 실행")}
                </button>
              </div>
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
            {job.log_file && !isRunning && <UpdateReportLinks jobId={job.job_id} locale={locale} />}
          </div>

          {job.logs.length > 0 && (
            <details class="lc-disclosure lc-disclosure--inline" open={isRunning || job.phase === "failed"}>
              <summary>
                {tr(locale, `Execution log (${job.logs.length} lines)`, `실행 로그 보기 (${job.logs.length}줄)`)}
              </summary>
              <pre class="lc-code-block lc-update-log">
                {job.logs.map((l) => l.message).join("\n") || tr(locale, "(no diagnostic logs yet)", "(아직 진단 로그가 없습니다)")}
              </pre>
            </details>
          )}
        </section>
      )}
    </div>
  );
}
