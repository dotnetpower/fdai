---
title: Operator Console - Narrator, DI Seams, and Session Model
---

# Operator Console - Narrator, DI Seams, and Session Model

> This page belongs to [operator-console.md](operator-console.md), sections 1.2 and 4 to 6.

> **Current state (checked 2026-12-27):** This page describes the Rust chat of the Console. The Python
> narrator, its interfaces, and its context composer were removed. Sections that are only a design say
> so. The old text is in
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/interfaces/operator-console-runtime-model.md).

## Runtime settings boundary

Settings let an Owner change limited runtime values without giving the Console more power over
resources. `config/runtime-settings-catalog.json` lists every environment variable that a Rust service
reads and says who owns it: a setting or secret can be changed in the Console, and a deployment value
can't.

- Services read a value through `crates/contracts/fdai-contracts/src/runtime_settings.rs`. A saved value
  wins over the value of the deployment.
- `crates/adapters/fdai-http-runtime/src/runtime_settings_store.rs` loads saved values again every
  30 seconds. Plain values live in the database, secrets in Key Vault or a private local file.
- `PUT /runtime/settings` on the Operator service refuses a stale revision with `409`.

A saved setting can't promote an action, approve anything, or weaken a safety check.

## 4. Narrator - LLM tier model

Bragi is the only voice of the chat. The Console collects evidence and the Operator service writes the
answer with a model on Azure OpenAI, without an API key.

### 4.1 Three tiers (mirrors the trust router)

| Tier | How it answers | When |
|------|----------------|------|
| **T0** | Without a model, from stored knowledge or records | Product questions that the built-in knowledge covers, greetings, blocked change requests, file analysis, and questions with the `t1` tier and enough evidence |
| **T1** | A small model | Everything else |
| **T2** | A larger model | When the request asks for the `t2` or `deep` tier |

The Operator service has four profiles: `t1.fast`, `t1.standard`, `t1.precise`, and `t2.reasoning`. The
tier of the request selects one. Nothing moves a question from T1 to T2 by itself.

The steps of one question are:

1. The Console checks the origin, the person's rate, and the body size (64 KiB).
2. A model may propose which records to read, within seven seconds. Fixed statements then read them
   (`console_rs/src/domains/chat/planned_evidence.rs`). Without a plan, fixed word rules choose the
   records.
3. The Operator service writes the answer from at most 20,000 characters of evidence.
4. The answer's claims are checked against the evidence. A failed check asks for one rewrite or replaces
   the answer with a safe text.
5. The Console saves the turn and one record for each question
   (`console_rs/src/domains/chat/turn_record.rs`).

Chat can't search the public web. The Operator service reports web search as not configured.

### 4.1.1 Cross-process agent introspection

**Not built in the Rust version.** No agent runs for a question of the chat. An agent handles events without a
model, so it has no words of its own.

A person can still name up to three agents with `@`, for example `@Thor what happened today?`:

- **Choice:** Typing `@` lists the 15 agents with their role. The English name, the Korean name, and words of the
  role find them. The chosen agents stand above the question until it is sent. The part is
  `console_rs/assets/js/shell/02b-agent-mentions.js`, and the discussions between the agents use the same list.
- **Records:** The browser sends the names as `asked_agents`. The Console then reads the events that these agents
  wrote and received (`console_rs/src/repos/chat/evidence_lookup/agent_log.rs`), before the other records of the
  plan. Without a period in the question, it reads the last seven days. A resource counts only when its whole
  name stands in the event, and resources with a longer name are listed apart. The counts cover every kind of
  event and action. For a time before the first event, the answer says "unknown" and not zero.
- **Answer:** Bragi writes it, in the third person, and the answer shows whose records it used. If the question
  belongs to another agent, the answer names that agent. If the agent recorded nothing, the answer says so.
- **Orders:** `@Thor restart vm-a` prepares the same form as the order without a name. It starts nothing.

### 4.2 Escalation triggers (T1 -> T2)

**Design.** A question should move to the larger model when the small one gives no answer, its answer
fails the check, or the person asks for a deeper analysis. Today only the last case works, and only
through the tier that the person selects.

### 4.3 What the narrator is not allowed to do

- **Carry out a change.** Chat prepares a form with the values that the person named. The person sends it
  to the same endpoint as the matching screen, which checks the role and, for a change, asks another
  person to approve (`console_rs/src/domains/chat/planned_orders.rs`).
- **Say more than the evidence.** The check in `crates/core/fdai-domain-core/src/conversation_grounding/`
  compares names, numbers, and claims with the evidence. It only asks whether a number above 12 stands
  somewhere in the records. The number review below compares what the number means.
- **Follow instructions in data.** Earlier turns are cleaned of text that imitates FDAI's own markers
  before they reach the model.
- **Claim that an action is safe or allowed.** Forseti and the approval path decide that.

#### What the operator sees

A question often comes from a detail panel, and each screen builds its panel from its own data. The browser
therefore sends the text of that panel with the question
(`console_rs/assets/js/shell/02c-screen-text.js`), instead of one more lookup for each screen:

- **Which text:** The first question from an item carries the panel of that item. A later question of the same
  conversation carries that text and the start of the open screen. A new conversation starts without the item.
  Values in input fields are never sent, and secrets are removed on the server.
- **How it counts:** The text of an item is always one of the records for the answer. The text of the open screen
  is used only when the plan chooses the source `screen`. An answer says that the screen shows these values. When
  a record that was read for the question differs, the record counts and the answer gives both.
- **Limits:** A text over the limit is cut, and the answer is told that the screen shows more.

#### Looking into Azure for one question

The ontology instance comes first. FDAI collects resources, settings, relations, changes, and measurements all the
time, so whatever the stored records hold is answered from them, together with the time of their observation. A word
such as "now" alone starts no look into Azure.

For a question about what exists, how it is set, and what belongs together, code decides after the records were read:

| The stored records | What happens |
|--------------------|--------------|
| Hold every asked setting or connection and are fresh | The answer comes from them. Nothing is read live |
| Are late: a state older than 3 minutes or settings older than 15 minutes | Azure is read live |
| Hold only a part, or their age isn't recorded | The fast model described below checks them |

The person gets a live read at once by asking for the value directly from Azure. Who uses a disk, a public IP, a
network security group, or an identity, which networks a DNS zone reaches, overlapping address ranges, and free addresses
of a subnet are worked out from the stored records.

Three limits keep these answers honest. A subscription in the scope of the question that FDAI never read completely is
named, and the records then settle nothing. FDAI says that nothing uses a resource only when every subscription was read
lately and all links were stored and fit into the answer. A machine counts as one without a backup only for the
subscriptions that FDAI reads. For the secrets of a key vault the database holds the next end dates and counts, and never
a name.

Only what the stored records can't answer is read live, such as the text of log lines, whether a port can be reached,
quota, the records of a DNS zone, or the end date of a certificate. Then the evidence plan sets `live`, and the Console looks into Azure
step by step (`console_rs/src/domains/chat/azure_investigation.rs`). It also does so when the record that carries the
answer couldn't be read, names a resource that isn't in the ontology, or was never measured. Before every other answer from
stored records, a fast model checks whether they hold the asked fact at all. If they don't, the look starts. Costs are stored per service
and day, so a question about costs by resource group or resource starts it without that check. In the first step the model sees the stored records. When they answer the question after all, it reads nothing. Otherwise it asks for everything that is missing in one step, because every further step makes the person wait.

A question from a detail panel for the present state, the evidence, and what to do needs no look. The records of the
resource, its changes, and its measurements answer it, and the answer names the question that starts a look into the
logs and the cause. While a look runs, the Console shows two or three sentences from the stored records as the event
`first_words`. They pass the same check as an answer, the answer replaces them, and they are never saved.

When a named resource was deleted or is stopped, that comes before every other record, because such an application has no
new error lines and would look healthy.

1. `POST /chat/next-reads` on the Operator service asks the model for the next reads. The model sees the question,
   the records, and the results so far. It writes no answer in this step.
2. Core checks each read again in fixed code (`azure_reads.rs` in `fdai-domain-core`) and carries it out with its own
   reader identity: `POST /internal/azure/read`. Only observed subscriptions and resource groups can be read, only with
   reading requests, and never the content of a secret.
3. The results go back to step 1. The look ends when the question is settled, after six steps, or when no new step
   may start after 75 seconds. The operator sees each step while it runs.
4. Unless the question asks only for a value or a list, one more call to the same route with `judge` weighs all
   results as a whole. It proposes no read and names the points
   that the answer has to make: the verdict, each finding with a judgement, the likely cause, and what to do.
5. The answer model gets the results as records, with these points, what failed, and what was left out. The same check
   as for every other answer follows. When the model writes nothing for 60 seconds, it is asked once more.

An order to change something whose target isn't in the stored inventory is answered from this look too. Without a look,
the Console says that it didn't find the target.

| Read | What it gives |
|------|---------------|
| `graph` | One query of Azure Resource Graph |
| `get` | One read of Azure Resource Manager, such as revisions or quotas |
| `metrics`, `activity`, `cost`, `logs` | Ranked measurements, who did what, sums of costs, grouped log lines |
| `query` | One KQL query of the model in one Log Analytics workspace or Application Insights resource, or the tables that hold data there |
| `diagnose` | The checks that Azure itself runs on one container app, App Service, Functions, AKS, or API Management resource, the worst finding first |
| `cluster` | The inside of one AKS cluster at this moment: what isn't healthy, one kind of object, or the last lines of one pod |
| `health`, `access`, `expiry`, `unused`, `networks`, `group` | Fixed looks where one free query gave wrong or partial answers |

`metrics` can read every observed resource of one type and rank them all. `cost` can compare this month with the same
days of last month, or the last days with as many days before them. Cost Management refuses frequent questions, so a
subscription is asked one question at a time and an answer is reused for 20 minutes. `activity` can give one line for each caller, and it names a stopped machine that networks need.

`networks` also follows the default route of each network to the machine behind it, and says so when that machine is
switched off. `group` gives what decides whether something new can be put into a resource group: its location, locks,
policies, and resources.

Azure runs only five log queries of one identity at a time, and a query over many workspaces starts slowly. So a log
read asks groups of eight workspaces, at most four groups at a time, and the regular log collection uses at most three.
A read that found the log service busy can be repeated in a later step.

A free log query goes to exactly one observed place, for at most 30 days, and gives at most 300 rows. Fixed code
(`log_query.rs` in `fdai-domain-core`) refuses functions that reach another workspace or an outside address, and
tables about sign-ins, mail, and accounts of people. Secrets in the lines are hidden. For a container app, Core looks up
the workspace of its environment. `diagnose` needs only the Reader role, like the other reads.

`cluster` asks the Kubernetes interface of the cluster directly (`azure_reads/cluster.rs` in Core), with read requests
only. A fixed list of object kinds (`cluster_read.rs` in `fdai-domain-core`) leaves out secrets, configuration maps, and
service accounts, and secret values in environment settings and log lines are hidden. The reader identity needs the roles
Azure Kubernetes Service Cluster User Role and Azure Kubernetes Service RBAC Reader, which `enable_inventory_aks_reader`
gives. The second role doesn't include nodes, so the answer says when they couldn't be read. Core never enters a cluster
without Entra sign-in, because its access file would hold administrator rights. For such a cluster, and for one that the
network of Core doesn't reach, the look uses the Container insights tables through `query`.

Sums, ranks, overlaps, and free address ranges are computed in code and not by the model. In a free log query, the
query itself counts and ranks. A failed read comes back with the part of the error that says what to correct, so the next step can correct
it. One question of this kind takes about 15 to 120 seconds and 14,000 to 135,000 model tokens. All of them count
toward `hourly_token_cap` in [`llm-guardrails-policy.json`](../../../config/llm-guardrails-policy.json).

#### The number review

A number can stand in the records and still be wrong in its sentence: the count of another kind, of another
agent, or of a part that is told as the whole. The number review looks for that
(`console_rs/src/domains/chat/number_review.rs`).

1. After the answer was sent, the Console sends the answer and its records, line by line, to
   `POST /chat/number-reading` on the Operator service. A second model call names the record line that each
   number comes from, and what the sentence says otherwise than that line. It decides nothing.
2. Fixed code in `number_claims.rs` looks up that line. It checks that the value stands there, that a sum or
   a share gives the number, whose records they are, and whether the list is complete.
3. When a number does not fit, one more call looks at the whole answer again. A doubt counts only when a
   person who reads the answer would believe something that the records contradict.
4. The Console keeps the result under `chat:number-review:<request id>`: how many numbers fit, which don't and
   why, and how many were not read. A number that was not read counts as neither right nor wrong. The
   conversation retention deletes these results too.

The review only observes. No answer changes because of it. `FDAI_CHAT_NUMBER_REVIEW` turns it on with
`observe`, and it is off by default, because every question then costs one or two more model calls. It does
not wait for a busy model, so answers come first. Its calls may take longer, so their duration does not count
when FDAI chooses the fastest model for answers.

It leaves out dates and lengths of time, numbers written as words, answers from an attached document, and
answers that don't come through the live stream, such as those for Teams.

### 4.4 Cost and rate limits

- One person may be limited to 60 questions a minute and 600 an hour. The limit starts in observation
  mode and blocks only when it is set to enforce
  (`console_rs/src/domains/chat/chat_principal_quota.rs`).
- At most 32 answers run at the same time in one Console process.
- Each model call is stored in `llm_invocation` with its time, model, tier, and token counts. Usage is
  shown in the Console.
- One Operator process may use 10 million tokens in an hour and 75 million in a day
  (`config/llm-guardrails-policy.json`). The settings can lower both. Above that no model answers, and the Console shows its records.
- Costs that come from a price table are estimates. They can differ from the invoice.

### 4.5 Routed turn deadline

There is no single deadline for a whole question. Each model call has its own limit: 30 seconds for a
normal call, 60 for models with fixed sampling, and 120 for high reasoning effort
(`crates/adapters/fdai-adapter-cloud/src/lib.rs`). Which deployment gets the call is described in
[Narrator routing and latency](narrator-routing-and-latency.md).

## 5. DI seams

Rust services keep outside systems behind adapters in `crates/adapters/`. The three interfaces below
were Python interfaces. None exists under these names.

### 5.1 `Narrator` and the web generation backend

The Console calls `POST /chat/stream` on the Operator service and passes the text on while it is written.
The model adapter is `KeylessAzureAdapter` in `crates/adapters/fdai-adapter-cloud/src/lib.rs`. When the
model can't be reached, the Console answers from its records and says so.

### 5.2 `ConsoleTool`

**Not built.** There is no tool interface with a role and a side-effect class. The chat reads evidence
with fixed read-only statements in `console_rs/src/repos/chat/` and a small set of read-only checks in
`console_rs/src/domains/chat_autonomous_tools.rs`.

A future tool interface should name the minimum role, the side effect, and the argument schema of each
tool, check arguments before a call, and return references that the answer must cite.

### 5.3 `ConversationChannelAdapter`

**Not built** as a shared interface. The state of Slack and Teams is described in
[Channels and notifications](channels-and-notifications.md).

### 5.4 Conversation work progress

The Console shows the steps of an answer while it works: intent, records read, rules and audit checked,
evidence prepared, and writing. The stream sends `meta`, `status`, `trajectory`, `delta`, `restart`, and
a final event. `restart` replaces the visible text when an answer is rewritten. A shared progress format
for Slack and Teams isn't built; see
[Progressive conversations](operator-console-progressive-conversations.md).

## 6. Session model + memory

The Console owns the conversations. It keeps the newest 64 in memory and saves each one in PostgreSQL,
so a reload or restart keeps them. If the page closes during an answer, the answer is still finished and
saved.

### 6.1 Session fields

A session has an id, an owner, a title, and its turns. A turn holds the question, the answer, the model,
the source, the state of the check, and the time. Only the owner may open a session.

### 6.2 Persistence rules

- **Place:** `state_kv`, key `chat:session:<id>`. Each save is audited.
- **Size:** at most 200 turns and 1 MiB. When a session grows larger, the oldest turns go first.
- **Memory:** a person can save notes for later answers under `chat:memory:owner:<id>`.
- **Feedback:** a vote on an answer is stored with the question's record.
- **Not built:** automatic deletion after a number of days, consent settings for learning, scheduled
  briefings, and a review of finished conversations that uses their content. The tables
  `conversation_record` and `conversation_turn` exist, but nothing writes them.

### 6.3 What we deliberately do not store

- The model's hidden reasoning.
- The content of an attached file. It is analyzed in memory and dropped.

### 6.4 Working context assembly (no turn limit)

A long conversation doesn't grow the prompt without limit:

- The Console sends the newest 10 turns.
- The Operator service keeps at most 16 messages and 24,000 characters. When it must drop messages, it
  drops four at a time, so that the model provider can reuse its prompt cache.
- Evidence is read again for every question. It never comes from an earlier answer.

**Not built.** Summaries of older turns, a search for older turns that fit the question, pinned facts,
and a stored list of what each prompt contained. The design rules for them are in
[Context selection policy](../decisioning/context-selection-policy.md).

## Implementation status

### Implementation scope

| Area | State | Present files | Notes |
|------|-------|---------------|-------|
| Chat with evidence, check, and saved sessions | implemented | `console_rs/src/domains/chat/`; `console_rs/src/repos/chat/`; `crates/adapters/fdai-http-runtime/src/axum_server/part2_dispatch_axum_request.rs` | The Console owns sessions; the Operator service writes the answer. |
| Runtime settings | implemented | `config/runtime-settings-catalog.json`; `crates/adapters/fdai-http-runtime/src/runtime_settings_store.rs` | Saved values reach a running service within about 30 seconds. |
| Tool, narrator, and channel interfaces | not-started | none | Not built under these names. |
| Asking a running agent | not-started | none | Answers use the agents' saved records. |
| Summaries and retrieval of older turns | not-started | none | Only the newest turns are used. |

### Implementation history

The dated history, including the removed Python implementation, is in the
[implementation ledger](../../roadmap-implementation/interfaces/operator-console-runtime-model.md).

### Remaining work

- [ ] Delete old conversations after a fixed time.
- [ ] Decide whether older turns need summaries or a search.
- [ ] Decide whether a question should move to the larger model automatically.
