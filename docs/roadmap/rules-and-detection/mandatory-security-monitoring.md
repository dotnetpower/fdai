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
> approved subscriptions, regions, AOAI models, capacity ceilings, egress domains, and
> Teams/SMS receivers) are supplied externally via configuration or Terraform variables and
> never committed to this repository.

## Design at a glance

Azure native Activity Log Alerts provide sub-2-minute push alerting for unconditional
high-risk operations, while Log Analytics Scheduled Query Rules and FDAI's Pure-Rust
`subscription_security_shield::mandatory_monitoring` engine enforce stateful context
(allowed callers, KST off-hours `00:00-06:00`, 10-minute rolling repetition, first-seen IP
novelty, prior RBAC correlation, and 14-day same-hour dynamic baselines). Every control maps
1:1 to the SSOT catalog at
[`rule-catalog/subscription-security/mandatory-35-controls.json`](../../../rule-catalog/subscription-security/mandatory-35-controls.json).

```mermaid
flowchart LR
    AL["Azure Activity Log (21 ops)"] --> ALA["Activity Log Alerts (IaC / Policy DINE)"]
    LA["Log Analytics + Metrics + ARG"] --> SQR["Scheduled Queries v2 + Dynamic Alerts"]
    ALA -->|"Unconditional High (6)"| AG_CRIT["Action Group: Teams + SMS + Webhook"]
    ALA -->|"Contextual High/Medium"| OBS["FDAI Core Control Plane Observer"]
    SQR --> OBS
    OBS --> ENG["Pure-Rust Mandatory 35 Engine (T0)"]
    ENG --> GATE["Finding -> RiskGate (Shadow / Human Approval / A3-E)"]
    GATE --> AG_CRIT
    GATE --> RUN["EX-06 Governed Cost Containment Runbook"]
```

## Control families (35 mandatory controls)

### Section 1: Subscription Activity Log alerts (`fdai.mon.al-01` .. `al-21`)

Provisioned per subscription via
[`infra/modules/security/mandatory-activity-log-alerts/`](../../../infra/modules/security/mandatory-activity-log-alerts/main.tf)
and backed by the subscription Activity Log `DeployIfNotExists` policy initiative in
[`infra/modules/governance/azure-policy/main.tf`](../../../infra/modules/governance/azure-policy/main.tf).

- **Unconditional High (direct Teams + SMS + FDAI Webhook):** `#7` VM `runCommand/action`,
  `#12` `elevateAccess/action`, `#14` `diagnosticSettings/delete`, `#15`
  `policyAssignments/delete`, `#17` Defender `pricings/write` (`Free`), and `#18` App Service
  `basicPublishingCredentialsPolicies/write` (`allow=true`).
- **Contextual High (FDAI filter before SMS, opt-in direct SMS toggle):** `#1` `publishxml`,
  `#2` `listpublishingcredentials`, `#4` Function `host/listkeys`, `#6` `roleAssignments/write`
  (Owner/Contributor or outside KST business-hour allowlist), `#8` AOAI/Cognitive creation
  (unapproved subscription/region), `#10` NSG/SQL firewall internet rules and Public IP write,
  `#19` AOAI `listKeys`/`regenerateKey`, and `#20` unapproved AOAI model/capacity deployment.
- **Medium (Teams + FDAI Webhook):** `#3` `config/list`, `#5` `sites/start` (Stopped app or
  00:00-06:00 KST), `#9` new App Service/`restore-*` slot, `#11` `runCommands/write`, `#13`
  `roleDefinitions/write`, `#16` `locks/delete`, and `#21` Storage `listKeys`.

### Section 2: Periodic execution and queries (`fdai.mon.pq-01` .. `pq-03`)

Implemented across
[`infra/modules/observability/mandatory-scheduled-queries/main.tf`](../../../infra/modules/observability/mandatory-scheduled-queries/main.tf)
and the strictly read-only (`execution_authority = false`) observer in
[`services_rs/core-control-plane/src/mandatory_monitoring_observer/`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/mod.rs).

- **PQ-01 (Stopped app traffic and off-hours 3x spike):** Alerts on `>= 1` HTTP request to any
  Stopped App Service or deployment/staging slot, and on `BytesSent`, `CpuTime`, or
  `AppConnections` during `00:00-06:00 KST` exceeding `3.0x` the trailing 14-day same-hour
  average. Records `abstained` while fewer than 14 baseline days exist.
- **PQ-02 (Configuration and network drift):** Diffs consecutive Azure Resource Graph (ARG)
  snapshots for `restore-*` or unapproved slots, newly added `Microsoft.Web/serverFarms`
  subnet delegations, SCM/FTP Basic Auth `false -> true`, NSG/SQL internet-open rules
  (including SQL `0.0.0.0-255.255.255.255`), and new Public IPs. Elevates priority to High
  when the attributed Activity Log caller is not an approved CI/CD service principal.
- **PQ-03 (Non-CI deployment, weekly drift, optional Kudu probe):** Flags non-CI zip/Kudu/VFS
  deployments, compiles a weekly inventory of apps with `WEBSITE_RUN_FROM_PACKAGE != 1` or
  SCM Basic Auth enabled, and provides an opt-in (`enable_kudu_artifact_probe = false` by
  default) read-only Kudu metadata probe checking new `.py`/`.ps1`/`.sh` files, filenames
  matching `^i[0-9a-z]{5}\b`, unapproved WebJobs, `python`/`bash`/`powershell` processes, and
  new trace files on Stopped apps. Enforces HTTPS `.scm.azurewebsites.net` + Entra Bearer
  token only (never Basic Auth, never file bodies).

### Section 3: Identity, network, cost, and Defender controls (`fdai.mon.ex-01` .. `ex-11`)

- **Identity (`ex-01`, `ex-02`, `ex-07`, `ex-08`):** Entra sign-in anomalies (multi-region,
  multi-IP, fail-then-success, impossible travel), successful single-factor sign-ins without
  MFA, Service Principal credential/owner/consent changes, and Service Principal sign-ins from
  non-baseline IPs (14-day baseline; `abstained` during warmup).
- **Secrets and AI (`ex-03`, `ex-09`, `ex-10`):** Correlated `listKeys` lookups within 10
  minutes or following `roleAssignments/write` within 60 minutes, Key Vault new-caller or mass
  secret reads, and AOAI dynamic token/request spikes, HTTP 401/429 bursts, and new caller IPs.
- **Outbound egress visibility (`ex-04`):** Combines Azure Firewall application/network logs
  (FQDN allowlist enforcement) with VNet Flow Logs / Traffic Analytics (high-volume external
  transfers), supplemented by App Service `vnetRouteAllEnabled` drift audits, DNS Analytics,
  and NAT Gateway metrics.
- **Real-time High alerting (`ex-05`):** Dedicated `security_critical` Action Group in
  [`infra/modules/observability/monitoring/main.tf`](../../../infra/modules/observability/monitoring/main.tf)
  delivering Teams Webhook + SMS + FDAI Ingress Webhook notifications.
- **Short-term high-cost containment (`ex-06`):** Combines 5-minute usage metric alerts and
  budget alerts in
  [`infra/modules/observability/cost-spike-containment-runbook/`](../../../infra/modules/observability/cost-spike-containment-runbook/main.tf)
  with FDAI's RiskGate evaluator
  ([`cost_containment_runbook.rs`](../../../crates/core/fdai-domain-core/src/subscription_security_shield/mandatory_monitoring/cost_containment_runbook.rs)).
  Alerts never execute destructive changes directly; execution requires Human approval or
  Standing A3-E authorization, distinct approver/executor identities, and all seven FDAI
  safeguards (stop condition, tested rollback, blast-radius cap `<= 5`, passed dry-run,
  logical-target lock, stable idempotency key, and two-phase audit).
- **Defender for Cloud plans (`ex-11`):** Enforces `Arm`, `StorageAccounts`, `KeyVaults`, plus
  explicit cost-review opt-in toggles (`enable_defender_appservices_plan`,
  `enable_defender_ai_plan`) in
  [`infra/modules/security/defender-for-cloud/main.tf`](../../../infra/modules/security/defender-for-cloud/main.tf).

Example: `AOAI ProcessedPromptTokens > 500k/15m -> EX-06 Metric Alert -> FDAI RiskGate (verifies A3-E + 7 safeguards + distinct executor) -> DryRun=false Automation Runbook -> independent readback & two-phase audit`.

## Related docs

| To learn about | Read |
|---|---|
| Core detection loop and Findings contract | [observability-and-detection.md](observability-and-detection.md) |
| Near-real-time Azure ingestion paths | [near-real-time-detection-paths.md](near-real-time-detection-paths.md) |
| Governance rules and exemption tiers | [rule-governance.md](rule-governance.md) |
| FDAI Constitution and seven safeguards | [fdai-constitution.md](../architecture/fdai-constitution.md) |
