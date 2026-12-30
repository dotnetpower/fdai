---
title: Code Security Findings (Detected Issues)
---

# Code Security Findings (Detected Issues)

This document describes what FDAI does with a security problem in source code: how it combines reports, sets a priority,
records a decision, and checks a fix. [Code Security Scanning](code-security-scanning.md) describes the scan itself.

> **Current state (checked 2026-12-27):** This works in the Console, in Rust. The signed remediation pack with its helper
> program, the import of results from a coding agent, the review package of Heimdall, and the evaluation command were Python
> and are gone. The files for them in `rule-catalog/code-security/` remain. The Console shows a few of them as reference, and
> no scan uses them. The earlier design is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/operations/code-security-findings.md).

## Design at a glance

| Problem | What FDAI does |
|---------|----------------|
| Two tools report the same line | One issue that names both tools |
| Too many issues with the same word "high" | A score from severity, proof, exposure, and known attacks gives a priority from P0 to P3 |
| Nobody knows whether a fix worked | A claimed fix is closed only after a later scan doesn't find the issue |
| An accepted risk is forgotten | It needs a reason, a second person who approves, and an end date |

Page: **Code Security** in the Console. Code: [`code_security_enterprise.rs`](../../../crates/core/fdai-domain-core/src/code_security_enterprise.rs) for the decisions
and [`repos/code_security_enterprise`](../../../console_rs/src/repos/code_security_enterprise) for scans and storage.

## Pipeline

1. A scan of a registered repository or an uploaded SARIF file produces reports.
2. Reports for the same place become one issue.
3. The issue gets its exposure from the recorded Azure resources, and then a priority.
4. Issues of the same kind in the same file form a fix group.
5. A person decides, and the next scan checks the result.

A scan with a failed or missing tool is stored as incomplete. It never counts as "nothing found".

## SARIF ingestion

SARIF is the common file format for scan results. The Console accepts version 2.1.0 at
`POST /api/v1/operations/code-security/import-sarif`.

| Limit | Value |
|-------|-------|
| File size | 2 MiB |
| Results | 500 |
| Runs | 32 |
| Rules in one run | 2,000 |
| Nesting | 64 levels |

Text in the file is data. Paths and web addresses are cleaned before they are stored. A run with secrets in it is stored with
the secrets masked.

## Severity model

The words mean different things, and FDAI keeps them apart:

| Word | Meaning | Values |
|------|---------|--------|
| Severity | How bad the problem can be | critical, high, medium, low, undetermined |
| Confidence | How sure FDAI is | hypothesis, reported, corroborated, verified, proven |
| Exposure | Whether the code runs, and who can reach it | Not deployed, internal, internet, internet behind a firewall |
| Priority | What to fix first | P0, P1, P2, P3 |

- The severity of a known vulnerability follows its CVSS score. Otherwise it comes from the rule or from the tool. When two tools disagree, the higher one counts. The rubric with severity
  ranges in `severity-rubric.yaml` isn't used.
- Confidence rises to `corroborated` when at least two tools report the same place.
- `proven` comes from the test described in [Code Security Scanning](code-security-scanning.md#proof-lane-opt-in). Read its
  limits there first.

The priority is a sum of points: 72 for critical down to 14 for low, up to 14 more for proof, 18 for a weakness that attackers
use today, up to 12 for a high probability of attack, and 16 for code on the internet. Code that isn't deployed loses 8.

| Points | Priority | Fix within |
|--------|----------|------------|
| 80 or more, or attacked today and open to the internet without a firewall | P0 | 3 days |
| 58 | P1 | 14 days |
| 32 | P2 | 30 days |
| Less | P3 | 90 days |

A hypothesis can't be P0. The days can be changed in the policy. The
operating rules screen uses the same days for the vulnerabilities of Azure resources, so one vulnerability never has
two deadlines.

## Canonical issues and fix groups

Reports are the same issue when repository, file, line, and kind of weakness are equal. For a library, the advisory and the
package count too. So a problem that moves to another line is a new issue.

A fix group holds the issues with the same kind of weakness and the same place to fix. Groups are numbered `FG-001`, `FG-002`,
and so on, with the highest priority first.

A person can record one of these decisions:

| Decision | What it needs |
|----------|---------------|
| Triaged, in progress, reopen | Nothing more |
| Fix claimed | A later scan |
| False positive | A reason |
| Accepted risk | A reason, an end date within 180 days, and the approval of a different person |

An accepted risk is a request at first. The issue stays open with the state "waiting for approval" until another person with the
role Approver or Owner signs in and approves it in the Console. The shared control token can't approve it, and a request made with the token is never
approved. An
installation with only one person can't accept a risk. Requests from older versions, where the name of the approver was
typed, count as not approved.

## Remediation pack

Today a pack is a **record**, not a set of files. `POST .../fix-groups/{id}/remediation-pack` checks the request and stores the
issues, the mode, a digest, and the result of the checks. FDAI writes no patch and opens no pull request.

- **A plan inside FDAI** (`shadow_draft`) is always possible.
- **A pack for an outside coding tool** needs a provider in
  [`code-security-agent-providers.yaml`](../../../config/code-security-agent-providers.yaml). The list is empty, so FDAI refuses
  with status 403.
- **A proposed patch** is always refused, because no step exists in which a second person approves a pack.

The files in `rule-catalog/code-security/remediation-pack/` describe an assistant prompt for the old pack format. The Console
doesn't create that format.

## Result import and verification

FDAI has no import for the result file of a coding agent. A person marks an issue as "fix claimed" instead. When the next scan
of the repository doesn't find the issue, FDAI writes `verified_fixed`. Two things must be true:

- The scan was complete. A scan without the analyzer confirms no fix.
- An earlier scan of the same repository found the issue. An issue from a container image or an import isn't confirmed this way.

> **Limit:** FDAI's own container images don't contain the analyzer, so a deployed Console never confirms a fix by itself.

## Agent ownership and authority

- **No agent takes part.** The Console runs the scan and stores the result. Heimdall publishes no event about it.
- **No alerts.** `config/notifications-matrix.yaml` names two routes for code security, and no Rust code sends to them.
- **Roles:** a change needs a Contributor or a higher role.
- **A second person approves an accepted risk.** FDAI takes both names from the sign-in and refuses the same person twice.
- **Pull requests:** the policy gate gives an advice in the mode `shadow` and a refusal in the mode `enforce`. It blocks P0
  issues, weaknesses that attackers use, active secrets, and forbidden licenses.
- **Attack paths:** issues can appear as a step on the attack paths of the security pages.

## Licensing

FDAI's rules are its own. The Console finds the licenses of libraries and compares them with the forbidden list in the policy.
The default list has AGPL-3.0, GPL-3.0, and SSPL-1.0. Results from other tools keep the name of the tool.

## Failure behavior

| Situation | Result |
|-----------|--------|
| A tool is missing or fails | The scan is stored as incomplete, and the receipt names the tool |
| A scan is interrupted | Nothing is saved |
| Another scan is running | The Console answers `scan_capacity_busy` |
| The SARIF file is too large | The Console answers `sarif_payload_too_large` |
| The database is missing | Decisions and packs aren't stored |

## Evaluation harness

**Not built** for the whole pipeline. The YAML and JSON files in `rule-catalog/code-security/evaluation/` are test cases and
results from the Python version. The analyzer has its own measurement, see
[Code Security Analysis Engine](code-security-analysis-engine.md#measurement-and-promotion).

## Verification

Unit tests next to the code cover the score, the merge, the masking of secrets, the protected paths, and the rules for
decisions. A test of the whole way, from a real scan to a confirmed fix, is missing.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/operations/code-security-findings.md) |
| Deterministic scanning lane and sandbox | [Code Security Scanning](code-security-scanning.md) |
| Cloud security assessment | [Assurance Twin](assurance-twin.md) |
| Vulnerability and threat-intel sources | [Rule Catalog Collection](../rules-and-detection/rule-catalog-collection.md) |
| Fixed agent roles | [Agent Pantheon](../agents/agent-pantheon.md) |
| LLM tiers and data residency | [LLM Strategy](../architecture/llm-strategy.md) |
| Tracking issue | [Issue #1966](https://github.com/dotnetpower/fdai/issues/1966) |
