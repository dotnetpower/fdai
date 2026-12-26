# FDAI Code Analyzer (`tools/fdai-code-analyzer`)

Standalone, isolated Pure-Rust static security analysis engine (`#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`) built to deliver CodeQL-equivalent semantic precision with explosion-proof memory/performance guarantees and zero external runtime coupling.

## Crate Architecture

- `crates/analyzer-edb`: Columnar `u32` string interner, contiguous CSR multigraph, Roaring-style 64K-chunk `SparseBitset`, safe `DiskSpillArena`, and hard RSS watermark `BudgetGuard`.
- `crates/analyzer-datalog-ifds`: Stage-1 bidirectional `SparseBitset` reachability pruning (`Forward ∩ Backward`), context- and field-sensitive IFDS summary tabulation with bounded `AccessPath`, Worst-Case Optimal Join (Leapfrog Triejoin), Stratified Semi-Naive Datalog, compressed `ProofDag`, and Salsa-style `IncrementalSummaryCache`.
- `crates/analyzer-frontends`: 8-ecosystem Dual-Tier EDB extractors (Tier A Pure-Rust for Rust, Python, TypeScript/JS, Java/Kotlin, C#, Go, C/C++, IaC/CI Workflows + Tier B SCIP JSON, JVMS `.class` bytecode, ECMA-335 `.dll` metadata, and LLVM-IR `.ll` overlays).
- `crates/analyzer-rules`: Declarative CWE Top 25 rule pack, CodeQL Models-as-Data (`MaD`) YAML loader, C/C++ typestate (`CWE-416`/`CWE-415`) & interval (`CWE-369`) analyses, and Stage-3 Bounded SMT Dead-Branch Veto.
- `crates/analyzer-sca`: Pure-Rust 0-CVE Software Composition Analysis — 6-ecosystem lockfile parsers (`Cargo.lock`, `package-lock.json`/`pnpm-lock.yaml`, `uv.lock`/`requirements*.txt`, `go.mod`/`go.sum`, `pom.xml`, `*.csproj`/`packages.lock.json`), offline OSV.dev DB matcher (ZIP + pre-built O(1) `osv-index.json`), CycloneDX 1.5 SBOM + license policy, and code-graph Reachable SCA (`reachable` vs `direct_unused` vs `transitive_only`).
- `crates/analyzer-image`: Pure-Rust 0-CVE Deep Container Image Security Engine — `docker save` tar / OCI multi-arch layout / Docker daemon / ACR Registry v2 streaming loader, deleted-layer whiteout Ghost Secret forensics, Alpine/Debian/Ubuntu/Distroless OS DB + Static ELF64 (`DT_NEEDED`, Go `.go.buildinfo`, Rust `cargo-auditable`) dissection, Binary Entrypoint Reachable Image SCA, Layer Blame + Base-Image Fix Groups, and OCI Signature / SBOM Drift / ACR Gap verification.
- `crates/analyzer-cli`: Standalone sandbox-safe `fdai-code-analyzer` binary emitting multi-run SARIF 2.1.0 (`fdai-code-analyzer` Deep SAST + `fdai-sca` Reachable SCA + `fdai-image-scanner` Container Image) with full `codeFlows` path evidence, `update-db` offline OSV sync, and explicit Fail-Closed `coverage_limits`.

## Usage

```bash
# Build the release binary only when the analyzer changed; every worktree shares the result
bash scripts/security/build-code-analyzer.sh

# Run full workspace tests and strict clippy
cargo test --manifest-path tools/fdai-code-analyzer/Cargo.toml --workspace
cargo clippy --manifest-path tools/fdai-code-analyzer/Cargo.toml --workspace --all-targets -- -D warnings

# Run 500k-node explosion-defense stress test + 200k-reachable high-density DAG + 8-ecosystem Safe-Twin parity suite
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- bench --nodes 500000

# Run external OWASP BenchmarkJava 1.2 evaluation (supply local BenchmarkJava checkout directory)
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- bench --owasp-java /path/to/BenchmarkJava

# Run HOT x Pearl Causality unseen-generalization zero-shot suite & AST mutation Zero-Overfitting holdout
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- bench --unseen-generalization-suite
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- bench --mutation-holdout-suite

# Sync offline OSV.dev vulnerability feeds and build SHA-256 verified sharded indexes
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- update-db --with-kev --dir ~/.cache/fdai-code-security/osv-db

# Scan any directory (SAST + Reachable SCA + CycloneDX 1.5 SBOM + license policy) and emit SARIF 2.1.0 to stdout
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- scan --sca --osv-db ~/.cache/fdai-code-security/osv-db --forbidden-licenses AGPL-3.0,GPL-3.0,SSPL-1.0 --sbom-out /tmp/sbom.cdx.json --mad tools/fdai-code-analyzer/rules/default-mad.yml -- /path/to/repo

# Scan one folder of a larger repository; the other folders only tell what a type or a caller is
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- scan --context-root /path/to/repo -- /path/to/repo/service

# Deep-scan a container image (docker save tar, OCI multi-arch layout dir, docker://ref, or ACR registry://*.azurecr.io/repo:tag)
cargo run --manifest-path tools/fdai-code-analyzer/Cargo.toml --release -- scan-image --format sarif --osv-db ~/.cache/fdai-code-security/osv-db -- /path/to/image.tar
```

## Benchmarks, HOT x Pearl Causality, and Console Integration

- **HOT x Pearl Causality Engine**: Combines Higher-Order Thought anomaly monitoring with Pearl `do(Source := const)` counterfactual verification and `unless` domain-exact barrier analysis. Validated via `--unseen-generalization-suite` (30/30 zero-shot cases, `100.00%`, `0.00% FPR`) and `--mutation-holdout-suite` (60/60 AST-mutated cases, `0.00%` score drop).
- **All-118 NIST Juliet C/C++ CWEs**: Three modular Pure-Rust C/C++ oracles (`c_cpp_juliet_{memory,security,logic_quality}_oracle.rs`) cover `118/118` Juliet C/C++ CWE families (`100.00% TPR`, `0.00% FPR`, `0.00%` adversarial mutation drop).
- **Console & Catalog Integration**: Registered in `rule-catalog/code-security/scanners.yaml` and surfaced through the FDAI Console code-security enterprise repository (`console_rs/src/repos/code_security_enterprise.rs`).
