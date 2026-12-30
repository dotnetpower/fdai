---
description: "Use when adding configuration, examples, fixtures, deployment values, tenant scope, or downstream customization. Prevents customer data and defines the fork boundary."
applyTo: "config/**,docs/**,examples/**,mocks/**,infra/**,rule-catalog/**,console_rs/**,crates/**,services_rs/**,lifecycle_rs/**,extensions_rs/**,tools_rs/**,packages/**,tests/integration/**,.github/**"
---

# Customer-Agnostic Scope

This repository is the **general-purpose, reusable** control plane. It must stay
customer-agnostic so it can be adopted by any tenant, team, or cloud provider (CSP).
**Customer-agnostic** means the code, config, docs, and history contain only generic,
synthetic, or placeholder values - never anything that identifies or belongs to a
specific customer environment.

This file is the single source of truth for scope; the repo root
[copilot-instructions.md](../copilot-instructions.md) and sibling guides
([coding-conventions.instructions.md](coding-conventions.instructions.md),
[language.instructions.md](language.instructions.md)) defer to it.

## Why

- The control plane is designed to be portable across teams, tenants, and clouds; embedded
  customer values break that portability (see [app-shape.instructions.md](app-shape.instructions.md)).
- Customer identifiers, secrets, or private data in a public/shared repo are a security and
  compliance incident, not just a style defect.
- A clean generic core keeps the rule catalog and audit format reusable
  (see [architecture.instructions.md](architecture.instructions.md)).

## Must Not Contain

No customer-specific information of any kind, in **any** artifact (source, config, docs,
tests, fixtures, sample data, commit messages, branch names, PR titles, or git history):

- customer, company, project, or team names
- cloud account identifiers: Azure tenant IDs, subscription IDs, resource IDs (non-Azure
  identifiers such as AWS account IDs or GCP project IDs are TBD; see
  [FDAI Core Principles](../copilot-instructions.md#fdai-core-principles-must))
- resource group, resource, cluster, storage account, or container-registry names
- endpoints, hostnames, IP addresses, resource URLs, connection strings, credentials, secrets,
  tokens, or SAS URLs
- private datasets, logs, traces, screenshots, diagrams, or recorded payloads captured from a
  customer environment
- embeddings, vector indexes, or model artifacts derived from customer data
- rules, thresholds, or policies written for a single customer's setup

## Names and Public Records

Everything that is pushed or written on GitHub is public for good: file history, branch names, commit
messages, issues, pull requests, comments, release notes, and screenshots. GitHub also keeps the
earlier text of an edited issue or pull request. A reader MUST NOT be able to guess a customer, a
meeting, or one installation from them.

- **Name the work by its feature or fault.** This applies to branches, worktrees, task titles, test
  resource groups, and tags. Write `closed-network-update`, not the name of an occasion.
- **Leave out the occasion.** Do not mention a customer, a visit, a meeting, a demo, or the date of one
  as the reason for a change. Say what was wrong and when it happens.
- **Do not describe one installation.** An exact version together with its network setup, region, size,
  or time reads like a real site. Write "an earlier version", or list the versions of a test matrix.
- **Keep private material outside.** Customer guides, meeting preparation, and real screenshots never enter
  the repository. Replace names in a screenshot before it is added.
- The product word "customer" is fine in guides, designs, and screens that speak about customers in general.

[`check-private-content.sh`](../../scripts/agent/check-private-content.sh) stops common mistakes in commits,
pushes, and GitHub text written through Claude Code. It cannot judge every sentence, so read the text once
as a stranger before you publish it. Real names belong only in `~/.config/fdai/private-terms.txt`.

## May Contain (Generic Substitutes)

To keep examples concrete without leaking anything, use synthetic placeholders:

- GUIDs: `00000000-0000-0000-0000-000000000000`
- hostnames/emails: `example.com`, `user@example.com`
- names: `acme`, `example-team`, `<customer-name>`, or clearly fictional values
- config keys and env-var names (the *schema*), never their populated customer values
- generic, portable rules that apply to any tenant

## Downstream Customization Model

- This repo is the generic upstream distribution. A fork is an optional downstream distribution
  that limits or extends capabilities through supported seams. It is not a tenant, deployment
  environment, production state, or autonomy mode.
- Customer-specific code, catalog entries, and adapters that cannot remain generic live in a
  separate downstream distribution. Tenant ids, resource names, endpoints, secrets, environment,
  and promotion state are deployment configuration and SHOULD remain outside source control.
- A fork customizes by **dependency injection** - it registers provider adapters, rules/policies,
  delivery adapters, model providers, and capability overlays at its composition root. A fork
  MUST NOT patch `core/`. See the injectable seams in
  [project-structure.md](../../docs/roadmap/architecture/project-structure.md#customization-via-dependency-injection).
- Upstream and forks may each have zero or many dev, staging, and production deployments. Fork
  detection protects the framework surface only; it MUST NOT branch runtime, RBAC, evidence,
  promotion, or execution behavior. See
  [ADR-0002](../../docs/roadmap/architecture/decisions/0002-independent-runtime-axes.md).
- **Fork walkthrough (procedural)**: the Day-1 checklist, the recipes for each seam, the upstream
  sync procedure, and the hard don'ts all live in
  [downstream-fork-guide.md](../../docs/roadmap/fork-and-sequencing/downstream-fork-guide.md). Point every fork
  maintainer at that guide first;
  [project-structure-dependency-injection.md](../../docs/roadmap/architecture/project-structure-dependency-injection.md)
  lists which seams exist today and which are only designed.
- Keep everything in this repo parameterized and configuration-driven so a deployment supplies its
  own values (environment variables and secret-store references) **without changing core code**
  (see the safety rules in [coding-conventions.instructions.md](coding-conventions.instructions.md)).
- **Downstream sync**: forks pull generic improvements from this upstream repo (rebase/merge
  from upstream `main`); upstream never pulls from a fork.
- **Contribution back**: reusable, generalizable improvements flow upstream as PRs that are
  scrubbed of all customer values first; bespoke logic stays in the fork.

## Editable vs Locked (agent-facing boundary)

An agent working **in a fork** MUST know, before it edits anything, whether a path
is fork-owned or upstream-locked. The single machine-readable source of truth for the
locked set is [scripts/lib/framework-surface.txt](../../scripts/lib/framework-surface.txt)
(consumed by both `check-protected-paths.sh` and the signed integrity manifest). The
rule of thumb: **if a path is listed there, it is LOCKED; otherwise it is editable.**

**LOCKED - a fork MUST NOT add, modify, or delete files here** (customize by DI instead):

| Locked path | What it is |
|-------------|------------|
| `crates/core/fdai-domain-core/` | domain logic of the control loop - never fork-edited |
| `crates/contracts/fdai-contracts/` | versioned event / action / rule / ontology types |
| `crates/ports/fdai-ports/` | injectable port trait **definitions** |
| `crates/core/fdai-agents/` | the 15 agents and their role bindings. Locked by review; `framework-surface.txt` doesn't list it yet |
| `services_rs/core-control-plane/` | Core: control loop, the runtime of the 15 agents (`src/agent_runtime/`), licensing, and the packaged upstream integrity key |
| `services_rs/operator-service/` | Operator service, with the entitlement stamp on its responses |
| `tools_rs/fdai-xtask/` | repository checks |
| `console_rs/` | the console |
| `console/src/entitlement-state.ts`, `console/src/components/entitlement-watermark.tsx` | Console state contract and watermark for an ended Trial |
| `rule-catalog/schema/` | catalog schemas (add entries, never widen a schema) |
| `.github/instructions/` | this normative rule set |

**EDITABLE - a fork owns these freely**:

- Its own crates, for example under `extensions_rs/`, and the `main.rs` of a service that it composes
  itself. There is no plug-in loader and no shared container object.
- **Concrete implementations** of the traits in `crates/ports/fdai-ports/` (the definition is
  locked). No upstream service calls these traits yet, so a fork also needs its own composition.
- **Catalog and policy additions by entry** (schema unchanged): rule-catalog rules,
  ontology `ObjectType`/`LinkType`, `ActionType` entries, Rego risk overlays.
- **Contract extension** in types of the fork's own crate - never by editing a module under
  `crates/contracts/fdai-contracts/`.
- The workspace members in the root `Cargo.toml` (a fork MAY add its own crates).

**The distinction in one line**: changing a **definition** (trait signature, core logic,
schema shape, agent role binding) is LOCKED; **adding an implementation or data entry** that
conforms to an existing definition is EDITABLE. If you feel you must edit a locked file to
get something done, the seam you need either already exists (find it) or is a genuine
upstream gap (open an upstream issue or ship a fork-local wrapper) - see
[downstream-fork-guide.md § 3](../../docs/roadmap/fork-and-sequencing/downstream-fork-guide.md) and the
`fork-customization` skill.

## Enforcement

Do not rely on human review alone. Gate every change:

- **Secret scanning** in CI (e.g., `gitleaks` or `trufflehog`) blocks known secret patterns.
- **GUID rule**: a GUID-shaped id (8-4-4-4-12 hex) MUST be an obvious placeholder, such as
  `00000000-0000-0000-0000-000000000000`. Azure tenant, subscription, and principal ids share this
  shape. `fdai-xtask check-public-ids` enforces the rule in pre-commit, pre-push, and CI. An id that
  Microsoft or a standard publishes MAY appear when `config/public-ids.txt` lists it with its
  meaning, or when it comes from `rule-catalog/collected/`. The check cannot see a shortened id or a
  resource name, so review those by hand.
- **Custom regex check** in CI for other repo-specific tokens (known resource-name
  prefixes, `*.azure.com`/cloud endpoints) is future work.
- **Framework-surface guard**: `scripts/integrity/check-protected-paths.sh` warns (upstream)
  or hard-blocks (fork) any edit to the files a fork MUST NOT touch (the entries of
  `scripts/lib/framework-surface.txt`). A fork opts into
  block mode with `FDAI_FORK=1`, a `.fdai-fork` marker, or `git config fdai.fork true`.
  Runs in the pre-push hook; `.github/CODEOWNERS`
  is its review-time counterpart.
- **Signed integrity manifest** (offline, tamper-evident): `scripts/integrity/check-integrity.sh`
  verifies every framework-surface file against
  [security/integrity/manifest.json](../../security/integrity/manifest.json) (SHA-256 map,
  Ed25519-signed by upstream; the public key ships in the tree). It runs fully offline
  (openssl + python3, no network). A **signature** failure is always an error (a forged
  manifest - a fork cannot mint one without the upstream private key); a **content**
  mismatch is a hard fail in fork mode, advisory upstream. Wired into the **pre-push hook**
  (blocks a fork push that edits the surface). This is
  tamper-**evidence**, not tamper-**proof** (a fork owner still controls their runtime),
  so it complements - not replaces - the guard and CODEOWNERS.
- **Auto re-sign (upstream signer only)**: the `.githooks/pre-commit` hook runs
  `scripts/integrity/resign-if-surface-staged.sh`, which re-signs the manifest and stages it into
  the same commit **whenever a framework-surface file is staged AND the upstream private
  signing key is present** (`secrets/integrity-signing-key.pem` or `$FDAI_INTEGRITY_KEY`).
  This removes the manual "re-sign before release" chore for the maintainer. It is a
  no-op in a fork (no private key), so the fork-facing tamper-evidence is unchanged - a
  fork still cannot mint a verifying manifest. Bypass with `FDAI_SKIP_RESIGN=1`. (Caveat:
  the signer hashes the working tree, so avoid partial staging of a surface file.)
- **Pre-commit hook** running the same checks locally so violations never reach a push.
- Checks run on the **full diff and on new/changed fixtures**, and fail the build on match.

## Review Check

Author and reviewer are both responsible.

- If a diff introduces any customer-identifying value or one-off customer logic, treat it as a
  defect and **block the merge** - no exceptions.
- Fix by moving values into deployment configuration and moving non-generic capability logic into
  a downstream customization distribution.
- If customer data was already committed, it also exists in git history: rotate any exposed
  secret and rewrite history (e.g., `git filter-repo`) before considering it resolved.
