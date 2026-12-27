---
title: Production A3 Channel Runtime
---
# Production A3 Channel Runtime

This document describes how an operator talks to FDAI in Slack, and what is missing for Teams. "A3" is the design name for
chat in a messaging channel.

> **Current state (checked 2026-12-27):** Slack chat works through one gateway inside the Operator service. The separate
> edge container, the durable delivery ledger, and Teams chat were part of the Python version and aren't in the Rust code.
> A few Terraform files and settings for that edge remain and start nothing that exists. The earlier design, its
> deployment steps, and the results of 2026-08 and 2026-09 are in [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/production-a3-channel-runtime.md) and in the
> [implementation ledger](../../roadmap-implementation/interfaces/production-a3-channel-runtime.md).

## Design at a glance

| Step | What happens |
|------|--------------|
| 1 | Slack sends an event, a `/fdai` command, or a button click to the Operator service |
| 2 | The gateway checks the signature and finds the FDAI user for the Slack user |
| 3 | The question goes to the same chat as in the Console |
| 4 | The answer goes back as a reply in the same thread |

The code is [`slack_bidirectional_gateway.rs`](../../../services_rs/operator-service/src/slack_bidirectional_gateway.rs).

## Ingress and publishing

### Slack

- **Two ways in:** Slack can call the web address of the Operator service, or the gateway opens a connection to Slack with
  an app token (Socket Mode). Socket Mode needs no public address.
- **Signature:** a request needs a valid Slack signature that is at most five minutes old.
- **Users:** the setting `FDAI_SLACK_PRINCIPAL_MAP_JSON` connects Slack users with FDAI users. A person who isn't in it gets a
  refusal.
- **Files:** the gateway doesn't read files that are attached to a message.
- **Approvals:** a click on an approval button records nothing. The answer tells the person to decide in the Console.

### Teams

**Not built.** Nothing answers a chat message from Teams. FDAI can send alerts to Teams, see
[Channels and Notifications](channels-and-notifications.md).

### Limits

| Limit | Value |
|-------|-------|
| Request body | 512 KiB |
| Age of a signed request | 5 minutes |
| Remembered event ids | The last 256 |
| Threads at the same time | 256 |
| Time for one answer | 90 seconds |
| One call to Slack | 10 seconds |

## Delivery after a failure

The gateway keeps the event ids and threads in memory. Slack often sends the same event twice, and the gateway ignores the
second one. After a restart the memory is empty, so a repeated event can lead to a second answer. An answer that was being
written during the restart is lost, and the person must ask again. Nothing stores an unsent answer.

The gateway runs in one process. Two copies of the Operator service don't know each other's events.

## Safety

- Slack can read and ask. It can't approve, change a setting, or start an action.
- The Slack user name never decides a role. The role belongs to the FDAI user in the map.
- The text of a message is data. It can't change the rules of the chat.

## Hardening campaign

The review rounds of 2026-08 checked the Python edge. They don't cover the Rust gateway. Before a wider use, check these
points against the Rust code:

1. A forged, old, or repeated request.
2. A Slack user without a mapping, and a user whose mapping was removed while a thread is open.
3. Slack answers "too many requests", or is down.
4. A restart in the middle of an answer.
5. Two copies of the Operator service.
6. Secrets in the log.

## What comes next

- A decision about Teams chat.
- A stored record of events and answers, if a lost answer isn't acceptable.
- Removal of the Terraform and settings of the old edge, if nobody will use them.

## Related docs

| To learn about | Read |
|----------------|------|
| Channel categories, trust, and rich rendering | [Channels and notifications](channels-and-notifications.md) |
| Durable bindings and delivery recovery | [Durable conversation delivery](durable-conversation-delivery.md) |
| Attachment safety and private fetch | [Conversation attachments](conversation-attachments.md) |
| Service graduation and identity ownership | [Service graduation and data ownership](../architecture/service-graduation-and-ownership.md) |
