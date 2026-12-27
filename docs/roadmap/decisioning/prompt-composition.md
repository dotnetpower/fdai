---
title: Evolving System Prompt
---
# Evolving System Prompt

A system prompt is the fixed text that tells a model its job and its limits. This document describes how FDAI builds
these texts and which parts of the original design don't exist yet.

> **Current state (checked 2026-12-27):** the prompts of the running system are texts in the Rust code. The prompt
> catalog `rule-catalog/prompts/`, with its profiles, packs, and tools, is still in the repository, but no Rust
> program reads it. The program that assembled prompts in layers, the debate of three models, runtime skills, and web
> search were Python and are gone. The full design is in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/decisioning/prompt-composition.md).

## Design at a glance

A prompt never gives a right. Whatever a model answers, rules, people, and the isolated executor decide what happens.

| Prompt | Where it is | What the model must return |
|--------|-------------|----------------------------|
| Understand a chat question | `crates/core/fdai-domain-core/src/conversation_grounding/part1_epistemicmode.rs` | JSON with the goal, the resource types, and the time range |
| Choose the records to read for a chat question | `conversation_grounding/evidence_plan.rs` in the same crate | JSON with a small number of lookups |
| Write a chat answer (Bragi) | `crates/adapters/fdai-http-runtime/src/axum_server/part2_dispatch_axum_request.rs` | text |
| Discussion of the agents | `services_rs/core-control-plane/src/pantheon_deliberation/part4_run_deliberation.rs` | JSON with a position in English and Korean |
| Vote of two models on an unsolved problem | `pantheon_deliberation/part6_unsolved_signals.rs` in the same service | one of the offered action types, or none |

## How a prompt is built today

- **Fixed text first.** The instructions and the lists that seldom change come first, the question and its context
  last. So Azure OpenAI can reuse the first part from its cache.
- **Data stays data.** Questions, earlier turns, and records stand inside marked blocks. The instructions say that text
  in these blocks is never an order. For the discussion of the agents, FDAI also replaces angle brackets, hides text
  that looks like a secret, and drops text with typical phrases of an attack, such as "ignore previous".
- **A fixed form.** Where a program reads the answer, the prompt asks for JSON. An answer that isn't readable counts as
  no answer. In the vote, an unreadable answer is no vote.
- **Limits.** Most calls set the highest number of answer tokens. Three spending limits apply to all calls
  ([Cost Controls](../architecture/llm-strategy.md#cost-controls)).
- **Records.** Each turn of the agents keeps its prompt, up to 4,096 characters for each part, with secrets removed.

Changing a prompt means changing code: it needs a pull request, a review, and a new release.

### Ten-round latency review (2026-09-06)

This review made the removed Python path faster. Its numbers don't describe the Rust services. The table is in
[the old version](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/decisioning/prompt-composition.md). Current measurements are in
[Narrator Routing and Latency](../interfaces/narrator-routing-and-latency.md).

## The prompt catalog

`rule-catalog/prompts/` keeps prompt texts with an id, a version, and a source. Its design has these layers: the role of
the model, instructions for one task, the tools it may use, facts from the rules, notes of operators, and earlier
answers. A profile names the exact version of each part, so nobody activates a prompt by adding a file.

**Not built.** Nothing loads the catalog, checks it against its schema, or measures it. Treat the files as a reference.

### Dynamic assembly

**Not built.** The design sends a model only those instructions that fit the topic of the question. If the topic turns
out to be a different one, the model answers once more with the full text. Today every call of one kind gets the same
instructions.

### Reviewed runtime skills

**Not built.** The design lets a person add reviewed instructions in Markdown that teach a model to use the existing
tools. Such a skill would give no new right. The `SKILL.md` files in `.github/` are for coding agents in this repository
and have nothing to do with it. See [Governed Skill Bundles](governed-skill-bundles.md).

## Web search policy

**Not built.** No chat answer and no agent searches the web. The settings page can still show an entry for web search
models, but nothing uses it. The rules of the design stay valid for a later version:

- The search is off until somebody turns it on, and only for a list of allowed sources.
- A result from the web never replaces a rule as the reason for a decision.
- Questions with ids, e-mail addresses, or private IP addresses never leave FDAI, because Azure's web search sends data
  outside the region and the data protection terms of the deployment.

## Debate orchestrator (Proposer / Critic / Judge)

**Not built** in this form. For a problem without a clear rule, the agents discuss it, and then two different models must
choose the same action. A person still decides
([Tier 2](../architecture/llm-strategy.md#t2---reasoning-tier-quality-gate-required)).

## Operator memory pipeline

**Not built.** In the design, a second person approves a note of an operator, and the note then helps the model for one
resource group. The table `operator_memory` exists. The Console counts its rows and shows them, but no Rust code writes
them or adds them to a prompt. What agents learn from decisions of people is a separate function of Norns and Mimir and
doesn't change prompts.

## Recognition measurement

**Not built.** Nothing measures whether a model followed each part of a prompt. The benchmark for chat questions checks
finished answers instead.

## Answer continuity and prompt ablation

**Not built** as settings. `conversation.answer_continuity.enabled` and `conversation.prompt_ablation.profile` don't exist
in the Rust services.

## Safety invariants (extensions)

1. A model never grants a right, approves a change, or raises its own limit.
2. Text from outside is data and never an instruction.
3. Text from the web is never a reason for a decision.
4. A vote needs two different models. If one doesn't answer, there is no vote.
5. Secrets don't belong in a prompt or in its record.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/decisioning/prompt-composition.md) |
| Tier boundaries and quality gate | [llm-strategy.md](../architecture/llm-strategy.md) |
| Trust routing and control loop | [../../.github/instructions/architecture.instructions.md](../../../.github/instructions/architecture.instructions.md) |
| Human override policy this design extends | [../../.github/instructions/architecture.instructions.md#human-override](../../../.github/instructions/architecture.instructions.md#human-override) |
| Safety invariants and coding conventions | [../../.github/instructions/coding-conventions.instructions.md](../../../.github/instructions/coding-conventions.instructions.md) |
| Prompt-injection threat model | [security-and-identity.md](../architecture/security-and-identity.md) |
| Rule catalog and provenance rule | [rule-catalog-collection.md](../rules-and-detection/rule-catalog-collection.md) |
