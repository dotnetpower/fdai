// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Typed client for the Hub's read, approval, and command routes (`fdai_lifecycle_hub.api`).
// Same origin in production (the Hub serves this UI); proxied to 8090 in dev (vite.config.ts).
import { authenticatedFetch } from "./auth";

export type Outcome =
  | "issued"
  | "unchanged"
  | "waiting"
  | "no-eligible-release"
  | "up-to-date"
  | "no-managed-entity";

export type Health = "healthy" | "degraded" | "unhealthy" | "unknown";

export type OwnershipGap = "ownership_tag_only" | "ownership_unproven" | null;

export interface ConstraintBlock {
  reason_code: string;
  details: readonly string[];
}

export interface CandidateCheck {
  release_id: string;
  blocks: readonly ConstraintBlock[];
}

export interface Evaluation {
  outcome: Outcome;
  target_release_id: string | null;
  plan_id: string | null;
  checks: readonly CandidateCheck[];
  evaluated_at: string;
}

export type ReportFreshness = "recent" | "stale" | "never_reported";

export type LifecycleStage =
  | "plan_issued_awaiting_agent"
  | "enrolled_awaiting_report"
  | "upgrade_plan_issued"
  | "upgrade_available"
  | "attention_needed"
  | "up_to_date";

export interface InstallationSummary {
  installation_id: string;
  channel: string;
  version_range: string;
  region?: string;
  product?: string | null;
  console_url?: string | null;
  reported_at?: string;
  entity_count?: number;
  current_release: string | null;
  current_edition?: string | null;
  desired_edition?: string | null;
  entitlement_status?: string | null;
  database_mode?: string | null;
  target_release_id: string | null;
  open_plan_id?: string | null;
  open_plan_type?: string | null;
  open_plan_target_edition?: string | null;
  open_plan_expires_at?: string | null;
  report_freshness?: ReportFreshness;
  lifecycle_stage?: LifecycleStage;
  outcome: Outcome | null;
  health: Health | null;
  next_window_starts_at: string | null;
  next_window_ends_at: string | null;
  // Whether the next window is already open, as opposed to still upcoming. `next_window_starts_at`
  // alone can't tell these apart: a daily window that opened hours ago still has a past start time.
  next_window_open: boolean;
  last_evaluated_at: string | null;
}

export interface MaintenanceWindow {
  start: string;
  duration_minutes: number;
  timezone: string;
  allows_downtime: boolean;
}

export interface ExecutionSettings {
  settings_digest: string;
  product?: string | null;
  windows: readonly MaintenanceWindow[];
  plan_duration_minutes: number;
}

export type UpgradePolicy = "auto" | "manual" | "patch-only-auto";

export interface ExecutionSettingsRequest {
  request_id: string;
  expected_settings_digest: string;
  windows: readonly MaintenanceWindow[];
  plan_duration_minutes: number;
  reason_code: string;
  confirmation: string;
}

export type ApplicationBindingRequest =
  Omit<ExecutionSettingsRequest, "windows" | "plan_duration_minutes"> & { product: string };

export interface EntityView {
  entity_id: string;
  kind: string;
  managed: boolean;
  ownership_gap: OwnershipGap;
  release_id: string | null;
  health: Health | null;
}

export interface Suppression {
  scope: string;
  starts_at: string;
  ends_at: string;
  origin: "manual" | "failure";
  failed_plan_id: string | null;
}

export interface OpenPlanRef {
  plan_id: string;
  sequence: number;
  plan_type?: string;
  target_release_id: string;
  target_edition?: string | null;
  expires_at: string;
}

export interface EditionUpgradeCandidate {
  from_edition: string;
  to_edition: string;
  from_panel_count: number;
  to_panel_count: number;
  added_panels: readonly string[];
  removed_panels: readonly string[];
  requires_entitlement: boolean;
  managed_db_recommended: boolean;
  required_workloads?: readonly string[];
  required_jobs?: readonly string[];
  requires_executor_identity?: boolean;
  missing_workloads?: readonly string[];
  topology_ready?: boolean;
  is_current: boolean;
  ready_for_direct_upgrade: boolean;
}

export interface EditionUpgradeReadiness {
  installation_id: string;
  current_edition: string | null;
  effective_current_edition: string;
  desired_edition: string | null;
  approved_target_edition: string | null;
  database_mode: string | null;
  managed_db_warning: boolean;
  observed_workloads?: readonly string[];
  entitlement_status: string | null;
  entitlement_staged: boolean;
  entitlement_handoff: {
    tier?: string | null;
    issued_at?: string | null;
    expires_at?: string | null;
    signature?: string | null;
  } | null;
  agent_enrolled: boolean;
  runtime?: "aca" | "aks";
  release_hub_url?: string | null;
  pending_release_upgrade?: string | null;
  last_evaluation?: Evaluation | null;
  open_plan:
    | (OpenPlanRef & {
        status?: string;
        latest_report?: {
          attempt: number;
          outcome: string;
          reason_code: string;
          summary: string;
          reported_at: string;
        } | null;
      })
    | null;
  candidates: readonly EditionUpgradeCandidate[];
}

export interface EditionUpgradeRequest {
  target_edition: string;
  confirmation: string;
  reason?: string;
  allow_trial_watermark?: boolean;
  override_maintenance_window?: boolean;
  carrier_b64?: string;
  tier?: string;
}

export interface EntitlementRotationReceipt {
  previous_signature: string;
  approved_by: string;
  reason: string;
}

export interface EditionUpgradeResponse {
  installation_id: string;
  current_edition: string | null;
  desired_edition: string;
  diff: EditionUpgradeCandidate;
  evaluation: Evaluation;
  open_plan: OpenPlanRef | null;
}

export interface PlanReportView {
  plan_id: string;
  attempt: number;
  outcome: string;
  reason_code: string;
  exact_plan_digest: string | null;
  summary: string;
  reported_at: string;
  received_at: string;
}

export interface InstallationDetail {
  installation_id: string;
  enrollment: string;
  console_url?: string | null;
  product?: string | null;
  report_freshness?: ReportFreshness;
  lifecycle_stage?: LifecycleStage;
  settings: {
    channel: string;
    version_range: string;
    region: string;
    allowed_regions: readonly string[];
    windows: readonly MaintenanceWindow[];
    upgrade_policy?: UpgradePolicy;
  };
  configuration_digest: string;
  reported_at: string;
  schema_revision: number;
  current_release: string | null;
  current_edition?: string | null;
  desired_edition?: string | null;
  approved_target_edition?: string | null;
  database_mode?: string | null;
  entitlement_status?: string | null;
  entitlement_handoff?: {
    staged: boolean;
    tier?: string | null;
    issued_at?: string | null;
    expires_at?: string | null;
    hub_key_id?: string | null;
  } | null;
  health: Health | null;
  entities: readonly EntityView[];
  suppressions: readonly Suppression[];
  open_plan: OpenPlanRef | null;
  last_evaluation: Evaluation | null;
  reports: readonly PlanReportView[];
}

export interface PlanEventView {
  kind: string;
  recorded_at: string;
}

export interface PlanDetail {
  plan_id: string;
  installation_id: string;
  sequence: number;
  plan_type: string;
  target_release_id: string;
  target_release_digest?: string;
  target_images?: Record<string, string>;
  source_state_digest: string;
  configuration_digest: string;
  hub_key_id: string;
  entity_ids: readonly string[];
  expires_at: string;
  status: "open" | "superseded";
  events: readonly PlanEventView[];
  evaluations: readonly Evaluation[];
  reports: readonly PlanReportView[];
}

export interface PendingEnrollment {
  installation_id: string;
  installation_key_id: string;
  requested_at: string;
  request_id?: string | null;
  // Absent on a Hub that predates Agent-submitted enrollment.
  requested_by?: string | null;
  requested_via?: "agent" | "operator" | null;
  channel: string;
  version_range: string;
  region: string;
  entities: readonly EntityView[];
  reported_at: string;
  schema_revision: number;
  // The release that starts at once when this request is accepted with automatic updates.
  starts_release_id?: string | null;
}

export interface ReleaseInventoryItem {
  release_id: string;
  digest: string;
  source_commit: string;
  platform_tag: string;
  channels: readonly string[];
  schema_target: number | null;
  schema_range: { minimum: number; maximum: number } | null;
  images: readonly { section: string; component: string; image_digest: string }[];
  recall_notices: readonly { sequence: number; action: string; notice_digest: string }[];
  recalled?: boolean;
  installed_count?: number;
  targeted_count?: number;
  installed_installation_ids?: readonly string[];
  targeted_installation_ids?: readonly string[];
}

export interface ConfigurationInventoryItem {
  digest: string;
  /** Null when no configuration import record exists (the Hub never fabricates a time). */
  imported_at: string | null;
  /** Omitted when no configuration import record exists. */
  schema_key_count?: number;
  override_count?: number;
  installation_ids: readonly string[];
  signature_status: "not-recorded";
}

export interface UpdateChange {
  added_releases: readonly { release_id: string; channels: readonly string[]; schema_target: number | null }[];
  removed_releases: readonly string[];
  changed_releases: readonly string[];
  channel_additions: readonly { channel: string; release_id: string }[];
  channel_removals: readonly { channel: string; release_id: string }[];
  new_channels: readonly string[];
  new_recalls: readonly { scope: string; target: string; sequence: number }[];
  lifted_recalls: readonly { scope: string; target: string; sequence: number }[];
  removed_recalls?: readonly { scope: string; target: string; sequence: number }[];
  schema_widened: boolean;
}

export interface IntegrityRole {
  version: number;
  expires_at: string;
}

/** One verification of the vendor's signed catalog roles. It carries versions, never key material. */
export interface IntegrityResult {
  mode: "tuf";
  verified: boolean;
  reason: string;
  root: IntegrityRole | null;
  snapshot: IntegrityRole | null;
  timestamp: IntegrityRole | null;
  expired: boolean;
  root_rotation: boolean;
  previous_root_version: number;
  max_recall_sequence: number;
  allowed_plan_types: readonly string[];
  demote_operator_overrides_to_shadow: boolean;
}

/** The anti-rollback floors this Hub has persisted, with the latest verification. */
export interface IntegrityState {
  mode: "tuf";
  root_version: number;
  snapshot_version: number;
  snapshot_expires_at: string | null;
  timestamp_version: number;
  timestamp_expires_at: string | null;
  max_recall_sequence: number;
  observed_at: string | null;
  last: IntegrityResult | null;
}

export interface UpdateCandidate {
  revision: number;
  sha256: string;
  expires_at: string;
  signature_verified: boolean;
  key_id: string | null;
  accepted_revision: number | null;
  decision: { allow: boolean; reasons: readonly string[] };
  change: UpdateChange;
  integrity?: IntegrityResult;
}

export type UpdateOutcome = "unchanged" | "adopted" | "review_required" | "failed";

export interface UpdateCheckRecord {
  checked_at: string;
  outcome: UpdateOutcome;
  detail: string;
  candidate: UpdateCandidate | null;
  plans: readonly { installation_id: string; outcome: string; reason?: string }[];
  integrity?: IntegrityResult;
  customer_observation?:
    | { state: "reported"; received_at: string }
    | { state: "no_fresh_verified_workload_observation" }
    | { state: "failed"; error: string };
}

export interface UpdateEvent {
  action: string;
  actor: string;
  revision: number;
  sha256: string;
  reason: string;
  recorded_at: string;
}

export interface UpdateStatus {
  mode: "review" | "auto";
  allowed_channels: readonly string[];
  max_new_releases: number;
  check_interval_seconds: number;
  access: "managed-identity" | "anonymous";
  authorization: { authorized_by: string; expires_at: string; valid: boolean } | null;
  accepted: { revision: number; sha256: string; expires_at: string; release_count: number } | null;
  last_check: UpdateCheckRecord | null;
  events: readonly UpdateEvent[];
  /** Present only when the Hub trusts signed catalog roles instead of one release key. */
  integrity?: IntegrityState;
}

export type BindableStatus = "unrequested" | "pending" | "enrolled";

export interface BindableInstallation {
  installation_id: string;
  status: BindableStatus;
}

export interface AuditRecordItem {
  sequence: number;
  recorded_at: string;
  action: string;
  installation_id: string;
  subject: string;
  previous_hash: string;
  record_hash: string;
}

export interface AuditListResponse {
  chain_intact: boolean;
  records: readonly AuditRecordItem[];
}

export interface SuppressionCommandPayload {
  scope: string;
  starts_at: string;
  ends_at: string;
  reason: string;
  confirmation: string;
}

export interface LiftSuppressionPayload {
  scope: string;
  reason: string;
  confirmation: string;
}

export type LifecycleCommandKind = "suppression-window" | "authority-lowering" | "break-glass";

export interface LifecycleCommandItem {
  command_id: string;
  installation_id: string;
  kind: LifecycleCommandKind;
  actor: string;
  reason: string;
  scope: string;
  starts_at: string;
  expires_at: string;
  active: boolean;
  expired: boolean;
  reconciles_to_git_on_expiry: boolean;
  target_action_type: string | null;
  target_mode: string | null;
  target_autonomy: string | null;
  engage_kill_switch: boolean;
  bypass_scopes: readonly string[];
  override_count: number;
}

export interface IssueLifecycleCommandPayload {
  command_id: string;
  kind: LifecycleCommandKind;
  scope: string;
  starts_at: string;
  expires_at: string;
  reason: string;
  target_action_type?: string | null;
  target_mode?: string | null;
  target_autonomy?: string | null;
  engage_kill_switch?: boolean;
  bypass_scopes?: readonly string[];
  confirmation: string;
}

/** `POST /v1/installations/{id}/rotate-key` (Approver). `confirmation` must equal the installation id. */
export interface RotateInstallationKeyRequest {
  confirmation: string;
  reason: string;
  new_public_key_b64: string;
  new_key_signature: string;
  old_key_signature?: string;
  break_glass?: boolean;
}

export interface RotateInstallationKeyResponse {
  installation_id: string;
  previous_installation_key_id: string;
  installation_key_id: string;
  authorization: "old-key-signed" | "break-glass";
  rotated_at: string;
  rotated_by: string;
}

/** `POST /v1/installations/{id}/decommission` (Approver). `confirmation` = `decommission {id}`. */
export interface DecommissionInstallationRequest {
  confirmation: string;
  reason: string;
}

export interface DecommissionInstallationResponse {
  installation_id: string;
  enrollment: "decommissioned";
  superseded_plans: number;
  decommissioned_at: string;
  decommissioned_by: string;
  reason: string;
}

export interface DestructiveConfirmationItem {
  installation_id: string;
  plan_id: string;
  exact_plan_digest: string;
  change_kind: "resource-replacement" | "resource-deletion" | "uninstall";
  title: string;
  summary: string;
  impact: string;
  replace_count: number;
  delete_count: number;
  affected_addresses: readonly string[];
  foundation_ownership_verified: boolean;
  within_local_envelope: boolean;
  dry_run_succeeded: boolean;
  status: "pending" | "confirmed" | "held" | "invalidated";
  plan_current: boolean;
  created_at: string;
  decided_by: string | null;
  decided_at: string | null;
  decision_reason: string | null;
}

export interface DecideConfirmationPayload {
  decision: "confirm" | "hold";
  expected_plan_digest: string;
  confirmed_addresses: readonly string[];
  reason: string;
  confirmation: string;
}

export interface BundleImportRecord {
  bundle_id: string;
  extends_bundle_id: string | null;
  catalog_export_sha256: string;
  imported_at: string;
  operator: string;
  verification: {
    vendor_signature_verified: boolean;
    checksums_matched: boolean;
    checksum_count: number;
    lineage_verified: boolean;
    recall_sequence_continuous: boolean;
    configuration_signature_verified: boolean;
  };
  contents: {
    releases: readonly string[];
    channels: Readonly<Record<string, string>>;
    recall_notices: readonly string[];
    image_layer_count: number;
    configuration_package_count: number;
    metadata_expiry_days: number;
  };
}

export interface BundleImportListResponse {
  last_bundle_id: string | null;
  last_imported_at: string | null;
  metadata_expiry_days: number;
  imports: readonly BundleImportRecord[];
}

export interface BundleImportPayload {
  bundle_id: string;
  extends_bundle_id: string | null;
  catalog_export_sha256: string;
  checksum_count: number;
  signature_verified: boolean;
  checksums_verified: boolean;
  configuration_signature_verified: boolean;
  recall_sequence_start: number;
  recall_sequence_end: number;
  releases: readonly string[];
  channels: Readonly<Record<string, string>>;
  recall_notices: readonly string[];
  image_layer_count: number;
  configuration_package_count: number;
  metadata_expiry_days: number;
  confirmation: string;
}

export class HubApiError extends Error {
  constructor(
    readonly status: number,
    readonly reasonCode: string,
  ) {
    super(`Hub API ${status}: ${reasonCode}`);
  }
}

/** Dispatched on `window` when a Hub API call is rejected because of the operator (401 or 403). */
export const HUB_AUTH_REQUIRED_EVENT = "fdai-hub-auth-required";

let defaultRequestTimeoutMs = 15_000;

/** Configure the timeout applied to API calls that do not pass their own `signal`. */
export function setDefaultRequestTimeout(ms: number): void {
  if (Number.isFinite(ms) && ms > 0) defaultRequestTimeoutMs = ms;
}

export function getDefaultRequestTimeout(): number {
  return defaultRequestTimeoutMs;
}

/** A 403 for the submitted evidence, such as a signature, proof, or key. The operator is not denied. */
export function isEvidenceDenial(reasonCode: string): boolean {
  return /(^|_)(signature|proof|key)(_|$)/.test(reasonCode);
}

function notifyAuthRequired(status: number, reasonCode: string): void {
  if (status !== 401 && status !== 403) return;
  if (status === 403 && isEvidenceDenial(reasonCode)) return;
  if (typeof window === "undefined" || typeof window.dispatchEvent !== "function") return;
  window.dispatchEvent(new CustomEvent(HUB_AUTH_REQUIRED_EVENT, { detail: { status, reasonCode } }));
}

export async function request<T>(path: string, init?: RequestInit): Promise<T> {
  // Every API call is bounded: callers without their own signal get the default timeout.
  const signal = init?.signal ?? AbortSignal.timeout(defaultRequestTimeoutMs);
  signal.throwIfAborted();
  const pending = fetchJson<T>(path, { ...init, signal });
  return new Promise<T>((resolve, reject) => {
    const aborted = () => reject(signal.reason);
    signal.addEventListener("abort", aborted, { once: true });
    void pending.then(resolve, reject).finally(() => signal.removeEventListener("abort", aborted));
    if (signal.aborted) aborted();
  });
}

async function fetchJson<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await authenticatedFetch(path, {
    ...init,
    headers: { ...(init?.body ? { "content-type": "application/json" } : {}), ...init?.headers },
  });
  if (!response.ok) {
    const body = (await response.json().catch(() => ({ error: response.statusText }))) as {
      error?: string;
    };
    const reasonCode = body.error ?? "unknown_error";
    notifyAuthRequired(response.status, reasonCode);
    throw new HubApiError(response.status, reasonCode);
  }
  return (await response.json()) as T;
}

async function requestEnrollment(installationId: string, file: File): Promise<void> {
  if (!/^[a-z][a-z0-9-]{0,62}$/.test(installationId)) {
    throw new Error("Enter a valid installation ID.");
  }
  if (file.size === 0 || file.size > 64 * 1024) {
    throw new Error("Choose a nonempty signed request JSON file of at most 64 KiB.");
  }
  let signed: unknown;
  try {
    signed = JSON.parse(await file.text());
  } catch {
    throw new Error("Could not read the signed request JSON file.");
  }
  const base64 = /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/;
  if (typeof signed !== "object" || signed === null || Array.isArray(signed) ||
      Object.keys(signed).length !== 2 || !("signed_payload" in signed) || !("proof" in signed) ||
      ![signed.signed_payload, signed.proof].every(
        value => typeof value === "string" && value.length > 0 && base64.test(value),
      )) {
    throw new Error("The file must contain only base64 signed_payload and proof fields. Never upload a private key.");
  }
  await request(`/v1/enrollments/${encodeURIComponent(installationId)}/requests`, {
    method: "POST", body: JSON.stringify(signed), signal: AbortSignal.timeout(10_000),
  });
}

/** The bound installations, or null when the Hub has no Agent identity binding (404). */
async function listBindableInstallations(): Promise<readonly BindableInstallation[] | null> {
  try {
    const { installations } = await request<{ installations: readonly BindableInstallation[] }>(
      "/v1/enrollments/bindable", { signal: AbortSignal.timeout(10_000) },
    );
    return installations;
  } catch (error) {
    if (error instanceof HubApiError && error.status === 404) return null;
    throw error;
  }
}

/** `GET /v1/setup/status`: content-free Hub readiness used by the sidebar and the onboarding launchpad. */
export interface HubSetupStatus {
  ready: boolean;
  hub_key_id: string;
  hub_version?: string;
  hub_git_sha?: string | null;
  hub_built_at?: string;
  hub_build_label?: string;
  hub_revision?: string | null;
  remote_mode: boolean;
  bootstrap_setup_available: boolean;
  dev_channel_enabled?: boolean;
  allowed_channels?: readonly string[];
  enrolled_count: number;
  pending_count: number;
  catalog_configured: boolean;
  accepted_catalog_revision: number | null;
  accepted_catalog_expires_at: string | null;
  accepted_release_count: number;
  release_hub_endpoint: string;
  storage_backend: string;
}

export function formatHubBuildLabel(status: HubSetupStatus | null): string {
  if (!status) return "";
  if (status.hub_build_label) return status.hub_build_label;
  if (status.hub_version) {
    return status.hub_git_sha
      ? `v${status.hub_version} (${status.hub_git_sha})`
      : `v${status.hub_version}`;
  }
  return "";
}

export function formatHubBuildTooltip(status: HubSetupStatus | null): string {
  if (!status) return "";
  const parts: string[] = [];
  if (status.hub_version) parts.push(`v${status.hub_version}`);
  if (status.hub_git_sha) parts.push(`commit ${status.hub_git_sha}`);
  if (status.hub_built_at) parts.push(`built ${status.hub_built_at}`);
  if (status.hub_revision) parts.push(`rev ${status.hub_revision}`);
  return parts.join(" · ");
}

export function formatHubBuiltShort(builtAt?: string): string {
  if (!builtAt || builtAt.length < 16) return "";
  return `${builtAt.slice(0, 10)} ${builtAt.slice(11, 16)}Z`;
}

/** `GET /setup/api/status`: advisory local bootstrap status & synced Release Hub catalog. */
export interface BootstrapAvailableRelease {
  release_id: string;
  channels: readonly string[];
  platform_tag: string;
  digest: string;
  image_count: number;
}

export interface BootstrapExecution {
  status: string;
  dry_run: boolean;
  resource_group?: string | null;
  started_at?: string;
  current_stage?: string | null;
  failed_stage?: string | null;
  stage_timings?: readonly { id: string; status: string }[];
}

export interface BootstrapAccount {
  user?: string;
  is_managed_identity?: boolean;
}

/** An account that Azure CLI remembers on the computer that runs the Hub. */
export interface DetectedAzureAccount {
  principal: string;
  is_default?: boolean;
}

/** A subscription that the signed-in Azure account can use. */
export interface AzureSubscriptionChoice {
  id: string;
  name: string;
}

export interface BootstrapStatus {
  phase: string;
  subscriptions?: readonly AzureSubscriptionChoice[];
  target_subscription_id?: string | null;
  request_id?: string | null;
  execution?: BootstrapExecution | null;
  accounts?: readonly BootstrapAccount[];
  detected_accounts?: readonly DetectedAzureAccount[];
  deployment_ready: boolean;
  console_url: string | null;
  message: string;
  dev_channel_enabled?: boolean;
  allowed_channels?: readonly string[];
  available_releases?: readonly BootstrapAvailableRelease[];
  guided_profile: {
    region: string;
    runtime_platform: string;
    database_placement: string;
    deployment_mode: string;
    release_hub_url: string;
    edition: string;
    monthly_cost_ceiling?: number;
  };
  supported_matrix?: {
    runtimes: readonly string[];
    databases: Readonly<Record<string, readonly string[]>>;
    editions: readonly string[];
  };
  last_decision?: {
    resource_group?: string;
    subscription_id?: string;
    region?: string;
    runtime_platform?: string;
    database_placement?: string;
    edition?: string;
    release_version?: string | null;
    release_channel?: string | null;
  } | null;
}

export interface AzureWorkloadSnapshot {
  component: string;
  name: string;
  image: string;
  current_version?: string | null;
  current_digest?: string | null;
  revision?: string | null;
}

export interface AzureDirectInstallation {
  resource_group: string;
  subscription_id: string;
  region: string;
  runtime: string;
  edition?: string | null;
  database_mode?: string | null;
  console_url?: string | null;
  current_release?: string | null;
  channel: string;
  workloads?: readonly AzureWorkloadSnapshot[];
  lifecycle_agent_detected: boolean;
  source: string;
  last_seen_at: string;
  last_updated_at?: string | null;
}

export interface AzureUpdatePlanItem {
  component: string;
  status: string;
  workload: string;
  current_image: string;
  target_image: string;
  current_version?: string | null;
  target_version?: string | null;
}

/** One stage of the update script, in the order in which it ran. */
export interface AzureUpdateStage {
  id: string;
  state: "running" | "done" | "failed" | string;
  started_at: string;
  finished_at?: string | null;
}

/** What happened to one application during the rollout. */
export interface AzureUpdateRollout {
  component: string;
  workload: string;
  state: "rolling" | "done" | "failed" | "restoring" | "restored" | "restore_failed" | string;
  started_at: string;
  finished_at?: string | null;
}

export interface AzureSubnet {
  name: string;
  cidr: string;
  /** `apps` runs the installation, `endpoints` holds its private endpoints, empty for another subnet. */
  role: "apps" | "endpoints" | "" | string;
}

export interface AzureInstallationResources {
  subscription_id: string;
  /** Empty when the Hub could not read it. */
  subscription_name?: string;
  resource_group: string;
  /** `type` is in lower case, such as `microsoft.keyvault/vaults`. */
  resources: readonly { name: string; type: string }[];
  apps: readonly { name: string; component: string; state: string; image: string; version?: string | null }[];
  network: {
    access: "private" | "public" | "unknown" | string;
    virtual_network?: { name: string; address_space: readonly string[]; peerings: readonly string[]; subnets?: readonly AzureSubnet[] } | null;
    next_hop?: string | null;
    /** Name of the route table that sends outbound traffic to `next_hop`. */
    route_table?: string | null;
    private_endpoints: readonly { name: string; target_type: string; target_name: string }[];
  };
  warnings: readonly { part: string; detail: string }[];
}

export interface AzureUpdateLogLine {
  seq: number;
  stream: string;
  message: string;
}

/** A difference between the installation now and the end of its last installation or update. */
export interface AzureManualChange {
  decision: "keep" | "replace" | "restore" | "stop" | "info" | string;
  code: string;
  name: string;
  subject: string;
  before: string;
  after: string;
  command: string;
}

/** What the update script found in the database. Names of tables and rules, never a stored value. */
export interface AzureUpdateEdition {
  /** Edition before the run, or `custom` for an own selection of menus. */
  current: string;
  target: string;
  result: "kept" | "planned" | "changed" | "failed" | string;
}

/** Whether the apps can get images through their network. */
export interface AzureUpdatePull {
  result: "ok" | "unstable" | "blocked" | "failed" | "not_checked" | string;
  reason?: string;
  hosts?: readonly { host: string; ok: number; tries: number }[];
  attempts?: number;
  /** Next hop of the default route, or nothing. */
  firewall?: string;
}

export interface AzureUpdateDatabase {
  /** Somebody stopped the app that holds the database. */
  stopped?: boolean;
  start_command?: string;
  mode?: "plan" | "check" | "update" | string;
  result: "not_checked" | "ok" | "blocked" | "updated" | "failed" | string;
  reason?: string;
  table?: string;
  rule?: string;
  file?: string;
  /** Changes that the installed database does not have yet, how many were tried with its data, and how many were made. */
  pending?: number;
  tested?: number;
  applied?: number;
  trial?: string;
  db_mb?: number;
  need_mb?: number;
  free_mb?: number;
  reserve_mb?: number;
  /** An Azure server, not a container of the installation. */
  managed?: boolean;
  disk_gb?: number;
  autogrow?: boolean;
  /** The next disk size that is large enough. */
  grow_to_gb?: number;
  backup?: "done" | "no_room" | "failed" | string;
  /** Makes one more backup by hand. Only for a database that runs in the installation itself. */
  backup_command?: string;
  /** Room that a backup needs. */
  backup_mb?: number;
  tables?: readonly { name: string; mb?: number; rows?: number | null; pauses?: boolean }[];
  removes?: readonly { table: string; how: string; rows?: number | null }[];
  breaks_old?: readonly string[];
}

export interface AzureUpdateLastRun {
  job_id: string;
  dry_run: boolean;
  resource_group: string;
  started_at: string;
  result: string;
  file: string;
}

export interface AzureDirectUpdateJob {
  job_id: string;
  phase: "idle" | "running" | "ready" | "failed" | "aborted" | string;
  stage: string;
  stage_index: number;
  stage_total: number;
  dry_run: boolean;
  resource_group: string;
  subscription_id?: string | null;
  runtime: string;
  channel: string;
  requested_version?: string | null;
  resolved_version?: string | null;
  components: readonly string[];
  delivery_mode?: string | null;
  signature_verified: boolean;
  already_current: boolean;
  rollback_triggered: boolean;
  console_url?: string | null;
  plan_items: readonly AzureUpdatePlanItem[];
  stage_log?: readonly AzureUpdateStage[];
  rollouts?: readonly AzureUpdateRollout[];
  auth_warnings?: readonly string[];
  manual_changes?: readonly AzureManualChange[];
  /** Azure services that the plan prepares or connects: `mail` and `ai`. */
  planned_services?: readonly string[];
  check_database?: boolean;
  database?: AzureUpdateDatabase | null;
  pull?: AzureUpdatePull | null;
  edition?: AzureUpdateEdition | null;
  /** This run goes back instead of forward. */
  go_back?: AzureUpdateGoBack | null;
  /** The way back that this update left. */
  return_point?: AzureUpdateReturnPoint | null;
  /** What going back found or did. */
  returned?: AzureUpdateReturned | null;
  /** This run is a restore drill. */
  drill?: { mode: AzureRestoreDrillMode; report?: AzureRestoreDrillReport | null } | null;
  /** Finished and planned changes while the database is updated. */
  database_progress?: readonly [done: number, total: number] | null;
  log_file?: string | null;
  started_at: string;
  finished_at?: string | null;
  exit_code?: number | null;
  message: string;
  error_code?: string | null;
  cli_command: string;
  logs: readonly AzureUpdateLogLine[];
}

/** `apps` keeps every record, `data` takes the stored data back too, `undo` brings the later data back. */
export interface AzureUpdateGoBack {
  snapshot: string;
  mode: "apps" | "data" | "undo";
}

export interface AzureUpdateReturnPoint {
  snapshot: string;
  /** When the copy was made and read back. */
  at?: string | null;
  mb?: number | null;
  managed?: boolean;
  /** Rows of each table before and after the change. */
  records?: { before?: Readonly<Record<string, number>>; after?: Readonly<Record<string, number>> } | null;
}

export interface AzureUpdateReturned {
  mode?: string;
  result: "ok" | "blocked" | string;
  reason?: string;
  at?: string;
  managed?: boolean;
  /** Rows of each table that were added since the return point. */
  lost?: Readonly<Record<string, number>>;
}

/** `plan` only reads, `run` restores the backup and deletes the server again, `clean` deletes what a drill left. */
export type AzureRestoreDrillMode = "plan" | "run" | "clean";

/** What the update script says about a restore drill. */
export interface AzureRestoreDrillReport {
  mode: AzureRestoreDrillMode | string;
  result: "ready" | "ok" | "blocked" | "failed" | string;
  reason?: string;
  sku?: string;
  disk_gb?: number;
  /** Time of the restored backup. */
  at?: string;
  /** Name of the temporary server. */
  server?: string;
  hourly_usd?: number | null;
  minutes?: readonly [least: number, most: number];
  total_secs?: number;
  tables?: number;
  rows?: number;
  /** Tables of the used database that the backup lacks, or that are empty only there. */
  missing?: readonly string[];
  empty?: readonly string[];
  /** Whether Azure confirmed that the temporary server is gone. */
  deleted?: boolean;
}

/** A temporary server that an interrupted drill of this computer left. */
export interface AzureRestoreDrillLeftover {
  server: string;
  resource_group: string;
  subscription_id: string;
  created_at?: string;
}

/** The newest update of an installation that this computer can take back. */
export interface AzureReturnPoint {
  snapshot: string;
  resource_group: string;
  subscription_id: string;
  /** False when the update failed and put its apps back already. */
  finished: boolean;
  updated_at: string;
  from_version: string;
  to_version: string;
  /** The stored data can go back too. */
  data: boolean;
  at: string;
  managed: boolean;
  went_back: "" | "apps" | "data" | string;
}

export interface AzureDirectInstallationsResponse {
  remote_mode: boolean;
  local_execute_enabled: boolean;
  release_hub_url: string;
  dev_channel_enabled: boolean;
  allowed_channels: readonly string[];
  installations: readonly AzureDirectInstallation[];
  active_job?: AzureDirectUpdateJob | null;
}

export interface AzureDiscoverResponse {
  subscription_id: string;
  discovered_count: number;
  warnings: readonly string[];
  installations: readonly AzureDirectInstallation[];
}

export interface AzureDirectUpdateRequest {
  resource_group: string;
  subscription_id?: string;
  runtime?: string;
  channel?: string;
  target_version?: string;
  components?: readonly string[];
  dry_run: boolean;
  skip_migrations?: boolean;
  allow_rollback?: boolean;
  override_lifecycle_agent?: boolean;
  accept_network_changes?: boolean;
  /** A check that also tries the change in the database. It needs the same rights as an update. */
  check_database?: boolean;
  /** A dry run that also gets an image through the network of the apps. It starts and deletes one job. */
  check_pull?: boolean;
  accept_database_changes?: boolean;
  /** Change a self-hosted database although no backup can be made. */
  without_database_backup?: boolean;
  /** New disk size of the managed database in GiB. */
  grow_database_disk?: number;
  /** Edition after the update. Without it the installed one stays. */
  edition?: string;
  /** False sends neither the installation report nor the status code. Without it the remembered choice counts. */
  installation_report?: boolean;
  /** Goes back instead of forward. The options of an update do not count then. */
  go_back?: AzureUpdateGoBack;
  /** Tests the backups of the database instead of updating. */
  restore_drill?: AzureRestoreDrillMode;
}

export const hubApi = {
  getSetupStatus: () =>
    request<HubSetupStatus>("/v1/setup/status", { signal: AbortSignal.timeout(5_000) }),
  getBootstrapStatus: () =>
    request<BootstrapStatus>("/setup/api/status", { signal: AbortSignal.timeout(5_000) }),
  updateInstallationChannel: (installationId: string, channel: string, versionRange?: string) =>
    request<InstallationDetail>(
      `/v1/installations/${encodeURIComponent(installationId)}/channel`,
      {
        method: "POST",
        body: JSON.stringify(versionRange ? { channel, version_range: versionRange } : { channel }),
        signal: AbortSignal.timeout(10_000),
      },
    ),
  recomputeInstallation: (installationId: string) =>
    request<{ evaluation?: Evaluation }>(
      `/v1/installations/${encodeURIComponent(installationId)}/recompute`,
      { method: "POST", signal: AbortSignal.timeout(10_000) },
    ),
  requestEnrollment,
  listBindableInstallations,
  listReleases: () =>
    request<{
      dev_channel_enabled?: boolean;
      allowed_channels?: readonly string[];
      releases: readonly ReleaseInventoryItem[];
    }>("/v1/catalog/releases", {
      signal: AbortSignal.timeout(10_000),
    }),
  getUpdateStatus: () =>
    request<UpdateStatus>("/v1/catalog/updates", { signal: AbortSignal.timeout(10_000) }),
  checkForUpdates: () =>
    request<UpdateCheckRecord>("/v1/catalog/updates/check", {
      method: "POST", signal: AbortSignal.timeout(10_000),
    }),
  applyUpdate: (revision: number, sha256: string) =>
    request<UpdateCheckRecord>("/v1/catalog/updates/apply", {
      method: "POST", body: JSON.stringify({ revision, sha256 }), signal: AbortSignal.timeout(10_000),
    }),
  listConfigurations: () =>
    request<{ configurations: readonly ConfigurationInventoryItem[] }>("/v1/configurations", {
      signal: AbortSignal.timeout(10_000),
    }),
  listInstallations: () =>
    request<{ installations: readonly InstallationSummary[] }>("/v1/installations"),
  getInstallation: (installationId: string) =>
    request<InstallationDetail>(`/v1/installations/${encodeURIComponent(installationId)}`, {
      signal: AbortSignal.timeout(10_000),
    }),
  getEditionUpgradeReadiness: (installationId: string) =>
    request<EditionUpgradeReadiness>(
      `/v1/installations/${encodeURIComponent(installationId)}/edition-upgrade`,
      { signal: AbortSignal.timeout(10_000) },
    ),
  approveEditionUpgrade: (installationId: string, body: EditionUpgradeRequest) =>
    request<EditionUpgradeResponse>(
      `/v1/installations/${encodeURIComponent(installationId)}/edition-upgrade`,
      {
        method: "POST",
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(10_000),
      },
    ),
  stageEntitlementHandoff: (
    installationId: string,
    body: {
      carrier_b64: string;
      tier?: string;
      expires_at?: string;
      rotation_receipt?: EntitlementRotationReceipt;
    },
  ) =>
    request<Record<string, unknown>>(
      `/v1/installations/${encodeURIComponent(installationId)}/entitlement-handoff`,
      {
        method: "POST",
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(10_000),
      },
    ),
  getExecutionSettings: (installationId: string) =>
    request<ExecutionSettings>(
      `/v1/installations/${encodeURIComponent(installationId)}/execution-settings`,
      { signal: AbortSignal.timeout(10_000) },
    ),
  updateExecutionSettings: (installationId: string, body: ExecutionSettingsRequest) =>
    request<{ changed: boolean; settings_digest: string }>(
      `/v1/installations/${encodeURIComponent(installationId)}/execution-settings`,
      {
        method: "POST", body: JSON.stringify(body), signal: AbortSignal.timeout(10_000),
      },
    ),
  setUpgradePolicy: (installationId: string, settingsDigest: string, policy: UpgradePolicy) =>
    request<{ changed: boolean; settings_digest: string }>(
      `/v1/installations/${encodeURIComponent(installationId)}/execution-settings`,
      {
        method: "POST",
        body: JSON.stringify({
          expected_settings_digest: settingsDigest, confirmation: installationId, upgrade_policy: policy,
        }),
        signal: AbortSignal.timeout(10_000),
      },
    ),
  approveUpgrade: (installationId: string, releaseId: string) =>
    request<{ outcome: string; plan_id: string | null }>(
      `/v1/installations/${encodeURIComponent(installationId)}/approve-upgrade`,
      {
        method: "POST",
        body: JSON.stringify({ target_release_id: releaseId, confirmation: releaseId }),
        signal: AbortSignal.timeout(10_000),
      },
    ),
  bindApplication: (installationId: string, body: ApplicationBindingRequest) =>
    request<{ changed: boolean; settings_digest: string }>(
      `/v1/installations/${encodeURIComponent(installationId)}/application-binding`,
      { method: "POST", body: JSON.stringify(body), signal: AbortSignal.timeout(10_000) },
    ),
  rotateInstallationKey: (installationId: string, body: RotateInstallationKeyRequest) =>
    request<RotateInstallationKeyResponse>(
      `/v1/installations/${encodeURIComponent(installationId)}/rotate-key`,
      { method: "POST", body: JSON.stringify(body), signal: AbortSignal.timeout(10_000) },
    ),
  decommissionInstallation: (installationId: string, body: DecommissionInstallationRequest) =>
    request<DecommissionInstallationResponse>(
      `/v1/installations/${encodeURIComponent(installationId)}/decommission`,
      { method: "POST", body: JSON.stringify(body), signal: AbortSignal.timeout(10_000) },
    ),
  getPlan: (installationId: string, planId: string) =>
    request<PlanDetail>(
      `/v1/installations/${encodeURIComponent(installationId)}/plans/${encodeURIComponent(planId)}`,
    ),
  listPendingEnrollments: () =>
    request<{ enrollments: readonly PendingEnrollment[] }>("/v1/enrollments/pending"),
  getPendingEnrollment: (installationId: string) =>
    request<PendingEnrollment>(`/v1/enrollments/pending/${encodeURIComponent(installationId)}`),
  approveEnrollment: (
    installationId: string, approver: string, installationKeyId: string, upgradePolicy: "auto" | "manual",
  ) =>
    request<{ enrolled: string }>(
      `/v1/installations/${encodeURIComponent(installationId)}/enrollment/approve`,
      {
        method: "POST",
        body: JSON.stringify({ approver, installation_key_id: installationKeyId, upgrade_policy: upgradePolicy }),
      },
    ),
  rejectEnrollment: (installationId: string, approver: string, reason: string) =>
    request<{ rejected: string }>(
      `/v1/installations/${encodeURIComponent(installationId)}/enrollment/reject`,
      { method: "POST", body: JSON.stringify({ approver, reason }) },
    ),
  listAudit: (installationId = "", limit = 50) => {
    const params = new URLSearchParams({ limit: String(limit) });
    if (installationId.trim()) params.set("installation_id", installationId.trim());
    return request<AuditListResponse>(`/v1/audit?${params}`, {
      signal: AbortSignal.timeout(10_000),
    });
  },
  addSuppression: (installationId: string, body: SuppressionCommandPayload) =>
    request<{ suppressed: string; scope: string; ends_at: string }>(
      `/v1/installations/${encodeURIComponent(installationId)}/suppressions`,
      {
        method: "POST",
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(10_000),
      },
    ),
  liftSuppression: (installationId: string, body: LiftSuppressionPayload) =>
    request<{ lifted: string; scope: string }>(
      `/v1/installations/${encodeURIComponent(installationId)}/suppressions/lift`,
      {
        method: "POST",
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(10_000),
      },
    ),
  listCommands: (installationId = "") => {
    const query = installationId.trim()
      ? `?installation_id=${encodeURIComponent(installationId.trim())}`
      : "";
    return request<{ commands: readonly LifecycleCommandItem[] }>(`/v1/commands${query}`, {
      signal: AbortSignal.timeout(10_000),
    });
  },
  issueCommand: (installationId: string, body: IssueLifecycleCommandPayload) =>
    request<LifecycleCommandItem>(
      `/v1/installations/${encodeURIComponent(installationId)}/commands`,
      {
        method: "POST",
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(10_000),
      },
    ),
  listConfirmations: () =>
    request<{ confirmations: readonly DestructiveConfirmationItem[] }>("/v1/confirmations", {
      signal: AbortSignal.timeout(10_000),
    }),
  decideConfirmation: (
    installationId: string,
    planId: string,
    body: DecideConfirmationPayload,
  ) =>
    request<DestructiveConfirmationItem>(
      `/v1/installations/${encodeURIComponent(installationId)}/plans/${encodeURIComponent(planId)}/confirmations/decision`,
      {
        method: "POST",
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(10_000),
      },
    ),
  listBundleImports: () =>
    request<BundleImportListResponse>("/v1/bundle-imports", {
      signal: AbortSignal.timeout(10_000),
    }),
  importBundle: (body: BundleImportPayload) =>
    request<BundleImportRecord>("/v1/bundle-imports", {
      method: "POST",
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(10_000),
    }),
  listAzureInstallations: () =>
    request<AzureDirectInstallationsResponse>("/v1/azure-installations", {
      signal: AbortSignal.timeout(10_000),
    }),
  discoverAzureInstallations: (body?: { resource_group?: string; subscription_id?: string }) =>
    request<AzureDiscoverResponse>("/v1/azure-installations/discover", {
      method: "POST",
      body: JSON.stringify(body ?? {}),
      signal: AbortSignal.timeout(55_000),
    }),
  getAzureInstallationResources: (subscriptionId: string, resourceGroup: string) =>
    request<AzureInstallationResources>(
      `/v1/azure-installations/resources?${new URLSearchParams({ subscription_id: subscriptionId, resource_group: resourceGroup })}`,
      { signal: AbortSignal.timeout(100_000) },
    ),
  startAzureDirectUpdate: (body: AzureDirectUpdateRequest) =>
    request<AzureDirectUpdateJob>(
      body.dry_run && !body.check_database && !body.check_pull && !body.go_back && (body.restore_drill ?? "plan") === "plan" ? "/v1/azure-installations/update/dry-run" : "/v1/azure-installations/update",
      {
        method: "POST",
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(15_000),
      },
    ),
  getAzureDirectUpdateStatus: () =>
    request<{
      remote_mode: boolean;
      local_execute_enabled: boolean;
      job: AzureDirectUpdateJob | null;
      last_run?: AzureUpdateLastRun | null;
      return_points?: readonly AzureReturnPoint[];
      drill_leftovers?: readonly AzureRestoreDrillLeftover[];
      server_time?: string;
    }>("/v1/azure-installations/update/status", {
      signal: AbortSignal.timeout(10_000),
    }),
  abortAzureDirectUpdate: () =>
    request<{ aborted: boolean }>("/v1/azure-installations/update/abort", {
      method: "POST",
      body: JSON.stringify({}),
      signal: AbortSignal.timeout(10_000),
    }),
};
