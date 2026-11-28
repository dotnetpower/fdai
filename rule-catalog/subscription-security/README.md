# Subscription Security Operational Rules (`rule-catalog/subscription-security/`)

Canonical operational rule pack for FDAI's Subscription-Wide Security Shield and Autonomous Zero-Day Vulnerability Discovery engines.

## Scope & Structure

Unlike single-resource OPA/Rego rules in `rule-catalog/catalog/`, these 35 operational security rules evaluate **multi-hop subscription attack graphs, temporal weak-signal correlations, Entra ID identity telemetry, connected CI/CD supply chains, and AI/MCP runtime boundaries** in Pure-Rust (`fdai-domain-core`, `fdai-core-control-plane`, `fdai-code-assurance`).

| Family | ID Range | Count | Engine |
|---|---|---:|---|
| Subscription Attack Paths | `sub-shield.ap-01` .. `sub-shield.ap-14` | 14 | `rust_graph_shield` |
| Unknown-Vulnerability Security Invariants | `sub-shield.inv-01` .. `sub-shield.inv-06` | 6 | `rust_invariant_dsl` |
| Entra ID & Accessing User Defenses | `sub-shield.entra-01` .. `sub-shield.entra-06` | 6 | `rust_entra_ueba` |
| CI/CD & Multi-Ecosystem Supply Chain | `sub-shield.sc-01` .. `sub-shield.sc-05` | 5 | `rust_supply_chain` |
| AI / LLM / MCP Runtime Boundaries | `sub-shield.mcp-01` .. `sub-shield.mcp-04` | 4 | `rust_ai_mcp_guard` |

## Two-Tier Mandatory Enforcement

- **`locked_mandatory` (`exemption_allowed: false`, `disable_allowed: false`)**: Non-overridable constitutional safety floor (active attack chains, canary honeytoken tripwires, telemetry silent disappearance, EchoLeak/MCP Rug-Pull/SSRF guards, federated domain tampering, hidden Unicode/SLSA provenance). Visible in **Governance > Operational Rules** with a locked badge; cannot be disabled or exempted.
- **`mandatory` (`exemption_allowed: true`, `disable_allowed: false`)**: Critical/High posture rules enforced by default, supporting time-bounded, `Var` (HIL)-approved exemptions with rationale and expiry.
