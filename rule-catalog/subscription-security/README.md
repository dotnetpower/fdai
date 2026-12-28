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

## Switches and exemptions

- **On and off**: every rule runs from the start. A signed-in person can turn any of them off and on again in **Governance > Operational Rules**. The Console records the person, the time, and the state before and after. A rule that is off finds nothing and sends no alert. The protections built into the FDAI agents and the chat keep running.
- **`locked_mandatory` (`exemption_allowed: false`)**: these 44 rules report attacks, such as active attack chains, canary use, lost telemetry, and MCP rug pulls. They take no exemption for a single resource. The name is older than the switch and does not limit it, and `disable_allowed` has no effect.
- **`mandatory` (`exemption_allowed: true`)**: these 20 critical and high posture rules accept a time-limited exemption with a reason. An Approver or Owner decides it.
