---
title: Capability bundle lifecycle
---
# Capability bundle lifecycle

This document covers how a fork could add a capability to FDAI, and how it would be installed, turned on, turned off,
and removed.

> **Current state (checked 2026-12-27):** This is a design. **It isn't built in the Rust version.** No Rust code
> installs a bundle, an extension, or a skill, and nothing reads the table `trusted_artifact`. The removed Python
> version is described in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/capability-bundle-lifecycle.md).
>
> **Authority boundary:** A bundle only adds descriptions and reviewed read functions. It never gives a right to
> approve or to act.

## What exists today

A fork changes the product in the source and builds its own images. The data that can be extended without code is the
catalog: rules, action types, workflows, and vocabulary under `rule-catalog/`. A new action type also needs code in
`crates/core/fdai-agents/src/change.rs` before Thor can carry it out. See the
[Downstream Fork Guide](../fork-and-sequencing/downstream-fork-guide.md).

## Bundle registration (design)

A bundle groups the description of a capability, what it is tied to, and the read functions that it brings. It is tied
to a read function, an action type, or a workflow that already exists. The start of FDAI stops when a target is
unknown, when a name exists twice, or when a function has no provider.

## Extension lifecycle (design)

1. **Install:** check the digest, the signature of the publisher, and the FDAI version. The extension starts turned
   off.
2. **Turn on:** build the new list of capabilities first. An error leaves the present list unchanged.
3. **Turn off**, and only then **remove**.

FDAI never downloads code and runs it. A fork builds the code that an extension describes.

### Lifecycle evidence

Each step keeps its own record of who did it and what changed. Records of several runs count together only when they
name the same file, release, and environment.

## Trusted artifacts (design)

The database would keep the exact file, its signature, its publisher, and its state. Extensions and skills use
different signature domains, so a signature for one can't be used for the other. No private key is stored.

## External skill sources

See [Skill Source Management](../interfaces/skill-source-management.md), which isn't built either.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/capability-bundle-lifecycle.md) |
| Composition roots and injectable seams | [Project Structure](project-structure.md#customization-via-dependency-injection) |
| Downstream registration procedure | [Downstream Fork Guide](../fork-and-sequencing/downstream-fork-guide.md) |
| Durable external skill sources | [Skill Source Management](../interfaces/skill-source-management.md) |
