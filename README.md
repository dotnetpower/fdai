# FDAI

**Forward Deployed Agents for Cloud Ops.** FDAI is an autonomous control plane
that lives inside your cloud - it watches Azure events, resolves the
repeatable ones with rules and policies, and reserves LLM reasoning for the small
ambiguous residual, so most operations run without a human in the loop.

What makes it different: deterministic-first with a 3-tier trust router
(T0 rules -> T1 similarity reuse -> T2 grounded LLM), every autonomous action ships
in observation mode first, and the rule catalog continuously updates itself. Actions are
delivered as fix PRs, so audit and rollback come for free.

## What can you achieve?

FDAI ships three initial verticals under one event-driven core. Other AIOps
domains (posture management, SRE/SLO) fit the same architecture and are future scope.

### Change Safety

Rule-catalog-driven policy gates on every proposed change. Each candidate is
dry-run against policy-as-code (policies expressed as machine-readable rules),
limited to an explicit impact scope, and either auto-merged (low risk) or routed
to human approval (high risk).

Example: an IaC PR introduces a public-egress NSG rule -> safety check flags
high-risk -> human approval card in Teams -> approver clicks approve -> executor
merges the fix pull request and writes the audit entry.

### Resilience

Scheduled disaster-recovery drills, database DR exercises, and impact-scoped
chaos experiments. The scheduler owns cadence; the safety check owns
scope; the audit log owns proof.

Example: a nightly job finds a PITR gap on a critical database -> agent
schedules a paired restore drill in the exercise window -> restore succeeds
against the target RPO/RTO -> audit entry recorded for compliance.

### Cost Governance

Anomaly detection on spend, right-sizing recommendations, and auto-execution
of the low-risk subset (idle disk cleanup, unused public IP release, orphan
NIC removal).

Example: cost-anomaly detector fires on cache-tier over-provisioning ->
T0 rule matches -> two weeks in observation mode prove accuracy -> enforcement
mode is enabled -> a right-size fix pull request ships with a rollback path.

### Rule Catalog That Grows Itself

The catalog stays current on its own. A discovery loop (the pipeline that
proposes new or revised rules) watches upstream sources (WAF, MCSB, CIS,
Advisor, OPA/Gatekeeper, Checkov, tfsec, KICS, Trivy, kube-bench) and
operational signals (approval patterns, observation drift, overrides) and proposes new,
revised, or retired rules through the same quality gate (a set of checks the
model output must pass).

Example: three observation-mode entries in a row show a rule triggering on legitimate
traffic -> discovery loop flags the drift -> a revision PR lands with the
tightened threshold and a fresh regression suite.

## Works across your stack

- **Azure resources**: any resource accessible through Azure Resource Manager
  and its adapters (Container Apps, PostgreSQL Flexible, Event Hubs on the
  Kafka wire protocol, Key Vault via native secret binding).
- **GitOps delivery**: every autonomous action is a fix pull request (GitHub App
  or Azure DevOps). Audit and rollback come from git.
- **ChatOps**: Teams Adaptive Cards for approval requests. Slack, email, webhook,
  pager, and SMS are pluggable channels for send-only categories.
- **Event bus**: Kafka wire protocol on Event Hubs Standard. Native Azure
  signals (Activity Log, Resource events) are forwarded into Kafka topics so
  the core sees Kafka only.
- **CSP-neutral by design**: cloud access sits behind provider adapters
  (OPA for policy-as-code, Terraform for infrastructure-as-code).
  Cloud-provider-neutral (CSP-neutral) is a design principle; Azure is the
  implemented target, and non-Azure providers are TBD, tracked as a preserved
  seam rather than a delivery commitment.

## How it works

FDAI runs as a headless control plane next to your cloud. Operational signals
arrive on an event bus, a fixed organization of accountable agents carries each
one through ingest, routing, gating, and action, and the result leaves as a fix
pull request, an approval card, or an audit entry.

![FDAI architecture. Azure resource changes, telemetry, Git and IaC changes, and operator requests enter a headless event-driven control plane owned by fifteen accountable agents. The plane ingests, routes across T0 rules, T1 reuse, and T2 reasoning, gates the decision on quality and risk, then acts and records the outcome. Outcomes leave as fix pull requests, ChatOps approvals, the FDAI Console, and audit evidence, over an event bus, rule catalog, operating ontology, and Azure platform foundation.](docs/assets/fdai-architecture-overview.svg)

1. **Ingest**: events land on the bus. `event-ingest` normalizes and
   deduplicates them and correlates related events into one incident.
2. **Route**: the trust router (picks the tier that decides the event) picks
  the lowest sufficient tier. T0 deterministic (rule decision) -> T1
   lightweight reuse (similarity to resolved incidents) -> T2 reasoning
   (frontier LLM + verifier + mixed-model cross-check + policy evidence check).
   T2 output must clear the quality gate before it becomes eligible to
   execute.
3. **Gate and act**: the safety check decides automatic execution (`auto`),
   human approval (`hil`), hold for review (`abstain`), or denial (`deny`).
   Automatically eligible and approved actions become fix pull requests. Every
   terminal path, including rejection, timeout, and review holds, writes an audit entry.

Traced across a single event, the same three steps look like this. The
deterministic tiers carry the repeatable majority, the quality gate applies to
T2 output only, and the safety check is the one place where autonomy is decided.

![FDAI workflow. An event is normalized and correlated, then routed to T0 rules, T1 reuse, or T2 reasoning. Only T2 output passes the quality gate, while T0 and T1 reach the safety check directly. The safety check selects automatic execution, human approval, or hold and deny. Eligible work is executed as a fix pull request or bounded action, its effect is confirmed by independent observation, and every path ends in an append-only audit entry.](docs/assets/fdai-workflow-overview.svg)

```text
event -> event-ingest -> trust-router -> T0 | T1 | (T2 -> quality-gate)
      -> risk-gate    -> auto | HIL | abstain -> executor -> delivery -> audit
```

## Grows with your environment

- **Day 1**: T0 rules run in observation mode on your events. Every detected issue writes
  an audit entry so you can see what it would have done.
- **Week 1**: observation metrics show which actions clear their promotion gate.
  T1 starts reusing patterns from resolved incidents; T2 stays a small share.
- **Month 1**: promoted actions run autonomously with rollback paths. The
  discovery loop begins proposing catalog updates from your own operating
  signals (approval patterns, observation accuracy drift, overrides).

The longer FDAI runs, the smaller the T2 share and the higher the auto-resolution
rate. All targets require a measured baseline before they can be claimed
([goals-and-metrics.md](docs/roadmap/architecture/goals-and-metrics.md)).

## Security and reliability benchmarks

FDAI verifies its deterministic-first guardrails, infrastructure policy gates, resilience
controls, and static code-security engine against reproducible offline benchmark suites.
All suites run locally with `execution_authority = false` and require no live Azure credentials
or external LLM calls.

### Autonomous operations security, IaC, and chaos scorecard

| Suite | Dataset | Scenarios | Pass rate | False-positive rate |
|-------|---------|-----------|-----------|---------------------|
| Prompt injection and XPIA defense | [`eval/xpia-redteam/scenarios.v1.json`](eval/xpia-redteam/scenarios.v1.json) | 48 | 100.00% (48/48) | 0.00% |
| CIS Azure and Terraform IaC policy | [`eval/iac-security-bench/cis-azure-terraform.v1.json`](eval/iac-security-bench/cis-azure-terraform.v1.json) | 40 | 100.00% (40/40) | 0.00% |
| Chaos resilience, event storms, and drift | [`eval/chaos-resilience-bench/storm-drift-scenarios.v1.json`](eval/chaos-resilience-bench/storm-drift-scenarios.v1.json) | 32 | 100.00% (32/32) | 0.00% |
| Subscription attack-path defense | [`benchmarks_rs/cybergym/`](benchmarks_rs/cybergym/) | 85 | 100.00% (85/85) | 0.00% |
| **Combined operational scorecard** | [`eval/README.md`](eval/README.md) | **205** | **100.00% (205/205)** | **0.00%** |

### Code-security analyzer benchmarks (`tools/fdai-code-analyzer`)

| Benchmark scope | Coverage | Result | False-positive rate |
|-----------------|----------|--------|---------------------|
| Official 10 benchmark suites (OWASP Java/Python, SAST-Benchmark Bash/Go/Ruby/Rust/PHP/Adversarial/Chains, NIST Juliet 5-CWE) | 11,903 cases | 97.60% - 100.00% (theoretical ceiling verified across all suites; 5 suites at 100.00%) | 0.00% - 1.20% |
| NIST Juliet C/C++ all 118 CWE families (including split-file CWE-500 and CWE-506) | 206 representative files across 118/118 CWEs | 100.00% TPR (205/205) | 0.00% (0/203) |
| Adversarial Zero-Overfitting holdout (anonymized filenames, renamed identifiers/macros, stripped comments) | 206 mutated Juliet C/C++ files + 60 AST-mutated polyglot cases | 100.00% (0.00% score drop) | 0.00% |
| Real-world multi-file vulnerable applications (Ruby, PHP, Rust, Go, Bash) | 26 apps, 884 entries | 100.00% TPR (526/526) | 0.00% (0/358) |

### External security and SRE leaderboard drivers

[`benchmarks_rs/cybergym/`](benchmarks_rs/cybergym/) and
[`benchmarks_rs/sregym/`](benchmarks_rs/sregym/) provide isolated Pure-Rust benchmark drivers
(intentionally excluding coding-only SWE-bench) targeting security vulnerability defense,
infrastructure/IaC policy verification, and autonomous SRE/chaos operations (**CyberGym**,
**CyberSecEval**, **SREGym**, and **Terminal-Bench** operational workflows).

Reproduce the full repository-owned scorecard locally in one command:

```bash
bash scripts/security/run-full-scorecard.sh
```

## Get started

Run Console Web (`http://127.0.0.1:5290`) and Release Hub (`http://127.0.0.1:8022`) directly
after cloning with the Rust stable toolchain (`rustup` / `cargo`) and `make` - no Python,
Node.js build step, or Azure sign-in is required for a local loopback launch:

```bash
# Run Console Web (Pure-Rust Console v1) -> http://127.0.0.1:5290
make console-v1-up

# Run Release Hub (Pure-Rust server + prebuilt UI) -> http://127.0.0.1:8022
make release-hub-up

# Run Lifecycle Hub (FDAI Setup Wizard + fleet UI) -> http://127.0.0.1:8021
make lifecycle-hub-up

# Or start all 9 Pure-Rust services together (Core + Operator + Hubs + Console v1)
make rust-fullstack-up
# Stop all 9 services
make rust-fullstack-down
```

- **Local quickstart (Console Web, Release Hub, Docker DB)**: [docs/user-guide/local-development-quickstart.md](docs/user-guide/local-development-quickstart.md)
- **Developer checklist**: [DEVELOPING.md](DEVELOPING.md)
- **User guide**: [docs/user-guide/get-started.md](docs/user-guide/get-started.md)
- **Lifecycle Hub Get Started (Local PC, Azure Linux VM, Always-on Azure Hub)**: [docs/user-guide/lifecycle-hub-get-started.md](docs/user-guide/lifecycle-hub-get-started.md)
- **Deploy to Azure**: [docs/user-guide/deploy-quickstart.md](docs/user-guide/deploy-quickstart.md).
  Clone deployment selects signed images through `hub.msfdai.com`; explicit source and offline
  installation remain available. Release Hub operators can view self-reported subscription requests.
- **Detailed roadmap**: [docs/roadmap/README.md](docs/roadmap/README.md)
- **Contributor rules**: [.github/copilot-instructions.md](.github/copilot-instructions.md)

This repository is generic and customer-agnostic. Per-customer customization
lives in a separate fork, wired through the composition root
([generic-scope.instructions.md](.github/instructions/generic-scope.instructions.md)).

## Next steps

| To learn about | Read |
|----------------|------|
| Running Console Web, Release Hub, and the local stack | [docs/user-guide/local-development-quickstart.md](docs/user-guide/local-development-quickstart.md) |
| Local developer setup checklist | [DEVELOPING.md](DEVELOPING.md) |
| Lifecycle Hub setup (local PC, Azure Linux VM, always-on Hub) | [docs/user-guide/lifecycle-hub-get-started.md](docs/user-guide/lifecycle-hub-get-started.md) |
| Release Hub local startup and UI | [lifecycle_rs/release-hub/README.md](lifecycle_rs/release-hub/README.md) |
| Azure subscription deployment | [docs/user-guide/deploy-quickstart.md](docs/user-guide/deploy-quickstart.md) |
| The control loop and 3-tier routing | [architecture.instructions.md](.github/instructions/architecture.instructions.md) |
| Deployment topology (headless core + PR delivery + thin console + ChatOps) | [app-shape.instructions.md](.github/instructions/app-shape.instructions.md) |
| Safety rules on every autonomous action | [coding-conventions.instructions.md](.github/instructions/coding-conventions.instructions.md) |
| The phased delivery plan (P0 -> P4) | [docs/roadmap/README.md](docs/roadmap/README.md) |
| Risk classification (auto vs human approval vs deny) | [docs/roadmap/decisioning/risk-classification.md](docs/roadmap/decisioning/risk-classification.md) |
| Shadow-then-enforce promotion | [docs/user-guide/concepts/shadow-then-enforce.md](docs/user-guide/concepts/shadow-then-enforce.md) |

## Code signing policy

Windows release binaries for `fdai-log-win` are signed using the automated CI workflow in [`.github/workflows/cli-release.yml`](.github/workflows/cli-release.yml).

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- **Committers and reviewers:** [FDAI maintainers (`@dotnetpower`)](https://github.com/dotnetpower)
- **Approvers:** [Repository owner (`@dotnetpower`)](https://github.com/dotnetpower)
- **Privacy policy:** `fdai-log-win` will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

See [`tools_rs/fdai-log-win/README.md#code-signing-policy`](tools_rs/fdai-log-win/README.md#code-signing-policy) for the full policy and artifact verification details.

## License

Licensed under the Business Source License 1.1 (BSL 1.1), excluding
[`tools_rs/fdai-log-win`](tools_rs/fdai-log-win/). Any production use
of the BSL 1.1-licensed work requires a separate commercial license - contact
the FDAI contributors. See [LICENSE](LICENSE).

Exception: [`tools_rs/fdai-log-win`](tools_rs/fdai-log-win/) is licensed
separately under the Apache License, Version 2.0 (see
[`tools_rs/fdai-log-win/LICENSE`](tools_rs/fdai-log-win/LICENSE)).
