---
title: Hub-Managed Entitlement Continuity
---
# Hub-Managed Entitlement Continuity

This decision defines how a future Hub-managed installation receives entitlement without making
the Hub a licensing authority. It preserves the existing installation/deployment-bound entitlement
and original Trial anchor through upgrades, imports and recovery.

> **Status:** The Release Hub registry preview supports serial issuance, enrollment and reported
> version history. The Lifecycle Hub setup form and direct Console deployment accept an optional
> serial for enrollment. The registered installer reports after reading back its pinned
> application images. Opt-in update check reporting requires a recent signed Agent readback.
> The native Core can commission an approved Trial receipt, receive an issuer-staged opaque grant,
> and publish the verified notice. These paths require the deployment's original binding and
> approved private inputs. See the
> [implementation ledger](../../roadmap-implementation/deployment/hub-managed-lifecycle-entitlement.md).

## Design at a glance

Choose installation-local licensing verification and persistence, with transport-only Hub
mediation. An existing entitlement may be delivered through an installation-confidential envelope;
the Hub sees ciphertext and public lifecycle digests, not private signing keys or clear license
content. Direct installation/offline handoff remains possible under the same verifier.

A Release, Plan, channel subscription, configuration revision, Hub signature or enrollment does
not create a license. License eligibility never grants execution, approval, promotion or policy
authority, and it never exceeds the Release maximum or constitutional hard constraints.

## Customer installation serial

The Release Hub operator issues an installation serial from **Deployment management > Customer
installations**. A customer can have multiple serials. The operator doesn't need to know the
Azure tenant or subscription when issuing one. The customer enters only that serial in either the
Lifecycle Hub installer or the Console installer. An existing installation can use the same flow
without redeployment. The public Release signing-key identifier is separate and cannot be
redeemed.

The serial is a private enrollment code, not a Release public-key lookup or a license. Only
serial issuers can read it. It doesn't expire: it stays valid until it is redeemed or revoked. Redeem it over the independently trusted Hub origin with bounded attempts, and
exchange it for a private installation credential. Bind redemption to one approved installation,
Azure tenant and subscription. An exact retry is safe; a second installation or changed target
cannot take over the binding. Do not send it on recurring update
checks or store it in URLs, logs or public catalogs.

A Release Hub needs no database for this. It keeps the registry in PostgreSQL when configured, and
otherwise in one private document beside the catalog, with conditional writes and an audit entry for
every change. Only the people named as serial issuers can issue, list and revoke. That document keeps
the serial, so the list shows it in full; PostgreSQL keeps a digest, and its list shows the last four
characters.

Configure `FDAI_CUSTOMER_RELEASE_HUB_ORIGIN` independently of the serial. The Lifecycle Hub
setup form sends the serial only when you approve a live deployment. The direct Console
installer accepts `--enroll-serial-stdin <approved-tenant-id>` with the explicit subscription
and Release Hub origin. Pass the serial on private standard input, not as an argument.
Both installer paths use one deployment-owned profile to prepare and retain the private
credential and X25519 recipient key. Container Apps receives them through secret references,
and AKS mounts their secret-backed environment. The installation looks up its enrolled ID with
that credential and checks the exact tenant and subscription before receiving an entitlement.

On an existing installation prepared with that profile, use
`--activate-existing-serial-stdin <approved-tenant-id>` with the original subscription, runtime,
resource group and approved Release Hub origin. This operation only redeems the serial using the
original private installation profile; it doesn't rerun Azure deployment or activate a license
before Core verifies the issuer's carrier.

For a new install with a serial, provision `FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64` separately
from the serial. The installer uses this public key to verify the channel catalog and the
selected release manifest before it redeems the serial. If an earlier signed manifest omits the
OCI registry, configure the separately approved `FDAI_CUSTOMER_RELEASE_REGISTRY`; images are
still addressed by their signed digests. The signed release must identify the exact installer
checkout, and its migration directory must be unchanged. The installer uses the `RELEASE` channel
unless a different one was explicitly selected, and reports the initial version only after
independently reading back the ready Console, Operator and Core workloads. This registered
installation preview supports managed PostgreSQL and reads migration SQL from the signed
Git revision rather than a mutable worktree.
If the workload or the report can't be confirmed, the registry doesn't record a successful
observation.

The authorized licensing issuer still issues the installation-bound entitlement. The Hub can
look up the associated opaque carrier for this installation, but cannot mint a license. Only
verified local acceptance changes the [Console's Trial expiry notice](../fork-and-sequencing/capability-licensing.md#trial-expiry-watermark).
Registration alone, a failed redemption, or an unreachable issuer doesn't clear the notice.
Serial-free Trial-eligible editions keep their original 30-day Trial anchor. After expiry,
observation continues and acting work remains unavailable until a valid entitlement allows it.

For online delivery, configure Core with `FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE=carrier`,
the approved Release Hub origin and scope, and owner-only installation credential and X25519
recipient key files. Use `FDAI_CUSTOMER_INSTALLATION_CREDENTIAL_FILE` and
`FDAI_CUSTOMER_ENTITLEMENT_RECIPIENT_KEY_FILE` for those two paths. Set
`FDAI_CUSTOMER_INSTALLATION_REPORT_SCOPE_FILE` in the enrollment client and the Core environment
to the approved owner-only scope file, and set `FDAI_CUSTOMER_LIFECYCLE_INSTALLATION_ID` when
enrollment first writes that file. Provision the private inputs through the approved deployment
profile; they aren't additional codes the customer enters. Core registers the public recipient
after enrollment. An authorized issuer prepares the original signed grant for that
binding and seals it using `fdai-hub seal-installation-entitlement <public-recipient-receipt>`
with the grant on private standard input. A Release Hub operator attaches only the resulting
opaque carrier to that installation. The installation automatically retrieves it, verifies
the issuer and both bindings, and reserves that exact carrier before keeping the opaque receipt
in PostgreSQL. An issuer can correct a pending carrier only against its current digest. Once
Core reserves it, replacement requires a separate rotation contract. An otherwise ready installation with
this configuration doesn't need to redeploy to accept the grant.

Each authorized Lifecycle Hub update check reports the bound tenant and subscription, the
installation identity, and the locally observed Release version and image digest. Release Hub
keeps that observation private, with its source and observation time, and lists it separately
from the eligible signed update. Check and download do not change the recorded installed
version. An install or rollback changes it only after workload readback. A missing, stale or
failed observation isn't a newer installed version. The report isn't Azure ownership proof or
permission to apply an update. Existing approval, signature, channel, expiry and recall checks
continue to apply.

For preview reporting, set `FDAI_CUSTOMER_INSTALLATION_REPORT_SCOPE_FILE` in the Lifecycle Hub
environment to a deployment-owned JSON file. It binds the registry `installation_id` returned
by enrollment to the local `lifecycle_installation_id`, `tenant_id` and `subscription_id`. Use
the same private credential and configured origin as enrollment. The manual and scheduled
update checks report only a fresh signed Agent receipt for an applied Plan whose live readback
matched the Console image digest. A rollback is reported only when the Agent signs a new readback
of the restored image and an earlier verified Plan for the same installation binds that image to
the reported release. Missing receipts, stale evidence and failed or unverified rollbacks don't
change the reported installed version. A failed report appears separately from the update check
outcome.

## Existing authority and compatibility

Both installer entry points share native commissioning. On a new dedicated Azure resource group,
a serial-free Trial-eligible deployment captures the approved first look at that scope before it
creates resources. It retains that original receipt in the private installer profile and passes
it to Core. `lite-observe-alert` doesn't open a Trial. For an existing target with no original
receipt, the installer doesn't infer a start time from redeployment or recovery. The licensed
execution ceiling checks Core's authenticated, fresh Trial or grant state independently of the
watermark; expiry doesn't relax or replace approval and target restrictions.

For automated Trial commissioning, pass the existing `FDAI_INSTALLATION_BINDING` and
`FDAI_LICENSE_DEPLOYMENT_BINDING` to Core and mount the provisioning owner's approved receipt
at `FDAI_TRIAL_COMMISSIONING_RECEIPT_FILE`. The JSON uses `schema_version` set to
`fdai.trial-commissioning.v1`, both bindings and `original_activated_at` from the immutable
deployment receipt. Provision it from approved deployment state, not the current time.
Alternatively, an approved native bootstrap can run `fdai-core-control-plane
--activate-installation-trial <original-activation-utc>` with those bindings. Core consumes
the original commissioning receipt once. Exact retries preserve the anchor, and a missing
Trial row after commissioning isn't created again. Reading or publishing a notice doesn't
commission a Trial. A conflicting binding or activation time prevents activation.

Core can verify an already-accepted full installation grant from the PostgreSQL store when
`FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE=postgres`, or a full grant provided through the
existing private `FDAI_LICENSE_TOKEN` input. Do not select both sources. These paths verify the
original issuer signature and both bindings. They don't exchange a serial for an entitlement.
The authenticated Operator endpoint `/v1/licensing/notice` presents only the fresh Core notice,
never the grant. Missing and stale observations are reported as not activated, except when both
Operator and Console actively enforce a strictly-Lite observation-only stencil
(`lite-observe-alert` or a strict subset of its canonical panel allowlist), in which case Operator
emits `notice: "none"` tagged `entitlement_mode: "lite-free"` and Console accepts it only while its
own active stencil is also strictly-Lite (any non-Lite, unscoped, or fail-closed Console rejects
`lite-free` and displays `not-activated`).
An active Trial notice expires at the original 720-hour deadline even if Core hasn't published
its next notice. The Console can't retain an active Trial observation past that deadline.

[Source deployment](source-deployment.md#design-at-a-glance) owns its two existing outcomes:
one durable 30-day Trial without the integrity signing key, or an installation-bound full-catalog
entitlement when that key is usable. Its documents are domain-separated even where one key
protects both integrity and licensing. A present unusable key does not silently select Trial.

[Offline deployment](disconnected-deployment.md) retains its signed kit and independent
verification boundary. Neither existing installation path gains a Hub, a new signing-key input,
a published Release or CI result as a prerequisite.

[Runtime licensing](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/runtime/licensing.rs) remains
the installation composition boundary.
[The durable Trial store](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/delivery/persistence/postgres_licensing_trial.rs)
preserves the winning first activation record; a missing row is unactivated, not permission to
activate on read. Existing source recovery preserves the original installation anchor.

## Delivery decision

| Owner | Responsibility | Not permitted |
|-------|----------------|---------------|
| Existing licensing issuer/key holder | Issue the existing installation/deployment-bound licensing document through its approved path | A Hub or customer configuration signer cannot impersonate this issuer |
| Hub or Target Hub | Carry opaque installation-confidential bytes and exact digests; report bounded availability | Mint, renew, widen or reinterpret an entitlement |
| Installation Agent/handoff adapter | Verify exact recipient and transport purpose, then hand original bytes to the local licensing owner | Turn successful transport, decryption or a Plan signature into license acceptance |
| Installation licensing owner | Independently verify issuer, document purpose, binding, current state and applicable expiry; persist through existing ownership | Reset a Trial or substitute slot/source/image identity for installation/deployment identity |

The future carrier uses a purpose-distinct authenticated envelope. Installation encryption material
is independently provisioned for that role; no signing identity is converted into an encryption key.
Envelope decryption is confidentiality only. The unchanged inner issuer signature and local
licensing checks establish eligibility.

### Initial full-entitlement carrier contract

The first source increment is a direct/offline carrier and local licensing-owner handoff, not
a Hub API, Lifecycle Plan extension or deployed Hub-managed installation. It carries only an
existing `fdai.installation-entitlement.v1` token; expiring v1 licenses and Trial records are not
converted or transported by this increment.

| Boundary | Selected contract |
|---|---|
| Public envelope | `fdai.lifecycle.entitlement-carrier.v1` has an exact schema/purpose, installation and deployment binding digests, recipient fingerprint, ephemeral X25519 public key, nonce and ciphertext. Canonical JSON is bounded to 16 KiB and original token bytes to 8 KiB. |
| Confidentiality | Independently provisioned X25519 recipient material, HKDF-SHA256 and AES-GCM use a fixed entitlement-only domain and authenticated header. No signing key conversion or configuration-key lookup exists. Encryption is not evidence of issuer authority. |
| Issuer and handoff | The producer only seals bytes. The local importer independently verifies the unchanged inner document with the packaged licensing verifier and exact distribution/installation/deployment binding before acceptance. No command-line issuer-key override or Hub licensing authority is added. |
| Durable acceptance | Core alone owns a private PostgreSQL record and matching acceptance audit in one transaction. The exact token digest is idempotent; a different token for an already accepted binding is a conflict and cannot replace it. There is no timestamp-based winner, automatic rotation, clear or delete API. |
| Runtime | An explicit accepted-store source is optional and exclusive with the legacy environment token. Every acting resolution rereads the accepted record off the event loop and verifies its original issuer signature through the existing authority. Missing/corrupt storage is explicit; it never creates a Trial. Legacy omission preserves current source/offline behavior. |
| Visibility | Receipts expose digests and original acceptance time, never token/key bytes or license content. Operator continues to read only the existing entitlement notice, not the private token record. |

Critique rejects automatic replacement ordered by `issued_at`: that field is not an issuer
revision or a new validity window. A repeated original token returns the original acceptance
identity and receipt; changed ciphertext does not create a new entitlement. Distinct valid tokens
hold for a future separately governed rotation contract. The current Trial activation, expiry,
clock history and watermark rules remain unchanged. Source proof does not qualify a connected or
offline installation, a new key ceremony, old-binary compatibility, or Hub transport.

The original document and selected trust metadata are verified before atomic local acceptance.
Duplicate deliveries retain the same identity and result; older or conflicting state does not
replace a newer authoritative record. A missing carrier or private input is unavailable, not full
entitlement and not a newly started Trial.

### Local source commands

`fdaictl license seal-entitlement` takes private original-token and X25519 public-key files,
exact installation/deployment digests and a new private `--destination`. It emits only the carrier
digest and recipient fingerprint; `license_verified=false` makes its boundary explicit.
No signing-key input or new licensing document is created.

Run `python -m fdai.delivery.licensing_entitlement_import` in the local licensing-owner environment
with `--carrier`, `--recipient-key`, `--recipient-fingerprint`, `--installation-binding` and
`--deployment-binding`. It uses the existing Core database environment and packaged issuer trust,
not a CLI issuer-key override. `--inspect` with the two binding digests reads only the original
safe receipt. Storage errors leave the outcome unconfirmed: inspect before retrying.

Only `FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE=postgres` opts Core into the accepted store;
both exact binding variables and its state database are required. An inline `FDAI_LICENSE_TOKEN`
cannot compete with that source. Startup logging performs no store read, and acting resolution
uses the existing worker-thread boundary. An absent row may use an existing valid Trial under
the unchanged resolver; corrupt/unavailable or rejected input cannot obtain a Trial fallback.

## Trial and recovery invariants

The entitlement and Trial bind installation/deployment identity, not Release version, source
commit, image digest, Plan sequence, slot or configuration revision. Preserve the existing path's
original Trial anchor and resulting expiry, including the source path's installation-creation
anchor. Keep activation and clock-safety records with the authoritative installation store,
outside replaceable slots.

| Event | Required result |
|-------|-----------------|
| Upgrade, restart or channel change | Reuse the original entitlement/Trial; do not start a window |
| Slot rollback or replayed import | Read current authoritative licensing state, not a slot-local older copy |
| Same-installation recovery with a lost record | Recover the verified original anchor and clock-safety state through the existing authorized recovery path; never use recovery time as creation time |
| Missing or conflicting original anchor | Hold acting eligibility; do not infer a fresh installation |
| New installation or deployment identity | Require that path's explicit current approval and independently valid binding; enrollment alone does not decide eligibility |
| Trial expiry | Keep existing expiry watermark and restrictions; observation, diagnosis, audit and export remain as the source owner defines |
| Expiry during a lifecycle phase | Follow the existing runtime's denial and permitted recovery semantics; never add a fallback entitlement |
| Clock rollback or missing monotonic history | Retain the existing clock-blocked/unknown outcome; a copied snapshot does not clear it |
| Wrong recipient, issuer, purpose or binding | Reject without replacing valid retained state |
| Revoked, unavailable or stale required trust | Hold the affected eligibility with a reason, rather than accepting an old cached assertion as current |

Offline acceptance verifies the same inner licensing document. Bundle freshness, recall and
licensing eligibility are separate decisions; a new bundle cannot renew a Trial. Offline inability
to learn a current change remains an explicit limitation, not a hidden network fallback.

## Critique and revision

| Rejected assumption | Selected boundary |
|---------------------|-------------------|
| A signed Release implies full entitlement | Verify the separate licensing purpose and installation/deployment binding |
| Enrollment starts a Trial | Only the existing authorized activation owner may create the original record |
| Hub renewal can extend the installation | The Hub is transport-only and cannot change the inner document or Trial anchor |
| Rollback can restore an earlier clock/licensing record | Retain current shared installation state and clock-safety history |
| Decryption proves an entitlement | Independently verify the inner issuer and eligibility after transport |
| Offline bundle import is a new installation | Preserve identity, original anchor, expiry and duplicate semantics |

## Remaining implementation and evidence

- [x] Implement the direct/offline purpose-distinct carrier and local licensing-owner handoff
  in #2352, without a Hub issuer, new token or Trial transition.
- [ ] Wire actual Hub opaque transport and a separately reviewed Lifecycle Plan handoff.
- [ ] Prove wrong-key/purpose/binding, replay, conflict, expiry, clock rollback and unavailable cases.
- [ ] Prove upgrades, slot rollback and same-installation recovery preserve the original anchor,
  watermark, clock restrictions and existing source/offline behavior.
- [ ] Retain independently observed connected and offline installation acceptance through the
  current licensing verifier, without repository-held private keys or fabricated Trial records.

No licensing token, Trial activation, signing key, deployment or authority transition was created
to publish this decision. These obligations remain separate from completing the design spike.

## Related docs

| To learn about | Read |
|----------------|------|
| Existing source semantics | [Source deployment](source-deployment.md) |
| Existing offline semantics | [Disconnected deployment](disconnected-deployment.md) |
| Slot failure and recovery boundaries | [Self-upgrade failure analysis](hub-managed-lifecycle-self-upgrade.md) |
| Normative Hub lifecycle | [Hub-Managed Lifecycle](hub-managed-lifecycle.md) |
| Decision delivery | [Implementation ledger](../../roadmap-implementation/deployment/hub-managed-lifecycle-entitlement.md) |
