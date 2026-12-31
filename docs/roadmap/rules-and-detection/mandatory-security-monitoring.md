---
title: Mandatory Security Monitoring
---
# Mandatory Security Monitoring

This document specifies FDAI's mandatory Azure security monitoring baseline, 35 core controls plus
15 extended controls, across
real-time Activity Log alerts, periodic execution and drift queries, and extended identity,
network, cost, and Defender for Cloud controls. All controls run deterministic-first (T0),
stay customer-agnostic, and route state changes through FDAI RiskGate with Human approval or
explicit standing authorization.

> **Scope:** Azure is the implemented target. All allowlists (CI/CD service principals,
> approved subscriptions, regions, AOAI models, capacity ceilings, egress domains/CIDRs,
> break-glass accounts, and Teams/SMS receivers) are supplied by an Owner in the Console, or
> externally via configuration or Terraform variables, and never committed to this repository.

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
[`rule-catalog/subscription-security/mandatory-controls.json`](../../../rule-catalog/subscription-security/mandatory-controls.json)
and is wired into root [`infra/main.tf`](../../../infra/main.tf) behind the opt-in
`enable_mandatory_35_monitoring` toggle.

![Design at a glance. The main stages are Azure Activity Log (32 controls / 114 operations), Activity Log Alerts (IaC / Policy DINE), Log Analytics + Metrics + ARG, Scheduled Queries v2 + Dynamic Metric Alerts, Action Group: Teams + SMS + Webhook, FDAI Common Alert Schema Webhook + Enricher, FDAI Core Control Plane Observer (3-Lane + PG Store), Pure-Rust Mandatory Engine + Dedup (T0), Finding -> RiskGate (Shadow / Human Approval / A3-E), EX-06 Governed Cost Containment Runbook.](../../diagrams/generated/fdai-roadmap-rules-and-detection-mandatory-security-monitoring-01.en.svg)

## Control families (35 core + 15 extended controls)

### Section 1: Subscription Activity Log alerts (`fdai.mon.al-01` .. `al-21`)

Provisioned per subscription via
[`infra/modules/security/mandatory-activity-log-alerts/`](../../../infra/modules/security/mandatory-activity-log-alerts/main.tf)
and backed by the subscription Activity Log plus resource diagnostic settings
(App Service, App Service Slots, Key Vault, Cognitive Services/AOAI) `DeployIfNotExists` policy initiative and
`Audit`/`Deny` enforcement toggle in
[`infra/modules/governance/azure-policy/main.tf`](../../../infra/modules/governance/azure-policy/main.tf).

- **Unconditional High (direct Teams + SMS + FDAI Webhook):** `#7` VM `runCommand/action`,
  VMSS `runCommand/action`, and VM, VMSS, and Azure Arc extensions (`extensions/write`); `#12`
  `elevateAccess/action`; `#14` monitoring/diagnostic deletes (`diagnosticSettings/delete`,
  `activityLogAlerts/delete`, `scheduledQueryRules/delete`, `metricAlerts/delete`,
  `actionGroups/delete`, and alert processing rules, `actionRules/delete`); `#15`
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
  NSG overwrites (singular and plural prefixes, `/8` or wider CIDRs), SQL/PostgreSQL/MySQL/Redis
  wide internet firewall rules (e.g. `0.0.0.1-255.255.255.254`), new Public IP writes, and
  PaaS `publicNetworkAccess=Enabled` / `networkAcls.defaultAction=Allow`; `#14` alert/diagnostic
  `write` tampering (filtering benign CI/CD reconciles, except alert processing rules, which can
  mute alerts while enabled); `#15` `policyAssignments/write` (High for `DoNotEnforce` or any other
  non-`Default` mode, Medium for a non-CI/CD caller that keeps `Default` or sends no mode, abstained
  for CI/CD without a mode); `#19` AOAI `listKeys`/`regenerateKey`;
  and `#20` unapproved AOAI model/capacity deployment.
- **Medium (Teams + FDAI Webhook):** `#3` `sites` and `sites/slots` `list` on `config` and on
  `appsettings` (exempting allowlisted security observers from known IPs); `#5` `sites`
  and `sites/slots` `start/action` (ARG-enriched Stopped state or `00:00-06:00 KST`); `#9` new
  App Service/`restore-*` slot; `#11` VM, VMSS instance, & Azure Arc `runCommands/write`; `#13`
  `roleDefinitions/write`; `#16` `locks/delete`; `#21` Storage `listKeys`, `listAccountSas`,
  `listServiceSas`, `regenerateKey`, and `allowSharedKeyAccess=true`; plus repeated
  `Failed`/`Denied` reconnaissance attempts (`>= 3` within 10 minutes).

### Section 2: Periodic execution and queries (`fdai.mon.pq-01` .. `pq-03`)

Implemented across
[`infra/modules/observability/mandatory-scheduled-queries/main.tf`](../../../infra/modules/observability/mandatory-scheduled-queries/main.tf)
and the strictly read-only (`execution_authority = false`) observer in
[`services_rs/core-control-plane/src/mandatory_monitoring_observer/`](../../../services_rs/core-control-plane/src/mandatory_monitoring_observer/mod.rs)
with 3-lane scheduling (`5m` / `15m` / `7d`) plus an opt-in hourly Kudu lane, Azure Monitor Common Alert Schema webhook
ingestion (`/api/v1/mandatory-monitoring/webhook/azure-alert`), telemetry silence health
endpoint (`/api/v1/mandatory-monitoring/health`), and PostgreSQL snapshot/baseline durability.

- **PQ-01 (Stopped app traffic/CPU and off-hours 3x or floor spike):** Combines
  `AzureActivity` stop state (48 hours in the native rule) with ARG-backed inventories of App Service
  apps that stopped earlier, and evaluates both `AppServiceHTTPLogs` and `AzureMetrics` (`Requests`, `CpuTime`). Off-hours
  `00:00-06:00 KST` compares 15-minute normalized buckets (`bin(KstTime, 15m)`) against the
  trailing 14-day same-hour 15-minute average with both zero-baseline absolute floors
  (`10 MiB` BytesSent, `30s` CpuTime, `20` AppConnections) and micro-noise floors (`1 KiB`,
  `500 ms` CpuTime via `off_hours_cpu_time_min_signal_ms`, `5` connections) to eliminate both zero-baseline false negatives and tiny-jitter
  false positives.
- **PQ-02 (Configuration and network drift):** Diffs persisted consecutive Azure Resource
  Graph (ARG) snapshots for `restore-*` or unapproved slots, newly added
  `Microsoft.Web/serverFarms` subnet delegations, SCM/FTP Basic Auth `false -> true`,
  inbound NSG / SQL / PostgreSQL / MySQL / Redis internet-open rules, new Public IPs, and PaaS
  `publicNetworkAccess=Enabled`. An NSG allow rule that an earlier deny rule shuts completely isn't
  open until that deny rule changes. ARG doesn't list database firewall rules, so the observer reads
  them from every server that allows public access. A Redis cache without any rule counts as open. A
  server that doesn't answer keeps its last known rules, and a database that is already open to every
  address at its first read is told once. Native KQL routing is split by caller: `PQ-02` (non-CI/CD
  callers) pages the critical Action Group and `PQ-02b` (CI/CD callers) routes to the medium group.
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
  - *Source of each kind of record.* Interactive sign-ins, sign-ins that apps do for people, service
    principals, managed identities, directory changes, and risk events are decided one by one. A kind
    whose Log Analytics table had rows within a day comes from there. Any other kind is read from
    Microsoft Graph beta; interactive sign-ins fall back to v1.0. v1.0 shows neither the protocol nor
    whether MFA was required, so password spraying is still found, but `ex-01` and `ex-02` stay
    "on hold" instead of "normal". Directory changes and risk events use v1.0, where they are complete.
  - *Reading.* Each kind has its own read position. A cycle reads what is new plus one hour of overlap,
    reads the newest hour first after an outage, and waits 2.1 seconds between Graph requests, because the
    reports allow five every ten seconds. Token refreshes and failed service principal sign-ins are
    filtered out by Graph. Records are judged and dropped; none is stored or put into the ontology.
  - *What cannot be seen is said.* `identity_records_not_readable`, `identity_records_without_protocol`,
    and `identity_records_from_graph` name the kinds, the controls, and the fix. A kind that worked
    within a day and fails now puts its controls on hold; one that never worked is "not connected".
  - *Fewer repeated alerts.* An identity and address make one `ex-08` alert however many resources were
    asked for. During the first 14 days an address is reported once. A federated (OIDC) identity with
    five or more addresses is not judged by address, because a hosted build machine has a new one for
    every run; `ex-07` reports a new issuer instead. `ex-07` skips key records in which no key was added
    (Entra writes one for every new application) and app access given to a person or group.
  - *The ontology explains, it never decides.* An alert of an account control names the Azure roles the
    ontology knows for that account. A role that can grant access over a whole subscription or wider
    raises the priority to high. Missing or old ontology data changes nothing: no finding is dropped or
    lowered.
- **Secrets and AI (`ex-03`, `ex-09`, `ex-10`):** Correlates `listKeys`/SAS/regenerateKey
  lookups with 10-minute repetition, 14-day new caller IPs, and both 1-hop (caller) and
  2-hop (`target_principal_id` / `caller_object_id`) prior `roleAssignments/write` within
  60 minutes; monitors Key Vault `SecretGet`/`SecretList`/`KeySign`/`KeyDecrypt`/`KeyGet`/
  `CertificateGet`/`SecretBackup`/`KeyBackup` with service-caller allowlists; and tracks AOAI
  dynamic `ProcessedPromptTokens`, `GeneratedTokens`, and `AzureOpenAIRequests` alerts plus
  401/429 bursts, new IPs (ignoring masked `0.0.0.0`/`::`), and Private Endpoint caller OIDs.
  - *Every AI account is measured.* `ex-10` reads the platform metrics `TotalTokens` and `ModelRequests`
    of every Azure OpenAI and AI Services account found in Azure Resource Graph, so no diagnostic
    setting is needed. The first read takes 15 days, so the comparison with the same hour of earlier
    days works at once. An idle account counts as zero from its creation on.
  - *One alert per jump.* A jump that goes on within two hours is reported again only when it doubles.
    Below 50,000 tokens and 50 requests in a quarter of an hour nothing is a jump.
  - *Without request logs* a new caller or address cannot be found. The control then stays "on hold"
    with the reason `no_ai_request_logs`, while jumps and refused calls are still alerted.
- **Outbound egress visibility (`ex-04`):** Combines `AZFWApplicationRule`, `AZFWDnsQuery`,
  space-then-pipe parsed `NTANetAnalytics` (`parse_ipv4(DestIp)` + CIDR allowlist), NAT
  Gateway `ByteCount` metrics, and App Service `vnetRouteAllEnabled` audits. Sign-in, Azure Resource
  Manager, the public Microsoft image registry, log queries, and the platform agents are never reported
  by name, because no customer can keep data there. Terraform also allows the full host names of this
  installation's own services, and Microsoft Graph, which FDAI calls. Any other storage, app, Key Vault,
  or registry address is reported unless you add it to `mandatory_allowed_egress_domains`, and so is
  every transfer above the volume limit. Do not add a shared suffix such as `windows.net`, because it
  also allows the storage accounts of strangers.
  - *Every way out is judged separately.* FDAI reads networks, route tables, and flow logs from Azure
    Resource Graph and lists where each network leaves: directly, over Azure Firewall, over a machine
    or firewall of another vendor, or over a gateway. A way counts as watched only when records of
    allowed traffic arrived within a day. If one way is not watched, `ex-04` is not compliant and
    `/readiness` shows `egress_paths_unwatched` and `egress_paths`.
  - *Firewalls of other vendors* need no settings per product. FDAI reads `CommonSecurityLog` (CEF) and
    the `fluentbit_CL` table of Palo Alto Cloud NGFW, and knows the words and severity scales that Palo
    Alto Networks, Fortinet, Check Point, Cisco, SonicWall, Barracuda, and Forcepoint document. Other
    products work when they use common words such as allow, permit, or deny. Allowed traffic is judged
    like that of Azure Firewall. A threat that was let through is a High alert, and one that was stopped
    on its way out is Medium. A threat from the internet that was stopped raises no alert.
  - *Logs that cannot be judged* never count as watched. `/readiness` lists the product in
    `egress_unread_logs` with a reason: `syslog` (not sent as CEF), `no_traffic` (no traffic records), or
    `unknown_action` (an unknown word for allowed or blocked). Until then `ex-04` is not compliant.
  - *Routes outside route tables.* For Virtual WAN, FDAI reads the hub connections, routing intent, and
    hub route tables, so it sees the firewall of a secured hub. A network that is connected to a VPN,
    ExpressRoute, or Route Server gateway and has no default route of its own is shown as leaving
    directly or by a learned route, because reading learned routes needs more than reading rights.
  - *Addresses that Microsoft owns* are shared by all customers. A large transfer to them is reported
    unless a storage account of yours received about as much in that time. Small transfers to the
    storage of someone else cannot be told apart in flow logs.
  - *Apps* on App Service, Functions, Container Apps, or Container Instances have no flow logs, so they
    need the logs of a firewall.
  - *Flow logs without Traffic Analytics* are read straight from their storage account, which saves the
    price of the analysis. FDAI needs the role Storage Blob Data Reader on that account and a network
    path to it. It reads only what Azure added since the last cycle and judges the addresses in memory.
    The list of Microsoft addresses comes from Azure service tags. Without that list, or when an
    account can't be read, `ex-04` is not compliant and the reason names the role or the network.
    Traffic Analytics also marks known malicious addresses. FDAI doesn't need the mark for addresses
    outside Microsoft, because each one that isn't allowed is reported. A malicious address inside the
    ranges of Microsoft is reported only for a large transfer. This way of reading was tested with
    invented records and not yet with a storage account in Azure.
  - *Growing logs.* Once a day FDAI compares the billed volume of its workspaces with the week before.
    If it more than doubles and grows by at least 1 GB a day, the Console shows an alert with the
    tables that grew. FDAI never turns a log off by itself.
  - *Limits.* Cisco ASA records of allowed traffic hold no volume, so large transfers are only found by
    flow logs. Addresses that two networks share are not assigned to either.
  - *What FDAI stores.* Original records stay in Log Analytics. The FDAI database keeps the list of
    ways, the time of the last record for each, and the alerts.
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
  A missing core plan is a violation. While only `AppServices` or `AI` is off and listed in
  `cost_review_defender_plans`, the control abstains: it is never compliant and never pages.
  Terraform drops a plan from that list when its opt-in toggle is on.
- **Repeat notifications:** `ex-11` plan posture and `pq-03` weekly drift describe a state, not an
  event, so an unchanged violation is sent at most once per UTC day. A changed state is sent at once.
- **Acts that go on:** Rules that count within a short time find a long act again in every window. The
  first finding is sent at once. Later ones add their numbers and places to the same alert.
  - *Mass deletion (`ex-12`), refused attempts, and repeated readings of one resource.* An act is over
    after 30 minutes without a further finding. FDAI sends a message again when the act reaches a
    resource group marked as production for the first time, or when it grows to four times what was told
    and at least 20. If someone already checked the alert, another resource group opens it again.
  - *What stays a separate alert:* another account, another known IP address, another subscription, and
    an act after a pause. Activity Log records without an address belong to the same act.
  - *Azure services that delete along.* When a resource group is deleted, Azure services remove parts such
    as private endpoint records under their own account. FDAI counts them for the person when Azure
    recorded a deletion of that service with the operation ID of the person, in the same resource group
    and within 10 minutes. The alert names the service. Two people are never joined.
  - *Production* means the tag `fdai:env`, `env`, or `environment` with `prod`, `prd`, or `production` on
    the resource group. FDAI does not guess for groups without the tag.
  - *Sign-ins, vault reads, and AI calls* that go on without an hour's pause are told once a day, or again
    when a counter grows to four times and at least 20. The attack stage chain of one person in one
    subscription is one alert until an hour passes without a new act.
- **After a long stop:** When nothing was read for more than two hours, each cycle first reads and judges
  the newest hour of the Activity Log, the sign-ins, and the Log Analytics tables. The missed time follows
  in the same cycle and the next ones, oldest first, for up to seven days back. A restart goes on where the
  reading ended.
  - *Same result as in order.* The events at both ends of a missing part stay in memory until it is read.
    When a late event shows that an act was part of a larger one, FDAI judges that act again. Nothing that
    was told is told again, except when the past shows a graver danger, such as a role that was granted
    just before a key was read. A setting that was opened in the missed time and set once more later can
    be told for both writes, because the second one was judged before the first was known.
  - *Not "normal" yet.* While a part is missing, its controls are on hold instead of "normal".
  - *Still read oldest first:* flow log files, AI and app metrics, and logs above the subscriptions.
- **When many records come at once:** One cycle can be too short to read them. FDAI then judges the newest
  records at once and reads the rest in order over several cycles. It goes on where the last cycle ended.
  - *Smaller parts.* A part that did not fit into one cycle is read in halves.
  - *Writes wait for their start.* A write whose start is not read yet is judged when the reading gets there,
    because only the start says what was written.
  - *Not "normal" yet.* Until everything is read, the affected controls are on hold.
- **Alerts that an earlier version lost:** Until this fix, a read of the Activity Log with more than 25 pages
  could mark acts as judged without an alert. The first start of a version with the fix therefore looks back
  once.
  - *What it reads.* Up to seven days, but nothing before the installation or the start of the monitoring,
    and only up to the first start of this version. An earlier version also judged acts after the position
    that it saved. Where a version looked back only up to that position, FDAI looks once more. It waits until the monitoring has caught up and
    leaves room for it within the requests that Azure allows.
  - *What it judges.* Only times with 2,500 or more records within six hours. A calm subscription gets
    no alert.
  - *What it sends.* One alert for each subscription, with the count of each kind and up to 20 acts, the gravest
    first. Acts that were alerted before, or that belong to an installation or update of FDAI, are left out. When
    in doubt, FDAI counts an act as told.
  - *What it cannot find.* Writes that Azure recorded without their request, and combinations such as an attack
    chain. Logs above the subscriptions are not read again.
- **Who changed a setting:** Azure records many writes without their request, so FDAI reads the resource
  afterwards. That shows only the last of several writes.
  - When two accounts write the same setting one after the other, FDAI judges only the last write. It
    abstains on the earlier one and names that account in the alert. If the earlier write was already
    alerted, the same alert is corrected.
  - Azure can record the earlier write after the later one. If the later write had looked like a
    repetition, FDAI judges it then. It keeps such a write for 24 hours, and an alert that was sent is
    not repeated.
  - Several rules that one write of a network security group opens are one alert that lists the rules.
- **Protection turned off in one place:** `al-14` also covers a protection or log agent that is removed
  from a machine, except when Defender removes its own agent after its plan is turned off. `al-17` also
  covers a storage account that leaves the Defender for Storage plan and turns it off, and one Azure
  Cosmos DB account, Azure SQL, Azure Database for PostgreSQL or MySQL, or Synapse resource whose threat
  protection is turned off (`advancedThreatProtectionSettings`, `securityAlertPolicies`).
  - Azure records these changes without their value, so FDAI reads the one setting after a change. It
    reads nothing while nothing changes, and at most 60 settings in one round.
  - The older setting of a storage account always reads as off, so FDAI reads the newer one instead.
  - What Microsoft Defender for Databases changes itself follows the plan and is left out.
- **What Azure creates itself:** Azure adds the action group `Application Insights Smart Detection` with
  Application Insights. `al-14` leaves it out only when Azure's own application created it and it is on.
- **Stopped machines:** The inventory sees a stop first. Its alert ends when Azure Resource Health says
  why the machine stopped, so one stop is one open alert.

### Extended tier (`al-22` .. `al-32`, `ex-12` .. `ex-15`)

The core tier keeps its 35 IDs and meanings. The extended tier adds 15 controls that close gaps in
data exfiltration, recovery, trust, and log integrity. Both tiers run through the same engine,
start in `shadow`, and are listed in the catalog with a `tier` field.

| Control | Detects |
|---|---|
| `al-22` | Disk, snapshot, or restore point export link |
| `al-23` | AKS admin credential read or remote container command |
| `al-24` | Backup deleted, or backup protection weakened |
| `al-25` | Key Vault access policy change, delete, or purge |
| `al-26` | Federated credential added to a managed identity |
| `al-27` | Subscription management delegated to another tenant (Lighthouse) |
| `al-28` | Automation runbook, webhook, or deployment script change |
| `al-29` | Data store, messaging, registry, VPN, or IoT key lookup |
| `al-30` | WAF or firewall policy weakened or deleted, a machine on the way to the internet deleted, or a subnet that no longer passes its firewall |
| `al-31` | Unapproved GPU or high-cost compute |
| `al-32` | Log store deleted, purged, or shortened |
| `ex-12` | Many deletions by one caller within 10 minutes |
| `ex-13` | Entra privileged directory role assigned |
| `ex-14` | MFA method or Temporary Access Pass registered by an admin |
| `ex-15` | Domain federation or cross-tenant trust changed |

`al-10` also covers `allowBlobPublicAccess = true`, public network access on Container Registry,
Service Bus, and Event Hubs, and open rules inside a whole network security group write. A rule that depends on the request body abstains
when Azure omits the body. `ex-13` to `ex-15` need the tenant's `AuditLogs` in a readable workspace.

| Terraform variable | Default | Used by |
|---|---|---|
| `mandatory_allowed_disk_export_callers` | `[]` | `al-22` |
| `mandatory_high_cost_vm_size_prefixes` | GPU, M, and HPC sizes | `al-31` |
| `mandatory_approved_high_cost_compute_callers` | `[]` | `al-31` |
| `mandatory_min_log_retention_days` | `30` | `al-32` |
| `mandatory_mass_delete_threshold_10m` | `20` | `ex-12` |

An empty size list, or `0` for a number, falls back to the default, so a blank setting never turns a
control off.

### Settings that an Owner changes in the Console

Terraform is not required to tune monitoring. **Governance > Operating rules > Mandatory monitoring >
Settings that monitoring needs** changes the values below. The Core reads them every 30 seconds, so no
restart is needed.

| Setting | Policy keys | Effect |
|---|---|---|
| Allowed internet addresses | `allowed_egress_destinations`, `allowed_egress_cidrs` | `ex-04` stays quiet for the address and the names below it |
| Approved AI models, types, subscriptions, regions | `approved_aoai_model_max_capacity`, `approved_aoai_skus`, `approved_ai_*` | `al-08`, `al-20` |
| Emergency accounts | `break_glass_accounts` | `ex-02` reports every sign-in attempt as critical |
| Usual slots, WebJobs, and Key Vault readers | `approved_slot_names`, `approved_webjobs`, Key Vault caller baseline | `al-09`, `pq-02`, `pq-03`, `ex-09` |
| Limits and working hours | `egress_high_volume_bytes`, `mass_delete_threshold_10m`, `kv_mass_read_threshold`, `min_log_retention_days`, `kst_business_hours_*`, `business_hours_weekdays_only` | `ex-04`, `ex-12`, `ex-09`, `al-32`, `al-06` |

- Entries seen in the alerts of the last 30 days are offered as candidates. None is selected in
  advance, because being seen is no evidence that an address is safe. New addresses, bare IP
  addresses, shared platforms, and file-transfer services carry a warning.
- Lists are added to the deployment policy. A number saved in the Console replaces the deployment
  number until an Owner returns to it. The screen shows both values and which one applies.
- Only an Owner can save. Wildcards, whole platforms, and public ranges wider than `/16` are refused,
  both when the Console saves and when the Core reads. Each change is in the audit log.
- The rows are in PostgreSQL, so an update of FDAI keeps them.
- A large transfer is reported even to an allowed address. The Azure alert rule for `ex-04` that
  Terraform creates uses only the deployment list.

**Budget alerts of subscriptions** are made on the same screen. An Owner of the Console who also has
Cost Management Contributor on the subscription enters a monthly amount and e-mail addresses, reviews
the exact change, and confirms it.

- The browser uses the person's own Azure sign-in. FDAI makes, changes, and deletes only the budget
  named `fdai-console-budget`. Every other budget is only read.
- Azure sends an e-mail at 50%, 80%, and 100% of the forecast and at 100% of the real cost. The budget
  has no action group, so it starts no program and stops no resource.
- The audit log keeps who made the change with the amounts before and after. This also applies to the
  log settings on this screen. E-mail addresses stay in Azure.

**Defender plans and their expected cost** are shown on the same screen, and an Owner of the Console who
is also Owner or Security Admin on the subscription can turn on one plan in one subscription at a time.

- The person sees the expected cost, the free days that Azure reports, and side effects such as agents
  on virtual machines, and then confirms. When the cost is not known, the plan is not turned on.
- The malware scan of uploaded files in Storage is charged separately and stays off. The plan for APIs
  needs a size, so it is turned on in the Azure portal.
- Only a plan that was turned on here can be turned off here. The record of each plan and subscription
  is a row `settings:logs:defender:<subscription>:<plan>` in `state_kv`. A plan that somebody turned on
  again later counts as theirs. Turning a plan off raises `al-17`.

- When Core reads the plan state for `ex-11`, it also counts the covered resources, and once a day it
  reads the public Azure price list. The request names only a service and regions. The result is the
  one row `runtime:defender-plans` in `state_kv`, so the Console still shows the last result with its
  time when Core is down.
- The expected cost is the number of resources that exist now, times 730 hours, times the list price
  in US dollars. Deallocated virtual machines are not counted. Tax, discounts, free days, and the
  higher list price of a few regions are not taken into account.
- Plans charged by use, such as tokens or vCores, show only the unit price and are left out of the
  totals. When a price or a count cannot be read, the cost is shown as unknown, never as zero.

**Azure Policy that only reports** is turned on from the same screen by an Owner of the Console who also
has Resource Policy Contributor, Security Admin, or Owner on the subscription.

- Nine built-in policies are offered: public and shared-key storage, Key Vault purge protection, basic
  sign-in for FTP and SCM, HTTPS for web apps, keys of AI services, and public access to Azure SQL and
  PostgreSQL. Each becomes one assignment named `fdai-audit-*` on the subscription.
- The effect is always `Audit` or `AuditIfNotExists`. It blocks no deployment and changes no resource.
  The screen offers no `Deny` or automatic fix.
- A policy that another assignment or the Microsoft cloud security benchmark already covers is not
  assigned again. A subscription gets all picked policies or, after a failure, none of them.
- Undo deletes only the `fdai-audit-*` assignments. Violations appear on the operating rules screen after
  Azure has evaluated the resources, usually after about 30 minutes. `al-15` can report the new
  assignments once for review.
- In a deployed Console the browser sends these changes to Azure with the person's own sign-in, so the
  Azure role of that person is the limit. A Console that uses the Azure CLI sign-in also checks each
  request against the fixed list above.

**Chat** answers questions about these settings and about the accounts of normal work from the store of FDAI,
and only reads them. It tells what is registered apart from what was only seen in an alert, and adds what the
installation set. The store does not hold budgets that were made in Azure itself, so a question about budgets
alone is read from Azure when no budget is recorded.

## Rule evaluation semantics

The engine fails closed on missing evidence and abstains explicitly instead of reporting a silent
`compliant`. `ArmActivityRecord` carries optional context fields parsed by a shared
`requestbody` enricher (`role_definition_id`, `allow_basic_auth`, `pricing_tier`, AOAI
`deployment_model` / `deployment_sku` / `deployment_capacity`, `location`, `site_state_before`,
`is_new_resource`, and a sanitized `properties_json` that never copies the raw `requestbody`).
Missing values stay empty so rules never guess.

| Control | Behavior |
|---|---|
| `al-06` | High when `privileged && !(allowlisted caller during KST business hours)`. Privileged are the built-in roles that may change every resource, secrets, keys and certificates (such as `Key Vault Secrets Officer` and `Storage Account Contributor`), or the rights and identities of others (such as `Key Vault Data Access Administrator` and `Managed Identity Contributor`), and the roles in `extra_privileged_role_definitions`. A custom role is reported by `al-13` when it is made or changed. Only `allowed_rbac_callers` counts; generic CI/CD principals are not allowlisted, because a pipeline granting Owner is itself a compromise pattern. Business hours are `09:00-18:00` KST and, with `business_hours_weekdays_only` (default `true`), Monday to Friday only. Non-privileged grants by unallowlisted callers raise Medium only when `al06_alert_non_privileged_unallowlisted` is `true` (default `false`). |
| `al-04`, `al-19` | Weighted signal score over non-allowlisted caller, new source IP, and 10-minute repetition. One weak signal from an allowlisted caller is Medium; a non-allowlisted caller or two or more signals is High. Evidence records `signal_score`. |
| `al-09` | A new slot that is not `restore-*` and is absent from a non-empty `approved_slot_names` escalates like a `restore-*` slot for non-CI/CD callers (`is_unapproved_new_slot`). |
| `al-10` | A public access write is `compliant` only when Azure recorded its request body. A write without a body is `Abstained`. |
| `al-17`, `al-18`, `al-20` | Without any value of the request, these are `Abstained`: neither a violation nor compliant. For `al-20`, one known value is enough to see that a deployment isn't approved. |
| `al-*` request details | Azure writes the request body only on the record that opens an operation. FDAI joins it to the final record by correlation ID, operation, and resource. AI account and model deployment writes carry no body at all, so FDAI reads the region, model, and capacity from the resource itself, and abstains when that read fails. |
| Operation signatures | A signature that knows only the operation name raises an alert only for an operation that took effect, and not for an operation that a control judges itself. When the direct Activity Log reads of a subscription stop, its signatures raise alerts again. |
| `al-recon` | A failed high-risk call is filed under the control that owns the operation. An unknown operation stays under `al-14`. |
| `ex-02` | Failed sign-in attempts on a break-glass account also raise a finding. |
| `ex-03` | `allowed_key_callers`, CI/CD, and observer principals are exempt, in the native rule as well. A key read soon after a role assignment always alerts. |
| `ex-09` | Reads `AzureDiagnostics` and the resource-specific `AZKVAuditLogs` table. |
| `al-20` | Fail-closed: approval requires a known model, a present capacity within `approved_aoai_model_max_capacity`, and, when `approved_aoai_skus` is non-empty, an allowlisted SKU. Missing capacity or SKU is never approved. |
| `pq-01`, `ex-09`, `ex-10` | Before `baseline_min_days` (default 14) the dynamic baseline cannot run. Off-hours absolute floor breaches on `pq-01` still fire; otherwise one `Abstained` finding per resource carries `abstain_reason=baseline_warmup`. |
| `pq-03` | Whenever `pq-03` is evaluated with the Kudu probe off, sub-check `pq-03(3)` is reported as `Abstained` with `abstain_reason=kudu_probe_disabled`. |
| `ex-06` | `budget_alert_percent_thresholds` (default `[50, 80, 100]`) select the highest crossed tier (`budget_tier_crossed`); the `100` tier is High, lower tiers are Medium. The governed runbook adds a `RotateKeys` action for AOAI / Cognitive Services account keys. |
| DET-098, DET-135 | The ARM bridge emits a Defender downgrade event only for a parsed `pricingTier == Free` (DET-098), and a basic-auth event only for `allow == true` on `basicPublishingCredentialsPolicies/write` (DET-135, SCM or FTP). |

Example: `roleAssignments/write (Owner) by a CI/CD SP at 10:00 KST Tuesday -> not in allowed_rbac_callers -> al-06 High`.

## Shadow and active rollout

Every FDAI-layer control starts in `shadow` mode, following the constitution's shadow-first rule.
The engine policy sets `default_rollout_mode` (default `shadow`) and per-control
`control_rollout_modes` overrides (for example `fdai.mon.al-04 -> active`). Terraform feeds both
into `FDAI_MANDATORY_POLICY_JSON` through `mandatory_default_rollout_mode` and
`mandatory_control_rollout_modes`. The catalog records the starting `rollout_mode`,
`data_sources`, and `notification_channel` per control.

- **Shadow:** violations are evaluated, recorded, and dispatched at their full priority
  (High -> `critical`, Medium -> `high`) through the same webhook, Teams, and SMS path, with a
  `[shadow]` title prefix marking the false-positive review period. Shadow never suppresses
  notification; it only tags alerts and keeps automated execution off. `/status` counts them as
  `shadow_findings_recorded`, the report exposes `shadow_violation_count`, and readiness raises the
  informational advisory `fdai_layer_rollout_shadow_mode` (category `rollout_shadow`), which never
  downgrades state.
- **Active:** findings dispatch with the same priority and channel, without the `[shadow]` tag.
- **Native path:** Azure-native Activity Log Alerts stay the independent pager in both modes.

> **Note:** contextual-high items routed only through FDAI (`al-01`, `al-04`,
> `al-06`, `al-08`, `al-10`, `al-14` writes, `al-15` writes, `al-19`, `al-20` with
> `mandatory_direct_sms_for_contextual_high = false`) page through the FDAI dispatcher in both
> modes, so the FDAI core control plane must be running and its outbound webhook configured.

## Live observer lanes

The observer collects live inputs through a `MandatoryTelemetrySource` trait and calls
`evaluate_cycle`. `LiveAzureTelemetrySource` reuses the existing keyless clients: Azure Resource
Graph (quota headers and bounded 429/503 retry), Log Analytics and ARM through the Managed
Identity token cache and host allowlist, and Azure Monitor Metrics. Activity Log request bodies
are reduced in KQL to whitelisted scalar fields, so secrets and app-setting values never reach
the process. `execution_authority` stays `false`.

| Lane | Default interval (env, clamp) | Sources and controls |
|---|---|---|
| Fast | `5m` (`FDAI_MANDATORY_FAST_INTERVAL_SECS`, `60..3600`) | Direct Activity Log read, ARG snapshot diff with caller attribution, and a bounded SQL firewall ARM fallback (`pq-02`, `al-*`) |
| Baseline | `15m` (`FDAI_MANDATORY_BASELINE_INTERVAL_SECS`, `300..7200`) | Metrics and Log Analytics for `pq-01` and `ex-*` against 14-day baselines |
| Weekly | `7d` (`FDAI_MANDATORY_WEEKLY_DRIFT_SECS`, `3600..30d`) | ARM `Microsoft.Web/sites/config/appsettings/list` (`WEBSITE_RUN_FROM_PACKAGE`) and Basic Auth inventory (`pq-03`) |
| Kudu (opt-in) | `3600` (`FDAI_MANDATORY_KUDU_INTERVAL_SECS`, `300..604800`) | Metadata-only Kudu probe (`pq-03(3)`); Terraform `mandatory_monitoring.kudu_interval_secs` |

- **Configuration:** subscriptions use the `azure_log_observer` resolver
  (`FDAI_AZURE_SUBSCRIPTION_IDS`, `FDAI_AZURE_SUBSCRIPTION_ID`, `AZURE_SUBSCRIPTION_ID`,
  `FDAI_AZURE_READER_SUBSCRIPTION_ID`). The workspace resolves `FDAI_MANDATORY_WORKSPACE_ID`, then
  `FDAI_MONITOR_WORKSPACE_ID`, then the first valid entry of `FDAI_MONITOR_WORKSPACE_IDS`.
  `FDAI_MANDATORY_WORKSPACE_IDS` adds every customer workspace for Log Analytics reads; see
  [Multi-workspace coverage](#multi-workspace-coverage).
  `FDAI_MANDATORY_SCHEDULER_ENABLED` defaults to `false`, so lanes run only when enabled. The
  console deployment script enables monitoring and the scheduler; opt out with
  `--no-mandatory-monitoring` or `FDAI_MANDATORY_MONITORING=0`. The update script reports the
  setting and changes it only with `--enable-mandatory-monitoring`. See the
  [defaults by deployment path](../../user-guide/azure-console-deployment.md#start-restart-and-mandatory-monitoring-by-deployment-path).
- **Failure isolation:** a failing source never drops the others. Its error is recorded per
  source, its inputs stay empty, and the engine reports those controls `unobserved` or
  `abstained`, never `compliant`. A missing subscription list or workspace records
  `needs_configuration` for the lane.
- **Durability:** 14-day KST same-hour metric baselines (computed from prior KST days only) and
  learned identity baselines (`ex-08` SP IPs, `al-04` / `al-19` caller IPs, `ex-09` Key Vault
  callers, `ex-10` AOAI IPs and callers) persist in PostgreSQL. Learned sets merge with policy
  seeds and never replace them. The 65-minute ARM correlation ring and the Kudu known-artifact
  sets also persist (`mandatory_monitoring_state_blobs`), and overlapping pulls are deduplicated.
  Database migrations provision these tables. The observer never runs DDL; if a table is missing, it
  reports `pg_schema_missing` until the migrations are applied.
- **Kudu boundary:** requests are GET-only with an Entra Bearer token (Basic auth is
  unrepresentable; audience override `FDAI_MANDATORY_KUDU_TOKEN_SCOPE`). The lane reads metadata
  only (names, paths, mtime, size) from the `wwwroot` folder, WebJobs folders, `LogFiles/Application`,
  `/api/webjobs`, and `/api/processes`. The first snapshot seeds the baseline, so only artifacts
  new since the last snapshot alert. An unreachable SCM host yields an `Abstained` finding.
  `FDAI_MANDATORY_KUDU_PROBE_ENABLED` overrides `enable_kudu_artifact_probe`.
- **Webhook hygiene:** payloads whose `schemaId` is not `azureMonitorCommonAlertSchema` are
  suppressed as `suppressed_schema_invalid`.
- **Status:** `live_observer_connected` is true when any lane succeeded within two intervals and
  feeds readiness. `/api/v1/mandatory-monitoring/status` adds `last_collect_error`, per-lane
  `lane_status` (runs, last success, `source_errors`, `sources_ok`, `needs_configuration`,
  violated, abstained, and shadow counts), a `collection` block (subscriptions, workspace, Kudu
  interval, and per-lane caps), and counters `shadow_findings_recorded`,
  `duplicate_dispatch_suppressed`, `duplicate_arm_events_dropped`, and `lane_collect_errors`.

## Reading the Activity Log directly

The fast lane reads each monitored subscription's Activity Log from the ARM API, so the Activity Log
controls work without a diagnostic setting that routes the log to a workspace. Workspace rows are
merged in, and an event that arrives through both paths is evaluated once.

- **Scope:** the environment subscriptions plus the scope saved in Settings > monitoring scope. A
  resource-group scope (`FDAI_AZURE_RESOURCE_GROUP_SCOPES` or saved) is never widened.
- **Permission:** `Microsoft.Insights/eventtypes/management/read` on the subscription, included in
  `Reader` and `Monitoring Reader`. An installation with a resource-group scope cannot read
  subscription-level operations and reports that gap.
- **Window:** 40 minutes of overlap per run. A restart or failure goes on from the saved position, up to seven
  days back.
- **Result:** when every subscription was read completely, no matching event means `compliant`. A
  failed, truncated, or resource-group-only read does not count as coverage.
- **Off switch:** `FDAI_MANDATORY_ACTIVITY_LOG_DIRECT=false` (default on).

`/status` and `/readiness` report the outcome as `activity_log_direct`, with the advisories
`activity_log_direct_read`, `activity_log_direct_read_partial`, and
`activity_log_direct_read_failed`. Readiness shows the latest result of each control for two
intervals of the lane that produces it; an older result returns to `unobserved`.

## Azure Monitor alert intake through Event Hubs

A default deployment gives the core no public address, so an Action Group cannot call its webhook.
Alerts can go to an event hub that the core reads over the Kafka endpoint with its managed identity.
Polling already detects the same events; the intake only shortens the delay.

1. Set `enable_mandatory_alert_eventhub_intake = true` (default `false`). Terraform adds the hub
   `mandatory-alerts`, a separate Action Group `<name>-fdai-eh` with a system-assigned identity, the
   `Azure Event Hubs Data Sender` role for it, and `Azure Event Hubs Data Receiver` for the core.
   Existing notification groups keep every alert they receive today.
2. Test that Action Group and confirm the receipt in Settings > integrations > Azure alert intake.
3. Set `mandatory_alert_eventhub_verified = true` (default `false`). Contextual High alerts then go
   to FDAI first instead of directly to the primary email group.

The core reads `FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP` (an Event Hubs host on port 9093) and
`FDAI_MANDATORY_ALERT_EVENTHUB_TOPIC` (default `mandatory-alerts`). Offsets are stored in PostgreSQL
after handling, so a restart does not lose alerts. `GET /api/v1/mandatory-monitoring/alert-intake`
reports the state. A core that runs locally reports the intake as not applicable.

> **Note:** a managed identity on an Action Group is an Azure preview feature. Alert rules that the
> DINE policy creates in other subscriptions do not use the intake group.

## Multi-workspace coverage

Large customers (50+ subscriptions) usually route Activity Log and resource diagnostics into
several existing central Log Analytics workspaces. FDAI reads those workspaces where they are. It
adds no diagnostic setting and copies no data into the FDAI workspace, so ingestion cost and
retention ownership stay with the customer and no second copy of the logs exists.

**Listing workspaces.** Set the root Terraform variable `mandatory_log_analytics_workspaces`:

```hcl
mandatory_log_analytics_workspaces = [
  { key = "hub-a", resource_id = "/subscriptions/<sub>/resourceGroups/<rg>/providers/Microsoft.OperationalInsights/workspaces/<name>", customer_id = "<workspace-guid>" },
]
```

| Variable | Type / default | Meaning |
|---|---|---|
| `mandatory_log_analytics_workspaces` | `list(object({ key, resource_id, customer_id }))`, `[]` | Existing workspaces read in place. Explicit objects avoid cross-subscription data-source lookups. `key` is a unique lowercase slug, `resource_id` an ARM workspace ID, `customer_id` the workspace GUID; at most 64 entries. `primary` is reserved: the FDAI workspace is always included first under that key, and a `check` block warns if it is listed again. |
| `mandatory_la_workspace_group_size` | `number`, `10` (`1..50`) | Workspaces unioned into one Log Analytics query. |
| `mandatory_assign_workspace_reader` | `bool`, `false` | Grants the core control plane managed identity `Log Analytics Reader` on each additional workspace (workspace scope only). |

Terraform emits `FDAI_MANDATORY_WORKSPACE_IDS` (CSV of customer ids, primary first) and
`FDAI_MANDATORY_LA_GROUP_SIZE` for the core runtime. The standalone
`infra/services/core-control-plane` stack receives the same values through
`mandatory_monitoring.workspace_ids` and `mandatory_monitoring.la_group_size`. Root output
`mandatory_monitoring_core_service_config` already carries them.

**Permissions.** The core control plane managed identity needs `Log Analytics Reader` (or any role
with `Microsoft.OperationalInsights/workspaces/query/*/read`) on every listed workspace. Set
`mandatory_assign_workspace_reader = true` to let Terraform grant it, or have the customer grant it
and keep the default `false`. The weekly coverage check also reads
`Microsoft.Insights/diagnosticSettings` on every monitored subscription, which requires `Reader` or
`Monitoring Reader` at subscription scope. The root stack assigns no such role to the core identity
today. Its existing subscription `Reader` and `Monitoring Reader` assignments belong to the
inventory, RCA reader, and evidence-verifier identities. Customers grant this read role
explicitly. Until they do, those subscriptions report as `subscriptions_unreadable`.

**Grouping and isolation.** The observer queries workspaces in groups of
`FDAI_MANDATORY_LA_GROUP_SIZE` through the Log Analytics API `workspaces` parameter (Azure allows
at most 100 workspaces per cross-resource query). An unreadable workspace is isolated: the readable
workspaces still return results, the failure counts in `workspace_query_failures`, and the
subscriptions it serves abstain with `activity_log_workspace_unreadable` instead of reporting
compliant.

**Coverage states.** The weekly coverage check reads each subscription's Activity Log diagnostic
settings through ARM and classifies the subscription:

| State | Meaning | Effect |
|---|---|---|
| covered | Activity Log routes to a listed, readable workspace | Evaluated normally |
| covered_direct | The latest fast lane read the whole subscription from ARM | Evaluated normally |
| unreadable | Diagnostic settings or the target workspace cannot be read | Abstain with `activity_log_workspace_unreadable` |
| unrouted | No Activity Log diagnostic setting targets a listed workspace | Abstain with `activity_log_not_routed` |

`/api/v1/mandatory-monitoring/status` reports `workspaces_configured`,
`workspace_query_failures`, `subscriptions_covered`, `subscriptions_unreadable`,
`subscriptions_unrouted`, and `la_result_truncated`. Any gap raises the `Warning` readiness
advisory `activity_log_coverage_gap`.

Subscriptions that are not `covered`, and new ones, are checked again every 15 minutes with the
baseline lane, so a corrected setting counts without a restart. Covered subscriptions wait for the
weekly check. A recheck costs one settings read for each remaining subscription, and nothing when
all are covered. Closing some of the reported gaps raises no new alert.

**Truncation.** The 10-minute Activity Log query is pre-filtered to the operations the rules
consume. If a result is still truncated (Query API limit 500,000 records or about 100 MiB), the
cycle sets `la_result_truncated` and abstains with `la_result_truncated`. It never reports
compliant from a partial result. Lower `FDAI_MANDATORY_LA_GROUP_SIZE` when truncation repeats.

**Per-workspace rule sets.** The `mandatory-scheduled-queries` module creates all 22 Scheduled
Query Rules once per workspace. The primary rule set keeps its original addresses
(`mandatory["<rule>"]`) and names (`<prefix>-<rule>`), so existing deployments plan no
destroy or recreate. Additional workspaces use `mandatory["<key>/<rule>"]`, the name
`<prefix>-<key>-<rule>`, the display-name suffix `[<key>]`, and the tag `fdai_workspace_key`.
One cross-workspace rule was rejected for three reasons. Its `workspace()` references must be
explicit and are access-validated when the rule is created. One unreadable workspace would break
the whole rule. The union would push the large KQL toward the 64 KB rule-property and 20 MB
result limits. Verified Azure limits (checked 2026-12):

| Limit | Value | Source |
|---|---|---|
| Log search alert rules | 5,000 active per subscription; 1,000 active per resource | [Azure Monitor service limits](https://learn.microsoft.com/azure/azure-monitor/fundamentals/service-limits) |
| Log alert rule size / results | properties <= 64 KB; query results <= 20 MB | [Azure Monitor service limits](https://learn.microsoft.com/azure/azure-monitor/fundamentals/service-limits) |
| Cross-resource query | <= 100 workspaces per query; explicit, non-parameterized references in alerts | [Query across resources](https://learn.microsoft.com/azure/azure-monitor/logs/cross-workspace-query) |
| Activity Log alert rules | 100 per subscription (cannot be increased) | [Azure Monitor service limits](https://learn.microsoft.com/azure/azure-monitor/fundamentals/service-limits) |

The rules are deployed into the FDAI subscription, so its count is 22 × (1 + N). The worst case
of 64 additional workspaces is 1,430 rules, well below 5,000. Terraform output
`mandatory_35_monitoring_readiness_warnings` prints the computed count. It also prints an `INFO`
line when only the primary workspace is configured while mandatory monitoring is enabled.

**Sizing for 50+ subscriptions.** List each central workspace once, not each subscription. Ten
customer workspaces plus the primary, serving 50 to 500 subscriptions, need 22 × 11 = 242 rules and
two query groups. Keep
`mandatory_la_workspace_group_size` at `10` unless truncation or throttling appears (the user
Query API allows 200 requests per 30 seconds). Use the weekly coverage result to find subscriptions
whose Activity Log is not routed to any listed workspace. Fix their routing in the customer's own
landing-zone policy; FDAI does not create the setting.

## Breach investigation: what the records can and cannot show

FDAI joins these records into cases: who read a secret, why Azure allowed it, whether the key was used
afterward, and whether the fix is on record. A case is confirmed, suspected, attempted, open for review, a
response, or presumed normal, and each estimate is marked as one. FDAI keeps the verdict and a short
evidence line in its database. Azure keeps the original records, and FDAI reads them again for a report.

A source that FDAI cannot read is listed with its open questions. It never counts as "nothing found".

| Record | Questions it answers | What to switch on | What it never shows |
|---|---|---|---|
| Activity Log of the subscription | Who asked for a key, issued disk access, ran a command, or gave a role, and whether Azure refused it. Whether a key was replaced or access was taken back | Reader on the subscription | Plain reads (`GET`), the returned value, the client program, commands typed inside a cluster |
| Activity Log of management groups | Policy and role changes above the subscription | Reader on the management group | - |
| Activity Log of the tenant | Who raised their own access to the whole tenant | Monitoring Reader at the root scope | - |
| Microsoft Entra sign-in logs | Whether an account was taken over, and which network and carrier it came from | A diagnostic setting that sends Entra logs to Log Analytics | Who held a stolen token |
| Microsoft Entra audit logs | Who added or removed an app secret | The same diagnostic setting | - |
| AI service request logs | Which addresses called the account after a key was read, and whether calls go on | A diagnostic setting with `RequestResponse` on each account | Which of the two keys was used, the full caller address (the last part is hidden), the request text |
| Storage request logs | Whether requests signed with an account key or a shared access signature arrived | A diagnostic setting for blob, file, queue, and table | Downloads through a disk access link |
| Key Vault logs | Who read a secret in the vault | `AuditEvent` on each vault | - |
| App Service audit logs | Who signed in to publish or reached the management site | `AppServiceAuditLogs` on each app | Commands typed in the management site |
| Role assignments and definitions | Why an act was allowed: direct, group, inherited, or time-limited role | Reader on the subscription. Group names need directory read access | Roles as they were at the time of the act. FDAI combines today's roles with recorded changes and says so |

Limits that follow from these records:

- **Internal service logs:** Microsoft investigators can use logs that customers cannot read. FDAI cannot
  confirm a use that only those logs show.
- **VPN, IoT, messaging, and registry keys:** the Activity Log shows that the key was read. No record that
  FDAI reads shows its use, so the use stays unknown.
- **Reads inside a Key Vault:** a case covers only the identities under suspicion, going back up to 30 days.
  `EX-09` judges everyone else. FDAI does not check the rights inside the vault, so a case says that the
  reason for the access is not known.
- **Replaced keys without a name:** when Azure does not record which key was replaced, FDAI does not count
  both keys as replaced.
- **Age of records:** the Activity Log goes back 90 days. Older acts are visible only when the log was sent
  to a workspace that keeps it longer.

Permissions that the managed identity of the Core needs for an investigation. The table lists the smallest
right for each question. FDAI never changes a tenant permission itself.

| To answer | Smallest permission | Granted at install | Who grants it |
|---|---|---|---|
| Subscription Activity Log, roles, role definitions, and roles inherited from above | Reader on the subscription | Yes | Owner of the subscription |
| Log Analytics tables | Log Analytics Reader on the workspace or subscription | Yes, for the monitored subscriptions | Owner of the subscription |
| Activity Log of a management group | Reader on that management group | Only when the monitoring scope is a management group | Owner of the management group |
| Activity Log of the tenant | Monitoring Reader at the root scope (`/`) | No | Global Administrator who raised their access for this step |
| Whether a person's account is disabled and its sessions were ended | Microsoft Graph `User.Read.All` (`User.ReadBasic.All` doesn't return these fields) | No | Privileged Role Administrator |
| Whether an app or a managed identity is disabled | Microsoft Graph `Application.Read.All` | No | Privileged Role Administrator |

Without Reader, Azure answers a role query with an empty list instead of an error. FDAI therefore checks its
own rights first and reports the roles as not readable instead of "no role".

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
  An Azure Monitor metric alert that belongs to no control has its own alert for each rule and
  resource, and that alert ends when Azure sends `Resolved`. Query alerts and control alerts stay open.
- **Lost-alert prevention:** Every Scheduled Query Rule splits its stateful alert by the
  `FdaiActor`, `FdaiTarget`, and `FdaiDetail` columns, so an open alert silences only a repeat of
  the same combination. The dispatcher coalesces repeats per actor. A High or Critical alert that
  exceeds the webhook budget, meets an open channel breaker, or receives HTTP 429 is queued in the
  durable delivery outbox for up to 24 hours. Without a reachable database, an alert over the
  budget is sent at once, and an alert for a channel with an open breaker is not sent.

Example: `AOAI GeneratedTokens > 250k/15m -> EX-06 Metric Alert -> FDAI RiskGate (verifies A3-E + DeploymentName + 7 safeguards + distinct executor) -> DryRun=false Automation Runbook -> independent readback & two-phase audit`.

## Policy-dependent non-operating visibility and readiness

Zero-input controls never report false-green (`Compliant`): controls without observed telemetry
report `unobserved`, and both Control Plane (`/api/v1/mandatory-monitoring/readiness`,
`/api/v1/mandatory-monitoring/health`) and Console BFF
(`/api/v1/operations/mandatory-monitoring-readiness`, summarized in the Operations
`detection-readiness` Console panel; definitions are in Governance > Rules, and a report that is not
live is labelled as such) expose `false_healthy_blocked = true` alongside per-control
`operational_state` (`active`, `active_with_caveats`, `warming_up`, `needs_configuration`,
`degraded_telemetry_silence`, `disabled_by_policy`, `unobserved`), `overall_status` (including
`blocked_by_configuration` whenever any `Blocker` advisory is active), and bilingual
`policy_advisories` plus bilingual Azure prerequisites on every control. When PostgreSQL is
configured (invalid DSNs surface explicitly as `pg_persistence_error` / `degraded_persistence`),
the observer automatically syncs live active table counts and query errors from
`azure_log_observer` (`state_kv` `observation-campaign:source:logs`, never fabricating 24h
silence from 30-minute snapshots) and surfaces `collector_feed_unobserved` whenever the scheduler
is active before periodic bundles arrive. After a start, the service reports
`first_check_running = true` until all four checks have finished once, for at most 35 minutes. The
Console and the chat then show an unobserved control as being checked, not as a failure. Periodic
ARG queries inspect child
`basicPublishingCredentialsPolicies` resources (`ARG_BASIC_AUTH_POLICIES_KQL`) for accurate
SCM/FTP Basic Auth state, `/evaluate` correlates cross-cycle rolling ARM history and enriches
`al-05` Stopped-app state, and webhooks never raise an alert for `Resolved` while routing Defender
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
| `FDAI_MANDATORY_MONITORING_ENABLED=false` or `FDAI_MANDATORY_SCHEDULER_ENABLED=false` | All / periodic lanes | Observer or 3-lane scheduler inactive; only manual `/evaluate` or webhooks ingest data | `/readiness` and `/health` report `disabled_by_policy` or `background_scheduler_disabled_by_policy` |
| `FDAI_MANDATORY_POLICY_PATH` / `FDAI_MANDATORY_POLICY_JSON` unreadable or invalid JSON | All | Falls back to empty default policy | `/readiness` and `/health` report `policy_load_failed` blocker and mark every control `needs_policy_configuration` |
| `enable_kudu_artifact_probe=false` (Opt-in default) or Private SCM | `pq-03` (3) | New `.py`/`.ps1`/`.sh`, `^i[0-9a-z]{5}\b`, WebJobs, processes, and stopped traces are not scanned | Surfaced as `kudu_artifact_probe_disabled_by_policy` (and `empty_approved_webjobs` when enabled without allowlist); requires Entra Bearer SCM access |
| Missing `Microsoft.Web/sites/config/list/action` RBAC | `pq-03` (2) | Weekly `WEBSITE_RUN_FROM_PACKAGE != 1` audit cannot query ARM `appsettings/list` | Surfaced in `pq-03` external prerequisites; grant read-only custom role and add MI to `allowed_observer_principals` |
| Empty allowlists (`cicd_principals`, `allowed_key_callers`, `allowed_rbac_callers`, `approved_ai_*`, `allowed_egress_*`) | `al-01..32`, `pq-02`, `pq-03`, `ex-03`, `ex-04` | Routine CI/CD or operator calls trigger false positives | `/readiness` marks controls `needs_configuration` and Terraform output lists missing variables |
| Azure Monitor Log Alerts v2 `P2D` (48h) ceiling or empty 14-day baselines | `al-04`, `al-19`, `pq-01`, `ex-03`, `ex-08`, `ex-09`, `ex-10` | Native Azure Monitor KQL alerts compare against a 48h baseline (`P2D` max); full 14-day baselines and >48h stopped-app tracking require FDAI PostgreSQL observer or Microsoft Sentinel (`P14D`) | Surfaced via `prereq_azure_monitor_log_alert_p2d_limit`, `baseline_warmup` advisories, and `warming_up` control state |
| Missing Entra ID P2 license or Tenant-level Entra Diagnostic Settings | `al-12`, `ex-01`, `ex-02`, `ex-07`, `ex-08`, `ex-13..15` | `AADUserRiskEvents`, `SigninLogs`, `AuditLogs` (including tenant-root `elevateAccess`), and SP/MI sign-in tables stay empty (cannot be deployed by subscription Policy) | 24h table silence marks controls `degraded_telemetry_silence`; tenant prerequisites listed in `/readiness` and Terraform outputs |
| Entra Conditional Access MFA policy disabled | `ex-02` | Single-factor logins are detected, not preventively blocked | Listed in `ex-02` external prerequisites |
| Pre-existing resources not remediated by Azure Policy DINE (6 policies) | `pq-01`, `pq-03`, `ex-09`, `ex-10` | DINE attaches diagnostics only to new resources until Remediation Tasks run | DINE MI receives `Monitoring Contributor` + `Log Analytics Contributor`; run one-time Remediation Task per policy (Activity Log, App Service, Slots, Function Apps, Key Vault, AOAI) |
| Azure Firewall diagnostics / VNet Flow Logs (`NTANetAnalytics`) not enabled | `ex-04` | Outbound egress tables empty (`AZFW*`, legacy `AzureDiagnostics`, `NTANetAnalytics`) | 24h table silence watchdog + `prereq_network_egress_telemetry` and `egress_paths_unwatched` advisories |
| Defender cost-opt-in plans (`AppServices`, `AI`) or Continuous Export disabled | `ex-11`, `al-17` | Native Defender detections and `SecurityAlert` KQL rule (`ex-11-defender-high-medium-alerts`) stay idle | Surfaced in Terraform `mandatory_35_monitoring_readiness_warnings` and `/readiness` |
| `EX-06` Shadow/DryRun, `enable_mandatory_cost_runbook_rbac=false`, private Automation PE/DNS, or budget lag | `ex-06` | Runbook validates dry-run only until RiskGate approval + Custom RBAC + separate Webhook/`DSCAndHybridWorker` PEs (`privatelink.azure-automation.net`) or Hybrid Worker are enabled; billing lags hours | Surfaced in Terraform outputs and `/readiness`; rely on 5m usage metrics for immediate spikes |
| `mandatory_policy_enforcement_mode = "Audit"` (vs `"Deny"`) | `al-08`, `al-10`, `al-18`, `ex-04` | Non-compliance is recorded in Azure Policy without blocking resource creation (`Deny` on `GuardWebAppVnetRouteAll` also blocks non-VNet-integrated sites) | Surfaced in Terraform outputs; promote to `"Deny"` after audit soak |
| `FDAI_DATABASE_URL` / `FDAI_STATE_STORE_DSN` unset, invalid DSN, or both webhook auth paths unset | `al-05`, `pq-01`, `pq-02`, `al-01..20` | ARG snapshots and baselines reset on restart; invalid PG DSN degrades persistence; if neither `FDAI_MANDATORY_WEBHOOK_TOKEN` nor Entra `OperatorAuthenticator` JWT is configured, webhooks fail with HTTP `503` | Live missing webhook auth escalates to a `Blocker` (`overall_status = blocked_by_configuration`) and elevates affected controls in `/readiness` and Console UI; wire `mandatory_monitoring_core_service_config` into `infra/services/core-control-plane` |
| Subscription Activity Log not readable directly, and not routed to a readable listed workspace | All Activity Log-driven controls | The affected subscriptions abstain (`activity_log_not_routed`, `activity_log_workspace_unreadable`); a truncated Log Analytics result abstains the cycle (`la_result_truncated`) | `/status` coverage counters and the `activity_log_coverage_gap` `Warning` advisory; list the workspace in `mandatory_log_analytics_workspaces`, grant `Log Analytics Reader` and subscription `Reader`/`Monitoring Reader`, or fix routing in the customer landing zone |
| Azure subscription Activity Log Alert hard quota (100 rules max) | `al-01..32` | Baseline deploys 36 rules covering 118 operations (plus 1 EX-06 autoscale scale-up alert when the cost runbook module is enabled); a subscription with more than 63 other Activity Log Alerts fails `terraform apply` with `QuotaExceeded` (limit cannot be increased), and the DINE policy deploys the same 36 rules into every other subscription in scope. Moving from the earlier 58-rule set can need up to 94 slots at once, so free capacity first when more than 6 other rules exist | Surfaced via `prereq_activity_log_100_rule_quota` in `/readiness` and `mandatory_35_monitoring_readiness_warnings`; verify that at most 63 other rules exist before applying |

## IaC routing, guardrails, and cost alerts

| Area | Terraform surface | Behavior |
|---|---|---|
| Activity Log Alert DINE | `enable_mandatory_activity_log_alert_dine` (default `true`, requires `enable_monitoring`), `mandatory_dine_alert_resource_group_name` | `DineMandatoryActivityLogAlerts` deploys the Activity Log alert set into every subscription in scope. It never deletes rules that an earlier version created there; remove those by hand (current rules carry the `fdai_rules_digest` tag). Rules, `al-NN` naming, and routing are single-sourced from the `mandatory-activity-log-alerts` module (`dine_baseline` output with a digest tag, so Terraform-managed alerts count as compliant). The resource group (default this deployment's name) must already exist in every target subscription. |
| NSG inbound guardrail | `mandatory_nsg_open_inbound_policy_effect` (`Audit` default, `Deny`, `Disabled`) | Flags inbound Allow rules from `*`, `Any`, `Internet`, or `0.0.0.0/0` (child and inline rules). |
| Management Group rollout | `mandatory_policy_management_group_id` (default `null`) | Assigns the initiative at Management Group scope for every descendant subscription; `null` keeps the subscription assignment. |
| Event Hub export | `mandatory_activity_log_event_hub_authorization_rule_id`, `mandatory_activity_log_event_hub_name` | Optional second Activity Log DINE destination beside Log Analytics. |
| Hard-deny guardrails | `mandatory_enforce_hard_deny_guardrails` (default `true`) | Keeps the public IP, Storage shared key, `publicNetworkAccess`, and Key Vault purge-protection Deny assignments enforced; `false` is an explicit opt-out to `DoNotEnforce` and raises an `INFO [al-10]` warning. |
| AL-17 / AL-18 routing | `mandatory_native_unfiltered_al17_al18_to_critical` (default `true`) | Native alerts cannot filter `requestbody`, so `false` demotes them to the medium group while filtered KQL rules (`pricingTier == Free`, `allow == true`) keep paging critical. |
| Scheduled queries | `mandatory-scheduled-queries`, `mandatory_log_analytics_workspaces` | Filtered `al-17` / `al-18` KQL, an `ex-10` dynamic `AzureOpenAIRequests` alert on `StatusCode` 401/429, and the `PQ-02` / `PQ-02b` CI/non-CI split; one 22-rule set per listed workspace ([Multi-workspace coverage](#multi-workspace-coverage)). |
| Action Groups | `security_medium_action_group_id` output; `mandatory_logic_app_receiver_resource_id`, `mandatory_logic_app_receiver_callback_url` | A dedicated `security_medium` group (Teams + FDAI webhook, no SMS) replaces the generic group for medium alerts. An optional Logic App receiver attaches to critical and medium groups; both values are set together. |
| Budgets | `mandatory_budget_forecast_thresholds` (default `[50, 80, 100]`), `budget_forecasted_alert_thresholds` | The EX-06 subscription budget sends Forecasted notifications per threshold plus a fixed 100% Actual one (Azure max 5). The resource-group budget adds the same forecast ladder to its 90% / 100% Actual alerts. |
| EX-06 usage spikes | `mandatory_monitored_vm_ids`, `usage_spike_alert_sensitivity`, `enable_app_service_scale_out_alert` | Dynamic AOAI `AzureOpenAIRequests` surge, optional VM `Percentage CPU` surge, and an Autoscale `Scaleup/Action` Activity Log alert, all routed to FDAI RiskGate. |

Alert rules use the `azapi` provider for grouped conditions, so run `terraform init` again after
upgrading.

`tftest` suites cover the policy initiative, Activity Log Alert routing, scheduled query routing,
security Action Groups, budgets and usage alerts, and Defender plans.

## Multi-subscription rollout pattern

For multi-subscription Landing Zones, set `mandatory_policy_management_group_id` to assign the
`mandatory_monitoring_baseline` Azure Policy Initiative at Management Group scope (starting with
`mandatory_policy_enforcement_mode = "Audit"` and promoting to `"Deny"` after soak). The Activity
Log Alert DINE policy then deploys the alert set into each subscription, pointing at
the central security Log Analytics workspace and FDAI Action Groups; pre-create the alert resource
group and run a Remediation Task for existing subscriptions. Register target subscriptions in the
Hub Control Plane observer. When subscriptions already send Activity Log to existing central
workspaces, list those workspaces in `mandatory_log_analytics_workspaces` instead of adding
diagnostic settings ([Multi-workspace coverage](#multi-workspace-coverage)).

## Known limitations

- **Paths not yet proven on real Azure:** Event Hub delivery and the results of the extended-tier KQL.
  Azure accepts every native alert rule and scheduled query of this baseline. Verify the rest in a test
  subscription first.
- **AL-02 caller:** Azure records a publishing credential read as
  `Microsoft.Web/sites/ListPublishingCredentials`, without a caller or an IP address. An alert rule cannot
  use that name, so only FDAI polling and the scheduled queries report the read. FDAI reports every read,
  because it cannot match the caller to the approved list.
- **AL-03 settings reads:** in a live test, Azure wrote no Activity Log record for a direct read of
  application settings (`Microsoft.Web/sites/config/appsettings/list`), so FDAI cannot report it.
- **Request bodies:** a rule that needs the body cannot judge a write when Azure omits it. How often each
  resource type omits it is not measured on real Azure.
- **PQ-02 native slot check:** the native rule cannot tell a new slot from an update. A write by a
  non-CI/CD caller alerts unless the slot name is in the approved list.
- **PQ-03 deployment log:** `AppServiceAuditLogs` records every publishing sign-in, so the observer does
  not filter it by protocol.
- **AL-14 omitted categories:** a diagnostic setting that drops a category instead of disabling it is not
  reported.
- **EX-01 native rule:** the native query is simpler than the engine. The engine makes the full decision.
- **EX-04 DNS threshold:** the native DNS query threshold is fixed at 10.
- **PQ-02 peering and routes:** VNet peering and route table drift are not collected.
- **EX-06 cost spikes:** cost-tier evaluation receives budget percentages only through budget
  alert webhooks; the lanes do not poll Cost Management.
- **EX-04 `vnetRouteAllEnabled`:** the App Service route-all flag is not collected by the live
  lanes yet.
- **Kudu listing depth:** the Kudu probe reads only the top-level entries of each probed folder and does not
  recurse into subfolders.

## Related docs

| To learn about | Read |
|---|---|
| Core detection loop and Findings contract | [observability-and-detection.md](observability-and-detection.md) |
| Near-real-time Azure ingestion paths | [near-real-time-detection-paths.md](near-real-time-detection-paths.md) |
| Governance rules and exemption tiers | [rule-governance.md](rule-governance.md) |
| FDAI Constitution and seven safeguards | [fdai-constitution.md](../architecture/fdai-constitution.md) |
