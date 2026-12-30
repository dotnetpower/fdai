---
title: "3. Respond to incidents"
description: Check an incident, name an owner, and follow its cause and history.
---

# 3. Respond to incidents

When you receive an incident alert, start on the Incident Response screen. Open Root Cause Analysis to see
why it happened, and Execution Trace to see how FDAI reached its decision.

## Handle an incident

1. Open **Operations > Incident Response**.
2. Start with the incidents under **Critical and high**.
3. Name an **owner**. An incident without an owner takes longer.
4. Fix the problem in Azure in the order shown in the **Remediation guide**.
5. Select **Check the state again** to see if the problem is gone.
6. Record what you did with **Write a note**, and change the state.

![Incident list and the selected incident](images/incidents.en.webp)

The cards at the top count open incidents, critical and high ones, ones without an owner, and resolved ones.
Use the sort box above the list to order it by open first, newest first, severity, or affected resources. Use **Register Incident**
to add an incident that FDAI did not find.

An incident moves through three stages:

| Stage | What it shows |
|-------|---------------|
| Detection | What was found, when, and where |
| Remediation guide | What to fix and in which order |
| Re-verify resolution | Whether the problem is really gone after the fix |

Security incidents do not close by themselves. A signal that stops does not prove that you are safe, so a
person has to check and close them.

## Find the cause

**Evidence & Audit > Root Cause Analysis** shows the cause, how it spread, and the result.

![Root Cause Analysis screen](images/rca.en.webp)

FDAI names a cause only when records confirm it. It checks the order in time, the connection between the
resources, the evidence, and whether unrelated signals were left out. If something is missing, the case stays
under **Cause open**. A person then continues from the clues on the screen.

## Follow the steps

**Evidence & Audit > Execution Trace** shows how one piece of work went through detection, judgment,
approval, execution, verification, and recording. If you know the tracking ID, enter it under **Find**.
**Several steps** keeps only the work with two or more steps.

![Execution Trace screen](images/trace.en.webp)

The Lite edition does not fix problems by itself, so the execution step contains no real change.

## Common problems

| Situation | What to check |
|-----------|---------------|
| You fixed it, but the incident is still open | Select **Check the state again**. You have to close security incidents yourself. |
| Most causes are open | This is normal. FDAI does not write down a guess without evidence. |
| You cannot add a note or change the state | A Reader can only look. Ask an administrator for the Contributor role. |

## Next steps

| To learn about | Read |
|----------------|------|
| Settings that prevent the same incident | [Operating rules and security checks](operating-rules.md) |
| Searching all records | [Audit log](audit-log.md) |
