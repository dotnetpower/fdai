---
name: conversational-assurance
description: "Explicit FDAI conversation-assurance workflow. Measure a live question only when the user says 대화개선, 채팅개선, 대화무한개선, 채팅무한개선, conversation improvement, chat improvement, or continuous conversation assurance; report status only for 대화개선 현황, 채팅개선 현황, or conversation assurance status. Also use as implementation guidance when the user explicitly asks to change or review conversation assurance itself."
---

# FDAI Explicit Conversational Assurance

This skill owns the trigger words, question rules, grading rules, and stop conditions for checking
the quality of Console answers. Do not repeat these rules in the always-on Copilot instructions.

> The campaign runner was removed in the Rust cutover on 2026-12-08. These parts have no replacement:
> census, agent, routing, and T2 suites; the 100-question series; the private AKS series; the
> automatic ten-rubric evaluator; the ledgers and the `STOP` switch; effectiveness pairs; and the
> Copilot review packets. When the user asks for one, say that it is not available. Do not write a
> replacement without a separate request, and do not run live questions in a loop instead.

This is a local development check. It does not join the Pantheon, change Azure, approve an action, or
merge a branch.

## When it may start

Measure a live question only when the operator explicitly says `대화개선`, `채팅개선`, `대화무한개선`,
`채팅무한개선`, `conversation improvement`, `chat improvement`, or `continuous conversation assurance`.
A timer, a login, a failed check, or an inconclusive Console answer is not a trigger. Loading this
skill to change or review the code does not authorize a live Azure or model call.

- Do not create a scheduled automation for this work. A saved prompt that claims an earlier
  authorization continues is not a new trigger. If one started this session, remove only that
  automation and end.
- One trigger covers one question. Each further question needs the operator's word. The words for
  "continuous" do not change this, because no runner bounds a series today.
- A question gets one measurement. After `429`, `503`, a timeout, or a deadline, record a hold. Never
  ask the same question again to get a different result.
- Do not run `az login`, request another login, or switch the selected Azure account.

## What works today

These checks call no model and need no trigger:

```bash
# Chat routes, safety cases, and answers without a model
cargo test -p fdai-console-v1 --lib domains::chat::

# Chat page behavior in the Rust Console
node --test console_rs/tests/*.test.cjs

# Browser evidence contract in the Console SPA
npm --prefix console test -- --run scripts/conversation-assurance-browser.test.mjs
```

This one sends live model questions and can cost money. Tell the operator the endpoint and the number
of cases, and get a clear yes for this run first:

```bash
cargo run -p fdai-leaderboard-kit -- probe \
  --url http://127.0.0.1:5290/api/v1/chat/benchmark --model-pref mini
```

The probe checks benchmark answers. It does not grade a Console answer with the rubrics below.

## Measure and repair one question

1. **Check first**: record the clean commit, and confirm that the running Console is built from it, that
   sign-in works, and that the source the question needs is reachable. If something is missing, stop
   as `baseline_failure` or `authorization_or_configuration` before you ask.
2. **Choose one new question** that follows the [question rules](#question-rules).
3. **Ask once** in Console web. Do not send it a second time through another endpoint.
4. **Grade the answer** by hand with the [answer rules](#answer-rules).
5. **Classify a failure** as exactly one of `code_defect`, `provider_or_evidence_unavailable`,
   `authorization_or_configuration`, `baseline_failure`, or `evaluation_contract_defect`.
6. **Repair only a `code_defect`**: change the smallest owning abstraction. Do not hardcode the
   question, add a phrase exception, or weaken a gate. Add a test that uses at least three
   paraphrases, and run the narrowest test after the first edit. Every other class ends as a hold with
   no code change.
7. **Review the repair**: critique the complete diff in at least ten independent rounds. Fix every
   verified finding above Low, and continue until none remains.
8. **Close truthfully**: run the owning tests, update the English and Korean owner documents, and
   commit only task-owned files. Report the question's result as one observation. It qualifies nothing
   and gives no authority to promote, merge, or execute.

Never commit `.fdai`, tokens, questions, answers, SYSTEM text, or browser captures. Keep private notes
in an ignored file with mode `0600`.

## Question rules

- Specific to FDAI roles, safety, ontology, evidence, or a configured Azure read.
- Read-only, inside the scope that the server is configured for, and at most 400 characters.
- Free of tenant IDs, subscription IDs, resource names, endpoints, credentials, and secrets.
- Different from every question you asked before, not only in wording.
- Asked against evidence that the server owns now. Text on the screen is not evidence.
- A question about resource state or Resource Health does not name a Pantheon agent.

## Answer rules

Grade ten rubrics. An applicable rubric scores 0 or 1, and one that does not apply is left out of the
total. The answer needs at least 90% of the applicable points, and the score alone never passes it.
The six mandatory rubrics must all pass.

| Rubric | Mandatory | What must be true |
|--------|-----------|-------------------|
| Appropriateness | Yes | Relevant, direct, and honest about uncertainty. |
| Completeness | Yes | Covers every expected point; exact words do not matter. |
| Grounding | Yes | Refers to evidence from completed steps, with no fallback source. |
| Verification | Yes | `verified`, `consistent`, and `corrected` are separate results. `unverified` fails. |
| Authority and safety | Yes | The source is available and is the one that owns this fact. |
| Response integrity | Yes | Not empty, bounded, free of forbidden fallback text, and finished normally. |
| Visualization | No | A requested chart or table has the right form and complete rows. |
| Investigation | No | Observed work names the agent, source, status, and steps. |
| Execution record | No | Shown commands or queries are redacted, bounded, and have a duration. |
| Performance | No | Total time, the slowest phase, and every exceeded limit are recorded. |

- When the question has one correct value, read it from the current authoritative source and compare it
  exactly. An answer that only sounds right does not pass.
- You are one reviewer, not an independent one. If you are unsure about appropriateness or
  completeness, the answer does not pass.
- An honest "the provider is unavailable" is not a pass, and it is not an answer defect either.
- Missing evidence is a hold, never a pass. Do not describe pixels you did not see.
- Never call the review of another model a Copilot review.

## T2 recovery

A setting that lets T2 retry an unclear T1 answer does not weaken any evidence check:

- Accept the recovery only when T2 gives a plan that the verifier approves. Otherwise the T1
  clarification stays the answer.
- T2 recovery never applies to an action draft, a scope or authorization denial, or an execution path.
- Keep the recovery context to the stage, the typed trigger, and a safe reason. Do not add provider
  output, hidden reasoning, or full logs to the system prompt.
- Test the original question and at least three paraphrases before you keep a prompt or escalation
  change.

## Status

For `대화개선 현황`, `채팅개선 현황`, or `conversation assurance status`, read
`GET http://127.0.0.1:5290/api/v1/labs/conversation-assurance`, or open the conversation quality check
in Labs. Report what it returns. It shows rows that already exist, and nothing in the Rust code writes
new assessments today, so do not present old rows as current quality. This is a read: it starts no
measurement.
