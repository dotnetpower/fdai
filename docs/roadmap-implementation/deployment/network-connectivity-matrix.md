# Network Connectivity Matrix implementation ledger

This delivery ledger preserves reviewable implementation scope, append-only transitions,
and resumable work while the roadmap owner remains focused on normative design.

> **Not revalidated since the Rust cutover:** No record in this ledger is newer than 2026-12-08, when
> the Python implementation was removed. An `implemented` or `validated` row can describe that
> removed code. Confirm it in the Rust sources before you rely on it, then append a dated row. The
> [constitution traceability register](../../../config/constitution-traceability.json) holds the current state.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| DNS, address-policy, TCP, manifest, and redaction engine | implemented | `scripts/deployment/azure/network_connectivity.py` and `tests/integration/scripts/test_check_network_connectivity.py` | Focused tests cover endpoint parsing, profile discovery, private/public address expectations, required and optional failures, action guidance, and redaction. |
| Protected-runner connectivity gate | implemented | `.github/workflows/deploy-dev.yml` and the network-check contract tests | The workflow composes Terraform outputs with `PREFLIGHT_NETWORK_CHECKS_JSON`, blocks required failures, removes temporary inputs, and binds only the redacted report to preflight evidence. |
| Direct operator-VM access | implemented | `infra/main.tf`, `infra/variables.tf`, and `tests/integration/infra/test_network_hardening.py` | Explicit same-subscription operator VNets receive direct workload peering and links to only the selected authoritative Private DNS zones. Selected Managed Identities receive only subscription `Reader`; data-plane roles remain separate. Runtime evidence remains separate. |
| APIM route policy contract | implemented | `infra/modules/llm/apim-ai-gateway/policy.xml.tftpl`; `tests/integration/infra/test_apim_ai_gateway.py`; focused checks (`5 passed`) | Static policy checks require caller and backend Entra authentication, one PTU-to-Standard retry only on HTTP 429, and all three FDAI route-evidence headers. This is not actual-subnet or deployed response evidence. |
| DNS, protocol, port, and failure reference matrix | not-applicable | The tables in this document and linked Azure references | This is design and operator reference material; source presence does not prove a deployed route. |
| Runtime-subnet, deployed APIM, AMPLS, and operator-path evidence | not-started | The validation checklist in this document | The repository retains no complete environment-neutral receipt proving every listed identity, DNS, TLS, deployed APIM-header, image-pull, and failure-injection check from the actual subnets. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-09-16 | implemented | Added optional direct peering and explicit Private DNS zone links for an operator host already running in Azure. | `current change`; `tests/integration/infra/test_network_hardening.py` (`3 passed`). | Retain an approved deployment plan, private DNS/TLS checks, effective-route readback, and least-privilege identity evidence from the selected VM. |
| 2026-09-12 | implemented | Separated the passing APIM static route-policy contract from the still-open actual-subnet and deployed response evidence. | `current change`; focused APIM module checks (`5 passed`). | Retain PTU and forced-429 deployed response headers plus actual-subnet route evidence. |
| 2026-08-14 | in-progress | Adopted the implementation ledger; earlier provenance was not reconstructed. Separated the tested endpoint checker from deployment-specific network validation. | current change; focused checker tests and protected-runner workflow evidence listed in the scope table | Retain governed subnet-level positive and negative connectivity evidence for each selected deployment profile. |
| 2026-11-30 | in-progress | Recorded Pure-Rust workspace cutover per [ADR-0005](../../roadmap/architecture/decisions/0005-pure-rust-runtime-cutover.md); active implementation now lives in the Pure-Rust Cargo workspace (`Cargo.toml`, `crates/`, `services_rs/`, `console_rs/`, `lifecycle_rs/`, `extensions_rs/`, `tools_rs/`, `benchmarks_rs/`, `migrations/`) and pre-cutover Python files are archived read-only under `_archive/python/`. | `rust_cutover_manifest.json` (`cutover_complete: true`); `Cargo.toml` (28 crates); `fdai-xtask` (`verify`, `check-migrations`, `check-hygiene`). | Complete the open verification or operational items below under the Pure-Rust workspace. |
| 2026-12-27 | in-progress | Corrected the design document after the move to Rust: the checker and its workflow were removed; the remaining commands run only by hand. | `current change`; [design](../../roadmap/deployment/network-connectivity-matrix.md); [`ci_infra.rs`](../../../tools_rs/fdai-deployment-cli/src/ops/ci_infra.rs) | Run the connection check from a deployment path. |

### Remaining work

- [ ] Run identity-authenticated DNS and TLS checks from the actual runtime, APIM, and deploy-host subnets and retain a redacted governed receipt for every required path.
- [x] Verify statically that the APIM policy uses PTU first, retries to Standard only once on HTTP
  429, and emits all three FDAI route-evidence headers (`5 passed`).
- [ ] From the actual APIM path, retain PTU and forced-429 responses with all three FDAI evidence
  headers and prove that a missing header fails closed.
- [ ] Deny each required dependency in an approved validation environment and retain evidence that the matching capability degrades exactly as the failure matrix specifies.
