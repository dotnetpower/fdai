---
title: Pantheon Conversational Deliberation
---
# Pantheon Conversational Deliberation

The agents can discuss a topic with the help of models. This document says when a discussion starts, how it runs,
what it costs, and what it may never do. A discussion only reads, and it changes no verdict, approval, or
resource by itself.

> **Two different things.** The console chat between a person and FDAI is described in
> [Narrator routing and latency](../interfaces/narrator-routing-and-latency.md). This document is about discussions
> between the agents.

## Design at a glance

| Question | Answer |
|----------|--------|
| Where does it run? | In Core, beside the event path: [`pantheon_deliberation`](../../../services_rs/core-control-plane/src/pantheon_deliberation/mod.rs) |
| Who takes part? | Only the 15 agents. Odin moderates |
| What can it read? | Findings, the topology, audit events, the inventory, earlier discussions, and documents |
| What does it produce? | A transcript, a summary, and drafts that people can read |
| Who sees it? | People in the console, live and later |
| What if no model is configured? | The agents answer with prepared sentences from the measured facts |

## When a discussion starts

A person can start one. Core also starts discussions by itself. The times below are the defaults at UTC+9, and an
owner can change them.

| Kind | When |
|------|------|
| Morning | Every day at 09:00 |
| Weekly | Monday at 10:00 |
| Monthly | The first day of the month at 10:00 |
| Situational | When one of the causes below appears. At most 6 a day, and the same cause again only after 60 minutes |

Causes of a situational discussion:

- a signal that no rule and no similar case solves (see below);
- a question to people that nobody answered for 15 minutes;
- a new severe exposure; and
- an approval that expires soon.

Core skips a round when the database answers slowly, so a discussion never slows down the event path.

## How a discussion runs

1. Odin opens the discussion with the measured facts and what an earlier discussion concluded.
2. The agents that own the facts state their position. Others look for errors.
3. An agent can ask another one with a mention. Odin passes the question on. The answer can't mention a third
   agent.
4. An agent can look something up with one of the read-only tools.
5. Odin sums up what the agents agree on and what is still open.

A person can follow the discussion live, add a remark, and rate the result.

### Limits

| Limit | Value |
|-------|-------|
| Turns | 24 |
| Mentions | 4 by default, at most 6 |
| Calls of read-only tools | 10, from a fixed list of 9 tools |
| Drafts | 8 |
| Discussions at the same time | 1 by default, at most 4 |
| Tokens of one discussion | At most 120,000 |
| Tokens of one month | At most 30 million. An owner sets the real budget |

A part of the monthly budget is a reserve that only situational discussions may use.

## Unsolved signals

Forseti asks for a discussion when a signal has no rule and no similar case. It asks at most once a week for the same
signal on the same resource, and not for low severity. At most three questions about the same kind of signal wait at
a time, because one cause can raise it on many resources.

1. The agents discuss the signal. They see the facts about this resource: its settings, its last measured values,
   its open findings, and the actions that the executor can perform on it.
2. Two different models then choose one of these actions, or none. Neither model knows the choice of the other one.
3. If both choose the same action, Forseti judges it like any other proposal, but only in shadow.
4. A person decides about the shadow run. The run never changes a resource.
5. If the models disagree, or if one of them names no action, the signal stays with people.

The summary of the discussion starts with the conclusion of the vote and its reason:

| Reason | Meaning |
|--------|---------|
| `two_models_agree` | Both models chose the same action, so Forseti judges it |
| `both_models_found_no_action` | Both models answered that no action fits |
| `models_disagree` | The answers are different |
| `no_action_for_this_resource` | The executor can do nothing on this kind of resource |
| `second_model_not_configured` | Only one model is available |
| `models_did_not_answer` | A call failed. The agents discuss the signal again within a day |

When the configuration names only one chat model, FDAI looks for a second one among the deployments of the same Azure
OpenAI account. A discussion keeps enough tokens for its summary and its vote. When no model answers for an agent,
the transcript says so. It never shows a prepared statement in the name of an agent.

The outcome becomes a case. When people confirm it often enough, Forseti finds it as a similar case the next time.

## Structured dialogue state (observation mode)

This was a design for long console conversations: keep the goal, the target, and the decisions of older turns as
typed data when the text no longer fits. The removed Python runtime observed it without using it.

The Rust runtime doesn't compute or use this state. Only the database table `conversation_dialogue_snapshot`
remains. A new implementation has to start in observation mode again, and the state must never grant authority.

## Authority boundary

A discussion can't create or change:

- a verdict of Forseti;
- an approval of Var;
- a run of Thor or an undo of Vidar;
- an audit entry of Saga about an action; or
- a rule of Mimir.

A session is kept in `agent_deliberation_session` with a hash of its transcript. The audit entry of a rating says
`grants_execution_authority: false`. Text from outside, such as a resource name, is cleaned before a model sees
it, and the models are told to treat it as data.

## Implementation status

| Area | State | Evidence |
|------|-------|----------|
| Schedules, budget, mentions, tools, transcript, and console view | implemented | [`pantheon_deliberation/tests.rs`](../../../services_rs/core-control-plane/src/pantheon_deliberation/tests.rs) |
| Question of Forseti, vote of two models, and shadow judgment | implemented | [`part6_unsolved_signals.rs`](../../../services_rs/core-control-plane/src/pantheon_deliberation/part6_unsolved_signals.rs); `the_conclusion_of_a_discussion_becomes_a_dry_run_that_a_person_decides` |
| A complete discussion of an unsolved signal with real models | implemented | Checked by hand on 2026-12-26 with `gpt-5.4-mini` and `gpt-5.6-luna`. A scale set with a high processor load ended with `two_models_agree` and an approval request in shadow. A stopped machine ended with `models_disagree`. The automated tests put the conclusion into the database |
| Structured dialogue state | not-started | Not part of the Rust runtime |

## Related docs

| To learn about | Read |
|----------------|------|
| Older delivery records | [Implementation ledger](../../roadmap-implementation/agents/conversational-deliberation.md) |
| Duties and topics of the agents | [Agent Pantheon](agent-pantheon.md) |
| The flows between the agents | [Agent Workflows](agent-workflows.md) |
| How prompts are put together | [Evolving System Prompt](../decisioning/prompt-composition.md) |
| Model tiers and mixed models | [LLM Strategy](../architecture/llm-strategy.md) |
