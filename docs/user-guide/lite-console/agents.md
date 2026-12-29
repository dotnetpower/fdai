---
title: "7. Agents"
description: Check the state, roles, and work history of the 15 agents inside FDAI.
---

# 7. Agents

An agent is a program inside FDAI with its own job. There are 15 of them. On a normal day you only need to
check that none has stopped.

## Check the agents

1. Open **Agents > Agent Status**.
2. See if **Stopped agents** is 0.
3. If it is not, select the stopped agent and check when it last worked.
4. Check the services in **Settings > System Diagnostics**.

![Agent status screen](images/agents.en.webp)

**Watching** is a normal state: the agent waits for work. Choose the view you like: **Constellation**,
**Table View**, or **Card View**.

## Learn the roles

**Agents > Roles & Pantheon** shows the organization chart and what each agent looks after.

![Organization chart of the agents](images/agent-roles.en.webp)

| Job | Agent |
|-----|-------|
| Coordinate | Odin: settles the direction when agents disagree. |
| Collect and find | Huginn: collects information. Heimdall: finds anomalies. |
| Judge | Forseti: decides whether a rule is met. |
| Advise | Njord: cost. Freyr: capacity. Loki: failure experiments. |
| Approve and act | Var: handles approvals. Thor: handles execution. Vidar: verifies recovery. |
| Records and knowledge | Saga: audit history. Muninn: memory. Mimir: rules. Norns: looks back and learns. |
| Talk | Bragi: writes chat answers and summaries. |

Var, which approves, and Thor, which acts, are separate. This keeps one agent from approving its own action.
In Lite, Thor only makes plans and changes no resource.

## See the work history

**Agents > Agent Activity** has four tabs.

![Agent Activity screen](images/agent-activity.en.webp)

- **Trajectory**: groups work that several agents did one after the other.
- **Live log**: shows new records as they arrive.
- **Activity heatmap**: shows busy times by color.
- **Agent Deliberations**: shows what the agents discussed.

If there is **Work to check**, open it first. It waits for approval or found a severe problem.

## Common problems

| Situation | What to check |
|-----------|---------------|
| An agent has almost no records | Its kind of work is rare. If it is watching, all is well. |
| The history is too long | Select **Several records only**, or filter by agent and status. |

## Next steps

| To learn about | Read |
|----------------|------|
| Asking an agent | [AI chat](ai-chat.md) |
| Choosing who gets the alerts | [Settings](settings.md) |
