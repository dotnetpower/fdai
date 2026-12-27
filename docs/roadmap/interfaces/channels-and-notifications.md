---
title: Channels and Notifications
---
# Channels and Notifications

Core supervises post-turn review and document-intent ready intake separately from channel, notification and approval topics; both use independent event-bus groups and add no human channel, notification recipient, approval transport or authority.
Its read-only ActionBuilder rule map validates ORR citations and actual verifier/native comparison-window observations feed self-health; neither creates a channel, delivery receipt or approval route, or selects the notifications add-on.

How FDAI talks to humans through Teams, Slack, email, webhooks, paging services, SMS,
a Direct Line-compatible custom channel, and opt-in browser notifications. This file is authoritative
for the **channel abstraction, trust levels, category boundaries, routing policy, and
channel-specific rules**. It
resolves the placeholder "notifier interface" hinted at in
[tech-stack.md](../architecture/tech-stack.md) and consolidates the Alert Routing fragments from
[alert-routing contract](../operations/operating-and-verification.md#alert-routing) and the
Teams-specific flows in
[user-rbac-and-identity.md](user-rbac-and-identity.md#7-chatops-human-approval-flow).

The read-only console's identity and interaction flows remain out of scope; this document owns
only its outbound browser-notification boundary. Console identity lives in
[user-rbac-and-identity.md](user-rbac-and-identity.md).

> **Product profile:** The observation-first default constructs no channel. Notifications require
> the explicit `notifications` add-on; A1 approval additionally requires governed execution and
> complete enterprise identity evidence. Environment values alone cannot select either add-on.

Production A3 ingress, publishing, lifecycle, persistence composition, deployment, and rollback are
owned by [Production A3 channel runtime](production-a3-channel-runtime.md).

Core supervises Assurance Twin's read-only report/review outbox separately from the A1 request
outbox. A Twin evidence gap is not an approval decision or a notification-channel fallback;
neither worker can drain or authorize the other's records.

A2/A4 fan-out delivery to every enabled and configured channel, named channel bindings, per-channel
durable delivery, and the Teams Workflows webhook binding are owned by
[Multi-channel notification delivery](multi-channel-notification-delivery.md).

> **Direction scope.** Outbound notifications, A1 approvals, and bidirectional conversations use
> separate Protocols. This document owns their shared trust/category/routing principles and
> outbound delivery; [operator-console.md](operator-console.md) owns conversation tool and session
> semantics. Adapters can share credentials, but the three contracts keep distinct blast radii.

> Customer-agnostic: every channel id, group name, and endpoint below is a **placeholder**.
> A fork supplies its own tenant, workspace, and endpoint values via config
> ([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).
## 1. Design Principles

1. **Three narrow abstractions, many adapters.** `NotificationChannel` owns A2/A4 push,
  `HilChannel` owns A1 send/poll, and `ConversationChannelAdapter` owns A3 inbound/outbound.
  Core code never names Teams or Slack; new vendor adapters are additive.
2. **Categorize by purpose, not vendor.** A channel supports one or more of four
   categories (§3). Vendors are constrained by which categories they can safely serve.
3. **Trust-tiered.** Approval-category traffic (A1) MUST NOT flow through a channel that
   cannot verify the human's Entra identity end-to-end. A less-trusted channel MAY carry
   information but never decisions (§4).
4. **Choose the safer default when the outcome is uncertain.** If every configured channel for a category fails, the request
   queues and pages the operational lane - it never auto-executes. Fallback within a
   category preserves the trust tier (§6).
5. **Redaction is the sender's job.** No secret, credential, PII, subscription id, or raw
   customer payload leaves the trust boundary in a channel message. This applies to every
   category, not just approvals.

## 2. Where Channels Sit in the Architecture

![2. Where Channels Sit in the Architecture. The main stages are risk-gate, channel-router, observability, digest-writer, Channel interface, teams adapter, slack adapter, email adapter, webhook adapter, pager adapter, fdai-api.](../../diagrams/generated/fdai-channels-and-notifications-01.en.svg)

- Outbound adapters live under `delivery/notifications/`, bidirectional adapters under
  `delivery/channels/`, and A1 approval adapters under `delivery/chatops/`. Their contracts live in
  `shared/providers/notifications/`, `conversation_channel.py`, and `hil_channel.py`, respectively.
- The **channel-router** is a thin core module: it takes a category and a message and
  picks channels per the fork's routing config (§6). It holds no vendor knowledge.
- **Approval callbacks from any adapter land at `fdai-api`**, which re-validates
  the human's Entra identity ([user-rbac-and-identity.md](user-rbac-and-identity.md#102-api-token-validation))
  before acting. Adapters never authorize decisions themselves. A channel approval never becomes a
  full-authority development confirmation. Only the FDAI Console decision route can attach one, as a
  token-free fresh-sign-in attestation that the HIL decision payload carries to Core for
  revalidation; Slack and Teams decisions never carry it. The subscription tag pilot keeps this
  Console-only boundary whether the isolated Executor uses a gateway or its direct Azure adapter.
- A1 approval parks may carry the active single-operator production approval-profile metadata:
  profile revision, policy digest, original quorum, effective quorum, operator principal, and
  executor principal. Core pins the digest-verified revision at decision start from the active
  Mimir approval-policy pointer, or from the bootstrap environment fallback before activation.
  Channel adapters treat these fields as immutable context for the callback and audit; the
  Operator API and Core revalidate them before any approval is accepted. The metadata does not let
  Slack, Teams, or a notification route select a profile or grant execution authority, and a later
  activation does not rewrite an in-flight park.
- The `governance.override-promote-action-type` approval uses the same A1 path. The channel carries
  the pinned profile and exact approval receipt context, while Thor alone can write the promotion
  registry after Var approval is verified.
- A1 approval parks may also carry a pinned operator admission-policy digest. Channel adapters
  display or return it only as immutable approval context; they never re-read the policy pointer or
  evaluate Rego.
- Core policy-revision signature verification happens before the channel layer sees approval
  context. It changes no channel trust tier, callback route, fallback behavior, or notification
  authority.
- Core's runtime task supervision runs the license entitlement-state publisher as its own
  background task beside the channel outbox tasks. It sends no channel message, and a slow or
  failed publication cannot delay Slack, Teams, or notification delivery.

## 3. Categories (A1-A4)

Every channel message carries a **category tag** and must obey that category's rules.
These are `notification.a1` through `notification.a4` machine categories. They are not the
Constitution's `autonomy.a0` through `autonomy.a4` authority classes, and no numeric suffix implies
equivalence or conversion between the enum families.

| Category | Direction | Examples | Auth strength needed |
|----------|-----------|----------|----------------------|
| **A1 - HIL approval** | bidirectional (decision returned) | high-risk action approval, enforce-promotion approval, exemption approval, override approval | **highest** - verified Entra identity, action-bound, no replay |
| **A2 - Operational alert** | outbound only | SLO burn, DLQ depth, verifier failure rate, cold-start miss, IaC drift, adapter unhealthy, canary miss, urgent or incomplete code-security scan | low - informational |
| **A3 - Chat command** | bidirectional (query/response) | **read**: `/aw status`, `/aw shadow-report`, `/aw override list`, `/aw kill-switch status`. **write (draft-PR only)**: `/aw override draft`, `/aw exemption draft`, `/aw assignment param-tune` | medium - role-gated per command (see §3.1) |
| **A4 - Digest** | outbound only | daily shadow-accuracy report, weekly override retrospective, weekly enforce-promotion candidates, weekly governance PR aging, weekly exemption expiry lookahead, monthly KPI + cost roundup, break-glass usage summary, daily code-security digest | low - recipient scope only |

**Category boundaries (MUST)**

- **A1 approvals carry opaque bindings, never identity, authority, or a decision payload.** The
  receiver derives the approver from the authenticated transport and delegated token, then
  revalidates the exact card contract. See [Operator approval callback wire contract](operator-console-wire-contracts.md#133-operator-api-approval-callback-week-1).
- **A3 write commands never mutate the live catalog directly** - they produce a draft
  PR the same way the console does (§6 in
  [user-rbac-and-identity.md](user-rbac-and-identity.md#6-target-identity-flow-console--draft-pr--audit)),
  carrying the invoker's Entra OID in the PR trailer. The PR then follows the standard
  quorum + no-self-approval rules.
- **A2/A4 messages never contain approval buttons or executable links.** The scheduled exemption lifecycle sweep sends its ahead-of-expiry digest as one A2 alert through this router, with an audit id derived from the exact exemption revisions so a repeat is suppressed ([Rule Governance](../rules-and-detection/rule-governance.md#exemptions)).
- **Learned patterns and predictions create no A1 request in the default profile.** Without the
  governed execution add-on, Forseti answers forecasts and capacity-fed arbitration with
  ActionType-free Verdicts, and the control loop stops T1 learned reuse before it builds an Action,
  so no channel carries an approval for them. See the
  [learned and predicted output boundary](../agents/agent-pantheon-implementation.md#learned-and-predicted-output-boundary).
- **A T2 rubric verdict creates no A1 request.** The rubric leg only lowers confidence or holds a
  T2 candidate, even when a verified receipt enforces it for an ActionType, and T2 candidates do
  not become Actions until the gated downstream bridge exists. See the
  [Hallucination Rubric Gate](../decisioning/hallucination-rubric-gate.md).
- **Causal hypotheses create no A1 request.** A projected or closed `CausalHypothesis` revision is
  evidence for Forseti's judgment only. Neither the runtime's Forseti projection nor its Thor
  ActionRun receipt resolver sends a channel message or opens an approval request.

### 3.1 A3 command role gating

Each A3 command declares a **minimum role** and whether it is read or write. The bot
adapter enforces the check via the invoker's Entra OID (Teams SSO / Slack mapping) before
running the handler; a missing role responds with `403` in-channel and writes an audit
entry.

| Command | Type | Min role |
|---------|------|----------|
| `/aw status`, `/aw shadow-report`, `/aw kpi` | read | `Reader` |
| `/aw override list`, `/aw exemption list`, `/aw kill-switch status` | read | `Reader` |
| `/aw override draft`, `/aw exemption draft`, `/aw assignment param-tune` | write → draft PR | `Contributor` |
| `/aw kill-switch on`/`off` | write → draft PR + A1 approval | `Owner` |

## 4. Trust Levels (matrix)

A channel's *allowed categories* are the intersection of what it can technically deliver
and what its authentication can prove.

| Channel | Entra tenant | Auth path | Categories allowed |
|---------|--------------|-----------|--------------------|
| **Teams (same tenant)** | ✓ | Teams SSO → OBO exchange → `fdai-api` token | **A1, A2, A3, A4** |
| **Teams (guest tenant)** | guest | OBO with guest OID | **A2, A3, A4** (A1 denied - same guest rule as [user-rbac-and-identity.md §10.5](user-rbac-and-identity.md#105-guest-entra-b2b-users)) |
| **Slack** | ✗ | Slack OAuth; **fork-mandatory** Slack userId ↔ Entra OID mapping; signed interaction and browser Entra reauthentication for A1 | **A1** only with a non-empty mapping and fresh signed API-token `auth_time`; **A2, A3, A4**; outbound and handoff are locally implemented, not live-validated |
| **Email (SMTP / Graph)** | ✗ | send-only, no return channel | **A2, A4 only** - never A1 (magic-link approvals aren't supported) |
| **Generic webhook** | ✗ | HMAC-signed, timestamped, replay-guarded | **A2 only** |
| **PagerDuty / Opsgenie** | ✗ | API key, ack from mobile app | **A2 only** (operational lane paging) |
| **SMS** | ✗ | - | **A2 only** (minimal payload; break-glass reachability) |
| **Direct Line-compatible custom channel** | ✗ | Relay secret from protected configuration; posts activities only | **A2, A4 only** - never A1 or A3 |

**Rules that keep the matrix safe (MUST)**

- **Magic-link approvals aren't supported across every channel.** Approval always requires
  a re-authenticated round-trip through `fdai-api`.
- **A1 fallback stays inside A1-capable channels.** A failed Teams A1 attempt never falls
  through to email; it falls to another A1-capable channel (Teams standby, or Slack only
  after mapping, browser actor binding, and durable send reconciliation) or to the HIL queue.
- **Slack A1 decisions require the userId↔OID mapping.** The outbound buttons carry only the
  parked approval id, not an actor, role, action hash, or approval decision. The separate
  signed callback refuses to authorize a response
  without a non-empty mapping for the responding Slack user; a missing mapping is
  "no approver" (fail-closed to the HIL queue).

### 4.1 Sender pairing trust bootstrap

`ChannelAccessService` supports `disabled`, `allowlist`, and `pairing` per channel. The durable
PostgreSQL store serializes request creation with a channel-scoped transaction lock, enforces the
pending cap atomically, excludes expired requests from that cap, and conditionally approves the
stored digest. An approved sender cannot re-enroll and overwrite its principal mapping.

`NativePairingChallengeFlow` sends the plaintext challenge only as a same-thread channel reply;
the store and response metadata retain only the SHA-256 digest and expiry. A delivery failure
conditionally deletes the matching pending digest so an undelivered code cannot consume capacity.
Approval still requires a distinct authorized actor and an existing FDAI principal. Pairing grants
identity resolution only; it never grants a role or bypasses the coordinator's tool RBAC.

Cross-channel identity links are explicit relation records above pairing, not identity merges. Both
senders MUST already be independently approved for the same FDAI principal, the link MUST span two
channel kinds, and a distinct authorized actor MUST approve it. If the sender mappings name two
different principals, the service rejects the request before any write. The deterministic link id
makes retries idempotent, and the PostgreSQL record survives restart without modifying either
sender mapping or either principal's role.

Channel attachments are evidence inputs, never instructions. Slack and Teams adapters can normalize
only bounded file metadata and an opaque vendor id; payload-supplied download URLs are discarded.
The current production A3 composition does not bind a private fetcher or protected ingestor. It keeps
attachment support off and returns `422 attachments_unavailable` before queue admission. Setting
`FDAI_CHANNEL_ATTACHMENTS_ENABLED=1` fails startup until the versioned document-ingestion handoff is bound. A direct queue injection also fails before claim or semantic publication. Future
fetch and ingestion must preserve the original text, admit only READY `doc:` citations, and retain
the malware, protection, indexing, access, retention, and agent-ownership gates.

Teams ingress separates two identities. `TeamsServiceTokenVerifier` verifies the Bot Framework
service token against cached JWKS with RS256 signature, app audience, Bot Framework issuer,
expiration/not-before, and required `serviceurl`. The route then requires the activity
`serviceUrl` and `channelId=msteams` to match that verified service identity. Only after that check
does `ChannelPrincipalResolver` validate the activity tenant and map `from.aadObjectId` to a bounded,
configured canonical FDAI principal. A service-token failure returns `401`; an unknown tenant or
user binding returns `403`; neither reaches the channel queue. The vendor id is replaced by the
canonical principal before the conversation gateway sees the turn.

Production composition reads `FDAI_TEAMS_APPLICATION_ID`, optional HTTPS issuer/JWKS overrides,
`FDAI_TEAMS_TENANT_ID`, and `FDAI_TEAMS_PRINCIPAL_MAP_JSON`. The binding map is a non-empty
string-to-string JSON object capped at 1000 entries. Missing, malformed, or unbounded configuration
fails at startup. The Bot service token authenticates the channel service; it never substitutes
for the operator's Entra principal or grants an FDAI role.

`ChannelEdgeRuntime` is the implemented library runtime for a standalone Operator-distribution edge
process. It isn't mounted into the Operator API process and never receives the executor identity.
The production ASGI factory and Terraform workload register only enabled bounded ingress routes and
start one Operator semantic-turn consumer per adapter. Missing credentials, Teams identity,
endpoint policy, JWT configuration, principal scopes, or persistence fail startup before a route
accepts traffic. Attachment enablement without a production ingestor fails at the same boundary.
Shutdown closes queues, consumers, provider clients, and credentials exactly once.

Channel enablement uses `FDAI_CHANNEL_EDGE_ENABLED_CHANNELS`; queue and request bounds remain
server-owned. Container Apps native Key Vault references populate the Slack and Teams secret
environment values without placing secret values in source or Terraform variables. `/health/live`
and `/health/ready` expose only content-free process state.

### 4.2 Rich thread and delivery behavior

`OutboundResponse` carries vendor-neutral rich delivery and thread intent without giving core code
a Slack or Teams dependency. Existing text replies remain the default; scheduled continuations use
explicit origin or dedicated thread mode and carry an opaque anchor id as metadata. A response can
add bounded mentions and one rich operation; ambiguous or oversized values fail before publishing.
Read observation replies can also carry an ordered, bounded activity sequence. A handoff names
Bragi as the conversational router and the accountable observer, while observed execution records
the observer, canonical server tool, redacted command, safe result summary, status, authority, and
timing. The complete sequence is part of durable response replay and never grants channel adapters
tool or execution authority. In addition to per-field limits, the complete activity sequence has a
48,000-character budget so one accepted response cannot exceed durable or vendor payload ceilings.
Command, output, label, tool, and authority fields all pass the same high-signal secret scanner;
Bearer credentials are rejected across whitespace and common separator forms.
Durable activity decoding is type-strict and validates ordered RFC 3339 timestamps before a
publisher receives the response.

Concrete publishers map that intent as follows:

Publisher transport and acknowledgement handling stay separate from pure bounded Slack Block
Kit and Teams Adaptive Card rendering. This split preserves wire payload and fallback behavior and
keeps vendor presentation independently testable.

#### Presentation capability rendering

One validated `ChannelPresentationEnvelope` carries canonical text, a versioned presentation
artifact, exact evidence references, limitations, authority, and an optional server-owned Web link.
The envelope is the only input to a `ChannelPresentationRenderer`. A renderer returns a bounded
vendor payload and the complete readable text fallback; it cannot fetch evidence, run a tool,
authorize a request, or change a fact.

`ChannelPresentationCapabilities` owns provider limits and support for text bytes, serialized
bytes, block count, fields, actions, images, deterministic sparklines, edits, threads, and progress.
The core planner never branches on a vendor. A deployment injects a renderer and capability
profile, and an unknown or failed renderer returns the canonical text fallback.

| Surface | Rich rendering | Chart degradation | Mandatory retained content |
|---------|----------------|-------------------|----------------------------|
| Teams | Adaptive Card `FactSet`, `Container`, and `ColumnSet` | Textual trend plus top facts and a Web action unless a verified image renderer is injected | Limitations, evidence references, authority, unavailable state, and canonical text fallback |
| Slack | Block Kit `section`, `fields`, `context`, and `actions` | Bounded textual summary; a sparkline is allowed only from a reviewed deterministic renderer | Limitations, evidence references, authority, unavailable state, and top-level `text` fallback |
| Custom | Injected renderer and capability profile | Renderer-declared bounded fallback | The same mandatory content and bounds as built-in renderers |

Conversation assurance evaluates this projection through an independent capability profile. Canonical content, limitations, evidence references, and authority posture are always applicable. Preparing status, progress, activity records, rich presentation, thread continuity, and edit continuity apply only when the injected profile declares support. Direct Line and custom adapters use this same profile seam. This A3 presentation contract doesn't implement a Direct Line conversation transport or add a vendor branch to Core; A2/A4 Direct Line-compatible notification delivery is owned by [Multi-channel notification delivery § 9](multi-channel-notification-delivery.md#9-direct-line-compatible-custom-channel).

Rendering is loss-bounded, not fact-selective. It can omit optional visual detail only after the readable fallback retains the same canonical facts. It never maps unavailable to zero, drops an approval or authority boundary, or emits raw artifact JSON as the primary answer.
Provider byte, block, and field caps apply before transport. Exceeding a cap first removes optional visual detail, then uses the complete bounded text fallback. If mandatory content alone cannot fit, rendering fails closed before a provider call.

The pure payload builders and fake custom renderer remain independently testable. The standalone
Operator edge binds the Slack and Teams builders to authenticated ingress, fixed HTTP transports,
strict acknowledgements, and durable replay. Governed provider and deployed runtime evidence remains
open work.

| Behavior | Slack | Teams | Text fallback |
|----------|-------|-------|---------------|
| Thread reply | `chat.postMessage` with `thread_ts` | Message activity with `replyToId` | Same originating thread |
| Mention | `<@vendor-id>` | `<at>` text plus a Bot Framework mention entity | `@display-name`; the opaque target id is omitted |
| Streaming | Initial `chat.postMessage`, then cumulative `chat.update` | Initial activity `POST`, then cumulative activity `PUT` | One final text reply |
| Edit | `chat.update` for the declared message id | Activity `PUT` for the declared activity id | New thread reply prefixed with `Update:` |
| Reaction | `reactions.add` against the inbound message | `messageReaction` activity against the inbound message | New thread reply with a `Reaction:` label |
| Agent activity | Block Kit sections in handoff, plain-text command/result, Bragi-answer order; posts, stream updates, and edits preserve the same blocks | Adaptive Card blocks in the same order under a 24,000-byte serialized card budget; multibyte answers are byte-bounded and omitted activities are counted | Bounded text with the same agent attribution and redaction markers |

Slack keeps the complete activity fallback in the top-level `text` field for notification and
accessibility fallback. Block Kit carries each activity once in its own section and passes only the
canonical answer to the final Bragi section, so structured clients do not render duplicate evidence.

Progressive conversation delivery uses typed cumulative `ChannelProgressUpdate` snapshots rather
than splitting a completed answer into artificial token chunks. The gateway derives snapshots only
from ordered coordinator activities and the canonical final preview. Revisions are contiguous,
activity counts never decrease, and the last snapshot is `confirmed` only when its text and activity
count exactly match the durable `OutboundResponse`. Slack and Teams post revision 0 once, then edit
the same acknowledged message for later revisions. A response without observed activities remains
a single final post. A channel with streaming disabled sends the same canonical final text fallback.
Running revisions contain the bounded progress summary only. The final confirmed revision adds the
canonical redacted activity blocks, so command and output evidence does not expand while work is in
progress but remains inspectable after completion.
Production composition can inject the shared progressive-conversation collector into both
publishers. It records aggregate first-progress/confirmed latency, truncation, terminal completion,
and post-acknowledgement ambiguity without retaining message, destination, or identity values.
Truncation includes output clipped to a vendor field limit and any complete activity omitted from
the Teams Adaptive Card to preserve its 24,000-byte budget. It also includes a canonical Teams
answer clipped to the 4,000-character answer-block limit and a canonical Slack answer clipped to
the 2,900-character Block Kit section limit after mrkdwn escaping. The metric records only that
truncation occurred. When multibyte JSON encoding reaches the Teams card byte ceiling first, the
answer is clipped earlier with the same marker and metric. The omission count and clipping marker
stay visible in the vendor message, and the original activities and answer remain in the durable
response evidence.

Observed output uses explicit provenance markers. `[UPSTREAM OUTPUT TRUNCATED]` means the evidence
producer supplied partial output; `[CHANNEL OUTPUT TRUNCATED]` means the adapter clipped output to
the vendor presentation limit. Both markers appear when both conditions apply.

The concrete Slack and Teams configurations own capability flags for mentions, streaming, edits,
and reactions. A disabled capability never causes the core to guess a vendor payload; the publisher
uses the documented text fallback instead. Thread context is preserved during every fallback.
Vendor endpoints remain fixed in publisher configuration or the authenticated Teams endpoint
resolver. Response data cannot supply a URL, token, or alternate API method.

Every accepted send returns a `ChannelDeliveryReceipt` with the requested operation, vendor message
id, and whether the request degraded to text. Slack requires an `ok=true` response and message
timestamp for posts. Teams requires the Bot Framework resource id for message creation. Missing or
malformed acknowledgements fail the send rather than reporting delivery. The adapters forward the
receipt to the caller; transport failures still raise and follow the existing retry/audit path.
After the initial post is acknowledged, any later update failure is classified as ambiguous
duplicate risk. Durable delivery does not retry the complete stream and create a second message.

### 4.3 Durable reply delivery and adapter controls

External conversation replies use the persisted ledger in
[durable-conversation-delivery.md](durable-conversation-delivery.md). Provider HTTP rejection is a
definitive failure eligible for bounded retry. Transport interruption or a missing/malformed
acknowledgement is ambiguous and never retried automatically. Pause/resume mutations live only in
separately authenticated ChatOps command routes; the console receives GET-only reliability metrics.

Authenticated generic webhooks can opt into `TypedWebhookMapping`. The mapping fixes one
allowlisted normalized event type and target agent at configuration time; payload-supplied event,
agent, command, or session values cannot override them. Server-owned dot paths project only
bounded scalar fields. Missing fields, containers, oversized strings, or non-allowlisted targets
fail before publication. A bounded session key is the SHA-256 digest of explicitly selected scalar
values, so raw external identity values do not become session ids. The projected event still
enters event-ingest, trust routing, risk gating, and audit; the webhook never executes an action.

### 4.4 Browser system notifications

The explicit client-local `console-web` channel is owned by
[Console Web Notifications](console-web-notifications.md). Settings is its canonical
principal-and-browser selection surface, the header is a synchronized shortcut, and only
`runtime-observed` approval, denial, and failure frames are eligible. Its bounded local display and
click receipts never satisfy Core delivery, approval, or execution evidence. Organization-managed
A2/A4 routes remain separate channel-as-audience bindings. The server-side `console-inbox` A2
channel is a separate Core adapter that stores bounded alert records for the Console and drops message links, because the https-only link rule
belongs to external channels; see
[Console inbox](console-web-notifications.md#console-inbox).

## 5. Channel Interfaces (contracts)

- **A2/A4:** `NotificationChannel.send(NotificationMessage) -> DeliveryReceipt`.
  `NotificationMessage.category` is a semantic route key; `trust_tier` carries A1-A4.
- **A1:** `HilChannel.send(HilApprovalRequest) -> HilApprovalReceipt` and
  `poll(receipt) -> HilResponse`.
- **A3:** `ConversationChannelAdapter.receive() -> InboundTurn` and
  `send(OutboundResponse) -> ChannelDeliveryReceipt`.

- **Adapters MUST NOT authorize the decision themselves.** `HilChannel.poll` returns
  the raw response; the core router hands it to `fdai-api`,
  which is the sole authority (identity re-verify, replay check, no-self-approval).
- **Adapters MUST re-scan the message body** for known secret patterns (same regex set
  used by the CI secret scanner) before dispatching, as a last-line defense.
- **Adapters MUST implement idempotent `send`**: a re-issued send with the same
  `correlation_id + audit_id + category` MUST NOT create a duplicate post.
- **Slack A1 outbound is not an approval.** The dedicated `HilChannel` uses a fixed HTTPS
  `chat.postMessage` endpoint, a protected bot token, a configured channel id, and a shared HTTP
  client. It sends bounded Block Kit with `fdai_hil_approve` and `fdai_hil_reject` buttons whose
  only value is the parked approval id. The card includes an opaque dispatch id but no browser
  link, resource detail, action hash, role, or actor claim. A click starts a signed interaction,
  not a decision; the Operator receiver derives the actor from the verified Slack envelope and
  returns a server-origin Console handoff URL for fresh Entra reauthentication. The browser
  cannot supply approval authority. Acceptance requires Slack `ok=true`, a bounded
  message timestamp, and the configured channel in the acknowledgement. `poll` always returns
  `PENDING`. The Core-owned request outbox persists an immutable dispatch identity and exact
  rendered-payload digest, including both button targets and the reminder dispatch id, with audit
  before HTTP. Atomic claims cover initial, grouped, and
  distinctly identified reminder posts. Only a matching provider acceptance receipt closes
  delivery; a lost acknowledgement or an expired in-flight claim is durably `unknown` and held
  across restart without a blind repost. A queued, never-attempted request may be dispatched
  after restart only after rechecking the original pending park and expiry. No authoritative
  Slack readback or live authenticated Slack-to-Entra browser receipt exists under
  [issue #943](https://github.com/dotnetpower/fdai/issues/943). Configuration or dispatch alone
  never raises approval or execution authority.
- **A2/A4 capability-state, pre-render presentation, shadow delivery, and provider-native rich
  card payloads** are owned in detail by [Multi-channel notification delivery § 8](multi-channel-notification-delivery.md#8-capability-state-presentation-and-shadow-delivery-contracts).

- **A1 decision return:** The exact Teams and Slack transport, actor, context, workflow-routing,
  audit, and durable-delivery contract is owned by [Operator approval callbacks](operator-console-wire-contracts.md#133-operator-api-approval-callback-week-1).

### 5.1 Audience Derivation (channel-as-audience)

Recipient lists are **not** derived per-user by the router. Each channel *is* an audience,
and membership is managed **outside** the control plane - typically by binding the channel
to an Entra security group.

- **Default (Option A)**: a Teams channel/DL is created as a **group-connected team**
  backed by an `aw-*` Entra security group. Membership syncs automatically from Entra
  ("Owner adds a person to `aw-approvers` in the Portal" → they immediately see the next
  digest and every A1/A2/A3 post). This keeps administration in one surface
  ([user-rbac-and-identity.md §4.2](user-rbac-and-identity.md#42-security-groups-slots)).
- **In-message `@mentions`** are the declared design for calling out artifact-owners inside
  a channel post (e.g. the requester of an expiring exemption), derived from artifact
  metadata (`requested_by`, PR author, rule author) already carried in the audit stream - no
  Graph lookup at digest time - but the matrix loader does not yet enforce this mode.
- **Role-derived direct messaging** is the declared design for break-glass usage summary
  only (small, time-critical audience where a channel post is not enough); every other A4
  digest stays channel-only, and this mode too is not yet enforced by the matrix loader.

Allowed audience modes for a digest entry:

| Mode | Meaning | Where allowed |
|------|---------|---------------|
| `channel: <id>` | post to a channel/DL; membership managed via Entra group binding | A2, A3, A4 (default) |
| `mention-artifact-owner` | additive: `@mention` the artifact's owner inside a channel post | Declared design; not yet enforced by the matrix loader |
| `role-dm: <RoleName>` | Graph-lookup members of `aw-<role>`, DM each | Declared design; not yet enforced by the matrix loader |

### 5.2 Proactive Stakeholder Briefing (A4 synthesis)

An organization keeps a human who writes the periodic operations summary for
leadership - "here is what happened this window, what we did about it, and
where the risk is." `core/notifications/briefing.py`
(`StakeholderBriefingComposer`) synthesizes that A4 digest **deterministically**
from aggregated operational counts (incident tallies by severity, action
outcomes split auto / HIL / rolled-back / shadow-only, cost run-rate delta and
drivers, forward-looking forecast risks, guard-metric breaches) - not from
per-event noise.

- **Fail-closed, no fabrication.** The composer sources every figure from the
  audit log / KPI telemetry the caller supplies and asserts nothing it was not
  given. A window with no actionable activity renders an explicit "No
  significant operational activity" headline and `has_significant_activity =
  False`, so the caller **suppresses** the send rather than emailing leadership
  to say nothing happened. A sub-1% cost wobble with nothing else is treated as
  noise, not a briefing.
- **Guard breaches escalate.** Guard-metric breaches (the one thing leadership
  must never miss) are surfaced as explicit `escalations` on the result so the
  caller can route them at a higher trust tier, in addition to appearing in the
  briefing body ([goals-and-metrics.md](../architecture/goals-and-metrics.md)).
- **Pure and delivery-agnostic.** The composer holds no vendor knowledge and
  never dispatches; it returns a `StakeholderBriefing` (markdown body plus
  per-section payload) that the caller hands to the router in §6 for A4
  delivery through the audience modes above. Same input, same briefing.

## 6. Routing Policy (config-driven)

Routing is declarative config, evaluated by the channel-router. Adding, replacing, or
reordering channels is a config change, never a code change.

**Config location**: outbound routing lives in
[`config/notifications-matrix.yaml`](../../../config/notifications-matrix.yaml). Routing changes
receive governance review, with Owner-tier review for A1 routes. Only a change that can alter
A1 routing needs the trusted identity attestation; adding or changing an A2 to A4 route follows
normal review ([Rule Governance](../rules-and-detection/rule-governance.md#notification-routing-scope)).
The router refuses to deliver an A1 message through a non-A1 route and escalates it to the HIL
sink, so a new route can't capture decision-bearing traffic. Conversation channel enablement
uses its separate environment/configuration contract.

```yaml
matrix:
  version: 1
  default_route: hil_approval
  routes:
    hil_approval:
      trust_tier: a1_hil_approval
      primary: teams-hil-prd
      fallback: [teams-hil-standby, slack-hil-prd]
      on_all_fail: hil_escalate
    operational_alert:
      trust_tier: a2_operational_alert
      delivery_mode: fanout
      channels: [teams-ops-prd, pagerduty-primary, email-oncall]
      on_all_fail: hil_escalate
    digest_shadow_accuracy_daily:
      trust_tier: a4_digest
      delivery_mode: fanout
      channels: [teams-hil-prd, email-governance]
      on_all_fail: hil_escalate
```

**Router rules (MUST)**

- **Category ⊆ channel.categories** - the router refuses to send a message to a channel
  whose declared categories do not include the message's category. Startup config
  validation rejects a routing entry that pairs a channel with a disallowed category
  (deny-by-default; fail fast).
- **Trust preservation on fallback** - A1 primary → A1 fallback only. Downgrading to a
  lower trust level on fallback is a config-load error.
- **Incident delivery readiness** - A non-local control-plane runtime fails startup when the
  `operational_alert` route has no registered channel that supports its A2 trust tier. The explicit
  local Azure CLI profile may start without an external adapter, but it emits a structured
  `notification_route_unavailable` lifecycle record at `INFO` and keeps fail-closed HIL escalation.
- **Incident severity escalation** - A committed monotonic severity increase emits one A2
  `severity_changed` notice. Its stable audit id deduplicates immediate delivery and startup replay.
- **`role-dm` and `mention-artifact-owner` are declared design, not yet enforced.** The matrix
  loader (`core/notifications/matrix.py`) validates declared channels, trust tiers, and
  `on_all_fail`/`default_route` structure today; a `role-dm` deny-list limited to
  `break_glass_usage_summary` and a `mention-artifact-owner` metadata-field check remain open
  follow-up work, not current config-load behavior.
- **Bounded retries** - each adapter declares its own retry budget; router escalates to
  the next channel or to `on_all_fail` on exhaustion.
- **Durable A1 decisions** - `fdai-api` records the normalized approver, decision, and receipt
  before event-bus publication. Publication uses a configured attempt count, per-attempt timeout,
  and bounded backoff. Success checkpoints `delivered`; a resolved item leaves the pending queue.
  A retry by the same actor and decision resumes an undelivered receipt or returns the delivered
  receipt without republishing. A different actor or decision is a conflict. Startup and periodic
  recovery drain undelivered receipts without another human action. Delivery attempts persist and
  become `abandoned` at the configured ceiling; terminal delivery state never regresses.
  `HilDecisionRecoveryConfig` sets the recovery interval, per-attempt publish timeout, and
  delivery-attempt ceiling as constructor defaults; the recovery loop has no environment-variable
  override wiring in production composition today.
- **Rate policy stays deployment-owned** - tenant-specific approver rate, quiet-hour, and fatigue
  limits belong in authenticated ingress and routing configuration. They never weaken registry
  idempotency, expiry, quorum, or the no-self-approval checks.
- **Approval load plans never drop work** - every A1 request is durably parked before a versioned
  load policy (`config/approval-load.yaml`, optionally selected by `FDAI_APPROVAL_LOAD_POLICY`)
  chooses `send_now`, `deferred`, or `grouped` delivery. Critical severities always
  bypass quiet hours and grouping. Non-critical requests may share one deterministic action and
  assignee group window or wait until quiet hours end, but every member remains independently
  visible and decidable in the approval queue. An assignee fatigue ceiling changes a group's
  notification mode; it never blocks parking or implies approval. At the group-window or quiet-hour
  boundary, the runtime claims one stable group dispatch id and sends one anchor digest with the
  current pending member count. A deferred group and its members share that claim, so they cannot
  produce duplicate initial cards across replicas. Initial delivery and reminders use distinct
  metadata and audit kinds.
- **Reminders are bounded attempts** - the policy declares deterministic offsets before the
  original approval expiry. A runtime worker claims each reminder id once across replicas and
  attempts the existing A1 channel. Success or failure is audited; neither extends TTL, removes
  the pending item, or retries beyond the declared reminder count. Policy simulation must prove
  that critical requests are never deferred or grouped and that no input request disappears.
- **TTL fail-closed without expiry spam** - the runtime worker atomically changes an expired
  pending park to terminal `timeout` and appends one audit entry across replicas. Late callbacks
  return the existing timeout and never execute. The load controller does not emit one A2 message
  per expired item; a notification layer can aggregate the audit signals into a bounded A2/A4
  summary ([security-and-identity.md](../architecture/security-and-identity.md#human-approval-integrity)).

## 7. Channel-Specific Notes

> **Current Rust runtime (2026-12-27):** People approve in FDAI Console only. Slack and Teams record no
> decision. A signed click on an approval button in Slack gets the answer "decide in the Console", and
> the Teams and Slack callback routes are not implemented. The A1 parts of
> this document are the design target.

| Channel | Notes |
|---------|-------|
| **Teams** | Adaptive Cards for A1; keep the OAuth scope set minimal (`ChannelMessage.Send.Group` + bot signaling). SSO + OBO already covered in [user-rbac-and-identity.md §10.4](user-rbac-and-identity.md#104-chatops-teams-sign-in). Configure `FDAI_TEAMS_APPROVAL_TEAM_ID`, `FDAI_TEAMS_APPROVAL_CHANNEL_ID`, the HTTPS `FDAI_TEAMS_APPROVAL_ACTIVITY_URL`, and the dedicated `FDAI_TEAMS_BOT_MI_CLIENT_ID` for the **group-connected team backed by an `aw-*` Entra security group**. Core sends through this Bot identity, never the executor identity, and places the resulting `teams:<team-id>:<channel-id>` audience on the card; Operator validates the same value. An outbound-only notification webhook, including a Teams Workflows trigger, is not an A1 transport because it cannot deliver an `Action.Execute` callback or return an authenticated approver; binding parsing refuses an `a1_hil_approval` claim on any notification binding. The receiver additionally needs `FDAI_TEAMS_APPLICATION_ID`, `FDAI_TEAMS_TENANT_ID`, `FDAI_TEAMS_ALLOWED_SERVICE_URLS_JSON`, `FDAI_TEAMS_JWKS_URL`, `FDAI_TEAMS_PRINCIPAL_MAP_JSON`, the shared callback secret, and a configured HIL decision topic plus durable outbox; Teams A1 stays closed until all inputs are present. |
| **Slack** | Block Kit for A2/A3 and bounded A1 buttons; `chat:write` requires `FDAI_SLACK_APPROVAL_API_URL` (the exact `https://slack.com/api/chat.postMessage` URL), `FDAI_SLACK_APPROVAL_CHANNEL_ID`, and protected `FDAI_SLACK_APPROVAL_BOT_TOKEN` (or explicit local owner-only `FDAI_LOCAL_SLACK_APPROVAL_ACTIVATION=1` reading `.fdai/local-channel-edge-input.env` and `.fdai/slack-public-channel`). Slack-only outbound configuration needs no Teams Bot identity. Posting and clicking do not approve. The signed interaction receiver requires a configured workspace, userId-to-OID map, and a single approved Console origin. The browser decision requires a fresh signed Entra API-token `auth_time`. Core supervises the Slack A1 request outbox separately from report/review outboxes, so a delivery retry cannot become an approval. Missing bindings hold the decision; governed Slack Web API delivery (`conversations.history` readback), PostgreSQL one-use nonce CAS, and fresh `auth_time` decision round trips are verified. |
| **Email** | Send-only through Microsoft 365 or an HTTPS relay ([§ 7.2](#72-report-and-alert-email-go-through-microsoft-365)). Never include an approval link; digest and alert only. Core alert email uses one template with the severity, title, resource, time, rule, alert ID, and Console link. Settings > Integrations previews the newest alert with that template through an authenticated GET. Recommended recipient: an **Entra dynamic distribution group** mirroring `aw-approvers` / `aw-owners`. |
| **Generic webhook** | HMAC-SHA256 signature, monotonic timestamp, single-use nonce. Receiver failures never block; core retries per adapter policy and moves on. |
| **PagerDuty / Opsgenie** | Deduplication key = the observability correlation id so a burst collapses. Runbook URL is required in every alert. |
| **SMS** | Payload restricted to `<severity> <audit_id> <short-url-to-runbook>`. No secrets, no customer names, no free-form text. Break-glass reachability primarily. |
| **Direct Line-compatible custom channel** | Send-only A2/A4 activities for a deployment-owned relay. Rehearsal is the default mode, relay acceptance never counts as delivery, and approvals, commands, and replies are unavailable. Upstream validates the contract with a loopback example CLI, not an external Direct Line environment. See [Multi-channel notification delivery § 9](multi-channel-notification-delivery.md#9-direct-line-compatible-custom-channel). |

### 7.1 Teams readiness is reported per category

> **Current Rust runtime:** Teams is one-way. The Rust Console connects a Workflows webhook for A2 and
> A4, and Core sends to it. The Operator Service routes for Teams activities are placeholders that
> process no message, so the Console doesn't offer a Teams bot, doesn't create an Azure Bot, and
> doesn't report A1 or A3 on Teams as ready. The A1 and A3 behavior below is the design target.

Teams carries four different contracts with different owners. The A1 contract has separate send
and callback owners, so Settings > Integrations reports five independent rows instead of one
aggregate "ChatOps" status. Readiness means *configuration completeness observed in one runtime*;
it is never a provider health claim.

| Row | Owning runtime | Ready when |
|-----|----------------|-----------|
| `teams-a1-approval-send` | Core control plane | The Bot activity endpoint plus the group-connected team and channel are all present |
| `teams-a1-approval-callback` | Operator Service | The Bot application, tenant, JWKS, allowed service URLs, principal map, callback secret, HIL decision topic, and durable outbox are all present and structurally valid |
| `slack-a1-approval-send` | Core control plane | The `https://slack.com/api/chat.postMessage` API URL, approval channel, and bot token are present without a competing Teams A1 transport |
| `slack-a1-approval-callback` | Operator Service | The Slack signing secret, workspace ID, non-empty principal map, HIL decision topic, and durable state store are all present and structurally valid |
| `teams-a2-operational-alert` | Core control plane | A Teams Workflows binding declaring `a2_operational_alert` is activated and its endpoint is not the seeded placeholder |
| `teams-a4-digest` | Core control plane | The same, for `a4_digest` |
| `teams-a3-conversation` | Operator Service | The conversation channel edge enables Teams and its identity inputs are present |
| `slack-a3-conversation` | Operator Service | The conversation channel edge enables Slack and its signing secret, bot token, workspace ID, and principal map are present |

Partial configuration is **incomplete**, not degraded: a half-configured approval path leaves
approvals unavailable rather than silently downgraded. Each row also carries its owning runtime and
an `observed` flag, because a projection produced by one process cannot see another process's
inputs. An unobserved row reports "not observed here" rather than claiming "not configured", so an
operator repairs the runtime that actually owns the prerequisite.

### 7.2 Report and alert email go through Microsoft 365

Azure Communication Services (ACS) Email retires on 2028-09-30, and new use has been limited since
2026-10-23. Scheduled report email from the Console and operational alert email from Core therefore
use one Microsoft 365 mailbox. An Owner picks one of two ways under Settings > Integrations:

| Way | Set up by | Depends on |
|-----|-----------|------------|
| Sign in with the sender account | One sign-in from the mail card, through an Azure Logic App | That account's sign-in |
| Microsoft Graph app (advanced) | An administrator approval and an Exchange command | The app and its mailbox permission |

Only one way is in use at a time. A confirmed sender account goes before Microsoft Graph, and saving a
Graph connection ends the use of the sender account. When the way in use fails, the mail fails. FDAI
does not send it through the other one.

- **Report order**: the way in use, then an existing ACS resource, then SMTP. Settings that are present
  but not valid fail the delivery instead of moving it to another transport.
- **ACS**: the Console can connect an existing ACS Email resource. It no longer creates one.
- **Graph settings**: Settings > Integrations stores the sender address, the Microsoft 365 tenant ID,
  and the application ID in `state_kv`. Only an Owner can save or remove them. `FDAI_GRAPH_MAIL_SENDER`,
  `FDAI_GRAPH_MAIL_TENANT_ID`, and `FDAI_GRAPH_MAIL_CLIENT_ID` apply when nothing is saved.
- **Graph in the same tenant**: leave the tenant and application IDs empty. The Console's managed identity calls
  Graph itself.
- **Graph in a different tenant**: a managed identity cannot get a token for another tenant. The Console's
  user-assigned managed identity signs in as a multitenant app that is registered in the Azure tenant
  with a federated identity credential and added to the Microsoft 365 tenant. No client secret or
  certificate exists. The [setup steps](#set-up-microsoft-graph-in-a-different-tenant) are below.
- **Graph permission**: grant `Application Mail.Send` with Exchange role-based access control (RBAC),
  scoped to the sender mailbox. Do not also grant `Mail.Send` in Entra ID, because that grant covers
  every mailbox in the tenant.

#### Sign in with the sender account

The installer and the updater create two resources named `logic-fdai-mail` in the resource group: an
Outlook connection and a Logic App that sends through it.

- **Sign-in**: **Sign in at Microsoft** opens Microsoft's page for the connection. Azure keeps the
  sign-in, and FDAI never receives it. The sender account needs an Exchange Online mailbox but no
  administrator role. An Owner then confirms the account that the card shows. Mail through an account
  that nobody confirmed is not used.
- **Red warning**: when the sender account belongs to a different organization from Azure, Microsoft
  shows a red warning before the last step. The card explains it before the sign-in. Allow it only for a
  sign-in that you started from the card yourself.
- **Who can call the Logic App**: only the managed identities of the Console and Core. Its shared access
  key is turned off. The Console can manage that one connection and no other resource
  (`Logic App Contributor` on the connection). Core has no Azure role for it.
- **No repeats, no contents**: a send is tried once, and the run history hides the mail contents.
- **Network**: the Logic App uses the Consumption plan and has a public address under
  `logic.azure.com`. An installation that limits outbound traffic must allow `*.logic.azure.com`.
- **Limits**: a changed or blocked account, or a Conditional Access policy, can end the sign-in. The
  card then asks for a new one. The connection accepts 300 calls in 60 seconds.
- **Settings**: the Console receives `FDAI_MAIL_LOGIC_APP_URL` and `FDAI_MAIL_CONNECTION_ID`, and Core
  receives `FDAI_MAIL_LOGIC_APP_URL`. The address contains no key.
- **Leave it out**: pass `--no-mail-logic-app` to the installer or `--skip-mail-logic-app` to the
  updater. An update never writes to an existing connection, so the sign-in survives updates.

This way is available only in the public Azure cloud.

#### Set up Microsoft Graph in a different tenant

For the Microsoft Graph app, the mail card shows three steps with their state. The Console never holds an administrator sign-in.

1. **App**: the installer and the updater create the app registration, trust the managed identities of
   the Console and Core, and pass its ID to the Console as `FDAI_GRAPH_MAIL_APP_ID`. The app starts
   without a permission. An update lists this in its plan. When the account may not register apps, the
   run continues and the card shows the commands. To leave the app out, pass `--no-m365-mail-app` to
   the installer or `--skip-m365-mail-app` to the updater.
2. **Administrator approval**: **Get administrator approval** opens Microsoft's admin consent page for
   the sender's tenant. Microsoft returns to `/setup/mail-approval`, which opens without a Console
   sign-in, shows nothing, and forwards only the result, the tenant ID, and the `state` value to the
   card. Microsoft also adds `scope` to the address. Easy Auth on Container Apps would copy that value
   into a new Console sign-in, which then fails, so the installer and the updater exclude this one path
   from Easy Auth. The card itself still needs a sign-in, and accepts the answer only when the `state`
   value matches the request from the same browser tab. Microsoft's page asks
   for the delegated permission `User.Read`, because Microsoft needs at least one permission to ask
   for. It gives FDAI no access to mail. The tenant ID only fills in the form. The sign-in check proves
   the connection.
3. **Mailbox permission**: after the sign-in works, the card shows an Exchange Online PowerShell
   command with every ID filled in. An Exchange administrator runs it once. The Microsoft Graph API for
   Exchange role assignments is in beta, and its documentation does not cover the service principal
   that Exchange needs first, so FDAI does not use it.

The steps stay visible until a test mail is accepted.

#### Alert email from Core

Alert email from Core follows these rules:

- **Relay first**: when `FDAI_EMAIL_WEBHOOK_URL` is set in the Core deployment, Core keeps sending
  through that relay. Remove the variable to move alert email to Microsoft 365.
- **Recipients**: `FDAI_ALERT_EMAIL_TO`, or else the custom alert email from Settings > Integrations.
  Without a recipient, Core sends no email.
- **Levels**: under Settings > Integrations an operator chooses for each severity whether an alert leaves
  at once, in a digest, or not at all. Until someone chooses, critical alerts leave at once, high alerts
  leave in an hourly digest, and medium and low alerts stay in the Console. The choice covers email only.
- **Digest**: one mail every hour, 4 hours, or day with the open alerts found since the last one. The same
  problem on many resources is one entry. An alert is named again after a day if it is still found, or
  sooner when its severity changes. Without new alerts Core sends nothing. Several Core replicas send one
  digest, and a digest that never left is tried again.
- **Same way as the Console**: Core uses the way that is in use on the mail card.
- **Identity for Graph**: Core signs in with its own managed identity. When it differs from the Console's, add a
  second federated identity credential to the app. In the same-tenant setup, also grant the Exchange
  permission to Core's identity.
- **Retry**: a queued security alert is sent again only when it never left Core, such as after a
  temporary sign-in failure, or when Microsoft answered 429. An unanswered request is recorded as
  ambiguous and is not repeated.
- **Settings outage**: when the settings store does not answer, Core uses the last settings it read.
- **One template**: `alert_mail.rs` in the shared cloud adapter renders the mail for Core and the preview
  for Settings > Integrations. It loads nothing from outside and escapes every value.
  The mail names the check that reported the problem, shows the host that the button opens, and says
  that FDAI never asks for a password or an approval by mail. A relay receives the
  same mail as `body_html` next to `body_text`.
- **Language**: an operator picks Korean or English above the preview. Times are Korea time in a Korean mail
  and UTC in an English one.
- **Console link**: Core uses `FDAI_CONSOLE_PUBLIC_URL`, then `FDAI_CONSOLE_ORIGIN`, then the address the
  Console had when an operator last saved the alert email settings. Without any of them the mail has no
  button, and the preview offers to save the address.

#### Check, save, and test

**Check and save** signs in once from the Console and once from Core with the entered values, and sends
nothing. The connection is saved only when the Console can sign in. A failed check names the cause, and
an Owner can still save despite it. **Check again** repeats the check for the saved connection. The
Console checks the operator's role first and then calls Core with the shared control token
(`FDAI_OPERATOR_CONTROL_TOKEN`). Exchange RBAC grants do not appear in the token, so the check reports
the mailbox permission as not confirmed. **Send test mail** sends one real message from the
Console through the saved settings and records the result. The card shows "Connected" only while the
last test mail through the current settings was accepted. Acceptance is not proof of delivery.

A Console that runs on a workstation has no managed identity, so the check fails there and says so.
Attachments over 3 MB in total are refused before sending.

## 8. Fallback and Kill-Switch Interaction

- The **global kill-switch** halts every A1 dispatch immediately and re-queues open A1
  requests; kill-switch state itself is announced via A2 on every operational channel.
- If **all A2 channels are down**, adapter health telemetry still lands in observability
  and appears in the console; the kill-switch remains operable through its dedicated
  break-glass path ([security-and-identity.md](../architecture/security-and-identity.md#rate-limiting-and-kill-switch-dos-and-containment)).
- Adapter unhealth is itself an A2 signal - a Teams outage that stops A1 delivery pages
  the operational lane through the fallback channel.

## 9. Fork vs Upstream Split

| Item | Upstream (this repo) | Fork |
|------|----------------------|------|
| Three provider contracts plus their message/receipt types | ✓ | - |
| Teams adapters | A1 and A2/A4 implemented; A3 planned | tenant / group-connected team binding |
| **Slack A1 callback and outbound** | locally implemented, including signed browser handoff and durable button delivery; default-disabled without complete bindings | workspace credentials, one approved Console origin, API-token `auth_time`, and userId↔OID mapping (required) |
| Email through Microsoft 365 or a relay ([§ 7.2](#72-report-and-alert-email-go-through-microsoft-365)) | ✓ (A2 alerts and Console reports) | mailbox, app registration, Exchange permission, and recipients |
| Webhook / PagerDuty / SMS adapters | ✓ (concrete delivery adapters) | credentials + enablement |
| Direct Line-compatible custom-channel adapter | ✓ (A2/A4, rehearsal default, acceptance-only receipt, loopback example CLI) | production relay, conversation, secret, and governed activation |
| Routing-config schema + startup validation | ✓ | deployment-specific bindings/overlays |
| HIL escalation sink (`on_all_fail` fail-safe queue) | ✓ (`StateStoreHilEscalationSink` - StateStore-backed, tenant-agnostic) | own queue backend (optional) |
| Seven default digests + audience derivation rules | ✓ | cron timezone, channel ids, on/off per digest |
| Secret-scan regex set (reused by adapters) | ✓ | extend patterns if needed |
| Slack userId ↔ Entra OID mapping **interface** | ✓ | mapping data (mandatory for P1 A1) |
| Digest content templates | ✓ (generic) | branding / localization |

## 10. Open Decisions

- [ ] Adapter-health alert thresholds and dedupe windows.
- [x] Incoming webhook scope - only authenticated `TypedWebhookMapping` can publish an allowlisted
  event/agent target; payloads cannot select commands, targets, or sessions.
- [ ] The `mention-artifact-owner` behavior when the artifact owner is a **guest** user
      (mention still resolves in Teams, but should the digest suppress or route
      differently to reduce information leakage?).
- [ ] `kpi_and_cost_monthly` GitHub-Issue archive: destination repo/path (defaults to the
      catalog-as-code repo, `docs/kpi-archive/`).

## 11. Localization (L2)

Notifications are an **L2 product surface** (see
[language.instructions.md](../../../.github/instructions/language.instructions.md)):
the source strings are English, and a channel MAY render them in another locale.

- **How it renders (Option C).** `core` never bakes a final localized string.
  Every `NotificationMessage` carries a `template_key` plus typed `params`; the
  router renders `title` / `body_markdown` from the catalog
  (`crates/core/fdai-domain-core/src/notifications/messages.{en,ko}.json`) in the destination
  channel's locale, just before `send`. Adapters are untouched - they still
  consume `title` / `body_markdown`.
- **Only labels localize.** The L0 values (decision word, rule ids, resource
  type, mode) are substituted verbatim in every language, so the machine-readable
  data is identical. The **audit entry always uses the English message**, so
  replay and correlation stay language-neutral.
- **Mandatory English fallback.** A missing locale key or field renders the
  English source; a missing English key renders the key itself (never a blank).
- **Locale is a channel property.** Notifications fan out, so the locale is set
  per channel in `config/notifications-matrix.yaml` under `matrix.channels`
  (`<channel-id>: { locale: ko }`), not per operator. A channel without an entry
  renders in English.

## Ontology gate readings

An `ontology-function:` workflow gate evaluation sends no notification and opens no approval channel. A closed gate is recorded in the Process journal only, and approval routing is unchanged.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/channels-and-notifications.md) |
