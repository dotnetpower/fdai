---
title: Exemption Workflow
owner: aw-owners (Owner-tier)
sla: "Approval decision within 1 business day of PR open"
---

# Exemption Workflow

Use this time-boxed, audited waiver path for a specific rule on a specific resource. A person with
the right to change governance grants it in the Console, and Core applies it.

> **Not built:** The Console has no screen for this yet, only the API below. No program reads files
> in `rule-catalog/exemptions/`, no CI job checks them, and nothing sends a notice before an
> exemption ends.

## When to use an exemption

An exemption suppresses **enforce** for a specific rule against a specific
scope. It is the right tool when *all* of the following hold:

- The rule is correct in general but wrong for **this** scope.
- The scope is narrowed to a resource group (or narrower).
- There is a **plan** to remove the exemption - an exemption is a stall,
  not a fix.
- The impact scope of leaving the rule off is understood and bounded.

If the rule is wrong in general, retire the rule via the rule-catalog
pipeline instead. If the wrong dimension is auto-vs-human approval, tune
`risk-classification`, not the rule.

## Roles

- **Requester:** Anyone can ask for an exemption and explain why, for example in an issue.
- **Approver:** The signed-in person who sends the request to the Console is the approver. FDAI
  ignores a name in the request. It can't tell who asked, so a person must not grant their own request.
- **Auditor:** Granting and revoking each write an audit entry with the person who did it.

## Grant an exemption

Send `POST /api/v1/governance/exemptions` to the Console while signed in:

```json
{
  "exemption_id": "ex-example-01",
  "subscription_id": "00000000-0000-0000-0000-000000000000",
  "rule_id": "<rule id>",
  "target_node_id": "<exact resource>",
  "expires_at_ms": 1800000000000,
  "rationale": "Why the rule doesn't fit here, and how the exemption ends"
}
```

The Console refuses the request when:

- the subscription or the resource is a wildcard;
- the rule is a mandatory safety rule or doesn't allow exemptions;
- the reason has fewer than 8 characters;
- the end is in the past or more than 90 days away.

Core reads the stored exemptions every 30 seconds and checks each one again with its own clock. It
doesn't apply a record that it can't read. `GET /api/v1/governance/exemptions` lists every exemption
with its state.

## End

An exemption ends by itself at `expires_at_ms`, and the rule applies again. To keep it longer, grant
a new one with a new reason.

## Revocation

Send `DELETE /api/v1/governance/exemptions/<exemption id>`. The record stays with the state
`revoked`, and the rule applies again.

## Escalation

If an exemption is refused but the environment is materially at risk, escalate to `aw-break-glass`.
Under Conditional Access, this is a short-lived, audited grant, not a bypass.

## References

| Artifact | Path |
|----------|------|
| Design: Human Override | [architecture.instructions.md](../../.github/instructions/architecture.instructions.md#human-override) |
| Schema of an exemption file (no program reads it now) | [exemption.schema.json](../../services_rs/core-control-plane/assets/fdai/rule_catalog/schema/exemption.schema.json) |

