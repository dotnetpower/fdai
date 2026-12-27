---
title: Code Security Analysis Engine
---

# Code Security Analysis Engine

FDAI has its own analyzer for source code. It follows a value from where it enters a program to where it can do harm, also
across functions and files. This document describes how it works and what its results mean.

> **Current state (checked 2026-12-27):** The engine is the Rust program
> [`tools/fdai-code-analyzer`](../../../tools/fdai-code-analyzer). It replaced the Python engine that this document planned in six packages. The graph
> schema, the compiler helpers for TypeScript, Java, and C#, and the shadow receipts of that engine are gone. Their design is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/operations/code-security-analysis-engine.md).
>
> **Authority:** The analyzer reads code and reports. It changes nothing in FDAI and approves nothing.

## Design at a glance

| Step | Part | What it does |
|------|------|--------------|
| 1 | [`analyzer-frontends`](../../../tools/fdai-code-analyzer/crates/analyzer-frontends) | Reads the source and extracts facts such as calls and assignments |
| 2 | [`analyzer-edb`](../../../tools/fdai-code-analyzer/crates/analyzer-edb) | Stores the facts in a compact form and watches the memory limit |
| 3 | [`analyzer-datalog-ifds`](../../../tools/fdai-code-analyzer/crates/analyzer-datalog-ifds) | Follows values through functions and files |
| 4 | [`analyzer-rules`](../../../tools/fdai-code-analyzer/crates/analyzer-rules) | Holds the rules, and removes paths that can't happen |
| 5 | [`analyzer-sca`](../../../tools/fdai-code-analyzer/crates/analyzer-sca) | Checks libraries against known vulnerabilities and licenses |
| 6 | [`analyzer-image`](../../../tools/fdai-code-analyzer/crates/analyzer-image) | Checks container images |
| 7 | [`analyzer-cli`](../../../tools/fdai-code-analyzer/crates/analyzer-cli) | The program. It writes SARIF 2.1.0 |

It is a separate workspace, so a normal build of FDAI doesn't include it. `make build-analyzer` builds it.

## Current baseline and gap

| Capability | State |
|------------|-------|
| Flow of values across functions and files | Exists |
| Libraries: known vulnerabilities, licenses, list of components | Exists, with a local copy of the OSV database |
| Container images | Exists |
| Use from the Console, on request or on a schedule | Exists, when the program is installed |
| Check of pull requests in CI | Exists |
| The program inside FDAI's own container images | Missing. The Dockerfiles in `deploy_rs/` don't copy it, so a deployed Console scans without it and says that the scan is incomplete |
| A stored graph that other programs can read | Missing |

## Scope and non-goals

The engine looks for security problems in source code, libraries, configuration files, and container images. It isn't a compiler,
it doesn't find every bug, and "no finding" isn't proof of safety. It never runs the code that it reads. The one exception is
the proof lane of [Code Security Scanning](code-security-scanning.md#proof-lane-opt-in), which is a separate command.

## Engine architecture

### Ingestion and build context

The analyzer gets a folder. It doesn't need a build, a compiler, or a network. With `--context-root`, it can check one folder of a
large repository and use the other folders to learn types and callers.

### Language frontends

| Source | Reader |
|--------|--------|
| Rust | The `syn` parser |
| Python, TypeScript and JavaScript, Java, C#, Go, C and C++ | Tree-sitter grammars, each one can be left out of the build |
| Infrastructure files and GitHub workflows | Own extractor |
| Compiled Java, .NET, LLVM, and SCIP index files | Optional extra facts |

A tree-sitter grammar gives the structure of the text, not the exact types of a compiler. So a call can stay unresolved.

### Common code graph

The facts live in tables of numbers in memory. They have no public schema and no fixed version, and they are discarded after the
run. The option `--cache` keeps facts between runs. The Console doesn't use it.

### Analysis core

The engine first drops everything that no input can reach. Then it follows values with a summary for each function, so a function
isn't analyzed again for each caller. A last step removes branches that can't be true. When memory or time runs out, the engine
stops, says which limit it hit, and the result counts as incomplete.

## Versioned internal contracts

The only contract with other programs is SARIF 2.1.0, with the path of the value as `codeFlows`. The option `--mad` loads extra
models of libraries from a YAML file, see [`default-mad.yml`](../../../tools/fdai-code-analyzer/rules/default-mad.yml). The schemas for a code graph, a rule,
and path evidence from the earlier plan don't exist.

## Standards and license boundary

- Weaknesses use CWE numbers.
- The list of components uses CycloneDX or SPDX.
- Vulnerabilities come from OSV, with the CISA list of weaknesses that attackers use.
- The engine contains no code and no rules of CodeQL. The model file has a similar format so that people can write one easily.

[`analysis-components.yaml`](../../../rule-catalog/code-security/analysis-components.yaml) still lists the parts of the Python
engine.

## LLM review and verified fixes

No language model takes part in the analysis. The command `fix` writes simple corrections for some rules and is meant for a
developer at a terminal. The Console doesn't call it, and FDAI never commits its output. See
[Code Security Findings](code-security-findings.md#result-import-and-verification) for how a fix is confirmed.

## Language depth

The depth isn't equal. Rust, Python, TypeScript and JavaScript, Java, C#, Go, and C and C++ have a parser. Ruby, PHP, Bash, and
other scripts are checked with text rules without a full parser. The program doesn't report how deep it looked in each language, so
don't read an empty result for a rare language as good news.

## Delivery packages

The six packages of the earlier plan ended with the Python engine. This is what became of their goals:

### Package 0: Contracts, licenses, and benchmark baseline

The schemas are gone. Benchmarks exist, see [Measurement and promotion](#measurement-and-promotion).

### Package 1: Python SQL injection vertical slice

Covered. Rust follows web input to a query in Python code.

### Package 2: TypeScript parity

Covered with a tree-sitter grammar. The TypeScript compiler isn't used.

### Package 3: Precision and incremental analysis

Removal of impossible paths exists. The cache exists on the command line, and nothing compares a cached run with a full run
automatically.

### Package 4: Product integration and verified repair

The Console shows findings with their path. An automatic repair isn't built.

### Package 5: Additional languages

Java and C# are covered with tree-sitter grammars. The compiler of Java or C# isn't used.

## Measurement and promotion

[The README](../../../README.md) lists results on public test suites such as the OWASP Benchmark and NIST Juliet. Run them again
with `bash scripts/security/run-code-security-benchmarks.sh` and `bash scripts/security/run-official-leaderboards.sh`; the
second one needs local copies of the suites.

Read the numbers with care:

- The authors of the rules knew these suites. A result close to 100% says that the rules fit the suite. It doesn't say how many
  real problems the engine misses.
- The suites called "unseen" and "holdout" are part of the analyzer. They don't replace a test on projects that somebody else
  chooses.
- There is no gate that keeps a new rule in a trial mode. A rule counts from the build that contains it.

## Security and operational controls

| Control | Value from the Console |
|---------|------------------------|
| Memory and time for the whole repository | 1 GB, 30 seconds of analysis, stopped after 120 seconds |
| Memory and time for one folder, when the whole is too large | 3 GB, 60 seconds of analysis, stopped after 90 seconds |
| Folders at the same time | 3 |
| Findings | 500 |

The scanned code is untrusted, and the engine is written in safe Rust only. The Console starts it as a normal process with its
own user. There is no extra sandbox around it.

## Open decisions

- Should FDAI's container images contain the analyzer?
- Which real projects, unknown to the authors, measure the missed problems?
- Should the result say how deep the engine looked in each language?

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery state and observable remaining work | [Implementation ledger](../../roadmap-implementation/operations/code-security-analysis-engine.md) |
| Existing scanner isolation and verification | [Code Security Scanning](code-security-scanning.md) |
| Canonical issues, severity, and remediation packs | [Code Security Findings](code-security-findings.md) |
| Catalog provenance and license handling | [Rule Catalog Collection](../rules-and-detection/rule-catalog-collection.md) |
| Model trust and data boundaries | [LLM Strategy](../architecture/llm-strategy.md) |
