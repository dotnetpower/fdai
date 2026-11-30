# FDAI Code Analyzer (`tools/fdai-code-analyzer`)

Standalone, isolated Pure-Rust static security analysis engine (`#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`) built to deliver CodeQL-equivalent semantic precision with explosion-proof memory/performance guarantees and zero external runtime coupling.

## Crate Architecture

- `crates/analyzer-edb`: Columnar `u32` string interner, contiguous CSR multigraph, Roaring-style 64K-chunk `SparseBitset`, safe `DiskSpillArena`, and hard RSS watermark `BudgetGuard`.
- `crates/analyzer-datalog-ifds`: Stage-1 bidirectional `SparseBitset` reachability pruning (`Forward ∩ Backward`), context- and field-sensitive IFDS summary tabulation with bounded `AccessPath`, Worst-Case Optimal Join (Leapfrog Triejoin), Stratified Semi-Naive Datalog, compressed `ProofDag`, and Salsa-style `IncrementalSummaryCache`.
- `crates/analyzer-frontends`: 8-ecosystem Dual-Tier EDB extractors (Tier A Pure-Rust for Rust, Python, TypeScript/JS, Java/Kotlin, C#, Go, C/C++, IaC/CI Workflows + Tier B SCIP JSON, JVMS `.class` bytecode, ECMA-335 `.dll` metadata, and LLVM-IR `.ll` overlays).
- `crates/analyzer-rules`: Declarative CWE Top 25 rule pack, CodeQL Models-as-Data (`MaD`) YAML loader, C/C++ typestate (`CWE-416`/`CWE-415`) & interval (`CWE-369`) analyses, and Stage-3 Bounded SMT Dead-Branch Veto.
- `crates/analyzer-cli`: Standalone sandbox-safe `fdai-code-analyzer` binary emitting SARIF 2.1.0 with full `codeFlows` path evidence and explicit Fail-Closed `coverage_limits`.

## Usage

```bash
# Run full workspace tests and strict clippy
cargo test --manifest-path tools/fdai-code-analyzer/Cargo.toml --workspace
cargo clippy --manifest-path tools/fdai-code-analyzer/Cargo.toml --workspace --all-targets -- -D warnings

# Run 500k-node explosion-defense stress test + 200k-reachable high-density DAG + 8-ecosystem Safe-Twin parity suite
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- bench --nodes 500000

# Run external OWASP BenchmarkJava 1.2 evaluation (supply local BenchmarkJava checkout directory)
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- bench --owasp-java /path/to/BenchmarkJava

# Scan any directory and emit SARIF 2.1.0 to stdout (also registered in rule-catalog/code-security/scanners.yaml)
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- scan --mad tools/fdai-code-analyzer/rules/default-mad.yml -- /path/to/repo
```
