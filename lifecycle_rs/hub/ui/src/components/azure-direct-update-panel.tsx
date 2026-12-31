// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import type { AzureRestoreDrillLeftover, AzureRestoreDrillMode, AzureReturnPoint, AzureUpdateGoBack } from "../api";
import { diagramModel, networkText, updatePicture } from "../azure-resources";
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
import { CHECK_STAGES, LIVE_STAGES, NETWORK_CHECK_STAGES, showsJob, usualMinutes, versionKo } from "../update-progress";
import { restoreReviewed, storeReviewed, type ReviewedDryRun } from "./azure-update-reviewed";
import { formatTimestamp } from "../format";
import { returnPointFor } from "../update-return";
import { ReturnRun, UpdateReturn } from "./azure-update-return";
import { drillLeftoversElsewhere, drillLeftoversOf } from "../restore-drill";
import { DrillRun, LeftoversElsewhere, RestoreDrillOffer } from "./azure-restore-drill";
import { Link } from "./link";
import { failureCause, UpdateManualChanges, UpdateReportLinks, updateWarnings, UpdateWarnings } from "./azure-update-findings";
import { AzureInstallationPicker, installationKey, noFdaiInGroup } from "./azure-installation-picker";
import { AzureVulnerabilityData } from "./azure-vulnerability-data";
import { EditionChoice } from "./azure-update-edition";
import { UpdateDatabase } from "./azure-update-database";
import { UpdateNetwork } from "./azure-update-network";
import { editionChange, editionFact } from "../update-edition";
import { databaseDecision } from "../update-database";
import { AzureUpdateDiagram, type ResourcesState } from "./azure-update-diagram";
import { CopyButton } from "./azure-update-command";
import { LiveLog, StageList, UpdateDone, UpdateFacts, UpdateFailure, UpdateProgress, UpdateSteps, type UpdateStep } from "./azure-update-run";
import { Badge } from "./badge";
import { ChannelBadges } from "./channel-badges";
import { safeConsoleUrl } from "./installation-summary";
import "../azure-update.css";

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
  acceptDatabaseChanges?: boolean;
  withoutDatabaseBackup?: boolean;
  growDatabaseDisk?: number;
  edition?: string;
  noInstallationReport?: boolean;
  dryRun?: boolean;
  checkDatabase?: boolean;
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
    ...(params.acceptDatabaseChanges ? ["--accept-database-changes"] : []),
    ...(params.withoutDatabaseBackup ? ["--without-database-backup"] : []),
    ...(params.growDatabaseDisk ? [`--grow-database-disk ${params.growDatabaseDisk}`] : []),
    ...(params.edition ? [`--edition ${params.edition}`] : []),
    ...(params.noInstallationReport ? ["--installation-report off"] : []),
    ...(params.dryRun ? ["--dry-run"] : []),
    ...(params.dryRun && params.checkDatabase ? ["--check-database"] : []),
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
  /** Empty keeps the installed edition. */
  edition?: string;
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
    ...(form.edition ? { edition: form.edition } : {}),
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
      Boolean(r.accept_database_changes),
      Boolean(r.without_database_backup),
      r.grow_database_disk ?? null,
      r.installation_report ?? null,
      r.edition ?? "",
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
    ...(sent.accept_database_changes ? { accept_database_changes: true } : {}),
    ...(sent.without_database_backup ? { without_database_backup: true } : {}),
    ...(sent.grow_database_disk ? { grow_database_disk: sent.grow_database_disk } : {}),
    ...(sent.edition ? { edition: sent.edition } : {}),
    ...(sent.installation_report === undefined ? {} : { installation_report: sent.installation_report }),
  };
}

/** The check that repeats a run, for a page that no longer knows what was sent. */
export function buildCheckFromJob(job: AzureDirectUpdateJob): AzureDirectUpdateRequest {
  return {
    resource_group: job.resource_group,
    ...(job.subscription_id ? { subscription_id: job.subscription_id } : {}),
    runtime: job.runtime || "auto",
    channel: job.channel || "RELEASE",
    ...(job.requested_version ? { target_version: job.requested_version } : {}),
    components: canonicalComponents(job.components),
    dry_run: true,
    skip_migrations: false,
    allow_rollback: false,
    override_lifecycle_agent: false,
    ...(job.edition && job.edition.target !== job.edition.current ? { edition: job.edition.target } : {}),
  };
}

/** Live runs with a risky option require the operator to type the exact resource group name. */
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
    ...(req.accept_database_changes ? ["--accept-database-changes"] : []),
    ...(req.without_database_backup ? ["--without-database-backup"] : []),
    ...(req.grow_database_disk ? [`--grow-database-disk ${req.grow_database_disk}`] : []),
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
    // A check undoes everything it tries, so it can be stopped at any time.
    allowed: job?.phase === "running" && (job.dry_run || !NON_ABORTABLE_STAGES.has(known.id)),
    stageId: known.id,
    stage: { en: known.en, ko: known.ko },
  };
}

export type DirectUpdateErrorKind = "live-disabled" | "catalog-trust" | "approver-required" | "other";

export function classifyDirectUpdateError(err: unknown): DirectUpdateErrorKind {
  if (err instanceof HubApiError && err.reasonCode === "live_execute_not_enabled") return "live-disabled";
  if (err instanceof HubApiError && err.reasonCode === "catalog_trust_not_configured") return "catalog-trust";
  // Any other 403 (including on a dry run) means the operator lacks the Approver role.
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
  // The recorded installations fill in the subscription and runtime of the target. A check waits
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
  const [catalogTrustMissing, setCatalogTrustMissing] = useState(false);
  const [reviewed, setReviewed] = useState<ReviewedDryRun | null>(null);
  const [liveConfirmText, setLiveConfirmText] = useState("");
  const [abortConfirmOpen, setAbortConfirmOpen] = useState(false);
  /** The finished run that the operator closed to choose again. */
  const [leftJobId, setLeftJobId] = useState("");
  const [lastRequest, setLastRequest] = useState<AzureDirectUpdateRequest | null>(null);
  const [resources, setResources] = useState<ResourcesState & { key?: string }>({ phase: "idle" });
  const [resourcesEpoch, setResourcesEpoch] = useState(0);
  /** Clock of the Hub minus the clock of this browser, in milliseconds. */
  const [clockOffset, setClockOffset] = useState(0);
  const [clock, setClock] = useState(() => Date.now());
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
  /** The chosen edition belongs to one resource group, so another target starts again with its own edition. */
  const [editionChoice, setEditionChoice] = useState({ group: "", edition: "" });
  const editionGroup = resourceGroup.trim().toLowerCase();
  const chosenEdition = editionChoice.group === editionGroup ? editionChoice.edition : "";
  const [lastRun, setLastRun] = useState<AzureUpdateLastRun | null>(null);
  const [returnPoints, setReturnPoints] = useState<readonly AzureReturnPoint[]>([]);
  const [drillLeftovers, setDrillLeftovers] = useState<readonly AzureRestoreDrillLeftover[]>([]);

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

  // After the Hub started again there is no job, but the report of the last run and the way back are still stored.
  // A finished run changes both.
  useEffect(() => {
    if (job?.phase === "running") return;
    void hubApi
      .getAzureDirectUpdateStatus()
      .then((res) => {
        if (!mountedRef.current) return;
        setLastRun(res.last_run ?? null);
        setReturnPoints(res.return_points ?? []);
        setDrillLeftovers(res.drill_leftovers ?? []);
      })
      .catch(() => {});
  }, [job?.phase, job?.job_id]);

  // After a reload the Hub still holds the check, so the reviewed plan and its form come back too.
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
    setEditionChoice({ group: request.resource_group.trim().toLowerCase(), edition: request.edition ?? "" });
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
        const hubTime = Date.parse(res.server_time ?? "");
        if (!Number.isNaN(hubTime)) setClockOffset(hubTime - Date.now());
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

  // The times on the page count on between two answers of the Hub.
  useEffect(() => {
    setClock(Date.now());
    if (job?.phase !== "running") return;
    const timer = window.setInterval(() => setClock(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [job?.phase, job?.job_id]);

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
      if (job && !job.dry_run) setResourcesEpoch((epoch) => epoch + 1);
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
      edition: chosenEdition,
    },
    true,
  );
  const liveRequest = buildLiveRequestFromDryRun(job, reviewed);
  const riskyOptions = riskyLiveOptions(liveRequest);
  // What was checked is shown beside the button. Only an option that can break FDAI needs a typed name.
  const canStartLive = Boolean(liveRequest) &&
    (riskyOptions.length === 0 || liveConfirmationSatisfied(liveConfirmText, liveRequest!.resource_group));

  function cliFor(body: AzureDirectUpdateRequest): string {
    if (body.restore_drill) {
      const target = `--resource-group ${body.resource_group}${body.subscription_id ? ` --subscription ${body.subscription_id}` : ""}`;
      return `fdai-hub update-console ${target} --restore-drill ${body.restore_drill}`;
    }
    return buildDirectUpdateCliFallback({
      resourceGroup: body.resource_group,
      ...(body.subscription_id ? { subscriptionId: body.subscription_id } : {}),
      runtime: body.runtime ?? "auto",
      releaseHubUrl,
      channel: body.channel ?? channel,
      ...(body.target_version ? { targetVersion: body.target_version } : {}),
      selectedComponents: body.components ?? selectedComponents,
      skipMigrations: Boolean(body.skip_migrations),
      allowRollback: Boolean(body.allow_rollback),
      overrideAgent: Boolean(body.override_lifecycle_agent),
      acceptNetworkChanges: Boolean(body.accept_network_changes),
      acceptDatabaseChanges: Boolean(body.accept_database_changes),
      withoutDatabaseBackup: Boolean(body.without_database_backup),
      ...(body.grow_database_disk ? { growDatabaseDisk: body.grow_database_disk } : {}),
      checkDatabase: Boolean(body.check_database),
      noInstallationReport: body.installation_report === false,
      ...(body.edition ? { edition: body.edition } : {}),
      dryRun: body.dry_run,
    });
  }

  function reportStartError(err: unknown, attempted: AzureDirectUpdateRequest) {
    const kind = classifyDirectUpdateError(err);
    const fallback = cliFor(attempted);
    if (kind === "live-disabled") {
      setErrorMsg(
        tr(
          locale,
          "This Hub was started without permission to update from the browser. Start fdai-hub with FDAI_BOOTSTRAP_EXECUTE=1, or run the command below in a terminal.",
          "이 Hub는 화면에서 업데이트를 실행하지 않도록 시작되었습니다. FDAI_BOOTSTRAP_EXECUTE=1로 fdai-hub를 다시 시작하거나 아래 명령을 터미널에서 실행하세요.",
        ),
      );
      setCliFallback(fallback);
    } else if (kind === "catalog-trust") {
      setCatalogTrustMissing(true);
      setErrorMsg(
        tr(
          locale,
          `This Hub is connected to ${releaseHubUrl} and has no public key to check its signature. You don't create the key: that Release Hub shows it on its Trust page. Register it here once, then run the dry run again.`,
          `이 Hub는 ${releaseHubUrl}에 연결되어 있는데 그 서명을 확인할 공개 키가 없습니다. 키를 새로 만들 필요는 없습니다. 해당 Release Hub의 신뢰 · 이력 화면에 표시된 키를 여기에 한 번만 등록한 뒤 드라이런을 다시 실행하세요.`,
        ),
      );
      setCliFallback(fallback);
    } else if (kind === "approver-required") {
      setErrorMsg(
        tr(
          locale,
          `Azure updates, including the dry run, require the Approver role (${err instanceof HubApiError ? err.reasonCode : "forbidden"}). Ask an Approver to run it, or run the CLI below with your own Azure permissions.`,
          `Azure 업데이트는 드라이런을 포함해 Approver 역할이 필요합니다 (${err instanceof HubApiError ? err.reasonCode : "forbidden"}). Approver에게 실행을 요청하거나 본인 Azure 권한으로 아래 CLI를 실행하세요.`,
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
    // Neither of these prepares an update.
    const own = body.go_back !== undefined || body.restore_drill !== undefined;
    try {
      // Without `check_pull` the dry run would only read, and a closed firewall would first show in the update.
      const started = body.dry_run && !own && localExecuteEnabled
        ? await hubApi.startAzureDirectUpdate({ ...body, check_pull: true }).catch((err: unknown) => {
          // A person who may not change Azure still gets the dry run that only reads.
          if (err instanceof HubApiError && err.status === 403) return hubApi.startAzureDirectUpdate(body);
          throw err;
        })
        : await hubApi.startAzureDirectUpdate(body);
      setJob(started);
      setLeftJobId("");
      setLastRequest(body);
      if (body.dry_run && !own) {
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

  async function handleCheck() {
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

  /** Live runs only ever replay the parameters of the reviewed check. */
  async function handleStartLive() {
    if (!liveRequest || !canStartLive || starting) return;
    await startUpdate(liveRequest);
  }

  /** Checks again exactly what the shown run was about. */
  async function handleCheckAgain(change: Partial<AzureDirectUpdateRequest> = {}) {
    if (!job || starting) return;
    const known = reviewed?.jobId === job.job_id ? reviewed.request : lastRequest;
    const same = known && known.resource_group.toLowerCase() === job.resource_group.toLowerCase();
    // A database that stopped the last run is tried again in the same check.
    const tried = job.check_database || job.database?.result === "blocked" || job.database?.result === "failed";
    const next = { ...(same ? known : buildCheckFromJob(job)), ...change, dry_run: true };
    await startUpdate(tried && localExecuteEnabled && !next.skip_migrations ? { ...next, check_database: true } : next);
  }

  /** Goes back from the last update of the shown installation, or counts what would be missing. */
  function handleGoBack(goBack: AzureUpdateGoBack, dryRun: boolean) {
    const point = returnPoints.find((row) => row.snapshot === goBack.snapshot);
    const group = point?.resource_group ?? job?.resource_group;
    const subscription = point?.subscription_id || job?.subscription_id;
    if (!group || starting) return;
    void startUpdate({ resource_group: group, ...(subscription ? { subscription_id: subscription } : {}), dry_run: dryRun, go_back: goBack });
  }

  /** Checks, runs or cleans up a restore drill of the shown installation. */
  function handleDrill(mode: AzureRestoreDrillMode) {
    if (!targetGroup || starting) return;
    void startUpdate({
      resource_group: targetGroup,
      ...(targetSubscription ? { subscription_id: targetSubscription } : {}),
      channel: record?.channel || channel,
      dry_run: true,
      restore_drill: mode,
    });
  }

  async function handleAbort(): Promise<boolean> {
    if (aborting || !abortAvailability(job).allowed) return false;
    setAborting(true);
    setErrorMsg("");
    try {
      await hubApi.abortAzureDirectUpdate();
      setAbortConfirmOpen(false);
      return true;
    } catch (err) {
      setErrorMsg(
        tr(
          locale,
          `Could not abort Azure update: ${describeHubError(err, locale)}`,
          `Azure 업데이트를 중단하지 못했습니다: ${describeHubError(err, locale)}`,
        ),
      );
      return false;
    } finally {
      setAborting(false);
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
  const now = clock + clockOffset;
  const shown = job && job.job_id !== leftJobId &&
    showsJob(job, initialResourceGroup, { startedHere: lastRequest !== null, reviewed: reviewed?.jobId === job.job_id }, now) ? job : null;
  const jobRecord = shown ? findInstallation(combinedInstallations, shown.resource_group, shown.subscription_id ?? "") : null;
  const record = shown ? jobRecord : selectedRecord;
  const jobConsoleUrl = safeConsoleUrl(shown?.console_url ?? record?.console_url);
  const targetGroup = shown?.resource_group ?? (typing ? "" : selectedRecord?.resource_group ?? "");
  const targetSubscription = shown ? shown.subscription_id ?? jobRecord?.subscription_id ?? "" : selectedRecord?.subscription_id ?? "";
  const resourcesKey = targetGroup && targetSubscription ? `${targetSubscription}/${targetGroup}`.toLowerCase() : "";
  const subscriptionName = known.find((sub) => sub.id.toLowerCase() === targetSubscription.toLowerCase())?.name
    || (resources.phase === "ready" ? resources.data.subscription_name : "")
    || (resources.phase === "loading" ? tr(locale, "Reading from Azure...", "Azure에서 읽는 중...") : targetSubscription);

  // The diagram follows the chosen installation. An answer for an earlier choice is dropped.
  useEffect(() => {
    if (!resourcesKey || remoteMode) {
      setResources({ phase: "idle" });
      return;
    }
    let active = true;
    // The picture stays while it is read again after an update.
    setResources((prev) => prev.key === resourcesKey && prev.phase === "ready" ? prev : { phase: "loading", key: resourcesKey });
    hubApi
      .getAzureInstallationResources(targetSubscription, targetGroup)
      .then((data) => { if (active) setResources({ phase: "ready", data, key: resourcesKey }); })
      .catch((err) => { if (active) setResources({ phase: "failed", detail: describeHubError(err, locale), key: resourcesKey }); });
    return () => { active = false; };
  }, [resourcesKey, resourcesEpoch, remoteMode]);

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

  const step: UpdateStep = !shown
    ? "choose"
    : shown.dry_run ? "check" : shown.phase === "ready" ? "done" : "update";
  const failed = shown?.phase === "failed" || shown?.phase === "aborted";
  const resourceData = resources.phase === "ready" ? resources.data : null;
  const planned = shown?.plan_items.find((item) => item.current_version)?.current_version;
  const fromVersion = (shown ? planned ?? (shown.phase === "ready" && !shown.dry_run ? "" : record?.current_release) : currentVer) ?? "";
  const toVersion = (shown ? shown.resolved_version ?? shown.requested_version : effectiveTargetVer) ?? "";
  const nothingNew = shown?.already_current === true;
  // The version can be current while the edition still changes.
  const onlyEdition = shown && fromVersion && fromVersion === toVersion ? editionChange(shown.edition, locale) : "";
  const facts: readonly (readonly [string, ComponentChildren])[] = targetGroup || shown ? [
    [tr(locale, "Subscription", "구독"), subscriptionName || tr(locale, "Signed-in subscription", "로그인한 구독")],
    [tr(locale, "Resource group", "리소스 그룹"), <span class="mono">{targetGroup}</span>],
    [
      tr(locale, "Version", "버전"),
      <span class="mono">
        {fromVersion && fromVersion !== toVersion ? `${fromVersion} → ` : ""}
        {toVersion || tr(locale, "Newest", "최신")}
      </span>,
    ],
    ...(shown && editionFact(shown, locale) ? [[tr(locale, "Edition", "에디션"), editionFact(shown, locale)] as const] : []),
    [tr(locale, "Network", "네트워크"), networkText(resourceData, locale) || (resources.phase === "loading" ? tr(locale, "Reading...", "읽는 중...") : "–")],
  ] : [];
  const shownRuntime = resourceData?.resources.some((row) => row.type === "microsoft.containerservice/managedclusters")
    ? "aks" : shown?.runtime ?? record?.runtime ?? "aca";
  const diagram = resourcesKey || shown ? (
    <AzureUpdateDiagram
      view={updatePicture(
        diagramModel(resourceData, shown, { runtime: shownRuntime, release: record?.current_release ?? "", workloads: record?.workloads ?? [] }, locale),
        resourceData,
        shown,
        { runtime: shownRuntime, group: targetGroup, region: record?.region ?? "" },
        locale,
      )}
      resources={resources}
      locale={locale}
      onRetry={() => setResourcesEpoch((epoch) => epoch + 1)}
    />
  ) : null;

  const errorNote = (errorMsg || cliFallback) && (
    <ErrorNote
      message={errorMsg}
      cli={cliFallback}
      trustMissing={catalogTrustMissing}
      releaseHubUrl={releaseHubUrl}
      locale={locale}
    />
  );
  const chooseAgain = (
    <button type="button" class="btn" onClick={() => { if (job) setLeftJobId(job.job_id); setErrorMsg(""); setCliFallback(""); }}>
      {tr(locale, "Change the selection", "선택 바꾸기")}
    </button>
  );
  const checkAgain = (primary: boolean) => (
    <button type="button" class={`btn ${primary ? "primary" : ""}`} disabled={starting} onClick={() => void handleCheckAgain()}>
      {starting ? tr(locale, "Starting...", "시작 중...") : tr(locale, "Run the dry run again", "드라이런 다시 실행")}
    </button>
  );

  const point = returnPointFor(returnPoints, targetGroup, targetSubscription);
  const offerReturn = point && !isRunning && (
    <UpdateReturn point={point} busy={starting} canStart={localExecuteEnabled} locale={locale} onStart={handleGoBack} />
  );
  const pollNotice = pollFailingSince && pollFailureCount >= DIRECT_POLL_UNAVAILABLE_AFTER && (
    <p class="banner warn" role="status">
      {tr(
        locale,
        `Status unavailable since ${formatTimestamp(pollFailingSince, undefined, locale)}; retrying with backoff. The update may still be running.`,
        `${formatTimestamp(pollFailingSince, undefined, locale)}부터 상태를 확인할 수 없습니다. 간격을 늘려 재시도 중이며, 업데이트는 계속 진행 중일 수 있습니다.`,
      )}
    </p>
  );

  if (shown?.go_back) {
    return (
      <div class="lc-direct-update lu-root">
        <UpdateFacts rows={facts.slice(0, 2)} locale={locale} />
        {errorNote}
        <ReturnRun
          job={shown}
          point={point}
          now={now}
          busy={starting}
          consoleUrl={jobConsoleUrl}
          locale={locale}
          onStart={handleGoBack}
          notice={pollNotice}
          leave={chooseAgain}
        />
      </div>
    );
  }

  if (shown?.drill) {
    return (
      <div class="lc-direct-update lu-root">
        <UpdateFacts rows={facts.slice(0, 2)} locale={locale} />
        {errorNote}
        <DrillRun job={shown} now={now} busy={starting} locale={locale} onStart={handleDrill} onStop={handleAbort} notice={pollNotice} leave={chooseAgain} />
      </div>
    );
  }

  if (shown) {
    return (
      <div class="lc-direct-update lu-root">
        <UpdateSteps step={step} failed={Boolean(failed)} locale={locale} />
        <UpdateFacts rows={facts} locale={locale} />
        {errorNote}

        {isRunning && (
          <UpdateProgress job={shown} now={now} locale={locale}>
            {pollNotice}
            {abortConfirmOpen && abortInfo.allowed ? (
              <div class="banner warn" role="alertdialog" aria-labelledby="lc-abort-confirm-title">
                <strong id="lc-abort-confirm-title">
                  {shown.dry_run
                    ? tr(locale, "Stop the dry run?", "드라이런을 멈출까요?")
                    : tr(locale, `Stop the update during "${abortInfo.stage.en}"?`, `"${abortInfo.stage.ko}" 단계에서 업데이트를 멈출까요?`)}
                </strong>
                {!shown.dry_run && (
                  <span>
                    {tr(
                      locale,
                      "Apps that were already replaced stay on the new version.",
                      "이미 교체한 앱은 새 버전으로 남습니다.",
                    )}
                  </span>
                )}
                <div class="acts acts-gap-sm">
                  <button type="button" class="btn danger" disabled={aborting} onClick={() => void handleAbort()}>
                    {aborting ? tr(locale, "Stopping...", "멈추는 중...") : tr(locale, "Stop now", "지금 멈추기")}
                  </button>
                  <button type="button" class="btn" onClick={() => setAbortConfirmOpen(false)}>
                    {tr(locale, "Keep running", "계속 진행")}
                  </button>
                </div>
              </div>
            ) : (
              <div class="lu-run-foot">
                <span class="soft">
                  {abortInfo.allowed
                    ? tr(locale, "You can close this window. Keep the Hub program running.", "이 창을 닫아도 계속됩니다. Hub 프로그램은 켜 두세요.")
                    : tr(locale, "The database is changing, so it can't be stopped now.", "데이터베이스를 바꾸는 중이라 지금은 멈출 수 없습니다.")}
                </span>
                <button type="button" class="btn" disabled={aborting || !abortInfo.allowed} onClick={() => setAbortConfirmOpen(true)}>
                  {tr(locale, "Stop", "멈추기")}
                </button>
              </div>
            )}
          </UpdateProgress>
        )}

        {failed && (
          <UpdateFailure
            job={shown}
            now={now}
            message={failureCause(shown, locale)}
            subscription={subscriptionName}
            nextHop={resourceData?.network.next_hop ?? null}
            locale={locale}
          >
            {checkAgain(!databaseDecision(shown, locale)?.recommended)}
            {chooseAgain}
            {shown.log_file && <UpdateReportLinks jobId={shown.job_id} locale={locale} />}
          </UpdateFailure>
        )}

        {step === "done" && (
          <UpdateDone
            job={shown}
            now={now}
            consoleUrl={jobConsoleUrl}
            isPrivate={resourceData?.network.access === "private"}
            locale={locale}
          >
            {chooseAgain}
          </UpdateDone>
        )}

        {(step === "done" || (failed && !shown.dry_run)) && offerReturn}

        {step === "done" && <AzureVulnerabilityData subscription={targetSubscription} group={targetGroup} busy={isRunning} locale={locale} />}

        {step === "check" && shown.phase === "ready" && (
          <section class="lu-card lu-result is-ok" aria-label={tr(locale, "Result", "결과")}>
            <div role="status"><h3>
              {nothingNew
                ? tr(locale, `Already on v${toVersion}`, `이미 v${toVersion}입니다`)
                : onlyEdition
                  ? tr(locale, `Ready to change the edition: ${onlyEdition}`, `에디션을 바꿀 수 있습니다: ${onlyEdition}`)
                  : tr(locale, `Ready to update to v${toVersion}`, `${versionKo(toVersion)} 업데이트할 수 있습니다`)}
            </h3></div>
            {!nothingNew && (
              <p class="lu-ready-facts">
                <span>{tr(locale, `About ${usualMinutes(LIVE_STAGES.slice(3)) + 2} min`, `약 ${usualMinutes(LIVE_STAGES.slice(3)) + 2}분`)}</span>
                {shown.signature_verified && <span>{tr(locale, "Signature checked", "서명 확인됨")}</span>}
                <span>{tr(locale, "Nothing changed yet", "아직 바뀐 것 없음")}</span>
              </p>
            )}
            {liveRequest && <p class="lu-calm">{safetyText(shown, locale)}</p>}
            {liveRequest && riskyOptions.length > 0 && (
              <div class="lc-live-confirm">
                <p class="banner warn">
                  {tr(locale, "High-risk options enabled: ", "고위험 옵션 사용: ")}
                  <code class="mono">{riskyOptions.join(" ")}</code>
                </p>
                <label class="lc-field">
                  <span>
                    {tr(
                      locale,
                      `Type the resource group name (${liveRequest.resource_group}) to confirm`,
                      `확인하려면 리소스 그룹 이름(${liveRequest.resource_group})을 입력하세요`,
                    )}
                  </span>
                  <input
                    class="input mono"
                    autoComplete="off"
                    spellcheck={false}
                    value={liveConfirmText}
                    onInput={(e) => setLiveConfirmText(e.currentTarget.value)}
                  />
                </label>
              </div>
            )}
            {liveRequest && !localExecuteEnabled && (
              <p class="banner warn">
                {tr(
                  locale,
                  "This Hub was started without permission to update from the browser. Start fdai-hub with FDAI_BOOTSTRAP_EXECUTE=1, or run the command in a terminal.",
                  "이 Hub는 화면에서 업데이트를 실행하지 않도록 시작되었습니다. FDAI_BOOTSTRAP_EXECUTE=1로 fdai-hub를 다시 시작하거나 명령을 터미널에서 실행하세요.",
                )}
              </p>
            )}
            <div class="lu-actions">
              {liveRequest && (localExecuteEnabled ? (
                <button type="button" class="btn primary lu-main" disabled={starting || !canStartLive} onClick={() => void handleStartLive()}>
                  {starting ? tr(locale, "Starting...", "시작 중...") : tr(locale, "Start the update", "업데이트 시작")}
                </button>
              ) : (
                <CopyButton
                  primary
                  text={cliFor(liveRequest)}
                  label={tr(locale, "Copy the command", "명령 복사")}
                  locale={locale}
                />
              ))}
              {nothingNew && jobConsoleUrl && (
                <a href={jobConsoleUrl} target="_blank" rel="noreferrer" class="btn primary">{tr(locale, "Open Console", "Console 열기")}</a>
              )}
              {checkAgain(!liveRequest && !nothingNew)}
              {chooseAgain}
            </div>
          </section>
        )}

        {!isRunning && <UpdateNetwork job={shown} locale={locale} />}

        {!isRunning && (
          <UpdateDatabase
            job={shown}
            locale={locale}
            busy={starting}
            canCheck={localExecuteEnabled}
            onCheck={(change) => void handleCheckAgain({ ...change, check_database: true })}
          />
        )}

        {diagram}

        {!isRunning && ((shown.manual_changes?.length ?? 0) > 0 || updateWarnings(shown).length > 0) && (
          <section class="lu-card" aria-label={tr(locale, "Findings", "확인할 내용")}>
            <UpdateManualChanges job={shown} locale={locale} />
            <UpdateWarnings job={shown} locale={locale} />
          </section>
        )}

        {!isRunning && (
          <details class="lc-disclosure lc-disclosure--inline lu-details">
            <summary>{tr(locale, "Details", "자세히")}</summary>
            <div class="lu-details-body">
              <div class="lu-board">
                <StageList job={shown} now={now} locale={locale} />
                <LiveLog job={shown} locale={locale} />
              </div>
              {shown.plan_items.length > 0 && <PlanTable job={shown} locale={locale} />}
              {shown.delivery_mode && (
                <p class="soft">
                  {tr(locale, "Delivery mode", "이미지 전달 방식")}: <code class="mono">{shown.delivery_mode}</code>
                </p>
              )}
              <div class="lu-actions">
                <CopyButton text={shown.cli_command} label={tr(locale, "Copy equivalent CLI", "동일 CLI 명령 복사")} locale={locale} />
                {shown.log_file && !failed && step !== "done" && <UpdateReportLinks jobId={shown.job_id} locale={locale} />}
              </div>
            </div>
          </details>
        )}
      </div>
    );
  }

  const earlierCheck = job && isReviewableDryRun(job, reviewed) && sameUpdateRequest(formRequest, reviewed!.request);
  return (
    <div class="lc-direct-update lu-root">
      <UpdateSteps step={step} failed={false} locale={locale} />
      <LeftoversElsewhere rows={drillLeftoversElsewhere(drillLeftovers, targetGroup, targetSubscription)} locale={locale} />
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

      {(targetGroup || resourceGroup.trim()) && (
        <section class="lu-card lu-start" aria-label={tr(locale, "Version", "버전")}>
          <div class="lu-versions">
            {versionDiff !== 0 && (
              <>
                <span class="mono">{currentVer || tr(locale, "Installed version", "설치된 버전")}</span>
                <span aria-hidden="true">→</span>
              </>
            )}
            <strong class="mono">{effectiveTargetVer || tr(locale, "Newest", "최신")}</strong>
            {versionDiff === 0 && <Badge variant="ok">{tr(locale, "Already on this version", "이미 이 버전입니다")}</Badge>}
            {versionDiff !== null && versionDiff < 0 && (
              <Badge variant="warn">{tr(locale, "Older than the installed version", "설치된 버전보다 낮음")}</Badge>
            )}
            {channel !== "RELEASE" && <ChannelBadges channels={[channel === "all" ? "RELEASE" : channel]} />}
          </div>
          {facts.length > 0 && <UpdateFacts rows={facts.filter((_, index) => index !== 2)} locale={locale} />}
          <EditionChoice
            current={selectedRecord?.edition}
            value={chosenEdition}
            disabled={isRunning}
            locale={locale}
            onChange={(edition) => setEditionChoice({ group: editionGroup, edition })}
          />
          <div class="lu-actions">
            <button
              type="button"
              class={`btn ${versionDiff === 0 && !chosenEdition ? "" : "primary"} lu-main`}
              disabled={starting || isRunning || installationsPending || !resourceGroup.trim()}
              onClick={() => void handleCheck()}
            >
              {starting ? tr(locale, "Starting...", "시작 중...") : tr(locale, "Start the dry run", "드라이런 시작")}
            </button>
            {earlierCheck && (
              <button type="button" class="btn" onClick={() => setLeftJobId("")}>
                {tr(locale, "Back to the result of the dry run", "드라이런 결과로 돌아가기")}
              </button>
            )}
            <span class="soft">
              {localExecuteEnabled
                ? tr(
                    locale,
                    `About ${usualMinutes(NETWORK_CHECK_STAGES)} min. A dry run changes no app and no data. A small test job runs in the network of FDAI and is deleted at the end.`,
                    `약 ${usualMinutes(NETWORK_CHECK_STAGES)}분. 실제로 바꾸지 않고 미리 확인합니다. FDAI와 같은 네트워크에 작은 시험 작업을 잠시 만들고, 끝나면 지웁니다.`,
                  )
                : tr(
                    locale,
                    `About ${usualMinutes(CHECK_STAGES)} min. A dry run changes nothing.`,
                    `약 ${usualMinutes(CHECK_STAGES)}분. 실제로 바꾸지 않고 미리 확인합니다.`,
                  )}
            </span>
          </div>
        </section>
      )}
      {typing && !shown ? (
        <AzureVulnerabilityData subscription={selectedRecord?.subscription_id || activeSubscription} group={resourceGroup.trim()} typed busy={isRunning} locale={locale} />
      ) : (
        <AzureVulnerabilityData subscription={targetSubscription} group={targetGroup} busy={isRunning} locale={locale} />
      )}
      {!targetGroup && !resourceGroup.trim() && (
        <p class="note">{tr(locale, "Choose the FDAI to update.", "업데이트할 FDAI를 고르세요.")}</p>
      )}
      {errorNote}

      <details class="lc-disclosure lc-disclosure--inline lu-options">
        <summary>{tr(locale, "Version and options", "버전과 옵션")}</summary>
        <div class="lu-options-body">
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
          <div class="lc-cli-controls">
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
        </div>
      </details>

      {offerReturn}

      {localExecuteEnabled && !isRunning && targetGroup && targetSubscription && (
        <RestoreDrillOffer
          leftovers={drillLeftoversOf(drillLeftovers, targetGroup, targetSubscription)}
          busy={starting}
          locale={locale}
          onStart={handleDrill}
        />
      )}

      {diagram}

      {lastRun && (
        <div class="lc-last-run">
          <p class="note">
            {tr(locale, "Last run", "마지막 실행")}: <span class="mono">{lastRun.resource_group}</span> ·{" "}
            {lastRun.dry_run ? tr(locale, "Dry run", "드라이런") : tr(locale, "Update", "업데이트")} ·{" "}
            {formatTimestamp(lastRun.started_at, undefined, locale)}
          </p>
          <div class="acts acts-gap-sm">
            <UpdateReportLinks jobId={lastRun.job_id} locale={locale} />
          </div>
        </div>
      )}
    </div>
  );
}

/** What happens when the update does not work, before a person starts it. */
function safetyText(job: AzureDirectUpdateJob, locale: "en" | "ko"): string {
  const apps = tr(locale, "If the update fails, the apps go back to the earlier version by themselves.", "업데이트가 실패하면 앱은 자동으로 이전 버전으로 돌아갑니다.");
  if (job.database?.managed) {
    return `${apps} ${tr(locale, "Azure backs up the database continuously, so its data can go back too.", "데이터베이스는 Azure가 계속 백업하므로 데이터도 되돌릴 수 있습니다.")}`;
  }
  // A person decided to go on although there is no room for a copy.
  if (job.database?.backup === "no_room") return apps;
  return `${apps} ${tr(
    locale,
    "Before the database changes, FDAI backs it up and reads the backup to the end. You have nothing to prepare.",
    "데이터베이스는 바꾸기 전에 FDAI가 직접 백업하고 끝까지 읽어 확인합니다. 따로 준비할 것은 없습니다.",
  )}`;
}

function PlanTable({ job, locale }: { job: AzureDirectUpdateJob; locale: "en" | "ko" }) {
  return (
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
            <tr key={`${item.component}/${item.workload}`}>
              <td class="mono">{item.component}</td>
              <td>
                <Badge variant={planStatusVariant(item.status)}>{planStatusLabel(item.status, locale)}</Badge>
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
  );
}

/** Why a run did not start, and the command that does the same in a terminal. */
function ErrorNote({ message, cli, trustMissing, releaseHubUrl, locale }: {
  message: string;
  cli: string;
  trustMissing: boolean;
  releaseHubUrl: string;
  locale: "en" | "ko";
}) {
  return (
    <>
      {message && (
        <p class="banner fail" role="alert">
          {message}
          {trustMissing && (
            <>
              {" "}
              <Link href={catalogPath()}>{tr(locale, "Register the public key", "공개 키 등록하기")}</Link>
              {" · "}
              <a href={`${releaseHubUrl.replace(/\/+$/, "")}/#/trust`} target="_blank" rel="noreferrer">
                {tr(locale, "See the key in Release Hub", "Release Hub에서 키 보기")}
              </a>
            </>
          )}
        </p>
      )}
      {cli && (
        <div class="lc-cli-panel">
          <div class="lc-cli-head">
            <span class="soft">{tr(locale, "The same in a terminal", "터미널에서 실행하는 명령")}</span>
            <CopyButton text={cli} label={tr(locale, "Copy", "복사")} locale={locale} />
          </div>
          <pre class="lc-code-block">{cli}</pre>
        </div>
      )}
    </>
  );
}
