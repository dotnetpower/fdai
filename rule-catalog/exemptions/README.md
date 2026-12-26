# Policy Exemptions

This directory is the catalog location for reviewed, time-bounded policy exemption artifacts. The
upstream distribution intentionally ships no active exemption.

## Safety Contract

- An exemption targets one rule assignment at resource-group-equivalent scope or narrower.
- It records justification, accountable owner, distinct approver, creation time, and expiry.
- It may suppress enforcement inside its exact scope, but it does not erase the underlying finding,
  stop shadow evaluation, or alter the rule declaration.
- Customer and deployment exemptions belong in governed deployment configuration or a downstream
  distribution, not the generic upstream catalog.

Exemption artifacts use JSON (`<id>.json`) because the runtime loader accepts
only the canonical JSON schema. Validate exemption JSON with
[`exemption_cli.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/exemption_cli.rs)
and the owning
[`exemption.schema.json`](../../services_rs/core-control-plane/src/).
See the [Exemption Workflow](../../docs/runbooks/exemption-workflow.md) for lifecycle guidance.
