---
title: Mandatory 35-Control Security Monitoring
---
# Mandatory 35-Control Security Monitoring

This document specifies FDAI's mandatory 35-control Azure security monitoring baseline across
real-time Activity Log alerts, periodic execution and drift queries, and extended identity,
network, cost, and Defender for Cloud controls. All controls run deterministic-first (T0),
stay customer-agnostic, and route state changes through FDAI RiskGate with Human approval or
explicit standing authorization.

> **Scope:** Azure is the implemented target. All allowlists (CI/CD service principals,
> approved subscriptions, regions, AOAI models, capacity ceilings, egress domains/CIDRs,
> break-glass accounts, and Teams/SMS receivers) are supplied externally via configuration or
> Terraform variables and never committed to this repository.

## Design at a glance

Azure native Activity Log Alerts provide sub-2-minute push alerting for unconditional
high-risk operations (including slot operations, VM Extensions/VMSS/Arc, and defense-evasion
deletes), while Log Analytics Scheduled Query Rules and FDAI's Pure-Rust
`subscription_security_shield::mandatory_monitoring` engine enforce stateful context
(allowed callers, KST off-hours `00:00-06:00`, 10-minute rolling repetition, repeated
`Failed`/`Denied` reconnaissance, first-seen IP novelty, 1-hop and 2-hop prior RBAC
correlation, 14-day same-hour 15-minute normalized dynamic baselines with zero-baseline
floors, telemetry-silence `abstained` healthchecks, and anti-over-alerting deduplication).
Every control maps 1:1 to the SSOT catalog at
[`rule-catalog/subscription-security/mandatory-35-controls.json`](../../../rule-catalog/subscription-security/mandatory-35-controls.json)
and is wired into root [`infra/main.tf`](../../../infra/main.tf) behind the opt-in
`enable_mandatory_35_monitoring` toggle.

```mermaid
flowchart LR
    AL["Azure Activity Log (21 controls / 56 ops)"] --> ALA["Activity Log Alerts (IaC / Policy DINE)"]
    LA["Log Analytics + Metrics + ARG"] --> SQR["Scheduled Queries v2 + Dynamic Metric Alerts"]
    ALA -->|"Unconditional High"| AG_CRIT["Action Group: Teams + SMS + Webhook"]
    ALA -->|"Contextual High/Medium"| WH["FDAI Common Alert Schema Webhook + Enricher"]
    SQR --> OBS["FDAI Core Control Plane Observer (3-Lane + PG Store)"]
    WH --> OBS
    OBS --> ENG["Pure-Rust Mandatory 35 Engine + Dedup (T0)"]
    ENG --> GATE["Finding -> RiskGate (Shadow / Human Approval / A3-E)"]
    GATE --> AG_CRIT
    GATE --> RUN["EX-06 Governed Cost Containment Runbook"]
```

## Control families (35 mandatory controls)

### Section 1: Subscription Activity Log alerts (`fdai.mon.al-01` .. `al-21`)

Provisioned per subscription via
[`infra/modules/security/mandatory-activity-log-alerts/`](../../../infra/modules/security/mandatory-activity-log-alerts/main.tf)
and backed by the subscription Activity Log plus resource diagnostic settings
(App Service, App Service Slots, Key Vault, Cognitive Services/AOAI) `DeployIfNotExists` policy initiative and
`Audit`/`Deny` enforcement toggle in
[`infra/modules/governance/azure-policy/main.tf`](../../../infra/modules/governance/azure-policy/main.tf).

- **Unconditional High (direct Teams + SMS + FDAI Webhook):** `#7` VM `runCommand/action`,
  VM Extensions (`extensions/write`), and VMSS `runCommand/action`; `#12`
  `elevateAccess/action`; `#14` monitoring/diagnostic deletes (`diagnosticSettings/delete`,
  `activityLogAlerts/delete`, `scheduledQueryRules/delete`, `actionGroups/delete`); `#15`
  `policyAssignments/delete` and `policyExemptions/write`; `#17` Defender `pricings/write`
  (`Free`); and `#18` App Service & slot `basicPublishingCredentialsPolicies/write`
  (`allow=true`).
- **Contextual High (FDAI webhook filter before SMS, opt-in direct SMS toggle):** `#1`
  `sites` and `sites/slots` `publishxml`; `#2` `sites` and `sites/slots`
  `listpublishingcredentials`; `#4` Function & slot `host/listkeys` and `host/default/listkeys`;
  `#6` `roleAssignments/write` (Owner, Contributor, User Access Administrator, RBAC
  Administrator, Key Vault Administrator, AOAI Contributor, Website Contributor, Storage Key
  Operator, custom privileged roles, or outside KST business-hour allowlist); `#8`
  AOAI/Cognitive creation (unapproved subscription/region); `#10` inbound NSG rules and full
  NSG overwrites (singular and plural prefixes, `/8` or wider CIDRs), SQL/PostgreSQL/MySQL
  wide internet firewall rules (e.g. `0.0.0.1-255.255.255.254`), new Public IP writes, and
  PaaS `publicNetworkAccess=Enabled` / `networkAcls.defaultAction=Allow`; `#14` alert/diagnostic
  `write` tampering (filtering benign CI/CD reconciles); `#19` AOAI `listKeys`/`regenerateKey`;
  and `#20` unapproved AOAI model/capacity deployment.
- **Medium (Teams + FDAI Webhook):** `#3` `sites` and `sites/slots` `config/list` and
  `appsettings/list` (exempting allowlisted security observers from known IPs); `#5` `sites`
  and `sites/slots` `start/action` (ARG-enriched Stopped state or `00:00-06:00 KST`); `#9` new
  App Service/`restore-*` slot; `#11` VM & Azure Arc `runCommands/write`; `#13`
  `roleDefinitions/write`; `#16` `locks/delete`; `#21` Storage `listKeys`, `listAccountSas`,
  `listServiceSas`, `regenerateKey`, and `allowSharedKeyAccess=true`; plus repeated
  `Failed`/`Denied` reconnaissance attempts (`>= 3` within 10 minutes).

### Section 2: Periodic execution and queries (`fdai.mon.pq-01` .. `pq-03`)

Implemented across
[`infra/modules/observability/mandatory-scheduled-queries/main.tf`](../../../infra/modules/observability/mandatory-scheduled-queries/main.tf)
and the strictly read-only (`execution_authority = false`) observer in
[`services_rs/core-control-plane/src/mandatory_monitoring_observer/`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/mod.rs)
with 3-lane scheduling (`5m` / `15m` / `7d`), Azure Monitor Common Alert Schema webhook
ingestion (`/api/v1/mandatory-monitoring/webhook/azure-alert`), telemetry silence health
endpoint (`/api/v1/mandatory-monitoring/health`), and PostgreSQL snapshot/baseline durability.

- **PQ-01 (Stopped app traffic/CPU and off-hours 3x or floor spike):** Combines 90-day
  `AzureActivity` stop state with ARG-backed long-stopped App Service inventories and
  evaluates both `AppServiceHTTPLogs` and `AzureMetrics` (`Requests`, `CpuTime`). Off-hours
  `00:00-06:00 KST` compares 15-minute normalized buckets (`bin(KstTime, 15m)`) against the
  trailing 14-day same-hour 15-minute average with both zero-baseline absolute floors
  (`10 MiB` BytesSent, `30s` CpuTime, `20` AppConnections) and micro-noise floors (`1 KiB`,
  `1s`, `5` connections) to eliminate both zero-baseline false negatives and tiny-jitter
  false positives.
- **PQ-02 (Configuration and network drift):** Diffs persisted consecutive Azure Resource
  Graph (ARG) snapshots for `restore-*` or unapproved slots, newly added
  `Microsoft.Web/serverFarms` subnet delegations, SCM/FTP Basic Auth `false -> true`,
  inbound NSG / SQL / PostgreSQL / MySQL internet-open rules, new Public IPs, and PaaS
  `publicNetworkAccess=Enabled`. Elevates priority to High for non-CI/CD callers.
- **PQ-03 (Non-CI deployment, weekly drift, optional Kudu probe):** Detects non-CI
  `AppServiceAuditLogs` (`OneDeploy`/`ZipDeploy`/`Kudu`/`FTP`/`WebDeploy`) and ARM
  extension/sourcecontrol writes (`pq-03a`), collects weekly `WEBSITE_RUN_FROM_PACKAGE != 1`
  compliance via Read-Only ARM `POST .../config/appsettings/list` (discarding all secret values
  immediately, since ARG strips `appSettings`), and provides an opt-in
  (`enable_kudu_artifact_probe = false` by default) OS-aware (Linux & Windows) read-only Kudu
  metadata probe checking `.py`/`.ps1`/`.sh` files, `^i[0-9a-z]{5}\b` (with benign web-word
  FP guards and optional case-insensitivity), unapproved WebJobs, exact-basename
  `python`/`bash`/`sh`/`powershell`/`curl`/`wget`/`nc`/`ncat`/`socat` processes, and new
  trace files on Stopped apps using HTTPS `.scm.azurewebsites.net` + Entra Bearer only.

### Section 3: Identity, network, cost, and Defender controls (`fdai.mon.ex-01` .. `ex-11`)

- **Identity (`ex-01`, `ex-02`, `ex-07`, `ex-08`):** Combines `SigninLogs`,
  `AADNonInteractiveUserSignInLogs` (with elevated IP threshold to prevent mobile dual-stack
  FPs), and active `AADUserRiskEvents` (excluding `dismissed`/`remediated` FPs and benign
  MFA/device prompt codes); alerts on single-factor sign-ins without MFA (excluding benign
  OS broker apps), emergency Break-Glass logins, and Conditional Access policy tamper/deletion;
  tracks Service Principal credentials, OIDC Federated Identity Credentials, owners, delegated
  grants, and app role assignments (excluding overly broad metadata updates); and monitors
  both `AADServicePrincipalSignInLogs` and `AADManagedIdentitySignInLogs` against 14-day
  baselines plus warmup external-IPv4 SP detection.
- **Secrets and AI (`ex-03`, `ex-09`, `ex-10`):** Correlates `listKeys`/SAS/regenerateKey
  lookups with 10-minute repetition, 14-day new caller IPs, and both 1-hop (caller) and
  2-hop (`target_principal_id` / `caller_object_id`) prior `roleAssignments/write` within
  60 minutes; monitors Key Vault `SecretGet`/`SecretList`/`KeySign`/`KeyDecrypt`/`KeyGet`/
  `CertificateGet`/`SecretBackup`/`KeyBackup` with service-caller allowlists; and tracks AOAI
  dynamic `ProcessedPromptTokens`, `GeneratedTokens`, and `AzureOpenAIRequests` alerts plus
  401/429 bursts, new IPs (ignoring masked `0.0.0.0`/`::`), and Private Endpoint caller OIDs.
- **Outbound egress visibility (`ex-04`):** Combines `AZFWApplicationRule`, `AZFWDnsQuery`,
  space-then-pipe parsed `NTANetAnalytics` (`parse_ipv4(DestIp)` + CIDR allowlist), NAT
  Gateway `ByteCount` metrics, and App Service `vnetRouteAllEnabled` audits.
- **Real-time High alerting (`ex-05`):** Dedicated `security_critical` Action Group in
  [`infra/modules/observability/monitoring/main.tf`](../../../infra/modules/observability/monitoring/main.tf)
  delivering Teams Webhook + SMS + FDAI Ingress Webhook notifications.
- **Short-term high-cost containment (`ex-06`):** Combines 5-minute `ProcessedPromptTokens`,
  `GeneratedTokens`, App Service Plan `CpuPercentage`, Log Analytics daily billable `Usage`,
  and subscription budget alerts (auto-defaulting `budget_start_date` to the deployment month
  with `ignore_changes`) in
  [`infra/modules/observability/cost-spike-containment-runbook/`](../../../infra/modules/observability/cost-spike-containment-runbook/main.tf)
  with FDAI's RiskGate evaluator
  ([`cost_containment_runbook.rs`](../../../crates/core/fdai-domain-core/src/subscription_security_shield/mandatory_monitoring/cost_containment_runbook.rs)).
  The PowerShell 7.2 runbook uses built-in `Az.Accounts` `Invoke-AzRestMethod` (zero external
  `Az.Websites`/`Az.CognitiveServices` module dependencies), preserves writable AOAI deployment
  properties (`raiPolicyName`, `versionUpgradeOption`, `dynamicThrottlingEnabled`) while scaling
  to `MinSafeCapacity >= 1` (Azure ARM rejects `Capacity = 0`), supports `stop_app_service`,
  `disable_non_essential_workload`, `disable_aoai_public_access`, and
  `scale_aoai_deployment_to_zero`, supports opt-in least-privilege Custom RBAC
  (`not_actions = ["*/delete"]`), and wires separate Webhook and `DSCAndHybridWorker` Private
  Endpoints with `privatelink.azure-automation.net` Private DNS.
  Alerts never execute destructive changes directly; execution requires Human approval or
  Standing A3-E authorization, distinct approver/executor identities, and all seven FDAI
  safeguards.
- **Defender for Cloud plans (`ex-11`):** Enforces `Arm` (`PerSubscription`),
  `StorageAccounts` (`DefenderForStorageV2`), `KeyVaults`, opt-in cost-reviewed `AppServices`
  and `AI` plans, and opt-in Continuous Export (`azurerm_security_center_automation`) of
  High/Medium alerts into Log Analytics in
  [`infra/modules/security/defender-for-cloud/main.tf`](../../../infra/modules/security/defender-for-cloud/main.tf).

## False-positive, false-negative, and over-alerting controls

- **False-positive (FP) prevention:** 15-minute bucket normalization and minimum signal floors
  on `pq-01b`; inbound-only NSG filtering; `allowed_observer_principals` exemption for weekly
  `pq-03` `appsettings/list` scans; benign CI/CD reconcile filtering on `al-08`, `al-10` PIP,
  and `al-14` write rules; `NTANetAnalytics` `parse_ipv4` token validation; benign OS broker
  and dismissed-risk filtering on `ex-01`/`ex-02`; precise SP audit operations on `ex-07`;
  and masked `0.0.0.0`/`::` Private Endpoint handling on `ex-10`.
- **False-negative (FN) prevention:** Zero-baseline floors on `pq-01b`; stopped-app CPU and
  ARG-backed long-stopped tracking on `pq-01a`; case-insensitive policy map lookups; 6 App
  Service slot ops, 5 defense-evasion families, VM Extensions/VMSS/Arc, Storage SAS/SharedKey,
  SQL IPv4 wide-range CIDR math, NSG plural `sourceAddressPrefixes` and `/8` CIDR checks,
  2-hop `target_principal_id` RBAC correlation, OIDC Federated Identity Credentials, and
  24-hour telemetry-silence `abstained` watchdogs.
- **Over-alerting (noise) prevention:** Stateful `auto_mitigation_enabled = true` on all
  Scheduled Query Rules, dedicated webhook-only Action Group (`fdai_webhook_only`) filtering
  contextual High alerts before Teams/SMS, non-terminal ARM lifecycle (`Started`/`Accepted`)
  deduplication, and deterministic `(control_id, status, target_resource, actor)` consolidation
  within `dedup_window_ms` (default 10 minutes) preserving highest priority and duplicate counts.

Example: `AOAI GeneratedTokens > 250k/15m -> EX-06 Metric Alert -> FDAI RiskGate (verifies A3-E + DeploymentName + 7 safeguards + distinct executor) -> DryRun=false Automation Runbook -> independent readback & two-phase audit`.

## Policy-dependent non-operating visibility and readiness

Zero-input controls never report false-green (`Compliant`): controls without observed telemetry
report `unobserved`, and both Control Plane (`/api/v1/mandatory-monitoring/readiness`,
`/api/v1/mandatory-monitoring/health`) and Console BFF
(`/api/v1/operations/mandatory-monitoring-readiness`, rendered directly in the Operations
`detection-readiness` Console panel) expose `false_healthy_blocked = true` alongside per-control
`operational_state` (`active`, `active_with_caveats`, `warming_up`, `needs_configuration`,
`degraded_telemetry_silence`, `disabled_by_policy`, `unobserved`), `overall_status` (including
`blocked_by_configuration` whenever any `Blocker` advisory is active), and bilingual
`policy_advisories` plus bilingual Azure prerequisites on all 35 controls. When PostgreSQL is
configured (invalid DSNs surface explicitly as `pg_persistence_error` / `degraded_persistence`),
the observer automatically syncs live active table counts and query errors from
`azure_log_observer` (`state_kv` `observation-campaign:source:logs`, never fabricating 24h
silence from 30-minute snapshots) and surfaces `collector_feed_unobserved` whenever the scheduler
is active before periodic bundles arrive. Periodic ARG queries inspect child
`basicPublishingCredentialsPolicies` resources (`ARG_BASIC_AUTH_POLICIES_KQL`) for accurate
SCM/FTP Basic Auth state, `/evaluate` correlates cross-cycle rolling ARM history and enriches
`al-05` Stopped-app state, and webhooks short-circuit `Resolved` alerts while routing Defender
(`Security` -> `ex-11`) and Budget (`Cost Management` -> `ex-06`) notifications. Root Terraform
output `mandatory_35_monitoring_readiness_warnings` surfaces deployment-time gaps directly during
`terraform plan` and `terraform apply`, while `mandatory_monitoring_core_service_config` feeds
all policy allowlists into the standalone HTTP `core-control-plane` service stack
(`infra/services/core-control-plane`, including Key Vault-backed `FDAI_MANDATORY_WEBHOOK_TOKEN`).
Azure Policy DINE covers all 6 targets including App Service deployment slots
(`DineAppServiceSlotDiagnostics`) and dedicated Function App diagnostics
(`DineFunctionAppDiagnostics`, avoiding `BadRequest` on unsupported WebApp categories), and
every DINE `existenceCondition` requires at least one enabled log category
(`Microsoft.Insights/diagnosticSettings/logs[*].enabled == true`) so metrics-only settings do
not bypass security log deployment. Scheduled Query Rules v2 set `skip_query_validation = true`,
guard `mv-apply` against empty-array row drops (`ex-03`, `ex-04`), use
`tostring(column_ifexists(...))` for sparse `AzureDiagnostics` `guid`/string columns, separate
`azure_internal_ip_cidrs` for `ex-08`, apply `query_time_range_override = "P2D"` (Azure Monitor's
48h ceiling) on baseline queries, and add `al-12-elevate-access-audit` over Entra `AuditLogs`
for tenant-root privilege elevation. Defender Continuous Export uses separate `rule_set` blocks
(`High` OR `Medium`), and Azure Monitor Action Group webhooks authenticate via HTTPS
`?code=`/`?token=` or Entra `aad_auth`.

| Policy / environment condition | Affected controls | Runtime effect if unmet | How operators recognize & resolve |
|---|---|---|---|
| `FDAI_MANDATORY_MONITORING_ENABLED=false` or `FDAI_MANDATORY_SCHEDULER_ENABLED=false` | All 35 / periodic lanes | Observer or 3-lane scheduler inactive; only manual `/evaluate` or webhooks ingest data | `/readiness` and `/health` report `disabled_by_policy` or `background_scheduler_disabled_by_policy` |
| `FDAI_MANDATORY_POLICY_PATH` / `FDAI_MANDATORY_POLICY_JSON` unreadable or invalid JSON | All 35 | Falls back to empty default policy | `/readiness` and `/health` report `policy_load_failed` blocker and mark all 35 controls `needs_policy_configuration` |
| `enable_kudu_artifact_probe=false` (Opt-in default) or Private SCM | `pq-03` (3) | New `.py`/`.ps1`/`.sh`, `^i[0-9a-z]{5}\b`, WebJobs, processes, and stopped traces are not scanned | Surfaced as `kudu_artifact_probe_disabled_by_policy` (and `empty_approved_webjobs` when enabled without allowlist); requires Entra Bearer SCM access |
| Missing `Microsoft.Web/sites/config/list/action` RBAC | `pq-03` (2) | Weekly `WEBSITE_RUN_FROM_PACKAGE != 1` audit cannot query ARM `appsettings/list` | Surfaced in `pq-03` external prerequisites; grant read-only custom role and add MI to `allowed_observer_principals` |
| Empty allowlists (`cicd_principals`, `allowed_key_callers`, `allowed_rbac_callers`, `approved_ai_*`, `allowed_egress_*`) | `al-01..21`, `pq-02`, `pq-03`, `ex-03`, `ex-04` | Routine CI/CD or operator calls trigger false positives | `/readiness` marks controls `needs_configuration` and Terraform output lists missing variables |
| Azure Monitor Log Alerts v2 `P2D` (48h) ceiling or empty 14-day baselines | `al-04`, `al-19`, `pq-01`, `ex-03`, `ex-08`, `ex-09`, `ex-10` | Native Azure Monitor KQL alerts compare against a 48h baseline (`P2D` max); full 14-day baselines and >48h stopped-app tracking require FDAI PostgreSQL observer or Microsoft Sentinel (`P14D`) | Surfaced via `prereq_azure_monitor_log_alert_p2d_limit`, `baseline_warmup` advisories, and `warming_up` control state |
| Missing Entra ID P2 license or Tenant-level Entra Diagnostic Settings | `al-12`, `ex-01`, `ex-02`, `ex-07`, `ex-08` | `AADUserRiskEvents`, `SigninLogs`, `AuditLogs` (including tenant-root `elevateAccess`), and SP/MI sign-in tables stay empty (cannot be deployed by subscription Policy) | 24h table silence marks controls `degraded_telemetry_silence`; tenant prerequisites listed in `/readiness` and Terraform outputs |
| Entra Conditional Access MFA policy disabled | `ex-02` | Single-factor logins are detected, not preventively blocked | Listed in `ex-02` external prerequisites |
| Pre-existing resources not remediated by Azure Policy DINE (6 policies) | `pq-01`, `pq-03`, `ex-09`, `ex-10` | DINE attaches diagnostics only to new resources until Remediation Tasks run | DINE MI receives `Monitoring Contributor` + `Log Analytics Contributor`; run one-time Remediation Task per policy (Activity Log, App Service, Slots, Function Apps, Key Vault, AOAI) |
| Azure Firewall diagnostics / VNet Flow Logs (`NTANetAnalytics`) not enabled | `ex-04` | Outbound egress tables empty (`AZFW*`, legacy `AzureDiagnostics`, `NTANetAnalytics`) | 24h table silence watchdog + `prereq_network_egress_telemetry` advisory |
| Defender cost-opt-in plans (`AppServices`, `AI`) or Continuous Export disabled | `ex-11`, `al-17` | Native Defender detections and `SecurityAlert` KQL rule (`ex-11-defender-high-medium-alerts`) stay idle | Surfaced in Terraform `mandatory_35_monitoring_readiness_warnings` and `/readiness` |
| `EX-06` Shadow/DryRun, `enable_mandatory_cost_runbook_rbac=false`, private Automation PE/DNS, or budget lag | `ex-06` | Runbook validates dry-run only until RiskGate approval + Custom RBAC + separate Webhook/`DSCAndHybridWorker` PEs (`privatelink.azure-automation.net`) or Hybrid Worker are enabled; billing lags hours | Surfaced in Terraform outputs and `/readiness`; rely on 5m usage metrics for immediate spikes |
| `mandatory_policy_enforcement_mode = "Audit"` (vs `"Deny"`) | `al-08`, `al-10`, `al-18`, `ex-04` | Non-compliance is recorded in Azure Policy without blocking resource creation (`Deny` on `GuardWebAppVnetRouteAll` also blocks non-VNet-integrated sites) | Surfaced in Terraform outputs; promote to `"Deny"` after audit soak |
| `FDAI_DATABASE_URL` / `FDAI_STATE_STORE_DSN` unset, invalid DSN, or both webhook auth paths unset | `al-05`, `pq-01`, `pq-02`, `al-01..20` | ARG snapshots and baselines reset on restart; invalid PG DSN degrades persistence; if neither `FDAI_MANDATORY_WEBHOOK_TOKEN` nor Entra `OperatorAuthenticator` JWT is configured, webhooks fail with HTTP `503` | Live missing webhook auth escalates to a `Blocker` (`overall_status = blocked_by_configuration`) and elevates affected controls in `/readiness` and Console UI; wire `mandatory_monitoring_core_service_config` into `infra/services/core-control-plane` |
| Azure subscription Activity Log Alert hard quota (100 rules max) | `al-01..21` | Baseline deploys 56 rules; subscriptions with >= 45 pre-existing Activity Log Alerts fail `terraform apply` with `QuotaExceeded` (limit cannot be increased) | Surfaced via `prereq_activity_log_100_rule_quota` in `/readiness` and `mandatory_35_monitoring_readiness_warnings`; verify existing rule count `< 45` before applying |

## Multi-subscription rollout pattern

For multi-subscription Landing Zones, assign the `mandatory_monitoring_baseline` Azure Policy
Initiative at Management Group scope (starting with `mandatory_policy_enforcement_mode = "Audit"`
and promoting to `"Deny"` after soak), deploy `mandatory-activity-log-alerts` per workload
subscription via Terraform workspace/stack iteration pointing at the central security Log
Analytics workspace and FDAI Action Groups, and register target subscriptions in the Hub
Control Plane observer.

## Related docs

| To learn about | Read |
|---|---|
| Core detection loop and Findings contract | [observability-and-detection.md](observability-and-detection.md) |
| Near-real-time Azure ingestion paths | [near-real-time-detection-paths.md](near-real-time-detection-paths.md) |
| Governance rules and exemption tiers | [rule-governance.md](rule-governance.md) |
| FDAI Constitution and seven safeguards | [fdai-constitution.md](../architecture/fdai-constitution.md) |
