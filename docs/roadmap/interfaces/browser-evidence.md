---
title: Browser Evidence Collection
---
# Browser Evidence Collection

Browser evidence collection is the design for reading a dashboard or older web page that has no API. It
captures a limited, read-only picture of the page. It is no remote browser, and it can't approve or
change anything.

> **Current state (checked 2026-12-27):** Capture isn't built in the Rust version: no service opens a
> browser, stores a capture, or deletes an expired one. The tables, two database views, and the
> inspection pages exist. Because nothing writes captures, `GET /browser-evidence` on the Operator
> service answers `404` with `browser_evidence_not_collected`.

The removed Python implementation is described in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/browser-evidence.md).

## Design at a glance

The server picks an exact policy for one origin and accepts a request without credentials. An isolated
worker opens a temporary browser context, captures the declared parts, and removes sensitive content.
The clean bytes are hashed and stored with an audit entry, and everything taken from a page is marked as
untrusted.

![Design at a glance. The main stages are Typed capture request, Origin and DNS policy, Ephemeral Playwright context, Visual and text redaction, Deterministic hashes, Content-addressed artifact, Append-only custody audit, Human and API comparison, Read-only inspection.](../../diagrams/generated/fdai-roadmap-interfaces-browser-evidence-01.en.svg)

## Contracts and ownership

| Responsibility | Present state |
|----------------|---------------|
| Policy, redaction, hashing, capture worker | Not built |
| Capture metadata and custody | Tables only: `migrations/alembic/0052_*` and `0085_*` |
| Read views for the Operator role | `migrations/services/0128_*` and `0154_*` |
| Inspection route | `crates/adapters/fdai-http-runtime/src/live_infra/operator_reads.rs` |
| Console page | `console_rs/src/repos/evidence/part3_browser_evidence.rs` |

A capture service should expose one operation: capture with a policy and a request. It offers no click,
typing, clipboard, script, upload, or download, and never hands out a browser.

## Server-owned origin policy

The rest of this page, up to the inspection surfaces, is a design. A policy has a fixed id and version. A
request names that pair and can't set any of these values itself:

- **Destination:** exact HTTPS hosts, port 443, path prefixes, and allowed query keys.
- **Sign-in:** a reference to a sign-in profile. The credential stays in the worker.
- **Redirects:** a maximum count and exact trusted targets.
- **Limits:** response, screenshot, and text size, number of selectors, timeout, and retention days.
- **Redaction:** page regions, text patterns, and marker secrets that must never appear.

HTTP, other ports, user information in a URL, and fragments are always refused.

## Network and interaction safety

Each navigation, redirect, and connection resolves the name again. Every address must be public and the
same as at the start; private, loopback, link-local, and metadata addresses stop the capture. Only `GET`
and `HEAD` are allowed. Forms, downloads, popups, file pickers, the clipboard, and requests to other
origins are blocked. One blocked request makes the whole capture invalid; a partial capture isn't kept.

## Isolated runtime

A capture counts only when the worker proves that it has no executor identity, no host file system, a
clean environment, outgoing traffic only to the policy's destinations, and a temporary browser profile.
No such worker image exists. When a browser is missing, times out, or crashes, the result is
`unavailable`, never an invented success.

## Redaction and immutable artifacts

Sensitive regions are masked before a screenshot leaves the browser. Text passes patterns for secrets,
the policy's patterns, and size limits before it is hashed or stored. A missing mask makes the capture
invalid. A stored capture names its policy, source, time, hashes, redactions, browser version, audit
entry, and expiry. Its id is the hash of its content, so it can't be replaced by something else. Text
found on a page is evidence, never an instruction.

## Operator and workflow surfaces

**What exists.** The Operator route reads the view `operator_browser_evidence_metadata`. The Console page
`/evidence/browser-evidence` reads the table itself and shows metadata only: address, policy, hashes,
capture and expiry time, legal hold, and the number of suspicious instructions and redactions. Neither
returns a screenshot or page text, and neither can start a capture.

**Not built.** A tool for the narrator and a workflow step that collects evidence.

### Inspection workspace contract

The database view of `migrations/services/0154_*` was made for a richer workspace with paging, a count of
withheld records, and a link to the exact audit entry. No Rust route reads it yet.

- Withheld records show only a reason and a count, never the address or policy.
- Filters are exact: capture id, host, policy, time range, retention state, and audit reference.
- Legal hold comes first, then expired, expiring within seven days, and retained. An expired record is
  shown as waiting for deletion only until it is deleted.
- An audit link is shown only when exactly one entry matches.

The Console page has filters for retention, findings, and text.

## Shadow measurement and promotion

A capture may be compared with what a person or an API reports. A conflict or a missing reference means
no answer. The comparison never promotes anything. Before a promotion review, the policy and browser
image should show measured accuracy on a fixed set, no escape from the network, sign-in, or redaction
rules, and successful drills for timeout, crash, and retention.

## Operations and incident response

Nothing runs today, so there is nothing to operate. Terraform still contains a cleanup job in
`infra/modules/compute/container-apps/browser_evidence_cleanup_job.tf` that would start a deleted Python
module. `browser_evidence_cleanup_cron_expression` accepts only an empty value, so the job is never
created.

When capture exists, treat a missing isolation proof, a marker secret, a changed address, or a hash that
doesn't match as a security event: stop the worker, keep the records, revoke the sign-in profile, and
never widen a policy to make a capture pass.

## Verification

The Console page and the Operator route have tests in `console_rs/src/domains/evidence/tests.rs` and
`services_rs/core-control-plane/src/operator_requests_pg_tests.rs`. A capture worker needs tests for each
rule above and a run of the real browser image with restricted network access.

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Policy, capture, redaction, comparison | not-started | none | Not built. |
| Tables and read views | implemented | `migrations/alembic/0052_*`; `migrations/alembic/0085_*`; `migrations/services/0128_*`; `migrations/services/0154_*` | Nothing writes captures. |
| Expiry cleanup | not-started | `infra/modules/compute/container-apps/browser_evidence_cleanup_job.tf` | The job can't be enabled. |
| Operator metadata route | implemented | `crates/adapters/fdai-http-runtime/src/axum_server/part2b_dispatch_axum_routes.rs` | Answers `404` while no capture exists. |
| Console page | implemented | `console_rs/src/repos/evidence/part3_browser_evidence.rs` | Metadata only. |
| Promotion evidence | not-started | none | Not built. |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/browser-evidence.md).

### Remaining work

- [ ] Decide whether browser capture is still wanted. If not, remove the tables, page, and Terraform job.
- [ ] If it is, build the capture worker with the policy and redaction rules above.
- [ ] Add expiry cleanup before the first capture is stored.

## Related docs

| To learn about | Read |
|----------------|------|
| Module and DI boundaries | [Project structure](../architecture/project-structure.md) |
| Identity, egress, and untrusted content | [Security and identity](../architecture/security-and-identity.md) |
| Operator tool authority | [Operator console](operator-console.md) |
| Local and deployed runtime parity | [Runtime parity](../deployment/dev-and-deploy-parity.md) |
| Workflow step authority | [Process automation](../decisioning/process-automation.md) |
