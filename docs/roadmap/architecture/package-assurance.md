---
title: Package Assurance
---

# Package assurance

> **Deployment distribution:** The [constitution](fdai-constitution.md#article-1-purpose-and-scope) defines three installation paths: the one-command source deployment, the signed offline package, and the [Hub-managed lifecycle](../deployment/hub-managed-lifecycle.md), which is designed but not yet implemented. Any installation gate in this document that the constitution does not list is superseded and no longer applies.

> **Status (2026-12-27):** The signed offline package is a design. No FDAI program builds or installs
> one, and `scripts/deployment/azure/fdai-up.sh` refuses `--offline-kit`. The earlier signed Python
> wheel package was removed with the Python code on 2026-12-08.

This document defines the minimal distribution contract for signed FDAI offline packages. An offline
package should install with minimal local tooling and one detached Ed25519 private-key signature
verified before installation.

> **Scope:** This contract covers the release files of the command-line tools and the offline
> deployment package. Azure identity, database migration, service health, and deployment recovery
> belong to their deployment owners.
>
> **Implementation ledger:** Current delivery evidence is tracked in the
> [Package Assurance implementation ledger](../../roadmap-implementation/architecture/package-assurance.md).

## Design at a glance

| Package | State | Integrity |
|---------|-------|-----------|
| `fdaictl` and `fdai-log` binaries | Built by [`cli-release.yml`](../../../.github/workflows/cli-release.yml) and published as GitHub Release assets | One checksum list, `SHA256SUMS.txt`. The list has no signature. |
| `fdai-log-win` binary | The same workflow | The checksum list, plus a Windows Authenticode signature when the signing step succeeded. The release notes say whether it did. |
| Offline deployment package | Design only | `SHA256SUMS` and one detached Ed25519 signature, `SHA256SUMS.sig` |

The signer signs `SHA256SUMS` once with an operator-held Ed25519 private key. The trusted public key
is supplied independently. The package does not carry a trust ceremony, artifact profile, nested
signature, SBOM requirement, provenance document, compatibility matrix, runtime authorization, or
deployment receipt.

## Verify and install

Check a downloaded command-line tool against the checksum list of the same release:

```bash
sha256sum --check --ignore-missing SHA256SUMS.txt
```

For the offline package, the operator verifies the signature first and the checksums second. These are
standard commands, so the check needs no FDAI program:

```bash
cd package
openssl pkeyutl -verify -pubin \
  -inkey /private/trusted-package-signer.pub \
  -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig
sha256sum -c SHA256SUMS
```

## The single package constraint

The only FDAI package-assurance requirement is a valid detached Ed25519 signature over the checksum
list. File hashes are the signed content map, not a separate approval system.

The private key stays outside the repository and package. Installing the package does not grant
Azure access, execution authority, feature activation, or approval.

## Offline deployment package

The constitution's offline path uses one complete signed package. This version has no program that
builds or installs it, and `fdaictl` refuses `--offline-kit`. In the design, the package carries the
deployment command plus the Terraform configuration, Terraform and its provider mirror, kubectl and
kubelogin, service and sidecar images, the Console, and migration support. An Azure VM without
internet access needs nothing else. One key signs it, and no other package gate applies.

## Constraints removed

The package layer no longer defines or requires:

- assurance levels or boundary classifications;
- connected, offline, or appliance artifact profiles;
- signed-root or TUF ceremonies;
- separate release and bundle signatures;
- SBOM or provenance documents;
- compatibility manifests or N-1 policy;
- exact transport-archive identity;
- package freshness or operational evidence;
- dependency mirrors outside the package;
- runtime promotion, approval, identity, or effect verification.

Owners may still produce any of those artifacts for deployment or release purposes. They are not
package installation prerequisites and are not checked by the global package gate.

## Related docs

| To learn about | Read |
|----------------|------|
| Deployment behavior after installation | [Installable Deployment CLI](../deployment/installable-deployment-cli.md) |
| Runtime and Azure artifact delivery | [Disconnected Deployment](../deployment/disconnected-deployment.md) |
| Package implementation evidence | [Package Assurance implementation ledger](../../roadmap-implementation/architecture/package-assurance.md) |
