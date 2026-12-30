---
title: Cost Model (Illustrative)
---
# Cost Model (Illustrative)

This document lists what an FDAI installation costs in Azure, what limits the cost of language models, and
which choices change the bill.

> **Current state (checked 2026-12-27):** The amounts in this document are planning examples. Nothing in FDAI
> computes a monthly total before an installation, and no program keeps these numbers up to date. Check every
> number against the [Azure Pricing Calculator](https://azure.microsoft.com/pricing/calculator/) for your
> region and agreement. The earlier envelope of $53 to $80 a month was for another topology, with Event Hubs,
> Event Grid, and a Burstable database. The installer doesn't create that topology. The old numbers are in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/cost-model.md).

## Cost-Efficiency Principles

1. **One region:** an installation has no resources in a second region. The default production mode does run the
   database in two availability zones.
2. **Few managed services:** PostgreSQL holds the graph, the events, the audit log, and the agent messages.
   There is no separate message broker, vector database, or cache.
3. **Smallest size that works:** a larger size needs a measured reason.
4. **Limited model use:** every model call has a budget, and most decisions use no model at all.
5. **The catalog is files:** rules come with the release and need no Azure service.

The Core process always runs one replica, so an idle installation still costs money. Nothing scales to zero.

## Assumptions

- Prices are list prices in US dollars, without a reservation or an enterprise agreement.
- The numbers cover FDAI itself. They don't cover the resources that FDAI watches.
- Model cost is separate, in [T2 LLM Cost](#t2-llm-cost).

## Cost Categories

- **Fixed:** the price is the same when nothing happens. The database, the container registry, and the
  always-running containers belong here.
- **Variable:** the price follows use. Log volume, storage transactions, and model tokens belong here.

## Per-Resource Estimate

The installer, [`deploy-console-azure.sh`](../../../scripts/deployment/azure/deploy-console-azure.sh), creates
these resources:

| Resource | What sets the price | Notes |
|----------|---------------------|-------|
| PostgreSQL Flexible Server | Size, storage, and high availability | The default mode is `production`: a General Purpose size with 2 vCores (`Standard_D2ds_v5` first), 32 GB, and a standby server in another zone. The standby doubles the compute and storage price. An earlier estimate for one such server was $110 to $130 a month |
| PostgreSQL, small | Size and storage | Burstable `Standard_B1ms`, only in a non-production mode or with `--allow-pg-downgrade`. An earlier estimate was $20 to $25 a month |
| Container Apps | vCPU and memory seconds | One environment. Core keeps one replica. The Console asks for 1 vCPU and 2 GiB |
| AKS, instead of Container Apps | Node size and count | The default is three nodes |
| Container registry | Tier | Premium when the network isn't public |
| Log Analytics and Application Insights | Gigabytes received | On AKS the installer sets a limit of 1 GB a day and keeps logs for 30 days |
| Storage account | Capacity and operations | Usually small |
| Private network | Private endpoints and private DNS zones | Only with a private network mode |
| Managed identities, app registrations | Free | |

The installer creates no Event Hubs, Event Grid, Static Web Apps, or Azure Functions. Terraform files under
`infra/` still describe Event Hubs, but the installation doesn't use them.
[`expand-enterprise-topology.sh`](../../../scripts/deployment/azure/expand-enterprise-topology.sh) adds more
containers and scheduled jobs, and so more cost.

## Monthly Envelope

There is no total for the present installation. To get one:

1. Install once in a test subscription with the mode, database size, and network mode you plan to use.
2. Read the real daily cost in Azure Cost Management after a few days.
3. Multiply, and add model cost from the Console page **LLM Cost**.

## T2 LLM Cost

T0 decisions use no model. T1 looks at similar earlier cases, also without a
model. A new case goes to T2, where two models with different names are asked, so it costs at least two calls. Chat and
reports also use models.

These amounts are an old planning example. They assume that 10% of events reach T2 and that a call has about
3,000 input and 500 output tokens:

| Monthly events | T2 decisions | Small models | Medium models | Largest models |
|----------------|--------------|--------------|---------------|----------------|
| 10,000 | 1,000 | $5 to $15 | $30 to $100 | $100 to $500 |
| 100,000 | 10,000 | $50 to $150 | $300 to $1,000 | $1,000 to $5,000 |

Limits come from [`llm-guardrails-policy.json`](../../../config/llm-guardrails-policy.json). The main ones:

| Limit | Value |
|-------|-------|
| One hour, each service process | 10,000,000 tokens or $15 |
| One day, each service process | 75,000,000 tokens or $100 |
| Reserve for emergencies | 20% |
| Background work stops | At 70% of the budget |
| T2 requests move to a smaller model | At 80% of the budget |
| One Console chat turn | 12 calls, 48,000 tokens, or $0.50 |

The limit that is reached first counts. With a small model that is the number of tokens, with a large one the
amount of money. An administrator can lower both token limits in the settings under AI, but not raise them there.

Each call counts at the price of the model that answered. FDAI reads that model from the Azure AI account and
from each answer, not from the name of the deployment. When neither Azure nor the name tells the model, or the
model has no price, the price of the most expensive model counts, and **Settings > AI models** says so.

When a limit is reached, FDAI makes no model call. The event keeps its deterministic result or waits for a
person. See [LLM Strategy](../architecture/llm-strategy.md#cost-controls) for how the limits work together.

**Measured use:** the runtime writes each model call to the table `llm_invocation`. The Console reads
that table and shows tokens and an estimated cost in US dollars. The estimate uses configured prices, so it isn't your invoice.

## Traffic Scaling

The disk of the managed database grows by itself. Nothing else does. If the load grows, look at these first:

| What grows | What to look at |
|------------|-----------------|
| Log volume | A daily limit on the workspace, and which logs are sent |
| Database storage and CPU | A larger database size. See [Database size by subscriptions](#database-size-by-subscriptions) |
| Model calls | The share of events that reach T2 |

### Database size by subscriptions

These sizes come from a test database with 50 invented subscriptions, 15,000 resources, one million
change records, and one million audit records. The growth comes from two busy real subscriptions, so
quiet subscriptions need less.

| Subscriptions | Data after 90 days | Data after one year | Database |
|---------------|--------------------|---------------------|----------|
| 1 | about 4 GB | about 7 GB | `Standard_B1ms` for a test, `Standard_D2ds_v5` for production |
| 10 | about 22 GB | about 50 GB | `Standard_D2ds_v5` |
| 50 | about 100 GB | about 235 GB | `Standard_D2ds_v5`, or `Standard_D4ds_v5` when many people use the Console at once |

With 50 subscriptions `Standard_B1ms` answered only 41 of 187 Console reads in a minute, so it is too
small. `Standard_D2ds_v5` answered all of them. The first time a page opens it took up to 5 seconds, and
mostly less than a second after that.

- *Disk.* An installation or update turns on automatic growth of the disk. A disk can't shrink again.
  Set the tag `fdai:storage-auto-grow` to `off` on the server to keep the disk as it is.
- *Connections.* Each program uses only a part of the connections that the server allows.
  `FDAI_PG_MAX_CONNECTIONS` sets the number for one program.
- *What is kept.* Agent events stay for 30 days, copies of audit and inventory events for 7 days,
  samples for 2 days, and evidence for undoing a change for 100 days. Copies from before the update to
  this version keep their 30 days. Azure activity is stored once for each finished operation, and a
  resource only when it changes. Metrics keep every point for 7 days, at most 250,000 points for each
  subscription, and hourly values for 90 days.
- *What is never deleted.* The audit log, the observation journal, and the change records. They make up
  the growth after the first 90 days.

## Optimization Options

| Option | Saves | Costs you |
|--------|-------|-----------|
| Reservation for PostgreSQL, one or three years | A large part of the compute price | A commitment to the size |
| Daily limit in Log Analytics | Protects from a surprise | Logs above the limit are lost |
| Basic Logs for rarely read tables | Cheaper intake | Slower and paid queries |
| Delete old images from the registry | A little storage | Keep every release you may need to go back to |
| Non-production mode for a test installation | The standby server and the larger size | No failover |

### Warm capacity

**Not built.** An earlier version recommended warm replicas for urgent work and none for the rest. The Rust
runtime has no such code. Core keeps one replica all the time, so it has no cold start and no saving from
scale to zero.

## What This Document Doesn't Cover

- The time of the people who operate FDAI and approve changes.
- GitHub or another source-code host.
- A second region.
- Data transfer in large amounts.

## Related Documents

- [Implementation ledger](../../roadmap-implementation/interfaces/cost-model.md) - delivery status and remaining work
- [Deploy and Onboard](../deployment/deploy-and-onboard.md) - prerequisites and resources
- [Tech Stack](../architecture/tech-stack.md) - why each service was chosen
- [LLM Strategy](../architecture/llm-strategy.md) - models and budgets
- [Goals and Metrics](../architecture/goals-and-metrics.md) - how a cost claim must be measured

## Open Decisions

- [ ] A measured monthly total for the default Container Apps and AKS installations.
- [ ] The event rate at which the database size must grow.
- [ ] Whether the default installation needs the standby database server.
- [ ] A monthly model budget. Today the limits are per hour and per day.
- [ ] Who checks the prices in this document, and how often.
