---
title: Access-Scoped Conversation Search
---

# Access-Scoped Conversation Search

This page is the design for a read-only search over a signed-in person's own saved conversations. It
covers what a search means, who may see what, how English and Korean match, how results name their
source, and how long they stay.

> **Current state (checked 2026-12-27):** Not built in the Rust version. The database tables and
> indexes exist, but no Rust service writes conversation turns into them or searches them. The Console
> page `/evidence/conversation-search` exists and shows something else: the delivery records of
> outgoing channel messages.

> **Scope:** Search helps a person find earlier turns. It doesn't replace operator memory, semantic
> retrieval, or any approval or execution path.

The removed Python implementation is described in
[the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/conversation-search.md).

## Design at a glance

The Operator service finds out who is asking before it searches. The search applies that person's scope
inside the database query; filters in the request can only narrow the result. No model call is needed.

![Design at a glance. The main stages are Authenticated operator, GET search API, Server-resolved principal scope, Bounded query and filters, Generated trigram projection, Snippet and provenance, Authorized neighbor turns, Read-only Evidence panel, Untrusted narrator tool result.](../../diagrams/generated/fdai-roadmap-interfaces-conversation-search-01.en.svg)

## Contracts

- `search` returns a limited, ranked list of hits.
- `context` returns at most three neighboring turns on each side of a hit.
- `lineage` returns the conversation and the order of its turns.

The scope holds the person's id and optional lists of allowed channels and conversations that the server
decided. A request can't set the person or widen a list. A query is at most 256 characters and a result
at most 50 hits. A query of only punctuation or wildcards is refused before the database is asked.

## Query semantics

| Mode | Meaning |
|------|---------|
| `terms` | Every word of the query occurs in the turn. |
| `phrase` | The phrase occurs as written. |
| `prefix` | Every query word is the start of a word in the turn. |

Text is compared after Unicode NFKC and case folding, the same way for English and Korean. A highlight
is returned only when its position in the original text is certain. The database column `search_text`
holds the lower-case text with a trigram index. Query values are bound as parameters, and `%`, `_`, and
backslashes have no special meaning.

## Authorization and privacy

Every statement starts with the person's id. Allowed channels and conversations are part of the same
statement.

- Another person's turns add nothing: no hit, count, snippet, or size.
- The answer doesn't tell how long the query took.
- A result id works only together with the same scope.
- Hidden reasoning, credentials, raw attachments, and denied evidence are never in the source.
- Text that goes to a narrator is marked `trusted: false` and gives no permission.

## Ranking and snippets

Trigram similarity limits the candidates; exact matching and the final rank follow. Equal ranks sort by
time, conversation id, and turn id. A snippet has at most 500 characters and 32 highlights, and names
its channel, role, time, and evidence references.

## Persistence and retention

`migrations/alembic/0040_20260720_0038_conversation_search.sql` adds the generated column `search_text`
and the indexes to `conversation_turn`, and `migrations/services/0127_*` lets the Operator role read the
tables. The column belongs to the source row, and a turn is deleted together with its conversation, so a
deleted conversation can't stay searchable.

## Rebuild and measurements

No rebuild command exists. PostgreSQL maintains the generated column and its indexes itself. If an index
must be rebuilt, a database administrator can use `REINDEX INDEX CONCURRENTLY`, which keeps the old index
until the new one is ready.

## API and Console

**Design.** Three GET routes on the Operator service: `/me/conversations/search`,
`/me/conversations/search/{result_id}/context`, and `/me/conversations/{conversation_id}/lineage`. None
is served today.

**What the Console does today.** `GET /api/v1/evidence/conversations` in
`console_rs/src/domains/evidence/part1_panel_ids.rs` asks the Operator service for
`/conversations/search`, which it doesn't have, and then for the conversations in `/me/context`, which
that service reports as unmeasured. It then reads `conversation_outbound_delivery` itself
(`console_rs/src/repos/evidence/part3_browser_evidence.rs`) and filters by text and channel. Two limits
follow from that:

- The list isn't limited to the person who is signed in.
- `mode`, `role`, and `cursor` are checked for valid values but don't change the result.

## Failure behavior

An invalid filter gets `400`. A result outside the scope looks exactly like a missing one. A query that
takes too long is stopped. When the source can't be read, the page says so and shows no guessed rows.

## Verification

Tests for this design should cover both languages, all three modes, isolation between people, deletion,
and the refusal of wildcard-only text. No such tests exist. The Console route has its own tests in
`console_rs/src/domains/evidence/tests.rs`.

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Tables and indexes | in-progress | `migrations/alembic/0040_20260720_0038_conversation_search.sql` | Present, but no Rust service writes `conversation_turn`. |
| Matching, scope, search, context, lineage | not-started | none | Not built. |
| Operator routes | not-started | none | Not built. |
| Console page | in-progress | `console_rs/src/domains/evidence/part1_panel_ids.rs` | Lists outgoing channel deliveries, not conversation turns. |
| Narrator search tool | not-started | none | Not built. |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/conversation-search.md).

### Remaining work

- [ ] Decide which store to search. The Console saves its conversations as `chat:session:*` records in
  `state_kv` (`console_rs/src/repos/chat/part2_format_iso_utc_to_kst.rs`), not in `conversation_turn`.
- [ ] Build the scoped search and serve it from the Operator service.
- [ ] Until then, name the Console page for what it shows, and limit the list to people who may see all
  deliveries.

## Related docs

| To learn about | Read |
|----------------|------|
| Conversation persistence and consent | [Operator Console](operator-console.md) |
| Provider and delivery boundaries | [Project Structure](../architecture/project-structure.md) |
| Human identity and roles | [User RBAC and Entra Identity](user-rbac-and-identity.md) |
| Working-context retrieval | [Prompt Composition](../decisioning/prompt-composition.md) |
