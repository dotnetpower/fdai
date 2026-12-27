---
title: Package Assurance
---

# Package assurance

> **Deployment distribution:** The [constitution](fdai-constitution.md#article-1-purpose-and-scope) defines three installation paths: the one-command source deployment, the signed offline package, and the [Hub-managed lifecycle](../deployment/hub-managed-lifecycle.md), which is designed but not yet implemented. Any installation gate in this document that the constitution does not list is superseded and no longer applies.

> **Pure-Rust cutover notice:** Per [ADR-0005](decisions/0005-pure-rust-runtime-cutover.md),
> active FDAI runtime services, `fdai-deployment-cli` (`tools_rs/fdai-deployment-cli/`), Console v1
> (`console_rs/`), and lifecycle hubs (`lifecycle_rs/`) are built as Pure-Rust crates pinned by
> `Cargo.toml`, `Cargo.lock`, and `deny.toml` and packaged into distroless OCI images
> (`deploy_rs/Dockerfile.distroless`). The signed offline package checksum contract (`SHA256SUMS` +
> detached Ed25519 `SHA256SUMS.sig`) continues to govern signed offline distribution kits; the
> legacy Python wheelhouse procedure below is retained as historical/compatibility packaging
> reference for archived wheel bundles (`_archive/python/`).

This document defines the minimal distribution contract for signed FDAI offline packages. An offline
package should install with minimal local tooling and one detached Ed25519 private-key signature
verified before installation.

> **Scope:** This contract covers the Python package and the offline deployment package. Azure
> identity, database migration, service health, and deployment recovery belong to their deployment
> owners.
>
> **Implementation ledger:** Current delivery evidence is tracked in the
> [Package Assurance implementation ledger](../../roadmap-implementation/architecture/package-assurance.md).

## Design at a glance

The offline package contains only these files:

```text
package/
  INSTALL.txt
  requirements.txt
  SHA256SUMS
  SHA256SUMS.sig
  wheels/
    fdai_deployment_cli-<version>-py3-none-any.whl
    <dependency wheels>
```

The signer signs `SHA256SUMS` once with an operator-held Ed25519 private key. The trusted public key
is supplied independently. The package does not carry a trust ceremony, artifact profile, nested
signature, SBOM requirement, provenance document, compatibility matrix, runtime authorization, or
deployment receipt.

## Build

Use the focused builder:

```bash
scripts/deployment/release/build-signed-python-package.sh \
  --out /private/fdai-python-package \
  --signing-key /private/deployment-signing-key.pem
```

The builder creates the deployment CLI wheel, downloads its locked runtime dependencies into
`wheels/`, writes one sorted checksum list, signs that list, and creates a tar archive. It does not
build service images or assemble an Azure deployment payload.

The builder must run under the repository CPython 3.12 environment. That matches the managed host
interpreter used by the install step, so binary wheels are selected for the host that installs the
control package instead of the workstation that happened to assemble it.

Every shipped file except the signature pair is listed in `SHA256SUMS`; the builder fails when
`wheels/` contains anything other than wheel files. Locked workspace path dependencies, such as
the service contracts, are built as wheels because they have no index hash.

## Verify and install

Verify the signature and checksums before invoking pip:

```bash
cd package
openssl pkeyutl -verify -pubin \
  -inkey /private/trusted-package-signer.pub \
  -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig
sha256sum -c SHA256SUMS
python -m pip install --no-index --find-links wheels -r requirements.txt
```

Pip owns Python version, ABI, platform-wheel, dependency, and installation checks. A package that
does not match the target interpreter fails through normal pip behavior.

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
- dependency mirrors outside the wheelhouse;
- runtime promotion, approval, identity, or effect verification.

Owners may still produce any of those artifacts for deployment or release purposes. They are not
package installation prerequisites and are not checked by the global package gate.

## Package inventory

[`config/package-assurance.json`](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/config/package-assurance.json) lists only Python
distributions that currently publish this signed wheelhouse. It is not an exhaustive workspace
inventory. Internal packages need no entry.

The checker validates the Ed25519 signature format selection and confirms that each listed
distribution path matches its `Cargo.toml` name. Pip and the package manager own everything
else.

## Related docs

| To learn about | Read |
|----------------|------|
| Deployment behavior after installation | [Installable Deployment CLI](../deployment/installable-deployment-cli.md) |
| Runtime and Azure artifact delivery | [Disconnected Deployment](../deployment/disconnected-deployment.md) |
| Package implementation evidence | [Package Assurance implementation ledger](../../roadmap-implementation/architecture/package-assurance.md) |
