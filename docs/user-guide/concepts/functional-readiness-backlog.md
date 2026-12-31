---
title: F10-F15 Readiness Backlog
description: Required work for the functions F10 to F15, with an exit condition for each item.
---

# F10-F15 Readiness Backlog

This backlog lists what the functions F10 to F15 still need before they are ready. It belongs to the
[functional readiness assessment](functional-readiness.md) of 2026-12-27 and names one exit condition for each item.

> **Basis:** the Rust code of this repository. The earlier backlog planned work for the Python code. Its items are
> gone, because the code is gone or the work is done. The IDs below are new, also where they look the same.

**Result:** none of the 21 functions is ready, and all are partial. Four of them were called ready before. The code is
there, but nobody saw the whole function work on a deployment, or a required part is missing.

## How to use this list

- An item is done when its exit condition was observed. A passing test alone is enough only where the condition says so.
- Work on **A01**, **A02**, and **D01** first. They protect access, changes, and the audit.
- **K01**, **V02**, **I03**, and **S01** need the same deployment. Do them together.
- The open work of F01 to F09 is in the last column of the assessment.

## Inventory

| Function | Previous -> now | Existing | Remaining | Packages |
|---|---|---|---|---|
| F10.1 | Partial -> Partial | The Console reads a document, also a scan, and stores its text and versions. | A document from upload to deletion on a deployment. | K01 |
| F10.2 | Partial -> Partial | Search finds stored text and shows its source and version. | Search compares words, not meaning. No measured quality. | K02 |
| F10.3 | Partial -> Partial | People turn rules on and off, register candidates, activate them after a second person checks, and have a rule checked again after a fix. | An exemption needs one person only. | R01 |
| F10.4 | Partial -> Partial | A document becomes a draft of causes and rules, which stays inactive until a person acts. | A check of the draft against facts, and the withdrawal of a source. | K03 |
| F11.1 | Partial -> Partial | Muninn stores each closed case, and Norns learns from approvals and refusals. | Cases of a real environment. Feedback on chat answers is stored, but nothing learns from it. | L01 |
| F11.2 | Partial -> Partial | Mimir judges earlier cases again with a drafted rule. An operator can try a question with the what-if control. | A fixed set of cases that every release repeats. | L02 |
| F11.3 | Partial -> Partial | Core counts the evidence of each action type. An Owner turns real changes on or off. | No environment has collected the evidence: 100 cases, no error, 30 days. | L03, A02 |
| F12.1 | Partial -> Partial | Entra sign-in, four roles, and an approval by another person. | A role saved in the Console limits a person but can't raise one. AKS has no browser sign-in. | A01 |
| F12.2 | Partial -> Partial | The risk table, the emergency stop, and the read-only policy decide before every change. | A measured test of the emergency stop on a deployment. | A02 |
| F12.3 | Partial -> Partial | Decisions and changes form a chain of hashes. Retention and legal hold exist for cases. | All services use one database account. The check follows links and doesn't hash contents again. | D01 |
| F12.4 | Partial -> Partial | Core checks itself, watches each agent, and tries failed events again. | `/readyz` answers without a database. No alert when the synthetic check fails. | H01, H02 |
| F13.1 | Ready -> Partial | The Console shows stored data for each menu and says when a value isn't measured. | Some figures of the code-security page are constants, and some lists have no source. | V01 |
| F13.2 | Partial -> Partial | The Console writes PDF and Excel reports and sends them on a schedule. | A scheduled report from a deployment to its receiver. | V02 |
| F13.3 | Partial -> Partial | Odin sums up each week what the agents did and how well it worked. | A baseline to compare with, and results from a real environment. | V03 |
| F14.1 | Partial -> Partial | A wizard and a script install FDAI on Container Apps or AKS, also in a private network. | AKS without a sign-in of its own, and an installation by somebody who doesn't develop FDAI. | I01, A01 |
| F14.2 | Ready -> Partial | A release updates an installation and returns to the earlier image when it fails. | No package for an installation without internet can be built or installed. | I02 |
| F14.3 | Partial -> Partial | The Console shows each setting with its source, and an Owner changes it. | A change of edition on a deployment. | I03 |
| F14.4 | Partial -> Partial | Other tools read FDAI over MCP and A2A, with pinned descriptions of the tools. | The four add-on packages are empty shells. Nothing installs an extension. | E01 |
| F15.1 | Partial -> Partial | The Console scans registered repositories on a schedule and imports results of other scanners. | A deployed Console that scans. | S01 |
| F15.2 | Ready -> Partial | Findings show known exploits, the affected package, and the state that a person set. | Coverage figures are constants. The use of a package at run time isn't known. | V01, S01 |
| F15.3 | Ready -> Partial | A download describes the fix of a finding for a developer. | FDAI opens no pull request and doesn't confirm that a fix was merged. | S02 |

## Work packages

### Knowledge and rules

- [ ] **K01, document lifecycle on a deployment:** Upload, read, change, and delete one document on a deployed Console. Exit: the audit entries show each step, and search no longer finds the deleted text.
- [ ] **K02, search by meaning:** Replace the word comparison with a model that understands meaning, and measure it. Exit: a fixed list of questions and expected sources, with the share of right answers.
- [ ] **K03, check of drafted knowledge:** Compare a draft from a document with facts of the environment, and withdraw it with its source. Exit: a test refuses a false draft, and a withdrawn source removes its drafts.
- [ ] **R01, second person for exemptions:** Ask another person before an exemption counts, and either process a request to verify a rule or remove its button. Exit: a test refuses an exemption that one person asks for and approves.

### Learning and promotion

- [ ] **L01, cases of a real environment:** Let one installation run and keep its closed cases, and use the feedback on chat answers. Exit: a drafted rule that names the real cases behind it.
- [ ] **L02, fixed replay set:** Keep a set of cases with the expected judgment and repeat it for every release. Exit: CI fails when a judgment changes without a reviewed reason.
- [ ] **L03, promotion evidence:** Collect the evidence for one action type in shadow. Exit: 100 judged cases, no wrong one, and 30 days, shown on the agent page.

### Authority and service health

- [ ] **A01, roles and sign-in that take effect:** A saved role now limits the person, and a removed one ends the access. Check it on a deployment, and give AKS a browser sign-in. Exit: a revoked person loses access on a deployment, and a person signs in on a deployed AKS Console.
- [ ] **A02, safeguards in Azure:** Run the present safeguards, the undo, and the emergency stop on test resources in Azure. Exit: a dated table of changes, undo results, and the time until the stop took effect.
- [ ] **D01, protection of the audit data:** Give each service its own database account, and hash the contents of old entries again. Exit: a service can't change an audit entry, and a changed entry is found.
- [ ] **H01, health routes and alerts:** Fail the health route without a database, and alert when the synthetic check fails or stops. Exit: a stopped database and a stopped job each cause an alert.
- [ ] **H02, synthetic event:** Send one marked event through triage, judgment, and audit. Exit: a missing audit entry causes an alert after the agreed time.

### Views and reports

- [ ] **V01, only measured figures:** Calculate the coverage figures of the code-security page, and fill or remove the lists without a source. Exit: a test finds no constant figure on a page.
- [ ] **V02, report from a deployment:** Send one scheduled report from a deployment. Exit: the receiver confirms the file, and a failed delivery is visible.
- [ ] **V03, baseline for outcomes:** Measure one environment before and after FDAI helped. Exit: a report with both periods, the number of cases, and the uncertainty.

### Installation and extensions

- [ ] **I01, installation by another person:** Let somebody who doesn't develop FDAI install it with the documentation only. Exit: a dated record of the steps, the time, and every question.
- [ ] **I02, installation without internet:** Build a signed package and install it without internet, or state that FDAI doesn't support it. Exit: one installation in a closed network, or the claim is gone from all documents.
- [ ] **I03, change of edition on a deployment:** Move a deployment from one edition to another and back. Exit: menus, permissions, and stored data are right after both steps.
- [ ] **E01, extensions with a function:** Give one of the four add-on packages a function, or remove the empty packages. Exit: an installed extension that an Owner can turn off, or no extension in the documents.

### Code security

- [ ] **S01, scan on a deployment:** Run the scheduled scan of one repository on a deployed Console. Exit: a stored result with the version of the vulnerability list, seen again after a restart.
- [ ] **S02, confirmed fix:** Follow a finding from the download of its fix to the merged change. Exit: a finding closes only after a new scan no longer finds it.

## Not planned

These ideas aren't required for any function above. They start only after somebody decides that they are needed.

- Automatic changes without the approval of a person.
- Approval in Teams or Slack.
- A runner for workflows with several steps.
- Other cloud providers than Azure.

## Related docs

| To learn about | Read |
|----------------|------|
| The status of all 52 functions | [Functional readiness](functional-readiness.md) |
| What each function has to do | [Functional specification](functional-specification.md) |
| Open work on identity | [RBAC ledger](../../roadmap-implementation/interfaces/user-rbac-and-identity.md) |
| Open work on operations | [Operations ledger](../../roadmap-implementation/operations/operating-and-verification.md) |
