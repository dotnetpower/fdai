---
title: Review code security findings
description: Inspect code security findings, reported data flows, retained source context, and rule-specific fix guidance in Operations > Code security.
---

# Review code security findings

Use **Operations > Code security** to inspect a finding's code location, reported data flow, and
rule-specific fix guidance. The detail panel is read-only: it does not edit repositories, run
suggested commands, approve changes, or mark a fix verified.

## Review a finding

1. Open a finding from the inbox or its exact `item` link. An exact finding link takes precedence
   over conflicting language and severity facets.
2. Read the source panel and the inline review comment card below it before reviewing deployment
   metadata. The desktop detail panel uses up to 1040 pixels and becomes full-width on narrow
   screens. Syntax colors follow the file language and light or dark theme. When a measured fixed
   version or deterministic rule pattern applies to the displayed line, the review card shows a
   dual-gutter **Suggested changeset** diff draft for you to inspect or copy. The shaded line marks
   the reported location, not additional verification.
3. Check the source label:
   - **Commit-pinned source** comes from a regular Git blob at the finding's recorded revision,
     not from the current worktree. Use **Earlier lines** or **Later lines** to navigate.
   - **Scanner context** is the retained scanner snippet.
   - **Retained scan source** comes from a historical acquisition snapshot, even when no local Git
     checkout is registered. Repository and revision records and the scanner's original code
     location must match. This does not claim that a saved tree-id alone verifies the entire snapshot.
   - **Scanner expression (not file source)** is an expression retained in a reported flow when
     the original file or revision is unavailable. It is not a reconstructed source file.
4. Select a source, intermediate step, or sink to inspect that step's file and line.
5. Review the fix guidance, advisory links, and verification steps. Dependency fixes are distinct
   from SQL, path traversal, command injection, DOM output, configuration, and secret findings.

Secret findings withhold source. Missing or mismatched retained source, oversized files,
unsupported encodings, and invalid locations remain explicit unavailable states. A failed
original-source request preserves the existing code display and offers retry.

## Understand the fix boundary

The guidance does not invent a fixed dependency version or claim a patch was applied. A supported
package name can expose a dependency-inspection command for you to copy and run locally.
Configuration-specific or unsupported transformations require review rather than a generic patch.

Existing adjudication and remediation-pack controls remain separate. A fix claim is not proof of
resolution: independent rescanning and sufficient coverage are still required.

## When scans run and what they cover

The Console scans each registered repository that has a local path every day at 20:00 UTC. A
repository can have another schedule: five cron fields, in UTC. When the Console was off at the
start time, or stops during a scan, it scans once after it is back. An interrupted scan is not
saved. If the vulnerability list is a day old or older, it is refreshed
first. **Scan Repository Now** starts a scan at any time. To stop scheduled scans, set
`FDAI_CODE_SCAN_SCHEDULER_DISABLED` to `true`.

A scan is **Complete** only when nothing was cut off. Open a run in the scan history to see:

- the source files that were checked, and those that were too large or could not be read;
- the folders that are left out on purpose, such as documents, sample data, and build output;
- the files that Git ignores. No commit holds them, so they are not checked, also not for secrets;
- the findings that a comment in the code accepted with a reason;
- the findings of a simple rule that the deep analysis cleared. This happens only when the deep
  analysis checked all the code; and
- the packages that did not fit in the list. An exported SBOM has every stored package.

## Stop a new finding before it is merged

CI runs the same scan on every pull request that changes scanned files, and the pull request cannot
be merged while the scan has a finding or could not check some code. When a pull request changes
`Cargo.lock` or `package-lock.json`, CI also checks the packages. Only an advisory that the base
commit does not already have counts, so a newly published advisory does not stop unrelated work.

To run the same check before you push:

```bash
bash scripts/security/check-code-security.sh
```

Fix each finding. If the code is safe, accept the finding with a comment on the line above that
names the rule and says why:

```rust
// fdai-ignore: <rule-id> reason=<why this is safe>
```

## Source context API

```text
GET /api/v1/operations/code-security/issues/{issue_id}/source-context?radius=12
GET /api/v1/operations/code-security/issues/{issue_id}/source-context?step=0&line=40&radius=12
```

The server resolves the registered repository or retained acquisition snapshot and revision from
the finding. Clients cannot name an arbitrary repository or file. `step` selects a recorded flow step; `line` centers a bounded
window in that file. Radius is at most 25 lines on each side.

Git reads have deadlines and a 512 KiB file limit. Symlinks and binary files are not displayed.
Responses use `Cache-Control: no-store`, identify source provenance, and retain
`execution_authority: false`.

## Next steps

| To learn about | Read |
|---|---|
| Finding identity and remediation packs | [Code Security Findings](../roadmap/operations/code-security-findings.md) |
| Exact-revision scans and honest coverage | [Code Security Scanning](../roadmap/operations/code-security-scanning.md) |
