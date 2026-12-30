---
title: Console First Discovery
---

# Console First Discovery

This document owns the screen that the Rust Console (`fdai-console-v1`) opens while Core reads an
Azure environment for the first time, and the progress state in Core behind it.

The screen shows which subscriptions, resource groups, and resources were read, what was found, and
how much time is left. It only reads. Closing it never stops the discovery.

## When it opens

| Situation | Behavior |
|-----------|----------|
| First discovery runs | The screen opens on any Console page. |
| Minimized | A small progress button stays in the corner, also on the next page. |
| Finished less than 24 hours ago | The result opens once per browser. After it is closed, it stays closed. It says that the dashboard also counts resource groups and role assignments, so its total is higher. |
| An installation that already finished a full scan | Nothing opens. |
| Core restarts after the discovery | Nothing opens. The progress is kept in memory only. |
| Core cannot be reached | Nothing opens. The Console asks again after 3 seconds, then less often, up to once a minute. |

Core treats a discovery as the first one when the stored observer status holds no finished deep scan
and fewer than 20 observer cycles.

## Stages

| Stage | What is measured | Screen text |
|-------|------------------|-------------|
| `checking` | Subscriptions in scope, their names, and the resource count per resource group | Subscriptions |
| `resources` | Resources listed per subscription, up to eight subscriptions at a time | Resources |
| `relations` | Details, access, changes, security, and settings, then the relations that are stored | Relations |
| `rules` | One rule check of all resources, which Core starts as soon as the relations are stored | Rule check |

`share` is the finished part of the whole discovery. Each stage gets the part of the bar that it took
in a measured run. The time left is the elapsed time divided by the share, so it appears only after
12% and two seconds.

## Data contract

The browser reads two `no-store` endpoints. Both pass on the answer of Core and need a signed-in
Console user.

| Endpoint | Content |
|----------|---------|
| `GET /api/v1/settings/first-discovery` | `state`, stage, share, one entry per subscription, relation and rule check results |
| `GET /api/v1/settings/first-discovery/subscription?id=&reading=&after=` | Resource groups, resources after position `after`, and relation counts of one subscription |

`state` is `running`, `complete`, `none`, `unknown` (Core has not looked yet), or `unavailable` (the
Console cannot reach Core). The browser asks once a second while the discovery runs and stops when it
is finished.

Rules:

- A value that was not measured is absent. The screen never shows it as 0.
- The size of a subscription comes from an Azure Resource Graph count. When that count fails, the
  screen shows only what was found.
- A resource appears with its name, type, resource group, and region. The screen does not guess which
  service it belongs to.
- Core keeps up to 10,000 resource names per subscription. Counts are always complete.

## Missing permission

A subscription without the Reader role is marked and shows the Azure CLI command that grants it to
the identity that Core uses. The other subscriptions go on. Core tries again by itself, so the screen
has no retry button.

## Blocked address

When Core cannot sign in to Azure or read it, the screen shows what the checks in
[Checks by the running product](../deployment/network-connectivity-matrix.md#checks-by-the-running-product)
found, from the first failure on: each address that the discovery needs, what was seen, and the other
blocked addresses, so that one firewall request is enough. A button copies that request. The discovery
continues by itself once the addresses are open. Without a failed address the screen says in words why
Azure could not be read.

## Implementation ledger

Delivery is tracked in the
[implementation ledger](../../roadmap-implementation/interfaces/console-first-discovery.md).
