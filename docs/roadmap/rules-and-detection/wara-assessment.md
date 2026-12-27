---
title: WARA Evidence-Governed Assessment
---
# WARA Evidence-Governed Assessment

The Azure Well-Architected Reliability Assessment (WARA) is a list of recommendations from Microsoft for reliable workloads. This
document describes how FDAI shows the list and which recommendations it can check.

> **Current state (checked 2026-12-27):** The Console shows the list, checks a few recommendations from recorded properties, and
> stores answers of people. The scheduled assessment with its own queries, crosswalk, signed evidence, replay, and reports was
> Python and is gone. So is the job for it. That design is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/rules-and-detection/wara-assessment.md).

## Design at a glance

| Step | What happens |
|------|--------------|
| 1 | Core loads the list from the repository into PostgreSQL ([`catalog_materializer.rs`](../../../services_rs/core-control-plane/src/catalog_materializer.rs)) |
| 2 | The Console compares each recommendation with the recorded resources |
| 3 | A recommendation that no check answers stays "not evaluated", or becomes a question for a person |
| 4 | The page shows the state, the affected resources, and the source |

Nothing here starts a change or gives a permission.

## Crosswalk and applicability

The list is [`azure-wara.json`](../../../rule-catalog/collected/wara-aprl/azure-wara.json), copied at a fixed version of
Microsoft's public library:

| Content | Number |
|---------|--------|
| All recommendations | 456 |
| Active at Microsoft | 393 |
| Disabled at Microsoft | 63 |
| Resource types | 80 |

Core leaves out the 63 disabled ones. The Console lists and counts the 393 active ones.

A recommendation is out of scope when it names an Azure service that isn't in the recorded environment. There is no reviewed table
that connects each recommendation with a rule.

## Query admission

**Not built.** Microsoft publishes Azure Resource Graph queries for some recommendations. FDAI doesn't run them. The checks below
read what FDAI already recorded.

## Manual evidence contracts

When no check answers an important recommendation, the Console asks a person. The answer is one of these:

- applied, with evidence
- partly applied, with other controls
- not applied yet, planned
- not applicable

The answer is stored with the name of the person, a note, and an optional link. FDAI doesn't check the link.

The answer decides the state only when nothing measured the recommendation. A violation or a compliant result from a check always
wins. Only "applied, with evidence" counts as satisfied. "Not applied yet" counts as not met, and a note alone changes nothing.
With several answers, the least favorable one counts. The Console counts satisfied answers apart from measured results. The code is
in [`assessment_interviews.rs`](../../../console_rs/src/repos/governance/assessment_interviews.rs).

Signed evidence files and a trusted producer, as in the [evidence runbook](../../runbooks/wara-assessment-evidence.md), belonged to
the Python job. Rust doesn't read them.

## Control assessment selection

All active recommendations are in the list. There is no setting that turns one off for an installation.

## Shadow assessment contract

There is no stored assessment run that can be repeated later. The Console calculates the state when it builds the page, from the
newest recorded data. An older state can't be shown.

| State | Meaning |
|-------|---------|
| Compliant | A check looked at the recorded resources and found no violation |
| Violated | At least one resource breaks the recommendation |
| Answered by a person | See the limit above |
| Not in scope | The named service doesn't exist in the environment |
| Waiting for evidence | No check and no answer |

## Ontology and authority boundary

An assessment is a view. It creates no finding, no incident, and no request for a change. A rule that finds the same problem does
that on its own, see [Observability and Detection](observability-and-detection.md).

## Operator surface

The list is part of the governance pages of the Console, next to the other frameworks such as WAF, CAF, and the security benchmark.
The titles have a Korean translation. There is no combined score that says "reliable" or "not reliable".

## Review-only source updates

**Not built.** Nothing compares the copy with the newest version of Microsoft. A person replaces the file and reviews the difference
in a pull request.

## Exact evaluator overlay and Azure observation

A check exists for 17 recommendations. A test keeps this list exact
([`framework_property_check.rs`](../../../console_rs/src/repos/governance/framework_property_check.rs)), so that a check never answers a question that it doesn't measure:

| Service | What is checked |
|---------|-----------------|
| Kubernetes | Zones, automatic scaling, number of system nodes and user nodes, temporary system disks |
| Key Vault | Soft delete, purge protection, private access, diagnostic logs |
| Container Registry | Zones, no anonymous pull |
| PostgreSQL | High availability, backup in a second region |
| Network | Standard load balancer, standard public address, DDoS protection |
| Storage | Copies in several zones or regions |

The check reads the properties from the last inventory. A property that the inventory doesn't have gives no answer.

### Rule-backed evaluation

**Not built** as a contract. The idea was that a rule result, with proof of coverage, answers a recommendation. The design is
in [Framework Rule Evidence from T0](framework-rule-evidence.md). For the other frameworks, the Console already uses the stored
results of linked rules. The WARA list links no rules.

### Scheduled deployment binding

**Not built.** There is no job, no schedule, and no choice of one workload. The page always covers the recorded environment.

## Validation and release boundary

Unit tests check the selection of the 17 checks, the size of the loaded list, and the rules for saving an answer. Nobody has
compared the result with a real WARA review.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/rules-and-detection/wara-assessment.md) |
| Source-bound explanations and diagrams | [Illustrated WARA guidance](wara-illustrated-guidance.md) |
| Pinned source collection | [Rule Catalog Collection](rule-catalog-collection.md) |
| Framework ontology projection | [FDAI Operating Ontology](../architecture/operating-ontology.md) |
| Read-only operator behavior | [FDAI Console Conversations](../interfaces/operator-console.md) |
| Shared Workflow validation contracts | [Process Automation](../decisioning/process-automation.md#71-shared-validation-owner-design) |
| Rule-backed WARA evaluation and the shared requirement limitation labels | [Framework Rule Evidence from T0](framework-rule-evidence.md) |
