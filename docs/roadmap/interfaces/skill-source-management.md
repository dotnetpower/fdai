---
title: Skill Source Management
---
# Skill Source Management

This document keeps the design for skills that FDAI would fetch from approved GitHub repositories. A
skill is a text with instructions that a model may read.

> **Current state (checked 2026-12-27):** Not built in the Rust version. Only the PostgreSQL tables
> exist. No Rust code registers a source, fetches or scans a skill, or adds one to a prompt. The removed
> Python implementation is described in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/skill-source-management.md).

> Scope: a source would allow FDAI to fetch one path. It would not grant a tool, a role, an identity, or
> permission to act.

## Design at a glance

An enabled source points to one repository path. FDAI finds the exact commit, fetches the declared files,
and keeps them in quarantine. A file that passes the scan and the signature check becomes a disabled
candidate. An Approver may install the candidate, still disabled. An Owner may revoke the source, which
also disables what came from it. Nothing deletes the origin record.

![Design at a glance. The main stages are Approved source, Resolve commit with ETag, Quarantine exact files, Deterministic scan, Publisher verification, Disabled candidate, Approver command, Trusted artifact disabled, Owner revocation, Disable source and artifact, Retain quarantine and provenance.](../../diagrams/generated/fdai-roadmap-interfaces-skill-source-management-01.en.svg)

## Source contract

**Design.** A source can't be changed after registration; a different value needs a new source.

| Field | Meaning |
|-------|---------|
| `source_id` | Stable lowercase name. |
| `kind` | `github_repository`. |
| `location` | `owner/repository`, never an address with a credential. |
| `allowed_path` | The folder with `SKILL.md` and its signature. |
| `authentication_audience_ref` | The name of a secret. The secret itself is never saved or logged. |
| `refresh_policy` | `manual` or `scheduled`. |

## Quarantine and candidates

**Design.** Only `SKILL.md`, its signature, and the references that it declares are fetched. A redirect,
a symbolic link, a wrong path, a partial download, a file that is too large, or a failed sign-in produces
no candidate. Quarantine keeps the exact bytes with their digests, the commit, the signature, and the scan
result. A candidate is always disabled.

## PostgreSQL ownership

`migrations/alembic/0047_20260720_0045_skill_source_quarantine.sql` creates five tables. No Rust code
reads or writes them.

| Table | Planned content |
|-------|-----------------|
| `skill_source` | The registered sources. |
| `skill_quarantine` | Fetched bytes and scan results. |
| `skill_update_candidate` | Disabled candidates. |
| `skill_revocation` | Revocations, only ever added. |
| `skill_source_refresh_state` | Last commit, next refresh, and errors. |

## Refresh scheduling

**Design.** One replica claims a due refresh, so two never fetch the same source. An unchanged source
costs no download. When GitHub limits the rate, the next attempt waits for the time that GitHub names, or
from five minutes up to six hours.

## HTTP surfaces

There is no route for skill sources. The Console page for agent skills reads
`GET /api/v1/agents/skills`. It lists the workflows and action types of FDAI
(`console_rs/src/repos/agents/part2_actor_summary.rs`), not skills from a repository.

**Design.** Readers may list and inspect sources. An Approver approves a candidate, and an Owner revokes a
source. The Operator service holds no identity that can change Azure.

## Approval and revocation

**Design.** Before an installation FDAI checks again that the source is enabled, the candidate still
matches the quarantined bytes, the digest isn't revoked, and the signature is valid. The installed skill
stays disabled. A revocation disables the source and everything from it in one transaction and keeps the
evidence.

## Verification

There is nothing to test yet. Before the first version is enabled, tests must show that a failed scan, a
bad signature, and a revoked source never put text into a prompt.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/skill-source-management.md) |
| Runtime skill prompt eligibility | [../decisioning/prompt-composition.md](../decisioning/prompt-composition.md) |
| Console identity boundary | [operator-console.md](operator-console.md) |
| Durable trusted artifacts | [../architecture/project-structure.md](../architecture/project-structure.md) |
| Source, test, and owner map | [../architecture/code-map.md](../architecture/code-map.md) |
