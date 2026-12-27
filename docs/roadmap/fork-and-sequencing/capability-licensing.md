---
title: Capability Licensing
---
# Capability Licensing

A downstream distribution often reaches its customer as an image, not as source: the fork is built,
the image is handed over, and it runs inside a network the publisher cannot reach. This document
defines how such a distribution activates entitlement without shipping a secret, without a network
call, and without ever becoming a path to higher autonomy.

> **Scope:** The mechanism is upstream and identical for every distribution. The public key is a
> distribution artifact, and the token is deployment configuration. This document does not define
> commercial terms, pricing, or a revocation service.

> **Status (2026-12-27):** Partly built in Rust. Core accepts one signed document, the
> [installation entitlement](#key-holder-installation-entitlement); the issuer workstation proof and the
> 30-day Trial also work. Core no longer accepts the older 30-day capability token, so
> [The token](#the-token) and [Handling the token](#handling-the-token), with the `capability_ids`, the
> validity window, and the image binding, describe the earlier version. The same applies to the per-capability status table in
> [Resolution and degradation](#resolution-and-degradation): Rust decides one thing, whether an
> installation may start acting work.

## Design at a glance

The naive shape - bake a serial number into the image at build time - fails immediately. An image is
a tar file, so anything embedded in a layer is readable by whoever receives it. That also
contradicts the secret contract in
[security-and-identity.md](../architecture/security-and-identity.md), which allows secrets only
through the environment or a mounted secret.

Licensing therefore inverts the asymmetry, reusing the pattern the repository already applies to the
framework-surface manifest and the offline kit:

| Where | What | Why it is safe there |
|-------|------|----------------------|
| Inside the image (read-only) | the **public** verification key | a public key is not a secret; publishing it costs nothing |
| Outside the image (deployment config) | the **signed license token** | one ASCII string in an environment variable or mounted secret, unforgeable without the private key |

A read-only root filesystem is not an obstacle, because no activation state is ever written into the
image. The token arrives through the normal secret path, and any durable record belongs in the state
store.

## Durable keyless Trial target

The [one-command source deployment](../deployment/source-deployment.md) will initialize one 30-day
Trial at first activation through an authenticated deployment writer during database bootstrap.
The activation time is anchored to the installation's Terraform-owned creation time, so a run that
finds the record missing re-creates it with that original time instead of opening a new window.
Its installation and deployment bindings are independent from
the source revision and image digest, so an ordinary upgrade or restart cannot renew the Trial.
The activation time never changes. Every durable observation advances a revision and the
last-observed UTC time; a clock regression creates a persistent blocked state, not another Trial.
The first observation at or after expiry blocks new acting requests without stopping observation,
diagnosis, audit, export, or safety-required in-flight completion and recovery.

One resolver turns a committed, installation-bound record into an entitlement, and the shared
license entitlement authority consults it wherever a token grants no acting capability. Every
execution path already resolves through that authority, so PR-native, direct-API and tool-call
paths inherit the same answer rather than each carrying a Trial check.

A Trial substitutes for an absent or lapsed token and never rescues one that was rejected,
misbound, or not yet valid, so malformed or expired signed credentials create no Trial fallback.
Read-only capability stays unconditional, so an ended window blocks new acting work while
observation, diagnosis, audit, and export continue. Absence, a record bound to another
installation, a detected clock regression, an observation older than the moment being decided,
and unreachable storage each deny rather than grant. Missing or inconsistent retained records
never open a new window: the runtime denies, and only a deployment run re-creates a missing record
at its anchored activation time.

The store commits observations with a compare-and-set on the complete previous revision. Core
consults it every 60 seconds whenever the deployment supplies the installation and deployment bindings and
the state-store DSN. An invalid or incomplete binding composes no Trial. Core opens the window at startup from the
commissioning receipt that the deployment supplies, at the receipt's anchored time. It keeps a retained
record unchanged and refuses a record bound to another installation. The
[source installation](../../../scripts/deployment/azure/console-installation-licensing.sh) writes that
receipt, which holds both bindings, once before it creates the resource group, and gives it to Core. An
existing resource group without a receipt gets no Trial.

The [key-holder installation entitlement](#key-holder-installation-entitlement) removes the Trial
restriction for one installation; the signed-token 30-day ceiling stays for every token that
travels to another operator. A signed offline package authenticates artifacts, not usage rights.
It removes Trial only when a separately valid entitlement accompanies it. Publisher private keys
never enter the deployment. A source owner who also
controls all persistent state can remove these checks; this offline mechanism does not claim
tamper-proof enforcement or global reinstall detection.

## Trial expiry watermark

An ended Trial must be visible, not only enforced. Like the activation notice of an unactivated
desktop operating system, the Console then shows a persistent watermark on every view.

- **When it shows:** whenever licensing withholds the acting capability `operations.typed-mutation`
  or the Console has no current entitlement state. That covers an ended Trial, a missing or
  misbound record, a rejected or expired token, a detected clock regression, and unreachable Trial
  storage. Only an active Trial, the issuer workstation, an entitlement that grants the acting
  capability, or a mutually enforced strictly-Lite observation-only edition (`lite-observe-alert`,
  or a custom stencil strictly within its canonical panel allowlist enforced on both Operator and
  Console) hides it. Observation-only describes operational work: that allowlist includes
  [user and access administration](../interfaces/user-rbac-and-identity.md#110-edition-parity), which
  never grants `operations.typed-mutation`.
- **What it shows:** a localized two-line notice in the lower-right corner, above all content and
  dialogs, stating that the evaluation period has expired or that FDAI is not activated, and that
  observation continues while acting work is unavailable. It is semi-transparent, passes pointer
  input through, cannot be dismissed, and is exposed to assistive technology.
- **How it travels:** Core publishes its resolved entitlement state with the observation time, and
  the Operator API stamps every authenticated response with the latest state. The Console renders
  the watermark from whichever response arrives, so blocking one endpoint cannot hide it, and a
  missing or stale state renders it.
- **No off switch:** No configuration, environment variable, feature flag, database value, role,
  Console preference, or fork composition seam hides it.
- **Tamper evidence:** The Console watermark, the Operator stamp, the runtime licensing binding, and
  the packaged verification key belong to the signed framework surface. Changing them changes the
  surface digest, and only the upstream integrity key can sign a new manifest, so verifying an
  installation's source or images against the signed manifest exposes the change.

The watermark is an availability notice. It neither grants nor removes authority, and its absence
proves nothing: the shared execution ceiling still decides every acting request.

### Entitlement state transport

**Initial design.** Let the Operator re-resolve the entitlement from the Trial record and its own
copy of the token.

**Critique.** That duplicates the license authority outside Core. The Operator holds neither the
token, the bindings, nor the issuer-workstation proof, so two resolvers could disagree, and the
Trial record would gain a second reader that the
[data ownership matrix](../architecture/service-graduation-and-ownership.md#data-ownership-matrix)
reserves for Core.

**Revised design.** Core derives one notice, and every other layer only carries it:

- Core derives `none` when the resolved entitlement includes `operations.typed-mutation`,
  `evaluation-ended` when the token or the Trial window has expired, and `not-activated`
  otherwise. An ended Trial therefore resolves to `expired` with the Trial's reason, while the
  read-only catalog stays available.
- At startup and every 60 seconds, Core resolves the entitlement off its event loop and upserts the
  notice with its observation time into the Core-owned singleton `licensing_entitlement_state`.
  A write never moves the observation time backward. Core alone writes the row, and the Operator
  role receives `SELECT` only.
- The Operator reads the row at most once every 15 seconds. It stamps the notice as
  `X-FDAI-Entitlement` on every response to a request that passed bearer authentication, and CORS
  exposes that header to the Console. A missing, malformed, or unreadable row, or one observed more
  than five minutes away from the Operator clock, stamps `not-activated`.
- The Console records the stamp from every shared Operator transport response, including error
  responses, and refreshes it with an authenticated data-source read when an authenticated view
  opens, every 60 seconds, and whenever the tab becomes visible again. An unstamped response leaves
  the previous stamp to age. The Console hides the watermark only while the latest stamp is `none`
  and less than five minutes old by the browser's monotonic clock. Before the first stamp arrives,
  it waits at most 10 seconds.
- The Console renders the notice as a manual popover in the browser's top layer, so no z-index
  covers it, and raises it again whenever a modal dialog opens or a view enters or leaves
  fullscreen. It has no role that changes its meaning, announces through a polite live region, and
  passes pointer input through.

A row edited outside Core is persistent-state tampering, which the [honest limits](#honest-limits)
already exclude. No setting or configuration value decides whether the watermark shows.

## Issuer workstation exception

**Initial design.** Treat the presence of any private-key file under `secrets/` as proof that the
runtime is on the issuer workstation, then skip licensing.

**Critique.** A filename is not a cryptographic identity. An empty file, an unrelated key, a
symlink, or a mounted key path would satisfy a presence check.

**Revised design.** A source checkout may enter `issuer-workstation` status only when every check
below passes:

- the execution venue is `local` and the asset root has a Git checkout marker;
- the fixed `secrets/integrity-signing-key.pem` path is a current-UID, mode-`0600` regular file
  read through a bounded, nonblocking, no-follow descriptor; and
- the file contains an Ed25519 private key whose derived public bytes exactly match the tracked
  upstream integrity public key `security/integrity/upstream-signing-key.pub`, which Core
  packages as its only license verification key.

**Owner decision (2026-10-01).** The upstream integrity signing key is the only licensing key and
replaces the separate license key pair. One
compromise domain now covers framework integrity and licensing: the key holder can re-sign the
framework surface and issue every token and entitlement, and a key rotation requires re-issuing
all of them. Domain separation keeps each signature to one purpose: the integrity verifier accepts
only the manifest shape, and each license verifier accepts only its own `schema_version`, so a
signature made for one never verifies as the other.

The runtime does not open the private-key path in a deployed venue. The Docker build context excludes
the complete `secrets/` tree. A verified issuer workstation ignores any configured license token and
keeps the full catalog available, while all promotion, RBAC, risk, approval, rollback, audit, and
effect-verification gates remain unchanged. Missing, malformed, incorrectly permissioned, or
mismatched private-key material grants no exception and does not stop observation.

This proves possession of the integrity key, not attachment to immutable physical hardware. Copying
the key copies issuer status. A later hardware-backed key design can strengthen that custody boundary
without changing the signed token contract.

## Key-holder installation entitlement

The issuer-workstation exception covers only a local runtime. A key holder who deploys to Azure
needs the same full availability in a venue that must never read the private key.

**Initial design.** Issue the existing 30-day full-catalog token on every key-holder deployment.

**Critique.** The key holder's own installation then falls back to read-only 30 days after the
last deployment, which is a Trial under another name. Binding the image digest also makes every
upgrade depend on a new issuance, and a longer v1 window would weaken the ceiling that protects
tokens issued to other operators.

**Revised design.** Deployment tooling issues a separately versioned installation entitlement:

- It is issued only on a workstation that passes the same integrity-key checks as the issuer
  exception. The runtime still never opens a private key.
- A new `schema_version` keeps the document domain-separated from the v1 token and the integrity
  manifest, and the integrity key signs it.
- It grants the complete shipped catalog of the expected distribution.
- It requires exact installation and deployment binding digests and carries no image digest and
  no `not_after`, so upgrades and restarts keep it valid.
- It travels like a token: the managed host writes it to the fixed `fdai-capability-license` Key
  Vault secret, reads the exact version back, and Core reads it from `FDAI_LICENSE_TOKEN` at
  startup. A fixed name keeps one secret reference and one read scope; Key Vault versions keep
  the history.
- Any binding mismatch resolves to `misbound`, and the v1 30-day ceiling stays unchanged for
  every token that leaves the key holder's own installations.

The entitlement has no revocation path other than replacing the deployment's secret reference. It
is acceptable only because it is useless outside the installation it binds.

Core resolves the entitlement in
[`licensing_notice_runtime.rs`](../../../services_rs/core-control-plane/src/licensing_notice_runtime.rs). It
reads the document from `FDAI_LICENSE_TOKEN`, from its own database, or through a Lifecycle Hub carrier, and
checks it against `FDAI_INSTALLATION_BINDING` and `FDAI_LICENSE_DEPLOYMENT_BINDING`. This repository has no
command that issues an entitlement. `fdai-hub seal-installation-entitlement` only encrypts an existing one
for one installation.

### Optional accepted full-grant source

The [confidential entitlement carrier](../deployment/hub-managed-lifecycle-entitlement.md#initial-full-entitlement-carrier-contract)
and local licensing-owner importer can retain an existing installation full grant without
issuing one. They verify the original issuer and exact binding, then atomically retain immutable
Core-owned token/audit records. Duplicates return the original receipt; a different token conflicts.
Neither `issued_at` nor a Hub signature is a replacement authority. Operator reads only the
existing notice, not the private token.

`FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE=postgres` explicitly selects this optional
`EntitlementTokenSource`; it requires the installation/deployment digests and Core database and is
exclusive with `FDAI_LICENSE_TOKEN`. The normal off-loop authority rereads and reverifies the
original bytes. Startup logging does not read the store. Missing state never activates a Trial;
an existing valid Trial remains governed by the unchanged resolver, and corrupt/untrusted storage
cannot obtain that fallback. Legacy omission, the v1 ceiling, Trial anchor/clock/expiry and
watermark semantics remain unchanged. This source is not Hub integration or installed acceptance.

## The token

The token is `base64url(canonical-document) "." base64url(signature)` - a single ASCII string that
fits an environment variable, a Container Apps secret, or a Kubernetes Secret mount. The signature
covers the exact canonical document bytes, so field order cannot be reinterpreted, and
`schema_version` inside the document keeps the payload domain-separated from every other FDAI
signature. That matters because the same key also signs the framework-surface manifest, which
carries no `schema_version`.

| Claim | Purpose |
|-------|---------|
| `license_id`, `distribution_id` | identify the entitlement and the distribution that issued it |
| `capability_ids` | which catalog capabilities this license makes available |
| `not_before`, `not_after` | the validity window |
| `image_digest` | optional binding to one runtime image |
| `tenant_binding` | optional binding to one deployment, as a **digest only** |

The issuer accepts validity periods from 1 through 30 days and defaults to 30 days. The Core token
contract and offline inspector also reject a signed validity window longer than 30 elapsed UTC
days, so an alternate issuer cannot bypass the ceiling. Renewal issues a new token rather than
extending or rewriting an existing signed document.

The shipped Core runtime binds `distribution_id` to `fdai-upstream`. A signature made by the same
issuer for another distribution is still `misbound` here. A downstream distribution supplies its
own expected identity at composition; an environment value cannot relabel a token after issuance.

`tenant_binding` is never a tenant identifier. Binding by digest keeps the repository, the image, and
every log line free of customer values
([generic-scope.instructions.md](../../../.github/instructions/generic-scope.instructions.md)).

## The rule that makes this safe

**A license moves the `available` axis only.** It can never promote a capability out of shadow,
widen a role, relax a risk decision, or grant approval authority. Those stay with the promotion
registry, RBAC, and the risk gate
([coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md)).

The consequence is worth stating plainly: a trusted token can remove one availability hold, but it
cannot authorize an effect by itself. An action still needs every independent promotion, role,
risk, approval, identity, safeguard, and effect-verification decision. A licensing check that could
replace or raise any of those decisions would itself be a backdoor.

Entitlement is also an intersection with the shipped catalog, so a token cannot invent a capability
the distribution does not implement.

**Read-only capabilities are not licensed.** Every degraded status already grants them
unconditionally, so an `active` license grants them too, whether or not it lists them. Without this,
a license naming only acting capabilities would leave an operator seeing strictly less than an
expired license would, and renewing an entitlement could remove dashboards. The available set of an
`active` license is therefore always a superset of the degraded set.

## Handling the token

The token is not a secret in the sense the private key is - it cannot be forged - but it **is** a
bearer credential. A license issued without an `image_digest` or a `tenant_binding` works for anyone
who can read it. The issuer therefore writes it owner-only and never through a symlink, and a
distribution that expects tokens to travel should bind them. File output contains only the canonical
token bytes, without a trailing newline, because surrounding whitespace is not a valid token
spelling.

Azure delivery writes each token to a digest-derived Key Vault secret name and changes the Core
reference only in the new Terraform revision. It never overwrites the versionless secret name used
by the active revision before the replacement plan succeeds. A failed renewal can therefore leave
an unused secret, but it cannot misbind or downgrade the running Core process.

## Token canonicality

A license has exactly one valid spelling. Base64 decoding in most standard libraries drops
characters outside the alphabet, so whitespace inserted into either segment would decode to the same
signed bytes and keep the signature valid - one license, unlimited distinct token strings. Segments
MUST match the unpadded base64url alphabet, and the decoded bytes MUST re-encode to the segment that
arrived. The decoded document must also reserialize to the exact canonical JSON bytes that arrived;
equivalent JSON with different whitespace, key order, list order, or timestamp spelling is rejected.

This matters for what gets built later rather than for what exists today. Revocation, reuse
detection, and audit correlation all key on the token; each would be built on an identifier that is
not unique. Leading or trailing whitespace is also a different spelling and is rejected rather than
trimmed before parsing.

## Resolution and degradation

Resolution fails toward safety. Every unhappy path degrades to the read-only subset of the catalog
rather than raising, so an operator with an expired license can still observe while unable to act.
This includes a verifier that cannot run at all: a corrupt packaged public key resolves to
`untrusted`, never to a crash, because that is precisely when a runtime has to stay up to be
diagnosed. The operator-facing reason stays generic and never echoes verifier exception details.

| Status | Cause | Availability |
|--------|-------|--------------|
| `issuer-workstation` | local source checkout proves possession of the integrity signing private key | full catalog; any configured token is ignored |
| `active` | signature verifies, inside the window, bindings match | listed capabilities that exist in the catalog, plus every read-only capability |
| `active` installation entitlement (target) | signature verifies and both installation bindings match; no window applies | the complete shipped catalog |
| `absent` | no token configured and no issuer-workstation proof | read-only in the shipped runtime |
| `untrusted` | malformed token, a non-canonical token, a signature the packaged key rejects, or a verifier that cannot run | read-only |
| `not-yet-valid` / `expired` | outside the token's validity window, or, for `expired`, a keyless installation whose Trial window ended | read-only |
| `misbound` | distribution identity, image digest, or deployment binding does not match | read-only |

Every status that withholds the acting capability shows the
[Trial expiry watermark](#trial-expiry-watermark).

The crypto-free resolver keeps its explicit `require_license` input for isolated library and fork
composition. The shipped Core runtime always sets it. Development remains unrestricted only on a
verified issuer workstation; another checkout receives the same observation-only Trial posture as a
deployment with no token.

## Runtime execution ceiling

The [isolated executor](../../../services_rs/isolated-executor/src/execution_entitlement.rs), which makes
every change in Azure, checks availability itself. Right before a change it reads the notice row again and
requires the capability `operations.typed-mutation` and a notice that is at most five minutes old. A Trial
that ends therefore stops the next change without a restart.

A refusal returns `typed_mutation_entitlement_required`, or `typed_mutation_entitlement_unavailable` when
the row can't be read. The refusal cannot convert to human approval or another executor path.

This ceiling can only remove availability. An entitled installation still needs every ordinary promotion,
RBAC, risk, approval, safeguard, identity, and effect-verification check before an effect. Replacing the
document in `FDAI_LICENSE_TOKEN` requires a Core restart; the end of a Trial does not.

## Where the code lives

| Concern | Location |
|---------|----------|
| Entitlement check, issuer workstation proof, Trial, and notice | [`licensing_notice_runtime.rs`](../../../services_rs/core-control-plane/src/licensing_notice_runtime.rs) |
| Delivery through a Lifecycle Hub | [`carrier_delivery.rs`](../../../services_rs/core-control-plane/src/licensing_notice_runtime/carrier_delivery.rs), [`installation_entitlement_transport.rs`](../../../crates/adapters/fdai-http-runtime/src/installation_entitlement_transport.rs) |
| Operator notice route | [`licensing_notice.rs`](../../../services_rs/operator-service/src/licensing_notice.rs) |
| Console watermark | [`licensing_notice.rs`](../../../console_rs/src/licensing_notice.rs), [`licensing-watermark.html`](../../../console_rs/templates/components/licensing-watermark.html), [`03-licensing-watermark.js`](../../../console_rs/assets/js/live/03-licensing-watermark.js) |
| Check before a change in Azure | [`execution_entitlement.rs`](../../../services_rs/isolated-executor/src/execution_entitlement.rs) |
| Offline inspection for any operator | [`entitlement.rs`](../../../tools_rs/fdai-deployment-cli/src/entitlement.rs) in `fdaictl` |
| Manifest-only integrity verification | [`check-integrity.sh`](../../../scripts/integrity/check-integrity.sh), which rejects any other signed document shape in every mode |

The licensing code in Core, the Operator service, and the Console belongs to the signed framework surface.
The isolated executor and the deployment CLI aren't on it.

## Verifying it in this repository

`fdaictl entitlement status` inspects the configured document, and `--output json` prints the result as
JSON. It reports status and non-secret metadata only; it never echoes the token, the document, or the
signature. The command that issued tokens was Python and is gone, so this repository can't issue one. The
Rust tests next to `licensing_notice_runtime.rs` create their own signed documents.

## Honest limits

Signature verification is **tamper-evident, not tamper-proof**, exactly as recorded for the
framework-surface manifest. A customer who receives an image controls its runtime and can remove the
check; obfuscation only changes how long that takes.

The Trial and its watermark share that limit. Changing the Trial check or the watermark's decision,
text, or rendering requires changing signed framework-surface code, which only verification against
the upstream-signed manifest exposes. The Console shell that mounts the watermark and the shared
transport that records its stamp are ordinary Console code. Dropping the stamp hook still shows the
watermark because no stamp arrives, but a shell rebuilt without the mount is a source modification
outside the signed files. FDAI does not claim to stop an operator who controls the source and
runtime from running modified code.

The enforceable part is therefore the distribution channel, not the binary:

- record `license_id` in the audit trail so entitlement is attributable after the fact;
- tie updates, support, and each newly signed offline kit to a current license, which makes losing
  the next release the real consequence;
- prefer short validity windows with renewal, because a disconnected site has no revocation path and
  the host clock is outside the publisher's control.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/fork-and-sequencing/capability-licensing.md) |
| What a fork may edit and what it must inject | [downstream-fork-guide.md](downstream-fork-guide.md) |
| Capability bundles, extensions, and their trust checks | [project-structure-dependency-injection.md](../architecture/project-structure-dependency-injection.md#capability-bundles) |
| Secret handling and network boundaries | [security-and-identity.md](../architecture/security-and-identity.md) |
| Delivering an image and kit into a closed network | [disconnected-deployment.md](../deployment/disconnected-deployment.md) |
| How a deployment selects Trial or full entitlement | [source-deployment.md](../deployment/source-deployment.md) |
