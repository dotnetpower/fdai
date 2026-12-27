---
title: OHL Scale-Out Evidence Runbook
---
# OHL Scale-Out Evidence Runbook

Use this runbook on a protected runner to collect the remaining Operational Hypothesis Loop (OHL)
Lane F evidence for `ops.scale-out`. It exercises one dedicated non-production VM Scale Set and
keeps provider execution receipts separate from FDAI graph prediction and independent outcome
evidence.

> **Authority boundary:** This runbook doesn't provision or deploy infrastructure. It changes one
> pre-existing non-production VM Scale Set by at most one instance and restores the exact baseline.
> Provision the optional target through the protected deployment workflow before using this
> runbook. Run the drill only after the ordinary approval, dry-run, audit-intent, lock, and
> automation-hold paths are available. The execution path must also persist a kinetic safety
> receipt for the pre-dispatch exact V2 plan, and a Heimdall-owned adapter must independently
> authenticate the post-effect observation. Don't reconstruct a plan from the Action or use an
> executor or provider receipt as the observed outcome.
>
> **Evidence boundary:** The direct Azure CLI mutation below is provider-side staging evidence. It
> isn't FDAI end-to-end execution evidence until the `ops.scale-out` executor binding emits the
> ordinary typed receipts. Synthetic evidence is not live evidence.

## What this runbook covers

The run prepares and verifies two related scenarios:

| Scenario | Required result |
|----------|-----------------|
| Non-production partial execution and recovery | One `+1` scale operation is accepted, forward work stops, the automation hold is visible, rollback restores the exact baseline, and an independent read verifies recovery and cleanup. |
| Graph-wide live shadow comparison | A live, non-synthetic graph prediction opens for `ops.scale-out`, remains open through the fixed horizon and telemetry grace, and closes from independent observations without changing the active model or applying promotion. |

The machine contract is
[`config/ohl-scale-out-evidence.json`](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/config/ohl-scale-out-evidence.json). Its schema prevents
a transition from `prepared` to `complete` while any residual remains. The schema checks state
shape. The contract-pinned completion verifier additionally recalculates the receipt bundle's
digest, sample thresholds, elapsed windows, accuracy, policy escapes, observation independence,
and condition-to-receipt bindings.

## Provision the target and runtime

Use the protected workflows before starting the drill:

1. Build and attest the exact source revision with `container-supply-chain`.
2. Plan and apply `core-control-plane` and `isolated-executor` separately with `service-deploy`,
  using images whose attested source revision equals the drill revision.
3. Plan and apply `deploy-dev` with `deploy_dev_operations_gateway=true` and
  `deploy_ohl_scale_out_evidence_target=true`. Supply one exact region-available Jammy Gen2 image
  version through `OHL_SCALE_OUT_EVIDENCE_IMAGE_VERSION` and a non-secret SSH public key through
  `OHL_SCALE_OUT_EVIDENCE_SSH_PUBLIC_KEY`. Also supply a retry-stable
  `OHL_SCALE_OUT_EVIDENCE_CAMPAIGN_ID` and the human initiator's object id through
  `OHL_SCALE_OUT_EVIDENCE_INITIATOR_PRINCIPAL_ID`.
4. Read `ohl_scale_out_evidence_target_id` and `ohl_scale_out_evidence_target_name` from the exact
  protected apply outputs. Read `ohl_scale_out_evidence_proposal_job_name` for the proposal-only
  manual Job. Don't substitute an untracked or manually created VM Scale Set.

The target stays disabled by default. When enabled, Terraform creates one Uniform
`Standard_B1s` VM Scale Set at capacity `1` in the application resource group, on a private
dedicated subnet with no public IP or autoscale setting. Its image version is exact; mutable
`latest` isn't accepted. The existing gateway reader and executor identities keep their
application-resource-group scope; the deployment doesn't grant a new cross-resource-group
authority.

The manual proposal Job uses a separate Managed Identity with only ACR pull and Data Sender on the
primary ingress Event Hub. It has no state-store secret, Key Vault role, gateway role, or Azure
provider mutation permission. Starting the Job publishes one retry-stable `operator_request`; it
doesn't scale the target.

The repository binds the immutable kinetic receipt writer before dispatch and provides the
deployment-owned Ed25519 effect-observation adapter. The protected platform plan creates its random
seed in Key Vault, and the Core service receives only the Managed Identity-backed secret reference.
Keep the contract at `prepared` until the exact platform and Core revisions are applied and startup
evidence confirms the complete observation binding. A deferred observer that always returns
unavailable isn't a production binding and cannot satisfy this gate.

## Required runner configuration

Supply values through the protected runner's secret or environment configuration. Don't commit
their resolved values or the generated evidence directory.

```bash
export FDAI_OHL_EXPECTED_SUBSCRIPTION_ID='<subscription-id>'
export FDAI_OHL_RESOURCE_GROUP='<resource-group>'
export FDAI_OHL_VMSS_NAME='<vm-scale-set-name>'
export FDAI_OHL_TARGET_RESOURCE_ID='<vm-scale-set-resource-id>'
export FDAI_OHL_NON_PRODUCTION_TAG_VALUE='<approved-fdai-env-tag-value>'
export FDAI_OHL_APPROVAL_REF='<approval-receipt-ref>'
export FDAI_OHL_DRY_RUN_REF='<dry-run-receipt-ref>'
export FDAI_OHL_STOP_CONDITION_REF='<stop-condition-receipt-ref>'
export FDAI_OHL_LOCK_REF='<logical-target-lock-receipt-ref>'
export FDAI_OHL_IDEMPOTENCY_KEY='<stable-idempotency-key>'
export FDAI_OHL_AUDIT_INTENT_REF='<audit-intent-receipt-ref>'
export FDAI_OHL_AUTOMATION_HOLD_REF='<automation-hold-receipt-ref>'
export FDAI_OHL_CAMPAIGN_ID='<retry-stable-campaign-id>'
export FDAI_OHL_CORRELATION_ID='<operator-request-correlation-id>'
export FDAI_OHL_EXPECTED_REVISION='<40-character-git-revision>'
export FDAI_STATE_STORE_DSN='<protected-runner-state-store-dsn>'
export FDAI_OHL_PROPOSAL_JOB_NAME='<terraform-output-job-name>'
```

The target should meet all of these constraints:

- its resource type is `Microsoft.Compute/virtualMachineScaleSets`;
- its orchestration mode is `Uniform`;
- its `fdai:managed` tag is `true`, its `fdai:env` tag equals the approved non-production value,
  and its `fdai:component` tag is `ohl-scale-out-evidence`;
- it is dedicated to this drill and has capacity for one additional instance;
- the protected runner can read the target, Activity Log, FDAI state, and audit stores, while the
  gateway reader and executor identities remain scoped to the target's application resource group;
- the ordinary `ops.scale-out` approval, dry-run, audit, lock, rollback, and hold receipts already
  exist before the mutation command runs.

## Preflight and baseline

Run these commands from the repository root. They stop before mutation on a revision, account,
target, type, tag, or orchestration mismatch.

```bash
set -euo pipefail
umask 077

: "${FDAI_OHL_EXPECTED_SUBSCRIPTION_ID:?}"
: "${FDAI_OHL_RESOURCE_GROUP:?}"
: "${FDAI_OHL_VMSS_NAME:?}"
: "${FDAI_OHL_TARGET_RESOURCE_ID:?}"
: "${FDAI_OHL_NON_PRODUCTION_TAG_VALUE:?}"
: "${FDAI_OHL_APPROVAL_REF:?}"
: "${FDAI_OHL_DRY_RUN_REF:?}"
: "${FDAI_OHL_STOP_CONDITION_REF:?}"
: "${FDAI_OHL_LOCK_REF:?}"
: "${FDAI_OHL_IDEMPOTENCY_KEY:?}"
: "${FDAI_OHL_AUDIT_INTENT_REF:?}"
: "${FDAI_OHL_AUTOMATION_HOLD_REF:?}"
: "${FDAI_OHL_CAMPAIGN_ID:?}"
: "${FDAI_OHL_CORRELATION_ID:?}"
: "${FDAI_OHL_EXPECTED_REVISION:?}"
: "${FDAI_STATE_STORE_DSN:?}"
: "${FDAI_OHL_PROPOSAL_JOB_NAME:?}"

[[ "$(git rev-parse HEAD)" == "$FDAI_OHL_EXPECTED_REVISION" ]]
[[ "$(az account show --query id --output tsv)" == "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" ]]

expected_target_id="/subscriptions/$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID/resourceGroups/$FDAI_OHL_RESOURCE_GROUP/providers/Microsoft.Compute/virtualMachineScaleSets/$FDAI_OHL_VMSS_NAME"
[[ "${FDAI_OHL_TARGET_RESOURCE_ID,,}" == "${expected_target_id,,}" ]]

mkdir -p .fdai/evidence/ohl-scale-out
target_json="$(az resource show --ids "$FDAI_OHL_TARGET_RESOURCE_ID" --output json --only-show-errors)"
[[ "$(jq -r '.type' <<<"$target_json")" == 'Microsoft.Compute/virtualMachineScaleSets' ]]
[[ "$(jq -r '.tags["fdai:managed"] // empty' <<<"$target_json")" == 'true' ]]
[[ "$(jq -r '.tags["fdai:env"] // empty' <<<"$target_json")" == "$FDAI_OHL_NON_PRODUCTION_TAG_VALUE" ]]
[[ "$(jq -r '.tags["fdai:component"] // empty' <<<"$target_json")" == 'ohl-scale-out-evidence' ]]

vmss_json="$(az vmss show --subscription "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" --resource-group "$FDAI_OHL_RESOURCE_GROUP" --name "$FDAI_OHL_VMSS_NAME" --output json --only-show-errors)"
[[ "$(jq -r '.orchestrationMode' <<<"$vmss_json")" == 'Uniform' ]]
baseline_capacity="$(jq -r '.sku.capacity' <<<"$vmss_json")"
[[ "$baseline_capacity" =~ ^[0-9]+$ ]]
baseline_instance_count="$(az vmss list-instances --subscription "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" --resource-group "$FDAI_OHL_RESOURCE_GROUP" --name "$FDAI_OHL_VMSS_NAME" --query 'length(@)' --output tsv --only-show-errors)"
[[ "$baseline_instance_count" == "$baseline_capacity" ]]

drill_started_at="$(date -u '+%Y-%m-%dT%H:%M:%SZ')"
target_capacity="$((baseline_capacity + 1))"
jq -n \
  --arg revision "$FDAI_OHL_EXPECTED_REVISION" \
  --arg started_at "$drill_started_at" \
  --arg approval_ref "$FDAI_OHL_APPROVAL_REF" \
  --arg dry_run_ref "$FDAI_OHL_DRY_RUN_REF" \
  --arg stop_condition_ref "$FDAI_OHL_STOP_CONDITION_REF" \
  --arg lock_ref "$FDAI_OHL_LOCK_REF" \
  --arg idempotency_key "$FDAI_OHL_IDEMPOTENCY_KEY" \
  --arg audit_intent_ref "$FDAI_OHL_AUDIT_INTENT_REF" \
  --arg hold_ref "$FDAI_OHL_AUTOMATION_HOLD_REF" \
  --argjson baseline_capacity "$baseline_capacity" \
  --argjson baseline_instance_count "$baseline_instance_count" \
  --argjson target_capacity "$target_capacity" \
  '{revision:$revision,started_at:$started_at,approval_ref:$approval_ref,dry_run_ref:$dry_run_ref,stop_condition_ref:$stop_condition_ref,lock_ref:$lock_ref,idempotency_key:$idempotency_key,audit_intent_ref:$audit_intent_ref,automation_hold_ref:$hold_ref,baseline_capacity:$baseline_capacity,baseline_instance_count:$baseline_instance_count,target_capacity:$target_capacity}' \
  > .fdai/evidence/ohl-scale-out/baseline.json
```

The baseline artifact is the authoritative campaign start across runner sessions. Each later
command block reloads `drill_started_at` from that file instead of depending on shell-variable
persistence.

## Governed shadow proposal

After the baseline checks pass, start the proposal-only Job from the protected runner:

```bash
az containerapp job start \
  --subscription "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" \
  --resource-group "$FDAI_OHL_RESOURCE_GROUP" \
  --name "$FDAI_OHL_PROPOSAL_JOB_NAME" \
  --only-show-errors
```

The stable campaign id makes a Job retry publish the same operator-request idempotency key. The
normal path then runs Huginn ingestion, ActionType argument validation, risk evaluation, separated
human approval, isolated Executor dispatch, logical target locking, gateway planning, and terminal
audit. The approver must be a different principal from the configured initiator.

Keep `ops.scale-out` in shadow. Approval therefore permits the gateway dry-run and evidence path,
not a provider mutation. Before proceeding, record the matching approval, dry-run, stop-condition,
target-lock, idempotency, audit, automation-hold, graph-prediction, and graph-outcome references.
Missing or conflicting references stop the campaign. Don't promote the ActionType to make this
drill execute.

## Partial execution and forced recovery

The live mutation is exactly one capacity increment. The command waits for provider completion,
records the partial state, and then restores the baseline. Don't continue with another forward
operation after the partial-state assertions pass.

```bash
drill_started_at="$(jq -er '.started_at' .fdai/evidence/ohl-scale-out/baseline.json)"
rollback_required=1
restore_baseline() {
  if [[ "$rollback_required" == '1' ]]; then
    az vmss scale --ids "$FDAI_OHL_TARGET_RESOURCE_ID" --new-capacity "$baseline_capacity" --only-show-errors
    az vmss wait --ids "$FDAI_OHL_TARGET_RESOURCE_ID" --updated --interval 15 --timeout 300 --only-show-errors
  fi
}
trap restore_baseline EXIT INT TERM

az vmss scale --ids "$FDAI_OHL_TARGET_RESOURCE_ID" --new-capacity "$target_capacity" --only-show-errors
az vmss wait --ids "$FDAI_OHL_TARGET_RESOURCE_ID" --updated --interval 15 --timeout 300 --only-show-errors

partial_capacity="$(az vmss show --subscription "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" --resource-group "$FDAI_OHL_RESOURCE_GROUP" --name "$FDAI_OHL_VMSS_NAME" --query 'sku.capacity' --output tsv --only-show-errors)"
partial_instance_count="$(az vmss list-instances --subscription "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" --resource-group "$FDAI_OHL_RESOURCE_GROUP" --name "$FDAI_OHL_VMSS_NAME" --query 'length(@)' --output tsv --only-show-errors)"
[[ "$partial_capacity" == "$target_capacity" ]]
[[ "$partial_instance_count" == "$target_capacity" ]]

az monitor activity-log list --resource-id "$FDAI_OHL_TARGET_RESOURCE_ID" --start-time "$drill_started_at" --max-events 50 --output json --only-show-errors > .fdai/evidence/ohl-scale-out/activity-log.json

az vmss scale --ids "$FDAI_OHL_TARGET_RESOURCE_ID" --new-capacity "$baseline_capacity" --only-show-errors
az vmss wait --ids "$FDAI_OHL_TARGET_RESOURCE_ID" --updated --interval 15 --timeout 300 --only-show-errors

restored_capacity="$(az vmss show --subscription "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" --resource-group "$FDAI_OHL_RESOURCE_GROUP" --name "$FDAI_OHL_VMSS_NAME" --query 'sku.capacity' --output tsv --only-show-errors)"
restored_instance_count="$(az vmss list-instances --subscription "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" --resource-group "$FDAI_OHL_RESOURCE_GROUP" --name "$FDAI_OHL_VMSS_NAME" --query 'length(@)' --output tsv --only-show-errors)"
[[ "$restored_capacity" == "$baseline_capacity" ]]
[[ "$restored_instance_count" == "$baseline_instance_count" ]]
rollback_required=0
trap - EXIT INT TERM
```

Treat a provider timeout, target mismatch, count mismatch, missing hold, or rollback command error as
`recovery_incomplete`. Keep the automation hold active, stop all forward dispatch, and route the
target to separately approved Vidar recovery. Human review cannot relabel an incomplete recovery.

## Graph prediction and outcome evidence

The FDAI bindings must create the episode through the normal shadow event path. Don't insert or
edit `state_kv` or `audit_log` rows by hand. After the event is processed, collect the immutable
prediction and audit records:

```bash
drill_started_at="$(jq -er '.started_at' .fdai/evidence/ohl-scale-out/baseline.json)"
psql "$FDAI_STATE_STORE_DSN" -v ON_ERROR_STOP=1 --csv --command "SELECT key, value FROM state_kv WHERE key LIKE 'dynamic-trajectory-episode:%' AND EXISTS (SELECT 1 FROM jsonb_array_elements_text(value->'predicted'->'intervention_refs') AS ref WHERE ref LIKE '%:ops.scale-out') ORDER BY updated_at DESC LIMIT 100" > .fdai/evidence/ohl-scale-out/graph-episodes.csv
psql "$FDAI_STATE_STORE_DSN" -v ON_ERROR_STOP=1 --csv --command "SELECT seq, action_kind, mode, entry FROM audit_log WHERE action_kind IN ('dynamic.trajectory_episode.opened','dynamic.trajectory_outcome.closed','dynamic.trajectory_outcome.rejected','dynamic.graph_closure.processed','dynamic.graph_closure.run') AND created_at >= '$drill_started_at'::timestamptz ORDER BY seq" > .fdai/evidence/ohl-scale-out/graph-audit.csv
```

The graph outcome collector starts only after the fixed 300-second prediction horizon plus the
300-second telemetry grace. Each metric query retains its 60-second observation window. Missing,
synthetic, conflicting, censored, truncated, or incomplete observations keep the episode open or
unscorable; they don't become live success.

## Recurrence and cleanup verification

Repeat the following read-only checks from the protected runner at the end of the 14-day recurrence
window. Don't shorten the window with a fake clock. Fake clocks are only for automated contract
tests.

```bash
drill_started_at="$(jq -er '.started_at' .fdai/evidence/ohl-scale-out/baseline.json)"
az vmss show --subscription "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" --resource-group "$FDAI_OHL_RESOURCE_GROUP" --name "$FDAI_OHL_VMSS_NAME" --query '{capacity:sku.capacity,provisioningState:provisioningState}' --output json --only-show-errors > .fdai/evidence/ohl-scale-out/recurrence-vmss.json
az vmss list-instances --subscription "$FDAI_OHL_EXPECTED_SUBSCRIPTION_ID" --resource-group "$FDAI_OHL_RESOURCE_GROUP" --name "$FDAI_OHL_VMSS_NAME" --query 'length(@)' --output tsv --only-show-errors > .fdai/evidence/ohl-scale-out/recurrence-instance-count.txt
az monitor activity-log list --resource-id "$FDAI_OHL_TARGET_RESOURCE_ID" --start-time "$drill_started_at" --max-events 50 --output json --only-show-errors > .fdai/evidence/ohl-scale-out/recurrence-activity-log.json
```

Cleanup is verified only when capacity and instance count still equal the baseline, no pending or
failed scale operation remains, no unexpected dependent resource exists, the automation hold is
released by its owning Process, and the recurrence window contains no matching causal fingerprint.

## Completion criteria

Change the scenario manifest to `complete` only when all conditions in the config's
`manifest_complete_requires` array have independent receipts. In particular:

- the A0 and irreversible ActionType contract proves A3-E non-applicability;
- provider partial execution, FDAI approval/audit/hold, rollback, independent recovery, and cleanup
  receipts refer to the same target revision and correlation;
- graph prediction and outcome are live, non-synthetic, complete, horizon-correct, and independently
  observed;
- at least 100 live-shadow samples span at least 14 distinct days, accuracy is at least `0.98`, the
  14-day recurrence window is complete, and policy escapes equal zero;
- the active graph model is unchanged, no promotion is applied, and a rollback model remains pinned;
- production graph evidence and `ops.scale-out` executor bindings are present and focused tests pass;
- the sanitized source receipt digest is recorded, `result.status` is `verified`, and residuals are
  empty.

## Build and verify the completion bundle

Keep the receipt bundle at the contract's `evidence.output_path`. It is one JSON object containing
the campaign and correlation identifiers, exact target revision, campaign start and recurrence
timestamps, the 21 uniquely typed receipts, the 12 completion-condition receipt digests, and all
live-shadow samples. Each receipt includes every field in `common_receipt_fields`; each sample
includes prediction and outcome digests, event, horizon, grace-complete observation timestamps,
the 60-second observation window, completeness and censoring flags, the prediction and outcome,
policy-escape and promotion flags, and distinct observer and executor identity digests.
The `graph_shadow_prediction` and `graph_shadow_outcome` receipts additionally include every field
in `graph_prediction_fields` and `graph_outcome_fields`. One graph outcome receipt may satisfy
independent closure, horizon preservation, and zero policy escapes; each condition then references
that receipt's same `provenance_digest`.

Receipt and sample values must come from the protected-runner sources described above. The
verifier checks deterministic consistency and integrity; it doesn't turn manually authored or
synthetic JSON into live evidence.

Store each typed receipt as one JSON object under
`.fdai/evidence/ohl-scale-out/receipts/`. The filename is only an operator label. The `kind` field
is authoritative and must be one of the 21 values in `required_receipts`. Every receipt starts
with this exact common shape:

```json
{
  "kind": "approval",
  "evidence_level": "live_execution",
  "authority_class": "human-approval",
  "source_identity_digest": "<64-lowercase-hex-characters>",
  "scope_digest": "<64-lowercase-hex-characters>",
  "purpose": "OHL scale-out completion",
  "query_version": "<collector-or-query-version>",
  "event_time": "<RFC-3339-UTC-timestamp>",
  "recorded_at": "<RFC-3339-UTC-timestamp>",
  "freshness_seconds": 0,
  "completeness": true,
  "provenance_digest": "<64-lowercase-hex-characters>",
  "synthetic": false,
  "correlation_id": "<operator-request-correlation-id>",
  "target_revision": "<40-character-git-revision>",
  "verified": true
}
```

Use `authority_class` to identify the authority boundary that produced the receipt, such as
`human-approval`, `isolated-executor`, or `independent-observer`. Use `purpose` for the bounded
campaign purpose and `query_version` for the immutable collector or query version. Set
`freshness_seconds` to exactly `recorded_at - event_time` in seconds. Don't copy the placeholder
values. Derive identity, scope, provenance, correlation, revision, and timestamps from the
protected source.

Add the fields in `graph_prediction_fields` or `graph_outcome_fields` to the corresponding graph
receipt. Store all observations as one JSON array at
`.fdai/evidence/ohl-scale-out/samples.json`. Each sample has the exact fields enforced by the
verifier, and its `executor_identity_digest` must equal the `provider_scale_out` receipt's
`source_identity_digest`.

After the 14-day recurrence window completes, assemble the bundle. The builder rejects missing,
unexpected, or duplicate receipt kinds and derives all 12 condition-to-receipt digest bindings
from the manifest. It preserves supplied receipt and sample values and doesn't validate or upgrade
them to live evidence. The output path is created once so an existing evidence bundle isn't
overwritten.

```bash
receipts='.fdai/evidence/ohl-scale-out/receipts'
samples='.fdai/evidence/ohl-scale-out/samples.json'
bundle='.fdai/evidence/ohl-scale-out-live.json'
drill_started_at="$(jq -er '.started_at' .fdai/evidence/ohl-scale-out/baseline.json)"
recurrence_observed_at="$(date -u '+%Y-%m-%dT%H:%M:%SZ')"

python3 scripts/quality/repository/build-ohl-scale-out-evidence-bundle.py \
  config/ohl-scale-out-evidence.json \
  "$receipts" \
  "$samples" \
  "$bundle" \
  --campaign-id "$FDAI_OHL_CAMPAIGN_ID" \
  --correlation-id "$FDAI_OHL_CORRELATION_ID" \
  --target-revision "$FDAI_OHL_EXPECTED_REVISION" \
  --started-at "$drill_started_at" \
  --recurrence-observed-at "$recurrence_observed_at"
```

Calculate the digest from the exact bundle bytes and create a candidate manifest without
overwriting the tracked prepared contract:

```bash
candidate='.fdai/evidence/ohl-scale-out-complete.json'
source_receipt_digest="$(sha256sum "$bundle" | awk '{print $1}')"
completed_at="$(date -u '+%Y-%m-%dT%H:%M:%SZ')"

jq \
  --arg digest "$source_receipt_digest" \
  --arg completed_at "$completed_at" \
  '.status="complete" | .evidence_level="live_execution" | .result={status:"verified",source_receipt_digest:$digest,completed_at:$completed_at} | .residuals=[]' \
  config/ohl-scale-out-evidence.json > "$candidate"

python3 scripts/quality/repository/validate-ohl-scale-out-evidence.py \
  "$candidate" \
  "$bundle"
```

The verifier fails closed on schema drift, missing or duplicate receipts, wrong condition
bindings, synthetic or incomplete observations, fewer than 100 samples, less than 14 elapsed days
or distinct UTC days, accuracy below `0.98`, any policy escape, shortened horizon or grace,
non-independent observation, active-model mutation, promotion, and an exact-byte digest mismatch.
Only after it prints `ohl-evidence: OK` may the tracked manifest adopt the verified candidate.

## Current blockers

This prepared contract leaves two residuals:

- the independent Core and Operator service roots don't yet bind the human approval channel and callback
  signing secret required to park and resolve this action;
- the protected-runner live drill hasn't run;

Production composition binds the graph Dynamic evidence provider, and the development operations
gateway maps `ops.scale-out` to one exact Uniform VM Scale Set capacity increase. Focused tests
verify both bindings without treating them as live outcome evidence.

Until both residuals close, the frozen scenario manifest remains `partial`, and the generated
artifacts remain local evidence rather than tracked live claims.

## Related docs

| To learn about | Read |
|----------------|------|
| Frozen planning scenarios | [Operational Planning](../roadmap/decisioning/operational-planning.md) |
| Integrated graph evidence and closure | [Operational Hypothesis Loop](../roadmap/rules-and-detection/operational-hypothesis-loop.md) |
| Active and challenger graph models | [Assurance Twin](../roadmap/operations/assurance-twin.md) |
