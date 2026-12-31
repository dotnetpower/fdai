---
title: Console Change History
---

# Console Change History

This document owns the Console screen `/operations/change-history` and the work in Core that fills
missing time in the record of resource changes.

FDAI records changes while it runs. The time before it was installed, and a time in which it was off
for too long, stay empty until somebody fills them. The screen shows which of the last 90 days have a
record, and fills the rest from Azure.

## What Azure can give back

| Source | Kept for | Used for |
|--------|----------|----------|
| Activity Log | 90 days | The change, its time, its result, and the kind of account behind it |
| Resource Graph `resourcechanges` | 14 days | The names of the changed settings and the power state |

Both need the Reader role on the subscription. Settings, approvals, the audit history, muted alerts,
and reports exist only in the FDAI database. The screen says that a database backup protects them.

## Which time is known

Core keeps the read time of each subscription as spans with one of three kinds:

| Kind | Meaning |
|------|---------|
| `live` | Read while it happened |
| `late` | Read by the running reader after a stop or a failed read |
| `filled` | Filled because a person asked for it |

The running reader and the fill each own one record, so neither writes over the other. An installation
that is updated has no such record. Core then derives it from the hours in which rows were stored.

### After a long stop

The running reader catches up by itself, and what happens now never waits for the past:

- Each cycle first reads the last hour of every subscription, stores it, and tells about it. The time
  before that stays in the stored read position and follows in steps of up to six hours, for at most
  30 seconds of each cycle. A step counts only as a whole, and a restart goes on with the next one.
- A subscription that answers slowly gets shorter steps. Whoever has the least left is done first.
- One pace is shared by every reader of the Activity Log in the process: at most 45 requests in 30
  seconds for each subscription. Catching up and filling start a request only while fewer than 30 are
  used. A refusal (`http_429`) stops all of them for 30 seconds.
- The first message about a stop covers the newest part and says that more can follow. Later parts send
  a message only for the first critical events, and one message at the end counts the rest.

## Filling

- The Console proposes the longest of 7, 30, and 90 days that should end within an hour and add at most
  2 GB. A period that adds nothing is not proposed. Before the start, the screen shows the expected
  growth beside the present size of the database.
- A check reads 24 single pages of each subscription: eight from the last week, eight from the rest of
  the month, and eight from the time before. It tells whether the subscription can be read, and gives the
  expected time and size of each age. Changes come in bursts, so the real values can be several times
  smaller or larger. While a fill runs, the time left also uses what the filled part needed. Core repeats the check once
  a day and on request.
- The newest week of every subscription comes first, then the rest of the month, then the rest.
  A subscription that takes long never holds up the others.
- Azure answers 50 reads of the Activity Log in 30 seconds for each subscription, and the headers of an
  answer do not show this limit. The fill takes at most 30 of them, one a second, so that the running
  service can always read what happens now. After a refusal (`http_429`), it waits 30 seconds and asks
  for the same page again.
- A quiet day is one part, and a day with 3,000 or more events has four. Up to four subscriptions are
  read at the same time with two parts each. The names of changed settings come from Azure Resource Graph
  with at most two questions a second.
- One part is stored together with its span. A restart goes on with the next missing part.
- A part that takes longer than ten minutes is cut in half and read again.
- A subscription that is refused (`http_403`) or not found (`http_404`) ends its own work only. Any other failure is tried three times.
- Another request or a stop ends the work. What is filled stays.

## What a filled record changes

- It has `source_revision = 'filled'` and the same idempotency key as a live record, so the same event
  is never stored twice.
- It raises no alert and no incident, and it changes no resource state. A change that would have raised
  an alert carries its severity in `risk`. The screen counts
  these by kind in one card, because a busy week can hold more than a thousand.
- It keeps only what its columns do not say: the caller, the address of the caller, the severity, and the
  names of changed settings. The original event stays in Azure for 90 days, and `source_event_id` names it.
  A filled record takes about 2.2 KB with its indexes.
- Counts of current activity leave filled records out.

## Data contract

| Endpoint | Content |
|----------|---------|
| `GET /api/v1/operations/change-history` | Known spans, size of the database, missing time, check, and progress of each subscription, and the kinds of past changes to review |
| `GET /api/v1/operations/change-history/changes?days=&scope=&only=&operation=&before_ms=` | One page of changes, newest first |
| `POST /api/v1/operations/change-history/start` | `days`: 7, 30, or 90 |
| `POST /api/v1/operations/change-history/stop` | Ends the work |
| `POST /api/v1/operations/change-history/check` | Checks the access again |

The three writes need a signed-in person and store who asked. Core takes the request from the database
within seconds. The address of a person stays on the server; the browser gets only the kind of account.

## Implementation ledger

The [implementation ledger](../../roadmap-implementation/interfaces/console-change-history.md) tracks the progress.
