# Best Practices

This directory contains framework-level controls that group several typed evidence requirements
into one reviewable Best Practice. A Best Practice references atomic rules, probes, metrics,
drills, documents, and approvals; it does not replace those authoritative artifacts.

## Contract

- One YAML file declares one stable control id and version.
- Requirements use typed evidence references and resolve against the loaded rule and evidence
  catalogs.
- A Best Practice is reference and assessment data. It does not execute remediation or promote a
  rule.
- Upstream entries remain customer-agnostic. Deployment-specific scope and evidence stay outside
  this directory.
- The Azure WAF set contains all 59 coded recommendations from the five source pages pinned in
  [`../frameworks/azure-waf.yaml`](../frameworks/azure-waf.yaml). Pillar is a framework dimension;
  `category` remains FDAI's separate risk and finding taxonomy.
- CAF remains in [`../frameworks/azure-caf.yaml`](../frameworks/azure-caf.yaml) as advisory,
  applicability-dependent reference data. A CAF area becomes a Best Practice only after it has a
  concrete provider-neutral invariant and typed evidence path.

The loader in
[`best_practice_catalog.py`](https://github.com/dotnetpower/fdai/blob/000d193ea52fbecc3878015a394f569a2ea1d935/services_rs/core-control-plane/src/migrated/fdai/rule_catalog/schema/best_practice_catalog.rs)
validates schema, duplicate ids, provenance, and cross-references. Follow
[`../RULE_AUTHORING_GUIDE.md`](../RULE_AUTHORING_GUIDE.md) when adding or revising a control.
