---
title: Narrator Routing and Latency
---
# Narrator Routing and Latency

This document covers which model writes a chat answer, how FDAI measures the speed of the models, and which
latency goals apply.

> **Current state (checked 2026-12-27):** The Console measures the small models and picks one for chat. The
> Operator service switches to another small model when the chosen one fails. The measuring is off by default.
> A public web search pool, a model choice for each person, and the latency reports of the removed Python
> scripts aren't built. The earlier text is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/narrator-routing-and-latency.md).

## Narrator latency routing

| Step | Where | What it does |
|------|-------|--------------|
| Measure | `console_rs/src/repos/model_provision_executor.rs` | Sends a short test question to each small model and keeps the times |
| Choose | `crates/adapters/fdai-adapter-cloud/src/model_routing_policy.rs` | Orders the models by the operator's order, the recommended order, health, and measured time |
| Store | `console_rs/src/repos/model_provision_executor.rs` | Writes the choice into the file with the resolved models and into PostgreSQL |
| Use | `crates/adapters/fdai-adapter-cloud/` | Reads the choice for the next answer and avoids a model that is failing |

The question never decides the model by its words. The request names a tier, and the tier selects one of four
profiles; see [Session and model](operator-console-runtime-model.md#41-three-tiers-mirrors-the-trust-router).
Choosing a model gives no permission to change anything.

### Core-owned lightweight (`nano` + `mini`) candidate selection

The Console owns this selection in Rust, not Core. It takes the small models that are deployed and recorded in
the resolved models or in the settings. Models for deep reasoning are left out of the small group.

An operator can set an own order of models and the highest acceptable typical time, from 1 to 15 seconds.
The default is 2.5 seconds. A person can also fix one model in the settings, and `auto` returns to the automatic
choice.

FDAI doesn't deploy a model by itself. An Owner confirms the plan in the Console, and the Console then creates
the deployment.

### Billed probe limits

Each measurement costs money, so it is off until somebody turns it on.

| Limit | Value |
|-------|-------|
| On or off | `FDAI_T1_MINI_PROBE_ENABLED`, or the switch in the Console. Off by default. |
| Time between rounds | `FDAI_NARRATOR_PROBE_INTERVAL_SECONDS`: 300 seconds by default, from 30 to 3600 |
| Requests at the same time | At most 4 |
| Rounds at the same time | One in each Console process |
| Kept results | The last 8 for each model |
| Content | A fixed question. No text of a person is sent. |

### Read-only health projection

The Console keeps the last choice, the measured times, and the last 50 switches in PostgreSQL. The
Settings > Models page shows them. `GET /chat/health` of the Operator service tells whether chat can use a model;
it doesn't start a measurement.

### Failover while people chat

Each real answer updates the health of its model. The Operator service avoids a model for a while when it
answered with a limit error (120 seconds), a server error (60 seconds), or when it is far slower than the goal
of its profile. The next healthy small model takes over. A small model is never replaced by a large one this
way.

## Interactive semantic-planning latency

Before the answer, the model proposes which records to read, and the Console waits at most seven seconds for it.
Without such a plan, fixed word rules choose the records. The planning stages of the Python runtime, with preflight, frame, plan,
and review, don't exist.

### Single-meaning read admission

**Not built in the Rust version.** One model proposes the records to read. A second, independent reading of the
question doesn't happen.

### Operator timing and token accounting

Each question leaves a record with the time to the first text, the total time, and the reason when no model
answered. Model calls are stored with their token counts (`console_rs/src/db.rs`). A missing value stays missing
and isn't shown as zero.

### Bounded optimization evidence (2026-10-02)

This was a measurement of the removed Python planner. It says nothing about the Rust chat. The numbers are in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/narrator-routing-and-latency.md#bounded-optimization-evidence-2026-10-02).

### Speculative form start and single-shard concept catalogs (2026-10-06)

This was also a measurement of the Python planner. Its two settings, `FDAI_SEMANTIC_CONCEPT_SHARD_BYTES` and
`FDAI_SEMANTIC_SPECULATIVE_FORM_START`, have no effect in Rust. The numbers are in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/narrator-routing-and-latency.md#speculative-form-start-and-single-shard-concept-catalogs-2026-10-06).

### Released Console chat evidence check (2026-12-26)

This check was made before the planning call was added on 2026-12-27, so today's times can differ.

The released Console chat (`console_rs`) reads PostgreSQL evidence first, asks the narrator model
once, and checks the answer against that evidence. A question that needs the model question form
waits at most 2.5 s in total for it, then continues with the evidence alone.

Counts reach the model as complete ledger totals, never as the length of a capped list. A capped
list states how many rows it shows of the total. A failed read is unmeasured, not zero.
"Resources" means Azure resources, not every ontology node. Incidents that are open and those that
were ever recorded are separate counts. A target named in the question keeps its incidents and
change history after it leaves the inventory. Each inference states high, medium, or low
confidence, and the level follows from the kind of evidence it rests on.

The three starter questions and 38 other Korean and English questions ran on one local Console
against live data, up to four at a time:

| Measure | p50 | p95 | Longest |
|---------|----:|----:|--------:|
| First text | 1.1 s | 2.6 s | 3.4 s |
| Complete answer | 2.5 s | 5.5 s | 7.5 s |

No answer was held back or generated twice. The complete answer stayed inside the
`chatops-latency-v1` ceilings. The first text narrowly missed its 1.0 s p50 and 2.5 s p95 ceilings:
the model's own first token takes about 0.8 to 1.4 s, and a question that needs the form adds 1.5 to
2.3 s before it. Earlier runs the same day gave a first-text p50 of up to 1.3 s and p95 of up to 3.2 s,
so provider latency moves these values. The sample is too small and local to qualify either stage.

#### How the answer appears

The Azure OpenAI content filter releases the text in blocks of about 150 characters, 0.4 to 1 s apart.
The filter stays on. The Console spreads each block over the time until the next one is expected, so
the text grows evenly, and shows what is left within 0.7 s after the stream ends. An unfinished
Markdown marker or link stays hidden until it is complete. The view follows the newest
line until the reader scrolls up. With reduced motion, text appears as it arrives.

When the evidence check rejects the first draft, the operator service sends `restart` and streams the
rewrite. The draft stays on screen, dimmed, until the first text of the rewrite arrives. The service
does this only for a caller that sets `stream_repair`; other callers get the checked answer in `done`.

## Per-user preference and TTFT

An Owner or operator fixes the chat model for the whole installation. **Not built:** a model choice for each
person or for one conversation.

TTFT is the time to the first text. The measured value comes from the test question or from a streamed answer.
Without a measurement the page says so.

## Conversational web-search latency pool

**Not built in the Rust version.** The chat can't search the web; see
[Public web evidence](operator-console-web-evidence.md).

## Qualification latency SLOs

These are the goals of the contract `chatops-latency-v1`. They were set for the Python version and stay the goal.
No Rust code reads the contract or checks an answer against it.

| Stage | Smallest sample | p50 | p95 | p99 |
|-------|----------------:|----:|----:|----:|
| Time to the first text | 30 | 1.0 s | 2.5 s | 5.0 s |
| Complete answer | 500 | 8.0 s | 20.0 s | 30.0 s |
| Check without a model | 100 | 0.25 s | 0.75 s | 1.5 s |
| Channel says that it got the question | 30 | 1.0 s | 5.0 s | 9.0 s |
| Complete delivery | 500 | 10.0 s | 25.0 s | 40.0 s |

The two scripts that turned samples into a report were removed on 2026-12-08, and nothing replaces them. A new
report should count timeouts as failures and shouldn't contain question or answer text.

## Local mini-routing evidence (2026-09-06)

This measured the removed Python runtime on one computer. The record is in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/narrator-routing-and-latency.md#local-mini-routing-evidence-2026-09-06).

## Remaining work

- [ ] Bring the first text under 1.0 s (p50) and 2.5 s (p95).
- [ ] Decide whether the latency goals get a report in Rust.
- [ ] Measure the automatic choice in a deployed installation.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/interfaces/narrator-routing-and-latency.md) |
| T1/T2 capability and quality-gate policy | [LLM strategy](../architecture/llm-strategy.md) |
| Operator API runtime model and DI seams | [Operator Console runtime model](operator-console-runtime-model.md) |
| Local and deployed model resolution | [Dev and deploy parity](../deployment/dev-and-deploy-parity.md) |
