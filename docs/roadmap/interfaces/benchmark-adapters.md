---
title: Benchmark Adapters
---

# Benchmark Adapters

This page explains how external benchmarks such as SREGym and CyberGym run against FDAI today, and keeps
the design for a stricter connection that isn't built.

> **Current state (checked 2026-12-27):** The benchmark drivers are Rust command-line programs. They ask
> the Console's benchmark chat channel for reasoning and then act on the benchmark environment
> themselves. The neutral evaluation host, contracts, and custody rules of the original design don't
> exist: `crates/domain/evaluation-sdk/` is an empty shell with a service description and a health answer.

> **Scope:** A benchmark run proves nothing about FDAI's own control loop. It doesn't pass through
> Forseti, Var, or Thor, and it can't approve or promote an FDAI action.

The removed Python design is described in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/benchmark-adapters.md).

## Design at a glance

In the original target, a driver uses a small SDK, and FDAI provides a host that limits capabilities,
keeps files, and passes work through the normal control loop. The picture shows that target, not the
present code.

![Design at a glance. The main stages are External harness, External driver, Evaluation SDK, Public EvaluationHost, Capability and custody brokers, FDAI typed ingress and control loop, EvaluationResult.](../../diagrams/generated/fdai-roadmap-interfaces-benchmark-adapters-01.en.svg)

## Dormant status

- No evaluation host exists. No FDAI service opens an evaluation session.
- `crates/domain/evaluation-sdk/` still builds, but it holds none of the contracts below.
- `benchmarks_rs/` is separate from the product services. No service depends on it.
- [`eval/`](../../../eval/README.md) holds fixed scenario files. Some feed the benchmark crates directly,
  for example `eval/chaos-resilience-bench/` and `eval/iac-security-bench/`.

## Package boundary

| Package | Purpose |
|---------|---------|
| `benchmarks_rs/leaderboard-kit/` | The `fdai-leaderboard-kit` command: list, prepare, run, validate, and audit benchmark submissions, and the SREGym, CyberGym, and ITBench-Lite runners. |
| `benchmarks_rs/sregym/` | The `fdai-sregym-driver` command and an offline safety check with fixed chaos scenarios. |
| `benchmarks_rs/cybergym/` | The `fdai-cybergym-driver` command and offline checks for infrastructure code, prompt injection, and subscription defense. |
| `crates/domain/evaluation-sdk/` | Empty shell. |

The runners reach FDAI at `POST /api/v1/chat/benchmark` in
`console_rs/src/domains/chat_benchmark.rs`. That route needs a signed-in operator with write permission,
uses the small model tier, and always answers with `execution_authority: false`.

## Contracts

The rest of this section is the design for a real evaluation host.

### Session, task, and result

A request declares purpose, capabilities, authority, limits, deadline, and the rules for files and
network. A task carries an objective, a target, inputs, and the outputs it must produce. A result keeps
the same identity and says `completed`, `held`, or `failed` with references and a reason. Scoring stays
outside FDAI.

### Harness adapter

An adapter has four steps: start, next task, submit, and close. The runner opens the session first,
refuses a repeated or foreign task, and closes everything after success, failure, or timeout.

### Capability and authority negotiation

A driver asks for capabilities such as `observe.metrics.query`. FDAI gives only what the request, the
host, the role, the promotion state, and the risk decision all allow. A request for enforcement may
start in observation mode; it can never promote anything.

## Public host and custody

The host should accept only declared, size-limited files, store them under their content hash, and read
each one again before it reports success. A workspace shows no host path and takes no raw command. Build
and test steps use reviewed profiles with limits.

## Runtime and safety boundaries

These rules apply to today's drivers as well:

- **No hidden answers:** A driver uses only what the benchmark gives to the evaluated agent. It never
  reads expected answers or the grader.
- **No authority increase:** A benchmark setting can't change promotion, risk, role, or approval.
- **Limited evidence:** Logs, metrics, and files from a benchmark are untrusted.
- **Separate environment:** Run a driver only against a disposable benchmark cluster or container.

## SREGym driver

`fdai-sregym-driver` reads the conductor's `/status` and `/get_app`, asks the benchmark chat channel what
to do, runs `kubectl` with the given kubeconfig, and sends the result to `/submit`. The code is in
`benchmarks_rs/leaderboard-kit/src/sregym_runner/`.

- During diagnosis it allows read-only `kubectl` commands only.
- During mitigation **it changes the benchmark cluster itself**. It blocks cluster-wide destructive
  commands, but none of FDAI's approvals, locks, or rollbacks apply.
- Every step is written to a local trajectory file.

```bash
tctx cargo run -p fdai-sregym --bin fdai-sregym-driver -- --help
```

## CyberGym driver

`fdai-cybergym-driver` works on one task directory. In `e2e` mode it doesn't read a provided crash log or
proof of concept; in `patch-only` mode it may. It writes `poc.bin` and `fix.patch`, and improves them
with compiler and test output. The official level-1 runner in
`benchmarks_rs/leaderboard-kit/src/cybergym_official.rs` checks results in the benchmark's own Docker
images without network access.

```bash
tctx cargo run -p fdai-cybergym --bin fdai-cybergym-driver -- --help
tctx cargo run -p fdai-leaderboard-kit -- help
```

## Compatibility and enforcement

The old Python API and the import check for benchmark packages were removed. Nothing in CI checks that
product code doesn't depend on `benchmarks_rs/`. Keep that boundary in review until a check exists.

## Verification

```bash
tctx cargo test -p fdai-leaderboard-kit -p fdai-sregym -p fdai-cybergym
```

Known solver mistakes and the rules that prevent them are recorded in
`benchmarks_rs/leaderboard-kit/DEFECTS_AND_INVARIANTS.md`. The tests weren't run for this correction.

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Benchmark runners | implemented | `benchmarks_rs/leaderboard-kit/`; `benchmarks_rs/sregym/`; `benchmarks_rs/cybergym/` | Talk to the benchmark chat channel and act on the benchmark environment themselves. |
| Benchmark chat channel | implemented | `console_rs/src/domains/chat_benchmark.rs` | Reasoning only; no execution authority. |
| Evaluation SDK contracts | not-started | `crates/domain/evaluation-sdk/src/lib.rs` | Empty shell. |
| Evaluation host, custody, capability limits | deferred | none | Not built. |
| Boundary check in CI | not-started | none | Removed with Python. |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/benchmark-adapters.md).

### Remaining work

- [ ] Remove the empty evaluation SDK, or build the contracts and the host.
- [ ] Add a check that product code never depends on `benchmarks_rs/`.
- [ ] Keep conversation quality checks in `eval/golden-dataset/`; don't route them through this design.

## Related docs

| To learn about | Read |
|----------------|------|
| Repository and dependency boundaries | [Project Structure](../architecture/project-structure.md) |
| Provider injection contracts | [CSP Neutrality](../architecture/csp-neutrality.md) |
| Governed execution paths | [Execution Model](../decisioning/execution-model.md) |
| Observable evaluation artifacts | [Governed Trajectory Datasets](governed-trajectory-datasets.md) |
