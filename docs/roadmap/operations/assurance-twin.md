---
title: Assurance Twin (queryable, proactive, verifiable review)
---
# Assurance Twin (queryable, proactive, verifiable review)

The Assurance Twin is a copy of the recorded environment on which FDAI can ask "what would happen", without touching Azure.

> **Current state (checked 2026-12-27):** A part of this exists. Rust can simulate changes on a graph and shows a Console
> page with evaluation results. The review of changes before a request, the typed questions, the subscription report, and the
> deep security assessment described here earlier were Python and are gone. Their contracts are in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/operations/assurance-twin.md).

## What this doc covers

| Part | Today |
|------|-------|
| Simulation of up to 32 variants of a change, 8 on the Console page | [`assurance_twin_core.rs`](../../../crates/core/fdai-domain-core/src/assurance_twin_core.rs), used by `POST /ontology/twin/simulate` and the Console |
| Page **Assurance Twin** | Reads rule evaluations, code reviews, and findings from PostgreSQL |
| "What would this rule have done?" | `POST /api/v1/agents/controls/what-if` replays stored decisions |
| Forecasts that are checked later | Core's [temporal causal worker](../../../services_rs/core-control-plane/src/temporal_causal_worker.rs) |
| Review of a change before anyone asks | **Not built** |
| Assessment report for a subscription | **Not built** as described; the Console has reports of its own |

## Why not a chatbot

A chatbot over documents waits for a question, answers from text, and forgets. The twin should look at the recorded
resources, review a change when it appears, and lead to a proposal that a person can approve. FDAI has a chat too, but its
answers come from records. See [Operator Console](../interfaces/operator-console.md).

## The five shifts

### 1. Ambient (reactive to proactive)

**Not built.** The idea: a new change starts its own review. Today FDAI judges events and rule violations. It doesn't review a
change request from outside, and it never reads a Terraform plan.

### 2. Ontology-grounded (retrieval to graph query)

The Console page reads recorded results, and a simulation there counts how many recorded resources depend on the chosen
one. The model of the effect itself doesn't come from the environment, see the next sections.

### 3. Verifiable (text-to-query, not text-to-answer)

**Not built** as a query language. Chat uses fixed lookups, see
[Hierarchical Conversation Planning](../interfaces/hierarchical-conversation-planning.md).

### 4. Action-bridging (inert to proposal)

A simulation never starts a change. Its result always says `execution_authority=false`. To act, an operator opens the normal
request for a change.

### 5. Self-improving (static to living)

A question that FDAI couldn't answer doesn't create a rule. New rule drafts come from agent findings and always need a
person.

## Twin as simulator (whole-graph what-if)

The simulation takes a graph of nodes with values and weighted links, and 1 to 32 variants. For each variant it changes some
nodes, follows the effect over a number of steps, and returns the expected values with a range of uncertainty. Every result
has a digest, so the same input gives a result that can be compared.

Where the numbers come from matters:

- `POST /ontology/twin/simulate` uses the graph, the weights, and the width of the range that the caller sends.
- The Console page offers four scenarios: more capacity, a network policy, a move to another region, and a cheaper size. Their
  start values and weights are fixed in the code, in `twin_scenario_model`
  ([`part1_panel_ids.rs`](../../../console_rs/src/domains/labs/part1_panel_ids.rs)). Only the number of dependent resources
  comes from the environment.

So the result shows how the scenarios compare. It isn't a measurement, and the range of 90% wasn't checked against real
changes. Don't use it as a reason to approve a change.

### Scalar feedback reliability

A forecast is useful only when somebody checks it later. The order in Rust is:

1. Before the change, `POST /internal/causal-worker/preregister-twin` stores the forecast as a ticket.
   No other Rust code calls this route, so a person or a program outside FDAI must do it.
2. Later, the temporal causal worker looks for an independent effect observation of the same action on the same
   resource. That record says `verified` or `failed`.
3. With such a record, it closes the ticket and updates how reliable forecasts of that kind are.
4. Without one, the ticket expires and teaches nothing.

These rules follow from that:

- FDAI never rewards itself: the reward value is fixed at zero.
- A forecast is closed only by the result of its own action.
- A missing observation is unknown. It is neither a success nor a failure.
- A better score gives no permission.

The larger learning contract with outcome revisions, seeds, and rebuilds isn't built.

### Operational binding and guard

**Not built.** The Python version refused a change when a simulation of the real graph broke a limit. No Rust safeguard asks
the twin before a change. The seven safeguards of an action work without it. See
[Risk Classification](../decisioning/risk-classification.md).

### Graph-wide temporal Dynamic

**Not built.** There is no learned model of the whole environment over time, no page for it, and no comparison between an active
and a challenging model.

## Assessment report (subscription posture, on demand)

The Console page reads what the rules already found:

- counts of compliant, violated, and undecided evaluations,
- the rules with the most violations,
- the last code reviews and open findings,
- resources with many links, as start points for a simulation.

A rule that couldn't decide is counted as undecided, not as passed. There is no single report object with evidence, severity,
and a solution for each entry.

### Deep security assessment

**Not built** as one assessment with a completeness value. The Console judges the controls of security frameworks from rules,
see [WARA Assessment](../rules-and-detection/wara-assessment.md), and has pages for vulnerabilities and code security.

## Module placement

| Path | Holds |
|------|-------|
| [`assurance_twin_core.rs`](../../../crates/core/fdai-domain-core/src/assurance_twin_core.rs) | The simulation and the forecast ticket. No network, no database, no permission |
| [`temporal_causal_worker.rs`](../../../services_rs/core-control-plane/src/temporal_causal_worker.rs) | The worker that closes forecast tickets |
| [`repos/labs`](../../../console_rs/src/repos/labs) | The queries of the Console page |

A simulation is evidence of its own kind. It never counts as an observation of the real environment.

## Safety posture

- The twin only reads. Changes go through the risk check, an approval when needed, and the isolated executor.
- When the database can't be read, the page says that nothing was measured. It doesn't show a clean result.
- Names and labels from Azure are data and can't give instructions.

## Phasing

The first phase, a simulation and a page, exists. The next useful phase is one of the parts marked as not built above. Nobody
has chosen one.

## Next steps

- Fit the four scenarios to measured data, or say on the page that their numbers are examples.
- Fix the assistant tool `fdai_run_assurance_twin_sim`. It calls `/assurance-twin/posture`, which no service serves.
- Decide whether a simulation should become one of the checks before a change.
- Decide whether typed changes get a review before a person sees them.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/operations/assurance-twin.md) |
